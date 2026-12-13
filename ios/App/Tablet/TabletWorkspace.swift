import SwiftUI

struct TabletWorkspace: View {
    @Bindable var workspace: Workspace
    @State private var columns = NavigationSplitViewVisibility.all
    @State private var compact = NavigationSplitViewColumn.sidebar
    @Environment(\.openWindow) private var openWindow
    @Environment(\.horizontalSizeClass) private var sizeClass
    @ScaledMetric private var paneWidth: CGFloat = 320

    private var layout: TabletLayout { workspace.session.layout }

    var body: some View {
        NavigationSplitView(columnVisibility: $columns, preferredCompactColumn: $compact) {
            LibraryView(workspace: workspace)
                .navigationSplitViewColumnWidth(min: 245, ideal: 280, max: 380)
        } detail: {
            VStack(spacing: 0) {
                if let files = workspace.files, let path = layout.selected {
                    TabletTabs(workspace: workspace, vault: files.vault)
                    Divider()
                    GeometryReader { geometry in
                        let split = sizeClass != .compact && geometry.size.width >= 2 * paneWidth
                        let paths = layout.visible(split: split)
                        HStack(spacing: 0) {
                            ForEach(paths, id: \.self) { item in
                                if item != paths.first { Divider() }
                                NoteView(workspace: workspace, files: files, path: item)
                                    .id(item + (workspace.tablet.reopened[item]?.uuidString ?? ""))
                            }
                        }
                        .id(files.vault.id)
                        .accessibilityIdentifier("research-panes")
                    }
                    .navigationTitle((path as NSString).lastPathComponent)
                } else {
                    ContentUnavailableView("Open a note", systemImage: "doc.text",
                        description: Text("Choose a note in the sidebar or create one to start writing."))
                }
            }
            .navigationBarTitleDisplayMode(.inline)
            .background(Color("Paper"))
            .toolbar {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    if let selected = layout.selected {
                        Button("Split editor", systemImage: "rectangle.split.2x1") { splitEditor(selected) }
                            .keyboardShortcut("\\", modifiers: [.command, .shift])
                            .disabled(layout.tabs.count < 2)
                            .accessibilityValue(layout.secondary == nil ? "Off" : "On")
                        Button("Inspector", systemImage: "sidebar.right") {
                            workspace.session.layout.inspector.toggle()
                            workspace.remember()
                        }.keyboardShortcut("i", modifiers: [.command, .control])
                    }
                    workspaceMenu
                }
            }
            .inspector(isPresented: $workspace.session.layout.inspector) {
                TabletInspector(workspace: workspace)
                    .inspectorColumnWidth(min: 235, ideal: 275, max: 385)
            }
        }
        .navigationSplitViewStyle(.balanced)
        .onAppear { TabletControls.windows.add(workspace) }
        .onChange(of: workspace.session.drafts) { workspace.recoveries() }
        .onChange(of: workspace.tablet.navigation) {
            compact = .detail
            if layout.secondary != nil { columns = .detailOnly }
        }
        .onChange(of: layout.selected, initial: true) { _, path in
            compact = path == nil ? .sidebar : .detail
            if path == nil { columns = .all }
        }
    }

    private var workspaceMenu: some View {
        Menu {
            Button("Show notes", systemImage: "sidebar.left") {
                columns = .all
                compact = .sidebar
            }.keyboardShortcut("b", modifiers: [.command, .option])
            Button("Open in new window", systemImage: "macwindow.badge.plus") {
                workspace.newWindow(layout.selected, open: openWindow)
            }.keyboardShortcut("n", modifiers: [.command, .shift])
            if let selected = layout.selected {
                Button("Focus editor", systemImage: "keyboard") { workspace.focusEditor(selected) }
                    .keyboardShortcut("e", modifiers: [.command, .option])
                if let other = layout.visible(split: true).first(where: { $0 != selected }) {
                    Button("Focus other pane", systemImage: "arrow.left.arrow.right") { workspace.focusEditor(other) }
                        .keyboardShortcut("p", modifiers: [.command, .option])
                }
                Button("Previous tab", systemImage: "chevron.left") { cycle(-1) }
                    .keyboardShortcut("[", modifiers: [.command, .shift])
                Button("Next tab", systemImage: "chevron.right") { cycle(1) }
                    .keyboardShortcut("]", modifiers: [.command, .shift])
                Button("Close tab", systemImage: "xmark") {
                    workspace.session.layout.close(selected)
                    workspace.remember()
                }.keyboardShortcut("w")
            }
        } label: {
            Label("Workspace", systemImage: "ellipsis.circle")
        }
    }

    private func cycle(_ step: Int) {
        workspace.session.layout.cycle(step)
        if let selected = layout.selected { workspace.focusEditor(selected) }
    }

    private func splitEditor(_ path: String) {
        if layout.secondary != nil {
            workspace.session.layout.collapse()
            workspace.remember()
        } else if let other = layout.tabs.last(where: { $0 != path }) {
            workspace.openTab(other, beside: true)
            columns = .detailOnly
        }
    }
}

private struct TabletTabs: View {
    let workspace: Workspace
    let vault: Vault

    var body: some View {
        let layout = workspace.session.layout
        let names = Dictionary(grouping: layout.tabs) { ($0 as NSString).lastPathComponent }
        ScrollViewReader { proxy in
            ScrollView(.horizontal) {
                HStack(spacing: 0) {
                    ForEach(layout.tabs, id: \.self) { path in
                        let selected = layout.selected == path
                        let name = (path as NSString).lastPathComponent
                        Button { workspace.openTab(path) } label: {
                            HStack(spacing: 5) {
                                if workspace.session.drafts[path] != nil {
                                    Image(systemName: "circle.fill").font(.caption2).accessibilityHidden(true)
                                }
                                Text(names[name]?.count == 1 ? name : path).lineLimit(1)
                                    .fontWeight(selected ? .semibold : .regular)
                            }
                            .padding(.horizontal, 12)
                            .frame(minHeight: 44)
                            .overlay(alignment: .bottom) {
                                if selected { Rectangle().fill(.tint).frame(height: 2) }
                            }
                        }
                        .buttonStyle(.plain)
                        .hoverEffect(.highlight)
                        .accessibilityLabel(path)
                        .accessibilityValue(workspace.session.drafts[path] == nil ? "Saved" : "Local draft")
                        .accessibilityAddTraits(selected ? .isSelected : [])
                        .onDrag { TabletReference.provider(vault, path) }
                        .contextMenu {
                            Button("Open beside", systemImage: "rectangle.split.2x1") {
                                workspace.openTab(path, beside: true)
                            }.disabled(selected)
                            Button("Close tab", systemImage: "xmark") {
                                workspace.session.layout.close(path)
                                workspace.remember()
                            }
                        }
                        .id(path)
                        Divider()
                    }
                }
            }
            .scrollIndicators(.hidden)
            .fixedSize(horizontal: false, vertical: true)
            .onChange(of: layout.selected, initial: true) { _, path in
                if let path { proxy.scrollTo(path, anchor: .center) }
            }
        }
    }
}

struct TabletRow: ViewModifier {
    let workspace: Workspace
    let path: String
    @Environment(\.openWindow) private var openWindow

    @ViewBuilder func body(content: Content) -> some View {
        if workspace.session.isTablet, Markdown.isNote(path), let vault = workspace.session.vault {
            content
                .hoverEffect(.highlight)
                .accessibilityAddTraits(workspace.session.layout.selected == path ? .isSelected : [])
                .onDrag { TabletReference.provider(vault, path) }
                .contextMenu {
                    Button("Open beside", systemImage: "rectangle.split.2x1") { workspace.openTab(path, beside: true) }
                    Button("Open in new window", systemImage: "macwindow.badge.plus") {
                        workspace.newWindow(path, open: openWindow)
                    }
                }
                .accessibilityAction(named: "Open beside") { workspace.openTab(path, beside: true) }
        } else { content }
    }
}
