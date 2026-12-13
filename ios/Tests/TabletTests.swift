import XCTest

final class TabletTests: XCTestCase {
    func testCompactAndExpandedPreservePanesAndSelectedRangePerTab() throws {
        var layout = TabletLayout()
        layout.open("Ferry.md")
        layout.open("Sound.md", beside: true)
        layout.selections["Ferry.md"] = NSRange(location: 4, length: 2)
        layout.inspector = true
        layout.modes["Sound.md"] = "links"
        layout.open("Ferry.md")
        XCTAssertEqual(layout.visible(split: false), ["Ferry.md"])
        XCTAssertEqual(layout.visible(split: true), ["Ferry.md", "Sound.md"])
        let data = try PropertyListEncoder().encode(layout)
        var restored = try PropertyListDecoder().decode(TabletLayout.self, from: data)
        XCTAssertEqual(restored, layout)
        restored.cycle(1)
        XCTAssertEqual(restored.selected, "Sound.md")
        restored.open("Third.md")
        XCTAssertEqual(restored.visible(split: true), ["Ferry.md", "Third.md"])
        restored.close("Third.md")
        XCTAssertEqual(restored.selected, "Ferry.md")
        XCTAssertNil(restored.secondary)
        restored.close("Ferry.md")
        XCTAssertEqual(restored.selected, "Sound.md")
        XCTAssertNil(restored.selections["Ferry.md"])
        restored.close("Sound.md")
        XCTAssertTrue(restored.visible(split: true).isEmpty)
        XCTAssertTrue(restored.modes.isEmpty)
    }

    func testNextPaneAndTabNeverShowTwoEditorsForOneDraft() {
        var layout = TabletLayout()
        layout.open("A.md", beside: true)
        layout.open("B.md")
        layout.cycle(-1)
        XCTAssertEqual(layout.selected, "A.md")
        layout.open("B.md", beside: true)
        layout.open("A.md", beside: true)
        XCTAssertEqual(layout.visible(split: true), ["A.md", "B.md"])
        layout.close("A.md")
        XCTAssertEqual(layout.primary, "B.md")
        XCTAssertNil(layout.secondary)
        layout.open("C.md", beside: true)
        layout.collapse()
        XCTAssertEqual(layout.selected, "C.md")
        XCTAssertEqual(layout.visible(split: true), ["C.md"])
        XCTAssertEqual(layout.tabs, ["B.md", "C.md"])
    }

    func testSavingAnInactiveCopyPreservesTheSelectedPaneOnEitherSide() throws {
        for source in ["A.md", "B.md"] {
            let peer = source == "A.md" ? "B.md" : "A.md"
            var layout = TabletLayout()
            layout.open("A.md")
            layout.open("B.md", beside: true)
            layout.open(peer)
            layout.selections[peer] = NSRange(location: 8, length: 3)
            layout.modes[peer] = "tasks"
            layout.selections[source] = NSRange(location: 2, length: 2)

            XCTAssertTrue(layout.openCopy("Recovered.md", of: source))
            XCTAssertEqual(layout.visible(split: true), ["A.md", "B.md"].map { $0 == source ? "Recovered.md" : $0 })
            XCTAssertEqual(layout.visible(split: false), [peer])
            XCTAssertEqual(layout.tabs, ["A.md", "B.md", "Recovered.md"])
            XCTAssertEqual(layout.selections[peer], NSRange(location: 8, length: 3))
            XCTAssertEqual(layout.modes[peer], "tasks")
            XCTAssertEqual(layout.selections["Recovered.md"], NSRange(location: 2, length: 2))
            let saved = try PropertyListEncoder().encode(layout)
            XCTAssertEqual(try PropertyListDecoder().decode(TabletLayout.self, from: saved), layout)
        }
    }

    func testCopyOnlyReplacesItsSourceWhileThatPaneIsStillOpen() {
        var layout = TabletLayout()
        layout.open("A.md")
        layout.open("B.md", beside: true)
        XCTAssertTrue(layout.openCopy("Recovered.md", of: "B.md"))
        XCTAssertEqual(layout.selected, "Recovered.md")
        XCTAssertEqual(layout.visible(split: true), ["A.md", "Recovered.md"])

        let before = layout
        XCTAssertFalse(layout.openCopy("Late.md", of: "B.md"))
        XCTAssertFalse(layout.openCopy("A.md", of: "Recovered.md"))
        XCTAssertEqual(layout, before)
    }

    func testOutlineJumpsInUTF16ThroughCRLFBOMEmojiMetadataAndCode() {
        let text = "\u{feff}---\r\n# metadata\r\n---\r\n# Ferry 🎧\r\n~~~\r\n# code\r\n~~~\r\n  ## Sound ##\r\n"
        let headings = Markdown.outline(text)
        XCTAssertEqual(headings.map(\.title), ["Ferry 🎧", "Sound"])
        XCTAssertEqual(headings.map(\.level), [1, 2])
        XCTAssertEqual(headings.last?.id, (text as NSString).range(of: "  ##").location)
        XCTAssertEqual(Markdown.outline("\u{feff}# Title\n#no\n####### nope\n    # sample").map(\.title), ["Title"])
    }

    func testLinksResolveToExactPathsWithDuplicateNamesAndFragments() throws {
        let source = "Log/Entry.md"
        let paths = [source, "A/Río.md", "B/Río.md", "Ferry.md", "A/Pier #2.md", "attachments/Old photo.png"]
        for target in paths.dropFirst() {
            let link = try TabletLink.make(to: target, from: source, paths: paths)
            XCTAssertEqual(Markdown.links(link).first?.resolve(from: source, paths: paths), target, link)
        }
        XCTAssertEqual(try TabletLink.make(to: "Ferry.md", from: source, paths: paths), "[[Ferry]]")
        let svg = "Log/coast.svg"
        XCTAssertEqual(try TabletLink.make(to: svg, from: source, paths: paths + [svg]),
                       "![coast.svg](../Log/coast.svg)")
        let link = try TabletLink.make(to: "B/Río.md", from: source, paths: paths, heading: "Tide")
        XCTAssertEqual(link, "[[B/Río#Tide]]")
        XCTAssertEqual(Markdown.links(link).first?.resolve(from: source, paths: paths), "B/Río.md")
        XCTAssertThrowsError(try TabletLink.make(to: "Moved.md", from: source, paths: paths))
        XCTAssertThrowsError(try TabletLink.make(to: "Ferry.md", from: "Missing.md", paths: paths))
    }

    func testDropChecksBaselineVaultAndTargetBeforeCopyingAndNeverReplaces() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let files = VaultFiles(try Vault(folder: folder))
        let path = "Log/Entry.md"
        try await files.create(path, data: Data("draft".utf8))
        let draft = try await files.open(path)
        let item = TabletFile(name: "Ferry.md", bytes: Data("# Ferry".utf8))
        let link = try await files.insert(.file(item), into: draft)
        XCTAssertEqual(link, "[[Ferry]]")
        let reference = try TabletReference.capture(in: files.vault, path: "Log/Ferry.md", heading: "Ferry")
        let heading = try await files.insert(.reference(reference), into: draft)
        XCTAssertEqual(heading, "[[Ferry#Ferry]]")
        let again = try await files.insert(.file(item), into: draft)
        XCTAssertEqual(again, link)
        let other = TabletFile(name: "Ferry.md", bytes: Data("other".utf8))
        let renamed = try await files.insert(.file(other), into: draft)
        XCTAssertEqual(renamed, "[[Ferry 1]]")
        let photo = TabletFile(name: "Map #2.png", bytes: Data([1, 2]))
        let image = try await files.insert(.file(photo), into: draft)
        XCTAssertEqual(image, "![Map #2.png](../attachments/Map%20%232.png)")
        let unsafe = TabletFile(name: "Unsafe.md", bytes: Data("[map](./Map.md)".utf8))
        for drop in [TabletDrop.file(unsafe), .reference(TabletReference(vault: UUID(), path: path)),
                     .reference(TabletReference(vault: files.vault.id, path: "Stale.md"))] {
            do { _ = try await files.insert(drop, into: draft); XCTFail("Accepted a stale or unsafe drop") } catch {}
        }
        let ferry = folder.appending(path: "Log/Ferry.md")
        try item.bytes.write(to: ferry, options: .atomic)
        do { _ = try await files.insert(.reference(reference), into: draft); XCTFail("Replaced target") }
        catch VaultError.conflict {}
        try draft.baseline.write(to: folder.appending(path: path), options: .atomic)
        do {
            _ = try await files.insert(.file(TabletFile(name: "New.md", bytes: Data())), into: draft)
            XCTFail("Stale editor")
        } catch VaultError.conflict {}
        let listing = try await files.list()
        XCTAssertEqual(Set(listing.paths), [path, "Log/Ferry.md", "Log/Ferry 1.md", "attachments/Map #2.png"])
        XCTAssertEqual(try Data(contentsOf: folder.appending(path: "Log/Ferry.md")), item.bytes)
    }

    func testInspectorScalingOnLocalMarkdown() {
        let clock = ContinuousClock()
        for count in [50, 500] {
            let text = (1...count).map { "## Entry \($0) 🎧\n- [ ] [[Ferry \($0)]]\n" }.joined()
            let start = clock.now
            let headings = Markdown.outline(text)
            let outline = clock.now
            let links = Markdown.links(text)
            let tasks = Markdown.tasks(text)
            let end = clock.now
            XCTAssertEqual(headings.count, count)
            XCTAssertEqual(links.count, count)
            XCTAssertEqual(tasks.count, count)
            let report = "Sections \(count), outline \(outline - start), full inspector \(end - start)"
            let evidence = XCTAttachment(string: report)
            evidence.lifetime = .keepAlways
            add(evidence)
        }
    }

    func testSeparateWindowsRecoverBothEditsAndRefuseStaleSave() async throws {
        let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        let folder = root.appending(path: "Notes")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let vault = try Vault(folder: folder)
        let first = VaultFiles(vault), second = VaultFiles(vault)
        let ledger = Ledger(root: root.appending(path: "Local"))
        try await first.create("A.md", data: Data("🎧\r\n".utf8))
        var a = try await first.open("A.md")
        var b = try await second.open("A.md")
        a.text += "One"
        b.text += "Two"
        try ledger.save(a)
        try ledger.save(b)
        _ = try await first.save(a)
        do { _ = try await second.save(b); XCTFail("Lost the first window’s edit") }
        catch VaultError.conflict {}
        let recovered = try ledger.all(Draft.self)
        XCTAssertEqual(Set(recovered.map(\.id)), [a.id, b.id])
        XCTAssertEqual(recovered.first { $0.id == b.id }?.text, b.text)
        XCTAssertEqual(try Data(contentsOf: folder.appending(path: "A.md")), Data(a.text.utf8))
    }
}
