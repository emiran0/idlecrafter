import Foundation

/// The signed-in session's tokens. Stored only in the Keychain (IOS §7).
public struct Credentials: Codable, Sendable, Equatable, CustomStringConvertible,
    CustomDebugStringConvertible
{
    public let userID: UUID
    public let accessToken: String
    public let refreshToken: String
    public let accessExpiresAt: Date
    public let refreshExpiresAt: Date

    public init(
        userID: UUID, accessToken: String, refreshToken: String, accessExpiresAt: Date,
        refreshExpiresAt: Date
    ) {
        self.userID = userID
        self.accessToken = accessToken
        self.refreshToken = refreshToken
        self.accessExpiresAt = accessExpiresAt
        self.refreshExpiresAt = refreshExpiresAt
    }

    /// Never prints the tokens.
    public var description: String { "Credentials(user: \(userID), tokens: redacted)" }
    public var debugDescription: String { description }
}
