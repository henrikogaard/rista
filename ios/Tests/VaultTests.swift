import XCTest

final class VaultTests: XCTestCase {
    private var folder: URL!
    private var files: VaultFiles!
    private var ledger: Ledger!

    override func setUpWithError() throws {
        let temporary = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        folder = temporary.appending(path: "Coast")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        files = VaultFiles(try Vault(folder: folder))
        ledger = Ledger(root: temporary.appending(path: "State"))
    }

    override func tearDownWithError() throws {
        try FileManager.default.removeItem(at: folder.deletingLastPathComponent())
    }

    func testDraftSurvivesRestartAndTwoWritersCannotOverwrite() async throws {
        let path = "Trips/Lead.markdown"
        let original = "---\nunknown: [one, two]\n---\n[[Río]] ==text==\n"
        try await files.create(path, data: Data(original.utf8))
        var first = try await files.open(path)
        var second = try await files.open(path)
        first.text += "1"
        second.text += "2"
        try ledger.save(second)
        _ = try await files.save(first)
        let recovered = try Ledger(root: ledger.root).all(Draft.self)
        XCTAssertEqual(recovered.map(\.text), [second.text])
        do {
            _ = try await files.save(second)
            XCTFail("Conflicting edit saved")
        } catch VaultError.conflict {}
        XCTAssertEqual(try Data(contentsOf: folder.appending(path: path)), Data(first.text.utf8))
    }

    func testMissingChangedAndInvalidFilesAreNeverBlanked() async throws {
        let path = "Note.md"
        let file = folder.appending(path: path)
        try Data("aa".utf8).write(to: file)
        var draft = try await files.open(path)
        draft.text = "new"
        for data in [Data("bb".utf8), Data([0xff]), nil] {
            if let data { try data.write(to: file) } else { try FileManager.default.removeItem(at: file) }
            do { _ = try await files.save(draft); XCTFail("Unexpected save") } catch {}
            XCTAssertEqual(try? Data(contentsOf: file), data)
            if data != Data("bb".utf8) {
                do { _ = try await files.open(path); XCTFail("Unexpected read") } catch {}
            }
        }
    }

    func testFolderReplacementAndPathEscapesRefused() async throws {
        let link = folder.appending(path: "linked")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: folder.deletingLastPathComponent())
        for path in ["linked/a.md", "../a.md", ".rista/a.md", "/absolute.md", "folder//a.md"] {
            do { try await files.create(path, data: Data()); XCTFail(path) } catch {}
        }
        try FileManager.default.moveItem(at: folder, to: folder.appendingPathExtension("old"))
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
        do { try await files.create("a.md", data: Data()); XCTFail("Folder was replaced") } catch {}
    }

    func testInterruptedCaptureReusesReservedNameAndNeverReplaysInAnotherVault() async throws {
        var capture = Capture(text: "The [[ferry]] / log\nExact text")
        let path = capture.proposedPath
        XCTAssertTrue(path.hasSuffix(" The ferry log.md"))
        try await files.create(path, data: Data("existing".utf8))
        try await files.reserve(&capture, ledger: ledger)
        let reserved = try XCTUnwrap(capture.path)
        XCTAssertTrue(reserved.hasSuffix(" 2.md"))
        try await files.deliver(capture)
        let pending = try XCTUnwrap(ledger.all(Capture.self).first)
        try await files.deliver(pending)
        let listing = try await files.list()
        XCTAssertEqual(listing.paths.sorted(), [path, reserved].sorted())
        XCTAssertEqual(try String(contentsOf: folder.appending(path: path), encoding: .utf8), "existing")
        let saved = try String(contentsOf: folder.appending(path: reserved), encoding: .utf8)
        XCTAssertTrue(saved.hasSuffix("---\nThe [[ferry]] / log\nExact text\n"))
        let other = VaultFiles(try Vault(folder: folder))
        do { try await other.deliver(pending); XCTFail("Wrong vault") } catch {}
        try Data("edited".utf8).write(to: folder.appending(path: reserved))
        do { try await files.deliver(pending); XCTFail("Replaced modified capture") } catch {}
    }

    func testTaskEditPreservesBOMYAMLUnknownSyntaxFencesAndCRLF() throws {
        let text = "\u{feff}---\r\n- [ ] fake\r\n---\r\n🎧 [[Río]]\r\n~~~\r\n- [ ] code\r\n~~~\r\n- [ ] real ^id\r\n"
        let tasks = Markdown.tasks(text)
        XCTAssertEqual(tasks.count, 1)
        let edited = try XCTUnwrap(tasks.first).toggling(in: text)
        XCTAssertEqual(Data(edited.utf8), Data(text.replacingOccurrences(of: "[ ] real", with: "[x] real").utf8))
    }

    func testRelativeReferencesAmbiguityAndAttachments() {
        let from = "Log/Start.md"
        let paths = ["A/Río.md", "B/Río.md", "Log/Name.md", "attachments/Sound #1.pdf"]
        let source = "[[Río|ambiguous]] [[A/Río#heading]] [note][n] ![file](../attachments/Sound%20%231.pdf)\n[n]: Name.md"
        let resolved = Markdown.links(source).compactMap { $0.resolve(from: from, paths: paths) }
        XCTAssertEqual(Set(resolved), Set([paths[0], paths[2], paths[3]]))
        XCTAssertEqual(Markdown.attachmentLink("attachments/Sound #1.pdf", from: from),
                       "[Sound #1.pdf](../attachments/Sound%20%231.pdf)")
    }

    func testPreferencesPreviewAndExplicitVaultSelection() throws {
        let data = Data(#"{"format":"rista-preferences","version":1,"platform":"macos","app":{"appearance":"light","editor_font_size":18,"show_line_numbers":true},"vault":{"appearance":"dark","editor_font_size":20}}"#.utf8)
        let preview = try PreferencesImport(data)
        XCTAssertEqual(preview.skipped, ["app.show_line_numbers"])
        var preferences = Preferences()
        let id = UUID()
        preferences.apply(preview, to: nil)
        XCTAssertEqual(preferences.effective(id).size, 18)
        preferences.apply(preview, to: id)
        XCTAssertEqual(preferences.effective(id).size, 20)
        XCTAssertEqual(preferences.effective(id).appearance, "dark")
        XCTAssertEqual(preferences.effective(UUID()).appearance, "light")
        let invalid = try PreferencesImport(Data(#"{"format":"rista-preferences","version":1,"app":{"appearance":"x","editor_font_size":true},"vault":{"editor_font_size":29}}"#.utf8))
        preferences.apply(invalid, to: id)
        XCTAssertEqual(preferences.effective(id).size, 20)
        XCTAssertEqual(invalid.skipped.count, 3)
        for bad in [#"{"format":"rista-preferences","version":2}"#, #"{"format":"x","version":1}"#] {
            XCTAssertThrowsError(try PreferencesImport(Data(bad.utf8)))
        }
    }
}
