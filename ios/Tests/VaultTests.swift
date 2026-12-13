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

    func testNewFileAtSamePathAndVaultReauthorization() async throws {
        let path = "Trip.md"
        let bytes = Data("kept".utf8)
        try await files.create(path, data: bytes)
        var draft = try await files.open(path)
        draft.text = "mine"
        let renewed = try Vault(folder: folder, previous: files.vault)
        XCTAssertEqual(renewed.id, files.vault.id)
        let second = VaultFiles(renewed)
        let url = folder.appending(path: path)
        try FileManager.default.moveItem(at: url, to: folder.appending(path: "Old.md"))
        try bytes.write(to: url)
        do { _ = try await second.save(draft); XCTFail("Replaced a different file") }
        catch VaultError.conflict {}
        XCTAssertEqual(try Data(contentsOf: url), bytes)
    }

    func testMultiplePendingCapturesDoNotClaimOneDestination() async throws {
        var first = Capture(text: "Same")
        var second = first
        second.id = UUID()
        try await files.reserve(&first, ledger: ledger)
        try await files.reserve(&second, ledger: ledger)
        XCTAssertNotEqual(first.path, second.path)
        try await files.deliver(first)
        try await files.deliver(second)
        let listing = try await files.list()
        XCTAssertEqual(listing.notes.count, 2)
    }

    func testInboxSearchAndAttachmentRoundTrip() async throws {
        let source = folder.deletingLastPathComponent().appending(path: "Sound #1.pdf")
        let bytes = Data([0, 1, 2, 3])
        try bytes.write(to: source)
        let path = "Inbox/Field.md"
        let link = try await files.attach(source, to: path)
        try await files.create(path, data: Data("Halyards 🎧\n\(link)".utf8))
        try await files.create("Broken.md", data: Data([0xff]))
        let listing = try await files.list()
        let found = try await files.search("halyards", in: listing)
        XCTAssertEqual(found.notes, [path])
        XCTAssertEqual(found.unavailable, ["Broken.md"])
        let target = try XCTUnwrap(Markdown.links(link).first?.resolve(from: path, paths: listing.paths))
        XCTAssertEqual(try Data(contentsOf: folder.appending(path: target)), bytes)
        try Data("changed".utf8).write(to: source)
        do { _ = try await files.attach(source, to: path); XCTFail("Overwrote attachment") }
        catch VaultError.occupied {}
        XCTAssertEqual(try Data(contentsOf: folder.appending(path: target)), bytes)
    }

    func testSearchScalingOnLocalNotes() async throws {
        let clock = ContinuousClock()
        let content = Data((String(repeating: "Field notes 🎧\n", count: 40) + "halyards").utf8)
        for count in [10, 100] {
            for index in 0..<count {
                try content.write(to: folder.appending(path: "Trip \(index).md"))
            }
            let start = clock.now
            let listing = try await files.list()
            let listed = clock.now
            let first = try await files.search("halyards", in: listing)
            let searched = clock.now
            let repeatResult = try await files.search("halyards", in: listing)
            let end = clock.now
            XCTAssertEqual(first.notes.count, count)
            XCTAssertEqual(repeatResult.notes, first.notes)
            let report = "Notes \(count), list \(listed - start), search \(searched - listed), repeat \(end - searched)"
            let evidence = XCTAttachment(string: report)
            evidence.lifetime = .keepAlways
            add(evidence)
        }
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

    func testOpenEditAndSavePreserveUTF8BOM() async throws {
        let path = "Log.md"
        let original = Data("\u{feff}---\r\ntitle: Øy\r\n---\r\n- [ ] Ferry\r\n".utf8)
        try await files.create(path, data: original)
        var draft = try await files.open(path)
        XCTAssertEqual(Data(draft.text.utf8), original)
        XCTAssertFalse(draft.dirty)
        let task = try XCTUnwrap(Markdown.tasks(draft.text).first)
        draft.text = task.toggling(in: draft.text)
        _ = try await files.save(draft)
        let expected = Data("\u{feff}---\r\ntitle: Øy\r\n---\r\n- [x] Ferry\r\n".utf8)
        XCTAssertEqual(try Data(contentsOf: folder.appending(path: path)), expected)
        let reopened = try await files.open(path)
        XCTAssertEqual(Data(reopened.text.utf8), expected)
        XCTAssertFalse(reopened.dirty)
    }

    func testInitialBOMPreservesTaskOffsetsAndFenceRecognition() throws {
        let taskLine = "\u{feff}- [ ] Ferry 🎧\r\n"
        let fenced = "\u{feff}~~~\n- [ ] literal\n~~~\n- [ ] real\n"
        XCTAssertEqual(Markdown.tasks(fenced).map(\.title), ["real"])
        let task = try XCTUnwrap(Markdown.tasks(taskLine).first)
        XCTAssertEqual(Data(task.toggling(in: taskLine).utf8), Data("\u{feff}- [x] Ferry 🎧\r\n".utf8))
    }

    func testIndentedDelimitersRespectTheirContainer() {
        let code = "    ---\n\n- [ ] real"
        XCTAssertEqual(Markdown.tasks(code).map(\.title), ["real"])
        let fenced = "~~~\n    ~~~\n- [ ] literal\n~~~\n- [ ] real"
        XCTAssertEqual(Markdown.tasks(fenced).map(\.title), ["real"])
        let nested = "- Parent\n  ~~~\n      ~~~\n  - [ ] literal\n    ~~~\n    - [ ] nested"
        XCTAssertEqual(Markdown.tasks(nested).map(\.title), ["nested"])
    }

    func testIndentedCodeIsLiteralButNestedTasksRemainEditable() throws {
        let text = "    - [ ] sample\n\t- [x] tabbed\n\n- Parent 🎧\n    - [ ] nested\n"
            + "  1. Sublist\n     - [x] deeper\n\n           - [ ] list code\n"
            + "\nParagraph\n\n    - [ ] standalone\n\n- [ ] real\n"
        let tasks = Markdown.tasks(text)
        XCTAssertEqual(tasks.map(\.title), ["nested", "deeper", "real"])
        let edited = try XCTUnwrap(tasks.first).toggling(in: text)
        XCTAssertEqual(edited, text.replacingOccurrences(of: "[ ] nested", with: "[x] nested"))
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
        let output = try preferences.export(vault: id)
        let returned = try PreferencesImport(output)
        XCTAssertEqual(returned.app, preview.app)
        XCTAssertEqual(returned.vault, preview.vault)
        XCTAssertTrue(returned.skipped.isEmpty)
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: output) as? [String: Any])
        XCTAssertEqual(json["platform"] as? String, "ios")
        XCTAssertFalse(String(decoding: output, as: UTF8.self).contains(id.uuidString))
        XCTAssertEqual(try PreferencesImport(preferences.export(vault: nil)).vault, ReadingOptions())
        preferences.apply(preview, to: id)
        try ledger.save(preferences)
        var restored = try ledger.load(Preferences.self, id: preferences.id)
        restored.restore()
        XCTAssertEqual(restored.effective(id).size, 18)
        XCTAssertEqual(restored.effective(id).appearance, "light")
        let invalid = try PreferencesImport(Data(#"{"format":"rista-preferences","version":1,"app":{"appearance":"x","editor_font_size":true},"vault":{"editor_font_size":29}}"#.utf8))
        preferences.apply(invalid, to: id)
        XCTAssertEqual(preferences.effective(id).size, 20)
        XCTAssertEqual(invalid.skipped.count, 3)
        for bad in [#"{"format":"rista-preferences","version":2}"#, #"{"format":"x","version":1}"#] {
            XCTAssertThrowsError(try PreferencesImport(Data(bad.utf8)))
        }
    }
}
