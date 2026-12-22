import Foundation

struct Session: Codable, Identifiable {
    static let phone = UUID(uuidString: "3323FCE9-8619-4118-AEFB-049EFAB60B1E")!
    let id: UUID
    var vault: Vault?
    var tabletLayout: TabletLayout?
    var paths = [String]()
    var carets = [String: Int]()
    var drafts = [String: UUID]()
    var inbox = false
    var reviews = [UUID: Set<String>]()
    var query = ""

    var reviewed: Set<String> {
        get { vault.flatMap { reviews[$0.id] } ?? [] }
        set { if let vault { reviews[vault.id] = newValue } }
    }
}
