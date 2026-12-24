import Foundation

/// What went wrong, in terms the UI can show. Server errors keep their stable `code`
/// (BACKEND §3); messages are localized here.
public enum AppError: Error, Equatable, Sendable {
    case server(code: String, status: Int, detail: String?)
    /// The session is gone (refresh failed); the app is signing out.
    case unauthorized
    case offline
    case unexpected(String)
    /// The request was dropped by the app itself (its screen went away): nothing went wrong.
    case cancelled

    /// What to show the player, if anything: a dropped request is no news.
    public var shown: String? { self == .cancelled ? nil : message }

    public var code: String? {
        switch self {
        case .server(let code, _, _): code
        case .unauthorized: "unauthorized"
        case .offline, .unexpected, .cancelled: nil
        }
    }

    public var message: String {
        switch self {
        case .offline:
            return String(localized: "You're offline. Check your connection and try again.", bundle: .module)
        case .unauthorized:
            return String(localized: "Your session ended. Please log in again.", bundle: .module)
        case .unexpected, .cancelled:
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
        case "unavailable":
            String(localized: "The server is busy. Please try again in a moment.", bundle: .module)
        case "insufficient_items":
            String(localized: "You don't have enough of the items needed.", bundle: .module)
        case "insufficient_gold":
            String(localized: "You don't have enough gold.", bundle: .module)
        case "insufficient_quantity":
            String(localized: "Not that many are left.", bundle: .module)
        case "not_enough_energy":
            String(localized: "Not enough energy. Eat a meal first.", bundle: .module)
        case "level_too_low":
            String(localized: "Your level is too low for that.", bundle: .module)
        case "not_craftable":
            String(localized: "That can't be crafted.", bundle: .module)
        case "max_instances":
            String(localized: "You already have as many of those as you can.", bundle: .module)
        case "wrong_tier":
            String(localized: "That needs a different tier.", bundle: .module)
        case "queue_full":
            String(localized: "This station's queue is full.", bundle: .module)
        case "station_tier_too_low":
            String(localized: "This station's tier is too low for that recipe.", bundle: .module)
        case "wrong_kind":
            String(localized: "That can't be used this way.", bundle: .module)
        case "untradable":
            String(localized: "That item can't be traded or sold.", bundle: .module)
        case "not_consumable":
            String(localized: "That item can't be used.", bundle: .module)
        case "max_level":
            String(localized: "Already at the maximum level.", bundle: .module)
        case "locked":
            String(localized: "That's still locked.", bundle: .module)
        case "quest_locked":
            String(localized: "That quest isn't open yet.", bundle: .module)
        case "quest_already_claimed":
            String(localized: "You already claimed that reward.", bundle: .module)
        case "objective_incomplete":
            String(localized: "The quest isn't finished yet.", bundle: .module)
        case "not_ready":
            String(localized: "It isn't ready yet.", bundle: .module)
        case "not_found":
            String(localized: "That no longer exists.", bundle: .module)
        case "unknown_content":
            String(localized: "The game data changed. Pull to refresh.", bundle: .module)
        case "invalid_quantity":
            String(localized: "Enter a valid quantity.", bundle: .module)
        case "overflow":
            String(localized: "That number is too large.", bundle: .module)
        case "not_equipped":
            String(localized: "That isn't equipped.", bundle: .module)
        case "instance_in_use":
            String(localized: "Unequip or disable it, and wait for its queue to finish, first.", bundle: .module)
        case "price_out_of_range":
            String(localized: "That price is out of range.", bundle: .module)
        case "email_not_verified":
            String(localized: "Verify your email first.", bundle: .module)
        case "account_suspended":
            String(localized: "This account is suspended.", bundle: .module)
        case "chat_muted":
            String(localized: "You can't send chat messages right now.", bundle: .module)
        case "market_frozen":
            String(localized: "Your market access is frozen.", bundle: .module)
        case "listing_not_found":
            String(localized: "That listing is gone.", bundle: .module)
        case "listing_unavailable":
            String(localized: "That listing was just sold or closed.", bundle: .module)
        case "cannot_buy_own":
            String(localized: "You can't buy your own listing.", bundle: .module)
        case "invalid_listing":
            String(localized: "That listing isn't valid.", bundle: .module)
        case "user_not_found":
            String(localized: "No player with that name.", bundle: .module)
        case "cannot_friend_self":
            String(localized: "You can't add yourself.", bundle: .module)
        case "already_friends":
            String(localized: "You're already friends.", bundle: .module)
        case "request_exists":
            String(localized: "A request is already pending.", bundle: .module)
        case "friend_limit":
            String(localized: "The friend list is full.", bundle: .module)
        case "pending_limit":
            String(localized: "You have too many pending requests.", bundle: .module)
        case "request_not_found":
            String(localized: "That request is gone.", bundle: .module)
        case "not_friends":
            String(localized: "You aren't friends.", bundle: .module)
        case "empty_message":
            String(localized: "Type a message first.", bundle: .module)
        case "message_too_long":
            String(localized: "That message is too long.", bundle: .module)
        case "cannot_mute_self":
            String(localized: "You can't mute yourself.", bundle: .module)
        case "mute_limit":
            String(localized: "Your mute list is full.", bundle: .module)
        case "message_not_found":
            String(localized: "That message is gone.", bundle: .module)
        case "cannot_report_own":
            String(localized: "You can't report your own message.", bundle: .module)
        case "already_reported":
            String(localized: "You already reported that message.", bundle: .module)
        case "note_too_long":
            String(localized: "That note is too long.", bundle: .module)
        case "apple_invalid":
            String(localized: "Apple sign-in didn't work. Please start it again.", bundle: .module)
        case "apple_unavailable":
            String(localized: "Sign in with Apple isn't available right now.", bundle: .module)
        case "apple_email_missing":
            String(localized: "Apple didn't share a verified email. Create an account with an email instead.", bundle: .module)
        case "apple_required":
            String(localized: "Confirm this with Sign in with Apple.", bundle: .module)
        case "apple_mismatch":
            String(localized: "That's a different Apple account from the one you play with.", bundle: .module)
        case "wrong_password":
            String(localized: "That password is wrong.", bundle: .module)
        default:
            nil
        }
    }
}
