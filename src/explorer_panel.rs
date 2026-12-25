use super::*;
use crate::explorer::FileFilter;
use crate::vault_move::{MovePlan, Unsaved};

#[derive(Clone)]
pub(super) enum PathPicker {
    Quick(String),
    Browse,
    InboxDestination(PathBuf),
}

fn recent_first<'a>(
    recent: impl Iterator<Item = &'a PathBuf>,
    indexed: &'a [PathBuf],
) -> Vec<PathBuf> {
    let mut seen = HashSet::with_capacity(indexed.len());
    recent
        .chain(indexed)
        .filter(|path| seen.insert(*path))
        .cloned()
        .collect()
}

impl Workspace {
    fn collect_unsaved(&self, root: &Path, unsaved: &mut Vec<Unsaved>, cx: &App) {
        for open in &self.docs {
            let doc = open.entity.read(cx);
            if !doc.path.starts_with(root) || doc.is_read_only() {
                continue;
            }
            let text = doc.composer_source(cx);
            if doc.dirty
                || doc.conflict
                || !doc.disk_matches_loaded()
                || doc.composer_disk_baseline().as_deref() != Some(text.as_bytes())
            {
                unsaved.push(Unsaved {
                    path: doc.path.clone(),
                    text,
                });
            }
        }
    }

    pub(super) fn unsaved_for_move(
        &self,
        root: &Path,
        cx: &mut Context<Self>,
    ) -> Result<Vec<Unsaved>, SharedString> {
        let peers = cx.global::<crate::windows::WindowManager>().records.clone();
        let mut unsaved = Vec::new();
        self.collect_unsaved(root, &mut unsaved, cx);
        for peer in peers.iter().filter(|peer| peer.id != self.window_id) {
            let result = peer.window.update(cx, |_, _, cx| {
                peer.workspace.update(cx, |workspace, cx| {
                    workspace.collect_unsaved(root, &mut unsaved, cx);
                })
            });
            if !matches!(result, Ok(Ok(()))) {
                return Err(self
                    .tr(
                        "Could not check another window.",
                        "Kunne ikke kontrollere et annet vindu.",
                    )
                    .into());
            }
        }

        Ok(unsaved)
    }

    /// Says that it is done. The caller tells why it is not, since the field
    /// the name was typed in may still be open.
    pub(super) fn move_with_links(
        &mut self,
        source: PathBuf,
        destination: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), SharedString> {
        let moved = self.try_move(&source, &destination, None, None, window, cx)?;
        self.name_settled(&source, cx);
        if let Some(plan) = moved {
            let moved = plan.clone();
            self.move_undo.push(plan);
            let message = if source.file_name() == destination.file_name() {
                self.tr("Moved", "Flyttet")
            } else {
                self.tr("Renamed", "Navnet er endret")
            };
            self.note_action(
                message,
                self.tr("Undo", "Angre"),
                move |this, window, cx| this.undo_this_move(&moved, window, cx),
                cx,
            );
        }
        Ok(())
    }

    pub(super) fn commit_move(
        &mut self,
        source: &Path,
        destination: &Path,
        undo: Option<&MovePlan>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Rc<MovePlan>> {
        self.commit_checked_move(source, destination, undo, None, window, cx)
    }

    pub(super) fn commit_checked_move(
        &mut self,
        source: &Path,
        destination: &Path,
        undo: Option<&MovePlan>,
        reviewed: Option<&MovePlan>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Rc<MovePlan>> {
        let moved = self.try_move(source, destination, undo, reviewed, window, cx);
        moved.unwrap_or_else(|problem| {
            self.note_problem(problem, cx);
            None
        })
    }

    /// `None` when there was nothing to move.
    fn try_move(
        &mut self,
        source: &Path,
        destination: &Path,
        undo: Option<&MovePlan>,
        reviewed: Option<&MovePlan>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Option<Rc<MovePlan>>, SharedString> {
        if source == destination {
            return Ok(None);
        }
        if crate::canvas::rejects_canvas_kind_change(source, destination, source.is_dir()) {
            return Err(self
                .tr(
                    "Renaming cannot convert between Canvas and text documents.",
                    "Et nytt filnavn kan ikke konvertere mellom Canvas- og tekstdokumenter.",
                )
                .into());
        }
        let Some(root) = self
            .vault
            .read(cx)
            .root
            .clone()
            .filter(|root| source.starts_with(root))
        else {
            if reviewed.is_some() {
                return Ok(None);
            }
            // An editable standalone title can still be renamed in its own directory.
            if let Some(dir) = source
                .parent()
                .filter(|dir| Some(*dir) == destination.parent())
            {
                if crate::explorer::move_entry(dir, source, destination).is_ok() {
                    self.repoint_moved_entry(source, destination, &[], window, cx);
                    self.note_status(self.tr("Renamed", "Navnet er endret"), cx);
                    return Ok(None);
                }
            }
            return Err(self
                .tr("Cannot rename this file.", "Kan ikke endre filnavnet.")
                .into());
        };

        let peers = cx.global::<crate::windows::WindowManager>().records.clone();
        let unsaved = self.unsaved_for_move(&root, cx)?;
        let result = MovePlan::prepare(
            &root,
            source,
            destination,
            &self.vault.read(cx).ignore_filters,
            &unsaved,
            undo,
        )
        .and_then(|plan| {
            if reviewed.is_some_and(|expected| expected != &plan) {
                return Err(crate::note_composer::ComposeError::ExternalChange);
            }
            plan.apply(&root)?;
            Ok(plan)
        });
        let plan = match result {
            Ok(plan) => plan,
            Err(error) => {
                use crate::note_composer::ComposeError;
                let message = match error {
                    ComposeError::ExternalChange => self.tr(
                        "Move stopped. Save or resolve changes in the affected files first.",
                        "Flytting stoppet. Lagre eller løs endringer i de berørte filene først.",
                    ),
                    ComposeError::RecoveryConflict => self.tr(
                        "Move recovery is incomplete. Check both locations before continuing.",
                        "Gjenopprettingen er ufullstendig. Kontroller begge plasseringene før du fortsetter.",
                    ),
                    _ => error.message(self.settings.language == Language::Norwegian),
                };
                return Err(message.into());
            }
        };
        let changed = plan.changed_files().collect::<Vec<_>>();
        self.repoint_moved_entry(source, destination, &changed, window, cx);
        for peer in peers.iter().filter(|peer| peer.id != self.window_id) {
            let _ = peer.window.update(cx, |_, window, cx| {
                peer.workspace.update(cx, |workspace, cx| {
                    if workspace.vault.read(cx).root.as_ref() == Some(&root)
                        || workspace
                            .docs
                            .iter()
                            .any(|open| open.entity.read(cx).path.starts_with(&root))
                    {
                        workspace.repoint_moved_entry(source, destination, &changed, window, cx);
                    }
                })
            });
        }
        Ok(Some(Rc::new(plan)))
    }

    pub(super) fn render_explorer_controls(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let selected = self.vault.read(cx).explorer_filter;
        let has_query = !self.vault.read(cx).explorer_query.is_empty();
        let mut filters = h_flex().gap_0p5();
        for (ix, (filter, en, nb)) in [
            (FileFilter::All, "All", "Alle"),
            (FileFilter::Notes, "Notes", "Notater"),
            (FileFilter::Images, "Images", "Bilder"),
            (FileFilter::Other, "Other", "Andre"),
        ]
        .into_iter()
        .enumerate()
        {
            filters = filters.child(
                Button::new(("explorer-filter", ix))
                    .ghost()
                    .small()
                    .label(self.tr(en, nb))
                    .selected(filter == selected)
                    .toggled(filter == selected)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.vault.update(cx, |vault, cx| {
                            vault.explorer_filter = filter;
                            vault.filter_tree(cx);
                        });
                        cx.notify();
                    })),
            );
        }
        v_flex()
            .px_2p5()
            .gap_1p5()
            .pb_2()
            .child(
                h_flex()
                    .h(px(28.))
                    .items_center()
                    .gap_1p5()
                    .px_2()
                    .bg(theme.group_box)
                    .border_1()
                    .border_color(theme.border.opacity(0.65))
                    .rounded(px(6.))
                    .child(
                        Icon::new(assets::IconName::Search)
                            .size_3p5()
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        Input::new(&self.explorer_search)
                            .aria_label(self.tr("Filter files", "Filtrer filer"))
                            .small()
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .flex_1()
                            .min_w_0(),
                    )
                    .when(has_query, |row| {
                        row.child(
                            Button::new("explorer-clear-search")
                                .named_icon(self.tr("Clear filter", "Tøm filter"))
                                .ghost()
                                .xsmall()
                                .icon(assets::IconName::Close)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.explorer_search
                                        .update(cx, |input, cx| input.set_value("", window, cx));
                                    this.vault.update(cx, |vault, cx| {
                                        vault.explorer_query.clear();
                                        vault.filter_tree(cx);
                                    });
                                    cx.notify();
                                })),
                        )
                    }),
            )
            // Filters left, sort and reveal right, on one row; it wraps
            // only when the sidebar is too narrow for both.
            .child(
                h_flex().flex_wrap().justify_between().child(filters).child(
                    h_flex()
                        .child(
                            Button::new("explorer-sort-label")
                                .ghost()
                                .small()
                                .label(match self.settings.tree_sort {
                                    TreeSort::Name => self.tr("Name ↑", "Navn ↑"),
                                    TreeSort::Modified => self.tr("Modified ↓", "Endret ↓"),
                                    TreeSort::Type => self.tr("Type ↑", "Type ↑"),
                                    TreeSort::Size => self.tr("Size ↓", "Størrelse ↓"),
                                })
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_tree_sort(cx))),
                        )
                        .child(
                            Button::new("explorer-reveal")
                                .ghost()
                                .xsmall()
                                .icon(assets::IconName::Locate)
                                .named_icon(self.tr("Reveal active file", "Vis aktiv fil"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.explorer_search
                                        .update(cx, |input, cx| input.set_value("", window, cx));
                                    this.vault.update(cx, |vault, cx| {
                                        vault.explorer_filter = FileFilter::All;
                                        vault.explorer_query.clear();
                                        vault.filter_tree(cx);
                                    });
                                    this.reveal_active_file(cx);
                                })),
                        ),
                ),
            )
            .when(!self.move_undo.is_empty(), |d| {
                d.child(
                    Button::new("undo-file-move")
                        .ghost()
                        .small()
                        .label(self.tr("Undo last move", "Angre siste flytting"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.undo_file_move(window, cx)),
                        ),
                )
            })
    }

    fn repoint_moved_entry(
        &mut self,
        source: &Path,
        destination: &Path,
        changed: &[&Path],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.vault.update(cx, |vault, cx| {
            vault.follow_move(source, destination, changed, cx)
        });
        self.follow_moved_entry(source, destination, changed, window, cx);
    }

    pub(super) fn follow_moved_entry(
        &mut self,
        source: &Path,
        destination: &Path,
        changed: &[&Path],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repoint = |path: &mut PathBuf| {
            crate::explorer::repoint_path(path, source, destination);
        };
        for doc in &self.docs {
            doc.entity.update(cx, |doc, cx| {
                let mut path = doc.path.clone();
                repoint(&mut path);
                if path != doc.path {
                    doc.set_path(path);
                    doc.resync_preview(cx);
                    cx.notify();
                }
                if changed.contains(&doc.path.as_path()) {
                    doc.invalidate_disk_stamp();
                    doc.check_external(window, cx);
                }
            });
        }
        for path in self
            .recent
            .iter_mut()
            .chain(self.closed_tabs.iter_mut())
            .chain(self.nav_stack.iter_mut())
        {
            repoint(path);
        }
        for value in self
            .settings
            .starred
            .iter_mut()
            .chain(self.settings.pinned_tabs.iter_mut())
        {
            let mut path = PathBuf::from(&*value);
            repoint(&mut path);
            *value = path.to_string_lossy().to_string();
        }
        if let Some(home) = self
            .vault
            .read(cx)
            .root
            .as_ref()
            .and_then(|root| self.settings.homes.get_mut(root))
        {
            home.repoint(source, destination);
        }
        self.settings.bookmarks.repoint(source, destination);
        crate::writing::repoint_goals(&mut self.settings.writing_goals, source, destination);
        self.persist_bookmarks(cx);
        if let Some(page) = &self.folder {
            let mut path = page.path.clone();
            repoint(&mut path);
            self.folder = Some(self.load_folder_page(path, page.scroll.clone(), cx));
        }
        self.persist_tabs(cx);
    }

    /// Undo `moved` if it is still the last move. A later move may have
    /// touched the same files, so an older one is left to the explorer.
    pub(super) fn undo_this_move(
        &mut self,
        moved: &Rc<crate::vault_move::MovePlan>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .move_undo
            .last()
            .is_some_and(|last| Rc::ptr_eq(last, moved))
        {
            self.undo_file_move(window, cx);
        }
    }

    fn undo_file_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(plan) = self.move_undo.last().cloned() else {
            return;
        };
        if self
            .commit_move(&plan.destination, &plan.source, Some(&plan), window, cx)
            .is_some()
        {
            self.move_undo.pop();
            self.note_status(self.tr("Move undone", "Flytting angret"), cx);
        }
        cx.notify();
    }

    pub(super) fn on_focus_files(
        &mut self,
        _: &FocusFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.vault.read(cx).is_open() || self.zen {
            self.refocus(window, cx);
            return;
        }
        if !self.settings.panel_layout.visible(Section::Notes) {
            self.settings.panel_layout.set_visible(Section::Notes, true);
            self.persist_settings(cx);
            cx.notify();
        }
        if self.sidebar_hidden() {
            self.on_toggle_sidebar(&ToggleSidebar, window, cx);
        }
        let shown = match &self.folder {
            Some(page) => Some(page.path.clone()),
            None => self.active_document_path(cx),
        };
        let tree = self.vault.read(cx).tree.clone();
        tree.update(cx, |tree, cx| {
            // The row of what is open, or of the folded folder it is in.
            let row = |path: &Path| tree.index_of(&path.to_string_lossy().into_owned().into());
            let open = (shown.as_deref()).and_then(|path| path.ancestors().find_map(row));
            let first = || tree.selected_index().or(tree.entry(0).map(|_| 0));
            if !tree.focus_handle(cx).is_focused(window) {
                if let Some(ix) = open.or_else(first) {
                    tree.set_selected_index(Some(ix), cx);
                }
            }
            if let Some(ix) = tree
                .selected_item()
                .and_then(|item| tree.index_of(&item.id))
            {
                tree.scroll_to_item(ix, ScrollStrategy::Nearest);
            }
            tree.focus(window, cx);
        });
    }

    /// F2 in the tree: the selected row's name becomes a field.
    pub(super) fn on_rename_tree_entry(
        &mut self,
        _: &RenameTreeEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The field is in the tree: F2 there keeps what is typed.
        if self.tree_rename.is_some() {
            return;
        }
        let tree = self.vault.read(cx).tree.read(cx);
        if let Some(entry) = tree.selected_entry().filter(|entry| !entry.is_disabled()) {
            let path = PathBuf::from(entry.item().id.as_str());
            self.begin_tree_rename(path, window, cx);
        }
    }

    /// Renames a file or folder in its row of the tree. The dialog is for
    /// moving; without the tree on show it does both.
    pub(super) fn begin_tree_rename(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hidden = self.zen
            || self.sidebar_hidden()
            || !self.settings.panel_layout.visible(Section::Notes);
        if hidden {
            self.show_rename_dialog(path, window, cx);
            return;
        }
        self.peek = None;
        self.reveal_file(&path, cx);
        // F2 and the arrows go on from the row, also after the menu.
        let row = path.to_string_lossy().into_owned().into();
        self.vault
            .update(cx, |vault, cx| vault.choose_row(Some(row), cx));
        let name = tree_name(&path);
        self.tree_rename_input.update(cx, |field, cx| {
            field.set_value(name, window, cx);
            field.focus(window, cx);
            // Typing replaces the name, as it does in Finder.
            field.select_all(window, cx);
        });
        self.tree_rename = Some(path);
        cx.notify();
    }

    /// Focus that went elsewhere keeps the name, as a file manager does.
    pub(super) fn tree_name_left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.name_left(&self.tree_rename_input, window, cx) {
            self.commit_tree_rename(false, window, cx);
        }
    }

    /// The name is kept if it is a new one that can be used. `keys`, for Enter,
    /// hands the keys back to the tree, or leaves them in the field when the
    /// name is refused.
    pub(super) fn commit_tree_rename(
        &mut self,
        keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.tree_rename.take() else {
            return;
        };
        cx.notify();
        let typed = self.tree_rename_input.read(cx).value().to_string();
        let name = tree_name(&path);
        // The name of the file can itself end in a space.
        if typed != name && typed.trim() != name {
            let moved = if typed.contains(['/', '\\']) {
                Err(SharedString::from(self.tr(
                    "A name cannot hold a slash. Use Move… to put it in another folder.",
                    "Et navn kan ikke inneholde skråstrek. Bruk Flytt… for å legge det i en annen mappe.",
                )))
            } else {
                self.commit_rename(path.clone(), &typed, window, cx)
            };
            if let Err(problem) = moved {
                self.note_refused_name(path.clone(), problem, cx);
                if keys {
                    self.tree_rename = Some(path);
                    return;
                }
            }
        } else {
            self.name_settled(&path, cx);
        }
        if keys {
            self.focus_tree(window, cx);
        }
    }

    /// Escape: the name stays as it was.
    pub(super) fn cancel_tree_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.tree_rename.take() {
            self.name_settled(&path, cx);
            self.focus_tree(window, cx);
            cx.notify();
        }
    }

    fn focus_tree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tree = self.vault.read(cx).tree.clone();
        tree.update(cx, |tree, cx| tree.focus(window, cx));
    }

    /// The field a row shows in place of its name while it is renamed.
    pub(super) fn tree_rename_field(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let ui = Metrics::get(cx);
        h_flex()
            .id("tree-rename")
            .flex_1()
            .min_w_0()
            .h(px(22.))
            .items_center()
            .rounded(px(4.))
            .bg(theme.background)
            .border_1()
            .border_color(theme.ring)
            // The tree would open the row on Enter and leave on Escape.
            .capture_action::<input::Enter>(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.commit_tree_rename(true, window, cx);
            }))
            .capture_action::<input::Escape>(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.cancel_tree_rename(window, cx);
            }))
            // A click in the field is not a click on the row, and does not
            // start dragging it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                Input::new(&self.tree_rename_input)
                    .aria_label(self.tr("Name", "Navn"))
                    .xsmall()
                    .text_size(ui.label)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .flex_1()
                    .min_w_0(),
            )
            .into_any_element()
    }

    pub(super) fn on_open_tree_entry(
        &mut self,
        _: &OpenTreeEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tree = self.vault.read(cx).tree.read(cx);
        if let Some(entry) = tree.selected_entry().filter(|entry| !entry.is_disabled()) {
            self.open_explorer_path(PathBuf::from(entry.item().id.as_str()), false, window, cx);
        }
    }

    pub(super) fn open_explorer_path(
        &mut self,
        path: PathBuf,
        keep: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if path.is_dir() {
            self.open_folder_page(path, window, cx);
        } else if keep {
            self.open_document_new_tab(path, window, cx);
        } else {
            self.open_document(path, window, cx);
        }
    }

    pub(super) fn on_quick_open(
        &mut self,
        _: &QuickOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_quick_for(String::new(), window, cx);
    }

    pub(super) fn open_quick_for(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let vault = self.vault.read(cx);
        let root = vault.root.clone().unwrap_or_default();
        let paths = recent_first(
            self.recent.iter().filter(|p| p.exists()),
            &vault.explorer_path_snapshot(),
        );
        self.open_path_switcher(paths, root, PathPicker::Quick(query), window, cx);
    }

    pub(super) fn open_path_switcher(
        &mut self,
        paths: Vec<PathBuf>,
        root: PathBuf,
        picker: PathPicker,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = cx.new(|cx| CommandState::new(window, cx));
        let language = self.settings.language;
        let title = match &picker {
            PathPicker::Quick(_) => self.tr(
                "Quick switcher · Find a file or folder…",
                "Hurtigåpning · Finn en fil eller mappe…",
            ),
            PathPicker::Browse => self.tr("Browse this folder…", "Bla i denne mappen…"),
            PathPicker::InboxDestination(_) => self.tr("Move to folder…", "Flytt til mappe…"),
        };
        let name = match &picker {
            PathPicker::Quick(_) => self.tr("Files and folders", "Filer og mapper"),
            PathPicker::Browse => self.tr("Folder contents", "Innhold i mappen"),
            PathPicker::InboxDestination(_) => self.tr("Move from Inbox", "Flytt fra innboksen"),
        };
        let items: Vec<_> = paths
            .iter()
            .map(|path| discovery::path_item(path, Some(&root)))
            .collect();
        let view = cx.entity();
        let focus = state.clone();
        let seed = match &picker {
            PathPicker::Quick(query) => Some(query.clone()),
            _ => None,
        };
        let paths = Rc::new(paths);
        let picker = window.open_dialog(cx, move |dialog, window, _| {
            let paths = paths.clone();
            let view = view.clone();
            let picker = picker.clone();
            let picker_view = view.clone();
            let quick = matches!(picker, PathPicker::Quick(_));
            let command = Command::new(&state)
                .placeholder(title)
                .group(CommandGroup::new().items(items.clone()))
                .empty(move |_, _, cx| {
                    let words = language.text(
                        "No matches. Try a shorter name or part of a path.",
                        "Ingen treff. Prøv et kortere navn eller en del av stien.",
                    );
                    discovery::no_match(words, cx)
                });
            let command = discovery::fit(command, px(420.), window);
            let command = command.on_confirm(move |index, window, cx| {
                let Some(path) = paths.get(index.row).cloned() else {
                    return;
                };
                window.close_dialog(cx);
                let view = view.clone();
                let picker = picker.clone();
                window.defer(cx, move |window, cx| {
                    view.update(cx, |this, cx| match picker {
                        PathPicker::InboxDestination(source) => {
                            this.inbox_move(source, path, window, cx)
                        }
                        _ => this.open_explorer_path(path, false, window, cx),
                    });
                });
            });
            let picker = match quick {
                true => discovery::Picker::Files.render(&picker_view, &state, command),
                false => discovery::heard(&state, command),
            };
            discovery::picker_dialog(dialog, name, picker)
        });
        self.picker = Some(picker);
        window.defer(cx, move |window, cx| {
            focus.update(cx, |state, cx| {
                if let Some(query) = seed {
                    state.set_query(query, window, cx);
                }
                state.focus(window, cx);
            })
        });
    }

    pub(super) fn open_siblings(
        &mut self,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = crate::folder::read(&folder)
            .map(|c| {
                c.entries
                    .into_iter()
                    .filter(|e| {
                        e.kind == crate::folder::Kind::Folder
                            || crate::file_preview::visible(&e.path, self.settings.show_other_files)
                    })
                    .map(|e| e.path)
                    .collect()
            })
            .unwrap_or_default();
        self.open_path_switcher(paths, folder, PathPicker::Browse, window, cx);
    }

    /// A folder name opens its page. The mark after it browses what is inside:
    /// the slash before the next name or, at the end of a path, a chevron.
    pub(super) fn folder_crumb(
        &self,
        id: usize,
        folder: PathBuf,
        last: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let ui = Metrics::get(cx);
        let theme = cx.theme().colors;
        let radius = cx.theme().radius;
        let target = folder.clone();
        let name = folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let open = format!("{} {name}", self.tr("Open folder", "Åpne mappe"));
        let browse = format!("{} {name}", self.tr("Browse folder", "Bla i mappe"));
        let tip: SharedString = browse.clone().into();
        let segment = |id: ElementId, label: String| {
            h_flex()
                .id(id)
                .named_action(label, theme.ring)
                .h(ui.target)
                .items_center()
                .justify_center()
                .rounded(radius)
                .text_size(ui.label)
                .text_color(if last {
                    theme.foreground
                } else {
                    theme.muted_foreground
                })
                .cursor_pointer()
                .hover(move |style| style.bg(theme.muted).text_color(theme.foreground))
        };
        h_flex()
            .flex_none()
            .h(ui.target)
            .items_center()
            .child(
                segment(("open-folder-crumb", id).into(), open)
                    .px(px(4.))
                    .child(div().max_w(px(152.)).truncate().child(name))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_folder_page(target.clone(), window, cx)
                    })),
            )
            .child(
                segment(("browse-siblings", id).into(), browse)
                    .w(ui.target)
                    .mx(px(-4.))
                    .text_color(theme.muted_foreground)
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    })
                    .map(|mark| {
                        if last {
                            mark.child(Icon::new(assets::IconName::ChevronDown).size_3())
                        } else {
                            mark.child("/")
                        }
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_siblings(folder.clone(), window, cx)
                    })),
            )
    }
}

/// The name a row of the tree shows and takes: a note without its `.md`.
fn tree_name(path: &Path) -> String {
    if is_note(path) {
        path.file_stem()
    } else {
        path.file_name()
    }
    .map(|name| name.to_string_lossy().to_string())
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{recent_first, PathBuf};

    #[test]
    fn recent_first_preserves_order_and_duplicate_names_in_distinct_folders() {
        let first = PathBuf::from("Projects/Plan.md");
        let second = PathBuf::from("Archive/Plan.md");
        let folder = PathBuf::from("Archive");
        let result = recent_first(
            [&first, &second].into_iter(),
            &[folder.clone(), second.clone(), first.clone()],
        );
        assert_eq!(result, [first, second, folder]);
    }
}
