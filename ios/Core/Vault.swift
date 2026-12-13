import Foundation

enum VaultError: LocalizedError {
    case unavailable, unsafePath, conflict, unsupported, empty, occupied
    var errorDescription: String? {
        switch self {
        case .unavailable: String(localized: "Folder access changed. Choose the folder again in Files or recover a copy locally.")
        case .unsafePath: String(localized: "Choose a visible file inside this vault. Symbolic links aren’t followed.")
        case .conflict: String(localized: "The file changed outside this editor. Compare it with your draft or save a separate copy.")
        case .unsupported: String(localized: "Use a UTF-8 Markdown note up to 2 MiB or an attachment up to 32 MiB.")
        case .empty: String(localized: "Enter some text before saving.")
        case .occupied: String(localized: "This name is already in use. The existing file was left unchanged.")
        }
    }
}

struct Vault: Codable, Identifiable {
    let id: UUID
    let name: String
    let location: String?
    let bookmark: Data?
    private let identity: String

    init(folder: URL, local: Bool = false, previous: Vault? = nil) throws {
        let scoped = folder.startAccessingSecurityScopedResource()
        defer { if scoped { folder.stopAccessingSecurityScopedResource() } }
        identity = try Self.resourceID(folder, type: .typeDirectory)
        name = folder.lastPathComponent
        location = local ? nil : folder.standardizedFileURL.path
        bookmark = local ? nil : try folder.bookmarkData(options: .minimalBookmark)
        if let previous, previous.identity == identity, previous.location == location {
            id = previous.id
        } else { id = UUID() }
    }

    static func create(_ name: String) throws -> Vault {
        guard !name.contains("/") else { throw VaultError.unsafePath }
        let folder = try target(name, in: .documentsDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
        return try Vault(folder: folder, local: true)
    }

    static func resourceID(_ url: URL, type: FileAttributeType) throws -> String {
        let attributes = try FileManager.default.attributesOfItem(atPath: url.path)
        guard url.isFileURL, attributes[.type] as? FileAttributeType == type,
              let device = attributes[.systemNumber], let node = attributes[.systemFileNumber]
        else { throw VaultError.unavailable }
        return "\(device)-\(node)"
    }

    func access<T>(_ body: (URL) throws -> T) throws -> T {
        var stale = false
        let url: URL
        if let bookmark {
            url = try URL(resolvingBookmarkData: bookmark, options: [.withoutUI], bookmarkDataIsStale: &stale)
        } else {
            url = URL.documentsDirectory.appending(path: name)
        }
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        guard !stale, location == nil || url.standardizedFileURL.path == location,
              try Self.resourceID(url, type: .typeDirectory) == identity else { throw VaultError.unavailable }
        return try body(url)
    }

    static func target(_ path: String, in root: URL, parents: Bool = false) throws -> URL {
        var url = root
        let parts = path.components(separatedBy: "/")
        for part in parts {
            guard !part.isEmpty, !part.hasPrefix("."), !part.contains("\\"),
                  !part.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains)
            else { throw VaultError.unsafePath }
        }
        for (index, part) in parts.enumerated() {
            url.appendPathComponent(part)
            let directory = index < parts.count - 1
            do {
                let type = try FileManager.default.attributesOfItem(atPath: url.path)[.type] as? FileAttributeType
                guard type == (directory ? .typeDirectory : .typeRegular) else { throw VaultError.unsafePath }
            } catch let error as CocoaError where [.fileNoSuchFile, .fileReadNoSuchFile].contains(error.code) {
                if directory && parents {
                    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: false)
                }
            }
        }
        return url
    }
}

struct Listing {
    let id = UUID()
    var paths = [String]()
    var unavailable = [String]()
    var notes: [String] { paths.filter(Markdown.isNote) }
}

actor VaultFiles {
    nonisolated let vault: Vault
    init(_ vault: Vault) { self.vault = vault }

    func list() throws -> Listing {
        try vault.access { root in
            var listing = Listing()
            let keys: Set<URLResourceKey> = [.isSymbolicLinkKey, .isDirectoryKey, .isRegularFileKey]
            func visit(_ folder: URL, prefix: String) throws {
                let children = try FileManager.default.contentsOfDirectory(
                    at: folder, includingPropertiesForKeys: Array(keys), options: [.skipsHiddenFiles])
                for file in children {
                    let path = prefix + file.lastPathComponent
                    do {
                        let values = try file.resourceValues(forKeys: keys)
                        guard values.isSymbolicLink != true else { continue }
                        if values.isDirectory == true { try visit(file, prefix: path + "/") }
                        else if values.isRegularFile == true { listing.paths.append(path) }
                    } catch { listing.unavailable.append(path) }
                }
            }
            try visit(root, prefix: "")
            listing.paths.sort { $0.localizedStandardCompare($1) == .orderedAscending }
            return listing
        }
    }

    func coordinated<T>(_ path: String, writing: Bool, parents: Bool = false,
                        _ operation: (URL) throws -> T) throws -> T {
        try vault.access { root in
            let url = try Vault.target(path, in: root, parents: parents)
            let coordinator = NSFileCoordinator()
            var result: Result<T, Error>?
            var failure: NSError?
            func apply(_ file: URL) {
                result = Result {
                    let checked = try Vault.target(path, in: root)
                    guard checked.standardizedFileURL.path == file.standardizedFileURL.path
                    else { throw VaultError.unsafePath }
                    if writing, NSFileVersion.unresolvedConflictVersionsOfItem(at: file)?.isEmpty == false {
                        throw VaultError.conflict
                    }
                    return try operation(file)
                }
            }
            if writing {
                coordinator.coordinate(writingItemAt: url, options: [], error: &failure, byAccessor: apply)
            } else {
                coordinator.coordinate(readingItemAt: url, options: .withoutChanges, error: &failure, byAccessor: apply)
            }
            if let failure { throw failure }
            guard let result else { throw VaultError.unavailable }
            return try result.get()
        }
    }

    static let noteLimit = 2 * 1024 * 1024

    static func read(_ url: URL, limit: Int = noteLimit) throws -> Data {
        let status = try url.resourceValues(forKeys: [.ubiquitousItemDownloadingStatusKey])
        guard status.ubiquitousItemDownloadingStatus != .notDownloaded else { throw VaultError.unavailable }
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        let size = try handle.seekToEnd()
        guard size <= limit else { throw VaultError.unsupported }
        try handle.seek(toOffset: 0)
        let bytes = try handle.read(upToCount: limit + 1) ?? Data()
        guard bytes.count == size else { throw VaultError.unavailable }
        return bytes
    }

    func open(_ path: String) throws -> Draft {
        try coordinated(path, writing: false) { url in
            let identity = try Vault.resourceID(url, type: .typeRegular)
            let bytes = try Self.read(url)
            // Preserve a leading BOM. The byte comparison rejects any repaired UTF-8.
            let text = String(decoding: bytes, as: UTF8.self)
            guard Markdown.isNote(path), !text.contains("\0"),
                  bytes.elementsEqual(text.utf8) else { throw VaultError.unsupported }
            return Draft(vault: vault.id, path: path, baseline: bytes, text: text, fileID: identity)
        }
    }

    func create(_ path: String, data: Data) throws {
        if Markdown.isNote(path), data.count > Self.noteLimit { throw VaultError.unsupported }
        try coordinated(path, writing: true, parents: true) { url in
            guard !FileManager.default.fileExists(atPath: url.path) else { throw VaultError.occupied }
            try data.write(to: url, options: .withoutOverwriting)
        }
    }

    func save(_ draft: Draft) throws -> Draft {
        guard draft.vault == vault.id, Markdown.isNote(draft.path) else { throw VaultError.unsafePath }
        let bytes = Data(draft.text.utf8)
        guard bytes.count <= Self.noteLimit else { throw VaultError.unsupported }
        return try coordinated(draft.path, writing: true) { url in
            let disk = try Self.read(url)
            if disk != bytes {
                guard disk == draft.baseline, try Vault.resourceID(url, type: .typeRegular) == draft.fileID
                else { throw VaultError.conflict }
                try bytes.write(to: url, options: .atomic)
            }
            var saved = draft
            saved.baseline = bytes
            saved.fileID = try Vault.resourceID(url, type: .typeRegular)
            return saved
        }
    }

    func search(_ query: String, in listing: Listing) throws -> Listing {
        var results = Listing()
        for path in listing.notes {
            try Task.checkCancellation()
            do {
                if try path.localizedCaseInsensitiveContains(query)
                    || open(path).text.localizedCaseInsensitiveContains(query) {
                    results.paths.append(path)
                }
            } catch { results.unavailable.append(path) }
        }
        return results
    }

    func preview(_ path: String) throws -> URL {
        let bytes = try coordinated(path, writing: false) { try Self.read($0, limit: 32 << 20) }
        let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
        let copy = directory.appending(path: (path as NSString).lastPathComponent)
        try bytes.write(to: copy)
        return copy
    }

    func attach(_ source: URL, to path: String) throws -> String {
        let scoped = source.startAccessingSecurityScopedResource()
        defer { if scoped { source.stopAccessingSecurityScopedResource() } }
        let bytes = try Self.read(source, limit: 32 << 20)
        let destination = "attachments/" + source.lastPathComponent
        try create(destination, data: bytes)
        return Markdown.attachmentLink(destination, from: path)
    }
}
