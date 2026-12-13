import AppKit

// A synthetic share uses a single-use, privately named board. The system
// clipboard is never inspected, even to verify that it did not change.
@main
struct CaptureTests {
    @MainActor
    static func main() async throws {
        let text = "Husk 🌙 — 東京"
        let link = URL(string: "https://example.org/a?x=1&y=2")!
        let file = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent("public/icon.png")
        for source: NSItemProviderWriting in [text as NSString, link as NSURL, file as NSURL] {
            let provider = NSItemProvider(object: source)
            let item = await withCheckedContinuation { continuation in
                ShareController.read(provider) { continuation.resume(returning: $0) }
            }
            guard let item else { fatalError("Expected a supported share") }
            let id = UUID()
            let url = URL(string: "rista-capture://share/" + id.uuidString)!
            let board = SharedItem.board(id)
            let data = try PropertyListEncoder().encode(item)
            precondition(board.setData(data, forType: SharedItem.type))
            guard let result = SharedItem.take(url) else { fatalError("Missing handoff") }
            precondition(SharedItem.take(url) == nil)
            if let fileURL = source as? URL, fileURL.isFileURL {
                let bytes = try Data(contentsOf: file)
                precondition(result.attachment == bytes && result.filename == "icon.png")
            } else {
                precondition(result.text == (source is NSString ? text : link.absoluteString))
            }
        }
        precondition(SharedItem.take(URL(string: "rista-capture://share/general")!) == nil)
        print("Text, URL, file and single-use handoffs passed")
    }
}
