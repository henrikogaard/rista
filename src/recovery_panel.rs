//! Recovery actions are bound to the document in the pane, including in split windows.
use super::*;
use crate::external_file::{self, State};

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

    pub(super) fn with_recovery(
        &self,
        doc: &Entity<Document>,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(state) = doc.read(cx).file_state else {
            return content;
        };
        let lang = self.settings.language;
        let read_only = doc.read(cx).is_read_only();
        let detail = if doc.read(cx).draft_failed {
            self.tr(
                "Local recovery failed. Save a copy.",
                "Lokal gjenoppretting mislyktes. Lagre en kopi.",
            )
        } else if state == State::Pending {
            self.tr(
                "Download in Finder, then retry.",
                "Last ned i Finder og prøv igjen.",
            )
        } else if read_only {
            self.tr("Check the original file.", "Kontroller originalfilen.")
        } else {
            self.tr("Saving paused", "Lagring satt på pause")
        };
        let message = format!("{} · {detail}", state.label(lang));
        let id = doc.entity_id().as_non_zero_u64().get();
        let mut buttons = h_flex().max_w_full().flex_wrap().items_center().gap_1();
        let target = doc.clone();
        buttons = buttons.child(if state == State::Conflict {
            Button::new(("compare-versions", id))
                .primary()
                .small()
                .label(self.tr("Compare changes…", "Sammenlign endringer…"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.compare_versions(target.clone(), window, cx)
                }))
        } else {
            Button::new(("retry-file", id))
                .primary()
                .small()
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
                        .small()
                        .label(self.tr("Save copy…", "Lagre kopi…"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.save_as_for(copy.clone(), window, cx)
                        })),
                )
                .child(
                    Button::new(("file-history", id))
                        .ghost()
                        .small()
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
                    .gap_1()
                    .px_3()
                    .py_1()
                    .bg(cx.theme().warning.opacity(0.12))
                    .child(
                        div()
                            .id(("file-state", id))
                            .role(Role::Status)
                            .aria_label(message.clone())
                            .max_w_full()
                            .text_sm()
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .child(message),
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
        self.refocus(window, cx);
        window.open_dialog(cx, move |dialog, window, cx| {
            let mut actions = h_flex().w_full().flex_wrap().justify_end().gap_2();
            for (overwrite, label) in [
                (false, lang.text("Use disk version", "Bruk diskversjon")),
                (true, lang.text("Overwrite disk", "Overskriv diskversjonen")),
            ] {
                let view = workspace.clone();
                let target = doc.clone();
                let (local, disk, path) = (local.clone(), disk.clone(), path.clone());
                actions = actions.child(Button::new(("resolve", usize::from(overwrite)))
                    .small().when(overwrite, |b| b.danger()).label(label)
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        view.update(cx, |this, cx| {
                            if !this.docs.iter().any(|open| open.entity == target) {return;}
                            let result = target.update(cx, |doc, cx| {
                                doc.resolve_comparison(&path, &local, &disk, overwrite, window, cx)
                            });
                            let msg = if result.is_err() {
                                lang.text("Could not resolve safely. Check the file and compare again.", "Kunne ikke løse konflikten trygt. Kontroller filen og sammenlign på nytt.")
                            } else if overwrite {
                                lang.text("Local version saved", "Lokal versjon lagret")
                            } else {
                                lang.text("Disk version loaded. Your draft is in history.", "Diskversjonen er lastet inn. Utkastet ligger i historikken.")
                            };
                            this.note_status(msg, cx);
                        });
                    }));
            }
            let view = workspace.clone();
            let target = doc.clone();
            let original = path.clone();
            let shown = local.clone();
            let close = workspace.clone();
            dialog.named_dialog(title.clone(), lang)
                .w(px(680.).min(window.viewport_size().width - px(32.)))
                .child(v_flex().w_full().gap_2()
                    .child(div().text_sm().child(format!("−{} {}   +{} {}", diff.removed, lang.text("on disk", "på disk"), diff.added, lang.text("local", "lokalt"))))
                    .child(div().id("conflict-diff-scroll").w_full().max_h(px(320.).min(window.viewport_size().height * 0.4))
                        .overflow_y_scroll().p_2().rounded(cx.theme().radius).bg(cx.theme().muted)
                        .when(diff.patch.is_empty(), |d| d.child(lang.text("Only line endings differ.", "Bare linjeskiftene er ulike.")))
                        .child(history_view::render_patch(&diff.patch, cx)))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(lang.text(
                        "Keep both saves your edits in a new file beside the original. The disk version stays in place.",
                        "Behold begge lagrer endringene i en ny fil ved siden av originalen. Diskversjonen blir liggende.")))
                    .child(actions.child(Button::new("keep-both").small().primary()
                        .label(lang.text("Keep both", "Behold begge"))
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            view.update(cx, |this, cx| {
                                if !this.docs.iter().any(|open| open.entity == target) || target.read(cx).path != original
                                    || target.read(cx).composer_source(cx) != shown
                                    || target.update(cx, |doc, cx| doc.keep_both(lang.text("local", "lokal"), cx)).is_err() {
                                    this.note_status(lang.text("Could not keep both. Try Save copy.", "Kunne ikke beholde begge. Prøv Lagre kopi."), cx);
                                    return;
                                }
                                let new_path = target.read(cx).path.clone();
                                if target.read(cx).vault_root.is_some() {
                                    this.vault.update(cx, |vault, cx| vault.refresh(cx));
                                }
                                this.record_nav(&new_path);
                                this.persist_tabs(cx);
                                this.note_status(format!("{} · {}", lang.text("Saved", "Lagret"), target.read(cx).file_name()), cx);
                            });
                        }))))
                .on_close(move |_, window, cx| close.update(cx, |this, cx| this.focus_active_pane_after_mount(window, cx)))
        });
    }
}

impl Workspace {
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
            .child(div().id("external-move").role(Role::Status).aria_label(title.clone()).text_sm().flex_1().min_w_0().child(title))
            .child(Button::new("repair-links").primary().small()
                .label(self.tr("Update links", "Oppdater lenker"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let Some(root) = this.vault.read(cx).root.clone() else { return };
                    let Some(unsaved) = this.unsaved_for_move(&root, cx) else { return };
                    let result = crate::vault_move::MovePlan::repair_external(
                        &root, &target, &this.vault.read(cx).ignore_filters, &unsaved);
                    match result {
                        Ok(paths) => {
                            this.external_moves.retain(|p| p != &target);
                            let changed = paths.iter().map(PathBuf::as_path).collect::<Vec<_>>();
                            this.vault.update(cx, |vault, cx| vault.refresh_after_move(&changed, cx));
                            this.note_status(format!("{} · {}", lang.text("Files updated", "Filer oppdatert"), changed.len()), cx);
                        }
                        Err(crate::note_composer::ComposeError::ExternalChange) => this.note_status(
                            lang.text("Check the move and save or resolve affected edits first.", "Kontroller flyttingen og lagre eller løs berørte endringer først."), cx),
                        Err(err) => this.note_status(err.message(lang == Language::Norwegian), cx),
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
