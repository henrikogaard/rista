import SwiftUI

struct CaptureView: View {
    @ObservedObject var model: Capture
    @FocusState private var writing: Bool

    private func tr(_ en: String, _ nb: String) -> String { model.tr(en, nb) }

    private var destination: String {
        guard let vault = model.vault else { return tr("Choose a vault to save", "Velg et hvelv for å lagre") }
        return model.note?.path ?? vault.appendingPathComponent("Inbox").path
    }

    private func title(_ choice: Shortcut) -> String {
        if let (key, _) = choice.key { return "⌃⌥⌘" + key }
        return choice == .off ? tr("Off", "Av") : tr("Menu bar only", "Kun menylinje")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label(model.note == nil ? tr("New Inbox note", "Nytt notat i innboksen")
                                        : tr("Append to note", "Legg til i notatet"),
                      systemImage: model.note == nil ? "tray" : "doc.text")
                    .font(.headline)
                Spacer()
                Button(tr("Vault…", "Hvelv…")) { model.choose(.vault) }
                if model.note == nil {
                    Button(tr("Note…", "Notat…")) { model.choose(.note) }
                        .disabled(model.vault == nil)
                } else {
                    Button(tr("Inbox", "Innboks")) { model.note = nil; model.error = nil }
                }
            }
            Text(destination)
                .font(.callout)
                .foregroundStyle(.secondary)
                .lineLimit(2)
                .truncationMode(.middle)
                .help(destination)
                .textSelection(.enabled)
            ZStack(alignment: .topLeading) {
                TextEditor(text: $model.item.text)
                    .font(.system(size: 14))
                    .accessibilityLabel(tr("Capture text", "Notattekst"))
                    .focused($writing)
                    .padding(6)
                if model.item.text.isEmpty {
                    Text(tr("Capture a thought or paste a link…", "Skriv en tanke eller lim inn en lenke…"))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 11)
                        .padding(.vertical, 7)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
            .frame(minHeight: 108)
            .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 7))
            .overlay(RoundedRectangle(cornerRadius: 7).stroke(.separator))
            HStack {
                if let filename = model.item.filename {
                    Label(filename, systemImage: "paperclip").lineLimit(1).truncationMode(.middle)
                    Button(tr("Remove", "Fjern")) { model.item.attachment = nil; model.item.filename = nil }
                } else {
                    Button { model.choose(.attachment) } label: {
                        Label(tr("Attach…", "Legg ved…"), systemImage: "paperclip")
                    }
                }
                Spacer()
                Button(tr("Cancel", "Avbryt")) { model.finish() }
                    .keyboardShortcut(.cancelAction)
                Button(model.saving ? tr("Saving…", "Lagrer…") : tr("Save", "Lagre")) { model.save() }
                    .keyboardShortcut(.return, modifiers: .command)
                    .buttonStyle(.borderedProminent)
                    .disabled(!model.canSave)
            }
            if let error = model.error {
                Text(error).font(.callout).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            }
            Divider()
            HStack {
                Picker(tr("Global shortcut", "Global snarvei"),
                       selection: Binding(get: { model.shortcut }, set: model.configure)) {
                    ForEach(Shortcut.allCases, id: \.self) { choice in
                        Text(title(choice)).tag(choice)
                    }
                }.fixedSize()
                Spacer()
                Text(tr("⌘ Return to save", "⌘ Retur for å lagre")).foregroundStyle(.secondary)
            }
            Text(tr("Stays in the menu bar when enabled. No keyboard access needed. macOS may ask for folder access.",
                    "Blir i menylinjen når den er på. Krever ingen tastaturtilgang. macOS kan be om tilgang til mapper."))
                .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
        .disabled(model.saving)
        .padding(18)
        .frame(minWidth: 460, idealWidth: 520, idealHeight: 380)
        .onAppear { writing = true }
    }
}
