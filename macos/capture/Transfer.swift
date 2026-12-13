import AppKit
import UniformTypeIdentifiers

// Only a share initiated by the user creates a handoff. Its URL carries
// a random identifier, never the selection, a file path or a write command.
struct SharedItem: Codable {
    var text = ""
    var attachment: Data?
    var filename: String?

    static let limit = 2 * 1024 * 1024
    static let formats: [UTType] = [.png, .jpeg, .gif, .pdf]
    static let type = NSPasteboard.PasteboardType("no.ogard.rista.capture.item")

    static func file(_ url: URL) throws -> SharedItem {
        guard url.isFileURL,
              try url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true
        else { throw CocoaError(.fileReadUnsupportedScheme) }
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        guard let bytes = try handle.read(upToCount: limit + 1), bytes.count <= limit else {
            throw CocoaError(.fileReadTooLarge)
        }
        return SharedItem(attachment: bytes, filename: url.lastPathComponent)
    }

    static func board(_ id: UUID) -> NSPasteboard {
        NSPasteboard(name: .init("no.ogard.rista.capture." + id.uuidString))
    }

    static func take(_ url: URL) -> SharedItem? {
        guard url.scheme == "rista-capture", url.host == "share",
              let id = UUID(uuidString: url.lastPathComponent) else { return nil }
        let handoff = board(id)
        defer { handoff.releaseGlobally() }
        guard let data = handoff.data(forType: type), data.count <= limit + 8192 else { return nil }
        return try? PropertyListDecoder().decode(Self.self, from: data)
    }
}
