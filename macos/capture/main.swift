import AppKit

@main
struct CaptureApp {
    @MainActor static func main() {
        let app = NSApplication.shared
        let capture = Capture()
        app.delegate = capture
        app.setActivationPolicy(.accessory)

        // A menu-bar app has no default Edit menu. Route explicit edit commands
        // through the first responder, including Paste only on a deliberate ⌘V.
        let edit = NSMenu()
        for (name, action, key) in [
            ("Undo", "undo:", "z"), ("Redo", "redo:", "Z"), ("Cut", "cut:", "x"),
            ("Copy", "copy:", "c"), ("Paste", "paste:", "v"), ("Select All", "selectAll:", "a")
        ] {
            edit.addItem(withTitle: name, action: Selector(action), keyEquivalent: key)
        }
        let menu = NSMenu()
        let editItem = NSMenuItem()
        editItem.submenu = edit
        menu.addItem(editItem)
        app.mainMenu = menu
        withExtendedLifetime(capture) { app.run() }
    }
}
