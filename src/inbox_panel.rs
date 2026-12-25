use super::*;
use crate::folder::Kind;
use crate::inbox::{DoneBlocked, InboxUndo, INBOX_DIR};
use gpui_kit::component::input::{Textarea, TextareaState};

impl Workspace {
    fn inbox_dir(&self, cx: &App) -> Option<PathBuf> {
        self.vault
            .read(cx)
            .root
            .as_ref()
            .map(|root| root.join(INBOX_DIR))
    }

    /// Notes waiting in `Inbox/`, for the sidebar Workspace strip badge.
    pub(super) fn inbox_count(&self, cx: &App) -> usize {
        let Some(dir) = self.inbox_dir(cx) else {
            return 0;
        };
        self.vault
            .read(cx)
            .notes
            .iter()
            .filter(|note| note.parent() == Some(dir.as_path()))
            .count()
    }

    pub(super) fn is_inbox_page(&self, page: &folder_dashboard::FolderPage, cx: &App) -> bool {
        self.inbox_dir(cx).is_some_and(|dir| page.path == dir)
    }

    pub(super) fn on_quick_capture(
        &mut self,
        _: &QuickCapture,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_quick_capture(window, cx);
    }

    /// A small dialog: Enter saves to `Inbox/`, Shift+Enter adds a line,
    /// Esc cancels. The note is not opened.
    pub(super) fn show_quick_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.vault.read(cx).root.is_none() {
            self.note_status(self.tr("Open a folder first", "Åpne en mappe først"), cx);
            return;
        }
        let placeholder = self.tr("Capture a thought…", "Skriv ned en tanke…");
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .submit_on_enter(true)
                .placeholder(placeholder)
        });
        let language = self.settings.language;
        let hint = self.tr(
            "Saved as a new note in Inbox. Shift+Enter adds a line.",
            "Lagres som et nytt notat i innboksen. Shift+Enter gir ny linje.",
        );
        let view = cx.entity();
        let opener = window.focused(cx).map(|focus| focus.downgrade());
        let confirm: DialogConfirm = Rc::new({
            let input = input.clone();
            move |_, window, cx| {
                let text = input.read(cx).value().to_string();
                let saved = !text.trim().is_empty()
                    && view.update(cx, |this, cx| this.capture_to_inbox(&text, cx));
                if saved {
                    view.update(cx, |this, cx| this.give_back(opener.as_ref(), window, cx));
                } else {
                    input.update(cx, |input, cx| input.focus(window, cx));
                }
                saved
            }
        });
        window.open_dialog(cx, {
            let input = input.clone();
            move |dialog, _window, cx| {
                dialog
                    .named_dialog(
                        language.text("Quick capture", "Hurtignotat"),
                        DialogSize::Small,
                        language,
                        cx,
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .gap_2()
                            .child(
                                Textarea::new(&input)
                                    .aria_label(placeholder)
                                    .h(px(120.))
                                    .appearance(true),
                            )
                            .child(crate::dialogs::hint(hint, cx)),
                    )
                    .footer(dialog_footer(
                        language.text("Cancel", "Avbryt"),
                        ("capture-save", language.text("Save", "Lagre")),
                        confirm.clone(),
                    ))
                    .on_ok({
                        let confirm = confirm.clone();
                        move |event, window, cx| confirm(event, window, cx)
                    })
            }
        });
        window.defer(cx, move |window, cx| {
            input.update(cx, |input, cx| input.focus(window, cx));
        });
    }

    /// Writes one capture note through the same path as `rista inbox`.
    fn capture_to_inbox(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(root) = self.vault.read(cx).root.clone() else {
            return false;
        };
        let command = crate::cli::Command::Inbox {
            vault: root,
            text: Some(text.to_string()),
        };
        let now = chrono::Local::now().naive_local();
        match crate::cli::execute_write(&command, &self.settings, now, &mut std::io::empty()) {
            Ok(_) => {
                self.vault.update(cx, |vault, cx| vault.refresh(cx));
                self.note_status(self.tr("Captured to Inbox", "Lagt i innboksen"), cx);
                true
            }
            Err(error) => {
                self.note_problem(error.message(self.settings.language).to_owned(), cx);
                false
            }
        }
    }

    pub(super) fn on_open_inbox(
        &mut self,
        _: &OpenInbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dir) = self.inbox_dir(cx) else {
            self.note_status(self.tr("Open a folder first", "Åpne en mappe først"), cx);
            return;
        };
        // Before the first capture there is no folder; the page says so.
        self.open_folder_page(dir, window, cx);
    }

    /// The `Inbox/` folder page: oldest capture first. Open a capture by
    /// its row, move it to a folder, or send it to the vault trash.
    pub(super) fn render_inbox_page(
        &self,
        page: &folder_dashboard::FolderPage,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let lang = self.settings.language;
        let mut entries: Vec<_> = page
            .contents()
            .map(|contents| {
                contents
                    .entries
                    .iter()
                    .filter(|entry| entry.kind != Kind::Folder)
                    .collect()
            })
            .unwrap_or_default();
        entries
            .sort_by_cached_key(|entry| crate::inbox::capture_order_of(&entry.path, &entry.name));
        let ui = Metrics::get(cx);
        let today = chrono::Local::now().date_naive();
        let count = entries.len();
        let mut rows = v_flex().w_full();
        if entries.is_empty() {
            rows = rows.child(empty_state(
                assets::IconName::Inbox,
                self.tr("The Inbox is empty", "Innboksen er tom"),
                self.tr(
                    "Capture a thought and it waits here until you file it.",
                    "Skriv ned en tanke, så venter den her til du har sortert den.",
                ),
                cx,
            ));
        }
        for (ix, entry) in entries.into_iter().enumerate() {
            let path = entry.path.clone();
            let label = if entry.kind == Kind::Note {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            } else {
                entry.name.clone()
            };
            let (preview, changed) = page.glimpse(&path).unwrap_or_default();
            let changed = changed.map(|time| {
                crate::workspace_design::day_label(
                    chrono::DateTime::<chrono::Local>::from(time).date_naive(),
                    today,
                    lang,
                )
            });
            rows = rows.child(
                h_flex()
                    .id(("inbox-row", ix))
                    .w_full()
                    .px_2()
                    .py_1p5()
                    .gap(ui.gap)
                    .border_b_1()
                    .border_color(cx.theme().border.opacity(0.6))
                    .items_center()
                    .hover(|row| row.bg(cx.theme().muted.opacity(0.45)))
                    .child(
                        h_flex()
                            .id(("inbox-open", ix))
                            .named_action(
                                format!("{} · {label}", self.tr("Open", "Åpne")),
                                cx.theme().ring,
                            )
                            .flex_1()
                            .min_w_0()
                            .gap_3()
                            .items_center()
                            .rounded(cx.theme().radius)
                            .cursor_pointer()
                            .child(
                                Icon::new(match entry.kind {
                                    Kind::Note => assets::IconName::FileText,
                                    Kind::Image => assets::IconName::FileImage,
                                    Kind::Database => assets::IconName::Database,
                                    _ => assets::IconName::File,
                                })
                                .size_4()
                                .flex_none()
                                .text_color(muted),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .font_medium()
                                            .child(label.clone()),
                                    )
                                    .when(!preview.is_empty(), |text| {
                                        text.child(
                                            div()
                                                .w_full()
                                                .truncate()
                                                .text_label()
                                                .text_color(muted)
                                                .child(preview.to_string()),
                                        )
                                    }),
                            )
                            .on_click(cx.listener({
                                let path = path.clone();
                                move |this, _, window, cx| {
                                    this.open_document(path.clone(), window, cx)
                                }
                            })),
                    )
                    .children(changed.map(|changed| {
                        div()
                            .flex_none()
                            .text_caption()
                            .text_color(muted)
                            .child(changed)
                    }))
                    .child(
                        Button::new(("inbox-move", ix))
                            .ghost()
                            .small()
                            .min_h(ui.target)
                            .icon(assets::IconName::FolderInput)
                            .accessibility_label(format!(
                                "{} · {label}",
                                self.tr("Move to…", "Flytt til…")
                            ))
                            .label(self.tr("Move to…", "Flytt til…"))
                            .on_click(cx.listener({
                                let path = path.clone();
                                move |this, _, window, cx| {
                                    this.pick_inbox_destination(path.clone(), window, cx)
                                }
                            })),
                    )
                    .child(
                        ui.tool(
                            ("inbox-done", ix),
                            assets::IconName::Trash,
                            format!(
                                "{} · {label}",
                                self.tr("Move to trash", "Flytt til papirkurven")
                            ),
                        )
                        .text_color(muted)
                        .on_click(cx.listener(
                            move |this, _, window, cx| this.inbox_done(path.clone(), window, cx),
                        )),
                    ),
            );
        }
        let note = match count {
            0 => String::new(),
            1 => self.tr("1 capture", "1 notat").to_string(),
            count => format!("{count} {}", self.tr("captures", "notater")),
        };
        let column = ui
            .list_column()
            .child(ui.page_title(
                assets::IconName::Inbox,
                self.tr("Inbox", "Innboks"),
                note,
                cx,
            ))
            .child(
                div()
                    .text_label()
                    .text_color(muted)
                    .child(self.tr(
                        "Thoughts you captured, oldest first. Open one to finish it, move it to a folder, or bin it.",
                        "Tanker du har skrevet ned, eldst først. Åpne en for å gjøre den ferdig, flytt den til en mappe, eller kast den.",
                    )),
            )
            .child(
                h_flex()
                    .gap(ui.gap)
                    .flex_wrap()
                    .child(
                        Button::new("inbox-capture")
                            .ghost()
                            .small()
                            .min_h(ui.target)
                            .icon(assets::IconName::SquarePen)
                            .label(self.tr("Quick capture", "Hurtignotat"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.on_quick_capture(&QuickCapture, window, cx)
                            })),
                    )
                    .when(!self.inbox_undo.is_empty(), |row| {
                        row.child(
                            Button::new("inbox-undo")
                                .ghost()
                                .small()
                                .min_h(ui.target)
                                .icon(assets::IconName::Undo2)
                                .label(self.tr("Undo", "Angre"))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.undo_inbox(window, cx)),
                                ),
                        )
                    }),
            )
            .child(rows);
        v_flex()
            .size_full()
            .tab_group()
            .child(
                div()
                    .id("inbox-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&page.scroll)
                    .child(v_flex().w_full().items_center().child(column)),
            )
            .into_any_element()
    }

    fn pick_inbox_destination(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.vault.read(cx).root.clone() else {
            return;
        };
        let inbox = root.join(INBOX_DIR);
        let mut folders = vec![root.clone()];
        folders.extend(
            self.vault
                .read(cx)
                .explorer_paths()
                .into_iter()
                .filter(|folder| folder.is_dir() && *folder != inbox),
        );
        self.open_path_switcher(
            folders,
            root,
            explorer_panel::PathPicker::InboxDestination(path),
            window,
            cx,
        );
    }

    pub(super) fn inbox_move(
        &mut self,
        path: PathBuf,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = path.file_name() else {
            return;
        };
        let destination = folder.join(name);
        if destination.exists() {
            self.note_status(
                format!(
                    "{} {}",
                    self.tr("Already exists there:", "Finnes allerede der:"),
                    name.to_string_lossy()
                ),
                cx,
            );
            return;
        }
        if let Some(plan) = self.commit_move(&path, &destination, None, window, cx) {
            self.inbox_undo.push(InboxUndo::Moved(plan));
            self.reload_inbox_page(cx);
        }
    }

    /// Save an open copy before moving it to the vault trash. Block the move on conflict.
    fn inbox_done(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.vault.read(cx).root.clone() else {
            return;
        };
        let open = self
            .docs
            .iter()
            .find(|doc| doc.entity.read(cx).path == path)
            .map(|doc| doc.entity.clone());
        if let Some(doc) = &open {
            let conflict = doc.read(cx).conflict;
            let guard = crate::inbox::guard_done(conflict, || {
                doc.update(cx, |doc, cx| doc.flush_and_save(cx))
            });
            if let Err(blocked) = guard {
                let message = match blocked {
                    DoneBlocked::Conflict => self.tr(
                        "Not moved to trash: the open note conflicts with the file on disk",
                        "Ikke flyttet til papirkurven: det åpne notatet er i konflikt med filen på disken",
                    ),
                    DoneBlocked::SaveFailed => self.tr(
                        "Not moved to trash: could not save the open note",
                        "Ikke flyttet til papirkurven: kunne ikke lagre det åpne notatet",
                    ),
                };
                self.note_problem(message, cx);
                return;
            }
        }
        match crate::history::move_to_trash(&root, &path) {
            Ok(trashed) => {
                if let Some(ix) = open.and_then(|open| {
                    self.docs
                        .iter()
                        .position(|doc| doc.entity.entity_id() == open.entity_id())
                }) {
                    self.close_tab_now(ix, window, cx);
                }
                self.inbox_undo.push(InboxUndo::Trashed {
                    trashed: trashed.clone(),
                });
                self.vault.update(cx, |vault, cx| vault.refresh(cx));
                self.reload_inbox_page(cx);
                self.note_action(
                    self.tr("Moved to trash", "Flyttet til papirkurven"),
                    self.tr("Undo", "Angre"),
                    move |this, window, cx| {
                        // Another step may have been taken since. Bring this
                        // one to the top, so Undo restores the note it names.
                        let mine = this.inbox_undo.iter().rposition(|step| {
                            matches!(step, InboxUndo::Trashed { trashed: name } if *name == trashed)
                        });
                        if let Some(ix) = mine {
                            let step = this.inbox_undo.remove(ix);
                            this.inbox_undo.push(step);
                            this.undo_inbox(window, cx);
                        }
                    },
                    cx,
                );
            }
            Err(_) => self.note_problem(
                self.tr(
                    "Could not move to trash",
                    "Kunne ikke flytte til papirkurven",
                ),
                cx,
            ),
        }
    }

    fn undo_inbox(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.vault.read(cx).root.clone() else {
            return;
        };
        let undone = match self.inbox_undo.last() {
            Some(InboxUndo::Moved(plan)) => {
                let plan = plan.clone();
                if self
                    .commit_move(&plan.destination, &plan.source, Some(&plan), window, cx)
                    .is_none()
                {
                    return;
                }
                true
            }
            Some(InboxUndo::Trashed { trashed }) => crate::history::restore(&root, trashed).is_ok(),
            None => return,
        };
        if undone {
            self.inbox_undo.pop();
            self.vault.update(cx, |vault, cx| vault.refresh(cx));
            self.reload_inbox_page(cx);
            self.note_status(self.tr("Undone", "Angret"), cx);
        } else {
            self.note_problem(
                self.tr(
                    "Cannot undo: a path changed or the original location is occupied.",
                    "Kan ikke angre: en sti er endret eller den opprinnelige plasseringen er opptatt.",
                ),
                cx,
            );
        }
        cx.notify();
    }

    fn reload_inbox_page(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = &self.folder {
            let (path, scroll) = (page.path.clone(), page.scroll.clone());
            self.folder = Some(self.load_folder_page(path, scroll, cx));
        }
        cx.notify();
    }
}
