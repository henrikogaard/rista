import SwiftUI
import UniformTypeIdentifiers

final class ShareController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        guard let context = extensionContext else { return }
        let providers = context.inputItems.compactMap { $0 as? NSExtensionItem }.flatMap { $0.attachments ?? [] }
        let host = UIHostingController(rootView: ShareReview(context: context, providers: providers))
        addChild(host)
        host.view.frame = view.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(host.view)
        host.didMove(toParent: self)
    }
}

private struct ShareReview: View {
    let context: NSExtensionContext
    let providers: [NSItemProvider]
    @State private var text = ""
    @State private var failure: String?
    @State private var queued = false

    var body: some View {
        NavigationStack {
            Form {
                Section("Pending captures") {
                    Text("Open Rísta to confirm the vault and Inbox destination before saving.")
                    TextEditor(text: $text).frame(minHeight: 160).accessibilityLabel("Shared text")
                    if let failure { Text(failure) }
                    Button("Queue for review") {
                        guard !queued else { return }
                        guard let group = Ledger.shared else {
                            failure = String(localized: "The shared container isn’t available. Check App Groups signing.")
                            return
                        }
                        let capture = Capture(text: text)
                        guard capture.bytes.count <= 2 << 20 else { failure = String(localized: "Choose text up to 2 MiB."); return }
                        do {
                            try group.save(capture)
                            queued = true
                            context.completeRequest(returningItems: nil)
                        } catch { failure = error.localizedDescription }
                    }.disabled(queued || text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
            .navigationTitle("Share to Rísta")
            .toolbar {
                Button("Cancel") { context.cancelRequest(withError: CocoaError(.userCancelled)) }
            }
        }
        .task {
            guard providers.count == 1, let provider = providers.first else {
                failure = String(localized: "Share a single link or text selection.")
                return
            }
            if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
                provider.loadObject(ofClass: NSURL.self) { item, _ in
                    DispatchQueue.main.async {
                        if let url = item as? URL, !url.isFileURL { text = url.absoluteString }
                        else { failure = String(localized: "Share a web link, or attach the file from a note.") }
                    }
                }
            } else {
                provider.loadObject(ofClass: NSString.self) { item, _ in
                    DispatchQueue.main.async {
                        if let value = item as? String { text = value }
                        else { failure = String(localized: "This selection isn’t available as plain text.") }
                    }
                }
            }
        }
    }
}
