import XCTest

/// `Fixtures/<version>` holds saved state exactly as that version wrote it, laid out as `Ledger` reads it.
/// Folders for shipped versions never change. A changed saved type needs a new folder.
final class SavedStateTests: XCTestCase {
    private var temporary: URL!

    override func setUpWithError() throws {
        temporary = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    }

    override func tearDownWithError() throws {
        if FileManager.default.fileExists(atPath: temporary.path) { try FileManager.default.removeItem(at: temporary) }
    }

    private func fixtures() throws -> [URL] {
        let root = try XCTUnwrap(Bundle(for: Self.self).resourceURL).appending(path: "Fixtures")
        return try FileManager.default.contentsOfDirectory(at: root, includingPropertiesForKeys: nil)
            .sorted { $0.lastPathComponent.compare($1.lastPathComponent, options: .numeric) == .orderedAscending }
    }

    func testSavedStateFromEveryVersionStillOpens() throws {
        let versions = try fixtures()
        XCTAssertFalse(versions.isEmpty)
        for version in versions {
            let ledger = Ledger(root: version), name = version.lastPathComponent
            let phone = try XCTUnwrap(ledger.reopen(Session.self, id: Session.phone), name)
            let vaults = try ledger.all(Vault.self)
            let local = try XCTUnwrap(vaults.first { $0.bookmark == nil }, name)
            let chosen = try XCTUnwrap(vaults.first { $0.bookmark != nil }, name)
            let draft = try XCTUnwrap(ledger.all(Draft.self).first, name)
            XCTAssertEqual(chosen.location, "/Files/Coast Journal", name)
            XCTAssertEqual(phone.vault?.id, chosen.id, name)
            XCTAssertEqual(phone.vault?.bookmark, chosen.bookmark, name)
            XCTAssertEqual(phone.paths, [draft.path], name)
            XCTAssertEqual(phone.drafts, [draft.path: draft.id], name)
            XCTAssertEqual(phone.carets, [draft.path: 7], name)
            XCTAssertEqual(phone.reviewed, ["Inbox/2026-12-19 0905 Ferry.md"], name)
            XCTAssertTrue(phone.inbox, name)
            XCTAssertEqual(phone.query, "halyards", name)
            XCTAssertNil(phone.tabletLayout, name)
            XCTAssertEqual(draft.vault, chosen.id, name)
            XCTAssertEqual(draft.text, "# Fergeleie 🎧\r\nUlagret", name)
            XCTAssertTrue(draft.dirty, name)
            XCTAssertEqual(draft.fileID, "1-3", name)

            let tablet = try XCTUnwrap(ledger.all(Session.self).first { $0.id != Session.phone }, name)
            let layout = try XCTUnwrap(tablet.tabletLayout, name)
            XCTAssertEqual(tablet.vault?.id, local.id, name)
            XCTAssertEqual(layout.visible(split: true), ["Ferry.md", "Sound.md"], name)
            XCTAssertEqual(layout.selected, "Sound.md", name)
            XCTAssertEqual(layout.selections, ["Ferry.md": NSRange(location: 4, length: 2)], name)
            XCTAssertEqual(layout.modes, ["Sound.md": "tasks"], name)
            XCTAssertTrue(layout.inspector, name)

            let captures = try ledger.all(Capture.self)
            let reserved = try XCTUnwrap(captures.first { $0.path != nil }, name)
            XCTAssertEqual(captures.count, 2, name)
            XCTAssertEqual(reserved.vault, chosen.id, name)
            XCTAssertEqual(reserved.path, reserved.proposedPath, name)
            XCTAssertEqual(reserved.bytes, Data("---\ncreated: 2026-12-19T09:05:00\n---\nFerry\n".utf8), name)

            var preferences = try XCTUnwrap(ledger.all(Preferences.self).first, name)
            XCTAssertEqual(preferences.effective(chosen.id), ReadingOptions(appearance: "dark", size: 20), name)
            XCTAssertEqual(preferences.effective(nil), ReadingOptions(appearance: "light", size: 18), name)
            preferences.restore()
            XCTAssertEqual(preferences.effective(chosen.id), ReadingOptions(), name)
        }
    }

    /// Set `TEST_RUNNER_RISTA_FIXTURES` to an absolute path to write a new fixture folder there.
    func testSavedTypesMatchTheNewestFixtures() throws {
        let output = ProcessInfo.processInfo.environment["RISTA_FIXTURES"].map { URL(filePath: $0) } ?? temporary!
        try writeSamples(to: Ledger(root: output))
        let newest = try contents(of: XCTUnwrap(fixtures().last))
        XCTAssertEqual(try contents(of: output), newest,
                       "A saved type changed. Keep the old fixtures readable and add a folder for this version.")
    }

    func testUnreadableSessionIsSetAsideInsteadOfReplaced() throws {
        let ledger = Ledger(root: temporary)
        let other = Session(id: UUID())
        try ledger.save(other)
        let folder = temporary.appending(path: "Session")
        let file = folder.appending(path: Session.phone.uuidString)
        XCTAssertNil(try ledger.reopen(Session.self, id: Session.phone))

        // An intact property list that lacks a field this build needs, then damaged bytes.
        let missing = try PropertyListSerialization.data(
            fromPropertyList: ["id": Session.phone.uuidString], format: .binary, options: 0)
        for (count, bytes) in [missing, Data("damaged".utf8)].enumerated() {
            try bytes.write(to: file)
            XCTAssertThrowsError(try ledger.reopen(Session.self, id: Session.phone)) {
                XCTAssertTrue($0 is Ledger.Unreadable)
            }
            XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
            try ledger.save(Session(id: Session.phone))
            let kept = try FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
                .filter { $0.lastPathComponent.contains(".unreadable-") }
            XCTAssertEqual(kept.count, count + 1)
            XCTAssertTrue(try kept.contains { try Data(contentsOf: $0) == bytes })
        }
        XCTAssertEqual(try Set(ledger.all(Session.self).map(\.id)), [other.id, Session.phone])

        // A record that can't be read at all stays where it is.
        try FileManager.default.removeItem(at: file)
        try FileManager.default.createDirectory(at: file, withIntermediateDirectories: false)
        XCTAssertThrowsError(try ledger.reopen(Session.self, id: Session.phone)) {
            XCTAssertFalse($0 is Ledger.Unreadable)
        }
        XCTAssertTrue(FileManager.default.fileExists(atPath: file.path))
    }

    private func contents(of root: URL) throws -> NSDictionary {
        let result = NSMutableDictionary()
        for type in try FileManager.default.contentsOfDirectory(atPath: root.path) {
            for name in try FileManager.default.contentsOfDirectory(atPath: root.appending(path: type).path) {
                let bytes = try Data(contentsOf: root.appending(path: type).appending(path: name))
                result["\(type)/\(name)"] = try PropertyListSerialization.propertyList(from: bytes, format: nil)
            }
        }
        return result
    }

    private func writeSamples(to ledger: Ledger) throws {
        func id(_ number: Int) -> UUID { UUID(uuidString: String(format: "00000000-0000-4000-8000-%012d", number))! }
        // A real vault holds a path and bookmark from the machine that made it. These fields are placeholders.
        func vault(_ number: Int, _ fields: [String: Any]) throws -> Vault {
            let fields = fields.merging(["id": id(number).uuidString, "identity": "1-\(number)"]) { $1 }
            return try PropertyListDecoder().decode(Vault.self, from: PropertyListSerialization.data(
                fromPropertyList: fields, format: .binary, options: 0))
        }
        let local = try vault(1, ["name": "Local"])
        let chosen = try vault(2, ["name": "Coast Journal", "location": "/Files/Coast Journal",
                                   "bookmark": Data("placeholder".utf8)])
        let path = "Logbook/The last ferry.md"
        let draft = Draft(id: id(3), vault: chosen.id, path: path, baseline: Data("# Fergeleie 🎧\r\n".utf8),
                          text: "# Fergeleie 🎧\r\nUlagret", fileID: "1-3", caret: 7)

        var phone = Session(id: Session.phone, vault: chosen)
        phone.paths = [path]
        phone.carets = [path: draft.caret]
        phone.drafts = [path: draft.id]
        phone.inbox = true
        phone.reviewed = ["Inbox/2026-12-19 0905 Ferry.md"]
        phone.query = "halyards"

        var layout = TabletLayout()
        layout.open("Ferry.md")
        layout.open("Sound.md", beside: true)
        layout.selections["Ferry.md"] = NSRange(location: 4, length: 2)
        layout.modes["Sound.md"] = "tasks"
        layout.inspector = true

        let date = Date(timeIntervalSince1970: 1_797_667_500)
        let zone = try XCTUnwrap(TimeZone(identifier: "Europe/Oslo"))
        let pending = Capture(id: id(5), date: date, zone: zone, text: "https://example.com")
        var reserved = Capture(id: id(6), date: date, zone: zone, text: "Ferry", vault: chosen.id)
        reserved.path = reserved.proposedPath

        var preferences = Preferences()
        preferences.id = id(7)
        preferences.apply(try PreferencesImport(Data("""
            {"format": "rista-preferences", "version": 1, "app": {"appearance": "light", "editor_font_size": 18},
             "vault": {"appearance": "dark", "editor_font_size": 20}}
            """.utf8)), to: chosen.id)

        try ledger.save(local)
        try ledger.save(chosen)
        try ledger.save(draft)
        try ledger.save(phone)
        try ledger.save(Session(id: id(4), vault: local, tabletLayout: layout))
        try ledger.save(pending)
        try ledger.save(reserved)
        try ledger.save(preferences)
    }
}
