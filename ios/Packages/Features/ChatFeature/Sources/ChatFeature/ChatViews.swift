import DesignSystem
import SwiftUI
import UIKit

public struct ChatView: View {
    @Bindable var model: ChatModel
    let myUserID: String?
    let onVerifyEmail: () -> Void
    /// Sends a friend request to a username and returns the line to show (the app wires it to
    /// FriendsFeature; features don't import each other). `nil` hides "Add friend".
    let onAddFriend: ((String) async -> String)?
    @State private var reporting: ChatLine?
    @State private var showMutes = false
    @FocusState private var focused: Bool

    public init(
        model: ChatModel, myUserID: String?, onVerifyEmail: @escaping () -> Void,
        onAddFriend: ((String) async -> String)? = nil
    ) {
        self.model = model
        self.myUserID = myUserID
        self.onVerifyEmail = onVerifyEmail
        self.onAddFriend = onAddFriend
    }

    private func copy(_ line: ChatLine) {
        UIPasteboard.general.string = line.body
        model.notice = String(localized: "Message copied.")
    }

    private func addFriend(_ line: ChatLine) {
        guard let onAddFriend else { return }
        Task { model.notice = await onAddFriend(line.username) }
    }

    private func isMine(_ l: ChatLine) -> Bool { l.userID.lowercased() == myUserID?.lowercased() }

    public var body: some View {
        VStack(spacing: 0) {
            ScrollViewReader { proxy in
                List {
                    if model.hasOlder {
                        Button("Load older messages") { Task { await model.loadOlder() } }
                            .frame(maxWidth: .infinity)
                    }
                    if !model.loaded && model.error == nil { LoadingRows() }
                    if model.loaded && model.lines.isEmpty {
                        EmptyState("No messages yet", systemImage: "bubble.left.and.bubble.right", message: "Say hello!")
                    }
                    ForEach(model.lines) { line in
                        MessageRow(line: line, mine: isMine(line))
                            .id(line.id)
                            .contextMenu {
                                Button { copy(line) } label: { Label("Copy", systemImage: "doc.on.doc") }
                                if !isMine(line) {
                                    if onAddFriend != nil {
                                        Button { addFriend(line) } label: { Label("Add \(line.username) as a friend", systemImage: "person.badge.plus") }
                                    }
                                    Button { Task { await model.mute(line) } } label: { Label("Mute \(line.username)", systemImage: "speaker.slash") }
                                    Button(role: .destructive) { reporting = line } label: { Label("Report", systemImage: "flag") }
                                }
                            }
                            .accessibilityActions {
                                Button("Copy message") { copy(line) }
                                if !isMine(line) {
                                    if onAddFriend != nil {
                                        Button("Add \(line.username) as a friend") { addFriend(line) }
                                    }
                                    Button("Mute \(line.username)") { Task { await model.mute(line) } }
                                    Button("Report message") { reporting = line }
                                }
                            }
                            .listRowSeparator(.hidden)
                    }
                }
                .listStyle(.plain)
                // Drag the messages down, or tap them, to put the keyboard away. Simultaneous, so
                // buttons and the long-press menu still work.
                .scrollDismissesKeyboard(.interactively)
                .simultaneousGesture(TapGesture().onEnded { focused = false })
                .onChange(of: model.lines.last?.id) { _, id in
                    if let id { withAnimation { proxy.scrollTo(id, anchor: .bottom) } }
                }
            }
            VStack(spacing: 6) {
                if let n = model.notice {
                    Text(verbatim: n).font(.caption).foregroundStyle(Palette.success)
                }
                if let e = model.error {
                    ErrorBanner(e)
                    if model.needsVerifiedEmail { Button("Verify your email", action: onVerifyEmail).font(.callout) }
                }
                HStack(alignment: .bottom) {
                    TextField("Message", text: $model.draft, axis: .vertical)
                        .lineLimit(1...4)
                        .focused($focused)
                        .fieldStyle()
                        .accessibilityIdentifier("chat.input")
                    Button {
                        Task { await model.send() }
                    } label: {
                        Image(systemName: "paperplane.fill").font(.title3)
                    }
                    .frame(minWidth: 44, minHeight: 44)
                    .disabled(!model.canSend)
                    .accessibilityLabel(Text("Send"))
                    .accessibilityIdentifier("chat.send")
                }
                if model.draft.count > model.maxLength - 50 {
                    Text(verbatim: "\(model.draft.count)/\(model.maxLength)")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(model.draft.count > model.maxLength ? Palette.danger : Palette.textSecondary)
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
            }
            .padding(.horizontal)
            .padding(.vertical, 8)
            .background(.bar)
        }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { showMutes = true } label: { Label("Muted players", systemImage: "speaker.slash") }
            }
        }
        .task { if !model.loaded { await model.reload() } }
        .sheet(item: $reporting) { line in ReportSheet(line: line, model: model) }
        .sheet(isPresented: $showMutes) { MutesSheet(model: model) }
    }
}

struct MessageRow: View {
    let line: ChatLine
    let mine: Bool

    var body: some View {
        VStack(alignment: mine ? .trailing : .leading, spacing: 2) {
            HStack(spacing: 4) {
                // User content: always verbatim (no markdown, no links; IOS §7).
                Text(verbatim: line.username).font(.caption.weight(.semibold))
                if let level = line.level {
                    Text("Lv \(level)").font(.caption2).foregroundStyle(Palette.textSecondary)
                }
                Text(line.at, style: .time).font(.caption2).foregroundStyle(Palette.textSecondary)
            }
            Text(verbatim: line.body)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(mine ? Palette.accent.opacity(0.2) : Palette.surfaceRaised, in: .rect(cornerRadius: 14))
                // No `.textSelection`: it brings the system edit menu (Ask Siri, …). "Copy" is
                // in the message's long-press menu instead.
        }
        .frame(maxWidth: .infinity, alignment: mine ? .trailing : .leading)
        .accessibilityElement(children: .combine)
    }
}

struct ReportSheet: View {
    let line: ChatLine
    let model: ChatModel
    @Environment(\.dismiss) private var dismiss
    @State private var reason = "spam"
    @State private var note = ""
    @State private var sending = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(verbatim: line.body).foregroundStyle(Palette.textSecondary)
                } header: {
                    Text(verbatim: line.username)
                }
                Picker("Reason", selection: $reason) {
                    Text("Spam").tag("spam")
                    Text("Abuse").tag("abuse")
                    Text("Other").tag("other")
                }
                TextField("Note (optional)", text: $note, axis: .vertical)
                    .lineLimit(2...5)
                if let e = model.error { ErrorBanner(e) }
                PrimaryButton("Send report", isLoading: sending) {
                    Task {
                        sending = true
                        let ok = await model.report(line, reason: reason, note: String(note.prefix(300)))
                        sending = false
                        if ok { dismiss() }
                    }
                }
            }
            .navigationTitle(Text("Report message"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .presentationDetents([.medium])
    }
}

struct MutesSheet: View {
    let model: ChatModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                if model.muted.isEmpty {
                    EmptyState("Nobody is muted", systemImage: "speaker.wave.2")
                }
                ForEach(model.muted, id: \.userId) { u in
                    HStack {
                        Text(verbatim: u.username)
                        Spacer()
                        Button("Unmute") { Task { await model.unmute(u) } }.buttonStyle(.bordered)
                    }
                }
            }
            .navigationTitle(Text("Muted players"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
        }
    }
}
