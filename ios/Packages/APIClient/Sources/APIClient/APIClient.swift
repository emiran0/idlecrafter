import Core
import Foundation
import OpenAPIRuntime
import OpenAPIURLSession

/// Builds the generated `Client` with the app's middlewares (outermost first):
/// logging → idempotency key → retry → auth.
public enum APIFactory {
    public static func client(
        environment: AppEnvironment, tokens: any TokenProvider, session: URLSession = .shared
    ) -> Client {
        client(
            serverURL: environment.apiBaseURL,
            transport: URLSessionTransport(configuration: .init(session: session)),
            tokens: tokens
        )
    }

    public static func client(
        serverURL: URL, transport: any ClientTransport, tokens: any TokenProvider,
        retryDelays: [Duration] = [.milliseconds(300), .seconds(1)]
    ) -> Client {
        Client(
            serverURL: serverURL,
            configuration: Configuration(dateTranscoder: LenientISO8601()),
            transport: transport,
            middlewares: [
                LoggingMiddleware(),
                IdempotencyMiddleware(),
                RetryMiddleware(delays: retryDelays),
                AuthMiddleware(tokens: tokens),
            ]
        )
    }
}

/// RFC 3339 with or without fractional seconds (the server sends both).
public struct LenientISO8601: DateTranscoder {
    public init() {}

    public func encode(_ date: Date) throws -> String {
        date.formatted(.iso8601)
    }

    public func decode(_ string: String) throws -> Date {
        if let d = try? Date(string, strategy: .iso8601.year().month().day().time(includingFractionalSeconds: true)) {
            return d
        }
        if let d = try? Date(string, strategy: .iso8601) {
            return d
        }
        throw DecodingError.dataCorrupted(.init(codingPath: [], debugDescription: "bad date \(string)"))
    }
}

extension AppError {
    /// From a problem+json body.
    public init(_ problem: Components.Schemas.Problem) {
        self = .server(code: problem.code, status: Int(problem.status), detail: problem.detail)
    }

    /// A status the spec doesn't list for this operation. Any operation can be refused for
    /// asking too often or while the server is busy, so those keep their meaning.
    public static func undocumented(_ status: Int) -> AppError {
        let code = switch status {
        case 429: "rate_limited"
        case 502, 503, 504: "unavailable"
        default: "http_\(status)"
        }
        return .server(code: code, status: status, detail: nil)
    }

    /// Any thrown error: `AppError` passes through, a cancelled request is `.cancelled`, other
    /// network failures become `.offline`.
    public init(_ error: any Error) {
        if let e = error as? AppError {
            self = e
            return
        }
        let underlying = (error as? ClientError)?.underlyingError ?? error
        if let e = underlying as? AppError {
            self = e
        } else if underlying is CancellationError || RetryMiddleware.urlError(in: underlying)?.code == .cancelled {
            self = .cancelled
        } else if RetryMiddleware.urlError(in: underlying) != nil {
            self = .offline
        } else {
            self = .unexpected(String(describing: type(of: underlying)))
        }
    }
}

extension Credentials {
    public init(_ pair: Components.Schemas.TokenPair) {
        self.init(
            userID: UUID(uuidString: pair.userId) ?? UUID(),
            accessToken: pair.accessToken,
            refreshToken: pair.refreshToken,
            accessExpiresAt: pair.accessExpiresAt,
            refreshExpiresAt: pair.refreshExpiresAt
        )
    }
}
