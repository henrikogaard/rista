import SwiftUI

struct TabletScene: View {
    let windowID: UUID?
    @SceneStorage("workspace") private var storedID = ""

    var body: some View {
        if let id = windowID ?? UUID(uuidString: storedID) {
            WorkspaceView(sceneID: id).id(id)
        } else {
            ProgressView().onAppear { storedID = UUID().uuidString }
        }
    }
}

extension Session {
    var isTablet: Bool { id != Self.phone }
    var layout: TabletLayout {
        get { tabletLayout ?? TabletLayout() }
        set { tabletLayout = newValue }
    }
}

@MainActor @Observable
final class TabletControls {
    static let windows = NSHashTable<Workspace>.weakObjects()
    var navigation = UUID()
    var heading: String?
    var focus: Focus?
    var reopened = [String: UUID]()
    var inspection: Draft?

    struct Focus {
        let id = UUID()
        let path: String
    }
}

extension Workspace {
    func openTab(_ path: String, beside: Bool = false) {
        tablet.heading = nil
        session.layout.open(path, beside: beside)
        tablet.navigation = UUID()
        remember()
    }

    func follow(_ link: Markdown.Link, to path: String) {
        open(path)
        guard session.isTablet, Markdown.isNote(path), let marker = link.path.firstIndex(of: "#") else { return }
        let title = String(link.path[link.path.index(after: marker)...])
        if !title.isEmpty { tablet.heading = link.wiki ? title : title.removingPercentEncoding }
    }

    func validateDiscard(_ draft: Draft) throws {
        let activeElsewhere = TabletControls.windows.allObjects.contains {
            $0 !== self && $0.session.drafts[draft.path] == draft.id
        }
        guard !activeElsewhere else { throw VaultError.conflict }
        let latest = try Ledger.local.load(Draft.self, id: draft.id)
        guard latest.text.utf8.elementsEqual(draft.text.utf8) else { throw VaultError.conflict }
    }

    func focusEditor(_ path: String, at offset: Int? = nil) {
        if let offset {
            session.layout.selections[path] = NSRange(location: offset, length: 0)
            session.carets[path] = offset
        }
        openTab(path)
        tablet.focus = TabletControls.Focus(path: path)
    }

    // New scenes inherit a folder and an optional saved path, never a draft ID.
    func newWindow(_ path: String?, open: OpenWindowAction) {
        var next = Session(id: UUID(), vault: session.vault)
        if let path {
            next.layout.open(path)
            next.carets[path] = session.carets[path]
        }
        do {
            try Ledger.local.save(next)
            open(value: next.id)
        } catch { self.error = error.localizedDescription }
    }

    func resumeInWindow(_ draft: Draft) throws {
        guard draft.vault == session.vault?.id else { throw VaultError.conflict }
        if session.drafts[draft.path] != draft.id {
            // The original owner might still be editing this recovery record.
            var copy = try Ledger.local.load(Draft.self, id: draft.id)
            guard copy.vault == draft.vault, copy.path == draft.path,
                  copy.text.utf8.elementsEqual(draft.text.utf8) else { throw VaultError.conflict }
            copy.id = UUID()
            try Ledger.local.save(copy)
            session.drafts[copy.path] = copy.id
            session.carets[copy.path] = copy.caret
            session.layout.selections[copy.path] = nil
            tablet.reopened[copy.path] = copy.id
        }
        openTab(draft.path)
    }
}
