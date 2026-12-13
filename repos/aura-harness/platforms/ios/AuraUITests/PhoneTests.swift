import XCTest

/// The phone app on a simulator: the sign-in screen; signing in with zID
/// against a stub zauth and aura-api (`aura-ios-stubs`, in this process),
/// kept in the Keychain; and the demo's channel (`--demo`): open it,
/// answer an approval, send a message, stop the coordinator, go back.
///
/// Every query is made in the app's own window (`screen`), so a key of
/// the keyboard (its return key is "Send" in the composer) never matches
/// a control of the app.
final class PhoneTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    func testSignInScreenHasItsFields() {
        let app = XCUIApplication()
        app.launch()
        let screen = window(app)
        XCTAssertTrue(screen.buttons["Sign in"].waitForExistence(timeout: 60))
        XCTAssertTrue(screen.textFields["Email"].exists)
        XCTAssertTrue(screen.secureTextFields["Password"].exists)
    }

    func testDemoChannelFlow() {
        let app = XCUIApplication()
        app.launchArguments = ["--demo"]
        app.launch()
        let screen = window(app)

        let engineering = screen.buttons["Engineering"]
        XCTAssertTrue(engineering.waitForExistence(timeout: 60))
        engineering.tap()

        let allow = screen.buttons["Allow"]
        XCTAssertTrue(allow.waitForExistence(timeout: 10))
        allow.tap()
        XCTAssertTrue(gone(allow))

        let composer = screen.textFields["Message"]
        XCTAssertTrue(composer.waitForExistence(timeout: 10))
        composer.tap()
        composer.typeText("Hello from the phone")
        screen.buttons["Send"].tap()
        XCTAssertNotEqual(composer.value as? String, "Hello from the phone")

        let stop = screen.buttons["Stop"]
        XCTAssertTrue(stop.exists)
        stop.tap()
        XCTAssertTrue(gone(stop))

        screen.buttons["Back"].tap()
        XCTAssertTrue(screen.buttons["Design"].waitForExistence(timeout: 10))
    }

    /// Sign in with zID (OPAQUE through `aura-auth-zid`) and reach the
    /// desktop of the same identity; relaunch, and the sign-in is read back
    /// from the Keychain's `zid-session` item (nothing else outlives the
    /// app); sign out, relaunch, and it is gone.
    func testZidSignInIsKeptInTheKeychain() throws {
        let stubs = try Stubs.start()
        let app = XCUIApplication()
        app.launchEnvironment = ["AURA_API_URL": stubs.api, "AURA_ZAUTH_URL": stubs.zauth]
        app.launch()
        signOutOfAnEarlierRun(window(app))

        signIn(window(app), email: stubs.email, password: stubs.password)
        XCTAssertTrue(window(app).buttons[stubs.channel].waitForExistence(timeout: 30),
                      "signed in, on the desktop's channels")

        app.terminate()
        app.launch()
        let kept = window(app)
        XCTAssertTrue(kept.buttons[stubs.channel].waitForExistence(timeout: 30),
                      "the sign-in is read back from the Keychain")
        XCTAssertFalse(kept.buttons["Sign in"].exists)
        kept.buttons["Back"].tap()
        let signOut = kept.buttons["Sign out"]
        XCTAssertTrue(signOut.waitForExistence(timeout: 10))
        XCTAssertTrue(kept.buttons[stubs.desktop].exists)
        signOut.tap()
        XCTAssertTrue(kept.buttons["Sign in"].waitForExistence(timeout: 10))

        app.terminate()
        app.launch()
        let forgotten = window(app)
        XCTAssertTrue(forgotten.buttons["Sign in"].waitForExistence(timeout: 60))
        XCTAssertFalse(forgotten.buttons[stubs.channel].waitForExistence(timeout: 5),
                       "signing out deleted the Keychain item")
    }

    /// The app's own window, where its controls are.
    private func window(_ app: XCUIApplication) -> XCUIElement {
        app.windows.element(boundBy: 0)
    }

    private func signIn(_ screen: XCUIElement, email: String, password: String) {
        let emailField = screen.textFields["Email"]
        XCTAssertTrue(emailField.waitForExistence(timeout: 60))
        emailField.tap()
        emailField.typeText(email)
        let passwordField = screen.secureTextFields["Password"]
        passwordField.tap()
        passwordField.typeText(password)
        screen.buttons["Sign in"].tap()
    }

    /// Sign out of a sign-in an earlier run on this simulator left in the
    /// Keychain, so the test starts on the sign-in screen.
    private func signOutOfAnEarlierRun(_ screen: XCUIElement) {
        if screen.textFields["Email"].waitForExistence(timeout: 30) {
            return
        }
        let back = screen.buttons["Back"]
        if back.exists {
            back.tap()
        }
        let signOut = screen.buttons["Sign out"]
        XCTAssertTrue(signOut.waitForExistence(timeout: 10))
        signOut.tap()
    }

    /// Whether `element` goes away within ten seconds.
    private func gone(_ element: XCUIElement) -> Bool {
        let missing = NSPredicate(format: "exists == false")
        let expectation = XCTNSPredicateExpectation(predicate: missing, object: element)
        return XCTWaiter().wait(for: [expectation], timeout: 10) == .completed
    }
}

/// The stub zauth and aura-api of this process, as `aura_stubs_start`
/// describes them.
private struct Stubs: Decodable {
    let api: String
    let zauth: String
    let email: String
    let password: String
    let desktop: String
    let channel: String

    static func start() throws -> Stubs {
        let described = String(cString: aura_stubs_start())
        return try JSONDecoder().decode(Stubs.self, from: Data(described.utf8))
    }
}
