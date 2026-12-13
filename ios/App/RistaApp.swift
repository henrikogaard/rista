import SwiftUI
import QuickLook

@main
struct RistaApp: App {
    var body: some Scene {
        WindowGroup(for: UUID.self) { $windowID in
            if UIDevice.current.userInterfaceIdiom == .pad {
                TabletScene(windowID: windowID)
            } else {
                WorkspaceView()
            }
        }
    }
}

struct WorkspaceView: View {
    @Environment(\.scenePhase) private var phase
    @State private var workspace: Workspace
    @State private var router = IntentRouter.shared

    init(sceneID: UUID = Session.phone) {
        _workspace = State(initialValue: Workspace(sceneID: sceneID))
    }

    var body: some View {
        @Bindable var workspace = workspace
        Group {
            if workspace.session.isTablet {
                if workspace.ready { TabletWorkspace(workspace: workspace) }
                else { ProgressView() }
            } else {
                NavigationStack(path: $workspace.session.paths) {
                    LibraryView(workspace: workspace)
                        .navigationDestination(for: String.self) { path in
                            if let files = workspace.files {
                                NoteView(workspace: workspace, files: files, path: path)
                                    .navigationTitle((path as NSString).lastPathComponent)
                                    .navigationBarTitleDisplayMode(.inline)
                                    .id(path)
                            }
                        }
                }
            }
        }
        .task { await workspace.restore(); route() }
        .onChange(of: phase) { _, phase in
            if phase == .active && workspace.ready { Task { await workspace.refresh(); route() } }
            else if workspace.ready { workspace.remember() }
        }
        .onChange(of: workspace.session.paths) { workspace.remember() }
        .onChange(of: router.request?.id) { route() }
        .onOpenURL { url in
            if url.absoluteString == "rista-mobile://capture" { router.request = .capture(Capture(text: "")) }
        }
        .quickLookPreview($workspace.previewURL)
        .sheet(item: $workspace.panel, onDismiss: { workspace.recoveries(); route() }) { panel in
            switch panel {
            case .capture(let capture): CaptureView(workspace: workspace, capture: capture)
            case .create(let path): CreateNote(workspace: workspace, path: path)
            case .preferences(let preview): ImportView(workspace: workspace, preview: preview)
            case .recovery: RecoveryView(workspace: workspace)
            }
        }
        .alert("Rísta", isPresented: Binding(get: { workspace.error != nil }, set: { if !$0 { workspace.error = nil } })) {
            Button("OK") {}
        } message: { Text(workspace.error ?? "") }
        .preferredColorScheme(scheme)
    }

    private var scheme: ColorScheme? {
        switch workspace.options.appearance {
        case "light": .light
        case "dark": .dark
        default: nil
        }
    }

    private func route() {
        guard (!workspace.session.isTablet || phase == .active), workspace.ready, workspace.panel == nil, let request = router.request else { return }
        router.request = nil
        guard workspace.files != nil else {
            workspace.error = String(localized: "Choose a vault to continue. Shared text stays in Pending captures.")
            workspace.recoveries()
            return
        }
        switch request {
        case .capture(let capture): workspace.panel = .capture(capture)
        case .daily: workspace.daily()
        }
    }
}
