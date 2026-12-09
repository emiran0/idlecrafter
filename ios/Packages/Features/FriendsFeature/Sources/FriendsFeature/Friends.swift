import APIClient
import Core
import DesignSystem
import Observation
import SwiftUI

public typealias FriendView = Components.Schemas.FriendView
public typealias FriendRequest = Components.Schemas.RequestView

/// The friends endpoints (BACKEND §4, D39).
public protocol FriendsService: Sendable {
    func friends() async throws -> [FriendView]
    func requests() async throws -> (incoming: [FriendRequest], outgoing: [FriendRequest])
    /// `true` when it made you friends at once (they had asked you).
    func send(username: String) async throws -> Bool
    func accept(_ id: String) async throws
    func decline(_ id: String) async throws
    func cancel(_ id: String) async throws
    func remove(userID: String) async throws
}

@MainActor
@Observable
public final class FriendsModel {
    public private(set) var friends: [FriendView] = []
    public private(set) var incoming: [FriendRequest] = []
    public private(set) var outgoing: [FriendRequest] = []
    public private(set) var loaded = false
    public private(set) var busy: Set<String> = []
    public var error: String?
    /// A short success line ("Request sent to …"); cleared after `noticeSeconds`, when a new
    /// name is typed and when the screen goes away.
    public private(set) var notice: String?
    public var username = "" {
        didSet { if !username.isEmpty { notice = nil } }
    }
    @ObservationIgnored private let service: any FriendsService
    @ObservationIgnored private var noticeTask: Task<Void, Never>?

    public static let noticeSeconds: Double = 5

    public init(service: any FriendsService) {
        self.service = service
    }

    public func load() async {
        do {
            async let f = service.friends()
            async let r = service.requests()
            let (list, reqs) = try await (f, r)
            friends = list.sorted { $0.username.localizedCaseInsensitiveCompare($1.username) == .orderedAscending }
            incoming = reqs.incoming
            outgoing = reqs.outgoing
            loaded = true
            error = nil
        } catch {
            self.error = AppError(error).message
        }
    }

    public var canSend: Bool {
        let u = username.trimmingCharacters(in: .whitespaces)
        return (3...20).contains(u.count) && !busy.contains("send")
    }

    public func send() async {
        let name = username.trimmingCharacters(in: .whitespaces).lowercased()
        guard canSend else { return }
        await run("send") {
            let accepted = try await self.service.send(username: name)
            self.username = ""
            self.show(Self.sentLine(name, accepted: accepted))
        }
    }

    /// A request from elsewhere in the app (chat's "Add friend"). Returns the line to show:
    /// success or the reason it failed.
    public func request(to username: String) async -> String {
        let name = username.lowercased()
        do {
            let accepted = try await service.send(username: name)
            if loaded { await load() }
            return Self.sentLine(name, accepted: accepted)
        } catch {
            return AppError(error).message
        }
    }

    static func sentLine(_ name: String, accepted: Bool) -> String {
        accepted
            ? String(localized: "You're now friends with \(name).")
            : String(localized: "Request sent to \(name).")
    }

    public func clearNotice() {
        noticeTask?.cancel()
        notice = nil
    }

    private func show(_ text: String) {
        notice = text
        noticeTask?.cancel()
        noticeTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(Self.noticeSeconds))
            guard !Task.isCancelled else { return }
            self?.notice = nil
        }
    }

    public func accept(_ r: FriendRequest) async { await run(r.id) { try await self.service.accept(r.id) } }
    public func decline(_ r: FriendRequest) async { await run(r.id) { try await self.service.decline(r.id) } }
    public func cancel(_ r: FriendRequest) async { await run(r.id) { try await self.service.cancel(r.id) } }
    public func remove(_ f: FriendView) async { await run(f.userId) { try await self.service.remove(userID: f.userId) } }

    public func isBusy(_ id: String) -> Bool { busy.contains(id) }

    private func run(_ id: String, _ body: @escaping () async throws -> Void) async {
        guard !busy.contains(id) else { return }
        busy.insert(id)
        defer { busy.remove(id) }
        var failure: String?
        do {
            try await body()
        } catch {
            failure = AppError(error).message
            clearNotice()
        }
        await load()
        // The reload must not hide why the action failed.
        if let failure { error = failure }
    }

    public func reset() {
        friends = []
        incoming = []
        outgoing = []
        loaded = false
        username = ""
        error = nil
        clearNotice()
    }
}

public struct FriendsView: View {
    @Bindable var model: FriendsModel
    @State private var removing: FriendView?

    public init(model: FriendsModel) {
        self.model = model
    }

    public var body: some View {
        List {
            Section {
                HStack {
                    TextField("Username", text: $model.username)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.send)
                        .onSubmit { Task { await model.send() } }
                        .accessibilityIdentifier("friends.username")
                    Button {
                        Task { await model.send() }
                    } label: {
                        Image(systemName: "person.crop.circle.badge.plus").font(.title3)
                    }
                    .frame(minWidth: 44, minHeight: 44)
                    .disabled(!model.canSend)
                    .accessibilityLabel(Text("Send friend request"))
                }
                if let n = model.notice { Label { Text(verbatim: n) } icon: { Image(systemName: "checkmark.circle") }.foregroundStyle(Palette.success) }
                if let e = model.error { ErrorBanner(e) }
            } header: {
                Text("Add a friend")
            }
            if !model.incoming.isEmpty {
                Section("Requests for you") {
                    ForEach(model.incoming, id: \.id) { r in
                        HStack {
                            Text(verbatim: r.username)
                            Spacer()
                            Button("Accept") { Task { await model.accept(r) } }
                                .buttonStyle(.borderedProminent)
                            Button("Decline", role: .destructive) { Task { await model.decline(r) } }
                                .buttonStyle(.bordered)
                        }
                        .disabled(model.isBusy(r.id))
                    }
                }
            }
            if !model.outgoing.isEmpty {
                Section("Sent") {
                    ForEach(model.outgoing, id: \.id) { r in
                        HStack {
                            Text(verbatim: r.username)
                            Spacer()
                            Button("Cancel") { Task { await model.cancel(r) } }
                                .buttonStyle(.bordered)
                                .disabled(model.isBusy(r.id))
                        }
                    }
                }
            }
            Section("Friends") {
                if !model.loaded && model.error == nil { LoadingRows(count: 3) }
                if model.loaded && model.friends.isEmpty {
                    EmptyState("No friends yet", systemImage: "person.2", message: "Send a request by username.")
                }
                ForEach(model.friends, id: \.userId) { f in
                    HStack {
                        Text(verbatim: f.username)
                        Spacer()
                        if let level = f.totalLevel {
                            Text("Level \(level)").font(.caption).foregroundStyle(Palette.textSecondary)
                        }
                    }
                    .swipeActions {
                        Button("Remove", role: .destructive) { removing = f }
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityAction(named: Text("Remove friend")) { removing = f }
                }
            }
        }
        .task { if !model.loaded { await model.load() } }
        .refreshable {
            model.clearNotice()
            await model.load()
        }
        .onDisappear { model.clearNotice() }
        .confirmationDialog(
            Text("Remove friend?"), isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            presenting: removing
        ) { f in
            Button("Remove \(f.username)", role: .destructive) { Task { await model.remove(f) } }
        }
    }
}
