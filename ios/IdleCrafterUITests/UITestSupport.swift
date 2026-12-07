import XCTest

/// Shared steps for the live UI tests. They need the backend on localhost:8080, started with
/// `ios/scripts/ui-backend.sh` (fast clock, D45), and `IDLECRAFTER_LIVE_BACKEND=1` in the test
/// runner's environment (`TEST_RUNNER_IDLECRAFTER_LIVE_BACKEND=1` for xcodebuild).
enum UITest {
    static var liveBackend: Bool {
        ProcessInfo.processInfo.environment["IDLECRAFTER_LIVE_BACKEND"] == "1"
    }

    static let password = "correct horse battery staple"

    @MainActor
    static func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments += ["-uitest-no-tips", "-uitest-signed-out"]
        app.launch()
        return app
    }

    /// Registers a fresh player and lands on Home. Returns the username.
    @MainActor
    @discardableResult
    static func register(_ app: XCUIApplication) -> String {
        let name = "ui_" + String(UUID().uuidString.prefix(8)).lowercased()
        app.buttons["login.register"].tap()
        let username = app.textFields["register.username"]
        XCTAssertTrue(username.waitForExistence(timeout: 5))
        username.tap()
        username.typeText(name)
        app.textFields["register.email"].tap()
        app.textFields["register.email"].typeText("\(name)@example.com")
        typeNewPassword(password, into: app.secureTextFields["register.password"], app: app)
        app.buttons["register.submit"].tap()
        // New accounts are unverified: the verify sheet opens; "Later" skips it (D22).
        skipVerification(app)
        XCTAssertTrue(app.tabBars.buttons["Home"].waitForExistence(timeout: 15))
        return name
    }

    /// Unverified players are offered the verify sheet once, when the signed-in app has loaded
    /// their account (a network round trip, slow on CI). Wait for it generously, then skip it.
    /// The app never shows it over a sheet the player opened, so a late offer can't get in the
    /// way afterwards either.
    @MainActor
    static func skipVerification(_ app: XCUIApplication) {
        let later = app.buttons["verify.later"]
        if later.waitForExistence(timeout: 20) {
            later.tap()
            let gone = NSPredicate(format: "exists == false")
            _ = XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: gone, object: later)], timeout: 10)
        }
    }

    /// `.newPassword` fields offer "Use Strong Password?"; a test types its own.
    @MainActor
    static func typeNewPassword(_ text: String, into field: XCUIElement, app: XCUIApplication) {
        field.tap()
        let close = app.buttons["xmark"]
        if close.waitForExistence(timeout: 2) {
            close.tap()
            field.tap()
        }
        field.typeText(text)
    }

    @MainActor
    static func openProfile(_ app: XCUIApplication) {
        app.tabBars.buttons["Home"].tap()
        let profile = app.buttons["profile"]
        XCTAssertTrue(profile.waitForExistence(timeout: 10))
        profile.tap()
    }

    @MainActor
    static func logOut(_ app: XCUIApplication) {
        let logout = app.buttons["logout"]
        scrollTo(logout, in: app)
        logout.tap()
        XCTAssertTrue(app.textFields["login.identifier"].waitForExistence(timeout: 10))
    }

    /// Swipes up until `element` is on screen (lists load lazily).
    @MainActor
    static func scrollTo(_ element: XCUIElement, in app: XCUIApplication, attempts: Int = 10) {
        for _ in 0..<attempts {
            if element.exists && element.isHittable { return }
            app.swipeUp()
        }
        XCTAssertTrue(element.waitForExistence(timeout: 2), "\(element) not found")
    }

    /// Taps `element` once it exists and is enabled (a button waiting on a timer or a sync).
    @MainActor
    static func tapWhenReady(_ element: XCUIElement, timeout: TimeInterval) {
        let enabled = NSPredicate(format: "exists == true AND isEnabled == true AND isHittable == true")
        let exp = XCTNSPredicateExpectation(predicate: enabled, object: element)
        XCTAssertEqual(XCTWaiter().wait(for: [exp], timeout: timeout), .completed, "\(element) never became tappable")
        element.tap()
    }

    /// Home's quest card shows "Claim reward" once the goals are met.
    @MainActor
    static func claimQuest(_ app: XCUIApplication, timeout: TimeInterval) {
        app.tabBars.buttons["Home"].tap()
        let claim = app.buttons["quest.claim"]
        tapWhenReady(claim, timeout: timeout)
        // The card moves on to the next quest.
        let gone = NSPredicate(format: "exists == false")
        _ = XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: gone, object: claim)], timeout: 10)
    }

    /// Opens a category in the Skills tab (from its root).
    @MainActor
    static func openSkill(_ key: String, app: XCUIApplication) {
        let tab = app.tabBars.buttons["Skills"]
        tab.tap()
        tab.tap()  // a second tap pops to the root
        let row = app.buttons["skills.category.\(key)"]
        scrollTo(row, in: app)
        row.tap()
    }
}
