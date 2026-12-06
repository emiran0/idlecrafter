import Core
import Foundation
import Testing

@testable import IdleCrafter

struct AppConfigurationTests {
    /// The build configuration's xcconfig reaches Info.plist and parses (IOS §3).
    @Test func infoPlistHasTheAPIBaseURL() throws {
        let env = try AppEnvironment.load(from: Bundle.main.infoDictionary ?? [:])
        #expect(["http", "https"].contains(env.apiBaseURL.scheme))
        #expect(["Local", "Staging", "Prod"].contains(env.configuration))
    }

    /// Plain HTTP is allowed only to local hosts, and only in the Local configuration.
    @Test func noBroadATSExceptions() {
        let ats = Bundle.main.infoDictionary?["NSAppTransportSecurity"] as? [String: Any] ?? [:]
        #expect(ats["NSAllowsArbitraryLoads"] == nil)
        if let env = try? AppEnvironment.load(from: Bundle.main.infoDictionary ?? [:]), env.configuration != "Local" {
            #expect(ats.isEmpty)
        }
    }

    /// The offline icon seed ships in the bundle.
    @Test func iconSeedIsBundled() {
        let pngs = Bundle.main.urls(forResourcesWithExtension: "png", subdirectory: nil) ?? []
        #expect(pngs.count > 10)
    }
}
