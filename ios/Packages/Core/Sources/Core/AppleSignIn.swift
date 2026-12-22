import AuthenticationServices
import CryptoKit
import Foundation

/// What Sign in with Apple hands us, for the server to check (D59). Never stored.
public struct AppleCredential: Equatable, Sendable {
    public let identityToken: String
    /// The random value whose hash is inside the token, so it can't be replayed.
    public let nonce: String
    /// One-time code; the server uses it to end the app's access when the account is deleted.
    public let authorizationCode: String

    public init(identityToken: String, nonce: String, authorizationCode: String) {
        self.identityToken = identityToken
        self.nonce = nonce
        self.authorizationCode = authorizationCode
    }
}

/// One Apple sign-in: prepares the request and reads the answer.
public struct AppleSignIn: Sendable {
    public let nonce: String

    public init() {
        // The system generator is cryptographically secure.
        nonce = (0..<32).map { _ in Self.hex(UInt8.random(in: .min ... .max)) }.joined()
    }

    /// What goes into the request (and comes back in the token): the hash, never the nonce.
    public var hashedNonce: String {
        SHA256.hash(data: Data(nonce.utf8)).map(Self.hex).joined()
    }

    public func prepare(_ request: ASAuthorizationAppleIDRequest) {
        request.requestedScopes = [.email]
        request.nonce = hashedNonce
    }

    /// Throws if Apple's answer lacks something the server needs.
    public func credential(from apple: ASAuthorizationAppleIDCredential) throws -> AppleCredential {
        guard let token = apple.identityToken.flatMap({ String(data: $0, encoding: .utf8) }),
              let code = apple.authorizationCode.flatMap({ String(data: $0, encoding: .utf8) })
        else { throw AppError.server(code: "apple_invalid", status: 403, detail: nil) }
        return AppleCredential(identityToken: token, nonce: nonce, authorizationCode: code)
    }

    /// `nil` when the player closed Apple's sheet: nothing to report.
    public static func error(_ error: any Error) -> AppError? {
        if let known = error as? AppError { return known }
        if (error as? ASAuthorizationError)?.code == .canceled { return nil }
        return .server(code: "apple_invalid", status: 403, detail: nil)
    }

    private static func hex(_ byte: UInt8) -> String {
        let s = String(byte, radix: 16)
        return s.count == 1 ? "0" + s : s
    }
}
