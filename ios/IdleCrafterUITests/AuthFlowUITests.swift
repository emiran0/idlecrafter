import XCTest

/// The signed-out screens (IOS §9). Registration is exercised by every live flow in
/// `GameFlowUITests`; login and logout are covered by the AuthFeature and Core unit tests and
/// the backend's auth tests.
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
}
