import XCTest

/// The signed-out flow (IOS §9). The live test needs the backend (see `UITest`).
final class AuthFlowUITests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func testLoginScreenAppears() {
        let app = UITest.launch()
        XCTAssertTrue(app.textFields["login.identifier"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.secureTextFields["login.password"].exists)
        app.buttons["login.register"].tap()
        XCTAssertTrue(app.textFields["register.username"].waitForExistence(timeout: 5))
    }

    @MainActor
    func testRegisterLogOutAndLogIn() throws {
        try XCTSkipUnless(UITest.liveBackend, "needs a local backend")
        let app = UITest.launch()
        let name = UITest.register(app)
        assertSignedIn(as: name, app: app)
        UITest.logOut(app)

        let identifier = app.textFields["login.identifier"]
        identifier.tap()
        identifier.typeText(name)
        app.secureTextFields["login.password"].tap()
        app.secureTextFields["login.password"].typeText(UITest.password)
        app.buttons["login.submit"].tap()
        UITest.skipVerification(app)
        assertSignedIn(as: name, app: app)
        UITest.logOut(app)
    }

    /// The profile sheet shows who's signed in.
    @MainActor
    private func assertSignedIn(as name: String, app: XCUIApplication) {
        UITest.openProfile(app)
        let row = app.staticTexts["me.username"]
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        XCTAssertTrue(row.label.contains(name), row.label)
    }
}
