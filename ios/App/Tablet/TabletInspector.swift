import SwiftUI

struct TabletInspector: View {
    let workspace: Workspace
    @Environment(\.horizontalSizeClass) private var sizeClass
    @State private var indexedText: String?
    @State private var headings = [Markdown.Heading]()
    @State private var links = [Markdown.Link]()
    @State private var tasks = [Markdown.Checkbox]()

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Inspector").font(.headline)
                Spacer()
                Button("Done") { workspace.session.layout.inspector = false }
            }.padding()
            if let draft = workspace.tablet.inspection, draft.path == workspace.session.layout.selected,
               draft.vault == workspace.session.vault?.id {
                List {
                    Section("Outline") {
                        if headings.isEmpty { Text("No headings").foregroundStyle(.secondary) }
                        ForEach(headings) { heading in
                            Button { jump(draft.path, heading.id) } label: {
                                Text(heading.title)
                                    .fontWeight(heading.level == 1 ? .medium : .regular)
                                    .padding(.leading, CGFloat(heading.level - 1) * 8)
                                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                            }
                            .listRowSeparator(.hidden)
                            .listRowInsets(EdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 16))
                            .accessibilityLabel("Heading \(heading.level), \(heading.title)")
                            .onDrag {
                                guard let vault = workspace.session.vault else { return NSItemProvider() }
                                return TabletReference.provider(vault, draft.path, heading: heading.title)
                            }
                        }
                    }
                    Section("Tasks") {
                        ForEach(tasks) { task in
                            Button { jump(draft.path, task.id) } label: {
                                Label(task.title, systemImage: task.done ? "checkmark.square" : "square")
                            }.accessibilityValue(task.done ? "Completed" : "Open")
                        }
                    }
                    Section("Links") {
                        ForEach(links, id: \.self) { link in
                            if let target = link.resolve(from: draft.path, paths: workspace.listing.paths) {
                                Button(link.path) { workspace.follow(link, to: target) }
                                    .modifier(TabletRow(workspace: workspace, path: target))
                            } else { Text(link.path).foregroundStyle(.secondary) }
                        }
                    }
                }
                .listStyle(.plain)
                .font(.subheadline)
                .tint(Color("Ink"))
                .disabled(indexedText != draft.text)
                .scrollContentBackground(.hidden)
                .task(id: draft.text) {
                    let text = draft.text
                    guard (try? await Task.sleep(for: .milliseconds(160))) != nil else { return }
                    let snapshot = await Task.detached(priority: .userInitiated) {
                        (Markdown.outline(text), Markdown.links(text), Markdown.tasks(text))
                    }.value
                    guard !Task.isCancelled else { return }
                    (headings, links, tasks) = snapshot
                    indexedText = text
                }
                .id(draft.path)
            } else { ProgressView() }
        }
        .background(Color("Paper"))
    }

    private func jump(_ path: String, _ offset: Int) {
        if sizeClass == .compact { workspace.session.layout.inspector = false }
        workspace.focusEditor(path, at: offset)
    }
}
