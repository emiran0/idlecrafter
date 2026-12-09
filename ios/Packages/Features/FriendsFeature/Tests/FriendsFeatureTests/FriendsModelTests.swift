import Core
import Foundation
import Synchronization
import Testing

import FriendsFeature

private func decode<T: Decodable>(_ t: T.Type, _ json: String) -> T {
    let d = JSONDecoder()
    d.dateDecodingStrategy = .iso8601
    return try! d.decode(t, from: Data(json.utf8))
}

private final class Stub: FriendsService {
    let calls = Mutex<[String]>([])
    let sendResult: Result<Bool, AppError>

    init(send: Result<Bool, AppError> = .success(false)) { sendResult = send }

    func friends() async throws -> [FriendView] {
        decode([FriendView].self, #"[{"user_id":"b","username":"zed","since":"2027-01-01T00:00:00Z"},{"user_id":"a","username":"amy","since":"2027-01-01T00:00:00Z","total_level":7}]"#)
    }
    func requests() async throws -> (incoming: [FriendRequest], outgoing: [FriendRequest]) {
        (decode([FriendRequest].self, #"[{"id":"r1","user_id":"c","username":"cal","created_at":"2027-01-01T00:00:00Z"}]"#), [])
    }
    func send(username: String) async throws -> Bool {
        calls.withLock { $0.append("send \(username)") }
        return try sendResult.get()
    }
    func accept(_ id: String) async throws { calls.withLock { $0.append("accept \(id)") } }
    func decline(_ id: String) async throws { calls.withLock { $0.append("decline \(id)") } }
    func cancel(_ id: String) async throws { calls.withLock { $0.append("cancel \(id)") } }
    func remove(userID: String) async throws { calls.withLock { $0.append("remove \(userID)") } }
}

@MainActor
struct FriendsModelTests {
    @Test func loadsSortedAndActs() async {
        let stub = Stub()
        let model = FriendsModel(service: stub)
        await model.load()
        #expect(model.friends.map(\.username) == ["amy", "zed"])
        #expect(model.incoming.count == 1)
        await model.accept(model.incoming[0])
        model.username = " Bob "
        await model.send()
        #expect(stub.calls.withLock { $0 } == ["accept r1", "send bob"])
        #expect(model.notice == "Request sent to bob.")
        #expect(model.username.isEmpty)
    }

    @Test func errorsShowAndShortNamesWait() async {
        let model = FriendsModel(service: Stub(send: .failure(.server(code: "user_not_found", status: 404, detail: nil))))
        model.username = "ab"
        #expect(!model.canSend)
        model.username = "nobody"
        await model.send()
        #expect(model.error == "No player with that name.")
    }

    @Test func theNoticeGoesAwayWhenTypingOrLeaving() async {
        let model = FriendsModel(service: Stub())
        model.username = "bob"
        await model.send()
        #expect(model.notice == "Request sent to bob.")
        model.username = "c"
        #expect(model.notice == nil, "a new name replaces the old notice")
        model.username = "carla"
        await model.send()
        #expect(model.notice != nil)
        model.clearNotice()
        #expect(model.notice == nil)
    }

    @Test func chatCanSendARequest() async {
        let stub = Stub(send: .success(true))
        let model = FriendsModel(service: stub)
        #expect(await model.request(to: "Dana") == "You're now friends with dana.")
        #expect(stub.calls.withLock { $0 } == ["send dana"])
        let failing = FriendsModel(service: Stub(send: .failure(.server(code: "already_friends", status: 409, detail: nil))))
        #expect(await failing.request(to: "dana") == "You're already friends.")
    }
}
