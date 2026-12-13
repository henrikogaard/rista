import AppKit
import SwiftUI
import UniformTypeIdentifiers

extension URL {
    // Match the writer's POSIX canonical paths. Foundation's URL resolver
    // shortens /private/tmp to /tmp, which would trip the moved-vault guard.
    var capturePath: URL {
        guard let path = realpath(self.path, nil) else { return self }
        defer { free(path) }
        return URL(fileURLWithPath: String(cString: path))
    }
}

struct Writer {
    let executable: URL
    let vault: String
    let note: String?
    let item: SharedItem

    // Run off the main thread. There is exactly one attempt per Save, including
    // when the running editor cannot acknowledge an IPC request.
    func run() throws -> String? {
        var request = ["vault": vault, "text": item.text]
        request["note"] = note
        request["attachment"] = item.attachment?.base64EncodedString()
        let data = try JSONEncoder().encode(request)
        guard data.count < 4 * 1024 * 1024 else { throw CocoaError(.fileWriteOutOfSpace) }
        let process = Process()
        process.executableURL = executable
        process.arguments = ["--desktop-capture"]
        let input = Pipe(), errors = Pipe()
        process.standardInput = input
        process.standardOutput = FileHandle.nullDevice
        process.standardError = errors
        try process.run()
        try input.fileHandleForWriting.write(contentsOf: data)
        try input.fileHandleForWriting.close()
        let output = errors.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        if process.terminationStatus == 0 { return nil }
        let reason = String(decoding: output, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !reason.isEmpty else { throw CocoaError(.fileWriteUnknown) }
        return reason
    }
}

@MainActor
final class Capture: NSObject, NSApplicationDelegate, NSWindowDelegate, ObservableObject {
    @Published var item = SharedItem()
    @Published var vault: URL?
    @Published var note: URL?
    @Published var error: String?
    @Published var saving = false
    @Published private(set) var shortcut: Shortcut = .off
    private let hotKey = HotKey()
    private var status: NSStatusItem?
    private var origin: NSRunningApplication?
    private var window: NSWindow?
    private var pending: [(SharedItem, NSRunningApplication?)] = []
    private var norwegian = false
    private let settings = URL.applicationSupportDirectory
        .appendingPathComponent("no.ogard.rista/settings.json")

    func tr(_ en: String, _ nb: String) -> String { norwegian ? nb : en }

    var canSave: Bool {
        vault != nil && !saving &&
            (item.attachment != nil || !item.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        hotKey.pressed = { [weak self] in self?.show() }
        if window == nil { show() }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        show()
        return false
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        for url in urls {
            if let shared = SharedItem.take(url) {
                if window != nil {
                    pending.append((shared, NSWorkspace.shared.frontmostApplication))
                    show()
                } else {
                    show(shared)
                }
            } else {
                show()
                error = tr("Couldn’t receive the item. Share it again.", "Kunne ikke motta innholdet. Del på nytt.")
            }
        }
    }

    @objc private func newCapture() { show() }

    func show(_ shared: SharedItem = SharedItem(), from app: NSRunningApplication? = nil) {
        if let window {
            NSApp.activate(ignoringOtherApps: true)
            window.makeKeyAndOrderFront(nil)
            return
        }
        origin = app ?? NSWorkspace.shared.frontmostApplication
        let preferences = (try? Data(contentsOf: settings))
            .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
        norwegian = preferences?["language"] as? String == "norwegian"
        if vault == nil, let path = preferences?["last_vault"] as? String {
            vault = URL(fileURLWithPath: path).capturePath
        }
        note = nil
        error = nil
        item = shared
        let panel = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 520, height: 345),
                             styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        panel.title = tr("Desktop Capture", "Skrivebordsnotat") + " — Rísta"
        panel.delegate = self
        panel.isReleasedWhenClosed = false
        panel.isRestorable = false
        panel.collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary]
        switch preferences?["appearance"] as? String {
        case "light": panel.appearance = NSAppearance(named: .aqua)
        case "dark": panel.appearance = NSAppearance(named: .darkAqua)
        default: break
        }
        panel.contentView = NSHostingView(rootView: CaptureView(model: self))
        panel.center()
        window = panel
        NSApp.activate(ignoringOtherApps: true)
        panel.makeKeyAndOrderFront(nil)
    }

    func configure(_ choice: Shortcut) {
        guard choice != shortcut else { return }
        guard hotKey.replace(with: choice) else {
            error = tr("Shortcut unavailable. Choose another or use the menu bar.",
                       "Snarveien er opptatt. Velg en annen eller bruk menylinjen.")
            return
        }
        shortcut = choice
        error = nil
        if let status {
            NSStatusBar.system.removeStatusItem(status)
            self.status = nil
        }
        guard choice != .off else { return }
        let icon = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        let title = tr("Desktop Capture", "Skrivebordsnotat")
        icon.button?.image = NSImage(systemSymbolName: "square.and.pencil", accessibilityDescription: title)
        icon.button?.toolTip = "Rísta — " + title
        let menu = NSMenu()
        menu.addItem(withTitle: title + "…", action: #selector(newCapture), keyEquivalent: "").target = self
        menu.addItem(.separator())
        menu.addItem(withTitle: tr("Quit Desktop Capture", "Avslutt skrivebordsnotat"),
                     action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        icon.menu = menu
        status = icon
    }

    enum Selection { case vault, note, attachment }

    func choose(_ kind: Selection) {
        let picker = NSOpenPanel()
        picker.canChooseDirectories = kind == .vault
        picker.canChooseFiles = kind != .vault
        if kind != .attachment { picker.directoryURL = vault }
        if kind == .attachment {
            picker.allowedContentTypes = SharedItem.formats
            picker.message = tr("One PNG, JPEG, GIF or PDF up to 2 MiB", "Én PNG-, JPEG-, GIF- eller PDF-fil på opptil 2 MiB")
        }
        if kind == .note {
            picker.allowedContentTypes = ["md", "markdown"].compactMap { UTType(filenameExtension: $0) }
        }
        guard picker.runModal() == .OK, let url = picker.url else { return }
        error = nil
        switch kind {
        case .vault:
            vault = url.capturePath
            note = nil
        case .note:
            let selected = url.capturePath
            guard let vault, selected.path.hasPrefix(vault.path + "/") else {
                error = tr("Choose a note inside this vault.", "Velg et notat i dette hvelvet.")
                return
            }
            note = selected
        case .attachment:
            do {
                let file = try SharedItem.file(url)
                item.attachment = file.attachment
                item.filename = file.filename
            } catch {
                self.error = tr("Can’t read this file. Check access and the 2 MiB limit.",
                                "Kan ikke lese filen. Kontroller tilgang og grensen på 2 MiB.")
            }
        }
    }

    func save() {
        guard canSave, let vault, window != nil else { return }
        saving = true
        error = nil
        let cli = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("MacOS/rista")
        let writer = Writer(executable: cli, vault: vault.path, note: note?.path, item: item)
        Task {
            do {
                let message = try await Task.detached { try writer.run() }.value
                saving = false
                if let message {
                    error = message + " " + tr("Check the destination before retrying.", "Sjekk målet før du prøver igjen.")
                } else {
                    finish()
                }
            } catch {
                saving = false
                self.error = tr("Couldn’t confirm the save. Check the destination and the 4 MiB transfer limit.",
                                "Kunne ikke bekrefte lagring. Kontroller målet og overføringsgrensen på 4 MiB.")
            }
        }
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        finish()
        return false
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if saving { return .terminateCancel }
        if window != nil && (item.attachment != nil || !item.text.isEmpty || !pending.isEmpty) {
            show()
            error = tr("Save or cancel the draft before quitting.", "Lagre eller avbryt utkastet før du avslutter.")
            return .terminateCancel
        }
        return .terminateNow
    }

    func finish() {
        guard !saving, let window else { return }
        window.orderOut(nil)
        self.window = nil
        item = SharedItem()
        if !pending.isEmpty {
            let (next, source) = pending.removeFirst()
            show(next, from: source)
            return
        }
        if let origin, !origin.isTerminated, origin.processIdentifier != ProcessInfo.processInfo.processIdentifier {
            if #available(macOS 14, *) { NSApp.yieldActivation(to: origin) }
            origin.activate(options: [])
        }
        origin = nil
        if shortcut == .off { NSApp.terminate(nil) }
    }
}
