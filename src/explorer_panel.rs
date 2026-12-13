use super::*;
use crate::explorer::FileFilter;
use crate::vault_move::{MovePlan, Unsaved};

/// What the path switcher does with the picked path.
pub(super) type PathPick =
    Rc<dyn Fn(&mut Workspace, PathBuf, &mut Window, &mut Context<Workspace>)>;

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

    pub(super) fn move_with_links(
        &mut self,
        source: PathBuf,
        destination: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(plan) = self.commit_move(&source, &destination, None, window, cx) {
            self.move_undo.push(plan);
            let message = if source.file_name() == destination.file_name() {
                self.tr(
                    "Moved · Undo available in explorer",
                    "Flyttet · Angre er tilgjengelig i filutforskeren",
                )
            } else {
                self.tr(
                    "Renamed · Undo available in explorer",
                    "Navnet er endret · Angre er tilgjengelig i filutforskeren",
                )
            };
            self.note_status(message, cx);
        }
    }

    pub(super) fn commit_move(
        &mut self,
        source: &Path,
        destination: &Path,
        undo: Option<&MovePlan>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Rc<MovePlan>> {
        if source == destination {
            return None;
        }
        if crate::canvas::rejects_canvas_kind_change(source, destination, source.is_dir()) {
            self.note_status(
                self.tr(
                    "Renaming cannot convert between Canvas and text documents.",
                    "Et nytt filnavn kan ikke konvertere mellom Canvas- og tekstdokumenter.",
                ),
                cx,
            );
            return None;
        }
        let Some(root) = self
            .vault
            .read(cx)
            .root
            .clone()
            .filter(|root| source.starts_with(root))
        else {
            // An editable standalone title can still be renamed in its own directory.
            if let Some(dir) = source
                .parent()
                .filter(|dir| Some(*dir) == destination.parent())
            {
                if crate::explorer::move_entry(dir, source, destination).is_ok() {
                    self.repoint_moved_entry(source, destination, &[], window, cx);
                    self.note_status(self.tr("Renamed", "Navnet er endret"), cx);
                    return None;
                }
            }
            self.note_status(
                self.tr("Cannot rename this file.", "Kan ikke endre filnavnet."),
                cx,
            );
            return None;
        };

        let peers = cx.global::<crate::windows::WindowManager>().records.clone();
        let mut unsaved = Vec::new();
        self.collect_unsaved(&root, &mut unsaved, cx);
        for peer in peers.iter().filter(|peer| peer.id != self.window_id) {
            let result = peer.window.update(cx, |_, _, cx| {
                peer.workspace.update(cx, |workspace, cx| {
                    workspace.collect_unsaved(&root, &mut unsaved, cx);
                })
            });
            if !matches!(result, Ok(Ok(()))) {
                self.note_status(
                    self.tr(
                        "Could not check another window.",
                        "Kunne ikke kontrollere et annet vindu.",
                    ),
                    cx,
                );
                return None;
            }
        }

        let result = MovePlan::prepare(
            &root,
            source,
            destination,
            &self.vault.read(cx).ignore_filters,
            &unsaved,
            undo,
        )
        .and_then(|plan| {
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
                self.note_status(message, cx);
                return None;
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
        Some(Rc::new(plan))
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
                    .xsmall()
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
                                .xsmall()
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
                        .xsmall()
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
        self.persist_bookmarks(cx);
        self.vault
            .update(cx, |vault, cx| vault.refresh_after_move(changed, cx));
        if let Some(page) = &self.folder {
            let mut path = page.path.clone();
            repoint(&mut path);
            self.folder = Some(self.load_folder_page(path, page.scroll.clone(), cx));
        }
        self.persist_tabs(cx);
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
        if self.settings.sidebar_collapsed {
            self.on_toggle_sidebar(&ToggleSidebar, window, cx);
        }
        let tree = self.vault.read(cx).tree.clone();
        tree.update(cx, |tree, cx| {
            if tree.selected_item().is_none() && tree.entry(0).is_some() {
                tree.set_selected_index(Some(0), cx);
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
        let vault = self.vault.read(cx);
        let root = vault.root.clone().unwrap_or_default();
        let mut paths: Vec<_> = self.recent.iter().filter(|p| p.exists()).cloned().collect();
        for path in vault.explorer_paths() {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        self.open_path_switcher(
            paths,
            root,
            self.tr("Open file or folder…", "Åpne fil eller mappe…"),
            Rc::new(|this, path, window, cx| this.open_explorer_path(path, false, window, cx)),
            window,
            cx,
        );
    }

    pub(super) fn open_path_switcher(
        &mut self,
        paths: Vec<PathBuf>,
        root: PathBuf,
        title: &'static str,
        on_pick: PathPick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = cx.new(|cx| CommandState::new(window, cx));
        let language = self.settings.language;
        let can_create_note = self.vault.read(cx).root.is_some();
        let items: Vec<_> = paths
            .iter()
            .map(|path| {
                let is_dir = path.is_dir();
                let icon = if is_dir {
                    assets::IconName::Folder
                } else {
                    assets::IconName::File
                };
                let rel = path
                    .strip_prefix(&root)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .to_string();
                let title_text = path
                    .file_stem()
                    .or_else(|| path.file_name())
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| rel.clone());
                let folder_hint = path
                    .strip_prefix(&root)
                    .ok()
                    .and_then(|p| p.parent())
                    .map(|p| p.to_string_lossy().to_string())
                    .filter(|s| !s.is_empty());
                let snippet = (!is_dir).then(|| note_preview_snippet(path)).flatten();
                CommandItem::new()
                    .icon(icon)
                    .label(rel.clone())
                    .keywords([path.to_string_lossy().to_string(), title_text.clone()])
                    .child(move |_, cx| {
                        let theme = cx.theme();
                        v_flex()
                            .w_full()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Icon::new(icon)
                                            .size_3p5()
                                            .flex_shrink_0()
                                            .text_color(theme.muted_foreground),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .truncate()
                                            .text_color(theme.foreground)
                                            .child(title_text.clone()),
                                    )
                                    .when_some(folder_hint.clone(), |row, folder| {
                                        row.child(
                                            div()
                                                .ml_auto()
                                                .text_xs()
                                                .truncate()
                                                .text_color(theme.muted_foreground.opacity(0.75))
                                                .child(folder),
                                        )
                                    }),
                            )
                            .when_some(snippet.clone(), |col, snip| {
                                col.child(
                                    div()
                                        .pl(px(22.))
                                        .text_xs()
                                        .truncate()
                                        .text_color(theme.muted_foreground.opacity(0.8))
                                        .child(snip),
                                )
                            })
                    })
            })
            .collect();
        let view = cx.entity();
        let focus = state.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let paths = paths.clone();
            let view = view.clone();
            let on_pick = on_pick.clone();
            let empty_view = view.clone();
            let footer_view = view.clone();
            dialog.w(px(600.)).close_button(false).child(
                Command::new(&state)
                    .placeholder(title)
                    .searchable(true)
                    .filterable(true)
                    .group(CommandGroup::new().items(items.clone()))
                    .max_h(px(420.))
                    .empty(move |cmd_state, _window, cx| {
                        let q = cmd_state.query(cx).trim().to_string();
                        if can_create_note && !q.is_empty() && !q.starts_with('#') {
                            let create_target = q.clone();
                            let ws = empty_view.clone();
                            return h_flex()
                                .w_full()
                                .px_3()
                                .py_3()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!(
                                            "{} “{}”",
                                            language.text("Create note", "Opprett notat"),
                                            q
                                        )),
                                )
                                .child(
                                    Button::new("quick-open-create-empty")
                                        .primary()
                                        .xsmall()
                                        .icon(assets::IconName::FilePlus)
                                        .label(language.text("Create", "Opprett"))
                                        .on_click(move |_, window, cx| {
                                            window.close_dialog(cx);
                                            let target = create_target.clone();
                                            let ws = ws.clone();
                                            window.defer(cx, move |window, cx| {
                                                ws.update(cx, |this, cx| {
                                                    this.open_wikilink(&target, window, cx);
                                                });
                                            });
                                        }),
                                )
                                .into_any_element();
                        }
                        div()
                            .w_full()
                            .px_3()
                            .py_4()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(language.text("No matching files", "Ingen samsvarende filer"))
                            .into_any_element()
                    })
                    .footer(move |cmd_state, _window, cx| {
                        let q = cmd_state.query(cx).trim().to_string();
                        let theme = cx.theme();
                        if can_create_note && !q.is_empty() && !q.starts_with('#') {
                            let target = q.clone();
                            let ws = footer_view.clone();
                            return h_flex()
                                .w_full()
                                .px_3()
                                .py_1p5()
                                .border_t_1()
                                .border_color(theme.border.opacity(0.6))
                                .items_center()
                                .justify_between()
                                .child(div().text_xs().text_color(theme.muted_foreground).child(
                                    language.text(
                                        "Enter to open · Click to create",
                                        "Enter for å åpne · Klikk for å opprette",
                                    ),
                                ))
                                .child(
                                    Button::new("quick-open-create-footer")
                                        .ghost()
                                        .xsmall()
                                        .icon(assets::IconName::FilePlus)
                                        .label(format!(
                                            "{} “{}”",
                                            language.text("New note", "Nytt notat"),
                                            q
                                        ))
                                        .on_click(move |_, window, cx| {
                                            window.close_dialog(cx);
                                            let target = target.clone();
                                            let ws = ws.clone();
                                            window.defer(cx, move |window, cx| {
                                                ws.update(cx, |this, cx| {
                                                    this.open_wikilink(&target, window, cx);
                                                });
                                            });
                                        }),
                                )
                                .into_any_element();
                        }
                        div().into_any_element()
                    })
                    .on_confirm(move |index, window, cx| {
                        window.close_dialog(cx);
                        if let Some(path) = paths.get(index.row) {
                            let path = path.clone();
                            window.defer(cx, {
                                let view = view.clone();
                                let on_pick = on_pick.clone();
                                move |window, cx| {
                                    view.update(cx, |this, cx| on_pick(this, path, window, cx));
                                }
                            });
                        }
                    })
                    .on_cancel(|window, cx| {
                        window.close_dialog(cx);
                    }),
            )
        });
        window.defer(cx, move |window, cx| {
            focus.update(cx, |state, cx| state.focus(window, cx))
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
        self.open_path_switcher(
            paths,
            folder,
            self.tr("Browse this folder…", "Bla i denne mappen…"),
            Rc::new(|this, path, window, cx| this.open_explorer_path(path, false, window, cx)),
            window,
            cx,
        );
    }

    /// A folder name opens the page. The adjacent chevron browses its children.
    /// Both targets share one background, outer radius and straight divider.
    pub(super) fn folder_crumb(&self, id: usize, folder: PathBuf, cx: &mut Context<Self>) -> Div {
        let ui = Metrics::get(cx);
        let theme = cx.theme().colors;
        let target = folder.clone();
        let name = folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let open = format!("{} {name}", self.tr("Open folder", "Åpne mappe"));
        let browse = format!("{} {name}", self.tr("Browse folder", "Bla i mappe"));
        let segment = |id: ElementId, label: String| {
            h_flex()
                .id(id)
                .named_action(label, theme.ring)
                .h(ui.target)
                .min_w(ui.target)
                .items_center()
                .justify_center()
                .text_color(theme.foreground)
                .cursor_pointer()
                .hover(move |style| style.bg(theme.border))
        };
        let radius = cx.theme().radius;
        h_flex()
            .flex_none()
            .h(ui.target)
            .items_center()
            .rounded(radius)
            .bg(theme.muted)
            .child(
                segment(("open-folder-crumb", id).into(), open)
                    .rounded_l(radius)
                    .px(ui.gap)
                    .text_size(ui.label)
                    .child(div().max_w(px(152.)).truncate().child(name))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_folder_page(target.clone(), window, cx)
                    })),
            )
            .child(div().w(px(1.)).h_full().bg(theme.border))
            .child(
                segment(("browse-siblings", id).into(), browse)
                    .rounded_r(radius)
                    .w(ui.target)
                    .child(Icon::new(assets::IconName::ChevronDown).with_size(ui.icon))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_siblings(folder.clone(), window, cx)
                    })),
            )
    }
}
