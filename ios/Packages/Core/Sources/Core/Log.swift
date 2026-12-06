import Foundation
import os

/// `os.Logger` per area. Never `print`; mark user data `privacy: .private` (SECURITY §5).
public enum Log {
    public static let subsystem = Bundle.main.bundleIdentifier ?? "idlecrafter"

    public static let auth = Logger(subsystem: subsystem, category: "auth")
    public static let network = Logger(subsystem: subsystem, category: "network")
    public static let content = Logger(subsystem: subsystem, category: "content")
    public static let assets = Logger(subsystem: subsystem, category: "assets")
    public static let realtime = Logger(subsystem: subsystem, category: "realtime")
}
