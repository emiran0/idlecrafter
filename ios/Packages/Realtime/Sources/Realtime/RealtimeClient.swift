import Core
import Foundation

/// One server frame: `{ type, seq?, data }` (BACKEND §4).
public struct RealtimeMessage: Sendable, Equatable {
    public let type: String
    public let seq: Int64?
    public let data: JSONValue
    /// Echo of the client frame's `ref`, on `error` frames.
    public let ref: String?

    public init(type: String, seq: Int64?, data: JSONValue, ref: String? = nil) {
        self.type = type
        self.seq = seq
        self.data = data
        self.ref = ref
    }
}

public enum RealtimeEvent: Sendable, Equatable {
    /// (Re)connected. Delivery is live-only: refetch state and chat history now.
    case connected
    case disconnected
    case message(RealtimeMessage)
}

/// An open socket (a `URLSessionWebSocketTask` in the app, a fake in tests).
public protocol SocketConnection: Sendable {
    func send(_ text: String) async throws
    func receive() async throws -> String
    func close()
}

public protocol SocketConnector: Sendable {
    func connect(to url: URL) async throws -> any SocketConnection
}

/// Exponential backoff with jitter: 0.5 s, 1 s, 2 s … capped at 30 s, ±20 %.
public struct Backoff: Sendable {
    public var base: Double = 0.5
    public var cap: Double = 30
    public var jitter: Double = 0.2

    public init() {}

    /// `random` in 0...1.
    public func delay(attempt: Int, random: Double) -> Duration {
        let raw = min(cap, base * pow(2, Double(min(attempt, 16))))
        let factor = 1 + jitter * (2 * random - 1)
        return .milliseconds(Int(raw * factor * 1000))
    }
}

/// The realtime socket: gets a ticket, connects, answers pings, drops repeated frames and
/// reconnects with backoff. A silent socket (no frame for `heartbeatTimeout`; the server pings
/// every 25 s) counts as dead.
public actor RealtimeClient {
    public nonisolated let events: AsyncStream<RealtimeEvent>
    private let continuation: AsyncStream<RealtimeEvent>.Continuation

    private let baseURL: URL
    private let ticket: @Sendable () async throws -> String
    private let connector: any SocketConnector
    private let heartbeatTimeout: Duration
    private let backoff: Backoff
    private let random: @Sendable () -> Double

    private var runner: Task<Void, Never>?
    private var connection: (any SocketConnection)?
    private var seen: [Int64] = []
    private var seenSet: Set<Int64> = []
    private static let seenLimit = 512

    /// - Parameter baseURL: `ws://` or `wss://` host (`AppEnvironment.webSocketBaseURL`).
    public init(
        baseURL: URL, ticket: @escaping @Sendable () async throws -> String,
        connector: any SocketConnector, heartbeatTimeout: Duration = .seconds(60),
        backoff: Backoff = Backoff(), random: @escaping @Sendable () -> Double = { Double.random(in: 0...1) }
    ) {
        (events, continuation) = AsyncStream.makeStream(bufferingPolicy: .bufferingNewest(256))
        self.baseURL = baseURL
        self.ticket = ticket
        self.connector = connector
        self.heartbeatTimeout = heartbeatTimeout
        self.backoff = backoff
        self.random = random
    }

    public var isRunning: Bool { runner != nil }

    public func start() {
        guard runner == nil else { return }
        runner = Task { await self.run() }
    }

    public func stop() {
        runner?.cancel()
        runner = nil
        connection?.close()
        connection = nil
        seen = []
        seenSet = []
    }

    /// Sends a client frame (`chat.send`, …).
    public func send(type: String, data: JSONValue, ref: String? = nil) async throws {
        guard let connection else { throw AppError.offline }
        var frame: [String: JSONValue] = ["type": .string(type), "data": data]
        if let ref { frame["ref"] = .string(ref) }
        let text = String(decoding: try JSONEncoder().encode(JSONValue.object(frame)), as: UTF8.self)
        try await connection.send(text)
    }

    private func run() async {
        var attempt = 0
        while !Task.isCancelled {
            do {
                let t = try await ticket()
                var c = URLComponents(url: baseURL.appending(path: "v1/ws"), resolvingAgainstBaseURL: false)
                c?.queryItems = [URLQueryItem(name: "ticket", value: t)]
                guard let url = c?.url else { throw URLError(.badURL) }
                let conn = try await connector.connect(to: url)
                connection = conn
                attempt = 0
                continuation.yield(.connected)
                Log.realtime.info("connected")
                try await readLoop(conn)
            } catch is CancellationError {
                break
            } catch AppError.unauthorized {
                // Signed out: the app stops the client; don't hammer the server meanwhile.
                Log.realtime.info("no session; realtime paused")
            } catch {
                Log.realtime.info("socket dropped")
            }
            connection?.close()
            if connection != nil {
                connection = nil
                continuation.yield(.disconnected)
            }
            guard !Task.isCancelled else { break }
            let wait = backoff.delay(attempt: attempt, random: random())
            attempt += 1
            try? await Task.sleep(for: wait)
        }
    }

    private func readLoop(_ conn: any SocketConnection) async throws {
        while !Task.isCancelled {
            let text = try await receive(conn)
            guard let frame = try? JSONDecoder().decode(JSONValue.self, from: Data(text.utf8)),
                let type = frame["type"]?.stringValue
            else { continue }
            if type == "ping" {
                try await conn.send(#"{"type":"pong"}"#)
                continue
            }
            let seq = frame["seq"]?.int64Value
            if let seq, !remember(seq) { continue }
            continuation.yield(
                .message(RealtimeMessage(type: type, seq: seq, data: frame["data"] ?? .null, ref: frame["ref"]?.stringValue)))
        }
        throw CancellationError()
    }

    /// `false` if `seq` was already delivered (at-least-once delivery, BACKEND §4).
    private func remember(_ seq: Int64) -> Bool {
        guard seenSet.insert(seq).inserted else { return false }
        seen.append(seq)
        if seen.count > Self.seenLimit {
            seenSet.remove(seen.removeFirst())
        }
        return true
    }

    private func receive(_ conn: any SocketConnection) async throws -> String {
        let timeout = heartbeatTimeout
        return try await withThrowingTaskGroup(of: String?.self) { group in
            group.addTask { try await conn.receive() }
            group.addTask {
                try await Task.sleep(for: timeout)
                return nil
            }
            defer { group.cancelAll() }
            guard let first = try await group.next(), let text = first else {
                throw URLError(.timedOut)
            }
            return text
        }
    }
}

// MARK: URLSession

/// `URLSessionWebSocketTask` behind `SocketConnection`.
public struct URLSessionSocketConnector: SocketConnector {
    let session: URLSession

    public init(session: URLSession = .shared) {
        self.session = session
    }

    public func connect(to url: URL) async throws -> any SocketConnection {
        let task = session.webSocketTask(with: url)
        task.maximumMessageSize = 1 << 20
        task.resume()
        return URLSessionSocket(task: task)
    }
}

/// The task is thread-safe; it just isn't marked `Sendable`.
private final class URLSessionSocket: SocketConnection, @unchecked Sendable {
    let task: URLSessionWebSocketTask

    init(task: URLSessionWebSocketTask) {
        self.task = task
    }

    func send(_ text: String) async throws {
        try await task.send(.string(text))
    }

    func receive() async throws -> String {
        switch try await task.receive() {
        case .string(let s): return s
        case .data(let d): return String(decoding: d, as: UTF8.self)
        @unknown default: return ""
        }
    }

    func close() {
        task.cancel(with: .normalClosure, reason: nil)
    }
}
