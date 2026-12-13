import SwiftUI
import UniformTypeIdentifiers

extension Markdown {
    static func noteTitle(_ path: String) -> String {
        ((path as NSString).lastPathComponent as NSString).deletingPathExtension
    }
}

struct LibraryView: View {
    @Bindable var workspace: Workspace
    @State private var picker = UTType.folder
    @State private var importing = false
    @State private var exporting = false
    @State private var document: ProfileDocument?
    @State private var creating = false
    @State private var name = ""
    @State private var matches = Listing()
    @State private var showReviewed = false
    @State private var recent = [Vault]()

    var body: some View {
        List {
            if let message = workspace.accessError {
                Section("Folder unavailable") {
                    Text(message)
                    folderButton
                    Button("Retry") { Task { await workspace.refresh() } }
                }
            }
            if workspace.files == nil {
                Section {
                    Label("Your Markdown stays in the folder you choose.", systemImage: "folder")
                    createButton
                    folderButton
                }
            }
            if !workspace.captures.isEmpty {
                Section("Pending captures") {
                    ForEach(workspace.captures) { capture in
                        Button { workspace.panel = .capture(capture) } label: {
                            Label(capture.text, systemImage: "tray.and.arrow.down").lineLimit(2)
                        }
                    }
                }
            }
            if !workspace.drafts.isEmpty {
                Button("Recover drafts (\(workspace.drafts.count))", systemImage: "clock.arrow.circlepath") {
                    if workspace.session.isTablet { workspace.recoveries() }
                    workspace.panel = .recovery
                }
            }
            if workspace.files != nil { notes }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Color("Paper"))
        .navigationTitle(workspace.session.vault?.name ?? "Rísta")
        .searchable(text: $workspace.session.query, prompt: "Search paths and Markdown")
        .task(id: search) { await find() }
        .onAppear { workspace.recoveries(); recent = (try? Ledger.local.all(Vault.self)) ?? [] }
        .refreshable { await workspace.refresh() }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    createButton
                    folderButton
                    ForEach(recent) { vault in
                        Button(vault.name + " · " + (vault.location ?? String(localized: "On this device"))) { select { vault } }
                    }
                    Divider()
                    Button("Import preferences…", systemImage: "gearshape") { picker = .json; importing = true }
                    Menu("Export preferences…", systemImage: "square.and.arrow.up") {
                        Button("App only") { export(nil) }
                        if let vault = workspace.session.vault {
                            Button("App and \(vault.name) overrides") { export(vault.id) }
                        }
                    }
                    if workspace.preferences.canRestore {
                        Button("Restore previous preferences", systemImage: "arrow.uturn.backward") {
                            do {
                                var previous = workspace.preferences
                                previous.restore()
                                try Ledger.local.save(previous)
                                workspace.preferences = previous
                            } catch { workspace.error = error.localizedDescription }
                        }
                    }
                } label: { Label("Vault and settings", systemImage: "folder.badge.gearshape") }
            }
            if workspace.files != nil {
                ToolbarItemGroup(placement: .bottomBar) {
                    Button(workspace.session.inbox ? "All notes" : "Inbox",
                           systemImage: workspace.session.inbox ? "doc.on.doc" : "tray") {
                        workspace.session.inbox.toggle()
                        workspace.remember()
                    }
                    Spacer()
                    Button("Today", systemImage: "calendar") { workspace.daily() }
                        .keyboardShortcut("d", modifiers: [.command, .shift])
                    Spacer()
                    Button("New note", systemImage: "square.and.pencil") { workspace.panel = .create("") }
                        .keyboardShortcut("n")
                    Spacer()
                    Button("Capture", systemImage: "tray.and.arrow.down") { workspace.panel = .capture(Capture(text: "")) }
                        .keyboardShortcut("i", modifiers: [.command, .shift])
                }
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [picker], onCompletion: handle)
        .fileExporter(isPresented: $exporting, document: document, contentType: .json,
                      defaultFilename: "rista-preferences") { result in
            if case .failure(let error) = result { workspace.error = error.localizedDescription }
        }
        .alert("New local vault", isPresented: $creating) {
            TextField("Folder name", text: $name)
            Button("Create") { select { try Vault.create(name) } }.disabled(name.isEmpty)
            Button("Cancel", role: .cancel) {}
        }
    }

    private var createButton: some View {
        Button("Create local vault…", systemImage: "folder.badge.plus") { name = ""; creating = true }
    }

    private var folderButton: some View {
        Button("Choose folder in Files…", systemImage: "folder") { picker = .folder; importing = true }
    }

    private var search: Search {
        Search(listing: workspace.listing.id, query: workspace.session.query)
    }

    private struct Search: Equatable {
        let listing: UUID
        let query: String
    }

    private func find() async {
        guard !search.query.isEmpty, let files = workspace.files else { matches = Listing(); return }
        matches = Listing()
        do {
            try await Task.sleep(for: .milliseconds(250))
            let result = try await files.search(search.query, in: workspace.listing)
            try Task.checkCancellation()
            matches = result
        } catch is CancellationError {} catch { workspace.error = error.localizedDescription }
    }

    @ViewBuilder private func noteLabel(_ path: String, active: Bool) -> some View {
        let title = Text(Markdown.noteTitle(path))
            .fontWeight(active ? .medium : .regular)
            .foregroundStyle(Color("Ink"))
        let detail = path.hasSuffix(".md") ? (path as NSString).deletingLastPathComponent : path
        if detail.isEmpty {
            title
        } else {
            let folder = Text(detail)
                .font(.caption).foregroundStyle(Color("Ink").opacity(0.68))
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .firstTextBaseline) {
                    title
                    Spacer(minLength: 12)
                    folder
                }
                VStack(alignment: .leading, spacing: 2) {
                    title
                    folder.lineLimit(1).truncationMode(.middle)
                }
            }
        }
    }

    @ViewBuilder private var notes: some View {
        let listing = search.query.isEmpty ? workspace.listing : matches
        let inbox = workspace.session.inbox
        let paths = listing.notes.filter { path in
            !inbox || (path.hasPrefix("Inbox/") && (showReviewed || !workspace.session.reviewed.contains(path)))
        }
        Section(inbox ? "Inbox" : "Notes") {
            if inbox {
                Toggle("Show reviewed", isOn: $showReviewed)
                Text("Review status stays on this device. Files and links stay in place.").font(.footnote)
            }
            if !listing.unavailable.isEmpty { Text("Unavailable items: \(listing.unavailable.count)").foregroundStyle(.secondary) }
            if paths.isEmpty { Text("No matching notes").foregroundStyle(.secondary) }
            ForEach(paths, id: \.self) { path in
                let active = workspace.session.isTablet && workspace.session.layout.selected == path
                HStack {
                    Button { workspace.open(path) } label: {
                        noteLabel(path, active: active)
                            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                            .contentShape(Rectangle())
                    }
                    .accessibilityLabel(path)
                    if inbox {
                        let reviewed = workspace.session.reviewed.contains(path)
                        Button(reviewed ? "Reopen" : "Reviewed", systemImage: reviewed ? "arrow.uturn.backward" : "checkmark") {
                            if reviewed { workspace.session.reviewed.remove(path) }
                            else { workspace.session.reviewed.insert(path) }
                            workspace.remember()
                        }.labelStyle(.iconOnly).frame(minWidth: 44, minHeight: 44)
                    }
                }
                .buttonStyle(.borderless)
                .modifier(TabletRow(workspace: workspace, path: path))
                .listRowInsets(EdgeInsets(top: 3, leading: 18, bottom: 3, trailing: 18))
                .listRowBackground(Color("Ink").opacity(active ? 0.09 : 0))
                .listRowSeparator(.hidden)
            }
        }
    }

    private func handle(_ result: Result<URL, Error>) {
        do {
            let url = try result.get()
            if picker == .json {
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                workspace.panel = .preferences(try PreferencesImport(VaultFiles.read(url)))
            } else {
                select { try Vault(folder: url, previous: recent.first { $0.location == url.standardizedFileURL.path }) }
            }
        } catch { workspace.error = error.localizedDescription }
    }

    private func export(_ vault: UUID?) {
        do {
            document = ProfileDocument(data: try workspace.preferences.export(vault: vault))
            exporting = true
        } catch { workspace.error = error.localizedDescription }
    }

    private func select(_ selection: @escaping () throws -> Vault) {
        Task {
            do {
                try await workspace.select(selection())
                recent = try Ledger.local.all(Vault.self)
            } catch { workspace.error = error.localizedDescription }
        }
    }
}

private struct ProfileDocument: FileDocument {
    static let readableContentTypes: [UTType] = [.json]
    let data: Data
    init(data: Data) { self.data = data }
    init(configuration: ReadConfiguration) throws {
        guard let bytes = configuration.file.regularFileContents else { throw CocoaError(.fileReadCorruptFile) }
        data = bytes
    }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}
