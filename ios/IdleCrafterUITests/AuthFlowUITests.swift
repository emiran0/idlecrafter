import XCTest

/// The signed-out flow. The live test needs the backend running locally
/// (`cargo run -p api`) and `IDLECRAFTER_LIVE_BACKEND=1` in the scheme's test environment.
final class AuthFlowUITests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func testLoginScreenAppears() {
        let app = XCUIApplication()
        app.launch()
        signOutIfNeeded(app)
        XCTAssertTrue(app.textFields["login.identifier"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.secureTextFields["login.password"].exists)
        app.buttons["login.register"].tap()
        XCTAssertTrue(app.textFields["register.username"].waitForExistence(timeout: 5))
    }

    @MainActor
    func testRegisterLogOutAndLogIn() throws {
        try XCTSkipUnless(
            ProcessInfo.processInfo.environment["IDLECRAFTER_LIVE_BACKEND"] == "1",
            "needs a local backend")
        let name = "ui_" + String(UUID().uuidString.prefix(8)).lowercased()
        let password = "correct horse battery staple"
        let app = XCUIApplication()
        app.launch()
        signOutIfNeeded(app)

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
        let later = app.buttons["verify.later"]
        XCTAssertTrue(later.waitForExistence(timeout: 10))
        later.tap()
        assertSignedIn(as: name, app: app)

        app.buttons["logout"].tap()
        let identifier = app.textFields["login.identifier"]
        XCTAssertTrue(identifier.waitForExistence(timeout: 10))
        identifier.tap()
        identifier.typeText(name)
        app.secureTextFields["login.password"].tap()
        app.secureTextFields["login.password"].typeText(password)
        app.buttons["login.submit"].tap()
        assertSignedIn(as: name, app: app)
    }

    /// `.newPassword` fields offer "Use Strong Password?"; a test types its own.
    @MainActor
    private func typeNewPassword(_ text: String, into field: XCUIElement, app: XCUIApplication) {
        field.tap()
        let close = app.buttons["xmark"]
        if close.waitForExistence(timeout: 2) {
            close.tap()
            field.tap()
        }
        field.typeText(text)
    }

    /// A session left by an earlier run: skip the verify sheet, then log out.
    @MainActor
    private func signOutIfNeeded(_ app: XCUIApplication) {
        if app.buttons["verify.later"].waitForExistence(timeout: 3) {
            app.buttons["verify.later"].tap()
        }
        if app.buttons["logout"].waitForExistence(timeout: 3) {
            app.buttons["logout"].tap()
        }
    }

    @MainActor
    private func assertSignedIn(as name: String, app: XCUIApplication) {
        let row = app.staticTexts["me.username"]
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        XCTAssertTrue(row.label.contains(name), row.label)
    }
}
