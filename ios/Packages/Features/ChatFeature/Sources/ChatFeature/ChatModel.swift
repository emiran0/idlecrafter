import APIClient
import Core
import Foundation
import Observation

public typealias ChatMessage = Components.Schemas.ChatMessage
public typealias MutedUser = Components.Schemas.MutedUser

/// Global chat (GAME_DESIGN §12, D41). Reads over HTTP; sending goes over the socket.
public protocol ChatService: Sendable {
    func history(before: Int64?) async throws -> (messages: [ChatMessage], nextBefore: Int64?)
    func mutes() async throws -> [MutedUser]
    func mute(userID: String) async throws
    func unmute(userID: String) async throws
    func report(messageID: Int64, reason: String, note: String?) async throws
    /// `chat.send` over the socket. `ref` comes back on an `error` frame if it's refused.
    func send(text: String, ref: String) async throws
}

/// One visible line (from history or the socket).
public struct ChatLine: Identifiable, Equatable, Sendable {
    public let id: Int64
    public let userID: String
    public let username: String
    public let level: Int64?
    public let body: String
    public let at: Date

    public init(id: Int64, userID: String, username: String, level: Int64?, body: String, at: Date) {
        self.id = id
        self.userID = userID
        self.username = username
        self.level = level
        self.body = body
        self.at = at
    }

    init(_ m: ChatMessage) {
        self.init(id: m.id, userID: m.userId, username: m.username, level: m.totalLevel, body: m.body, at: m.createdAt)
    }

    /// From a `chat.message` frame's `data`.
    init?(frame d: JSONValue) {
        guard let id = d["id"]?.int64Value, let user = d["user_id"]?.stringValue, let name = d["username"]?.stringValue,
              let body = d["body"]?.stringValue
        else { return nil }
        let at = d["created_at"]?.stringValue.flatMap { try? Date($0, strategy: .iso8601) } ?? Date()
        self.init(id: id, userID: user, username: name, level: d["total_level"]?.int64Value, body: body, at: at)
    }
}

@MainActor
@Observable
public final class ChatModel {
    /// Oldest first.
    public private(set) var lines: [ChatLine] = []
    public private(set) var muted: [MutedUser] = []
    public private(set) var loaded = false
    public private(set) var hasOlder = false
    public private(set) var isSending = false
    public var draft = "" {
        // A new message replaces the last notice ("Message copied.", "… is muted.").
        didSet { if !draft.isEmpty { notice = nil } }
    }
    public var error: String?
    /// A short success line; it goes away after `noticeSeconds`.
    public var notice: String? {
        didSet {
            noticeTask?.cancel()
            guard notice != nil else { return }
            noticeTask = Task { [weak self] in
                try? await Task.sleep(for: .seconds(Self.noticeSeconds))
                guard !Task.isCancelled else { return }
                self?.notice = nil
            }
        }
    }
    @ObservationIgnored private var noticeTask: Task<Void, Never>?
    public static let noticeSeconds: Double = 5
    public private(set) var needsVerifiedEmail = false
    public let maxLength: Int

    @ObservationIgnored private var nextBefore: Int64?
    @ObservationIgnored private var pendingRef: String?
    @ObservationIgnored private var pendingText = ""
    @ObservationIgnored private let service: any ChatService

    public static let keep = 500

    public init(service: any ChatService, maxLength: Int = 300) {
        self.service = service
        self.maxLength = maxLength
    }

    /// First page, or a resync after the socket (re)connects (delivery is live-only).
    public func reload() async {
        do {
            let page = try await service.history(before: nil)
            lines = page.messages.map(ChatLine.init).reversed()
            nextBefore = page.nextBefore
            hasOlder = page.nextBefore != nil
            muted = try await service.mutes()
            loaded = true
            error = nil
        } catch {
            self.error = AppError(error).shown ?? self.error
        }
    }

    public func loadOlder() async {
        guard let before = nextBefore else { return }
        do {
            let page = try await service.history(before: before)
            let seen = Set(lines.map(\.id))
            lines = page.messages.map(ChatLine.init).reversed().filter { !seen.contains($0.id) } + lines
            nextBefore = page.nextBefore
            hasOlder = page.nextBefore != nil
        } catch {
            self.error = AppError(error).shown ?? self.error
        }
    }

    public var canSend: Bool {
        let t = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        return !t.isEmpty && t.count <= maxLength && !isSending
    }

    public func send() async {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard canSend else { return }
        isSending = true
        defer { isSending = false }
        let ref = UUID().uuidString
        pendingRef = ref
        pendingText = text
        do {
            try await service.send(text: text, ref: ref)
            draft = ""
            error = nil
        } catch {
            self.error = AppError(error).shown ?? self.error
        }
    }

    // MARK: Socket frames

    public func received(_ data: JSONValue) {
        guard let line = ChatLine(frame: data), !lines.contains(where: { $0.id == line.id }) else { return }
        lines.append(line)
        if lines.count > Self.keep { lines.removeFirst(lines.count - Self.keep) }
    }

    /// `chat.deleted { user_id }`: that user's messages are gone (account deleted).
    public func deleted(userID: String) {
        lines.removeAll { $0.userID == userID }
    }

    /// `chat.removed { id }`: a moderator removed one message.
    public func removed(id: Int64) {
        lines.removeAll { $0.id == id }
    }

    /// `chat.mute { user_id, muted }` from another device, or our own change.
    public func muteChanged(userID: String, muted isMuted: Bool) async {
        if isMuted { lines.removeAll { $0.userID == userID } }
        do { muted = try await service.mutes() } catch {}
        if !isMuted { await reload() }
    }

    /// An `error` frame. Only ours (matching `ref`) is shown.
    public func socketError(code: String, ref: String?) {
        guard ref != nil, ref == pendingRef else { return }
        let e = AppError.server(code: code, status: 0, detail: nil)
        error = e.message
        needsVerifiedEmail = code == "email_not_verified"
        // The text left the field when it was sent: give it back so it isn't lost.
        if draft.isEmpty { draft = pendingText }
    }

    // MARK: Moderation

    public func mute(_ line: ChatLine) async {
        do {
            try await service.mute(userID: line.userID)
            await muteChanged(userID: line.userID, muted: true)
            notice = String(localized: "\(line.username) is muted. You won't see their messages.")
        } catch {
            self.error = AppError(error).shown ?? self.error
        }
    }

    public func unmute(_ user: MutedUser) async {
        do {
            try await service.unmute(userID: user.userId)
            await muteChanged(userID: user.userId, muted: false)
        } catch {
            self.error = AppError(error).shown ?? self.error
        }
    }

    public func report(_ line: ChatLine, reason: String, note: String) async -> Bool {
        do {
            let n = note.trimmingCharacters(in: .whitespacesAndNewlines)
            try await service.report(messageID: line.id, reason: reason, note: n.isEmpty ? nil : n)
            notice = String(localized: "Thanks. A moderator will look at it.")
            return true
        } catch {
            self.error = AppError(error).shown ?? self.error
            return false
        }
    }

    public func reset() {
        lines = []
        muted = []
        loaded = false
        draft = ""
        error = nil
        notice = nil
        nextBefore = nil
    }
}
