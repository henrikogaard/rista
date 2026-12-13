import Foundation

struct TabletReference: Codable {
    let vault: UUID
    let path: String
    var heading: String?
    var fileID: String?

    static func capture(in vault: Vault, path: String, heading: String? = nil) throws -> Self {
        let identity = try vault.access { root in
            try Vault.resourceID(Vault.target(path, in: root), type: .typeRegular)
        }
        return Self(vault: vault.id, path: path, heading: heading, fileID: identity)
    }
}

struct TabletFile {
    let name: String
    let bytes: Data
}

enum TabletDrop {
    case reference(TabletReference)
    case file(TabletFile)

    // File providers only promise access until the callback returns.
    static func read(_ url: URL, vault: Vault) throws -> Self {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let prefix = try vault.access { $0.standardizedFileURL.path + "/" }
        let path = url.standardizedFileURL.path
        if path.hasPrefix(prefix) {
            return .reference(try TabletReference.capture(in: vault, path: String(path.dropFirst(prefix.count))))
        }
        let values = try url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey])
        guard url.isFileURL, values.isRegularFile == true, values.isSymbolicLink != true else { throw VaultError.unsafePath }
        let limit = Markdown.isNote(path) ? VaultFiles.noteLimit : 32 << 20
        return .file(TabletFile(name: url.lastPathComponent, bytes: try VaultFiles.read(url, limit: limit)))
    }
}

enum TabletLink {
    static func make(to target: String, from source: String, paths: [String], heading: String? = nil) throws -> String {
        guard paths.contains(source), paths.contains(target) else { throw VaultError.unavailable }
        let fragment = heading.map { "#" + $0 } ?? ""
        if target.hasSuffix(".md"), !target.contains(where: "#|[]?:".contains),
           heading?.contains(where: "#|[]?".contains) != true {
            let stem = String(target.dropLast(3))
            let short = (stem as NSString).lastPathComponent
            let matches = paths.filter {
                let name = ($0 as NSString).lastPathComponent as NSString
                return Markdown.isNote($0) && name.deletingPathExtension.caseInsensitiveCompare(short) == .orderedSame
            }
            let value = (matches.count == 1 ? short : stem) + fragment
            if Markdown.Link(path: value, wiki: true).resolve(from: source, paths: paths) == target {
                return "[[\(value)]]"
            }
        }
        // Delimiters in a filename are literal. Encode them separately from a
        // heading suffix so #, ? and duplicate root names cannot redirect a link.
        var markup = Markdown.attachmentLink(target, from: source)
        if ["svg", "avif", "bmp"].contains((target as NSString).pathExtension.lowercased()) {
            markup = "!" + markup
        }
        if let heading {
            let escaped = heading.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? heading
            markup = String(markup.dropLast()) + "#" + escaped + ")"
        }
        guard Markdown.links(markup).first?.resolve(from: source, paths: paths) == target
        else { throw VaultError.unsupported }
        return markup
    }
}

struct LinkedImportError: LocalizedError {
    var errorDescription: String? {
        String(localized: "This note may depend on its folder. Open the original vault to preserve links and metadata.")
    }
}

extension VaultFiles {
    func insert(_ drop: TabletDrop, into draft: Draft) throws -> String {
        guard draft.vault == vault.id else { throw VaultError.conflict }
        let saved = try open(draft.path)
        guard saved.baseline == draft.baseline, saved.fileID == draft.fileID else { throw VaultError.conflict }
        let listing = try list()
        guard listing.unavailable.isEmpty else { throw VaultError.unavailable }
        switch drop {
        case .reference(let item):
            guard item.vault == vault.id else { throw VaultError.unsafePath }
            let current = try TabletReference.capture(in: vault, path: item.path)
            guard item.fileID == current.fileID else { throw VaultError.conflict }
            if let heading = item.heading {
                let matches = Markdown.outline(try open(item.path).text).filter { $0.title == heading }
                guard matches.count == 1 else { throw VaultError.conflict }
            }
            return try TabletLink.make(to: item.path, from: draft.path, paths: listing.paths, heading: item.heading)
        case .file(let file):
            return try copyAndLink(file, from: draft.path, paths: listing.paths)
        }
    }

    private func copyAndLink(_ file: TabletFile, from source: String, paths: [String]) throws -> String {
        let name = file.name as NSString
        guard name.lastPathComponent == file.name, !file.name.hasPrefix(".") else { throw VaultError.unsafePath }
        let note = Markdown.isNote(file.name)
        if note {
            guard file.bytes.count <= Self.noteLimit, let text = String(data: file.bytes, encoding: .utf8),
                  !text.contains("\0") else { throw VaultError.unsupported }
            // A single file from Files has no trustworthy base for references,
            // HTML embeds or frontmatter paths. Keep these imports in place.
            guard !text.contains("["), !text.contains("<"), !text.hasPrefix("---"),
                  !text.hasPrefix("\u{feff}---") else { throw LinkedImportError() }
        }
        let folder = note ? (source as NSString).deletingLastPathComponent : "attachments"
        let prefix = folder.isEmpty ? "" : folder + "/"
        let ext = name.pathExtension.isEmpty ? "" : "." + name.pathExtension
        let existing = Set(paths)
        for index in 0...paths.count {
            let candidate = prefix + (index == 0 ? file.name : "\(name.deletingPathExtension) \(index)\(ext)")
            if existing.contains(candidate) {
                if try coordinated(candidate, writing: false, { try Self.read($0, limit: 32 << 20) }) == file.bytes {
                    return try TabletLink.make(to: candidate, from: source, paths: paths)
                }
                continue
            }
            let link = try TabletLink.make(to: candidate, from: source, paths: paths + [candidate])
            try create(candidate, data: file.bytes)
            return link
        }
        throw VaultError.occupied
    }
}
