import SwiftUI

struct NoteView: View {
    let workspace: Workspace
    let files: VaultFiles
    let path: String

    enum Mode: String { case write, tasks, links }
    @Environment(\.scenePhase) private var phase
    @State private var draft: Draft?
    @State private var mode = Mode.write
    @State private var busy = false
    @State private var attaching = false
    @State private var compare = false
    @State private var external: Draft?
    @State private var failure: String?
    @State private var recoveryFailure: String?

    var body: some View {
        VStack(spacing: 0) {
            if let failure {
                VStack(alignment: .leading) {
                    Text(failure).font(.callout)
                    if let draft {
                        HStack {
                            if external != nil { Button("Compare") { compare = true } }
                            Button("Save a copy") { save(draft, copy: true) }
                            ShareLink(item: draft.text)
                        }
                    } else { Button("Retry") { Task { await load() } } }
                }.padding()
            }
            if let recoveryFailure { Label(recoveryFailure, systemImage: "exclamationmark.triangle").padding() }
            if let draft {
                switch mode {
                case .write:
                    MarkdownEditor(text: Binding(get: { self.draft?.text ?? draft.text }, set: edit),
                                   caret: Binding(get: { self.draft?.caret ?? 0 }, set: setCaret),
                                   size: workspace.options.size ?? 16,
                                   tablet: workspace.session.isTablet ? TabletSelection(workspace: workspace, path: path) : nil)
                case .tasks: tasks(draft)
                case .links: links(draft)
                }
            } else if failure == nil { ProgressView() }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .modifier(TabletPane(workspace: workspace, files: files, path: path, draft: $draft, mode: $mode,
                             attaching: $attaching, edit: edit, save: { save($0) }))
        .background(Color("Paper"))
        .disabled(busy)
        .navigationBarBackButtonHidden(busy)
        .toolbar {
            if !workspace.session.isTablet, let draft {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(draft.dirty ? "Save" : "Saved") { save(draft) }
                        .disabled(busy || !draft.dirty).keyboardShortcut("s")
                }
                ToolbarItemGroup(placement: .bottomBar) {
                    Picker("Note tools", selection: $mode) {
                        Text("Write").tag(Mode.write)
                        Text("Tasks").tag(Mode.tasks)
                        Text("Links").tag(Mode.links)
                    }.pickerStyle(.segmented)
                    Spacer()
                    Button("Attach file", systemImage: "paperclip") { attaching = true }.disabled(busy)
                }
            }
        }
        .fileImporter(isPresented: $attaching, allowedContentTypes: [.data]) { result in
            Task {
                busy = true
                defer { busy = false }
                do {
                    let link = try await files.attach(result.get(), to: path)
                    if let draft {
                        let newline = draft.text.contains("\r\n") ? "\r\n" : "\n"
                        edit(draft.text + newline + link + newline)
                        mode = .write
                    }
                    await workspace.refresh()
                } catch { failure = error.localizedDescription }
            }
        }
        .sheet(isPresented: $compare) {
            NavigationStack {
                List {
                    Section("Local draft") { Text(draft?.text ?? "").textSelection(.enabled) }
                    Section("File on disk") { Text(external?.text ?? "").textSelection(.enabled) }
                    Button("Discard draft and reload file", role: .destructive) {
                        compare = false
                        Task { await reload() }
                    }
                }
                .navigationTitle("Compare versions")
                .toolbar { Button("Keep editing") { compare = false } }
            }
        }
        .task { await load() }
        .onChange(of: phase) { _, phase in
            if phase == .active { Task { await load() } }
            else { workspace.remember() }
        }
        .onDisappear { workspace.remember() }
    }

    private func tasks(_ draft: Draft) -> some View {
        let tasks = Markdown.tasks(draft.text)
        return List {
            Button("Add task", systemImage: "plus") {
                let newline = draft.text.contains("\r\n") ? "\r\n" : "\n"
                edit(draft.text + newline + "- [ ] ")
                setCaret(draft.text.utf16.count + newline.utf16.count + 6)
                mode = .write
            }
            .listRowBackground(Color.clear)
            ForEach(tasks) { item in
                Button { edit(item.toggling(in: draft.text)) } label: {
                    Label(item.title, systemImage: item.done ? "checkmark.square" : "square")
                        .foregroundStyle(item.done ? Color.secondary : Color("Ink"))
                        .strikethrough(item.done)
                }
                .accessibilityValue(item.done ? "Completed" : "Open")
                .listRowBackground(Color.clear)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
    }

    private func links(_ draft: Draft) -> some View {
        let links = Markdown.links(draft.text)
        return List {
            if links.isEmpty { Text("No links in this note.").listRowBackground(Color.clear) }
            ForEach(links, id: \.self) { link in
                if let target = link.resolve(from: path, paths: workspace.listing.paths) {
                    Button(workspace.session.isTablet ? link.path : target, systemImage: Markdown.isNote(target) ? "doc.text" : "paperclip") {
                        workspace.follow(link, to: target)
                    }
                } else {
                    LabeledContent(link.path, value: String(localized: "Unresolved or external"))
                }
            }
            .listRowBackground(Color.clear)
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
    }

    private func setCaret(_ offset: Int) {
        draft?.caret = offset
        workspace.session.carets[path] = offset
        if workspace.session.isTablet, workspace.session.layout.selections[path]?.location != offset {
            workspace.session.layout.selections[path] = NSRange(location: offset, length: 0)
        }
    }

    private func edit(_ text: String) {
        guard var current = draft else { return }
        current.text = text
        draft = current
        do {
            try Ledger.local.save(current)
            if workspace.session.drafts[path] != current.id {
                workspace.session.drafts[path] = current.id
                workspace.remember()
            }
            recoveryFailure = nil
        } catch { recoveryFailure = String(localized: "Local recovery failed. Save before leaving. \(error.localizedDescription)") }
    }

    private func load() async {
        guard !busy else { return }
        do {
            if draft == nil, let id = workspace.session.drafts[path] {
                do {
                    let local = try Ledger.local.load(Draft.self, id: id)
                    guard local.vault == files.vault.id, local.path == path else { throw VaultError.conflict }
                    draft = local
                    draft?.caret = workspace.session.carets[path] ?? local.caret
                } catch CocoaError.fileReadNoSuchFile {
                    // The app may have stopped after removing a committed draft.
                    workspace.session.drafts[path] = nil
                    workspace.remember()
                }
            }
            let fresh = try await files.open(path)
            guard !busy else { return }
            failure = nil
            external = nil
            if let draft, draft.dirty, !fresh.baseline.elementsEqual(draft.text.utf8) {
                if draft.baseline != fresh.baseline || draft.fileID != fresh.fileID {
                    external = fresh
                    failure = VaultError.conflict.localizedDescription
                }
            } else {
                try clearRecovery()
                draft = fresh
                draft?.caret = workspace.session.carets[path] ?? 0
            }
        } catch { failure = error.localizedDescription }
    }

    private func reload() async {
        busy = true
        defer { busy = false }
        do {
            let fresh = try await files.open(path)
            try clearRecovery()
            draft = fresh
        } catch { failure = error.localizedDescription }
    }

    private func clearRecovery() throws {
        if let draft, workspace.session.drafts[path] == draft.id {
            if workspace.session.isTablet { try workspace.validateDiscard(draft) }
            try Ledger.local.remove(draft)
            workspace.session.drafts[path] = nil
            workspace.remember()
        }
        failure = nil
        recoveryFailure = nil
        external = nil
    }

    private func save(_ current: Draft, copy: Bool = false) {
        guard !busy else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                if copy {
                    let name = (path as NSString).deletingPathExtension + " (recovered \(current.id.uuidString.prefix(8))).md"
                    try await files.create(name, data: Data(current.text.utf8))
                    if workspace.session.isTablet, workspace.files !== files { return }
                    try clearRecovery()
                    if workspace.session.isTablet {
                        if workspace.session.drafts[name] == nil, workspace.session.layout.openCopy(name, of: path) {
                            workspace.session.carets[name] = current.caret
                            workspace.remember()
                        } else {
                            await reload()
                        }
                    } else {
                        draft = nil
                        workspace.open(name)
                    }
                    await workspace.refresh()
                } else {
                    let saved = try await files.save(current)
                    try clearRecovery()
                    draft = saved
                }
            } catch {
                failure = error.localizedDescription
                external = try? await files.open(path)
            }
        }
    }
}
