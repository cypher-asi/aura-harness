import XCTest

final class ChannelTests: XCTestCase {
    func testNativeChatAndChannelNavigation() {
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.buttons["Connect"].waitForExistence(timeout: 30))
        app.terminate()

        app.launchArguments = ["--demo"]
        app.launch()
        let engineering = app.buttons["Engineering"]
        XCTAssertTrue(engineering.waitForExistence(timeout: 30))
        engineering.tap()
        app.buttons["Chats"].tap()
        engineering.tap()
        app.buttons["Settings"].tap()
        app.buttons["Usage"].tap()
        app.buttons["Back"].tap()

        let composer = app.textViews["Message"]
        composer.tap()
        composer.typeText("Mobile draft")
        app.buttons["Message tools"].tap()
        app.buttons["Add photo or file"].tap()
        XCTAssertTrue(app.buttons["Photo library"].exists)
        XCTAssertTrue(app.buttons["Browse files"].exists)
        app.buttons["Cancel"].tap()
        app.buttons["Done"].tap()
        XCTAssertEqual(composer.value as? String, "Mobile draft")
        app.buttons["Send"].tap()
        XCTAssertTrue(app.staticTexts["You: Mobile draft"].waitForExistence(timeout: 10))
    }
}
