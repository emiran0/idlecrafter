import Core
import Foundation
import HTTPTypes
import OpenAPIRuntime
import os

/// Request bodies are small (the server caps them at 16 KiB); they're buffered so a request can
/// be sent twice (refresh-and-retry, transient retries).
private let maxBufferedBody = 1 << 20

private func buffered(_ body: HTTPBody?) async throws -> HTTPBody? {
    guard let body else { return nil }
    return HTTPBody(try await Data(collecting: body, upTo: maxBufferedBody))
}

/// Bearer token on authenticated operations. On `401`, one single-flight refresh through the
/// `TokenProvider`, then one retry; a second `401` ends the session (IOS §4).
public struct AuthMiddleware: ClientMiddleware {
    /// Operations that don't take a token. Login answering `401 invalid_credentials` must not
    /// trigger a refresh.
    public static let publicOperations: Set<String> = [
        "auth_register", "auth_login", "auth_apple", "auth_refresh", "auth_forgot_password", "auth_reset_password",
        "ops_healthz", "ops_readyz",
    ]

    let tokens: any TokenProvider

    public init(tokens: any TokenProvider) {
        self.tokens = tokens
    }

    public func intercept(
        _ request: HTTPRequest, body: HTTPBody?, baseURL: URL, operationID: String,
        next: @Sendable (HTTPRequest, HTTPBody?, URL) async throws -> (HTTPResponse, HTTPBody?)
    ) async throws -> (HTTPResponse, HTTPBody?) {
        if Self.publicOperations.contains(operationID) {
            return try await next(request, body, baseURL)
        }
        guard let token = await tokens.accessToken() else { throw AppError.unauthorized }
        let body = try await buffered(body)
        var request = request
        request.headerFields[.authorization] = "Bearer \(token)"
        let first = try await next(request, body, baseURL)
        guard first.0.status == .unauthorized else { return first }

        let fresh = try await tokens.refreshAccessToken(rejected: token)
        request.headerFields[.authorization] = "Bearer \(fresh)"
        let second = try await next(request, body, baseURL)
        if second.0.status == .unauthorized {
            await tokens.sessionExpired()
        }
        return second
    }
}

extension HTTPField.Name {
    public static let idempotencyKey = HTTPField.Name("Idempotency-Key")!
}

/// Adds an `Idempotency-Key` to the writes the server deduplicates (gameplay and market, D36).
/// It sits outside the retry middleware, so a retried request reuses its key and the server
/// applies it once (IOS §4). Other writes (auth, account, friends, chat) get no key, so they're
/// never retried: replaying a refresh would trip reuse detection and end the session.
public struct IdempotencyMiddleware: ClientMiddleware {
    /// Operation-id prefixes (`<tag>_`) whose writes honour the key.
    public static let keyedTags: [String] = [
        "production_", "crafting_", "equipment_", "inventory_", "combat_", "quests_", "market_",
    ]

    public init() {}

    static func isKeyed(_ operationID: String) -> Bool {
        keyedTags.contains { operationID.hasPrefix($0) }
    }

    public func intercept(
        _ request: HTTPRequest, body: HTTPBody?, baseURL: URL, operationID: String,
        next: @Sendable (HTTPRequest, HTTPBody?, URL) async throws -> (HTTPResponse, HTTPBody?)
    ) async throws -> (HTTPResponse, HTTPBody?) {
        var request = request
        if Self.isKeyed(operationID), [.post, .put, .patch, .delete].contains(request.method),
            request.headerFields[.idempotencyKey] == nil
        {
            request.headerFields[.idempotencyKey] = UUID().uuidString.lowercased()
        }
        return try await next(request, body, baseURL)
    }
}

/// Retries transient failures (network errors, 502/503/504) of requests that are safe to
/// repeat: reads and keyed writes. At most 2 retries with backoff (IOS §4).
public struct RetryMiddleware: ClientMiddleware {
    public let delays: [Duration]

    public init(delays: [Duration] = [.milliseconds(300), .seconds(1)]) {
        self.delays = delays
    }

    static func isRepeatable(_ request: HTTPRequest) -> Bool {
        request.method == .get || request.method == .head
            || request.headerFields[.idempotencyKey] != nil
    }

    static func isTransient(_ error: any Error) -> Bool {
        guard let url = urlError(in: error) else { return false }
        return url.code != .cancelled
    }

    /// The runtime wraps transport errors in its own (internal) error type before middlewares
    /// see them, so look a few levels into the error for the `URLError`.
    static func urlError(in error: any Error, depth: Int = 0) -> URLError? {
        if let url = error as? URLError { return url }
        if let client = error as? ClientError { return urlError(in: client.underlyingError, depth: depth + 1) }
        guard depth < 3 else { return nil }
        for child in Mirror(reflecting: error).children {
            if let inner = child.value as? any Error, let url = urlError(in: inner, depth: depth + 1) {
                return url
            }
        }
        return nil
    }

    public func intercept(
        _ request: HTTPRequest, body: HTTPBody?, baseURL: URL, operationID: String,
        next: @Sendable (HTTPRequest, HTTPBody?, URL) async throws -> (HTTPResponse, HTTPBody?)
    ) async throws -> (HTTPResponse, HTTPBody?) {
        guard Self.isRepeatable(request) else {
            return try await next(request, body, baseURL)
        }
        let body = try await buffered(body)
        var attempt = 0
        while true {
            let canRetry = attempt < delays.count
            do {
                let result = try await next(request, body, baseURL)
                guard canRetry, [502, 503, 504].contains(result.0.status.code) else { return result }
            } catch where canRetry && Self.isTransient(error) {
                // fall through to the backoff
            }
            try await Task.sleep(for: delays[attempt])
            attempt += 1
        }
    }
}

/// Operation, status and duration. Never bodies, headers or query strings (tickets, tokens).
public struct LoggingMiddleware: ClientMiddleware {
    public init() {}

    public func intercept(
        _ request: HTTPRequest, body: HTTPBody?, baseURL: URL, operationID: String,
        next: @Sendable (HTTPRequest, HTTPBody?, URL) async throws -> (HTTPResponse, HTTPBody?)
    ) async throws -> (HTTPResponse, HTTPBody?) {
        let start = ContinuousClock.now
        do {
            let result = try await next(request, body, baseURL)
            let elapsed = (ContinuousClock.now - start).components
            let ms = elapsed.seconds * 1000 + elapsed.attoseconds / 1_000_000_000_000_000
            Log.network.debug(
                "\(request.method.rawValue, privacy: .public) \(operationID, privacy: .public) → \(result.0.status.code, privacy: .public) in \(ms, privacy: .public) ms"
            )
            return result
        } catch {
            Log.network.error(
                "\(request.method.rawValue, privacy: .public) \(operationID, privacy: .public) failed")
            throw error
        }
    }
}
