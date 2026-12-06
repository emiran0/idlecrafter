import Core
import Foundation
import Testing

/// Runs in the app host: the simulator Keychain needs an app (package test bundles have none).
struct KeychainStoreTests {
    @Test func roundTripAndAccessibility() throws {
        let service = "idlecrafter.tests.\(UUID().uuidString)"
        let k = KeychainStore(service: service)
        #expect(try k.read("x") == nil)
        try k.write(Data("one".utf8), for: "x")
        try k.write(Data("two".utf8), for: "x")
        #expect(try k.read("x") == Data("two".utf8))

        // Stored as this-device-only, readable after first unlock (SECURITY §5).
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: "x",
            kSecReturnAttributes as String: true,
        ]
        var out: CFTypeRef?
        #expect(SecItemCopyMatching(query as CFDictionary, &out) == errSecSuccess)
        let attrs = out as? [String: Any]
        #expect(attrs?[kSecAttrAccessible as String] as? String == kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly as String)

        try k.delete("x")
        #expect(try k.read("x") == nil)
        try k.delete("x")
    }

    /// A signed-in session survives a relaunch through the real Keychain and is gone after sign-out.
    @MainActor @Test func sessionLivesOnlyInTheKeychain() throws {
        let store = KeychainStore(service: "idlecrafter.tests.\(UUID().uuidString)")
        let auth = AuthStore(store: store)
        let (access, refresh) = ("acc-\(UUID().uuidString)", "ref-\(UUID().uuidString)")
        let creds = Credentials(
            userID: UUID(), accessToken: access, refreshToken: refresh,
            accessExpiresAt: .now.addingTimeInterval(60), refreshExpiresAt: .now.addingTimeInterval(600))
        try auth.signIn(creds)
        #expect(AuthStore(store: store).currentCredentials == creds)
        // Nothing token-like in UserDefaults.
        let defaults = UserDefaults.standard.dictionaryRepresentation().description
        #expect(!defaults.contains(access) && !defaults.contains(refresh))
        auth.signOut()
        #expect(AuthStore(store: store).currentCredentials == nil)
    }
}
