import SwiftUI
import UniformTypeIdentifiers

struct TabletPane: ViewModifier {
    let workspace: Workspace
    let files: VaultFiles
    let path: String
    @Binding var draft: Draft?
    @Binding var mode: NoteView.Mode
    @Binding var attaching: Bool
    let edit: (String) -> Void
    let save: (Draft) -> Void
    @State private var choosing = false
    @State private var targeted = false
    @State private var mounted = false

    private var active: Bool { workspace.session.layout.selected == path }

    @ViewBuilder func body(content: Content) -> some View {
        if workspace.session.isTablet {
            VStack(spacing: 0) {
                if let draft {
                    bar(draft)
                    Divider()
                }
                content
            }
            .background(Color("Paper"))
            .overlay {
                if targeted { Rectangle().stroke(.tint, lineWidth: 2).allowsHitTesting(false) }
            }
            .onDrop(of: [TabletReference.type, .data], isTargeted: $targeted) { items in
                guard items.count == 1, let provider = items.first, let draft else { return false }
                insert(into: draft) { try await TabletDrop.read(provider, vault: files.vault) }
                return true
            }
            .sheet(isPresented: $choosing) {
                TabletLinkPicker(workspace: workspace, files: files) { load in
                    choosing = false
                    if let draft { insert(into: draft, load: load) }
                }
            }
            .onAppear {
                mounted = true
                if let saved = workspace.session.layout.modes[path], workspace.tablet.focus?.path != path {
                    mode = NoteView.Mode(rawValue: saved) ?? .write
                }
            }
            .onDisappear { mounted = false }
            .onChange(of: workspace.tablet.focus?.id) {
                if workspace.tablet.focus?.path == path { mode = .write }
            }
            .onChange(of: active && workspace.session.layout.inspector, initial: true) { _, inspect in
                if inspect { workspace.tablet.inspection = draft }
            }
            .onChange(of: mode) { workspace.session.layout.modes[path] = mode.rawValue }
            .onChange(of: workspace.tablet.heading, initial: true) { followHeading() }
            .onChange(of: draft?.text) {
                followHeading()
                if active && workspace.session.layout.inspector { workspace.tablet.inspection = draft }
            }
        } else { content }
    }

    private func followHeading() {
        guard active, let title = workspace.tablet.heading, let draft else { return }
        workspace.tablet.heading = nil
        let matches = Markdown.outline(draft.text).filter { $0.title == title }
        if matches.count == 1, let first = matches.first { workspace.focusEditor(path, at: first.id) }
    }

    private func bar(_ draft: Draft) -> some View {
        HStack(spacing: 0) {
            Button { workspace.focusEditor(path) } label: {
                Text(path)
                    .font(.subheadline.weight(active ? .medium : .regular))
                    .foregroundStyle(Color("Ink").opacity(active ? 1 : 0.68))
                    .lineLimit(1).truncationMode(.middle)
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(path)
            .accessibilityAddTraits(active ? .isSelected : [])
            Menu {
                Picker("Note tools", selection: Binding(get: { mode }, set: {
                    TabletSelection(workspace: workspace, path: path).activate()
                    mode = $0
                })) {
                    Label("Write", systemImage: "pencil").tag(NoteView.Mode.write)
                    Label("Tasks", systemImage: "checklist").tag(NoteView.Mode.tasks)
                    Label("Links", systemImage: "link").tag(NoteView.Mode.links)
                }
                Button("Attach file", systemImage: "paperclip") { attaching = true }
            } label: {
                Label("Note tools", systemImage: mode == .write ? "pencil" : mode == .tasks ? "checklist" : "link")
                    .frame(minWidth: 44, minHeight: 44)
            }
            Button { choosing = true } label: {
                Label("Insert link", systemImage: "link").frame(minWidth: 44, minHeight: 44)
            }
            .keyboardShortcut(active ? KeyboardShortcut("l", modifiers: [.command, .option]) : nil)
            .accessibilityHint("Choose or drop a file to link it at the cursor.")
            Button { save(draft) } label: {
                Label(draft.dirty ? "Save" : "Saved", systemImage: draft.dirty ? "square.and.arrow.down" : "checkmark")
                    .frame(minWidth: 44, minHeight: 44)
            }
            .tint(.accentColor)
            .disabled(!draft.dirty)
            .keyboardShortcut(active ? KeyboardShortcut("s") : nil)
        }
        .labelStyle(.iconOnly)
        .tint(Color("Ink"))
        .padding(.leading, 18).padding(.trailing, 8)
    }

    private func insert(into original: Draft, load: @escaping () async throws -> TabletDrop) {
        let selection = workspace.session.layout.selections[path]
        func current() -> Bool {
            mounted && workspace.files === files && draft?.id == original.id
                && draft?.baseline == original.baseline && draft?.text.utf8.elementsEqual(original.text.utf8) == true
                && workspace.session.layout.selections[path] == selection
        }
        Task {
            do {
                let drop = try await load()
                guard current() else { throw VaultError.conflict }
                let insertion = selection.map { NSMaxRange($0) } ?? original.caret
                let range = NSRange(location: insertion, length: 0)
                guard Range(range, in: original.text) != nil else { throw VaultError.conflict }
                let link = try await files.insert(drop, into: original)
                guard current() else { throw VaultError.conflict }
                let next = (original.text as NSString).replacingCharacters(in: range, with: link)
                mode = .write
                draft?.caret = insertion + link.utf16.count
                edit(next)
                workspace.focusEditor(path, at: insertion + link.utf16.count)
                await workspace.refresh()
            } catch CocoaError.userCancelled {
            } catch { workspace.error = error.localizedDescription }
        }
    }
}

extension TabletReference {
    static let type = UTType(exportedAs: "no.ogard.rista.vault-reference", conformingTo: .data)

    static func provider(_ vault: Vault, _ path: String, heading: String? = nil) -> NSItemProvider {
        let item = NSItemProvider()
        let reference = Result { try capture(in: vault, path: path, heading: heading) }
        item.registerDataRepresentation(forTypeIdentifier: Self.type.identifier, visibility: .ownProcess) { complete in
            do { complete(try JSONEncoder().encode(reference.get()), nil) }
            catch { complete(nil, error) }
            return nil
        }
        return item
    }
}

extension TabletDrop {
    static func read(_ provider: NSItemProvider, vault: Vault) async throws -> Self {
        try await withCheckedThrowingContinuation { continuation in
            if provider.hasItemConformingToTypeIdentifier(TabletReference.type.identifier) {
                provider.loadDataRepresentation(forTypeIdentifier: TabletReference.type.identifier) { data, error in
                    continuation.resume(with: Result {
                        guard let data else { throw error ?? VaultError.unavailable }
                        return .reference(try JSONDecoder().decode(TabletReference.self, from: data))
                    })
                }
            } else {
                provider.loadInPlaceFileRepresentation(forTypeIdentifier: UTType.data.identifier) { url, _, error in
                    continuation.resume(with: Result {
                        guard let url else { throw error ?? VaultError.unavailable }
                        return try read(url, vault: vault)
                    })
                }
            }
        }
    }
}
