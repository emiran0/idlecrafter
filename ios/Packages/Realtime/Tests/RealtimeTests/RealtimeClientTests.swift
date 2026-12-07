import Core
import Foundation
import Synchronization
import Testing

@testable import Realtime

/// A scripted socket: frames to deliver, then either silence or a drop.
private final class FakeSocket: SocketConnection {
    enum End { case silence, drop }
    let frames: Mutex<[String]>
    let sent = Mutex<[String]>([])
    let end: End

    init(_ frames: [String], end: End) {
        self.frames = Mutex(frames)
        self.end = end
    }

    func send(_ text: String) async throws { sent.withLock { $0.append(text) } }

    func receive() async throws -> String {
        if let next = frames.withLock({ $0.isEmpty ? nil : $0.removeFirst() }) { return next }
        switch end {
        case .drop: throw URLError(.networkConnectionLost)
        case .silence:
            try await Task.sleep(for: .seconds(3600))
            throw CancellationError()
        }
    }

    func close() {}
}

private final class FakeConnector: SocketConnector {
    let sockets: Mutex<[FakeSocket]>
    let urls = Mutex<[URL]>([])

    init(_ sockets: [FakeSocket]) { self.sockets = Mutex(sockets) }

    func connect(to url: URL) async throws -> any SocketConnection {
        urls.withLock { $0.append(url) }
        guard let s = sockets.withLock({ $0.isEmpty ? nil : $0.removeFirst() }) else {
            throw URLError(.cannotConnectToHost)
        }
        return s
    }
}

private func fastBackoff() -> Backoff {
    var b = Backoff()
    b.base = 0.01
    b.cap = 0.05
    return b
}

private func collect(_ client: RealtimeClient, count: Int) async -> [RealtimeEvent] {
    var out: [RealtimeEvent] = []
    for await e in client.events {
        out.append(e)
        if out.count == count { break }
    }
    return out
}

struct RealtimeClientTests {
    @Test func backoffGrowsAndCaps() {
        let b = Backoff()
        #expect(b.delay(attempt: 0, random: 0.5) == .milliseconds(500))
        #expect(b.delay(attempt: 1, random: 0.5) == .milliseconds(1000))
        #expect(b.delay(attempt: 3, random: 0.5) == .milliseconds(4000))
        #expect(b.delay(attempt: 30, random: 0.5) == .seconds(30))
        #expect(b.delay(attempt: 30, random: 1) == .seconds(36))
        #expect(b.delay(attempt: 30, random: 0) == .seconds(24))
    }

    @Test func answersPingsDropsRepeatsAndReconnects() async throws {
        let first = FakeSocket(
            [
                #"{"type":"ping","data":{}}"#,
                #"{"type":"chat.message","seq":7,"data":{"body":"hi"}}"#,
                #"{"type":"chat.message","seq":7,"data":{"body":"hi"}}"#,
                "not json",
                #"{"type":"player.event","seq":8,"data":{"events":[]}}"#,
            ], end: .drop)
        let second = FakeSocket([#"{"type":"player.event","seq":9,"data":{}}"#], end: .silence)
        let connector = FakeConnector([first, second])
        let client = RealtimeClient(
            baseURL: URL(string: "ws://localhost:8080")!, ticket: { "t-1" }, connector: connector,
            backoff: fastBackoff())
        await client.start()
        let events = await collect(client, count: 6)
        await client.stop()

        #expect(events.count == 6)
        #expect(events[0] == .connected)
        guard case .message(let m) = events[1] else { Issue.record("expected a message"); return }
        #expect(m.type == "chat.message" && m.seq == 7 && m.data["body"]?.stringValue == "hi")
        guard case .message(let m2) = events[2] else { Issue.record("expected a message"); return }
        #expect(m2.seq == 8, "the repeated seq 7 was dropped")
        #expect(events[3] == .disconnected)
        #expect(events[4] == .connected)
        guard case .message(let m3) = events[5] else { Issue.record("expected a message"); return }
        #expect(m3.seq == 9)
        #expect(first.sent.withLock { $0 } == [#"{"type":"pong"}"#])
        #expect(connector.urls.withLock { $0.first?.absoluteString } == "ws://localhost:8080/v1/ws?ticket=t-1")
    }

    @Test func aSilentSocketTimesOut() async {
        let connector = FakeConnector([FakeSocket([], end: .silence), FakeSocket([], end: .silence)])
        let client = RealtimeClient(
            baseURL: URL(string: "ws://localhost:8080")!, ticket: { "t" }, connector: connector,
            heartbeatTimeout: .milliseconds(100), backoff: fastBackoff())
        await client.start()
        let events = await collect(client, count: 3)
        await client.stop()
        #expect(events == [.connected, .disconnected, .connected])
    }

    @Test func sendsClientFrames() async throws {
        let socket = FakeSocket([], end: .silence)
        let client = RealtimeClient(
            baseURL: URL(string: "ws://localhost:8080")!, ticket: { "t" },
            connector: FakeConnector([socket]), backoff: fastBackoff())
        await #expect(throws: AppError.offline) {
            try await client.send(type: "chat.send", data: .object([:]))
        }
        await client.start()
        _ = await collect(client, count: 1)
        try await client.send(type: "chat.send", data: .object(["text": .string("hey")]), ref: "r1")
        await client.stop()
        let sent = try #require(socket.sent.withLock { $0.first })
        let frame = try JSONDecoder().decode(JSONValue.self, from: Data(sent.utf8))
        #expect(frame["type"]?.stringValue == "chat.send")
        #expect(frame["data"]?["text"]?.stringValue == "hey")
        #expect(frame["ref"]?.stringValue == "r1")
    }
}
