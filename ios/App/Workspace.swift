import SwiftUI

enum Panel: Identifiable {
    case capture(Capture), create(String), preferences(PreferencesImport), recovery
    var id: String {
        switch self {
        case .capture(let capture): capture.id.uuidString
        case .create: "create"
        case .preferences: "preferences"
        case .recovery: "recovery"
        }
    }
}

@MainActor @Observable
final class Workspace {
    let tablet = TabletControls()
    var session: Session
    var files: VaultFiles?
    var listing = Listing()
    var captures = [Capture]()
    var drafts = [Draft]()
    var preferences = Preferences()
    var panel: Panel?
    var error: String?
    var accessError: String?
    var ready = false
    private var remembers = true
    var previewURL: URL?

    init(sceneID: UUID = Session.phone) { session = Session(id: sceneID) }

    var options: ReadingOptions { preferences.effective(session.vault?.id) }

    func restore() async {
        guard !ready else { return }
        do { if let saved = try Ledger.local.reopen(Session.self, id: session.id) { session = saved } }
        catch is Ledger.Unreadable {
            self.error = String(localized: "Rísta couldn’t read the saved workspace and opened a new one. The old file is kept on this device. Choose your vault again. Unsaved edits are under Recover drafts.")
        } catch {
            // The saved file is still in place and may open next time. Leave it alone.
            remembers = false
            self.error = error.localizedDescription
        }
        files = session.vault.map(VaultFiles.init)
        do { preferences = try Ledger.local.all(Preferences.self).first ?? Preferences() }
        catch { self.error = self.error ?? error.localizedDescription }
        ready = true
        await refresh()
    }

    func remember() {
        guard remembers else { return }
        do { try Ledger.local.save(session) } catch { self.error = error.localizedDescription }
    }

    func recoveries() {
        do {
            captures = try Ledger.captures.all(Capture.self).sorted { $0.date < $1.date }
            drafts = try Ledger.local.all(Draft.self)
        } catch { self.error = error.localizedDescription }
    }

    func select(_ vault: Vault) async throws {
        let candidate = VaultFiles(vault)
        let contents = try await candidate.list()
        if vault.id != session.vault?.id {
            session = Session(id: session.id, reviews: session.reviews)
        }
        session.vault = vault
        files = candidate
        listing = contents
        accessError = nil
        try Ledger.local.save(vault)
        remember()
    }

    func refresh() async {
        recoveries()
        guard let files else { return }
        do {
            let contents = try await files.list()
            guard files === self.files else { return }
            listing = contents
            accessError = nil
        } catch {
            guard files === self.files else { return }
            accessError = error.localizedDescription
        }
    }

    func open(_ path: String) {
        if Markdown.isNote(path) {
            if session.isTablet {
                openTab(path)
                return
            }
            if let index = session.paths.firstIndex(of: path) {
                session.paths = Array(session.paths.prefix(through: index))
            } else { session.paths.append(path) }
            remember()
        } else if let files {
            Task {
                do { previewURL = try await files.preview(path) }
                catch { self.error = error.localizedDescription }
            }
        }
    }

    func daily() {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        let path = formatter.string(from: Date()) + ".md"
        if listing.paths.contains(path) { open(path) }
        else { panel = .create(path) }
    }
}
