import Foundation

/// What went wrong, in terms the UI can show. Server errors keep their stable `code`
/// (BACKEND §3); messages are localized here.
public enum AppError: Error, Equatable, Sendable {
    case server(code: String, status: Int, detail: String?)
    /// The session is gone (refresh failed); the app is signing out.
    case unauthorized
    case offline
    case unexpected(String)

    public var code: String? {
        switch self {
        case .server(let code, _, _): code
        case .unauthorized: "unauthorized"
        case .offline, .unexpected: nil
        }
    }

    public var message: String {
        switch self {
        case .offline:
            return String(localized: "You're offline. Check your connection and try again.", bundle: .module)
        case .unauthorized:
            return String(localized: "Your session ended. Please log in again.", bundle: .module)
        case .unexpected:
            return String(localized: "Something went wrong. Please try again.", bundle: .module)
        case .server(let code, _, let detail):
            return Self.message(for: code) ?? detail
                ?? String(localized: "Something went wrong. Please try again.", bundle: .module)
        }
    }

    private static func message(for code: String) -> String? {
        switch code {
        case "invalid_credentials":
            String(localized: "Wrong username, email or password.", bundle: .module)
        case "username_taken":
            String(localized: "That username is taken.", bundle: .module)
        case "email_taken":
            String(localized: "An account with that email already exists.", bundle: .module)
        case "invalid_username":
            String(localized: "Usernames are 3–20 characters: letters, digits and _.", bundle: .module)
        case "reserved_username":
            String(localized: "That username isn't available.", bundle: .module)
        case "invalid_email":
            String(localized: "Enter a valid email address.", bundle: .module)
        case "weak_password":
            String(localized: "Use 10–128 characters and avoid common passwords.", bundle: .module)
        case "invalid_code":
            String(localized: "That code is wrong or has expired.", bundle: .module)
        case "already_verified":
            String(localized: "Your email is already verified.", bundle: .module)
        case "rate_limited":
            String(localized: "Too many attempts. Wait a moment and try again.", bundle: .module)
        default:
            nil
        }
    }
}
