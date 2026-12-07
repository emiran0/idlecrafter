import Foundation

/// Where the app talks to. Read from Info.plist, which gets the values from the build
/// configuration's `.xcconfig` (IOS §3). Nothing is hard-coded in Swift.
public struct AppEnvironment: Sendable, Equatable {
    public static let apiBaseURLKey = "ICAPIBaseURL"
    public static let configurationKey = "ICConfiguration"

    public let apiBaseURL: URL
    /// `Local`, `Staging` or `Prod`.
    public let configuration: String

    public init(apiBaseURL: URL, configuration: String) {
        self.apiBaseURL = apiBaseURL
        self.configuration = configuration
    }

    public enum LoadError: Error, Equatable {
        case missing(String)
        case invalidURL(String)
    }

    public static func load(from info: [String: Any]) throws(LoadError) -> AppEnvironment {
        guard let raw = info[apiBaseURLKey] as? String, !raw.isEmpty else {
            throw .missing(apiBaseURLKey)
        }
        guard let url = URL(string: raw), let scheme = url.scheme, ["http", "https"].contains(scheme),
              url.host() != nil
        else {
            throw .invalidURL(raw)
        }
        let configuration = info[configurationKey] as? String ?? "Unknown"
        return AppEnvironment(apiBaseURL: url, configuration: configuration)
    }

    /// `ws://` or `wss://` for the same host.
    public var webSocketBaseURL: URL {
        var c = URLComponents(url: apiBaseURL, resolvingAgainstBaseURL: false) ?? URLComponents()
        c.scheme = c.scheme == "https" ? "wss" : "ws"
        return c.url ?? apiBaseURL
    }
}
