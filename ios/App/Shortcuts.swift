import AppIntents
import Observation
import Foundation

@Observable @MainActor
final class IntentRouter {
    static let shared = IntentRouter()
    enum Request {
        case capture(Capture), daily(UUID)
        var id: UUID {
            switch self {
            case .capture(let item): item.id
            case .daily(let id): id
            }
        }
    }
    var request: Request?
}

struct CaptureIntent: AppIntent {
    static let title: LocalizedStringResource = "Review Inbox Capture"
    static let openAppWhenRun = true
    @Parameter(title: "Text") var text: String

    @MainActor func perform() async throws -> some IntentResult {
        let capture = Capture(text: text)
        guard capture.bytes.count <= VaultFiles.noteLimit else { throw VaultError.unsupported }
        try Ledger.captures.save(capture)
        IntentRouter.shared.request = .capture(capture)
        return .result()
    }
}

struct DailyIntent: AppIntent {
    static let title: LocalizedStringResource = "Open Daily Note"
    static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        IntentRouter.shared.request = .daily(UUID())
        return .result()
    }
}

struct RistaShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: CaptureIntent(), phrases: ["Capture in \(.applicationName)"],
                    shortTitle: "Capture in Inbox", systemImageName: "tray.and.arrow.down")
        AppShortcut(intent: DailyIntent(), phrases: ["Open today in \(.applicationName)"],
                    shortTitle: "Daily Note", systemImageName: "calendar")
    }
}
