//! Explicit goal editing. Reaching a target only changes the inline figures.
use super::*;
use crate::writing::{word_stats, SessionGoal};

fn goal_input(
    target: Option<usize>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut input = InputState::new(window, cx).validate(|s, _| {
            s.is_empty() || (s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<usize>().is_ok())
        });
        if let Some(words) = target {
            input.set_value(words.to_string(), window, cx);
        }
        input
    })
}

fn target(input: &Entity<InputState>, cx: &App) -> Option<usize> {
    input.read(cx).value().parse().ok().filter(|&n| n > 0)
}

/// A goal: its field, the usual sizes one click away, and what it counts.
fn goal(
    id: &'static str,
    name: &'static str,
    input: &Entity<InputState>,
    counts: String,
    cx: &App,
) -> Div {
    let current = target(input, cx);
    let ui = Metrics::get(cx);
    let sizes = [250, 500, 1000, 2000].into_iter().map(|words: usize| {
        let input = input.clone();
        ui.choice(
            Button::new((id, words)).ghost().label(words.to_string()),
            current == Some(words),
            cx,
        )
        .on_click(move |_, window, cx| {
            input.update(cx, |input, cx| {
                input.set_value(words.to_string(), window, cx);
                input.focus(window, cx);
            });
            window.refresh();
        })
    });
    crate::dialogs::field(
        name,
        h_flex()
            .w_full()
            .gap_1()
            .child(div().w(px(112.)).child(Input::new(input).aria_label(name)))
            .children(sizes),
        cx,
    )
    .child(crate::dialogs::hint(counts, cx))
}

impl Workspace {
    pub(super) fn writing_document(&self, cx: &App) -> Option<&Entity<Document>> {
        let tab = self.docs.get(self.active?)?;
        // Only Markdown editors host Live. This also excludes .base, Canvas,
        // read-only attachments and pages covering the last active document.
        (self.graph.is_none()
            && self.folder.is_none()
            && tab.live.is_some()
            && !tab.entity.read(cx).is_read_only())
        .then_some(&tab.entity)
    }

    pub(super) fn show_writing_goals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lang = self.settings.language;
        let Some(doc) = self.writing_document(cx).cloned() else {
            self.note_status(
                lang.text(
                    "Open a note to set writing goals.",
                    "Åpne et notat for å angi skrivemål.",
                ),
                cx,
            );
            return;
        };
        let path = doc.read(cx).path.clone();
        let words = word_stats(&doc.read(cx).editor.read(cx).value()).0;
        let saved = path.to_str().is_some_and(|p| !p.is_empty());
        let document = goal_input(self.settings.writing_goals.get(&path).copied(), window, cx);
        let session = goal_input(doc.read(cx).session_goal.map(|g| g.target), window, cx);
        let first = if saved {
            document.clone()
        } else {
            session.clone()
        };
        let error = Rc::new(std::cell::Cell::new(None));
        let confirm: DialogConfirm = Rc::new({
            let (document, session, error) = (document.clone(), session.clone(), error.clone());
            let view = cx.entity();
            move |_, _, cx| {
                view.update(cx, |this, cx| {
                    if this.writing_document(cx) != Some(&doc) || doc.read(cx).path != path {
                        error.set(crate::dialogs::refused(
                            lang.text(
                                "The active note changed. Reopen writing goals.",
                                "Aktivt notat ble endret. Åpne skrivemål på nytt.",
                            ),
                            cx,
                        ));
                        cx.notify();
                        return false;
                    }
                    let goal = target(&document, cx);
                    if saved && this.settings.writing_goals.get(&path).copied() != goal {
                        let mut proposed = this.settings.clone();
                        if let Some(words) = goal {
                            proposed.writing_goals.insert(path.clone(), words);
                        } else {
                            proposed.writing_goals.remove(&path);
                        }
                        let latest = &cx.global::<crate::windows::WindowManager>().settings;
                        let (merged, _) = crate::windows::merge_preferences(
                            &this.settings_baseline,
                            &proposed,
                            latest,
                            None,
                        );
                        if crate::windows::save_preferences(merged, cx).is_err() {
                            error.set(crate::dialogs::refused(
                                lang.text(
                                    "Could not save the goal. Try again.",
                                    "Kunne ikke lagre målet. Prøv igjen.",
                                ),
                                cx,
                            ));
                            cx.notify();
                            return false;
                        }
                        this.settings.writing_goals = proposed.writing_goals;
                        this.settings_baseline.writing_goals = this.settings.writing_goals.clone();
                    }
                    let session_target = target(&session, cx);
                    doc.update(cx, |doc, cx| {
                        // The preview debounce may still be pending when the goal starts.
                        let words = word_stats(&doc.editor.read(cx).value()).0;
                        doc.session_goal =
                            SessionGoal::update(doc.session_goal, session_target, words);
                    });
                    cx.notify();
                    true
                })
            }
        });
        window.open_dialog(cx, move |dialog, _, cx| {
            dialog
                .named_dialog(
                    lang.text("Writing goals", "Skrivemål"),
                    DialogSize::Small,
                    lang,
                    cx,
                )
                .child(
                    v_flex()
                        .w_full()
                        .gap_4()
                        .map(|form| {
                            if saved {
                                form.child(goal(
                                    "note-goal",
                                    lang.text("Words in this note", "Ord i dette notatet"),
                                    &document,
                                    match lang {
                                        Language::English => format!("{words} words now."),
                                        Language::Norwegian => format!("{words} ord nå."),
                                    },
                                    cx,
                                ))
                            } else {
                                form.child(crate::dialogs::hint(
                                    lang.text(
                                        "Save the note to set a goal for its length.",
                                        "Lagre notatet for å sette et mål for lengden.",
                                    ),
                                    cx,
                                ))
                            }
                        })
                        .child(goal(
                            "session-goal",
                            lang.text("New words in this session", "Nye ord i denne økten"),
                            &session,
                            lang.text(
                                "Counts from now until you close the tab.",
                                "Teller fra nå til du lukker fanen.",
                            )
                            .to_owned(),
                            cx,
                        ))
                        .child(crate::dialogs::hint(
                            lang.text(
                                "Leave a field empty for no goal. Progress shows in the status bar.",
                                "La feltet stå tomt for ikke å ha et mål. Fremdriften vises i statuslinjen.",
                            ),
                            cx,
                        ))
                        .when_some(error.get(), |form, message| {
                            form.child(crate::dialogs::refusal("goal-error", message, cx))
                        }),
                )
                .footer(dialog_footer(
                    lang.text("Cancel", "Avbryt"),
                    ("save-writing-goals", lang.text("Save", "Lagre")),
                    confirm.clone(),
                ))
                .on_ok({
                    let confirm = confirm.clone();
                    move |event, window, cx| confirm(event, window, cx)
                })
        });
        window.defer(cx, move |window, cx| {
            first.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        });
    }

    pub(super) fn writing_selection(&self, cx: &App) -> Option<(usize, usize)> {
        let tab = self.docs.get(self.active?)?;
        match self.settings.view_mode {
            ViewMode::Live => tab.live.as_ref()?.read(cx).selection_stats(cx),
            ViewMode::Source | ViewMode::Split => {
                crate::writing::selection_stats(tab.entity.read(cx).editor.read(cx))
            }
            ViewMode::Preview => None,
        }
    }
}
