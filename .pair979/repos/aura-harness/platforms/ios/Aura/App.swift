import UIKit
import QuartzCore

// The iPhone host of the AURA phone app. The app itself is Rust
// (`aura-mobile`, through `aura-ios`'s C ABI in Bridge.h): it lays out and
// draws every frame into the Metal layer. UIKit gives it what only UIKit
// has: the window, the safe area, the keyboard, lifecycle, and real
// controls laid over the drawn ones, so VoiceOver, text entry and UI tests
// work as they do in any app.

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    var window: UIWindow?

    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?
    ) -> Bool {
        let window = UIWindow(frame: UIScreen.main.bounds)
        window.rootViewController = AuraController()
        self.window = window
        window.makeKeyAndVisible()
        return true
    }

    func applicationDidBecomeActive(_ application: UIApplication) {
        (window?.rootViewController as? AuraController)?.setForeground(true)
    }

    func applicationWillResignActive(_ application: UIApplication) {
        (window?.rootViewController as? AuraController)?.setForeground(false)
    }
}

/// The view frames are drawn into.
private final class MetalView: UIView {
    override class var layerClass: AnyClass { CAMetalLayer.self }
}

/// A control of the frame, as `aura_controls` lists it.
private struct Control: Decodable {
    let key: String
    let label: String
    let x: CGFloat
    let y: CGFloat
    let w: CGFloat
    let h: CGFloat
    let kind: String
    let field: Int32
    let secure: Bool
    var frame: CGRect { CGRect(x: x, y: y, width: w, height: h) }
}

/// A clear button over a drawn one.
private final class KeyedButton: UIButton {
    var key = ""
}

private enum FieldNumber {
    static let email: Int32 = 0
    static let password: Int32 = 1
    static let composer: Int32 = 2
}

final class AuraController: UIViewController, UITextFieldDelegate {
    private let canvas = MetalView()
    private var handle: UnsafeMutableRawPointer?
    private var clock: CADisplayLink?
    private var attached = false
    private var keyboard: CGFloat = 0
    private var buttons: [String: KeyedButton] = [:]
    private var fields: [Int32: UITextField] = [:]

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(red: 0x19 / 255, green: 0x19 / 255, blue: 0x19 / 255, alpha: 1)
        canvas.frame = view.bounds
        canvas.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(canvas)
        let (api, zauth) = origins()
        let demo = ProcessInfo.processInfo.arguments.contains("--demo")
        handle = api.withCString { api in zauth.withCString { aura_create(api, $0, demo) } }
        canvas.addGestureRecognizer(UIPanGestureRecognizer(target: self, action: #selector(pan(_:))))
        canvas.addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tap(_:))))
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(keyboardMoved(_:)),
                           name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
        center.addObserver(self, selector: #selector(keyboardMoved(_:)),
                           name: UIResponder.keyboardWillHideNotification, object: nil)
        let clock = CADisplayLink(target: self, selector: #selector(tick))
        clock.add(to: .main, forMode: .common)
        self.clock = clock
    }

    /// aura-api's origin and zauth's; empty is the production one. A Debug
    /// build also takes them from its launch environment, which only Xcode
    /// and XCTest set: the UI tests point it at their stubs.
    private func origins() -> (String, String) {
        let api = Bundle.main.object(forInfoDictionaryKey: "AuraApiURL") as? String ?? ""
        #if DEBUG
        let environment = ProcessInfo.processInfo.environment
        return (environment["AURA_API_URL"] ?? api, environment["AURA_ZAUTH_URL"] ?? "")
        #else
        return (api, "")
        #endif
    }

    deinit {
        clock?.invalidate()
        aura_destroy(handle)
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        guard let layer = canvas.layer as? CAMetalLayer else { return }
        let scale = view.window?.screen.scale ?? UIScreen.main.scale
        layer.contentsScale = scale
        let size = CGSize(width: canvas.bounds.width * scale, height: canvas.bounds.height * scale)
        layer.drawableSize = size
        if !attached && size.width > 0 && size.height > 0 {
            attached = aura_attach_layer(handle, Unmanaged.passUnretained(layer).toOpaque(),
                                         UInt32(size.width), UInt32(size.height))
        }
    }

    func setForeground(_ foreground: Bool) {
        aura_set_foreground(handle, foreground)
        clock?.isPaused = !foreground
    }

    /// A frame when one is due, and the controls over it when it moved.
    @objc private func tick() {
        let bounds = view.bounds
        let scale = view.window?.screen.scale ?? UIScreen.main.scale
        let safe = view.safeAreaInsets
        let bottom = max(safe.bottom, keyboard)
        let drawn = aura_frame(handle, Float(bounds.width), Float(bounds.height), Float(scale),
                               Float(safe.top), Float(safe.right), Float(bottom), Float(safe.left))
        if drawn { layOutControls() }
    }

    private func controls() -> [Control] {
        guard let text = aura_controls(handle) else { return [] }
        defer { aura_free_string(text) }
        let data = Data(String(cString: text).utf8)
        return (try? JSONDecoder().decode([Control].self, from: data)) ?? []
    }

    private func layOutControls() {
        let current = controls()
        var seenButtons = Set<String>()
        var seenFields = Set<Int32>()
        for control in current {
            if control.kind == "field" {
                seenFields.insert(control.field)
                field(for: control).frame = control.frame.insetBy(dx: 16, dy: 0)
            } else {
                seenButtons.insert(control.key)
                button(for: control).frame = control.frame
            }
        }
        for (key, button) in buttons where !seenButtons.contains(key) {
            button.removeFromSuperview()
            buttons[key] = nil
        }
        for (number, field) in fields where !seenFields.contains(number) {
            field.removeFromSuperview()
            fields[number] = nil
        }
    }

    private func button(for control: Control) -> KeyedButton {
        if let button = buttons[control.key] {
            button.accessibilityLabel = control.label
            return button
        }
        let button = KeyedButton(type: .custom)
        button.key = control.key
        button.accessibilityLabel = control.label
        button.accessibilityIdentifier = control.label
        button.addTarget(self, action: #selector(pressed(_:)), for: .touchUpInside)
        view.addSubview(button)
        buttons[control.key] = button
        return button
    }

    private func field(for control: Control) -> UITextField {
        if let field = fields[control.field] {
            return field
        }
        let field = UITextField()
        field.tag = Int(control.field)
        field.isSecureTextEntry = control.secure
        field.accessibilityLabel = control.label
        field.accessibilityIdentifier = control.label
        field.textColor = UIColor(white: 0.95, alpha: 1)
        field.tintColor = UIColor(red: 0x01 / 255, green: 0xf4 / 255, blue: 0xcb / 255, alpha: 1)
        field.font = UIFont.systemFont(ofSize: 16)
        field.attributedPlaceholder = NSAttributedString(
            string: control.label,
            attributes: [.foregroundColor: UIColor(white: 0.35, alpha: 1)])
        field.autocapitalizationType = .none
        field.autocorrectionType = control.field == FieldNumber.composer ? .default : .no
        field.keyboardType = control.field == FieldNumber.email ? .emailAddress : .default
        field.returnKeyType = control.field == FieldNumber.composer ? .send : .next
        field.delegate = self
        field.addTarget(self, action: #selector(edited(_:)), for: .editingChanged)
        view.addSubview(field)
        fields[control.field] = field
        return field
    }

    @objc private func pressed(_ sender: KeyedButton) {
        if sender.key == "send" { sendComposer() } else { _ = aura_activate(handle, sender.key) }
    }

    private func sendComposer() {
        _ = aura_activate(handle, "send")
        fields[FieldNumber.composer]?.text = ""
    }

    @objc private func edited(_ sender: UITextField) {
        aura_set_field(handle, Int32(sender.tag), sender.text ?? "")
    }

    func textFieldDidBeginEditing(_ textField: UITextField) {
        aura_focus(handle, Int32(textField.tag))
    }

    func textFieldDidEndEditing(_ textField: UITextField) {
        aura_focus(handle, -1)
    }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        switch Int32(textField.tag) {
        case FieldNumber.email:
            fields[FieldNumber.password]?.becomeFirstResponder()
        case FieldNumber.password:
            textField.resignFirstResponder()
            _ = aura_activate(handle, "sign-in")
        default:
            sendComposer()
        }
        return false
    }

    @objc private func tap(_ gesture: UITapGestureRecognizer) {
        view.endEditing(true)
        let at = gesture.location(in: canvas)
        aura_tap(handle, Float(at.x), Float(at.y))
    }

    @objc private func pan(_ gesture: UIPanGestureRecognizer) {
        let moved = gesture.translation(in: canvas)
        aura_scroll(handle, Float(moved.y))
        gesture.setTranslation(.zero, in: canvas)
    }

    @objc private func keyboardMoved(_ note: Notification) {
        let end = (note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue
        if note.name == UIResponder.keyboardWillHideNotification || end == nil {
            keyboard = 0
            return
        }
        let inView = view.convert(end ?? .zero, from: nil)
        keyboard = max(0, view.bounds.maxY - inView.minY)
    }
}
