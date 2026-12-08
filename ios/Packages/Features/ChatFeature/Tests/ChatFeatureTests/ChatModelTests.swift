import Core
import Foundation
import Synchronization
import Testing

import ChatFeature

private func message(_ id: Int, user: String = "u1") -> ChatMessage {
    let json = #"{"id":\#(id),"user_id":"\#(user)","username":"\#(user)name","body":"m\#(id)","created_at":"2027-01-01T00:00:0\#(id % 10)Z","total_level":5}"#
    let d = JSONDecoder()
    d.dateDecodingStrategy = .iso8601
    return try! d.decode(ChatMessage.self, from: Data(json.utf8))
}

private final class Stub: ChatService {
    let sent = Mutex<[String]>([])
    func history(before: Int64?) async throws -> (messages: [ChatMessage], nextBefore: Int64?) {
        // Newest first, like the server.
        before == nil ? ([message(4), message(3, user: "u2")], 3) : ([message(2), message(1)], nil)
    }
    func mutes() async throws -> [MutedUser] { [] }
    func mute(userID: String) async throws {}
    func unmute(userID: String) async throws {}
    func report(messageID: Int64, reason: String, note: String?) async throws {}
    func send(text: String, ref: String) async throws { sent.withLock { $0.append(text) } }
}

@MainActor
struct ChatModelTests {
    @Test func historyIsOldestFirstAndPages() async {
        let model = ChatModel(service: Stub())
        await model.reload()
        #expect(model.lines.map(\.id) == [3, 4])
        #expect(model.lines.first?.level == 5)
        await model.loadOlder()
        #expect(model.lines.map(\.id) == [1, 2, 3, 4])
        #expect(!model.hasOlder)
    }

    @Test func liveFramesDedupeDeleteAndMute() async {
        let model = ChatModel(service: Stub())
        await model.reload()
        let frame: JSONValue = .object([
            "id": .number(5), "user_id": .string("u2"), "username": .string("bo"), "body": .string("hi"),
            "created_at": .string("2027-01-01T00:00:05Z"),
        ])
        model.received(frame)
        model.received(frame)
        #expect(model.lines.map(\.id) == [3, 4, 5])
        #expect(model.lines.last?.level == nil)
        model.deleted(userID: "u1")
        #expect(model.lines.map(\.id) == [3, 5])
        await model.muteChanged(userID: "u2", muted: true)
        #expect(model.lines.isEmpty)
    }

    @Test func noticesClearWhenTyping() {
        let model = ChatModel(service: Stub())
        model.notice = "Message copied."
        model.draft = "h"
        #expect(model.notice == nil)
    }

    @Test func moderatorRemovalDropsOneLine() async {
        let model = ChatModel(service: Stub())
        await model.reload()
        let before = model.lines.map(\.id)
        model.removed(id: before[0])
        #expect(model.lines.map(\.id) == Array(before.dropFirst()))
        model.removed(id: 999)
        #expect(model.lines.map(\.id) == Array(before.dropFirst()))
    }

    @Test func sendTrimsAndOnlyOurErrorsShow() async {
        let stub = Stub()
        let model = ChatModel(service: stub, maxLength: 10)
        model.draft = "  hello  "
        await model.send()
        #expect(stub.sent.withLock { $0 } == ["hello"])
        #expect(model.draft.isEmpty)
        model.draft = String(repeating: "x", count: 11)
        #expect(!model.canSend)

        model.socketError(code: "rate_limited", ref: "someone-else")
        #expect(model.error == nil)
    }
}
