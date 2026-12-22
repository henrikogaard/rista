import Foundation

/// One file per draft. An interrupted replacement leaves the previous revision readable.
struct Ledger {
    static let local = Ledger(root: URL.applicationSupportDirectory.appending(path: "Rista"))
    static var shared: Ledger? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.no.ogard.rista.mobile")
            .map { Ledger(root: $0.appending(path: "Captures")) }
    }
    static var captures: Ledger { shared ?? local }
    let root: URL

    private func directory<T>(_ type: T.Type) -> URL { root.appending(path: String(describing: type)) }

    func save<T: Encodable & Identifiable>(_ value: T) throws where T.ID == UUID {
        let folder = directory(T.self)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let bytes = try PropertyListEncoder().encode(value)
        try bytes.write(to: folder.appending(path: value.id.uuidString), options: .atomic)
    }

    func remove<T: Identifiable>(_ value: T) throws where T.ID == UUID {
        try FileManager.default.removeItem(at: directory(T.self).appending(path: value.id.uuidString))
    }

    func load<T: Decodable>(_ type: T.Type, id: UUID) throws -> T {
        let bytes = try Data(contentsOf: directory(type).appending(path: id.uuidString))
        return try PropertyListDecoder().decode(type, from: bytes)
    }

    struct Unreadable: Error {}

    /// Loads a record that is always saved under the same ID. A record this build can't
    /// decode is moved aside before throwing, so the next save can't replace it.
    func reopen<T: Decodable>(_ type: T.Type, id: UUID) throws -> T? {
        let file = directory(type).appending(path: id.uuidString)
        let bytes: Data
        do { bytes = try Data(contentsOf: file) } catch CocoaError.fileReadNoSuchFile { return nil }
        do { return try PropertyListDecoder().decode(type, from: bytes) } catch {
            try FileManager.default.moveItem(at: file, to: file.appendingPathExtension("unreadable-\(UUID().uuidString)"))
            throw Unreadable()
        }
    }

    func all<T: Decodable>(_ type: T.Type) throws -> [T] {
        let folder = directory(type)
        guard FileManager.default.fileExists(atPath: folder.path) else { return [] }
        let files = try FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
        return try files.filter { UUID(uuidString: $0.lastPathComponent) != nil }
            .map { try PropertyListDecoder().decode(type, from: Data(contentsOf: $0)) }
    }
}

struct Capture: Codable, Identifiable {
    var id = UUID()
    var date = Date()
    var zone = TimeZone.current
    var text: String
    var vault: UUID?
    var path: String?

    private func stamp(_ format: String) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = zone
        formatter.dateFormat = format
        return formatter.string(from: date)
    }

    var proposedPath: String {
        let first = text.prefix { !$0.isNewline }.filter { !"/\\:*?\"<>|#^[]".contains($0) }
        let words = first.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        var slug = String(words.prefix(40))
        if words.dropFirst(40).first?.isWhitespace == false, let cut = slug.lastIndex(of: " ") {
            slug = String(slug[..<cut])
        }
        slug = slug.trimmingCharacters(in: CharacterSet(charactersIn: ". "))
        return "Inbox/" + stamp("yyyy-MM-dd HHmm") + (slug.isEmpty ? "" : " " + slug) + ".md"
    }

    var bytes: Data {
        Data(("---\ncreated: " + stamp("yyyy-MM-dd'T'HH:mm:ss") + "\n---\n" + text
              + (text.utf8.last == 10 ? "" : "\n")).utf8)
    }
}
