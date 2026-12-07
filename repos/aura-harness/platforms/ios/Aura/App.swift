import UIKit
import QuartzCore
import PhotosUI
import UniformTypeIdentifiers
import LinkPresentation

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

private final class ComposerEditor: UITextView {
    var pastePhoto: ((UIImage) -> Void)?
    var pasteFile: ((URL) -> Void)?
    override func paste(_ sender: Any?) {
        if let pastePhoto, let image=UIPasteboard.general.image {pastePhoto(image);return}
        if let pasteFile, let url=UIPasteboard.general.url, url.isFileURL {pasteFile(url);return}
        super.paste(sender)
    }
    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(paste(_:)), UIPasteboard.general.hasImages {return true}
        return super.canPerformAction(action,withSender:sender)
    }
}

private struct Control: Decodable {
    let i: Int?
    let label: String
    let frame: [CGFloat]
    let field: String?
    let value: String?
    let picker: Bool?
    let url: URL?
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
    private var links: [Int:(url: URL, card: LPLinkView)] = [:]
    private var providers: [Int:LPMetadataProvider] = [:]
    private let metadataCache = NSCache<NSURL, LPLinkMetadata>()
    private var buttons: [Int:UIButton] = [:]

    override func viewDidLoad() {
        super.viewDidLoad()
        metadataCache.countLimit = 48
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
        let preview = ProcessInfo.processInfo.arguments.contains("--demo")
        handle = aura_create(Unmanaged.passUnretained(canvas.layer).toOpaque(), origin, preview)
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
        let ids = Set(controls.filter { $0.field == nil && $0.url == nil }.compactMap(\.i))
        for id in Array(buttons.keys) where !ids.contains(id) { buttons.removeValue(forKey:id)?.removeFromSuperview() }
        for (id, link) in links where !controls.indices.contains(id) || controls[id].url != link.url {
            links.removeValue(forKey: id)?.card.removeFromSuperview()
            providers.removeValue(forKey: id)?.cancel()
        }
        var accessible: [Any] = []
        for c in controls {
            if let key=c.field,let index=c.i {
                let editor=editors[key] ?? makeEditor(key)
                editor.frame=c.bounds; editor.tag=index; editor.accessibilityLabel=c.label; editors[key]=editor
                if let text=editor as? UITextField, !text.isFirstResponder, let value=c.value {text.text=value}
                if let text=editor as? UITextView, text.markedTextRange == nil, text.text != (c.value ?? "") {
                    let selection = text.selectedRange
                    text.text = c.value ?? ""
                    let length = (text.text as NSString).length
                    text.selectedRange = NSRange(location:min(selection.location,length),length:0)
                }
                accessible.append(editor)
            } else if let url = c.url, let id = c.i {
                let card = linkCard(url: url, id: id)
                card.frame = c.bounds
                accessible.append(card)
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
    private func linkCard(url: URL, id: Int) -> LPLinkView {
        if let link = links[id] { return link.card }
        let card = LPLinkView(url: url)
        links[id] = (url, card)
        canvas.addSubview(card)
        if let cached = metadataCache.object(forKey: url as NSURL) {
            card.metadata = cached
        } else {
            let provider = LPMetadataProvider()
            provider.timeout = 6
            providers[id] = provider
            provider.startFetchingMetadata(for: url) { [weak self, weak card] metadata, _ in
                DispatchQueue.main.async {
                    guard let self, let card, self.links[id]?.card === card else { return }
                    if let metadata {
                        self.metadataCache.setObject(metadata, forKey: url as NSURL)
                        card.metadata = metadata
                    }
                    self.providers[id] = nil
                }
            }
        }
        return card
    }
    private func makeEditor(_ key:String) -> UIView {
        let editor:UIView
        if key=="composer" || key=="queueEdit" || key=="planText" {
            let text=ComposerEditor()
            if key=="composer" {
                text.pastePhoto={ [weak self] image in
                    guard let self, let data=Self.photoData(image) else {return}
                    self.attachPhoto(data)
                }
                text.pasteFile={ [weak self] url in
                    do {try self?.addFile(url)} catch {self?.report(error.localizedDescription)}
                }
            }
            text.delegate=self;text.textColor = .white
            text.font = .preferredFont(forTextStyle:.body);text.adjustsFontForContentSizeCategory=true
            text.textContainerInset=UIEdgeInsets(top:10,left:6,bottom:8,right:6);editor=text
        } else {
            let text=UITextField();text.delegate=self;text.textColor = .white;text.borderStyle = .roundedRect
            text.autocapitalizationType = .none;text.autocorrectionType = .no;text.isSecureTextEntry=key=="password"
            text.placeholder=["password":"ZOS password","email":"ZOS email","origin":"Account service URL","search":"Search channels","channelTitle":"Channel title","channelSlug":"Channel name (a-z, 0-9, -)"][key]
            if key=="email" {text.keyboardType = .emailAddress;text.textContentType = .username}
            if key=="origin" {text.keyboardType = .URL}
            if key=="password" {text.textContentType = .password}
            text.addTarget(self,action:#selector(edit(_:)),for:.editingChanged);editor=text
        }
        editor.overrideUserInterfaceStyle = .dark
        editor.backgroundColor=UIColor(white:0.15,alpha:1)
        editor.layer.cornerRadius=(key=="search" || key=="composer") ? 20 : 5
        canvas.addSubview(editor);return editor
    }
    @objc private func tap(_ sender:UIButton) {
        if controls.indices.contains(sender.tag) {
            if controls[sender.tag].picker == true { chooseAttachment(sender); return }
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
    override var keyCommands:[UIKeyCommand]? {
        guard editors["composer"]?.isFirstResponder == true else {return super.keyCommands}
        return [UIKeyCommand(input:"\r",modifierFlags:.command,action:#selector(sendFromKeyboard))]
    }
    @objc private func sendFromKeyboard(){
        guard let id=controls.first(where:{$0.label=="Send"})?.i else {return}
        view.endEditing(true);aura_activate(handle,id)
    }
    @objc private func edit(_ sender:UITextField) { aura_edit(handle,sender.tag,sender.text ?? "") }
    func textViewDidChange(_ textView:UITextView) { aura_edit(handle,textView.tag,textView.text) }
    func textFieldShouldReturn(_ textField:UITextField)->Bool {textField.resignFirstResponder();return true}
    @objc private func pan(_ g:UIPanGestureRecognizer) {
        let delta=g.translation(in:canvas);aura_scroll(handle,Float(delta.y));g.setTranslation(.zero,in:canvas)
    }
}

extension AuraController: UIDocumentPickerDelegate, PHPickerViewControllerDelegate {
    private func chooseAttachment(_ sender:UIView) {
        let menu=UIAlertController(title:nil,message:nil,preferredStyle:.actionSheet)
        menu.addAction(UIAlertAction(title:"Photo library",style:.default){ _ in
            var configuration=PHPickerConfiguration()
            configuration.filter = .images
            configuration.selectionLimit=5
            configuration.selection = .ordered
            let picker=PHPickerViewController(configuration:configuration)
            picker.delegate=self
            self.present(picker,animated:true)
        })
        menu.addAction(UIAlertAction(title:"Browse files",style:.default){ _ in
            let picker=UIDocumentPickerViewController(forOpeningContentTypes:[.data],asCopy:true)
            picker.allowsMultipleSelection=true
            picker.delegate=self
            self.present(picker,animated:true)
        })
        menu.addAction(UIAlertAction(title:"Cancel",style:.cancel))
        menu.popoverPresentationController?.sourceView=sender
        menu.popoverPresentationController?.sourceRect=sender.bounds
        present(menu,animated:true)
    }
    private static func photoData(_ image: UIImage) -> Data? {
        // Keep large camera photos within the harness image byte limit.
        let limit = 3 * 1024 * 1024 + 768 * 1024
        if let original = image.jpegData(compressionQuality: 0.8), original.count <= limit { return original }
        let scale = min(1, 2048 / max(image.size.width, image.size.height, 1))
        let size = CGSize(width: max(1, image.size.width * scale), height: max(1, image.size.height * scale))
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let resized = UIGraphicsImageRenderer(size: size, format: format).image { _ in
            image.draw(in: CGRect(origin: .zero, size: size))
        }
        return resized.jpegData(compressionQuality: 0.75)
    }
    private func attachPhoto(_ data:Data, name:String = "Photo.jpg") {
        data.withUnsafeBytes { buffer in
            aura_attach(handle,name,"image/jpeg",buffer.bindMemory(to:UInt8.self).baseAddress,data.count)
        }
    }
    private func addFile(_ url:URL) throws {
        let values=try url.resourceValues(forKeys:[.fileSizeKey,.contentTypeKey])
        guard (values.fileSize ?? 0)<=10*1024*1024 else {throw CocoaError(.fileReadTooLarge)}
        let data=try Data(contentsOf:url,options:.mappedIfSafe)
        data.withUnsafeBytes { buffer in
            aura_attach(handle,url.lastPathComponent,values.contentType?.preferredMIMEType ?? "application/octet-stream",buffer.bindMemory(to:UInt8.self).baseAddress,data.count)
        }
    }
    private func report(_ message:String) {
        let alert=UIAlertController(title:"Attachment",message:message,preferredStyle:.alert)
        alert.addAction(UIAlertAction(title:"OK",style:.default))
        present(alert,animated:true)
    }
    func documentPicker(_ controller:UIDocumentPickerViewController,didPickDocumentsAt urls:[URL]){
        for url in urls { do {try addFile(url)} catch {report(error.localizedDescription);break} }
    }
    func picker(_ picker:PHPickerViewController,didFinishPicking results:[PHPickerResult]){
        guard !results.isEmpty else { picker.dismiss(animated: true); return }
        picker.view.isUserInteractionEnabled = false
        func importPhoto(_ index: Int) {
            guard index < results.count else { picker.dismiss(animated: true); return }
            let provider = results[index].itemProvider
            provider.loadObject(ofClass: UIImage.self) { object, error in
                let data = (object as? UIImage).flatMap(Self.photoData)
                DispatchQueue.main.async {
                    guard let data else {
                        picker.dismiss(animated: true) { self.report(error?.localizedDescription ?? "Could not read photo.") }
                        return
                    }
                    let suggested = provider.suggestedName ?? "Photo-\(index + 1)"
                    let name = (suggested as NSString).deletingPathExtension + ".jpg"
                    self.attachPhoto(data, name: name)
                    importPhoto(index + 1)
                }
            }
        }
        importPhoto(0)
    }
}
