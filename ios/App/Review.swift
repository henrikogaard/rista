import SwiftUI

struct CaptureView: View {
    let workspace: Workspace
    @State var capture: Capture
    @State private var failure: String?
    @State private var busy = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section("Destination") {
                    Text(workspace.session.vault?.name ?? String(localized: "Choose a vault first"))
                    if let location = workspace.session.vault?.location { Text(location).font(.caption) }
                    Text(capture.path ?? capture.proposedPath).font(.callout.monospaced())
                    if let target = capture.vault, target != workspace.session.vault?.id {
                        Text("Reopen the original vault to finish this capture.")
                    }
                }
                Section("Capture") {
                    TextEditor(text: $capture.text).frame(minHeight: 170).accessibilityLabel("Capture text")
                        .disabled(capture.path != nil || busy)
                        .onChange(of: capture.text) {
                            do { try Ledger.captures.save(capture); failure = nil }
                            catch { failure = error.localizedDescription }
                        }
                    if let failure { Text(failure) }
                    Button(capture.path == nil ? "Review destination" : "Save to Inbox") {
                        guard !busy, let files = workspace.files else { return }
                        busy = true
                        Task {
                            defer { busy = false }
                            do {
                                if capture.path == nil {
                                    var reserved = capture
                                    try await files.reserve(&reserved, ledger: .captures)
                                    capture = reserved
                                } else if let path = capture.path {
                                    try await files.deliver(capture)
                                    try Ledger.captures.remove(capture)
                                    workspace.open(path)
                                    dismiss()
                                    await workspace.refresh()
                                }
                            } catch { failure = error.localizedDescription }
                        }
                    }
                    .disabled(busy || workspace.files == nil || capture.text.isEmpty ||
                              (capture.vault != nil && capture.vault != workspace.session.vault?.id))
                }
                if !capture.text.isEmpty {
                    ShareLink(item: capture.text)
                    Button("Discard pending capture", role: .destructive) {
                        do { try Ledger.captures.remove(capture); dismiss() }
                        catch { failure = error.localizedDescription }
                    }.disabled(busy)
                }
            }
            .navigationTitle("Inbox capture")
            .toolbar { Button("Close") { dismiss() }.disabled(busy) }
            .interactiveDismissDisabled(busy)
        }
    }
}

struct CreateNote: View {
    let workspace: Workspace
    @State var path: String
    @State private var failure: String?
    @State private var busy = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section(workspace.session.vault?.name ?? "") {
                    TextField("Folder/Title.md", text: $path).textInputAutocapitalization(.never)
                    if let failure { Text(failure) }
                    Button("Create note") {
                        guard !busy, let files = workspace.files else { return }
                        let target = Markdown.isNote(path) ? path : path + ".md"
                        let title = ((target as NSString).lastPathComponent as NSString).deletingPathExtension
                        busy = true
                        Task {
                            defer { busy = false }
                            do {
                                try await files.create(target, data: Data("# \(title)\n\n".utf8))
                                workspace.open(target)
                                dismiss()
                                await workspace.refresh()
                            } catch { failure = error.localizedDescription }
                        }
                    }.disabled(busy || path.isEmpty)
                }
            }
            .navigationTitle("New note")
            .toolbar { Button("Cancel") { dismiss() }.disabled(busy) }
            .interactiveDismissDisabled(busy)
        }
    }
}

struct RecoveryView: View {
    let workspace: Workspace
    @Environment(\.dismiss) private var dismiss
    @State private var discard: Draft?
    @State private var failure: String?

    var body: some View {
        NavigationStack {
            List(workspace.drafts) { draft in
                Section(draft.path) {
                    Text(draft.text).textSelection(.enabled)
                    ShareLink(item: draft.text)
                    if draft.vault == workspace.session.vault?.id {
                        Button("Resume draft") {
                            if workspace.session.isTablet {
                                do { try workspace.resumeInWindow(draft) }
                                catch { workspace.error = error.localizedDescription }
                            } else {
                                workspace.session.drafts[draft.path] = draft.id
                                workspace.open(draft.path)
                            }
                            dismiss()
                        }
                    } else { Text("Select the original vault to resume editing.") }
                    Button("Discard local draft…", role: .destructive) { discard = draft }
                    if let failure { Text(failure) }
                }
            }
            .navigationTitle("Local recovery")
            .toolbar { Button("Done") { dismiss() } }
            .confirmationDialog("Discard this local draft?", isPresented: Binding(
                get: { discard != nil }, set: { if !$0 { discard = nil } }), presenting: discard) { draft in
                Button("Discard draft", role: .destructive) {
                    do {
                        if workspace.session.isTablet { try workspace.validateDiscard(draft) }
                        try Ledger.local.remove(draft)
                        if workspace.session.drafts[draft.path] == draft.id {
                            workspace.session.drafts[draft.path] = nil
                            if workspace.session.isTablet { workspace.tablet.reopened[draft.path] = UUID() }
                            workspace.remember()
                        }
                        workspace.recoveries()
                        if workspace.drafts.isEmpty { dismiss() }
                    } catch { failure = error.localizedDescription }
                }
            } message: { draft in Text("Only the recovery copy of \(draft.path) will be removed.") }
        }
    }
}

struct ImportView: View {
    let workspace: Workspace
    let preview: PreferencesImport
    @State private var useVault = false
    @State private var failure: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section("App") { rows(preview.app, current: workspace.preferences.app) }
                Section("Vault overrides") {
                    rows(preview.vault, current: workspace.options)
                    if let vault = workspace.session.vault {
                        Toggle("Apply to \(vault.name)", isOn: $useVault)
                        Text(vault.location ?? String(localized: "On this device")).font(.caption)
                    } else { Text("No selected vault. Overrides will be skipped.") }
                }
                if !preview.skipped.isEmpty {
                    Section("Unsupported or invalid · skipped") {
                        ForEach(preview.skipped, id: \.self) { Text($0) }
                    }
                }
                if let failure { Text(failure) }
                Button("Apply preferences") {
                    do {
                        var next = workspace.preferences
                        next.apply(preview, to: useVault ? workspace.session.vault?.id : nil)
                        try Ledger.local.save(next)
                        workspace.preferences = next
                        dismiss()
                    } catch { failure = error.localizedDescription }
                }
            }
            .navigationTitle("Import preferences")
            .toolbar { Button("Cancel") { dismiss() } }
        }
    }

    @ViewBuilder private func rows(_ options: ReadingOptions, current: ReadingOptions) -> some View {
        let appearance = current.appearance ?? "system"
        let size = current.size ?? 16
        LabeledContent("Appearance", value: options.appearance.map { "\(appearance) → \($0)" } ?? String(localized: "Unchanged"))
        LabeledContent("Editor size", value: options.size.map { "\(size) → \($0) pt" } ?? String(localized: "Unchanged"))
    }
}
