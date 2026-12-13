import SwiftUI

struct TabletLinkPicker: View {
    let workspace: Workspace
    let files: VaultFiles
    let choose: (@escaping () async throws -> TabletDrop) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var importing = false

    var body: some View {
        NavigationStack {
            List {
                Button("Choose file in Files…", systemImage: "folder") { importing = true }
                Section("Vault files") {
                    ForEach(workspace.listing.paths.filter { query.isEmpty || $0.localizedCaseInsensitiveContains(query) },
                            id: \.self) { path in
                        Button(path) { choose { .reference(TabletReference(vault: files.vault.id, path: path)) } }
                            .onDrag { TabletReference(vault: files.vault.id, path: path).provider }
                    }
                }
            }
            .navigationTitle("Insert link")
            .searchable(text: $query, prompt: "Search files")
            .toolbar { Button("Cancel") { dismiss() } }
            .fileImporter(isPresented: $importing, allowedContentTypes: [.data]) { result in
                choose {
                    try await Task.detached { try TabletDrop.read(result.get(), vault: files.vault) }.value
                }
            }
        }
    }
}
