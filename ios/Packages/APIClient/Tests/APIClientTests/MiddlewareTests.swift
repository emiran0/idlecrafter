import Core
import Foundation
import HTTPTypes
import OpenAPIRuntime
import Synchronization
import Testing

import APIClient

/// Replies from a script and records what it was sent.
private final class FakeTransport: ClientTransport {
    struct Sent: Sendable {
        let request: HTTPRequest
        let operationID: String
        let body: Data?
    }

    let sent = Mutex<[Sent]>([])
    let replies: Mutex<[Result<(Int, String), URLError>]>

    init(_ replies: [Result<(Int, String), URLError>]) {
        self.replies = Mutex(replies)
    }

    func send(_ request: HTTPRequest, body: HTTPBody?, baseURL: URL, operationID: String) async throws
        -> (HTTPResponse, HTTPBody?)
    {
        var data: Data?
        if let body { data = try await Data(collecting: body, upTo: 1 << 20) }
        sent.withLock { $0.append(Sent(request: request, operationID: operationID, body: data)) }
        let next = replies.withLock { $0.isEmpty ? .success((500, "{}")) : $0.removeFirst() }
        switch next {
        case .failure(let e): throw e
        case .success(let (status, json)):
            var fields = HTTPFields()
            fields[.contentType] = status >= 400 ? "application/problem+json" : "application/json"
            return (HTTPResponse(status: .init(code: status), headerFields: fields), HTTPBody(json))
        }
    }
}

/// Counts refreshes; hands out "t1", then "t2".
private actor FakeTokens: TokenProvider {
    var token: String? = "t1"
    var refreshes = 0
    var expired = false

    func accessToken() async -> String? { token }

    func refreshAccessToken(rejected: String) async throws -> String {
        refreshes += 1
        token = "t2"
        return "t2"
    }

    func sessionExpired() async { expired = true }
}

private let base = URL(string: "http://localhost:8080")!
private let me = #"{"id":"00000000-0000-0000-0000-000000000001","username":"alice","email":"a@b.co","email_verified":false,"has_password":true,"apple_connected":false,"created_at":"2027-01-01T12:00:00.123456Z"}"#
private let problem401 = #"{"type":"/problems/unauthorized","title":"x","status":401,"code":"unauthorized"}"#
private let problem422 = #"{"type":"/problems/x","title":"x","status":422,"code":"invalid_quantity"}"#
private let pair = #"{"user_id":"00000000-0000-0000-0000-000000000001","token_type":"Bearer","access_token":"a","access_expires_at":"2027-01-01T12:00:00Z","refresh_token":"r","refresh_expires_at":"2027-02-01T12:00:00Z"}"#

struct MiddlewareTests {
    @Test func authRefreshesOnceThenRetries() async throws {
        let transport = FakeTransport([.success((401, problem401)), .success((200, me))])
        let tokens = FakeTokens()
        let client = APIFactory.client(serverURL: base, transport: transport, tokens: tokens, retryDelays: [])
        let out = try await client.accountMe()
        let body = try out.ok.body.json
        #expect(body.username == "alice")
        let auth = transport.sent.withLock { $0.map { $0.request.headerFields[.authorization] } }
        #expect(auth == ["Bearer t1", "Bearer t2"])
        #expect(await tokens.refreshes == 1)
        #expect(await !tokens.expired)
    }

    @Test func aSecond401EndsTheSession() async throws {
        let transport = FakeTransport([.success((401, problem401)), .success((401, problem401))])
        let tokens = FakeTokens()
        let client = APIFactory.client(serverURL: base, transport: transport, tokens: tokens, retryDelays: [])
        _ = try? await client.accountMe()
        #expect(await tokens.expired)
    }

    @Test func publicOperationsSendNoTokenAndNeverRefresh() async throws {
        let transport = FakeTransport([
            .success((401, #"{"type":"/problems/invalid_credentials","title":"x","status":401,"code":"invalid_credentials"}"#))
        ])
        let tokens = FakeTokens()
        let client = APIFactory.client(serverURL: base, transport: transport, tokens: tokens, retryDelays: [])
        let out = try await client.authLogin(body: .json(.init(identifier: "alice", password: "pw")))
        guard case .unauthorized(let r) = out else { Issue.record("expected 401"); return }
        #expect(AppError(try r.body.applicationProblemJson).code == "invalid_credentials")
        #expect(transport.sent.withLock { $0[0].request.headerFields[.authorization] } == nil)
        #expect(await tokens.refreshes == 0)
    }

    @Test func gameplayWritesGetAKeyThatSurvivesRetries() async throws {
        let transport = FakeTransport([
            .failure(URLError(.networkConnectionLost)), .success((503, "{}")), .success((422, problem422)),
        ])
        let client = APIFactory.client(
            serverURL: base, transport: transport, tokens: FakeTokens(), retryDelays: [.zero, .zero])
        _ = try await client.inventorySell(body: .json(.init(item: "mining.stone", qty: 1)))
        let keys = transport.sent.withLock { $0.map { $0.request.headerFields[.idempotencyKey] } }
        #expect(keys.count == 3)
        #expect(keys[0] != nil && Set(keys).count == 1, "one key, reused on every retry")
        let bodies = transport.sent.withLock { $0.map(\.body) }
        #expect(bodies[0] != nil && bodies[0] == bodies[2], "the body is replayed")
    }

    /// The server doesn't deduplicate auth writes: a replayed refresh would look like token
    /// theft and revoke the session family.
    @Test func authWritesAreNeverKeyedOrRetried() async throws {
        let transport = FakeTransport([.failure(URLError(.networkConnectionLost)), .success((200, pair))])
        let client = APIFactory.client(
            serverURL: base, transport: transport, tokens: FakeTokens(), retryDelays: [.zero, .zero])
        await #expect(throws: (any Error).self) {
            _ = try await client.authRefresh(body: .json(.init(refreshToken: "r")))
        }
        #expect(transport.sent.withLock { $0.count } == 1)
        #expect(transport.sent.withLock { $0[0].request.headerFields[.idempotencyKey] } == nil)
    }

    @Test func retriesStopAfterTwo() async throws {
        let transport = FakeTransport(Array(repeating: .success((503, "{}")), count: 5))
        let client = APIFactory.client(
            serverURL: base, transport: transport, tokens: FakeTokens(), retryDelays: [.zero, .zero])
        _ = try? await client.accountMe()
        #expect(transport.sent.withLock { $0.count } == 3)
    }

    /// Most operations don't list these in the spec, but any can get them.
    @Test func refusalsKeepTheirMeaningWhenUndocumented() {
        #expect(AppError.undocumented(429).code == "rate_limited")
        #expect(AppError.undocumented(503).code == "unavailable")
        #expect(AppError.undocumented(500).code == "http_500")
        #expect(AppError.undocumented(429).message != AppError.undocumented(500).message)
    }

    @Test func networkErrorsMapToOffline() {
        #expect(AppError(URLError(.notConnectedToInternet) as any Error) == .offline)
        #expect(AppError(AppError.unauthorized as any Error) == .unauthorized)
    }

    @Test func datesWithAndWithoutFractions() throws {
        let t = LenientISO8601()
        let a = try t.decode("2027-01-01T12:00:00Z")
        let b = try t.decode("2027-01-01T12:00:00.5Z")
        #expect(b.timeIntervalSince(a) == 0.5)
        #expect(throws: (any Error).self) { try t.decode("yesterday") }
    }
}
