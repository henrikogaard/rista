//! Recovery actions are bound to the document in the pane, including in split windows.
use super::*;
use crate::accessibility::unseen;
use crate::external_file::{self, Choice, State};
use gpui_kit::component::live_region::LiveRegion;
use std::collections::BTreeMap;

impl Workspace {
    pub(super) fn pending_download(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        if external_file::state(path) != Some(State::Pending) {
            return false;
        }
        self.note_status(self.tr(
            "Download pending. Make this file available offline in Finder, then reopen it.",
            "Venter på nedlasting. Gjør filen tilgjengelig uten nett i Finder og åpne den på nytt."
        ), cx);
        true
    }

    /// Say once that a save was cut off and left a newer text than the note at
    /// `path` has.
    pub(super) fn offer_draft(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let root = self.vault.read(cx).root.clone();
        let saved = || {
            let versions = root.map(|root| crate::history::snapshots(&root, &path));
            let versions = versions.unwrap_or_default().into_iter();
            versions.map(|(_, version)| version).collect()
        };
        if !external_file::cut_off(&path, saved) {
            return;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let message = self.settings.language.pick(
            format!("A newer draft of {name} was kept."),
            format!("Et nyere utkast av {name} er tatt vare på."),
        );
        let label = self.tr("Page history", "Sidehistorikk");
        let note = path.clone();
        self.note_offer(
            Some(path),
            message,
            label,
            move |this, window, cx| {
                this.open_document(note.clone(), window, cx);
                if this.active_document_path(cx).as_ref() == Some(&note) {
                    this.show_history(window, cx);
                }
            },
            cx,
        );
    }

    /// What a note says about its file, when it can't be read or saved.
    fn file_state(&self, doc: &Document) -> Option<(&'static str, &'static str)> {
        let state = doc.file_state?;
        let detail = if doc.draft_failed {
            self.tr(
                "Local recovery failed. Save a copy.",
                "Lokal gjenoppretting mislyktes. Lagre en kopi.",
            )
        } else if state == State::Pending {
            self.tr(
                "Download in Finder, then retry.",
                "Last ned i Finder og prøv igjen.",
            )
        } else if doc.is_read_only() {
            self.tr("Check the original file.", "Kontroller originalfilen.")
        } else {
            self.tr("Saving paused", "Lagring satt på pause")
        };
        Some((state.label(self.settings.language), detail))
    }

    /// The same for a screen reader when it turns up. A note in two panes has
    /// it in both, but says it once.
    pub(super) fn said_file_states(&self, cx: &App) -> Vec<LiveRegion> {
        let groups = self.layout.groups_in_order();
        let shown: Vec<_> = groups
            .into_iter()
            .filter_map(|group| self.layout.selected(group))
            .collect();
        let mut said = BTreeMap::new();
        for (doc, token) in self.docs.iter().zip(&self.doc_tokens) {
            let state = self.file_state(doc.entity.read(cx));
            if let Some((state, detail)) = state.filter(|_| shown.contains(token)) {
                let id = doc.entity.entity_id().as_non_zero_u64().get();
                said.insert(id, format!("{state} · {detail}"));
            }
        }
        said.into_iter()
            .map(|(id, text)| unseen(LiveRegion::new(("file-state", id), text).assertive()))
            .collect()
    }

    pub(super) fn with_recovery(
        &self,
        doc: &Entity<Document>,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(state) = doc.read(cx).file_state else {
            return content;
        };
        let Some((name, detail)) = self.file_state(doc.read(cx)) else {
            return content;
        };
        let read_only = doc.read(cx).is_read_only();
        let id = doc.entity_id().as_non_zero_u64().get();
        let ui = Metrics::get(cx);
        let mut buttons = h_flex().max_w_full().flex_wrap().items_center().gap_1();
        let target = doc.clone();
        buttons = buttons.child(if state == State::Conflict {
            Button::new(("compare-versions", id))
                .primary()
                .label(self.tr("Compare changes…", "Sammenlign endringer…"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.compare_versions(target.clone(), window, cx)
                }))
        } else {
            Button::new(("retry-file", id))
                .primary()
                .label(self.tr("Retry", "Prøv igjen"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    target.update(cx, |doc, cx| {
                        doc.invalidate_disk_stamp();
                        doc.check_external(window, cx);
                    });
                    if target.read(cx).vault_root.is_some() {
                        let path = target.read(cx).path.clone();
                        this.vault
                            .update(cx, |vault, cx| vault.refresh_after_move(&[&path], cx));
                    }
                    if target.read(cx).dirty && !target.read(cx).conflict {
                        this.note_status(
                            this.tr(
                                "File available. Save to apply your edits.",
                                "Filen er tilgjengelig. Lagre for å bruke endringene.",
                            ),
                            cx,
                        );
                    }
                }))
        });
        if !read_only {
            let copy = doc.clone();
            let history = doc.clone();
            buttons = buttons
                .child(
                    Button::new(("save-copy", id))
                        .ghost()
                        .label(self.tr("Save copy…", "Lagre kopi…"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.save_as_for(copy.clone(), window, cx)
                        })),
                )
                .child(
                    Button::new(("file-history", id))
                        .ghost()
                        .label(self.tr("History…", "Historikk…"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.history_for(history.clone(), window, cx)
                        })),
                );
        }
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px(ui.inset)
                    .py(px(6.))
                    .bg(cx.theme().warning.opacity(0.12))
                    .child(
                        h_flex()
                            .max_w_full()
                            .gap(ui.gap)
                            .text_size(ui.label + px(1.))
                            .child(
                                Icon::new(assets::IconName::TriangleAlert)
                                    .with_size(ui.icon)
                                    .flex_none()
                                    .text_color(cx.theme().warning),
                            )
                            .child(div().font_medium().child(name))
                            .child(
                                div()
                                    .min_w_0()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(detail),
                            ),
                    )
                    .child(buttons),
            )
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element()
    }

    fn compare_versions(
        &mut self,
        doc: Entity<Document>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lang = self.settings.language;
        let path = doc.read(cx).path.clone();
        let local = doc.read(cx).composer_source(cx);
        let disk = match external_file::read(&path) {
            Ok(text) if text != local => text,
            _ => {
                doc.update(cx, |doc, cx| {
                    doc.invalidate_disk_stamp();
                    doc.check_external(window, cx);
                });
                return;
            }
        };
        let name = doc.read(cx).file_name();
        let diff = crate::document::build_conflict_diff(&name, &disk, &local);
        let title = format!(
            "{} · {name}",
            self.tr("Compare changes", "Sammenlign endringer")
        );
        let workspace = cx.entity();
        let versions = Rc::new((path, local, disk));
        self.refocus(window, cx);
        window.open_dialog(cx, move |dialog, window, cx| {
            let mut actions = h_flex().w_full().flex_wrap().justify_end().gap_2();
            for (index, (choice, label)) in [
                (Choice::Disk, lang.text("Use disk version", "Bruk diskversjon")),
                (Choice::Local, lang.text("Overwrite disk", "Overskriv diskversjonen")),
                (Choice::Both(lang.text("local", "lokal")), lang.text("Keep both", "Behold begge")),
            ].into_iter().enumerate() {
                let view = workspace.clone();
                let target = doc.clone();
                let versions = versions.clone();
                actions = actions.child(
                    Button::new(("resolve", index))
                        .when(choice == Choice::Local, |b| b.with_variant(crate::theme::destructive_action(cx)))
                        .when(matches!(choice, Choice::Both(_)), |b| b.primary())
                        .label(label)
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            view.update(cx, |this, cx| {
                                if !this.docs.iter().any(|open| open.entity == target) {
                                    return;
                                }
                                let (path, local, disk) = versions.as_ref();
                                let result = target.update(cx, |doc, cx| {
                                    doc.resolve_comparison(path, local, disk, choice, window, cx)
                                });
                                if result.is_err() {
                                    this.note_problem(lang.text(
                                        "Could not resolve safely. Compare again or save a copy.",
                                        "Kunne ikke løse konflikten trygt. Sammenlign på nytt eller lagre en kopi.",
                                    ), cx);
                                    return;
                                }
                                if matches!(choice, Choice::Both(_)) {
                                    let new_path = target.read(cx).path.clone();
                                    if target.read(cx).vault_root.is_some() {
                                        this.vault.update(cx, |vault, cx| vault.refresh(cx));
                                    }
                                    this.record_nav(&new_path);
                                    this.persist_tabs(cx);
                                }
                                let message = if choice == Choice::Disk {
                                    lang.text(
                                        "Disk version loaded. Your draft is in history.",
                                        "Diskversjonen er lastet inn. Utkastet ligger i historikken.",
                                    ).to_owned()
                                } else {
                                    format!("{} · {}", lang.text("Saved", "Lagret"), target.read(cx).file_name())
                                };
                                this.note_status(message, cx);
                            });
                        }),
                );
            }
            let close = workspace.clone();
            let counts = format!("−{} {}   +{} {}", diff.removed, lang.text("on disk", "på disk"),
                diff.added, lang.text("local", "lokalt"));
            let changes = div()
                .id("conflict-diff-scroll")
                .w_full()
                .max_h(px(320.).min(window.viewport_size().height * 0.4))
                .overflow_y_scroll()
                .p_2()
                .rounded(cx.theme().radius)
                .bg(cx.theme().muted)
                .when(diff.patch.is_empty(), |d| {
                    d.child(lang.text("Only line endings differ.", "Bare linjeskiftene er ulike."))
                })
                .child(history_view::render_patch(&diff.patch, cx));
            let explanation = lang.text(
                "Keep both saves your edits in a new file beside the original. The disk version stays in place.",
                "Behold begge lagrer endringene i en ny fil ved siden av originalen. Diskversjonen blir liggende.",
            );
            dialog
                .named_dialog(title.clone(), DialogSize::Large, lang, cx)
                .child(
                    v_flex()
                        .w_full()
                        .gap_2()
                        .child(crate::dialogs::hint(counts.clone(), cx))
                        .child(changes)
                        .child(crate::dialogs::hint(explanation, cx))
                        .child(actions),
                )
                .on_close(move |_, window, cx| {
                    close.update(cx, |this, cx| this.focus_active_pane_after_mount(window, cx))
                })
        });
    }

    pub(super) fn follow_external_moves(
        &mut self,
        moves: &[crate::vault::ExternalMove],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for moved in moves {
            if !moved.current() {
                continue;
            }
            self.follow_moved_entry(&moved.from, &moved.to, &[], window, cx);
            let mut change = moved.clone();
            if let Some(i) = self
                .external_moves
                .iter()
                .position(|prev| prev.to == moved.from)
            {
                change.from = self.external_moves.remove(i).from;
            }
            if change.from != change.to {
                self.external_moves.push(change);
            }
        }
        cx.notify();
    }

    pub(super) fn render_external_move(
        &self,
        moved: &crate::vault::ExternalMove,
        cx: &mut Context<Self>,
    ) -> Div {
        let lang = self.settings.language;
        let root = self.vault.read(cx).root.as_deref().unwrap_or(Path::new(""));
        let title = format!(
            "{} · {} → {}",
            self.tr("Moved outside Rísta", "Flyttet utenfor Rísta"),
            vault_rel(root, &moved.from),
            vault_rel(root, &moved.to)
        );
        let target = moved.clone();
        let dismiss = moved.clone();
        h_flex().w_full().px_3().py_1().flex_wrap().items_center().gap_2()
            .bg(cx.theme().muted)
            .child(LiveRegion::new("external-move", title).text_label().flex_1().min_w_0())
            .child(Button::new("repair-links").primary().small()
                .label(self.tr("Update links", "Oppdater lenker"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let Some(root) = this.vault.read(cx).root.clone() else { return };
                    let unsaved = match this.unsaved_for_move(&root, cx) {
                        Ok(unsaved) => unsaved,
                        Err(problem) => return this.note_problem(problem, cx),
                    };
                    let result = crate::vault_move::MovePlan::repair_external(
                        &root, &target, &this.vault.read(cx).ignore_filters, &unsaved);
                    match result {
                        Ok(paths) => {
                            this.external_moves.retain(|p| p != &target);
                            let changed = paths.iter().map(PathBuf::as_path).collect::<Vec<_>>();
                            this.vault.update(cx, |vault, cx| vault.refresh_after_move(&changed, cx));
                            this.note_status(format!("{} · {}", lang.text("Files updated", "Filer oppdatert"), changed.len()), cx);
                        }
                        Err(crate::note_composer::ComposeError::ExternalChange) => this.note_problem(
                            lang.text("Check the move and save or resolve affected edits first.", "Kontroller flyttingen og lagre eller løs berørte endringer først."), cx),
                        Err(err) => this.note_problem(err.message(lang == Language::Norwegian), cx),
                    }
                })))
            .child(Button::new("dismiss-move").ghost().small()
                .label(self.tr("Dismiss", "Lukk"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.external_moves.retain(|p| p != &dismiss);
                    cx.notify();
                })))
    }
}
