import Foundation

struct Draft: Codable, Identifiable {
    var id = UUID()
    let vault: UUID
    let path: String
    var baseline: Data
    var text: String
    var fileID: String?
    var caret = 0
    var dirty: Bool { !baseline.elementsEqual(text.utf8) }
}

extension VaultFiles {
    // Persist the chosen name before writing. A retry must inspect exactly that name,
    // including after a crash between the Markdown write and removal from the queue.
    func reserve(_ capture: inout Capture, ledger: Ledger) throws {
        guard capture.vault == nil, capture.path == nil else { throw VaultError.conflict }
        guard !capture.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { throw VaultError.empty }
        guard capture.bytes.count <= Self.noteLimit else { throw VaultError.unsupported }
        let base = String(capture.proposedPath.dropLast(3))
        let pending = try ledger.all(Capture.self).filter { $0.vault == vault.id }
        guard !pending.contains(where: { $0.id == capture.id }) else { throw VaultError.conflict }
        let reservations = Set(pending.compactMap(\.path))
        var reserved = capture
        reserved.vault = vault.id
        reserved.path = try vault.access { root in
            var candidate = capture.proposedPath
            var count = 1
            while try reservations.contains(candidate) || FileManager.default.fileExists(atPath: Vault.target(candidate, in: root).path) {
                count += 1
                candidate = "\(base) \(count).md"
            }
            return candidate
        }
        try ledger.save(reserved)
        capture = reserved
    }

    func deliver(_ capture: Capture) throws {
        guard capture.vault == vault.id, let path = capture.path else { throw VaultError.conflict }
        do { try create(path, data: capture.bytes) }
        catch VaultError.occupied {
            guard try open(path).baseline == capture.bytes else { throw VaultError.conflict }
        }
    }
}
