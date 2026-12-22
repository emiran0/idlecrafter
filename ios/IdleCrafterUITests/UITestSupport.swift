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
        app.launchArguments += [
            "-uitest-no-tips", "-uitest-signed-out", "-uitest-no-verify-offer", "-uitest-no-password-autofill",
        ]
        app.launch()
        return app
    }

    /// A button of the game's own tab bar.
    @MainActor
    static func tab(_ name: String, _ app: XCUIApplication) -> XCUIElement { app.buttons["tab.\(name)"] }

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
        // A plain field under `-uitest-no-password-autofill` (no strong-password panel).
        let password = app.textFields["register.password"]
        password.tap()
        password.typeText(Self.password)
        app.buttons["register.submit"].tap()
        // New accounts are unverified, but `-uitest-no-verify-offer` keeps the verify sheet away.
        XCTAssertTrue(tab("home", app).waitForExistence(timeout: 15))
        return name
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
        tab("home", app).tap()
        let claim = app.buttons["quest.claim"]
        tapWhenReady(claim, timeout: timeout)
        // The card moves on to the next quest.
        let gone = NSPredicate(format: "exists == false")
        _ = XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: gone, object: claim)], timeout: 10)
    }

    /// Opens a category in the Skills tab (from its root).
    @MainActor
    static func openSkill(_ key: String, app: XCUIApplication) {
        let tab = tab("skills", app)
        tab.tap()
        tab.tap()  // a second tap pops to the root
        let row = app.buttons["skills.category.\(key)"]
        scrollTo(row, in: app)
        row.tap()
    }
}
