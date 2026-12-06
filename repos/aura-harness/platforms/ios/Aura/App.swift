import UIKit
import QuartzCore

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    var window: UIWindow?
    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        let window = UIWindow(frame: UIScreen.main.bounds)
        window.rootViewController = AuraController()
        self.window = window
        window.makeKeyAndVisible()
        return true
    }
    func applicationWillResignActive(_ application: UIApplication) {
        (window?.rootViewController as? AuraController)?.setActive(false)
    }
    func applicationDidBecomeActive(_ application: UIApplication) {
        (window?.rootViewController as? AuraController)?.setActive(true)
    }
}

private final class MetalView: UIView {
    override class var layerClass: AnyClass { CAMetalLayer.self }
}

private struct Control: Decodable {
    let i: Int?
    let label: String
    let frame: [CGFloat]
    let field: String?
    let value: String?
    var bounds: CGRect { CGRect(x:frame[0],y:frame[1],width:frame[2],height:frame[3]) }
}

final class AuraController: UIViewController, UITextFieldDelegate, UITextViewDelegate {
    private let canvas = MetalView()
    private var handle: UnsafeMutableRawPointer?
    private var clock: CADisplayLink?
    private var force = true
    private var active = false
    private var controls: [Control] = []
    private var editors: [String:UIView] = [:]
    private var buttons: [Int:UIButton] = [:]

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(white:0.07,alpha:1)
        view.addSubview(canvas)
        canvas.translatesAutoresizingMaskIntoConstraints = false
        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            canvas.leadingAnchor.constraint(equalTo:safe.leadingAnchor),
            canvas.trailingAnchor.constraint(equalTo:safe.trailingAnchor),
            canvas.topAnchor.constraint(equalTo:safe.topAnchor),
            canvas.bottomAnchor.constraint(equalTo:view.keyboardLayoutGuide.topAnchor)
        ])
        let configured = Bundle.main.object(forInfoDictionaryKey:"AuraAccountURL") as? String ?? ""
        let origin = configured.isEmpty ? UserDefaults.standard.string(forKey:"AuraAccountOrigin") ?? "" : configured
        handle = aura_create(Unmanaged.passUnretained(canvas.layer).toOpaque(),origin)
        if handle == nil {
            let label = UILabel(); label.text = "AURA could not initialize Metal."; label.textColor = .white
            label.sizeToFit(); label.center = view.center; view.addSubview(label); return
        }
        canvas.addGestureRecognizer(UIPanGestureRecognizer(target:self,action:#selector(pan(_:))))
        let clock = CADisplayLink(target:self,selector:#selector(draw))
        clock.preferredFramesPerSecond = 30
        clock.isPaused = true
        clock.add(to:.main,forMode:.common)
        self.clock = clock
    }
    deinit { clock?.invalidate(); aura_destroy(handle) }
    func setActive(_ value: Bool) {
        if !value { aura_suspend(handle) }
        active = value; force = value; clock?.isPaused = !value
    }
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let scale = view.window?.screen.scale ?? UIScreen.main.scale
        canvas.contentScaleFactor = scale
        (canvas.layer as? CAMetalLayer)?.drawableSize = CGSize(width:canvas.bounds.width*scale,height:canvas.bounds.height*scale)
        force = true
    }
    @objc private func draw() {
        guard active, let handle else { return }
        let scale = canvas.contentScaleFactor
        let result = aura_draw(handle,UInt32(canvas.bounds.width*scale),UInt32(canvas.bounds.height*scale),Float(scale),force)
        force = false
        guard result > 0, let text = aura_controls(handle) else { return }
        defer { aura_free_string(text) }
        guard let rows = try? JSONDecoder().decode([Control].self,from:Data(String(cString:text).utf8)) else { return }
        controls = rows
        reconcile()
    }
    private func reconcile() {
        let fields = Set(controls.compactMap(\.field))
        for key in Array(editors.keys) where !fields.contains(key) { editors.removeValue(forKey:key)?.removeFromSuperview() }
        let ids = Set(controls.filter { $0.field == nil }.compactMap(\.i))
        for id in Array(buttons.keys) where !ids.contains(id) { buttons.removeValue(forKey:id)?.removeFromSuperview() }
        var accessible: [Any] = []
        for c in controls {
            if let key=c.field,let index=c.i {
                let editor=editors[key] ?? makeEditor(key)
                editor.frame=c.bounds; editor.tag=index; editor.accessibilityLabel=c.label; editors[key]=editor
                if let text=editor as? UITextField, !text.isFirstResponder, let value=c.value {text.text=value}
                if let text=editor as? UITextView, !text.isFirstResponder {text.text=c.value ?? ""}
                accessible.append(editor)
            } else if let i=c.i {
                let button=buttons[i] ?? UIButton(type:.custom)
                if buttons[i] == nil {button.tag=i; button.addTarget(self,action:#selector(tap(_:)),for:.touchUpInside);canvas.addSubview(button);buttons[i]=button}
                button.frame=c.bounds;button.accessibilityLabel=c.label;accessible.append(button)
            } else {
                let item=UIAccessibilityElement(accessibilityContainer:canvas)
                item.accessibilityLabel=c.label;item.accessibilityTraits = .staticText
                item.accessibilityFrameInContainerSpace=c.bounds;accessible.append(item)
            }
        }
        canvas.accessibilityElements=accessible
    }
    private func makeEditor(_ key:String) -> UIView {
        let editor:UIView
        if key=="composer" {
            let text=UITextView();text.delegate=self;text.textColor = .white
            text.font = .preferredFont(forTextStyle:.body);text.adjustsFontForContentSizeCategory=true
            text.textContainerInset=UIEdgeInsets(top:10,left:6,bottom:8,right:6);editor=text
        } else {
            let text=UITextField();text.delegate=self;text.textColor = .white;text.borderStyle = .roundedRect
            text.autocapitalizationType = .none;text.autocorrectionType = .no;text.isSecureTextEntry=key=="password"
            text.placeholder=["password":"ZOS password","email":"ZOS email","origin":"Account service URL"][key]
            if key=="email" {text.keyboardType = .emailAddress;text.textContentType = .username}
            if key=="origin" {text.keyboardType = .URL}
            if key=="password" {text.textContentType = .password}
            text.addTarget(self,action:#selector(edit(_:)),for:.editingChanged);editor=text
        }
        editor.overrideUserInterfaceStyle = .dark
        editor.backgroundColor=UIColor(white:0.15,alpha:1)
        editor.layer.cornerRadius=5
        canvas.addSubview(editor);return editor
    }
    @objc private func tap(_ sender:UIButton) {
        if controls.indices.contains(sender.tag) {
            switch controls[sender.tag].label {
            case "Connect":
                if let origin=(editors["origin"] as? UITextField)?.text { UserDefaults.standard.set(origin,forKey:"AuraAccountOrigin") }
            case "Sign in with ZOS":
                (editors["password"] as? UITextField)?.text=""
            default: break
            }
        }
        view.endEditing(true);aura_activate(handle,sender.tag)
    }
    @objc private func edit(_ sender:UITextField) { aura_edit(handle,sender.tag,sender.text ?? "") }
    func textViewDidChange(_ textView:UITextView) { aura_edit(handle,textView.tag,textView.text) }
    func textFieldShouldReturn(_ textField:UITextField)->Bool {textField.resignFirstResponder();return true}
    @objc private func pan(_ g:UIPanGestureRecognizer) {
        let delta=g.translation(in:canvas);aura_scroll(handle,Float(delta.y));g.setTranslation(.zero,in:canvas)
    }
}
