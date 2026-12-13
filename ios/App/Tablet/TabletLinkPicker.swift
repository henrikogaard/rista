import SwiftUI

struct TabletLinkPicker: View {
    let workspace: Workspace
    let files: VaultFiles
    let choose: (@escaping () async throws -> TabletDrop) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var importing = false
    @State private var heading = ""

    var body: some View {
        NavigationStack {
            List {
                Button("Choose file in Files…", systemImage: "folder") { importing = true }
                Section("Vault files") {
                    TextField("Heading (optional)", text: $heading)
                    ForEach(workspace.listing.paths.filter { query.isEmpty || $0.localizedCaseInsensitiveContains(query) },
                            id: \.self) { path in
                        Button(path) {
                            let title = heading.trimmingCharacters(in: .whitespaces)
                            choose {
                                .reference(try TabletReference.capture(in: files.vault, path: path,
                                                                       heading: title.isEmpty ? nil : title))
                            }
                        }.disabled(!heading.isEmpty && !Markdown.isNote(path))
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
