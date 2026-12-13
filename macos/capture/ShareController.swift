import AppKit
import UniformTypeIdentifiers

@objc(ShareController)
final class ShareController: NSViewController {
    private let norwegian = Locale.preferredLanguages.first?.hasPrefix("nb") == true
    private let message = NSTextField(wrappingLabelWithString: "")
    private let send = NSButton()

    override func loadView() {
        message.stringValue = norwegian
            ? "Se gjennom innholdet og velg mål i Rísta før du lagrer."
            : "Review the item and choose a destination in Rísta before saving."
        let cancel = NSButton(title: norwegian ? "Avbryt" : "Cancel", target: self, action: #selector(cancelShare))
        cancel.keyEquivalent = "\u{1b}"
        send.title = norwegian ? "Fortsett i Rísta…" : "Continue in Rísta…"
        send.target = self
        send.action = #selector(continueShare)
        send.keyEquivalent = "\r"
        send.bezelStyle = .rounded
        let row = NSStackView(views: [cancel, send])
        let stack = NSStackView(views: [message, row])
        stack.orientation = .vertical
        stack.alignment = .trailing
        stack.spacing = 18
        stack.edgeInsets = NSEdgeInsets(top: 20, left: 20, bottom: 20, right: 20)
        message.widthAnchor.constraint(equalToConstant: 310).isActive = true
        view = stack
        preferredContentSize = stack.fittingSize
    }

    @objc private func cancelShare() {
        extensionContext?.cancelRequest(withError: CocoaError(.userCancelled))
    }

    @objc private func continueShare() {
        guard send.isEnabled, let context = extensionContext else { return }
        send.isEnabled = false
        let providers = context.inputItems.compactMap { $0 as? NSExtensionItem }
            .flatMap { $0.attachments ?? [] }
        guard providers.count == 1, let provider = providers.first else { failed(); return }
        Self.read(provider) { item in
            DispatchQueue.main.async {
                guard let item, let data = try? PropertyListEncoder().encode(item),
                      data.count <= SharedItem.limit + 8192 else { self.failed(); return }
                let id = UUID()
                let handoff = SharedItem.board(id)
                guard handoff.setData(data, forType: SharedItem.type) else {
                    handoff.releaseGlobally()
                    self.failed()
                    return
                }
                let helper = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent()
                    .appendingPathComponent("Helpers/RistaCapture.app")
                let url = URL(string: "rista-capture://share/" + id.uuidString)!
                let options = NSWorkspace.OpenConfiguration()
                options.activates = false
                NSWorkspace.shared.open([url], withApplicationAt: helper, configuration: options) { _, error in
                    DispatchQueue.main.async {
                        if error != nil {
                            handoff.releaseGlobally()
                            self.failed()
                        } else {
                            context.completeRequest(returningItems: nil)
                        }
                    }
                }
            }
        }
    }

    private func failed() {
        message.stringValue = norwegian
            ? "Kunne ikke dele. Velg én tekst, lenke, PNG-, JPEG-, GIF- eller PDF-fil på opptil 2 MiB."
            : "Couldn’t share. Choose one selection, link, PNG, JPEG, GIF or PDF up to 2 MiB."
        send.isEnabled = true
    }

    static func read(_ provider: NSItemProvider, completion: @escaping (SharedItem?) -> Void) {
        if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
            provider.loadObject(ofClass: NSURL.self) { object, _ in
                guard let url = object as? URL else { completion(nil); return }
                if url.isFileURL {
                    completion(try? SharedItem.file(url))
                } else {
                    completion(SharedItem(text: url.absoluteString))
                }
            }
        } else if let format = SharedItem.formats.first(where: {
            provider.hasItemConformingToTypeIdentifier($0.identifier)
        }) {
            provider.loadFileRepresentation(forTypeIdentifier: format.identifier) { url, _ in
                completion(url.flatMap { try? SharedItem.file($0) })
            }
        } else if provider.canLoadObject(ofClass: NSString.self) {
            provider.loadObject(ofClass: NSString.self) { text, _ in
                completion((text as? String).map { SharedItem(text: $0) })
            }
        } else {
            completion(nil)
        }
    }
}
