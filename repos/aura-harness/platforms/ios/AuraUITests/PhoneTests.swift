import XCTest

/// The phone app on a simulator: the sign-in screen, and the demo's
/// channel (`--demo`): open it, answer an approval, send a message, stop
/// the coordinator, go back.
final class PhoneTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    func testSignInScreenHasItsFields() {
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.buttons["Sign in"].waitForExistence(timeout: 60))
        XCTAssertTrue(app.textFields["Email"].exists)
        XCTAssertTrue(app.secureTextFields["Password"].exists)
    }

    func testDemoChannelFlow() {
        let app = XCUIApplication()
        app.launchArguments = ["--demo"]
        app.launch()

        let engineering = app.buttons["Engineering"]
        XCTAssertTrue(engineering.waitForExistence(timeout: 60))
        engineering.tap()

        let allow = app.buttons["Allow"]
        XCTAssertTrue(allow.waitForExistence(timeout: 10))
        allow.tap()
        XCTAssertTrue(gone(allow))

        let composer = app.textFields["Message"]
        XCTAssertTrue(composer.waitForExistence(timeout: 10))
        composer.tap()
        composer.typeText("Hello from the phone")
        app.buttons["Send"].tap()
        XCTAssertNotEqual(composer.value as? String, "Hello from the phone")

        let stop = app.buttons["Stop"]
        XCTAssertTrue(stop.exists)
        stop.tap()
        XCTAssertTrue(gone(stop))

        app.buttons["Back"].tap()
        XCTAssertTrue(app.buttons["Design"].waitForExistence(timeout: 10))
    }

    /// Whether `element` goes away within ten seconds.
    private func gone(_ element: XCUIElement) -> Bool {
        let missing = NSPredicate(format: "exists == false")
        let expectation = XCTNSPredicateExpectation(predicate: missing, object: element)
        return XCTWaiter().wait(for: [expectation], timeout: 10) == .completed
    }
}
