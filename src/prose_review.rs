//! Workspace entry points and the keyboard-accessible review of the active note.
use super::*;
use crate::prose::{self, Finding};
use crate::spellcheck::{self, Analysis, Projection};
use gpui_kit::component::menu::DropdownMenu;
use std::collections::VecDeque;

impl Workspace {
    /// Intercept actual typed keys before Source's quote-pair bindings. Paste,
    /// undo, completions and programmatic edits never enter this path.
    pub(super) fn observe_punctuation(cx: &mut Context<Self>) -> Subscription {
        let workspace = cx.weak_entity();
        cx.intercept_keystrokes(move |event, window, cx| {
            let typed = typed_sign(&event.keystroke, cfg!(target_os = "windows"));
            let Some(key @ ("'" | "\"" | "-" | ".")) = typed.as_deref() else {
                return;
            };
            let m = event.keystroke.modifiers;
            if m.platform || m.alt || m.control || m.function {
                return;
            }
            let Some(ws) = workspace.upgrade() else {
                return;
            };
            if !ws.read(cx).settings.prose.handles(key) || window.has_active_dialog(cx) {
                return;
            }
            let ws = ws.read(cx);
            let Some(tab) = ws.active.and_then(|i| ws.docs.get(i)) else {
                return;
            };
            let Some(live) = tab.live.clone() else { return };
            let norwegian =
                prose::norwegian_quotes(&ws.settings.spellcheck_languages, ws.settings.language);
            let vim = ws.settings.vim_mode;
            let doc = tab.entity.clone();
            let editor = doc.read(cx).editor.clone();
            let selection = editor.read(cx).selected_range();
            if !selection.is_empty() || doc.read(cx).is_read_only() {
                return;
            }
            if editor.read(cx).focus_handle(cx).is_focused(window) {
                if vim || editor.update(cx, |ed, cx| ed.marked_text_range(window, cx).is_some()) {
                    return;
                }
            } else if live.update(cx, |live, cx| live.prose_caret(window, cx))
                != Some(selection.start)
            {
                return;
            }
            let value = editor.read(cx).value();
            let Some((range, replacement)) =
                prose::trigger(&value, selection.start, key, norwegian)
            else {
                return;
            };
            let mut literal = value.to_string();
            literal.insert_str(selection.start, key);
            // Two native transactions. Undo restores literal input with the
            // insertion point after it, including in the projected Live block.
            if literal.len() <= 32 * 1024 {
                if !prose::in_prose(&literal, &range) {
                    return;
                }
                doc.update(cx, |doc, cx| {
                    doc.replace_live_range(selection, key, window, cx);
                    doc.replace_live_range(range, replacement, window, cx);
                });
            } else {
                // Parsing a long note can take several frames. Insert immediately
                // and only substitute if the writer is still at this exact edit.
                let focus = window.focused(cx);
                doc.update(cx, |doc, cx| {
                    let revision = doc.content_revision.wrapping_add(1);
                    doc.replace_live_range(selection, key, window, cx);
                    let check = cx.background_executor().spawn(async move {
                        prose::in_prose(&literal, &range).then_some((literal, range))
                    });
                    cx.spawn_in(window, async move |doc, window| {
                        let Some((literal, range)) = check.await else {
                            return;
                        };
                        let _ = window.update(|window, cx| {
                            if window.focused(cx) != focus {
                                return;
                            }
                            let _ = doc.update(cx, |doc, cx| {
                                let ed = doc.editor.read(cx);
                                if doc.content_revision == revision
                                    && ed.selected_range() == (range.end..range.end)
                                    && ed.value().as_ref() == literal
                                {
                                    doc.replace_live_range(range, replacement, window, cx);
                                }
                            });
                        });
                    })
                    .detach();
                });
            }
            window.prevent_default();
            cx.stop_propagation();
        })
    }

    pub(super) fn show_prose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        let document = self
            .active
            .and_then(|i| self.docs.get(i))
            .filter(|tab| {
                tab.live.is_some()
                    && self.folder.is_none()
                    && self.graph.is_none()
                    && self.settings.view_mode != ViewMode::Preview
            })
            .map(|tab| tab.entity.clone());
        let language = self.settings.language;
        let workspace = cx.weak_entity();
        let mut view = Review {
            workspace,
            document,
            installed: spellcheck::available_languages(),
            scan: None,
            findings: VecDeque::new(),
            suggestions: Vec::new(),
            snapshot: None,
            unavailable: false,
        };
        let view = cx.new(|cx| {
            view.scan(&self.settings, cx);
            view
        });
        window.open_dialog(cx, move |dialog, _, cx| {
            dialog
                .named_dialog(
                    language.text("Prose assistance", "Skrivehjelp"),
                    DialogSize::Medium,
                    language,
                    cx,
                )
                .child(view.clone())
        });
    }
}

struct Review {
    workspace: WeakEntity<Workspace>,
    document: Option<Entity<Document>>,
    installed: Vec<String>,
    scan: Option<Task<()>>,
    findings: VecDeque<Finding>,
    suggestions: Vec<String>,
    snapshot: Option<(u64, std::sync::Arc<str>)>,
    unavailable: bool,
}

impl Review {
    fn scan(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        self.scan = None;
        self.findings.clear();
        self.snapshot = None;
        self.suggestions.clear();
        self.unavailable = false;
        cx.notify();
        let Some(doc) = self.document.as_ref().map(|doc| doc.read(cx)) else {
            return;
        };
        let spelling = settings.spellcheck_enabled && spellcheck::is_supported();
        let grammar = settings.prose.grammar;
        if !spelling && !grammar {
            return;
        }
        let languages = settings.spellcheck_languages.clone();
        let revision = doc.content_revision;
        let checker = doc.spell_checker.clone();
        let cursor = doc.editor.read(cx).cursor();
        let text = doc.editor.read(cx).value().to_string();
        self.scan = Some(cx.spawn(async move |this, cx| {
            let selected = languages.clone();
            let (analysis, mut findings) = cx
                .background_executor()
                .spawn(async move {
                    let analysis = Analysis::new(text);
                    let findings = if grammar {
                        prose::grammar(&analysis, &selected)
                    } else {
                        Vec::new()
                    };
                    (analysis, findings)
                })
                .await;
            let mut unavailable = false;
            if spelling {
                // Bound native request size and UTF-16 mapping work. Releasing
                // the dialog cancels the scan, including any outstanding wait.
                for words in analysis.words.chunks(128) {
                    let projection = Projection::new(&analysis, words);
                    let receiver = checker.check(projection.text.clone(), &languages);
                    let Ok(Ok(result)) = receiver.recv().await else {
                        unavailable = true;
                        break;
                    };
                    findings.extend(projection.diagnostics(&result).into_iter().map(|range| {
                        Finding {
                            range,
                            grammar: None,
                        }
                    }));
                }
            }
            findings.sort_by_key(|f| (f.range.end < cursor, f.range.start));
            let _ = this.update(cx, |view, cx| {
                view.snapshot = Some((revision, analysis.text));
                view.unavailable = unavailable;
                view.findings = findings.into();
                view.scan = None;
                view.show_next(&languages, cx);
            });
        }));
    }

    fn show_next(&mut self, languages: &[String], cx: &mut Context<Self>) {
        self.suggestions.clear();
        if let (Some(f), Some((_, text)), Some(doc)) =
            (self.findings.front(), &self.snapshot, &self.document)
        {
            self.suggestions = match &f.grammar {
                Some(fix) => vec![fix.clone()],
                None => doc
                    .read(cx)
                    .spell_checker
                    .suggestions(&text[f.range.clone()], languages),
            };
        }
        cx.notify();
    }

    fn change(
        &mut self,
        patch: impl FnOnce(&mut Settings),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ws) = self.workspace.upgrade() else {
            return;
        };
        let check_changed = ws.update(cx, |ws, cx| {
            let mut settings = ws.settings.clone();
            patch(&mut settings);
            let check_changed = ws.settings.spellcheck_languages != settings.spellcheck_languages
                || ws.settings.spellcheck_enabled != settings.spellcheck_enabled
                || ws.settings.prose.grammar != settings.prose.grammar;
            ws.apply_settings(settings, window, cx);
            ws.sync_settings_window(cx);
            check_changed
        });
        if check_changed {
            self.scan(&ws.read(cx).settings.clone(), cx);
        }
        cx.notify();
    }

    fn act(&mut self, replacement: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(ws), Some(doc), Some(f), Some((revision, source))) = (
            self.workspace.upgrade(),
            self.document.clone(),
            self.findings.front(),
            &self.snapshot,
        ) else {
            return;
        };
        let range = f.range.clone();
        let original = &source[range.clone()];
        let current = doc.read(cx);
        let settings = &ws.read(cx).settings;
        let enabled = if f.grammar.is_some() {
            settings.prose.grammar
        } else {
            settings.spellcheck_enabled
        };
        if !enabled
            || ws.read(cx).active_doc() != Some(&doc)
            || current.is_read_only()
            || !spellcheck::target_matches(
                &current.editor.read(cx).value(),
                current.content_revision,
                *revision,
                range.start,
                range.end,
                original,
            )
        {
            self.scan(&ws.read(cx).settings.clone(), cx);
            return;
        }
        if let Some(replacement) = replacement {
            window.close_dialog(cx);
            doc.update(cx, |doc, cx| {
                doc.replace_live_range(range, replacement, window, cx)
            });
            window.defer(cx, move |window, cx| {
                ws.update(cx, |ws, cx| ws.refocus(window, cx));
            });
        } else {
            let languages = settings.spellcheck_languages.clone();
            if f.grammar.is_some() {
                self.findings.pop_front();
            } else {
                current.spell_checker.ignore(original);
                self.findings
                    .retain(|f| f.grammar.is_some() || &source[f.range.clone()] != original);
                doc.update(cx, |doc, cx| doc.dictionary_changed(cx));
            }
            self.show_next(&languages, cx);
        }
    }

    fn language_menu(&self, settings: &Settings, cx: &Context<Self>) -> impl IntoElement {
        let ui = settings.language;
        let selected = settings.spellcheck_languages.clone();
        let mut choices = self.installed.clone();
        for code in &selected {
            if !choices.contains(code) {
                choices.push(code.clone());
            }
        }
        choices.sort_by_key(|code| (!selected.contains(code), prose::language_name(code, ui)));
        let view = cx.weak_entity();
        Button::new("review-languages")
            .label(ui.text("Choose…", "Velg…"))
            .dropdown_menu(move |menu, _, _| {
                let system = view.clone();
                let mut menu = menu
                    .accessibility_label(ui.text("Languages", "Språk"))
                    .scrollable(true)
                    .max_h(px(260.))
                    .item(
                        PopupMenuItem::new(ui.text("System languages", "Systemspråk"))
                            .checked(selected.is_empty())
                            .on_click(move |_, window, cx| {
                                let _ = system.update(cx, |v, cx| {
                                    v.change(|s| s.spellcheck_languages.clear(), window, cx)
                                });
                            }),
                    )
                    .separator();
                for code in &choices {
                    let view = view.clone();
                    let id = code.clone();
                    menu = menu.item(
                        PopupMenuItem::new(prose::language_name(code, ui))
                            .checked(selected.contains(code))
                            .on_click(move |_, window, cx| {
                                let _ = view.update(cx, |v, cx| {
                                    v.change(
                                        |s| {
                                            if s.spellcheck_languages.contains(&id) {
                                                s.spellcheck_languages.retain(|l| l != &id);
                                            } else {
                                                s.spellcheck_languages.push(id.clone());
                                            }
                                        },
                                        window,
                                        cx,
                                    )
                                });
                            }),
                    );
                }
                menu
            })
    }
}

impl Render for Review {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(ws) = self.workspace.upgrade() else {
            return div().into_any_element();
        };
        let settings = &ws.read(cx).settings;
        let ui = settings.language;
        let options = settings.prose;
        let toggle = |id: &'static str,
                      name: &'static str,
                      detail: Option<&'static str>,
                      on: bool,
                      enabled: bool,
                      patch: fn(&mut Settings)| {
            let change =
                cx.listener(move |this, _: &bool, window, cx| this.change(patch, window, cx));
            crate::dialogs::switch_row(id, name, detail, on, enabled, cx, change)
        };
        let missing = settings
            .spellcheck_languages
            .iter()
            .filter(|code| !self.installed.contains(code))
            .cloned()
            .collect::<Vec<_>>();
        let quotes = if prose::norwegian_quotes(&settings.spellcheck_languages, ui) {
            "\"hei\" → «hei»"
        } else {
            "\"hi\" → “hi”"
        };
        let section = |name| Metrics::get(cx).section(name, cx);
        let spelling = spellcheck::is_supported();
        let mut body = v_flex()
            .w_full()
            .gap_1()
            .child(section(ui.text("While you type", "Mens du skriver")))
            .child(toggle(
                "smart-quotes",
                ui.text("Smart quotes", "Smarte anførselstegn"),
                Some(quotes),
                options.quotes,
                true,
                |s| s.prose.quotes ^= true,
            ))
            .child(toggle(
                "smart-dashes",
                ui.text("Dashes", "Tankestreker"),
                Some("-- → —"),
                options.dashes,
                true,
                |s| s.prose.dashes ^= true,
            ))
            .child(toggle(
                "smart-dots",
                ui.text("Ellipses", "Tre prikker"),
                Some("... → …"),
                options.ellipses,
                true,
                |s| s.prose.ellipses ^= true,
            ))
            .child(crate::dialogs::hint(
                ui.text(
                    "Undo brings back what you typed. Pasted text is left alone.",
                    "Angre gir deg tilbake det du skrev. Innlimt tekst røres ikke.",
                ),
                cx,
            ))
            .child(section(ui.text("In this note", "I dette notatet")).mt_3())
            .child(toggle(
                "prose-spelling",
                ui.text("Spelling", "Stavekontroll"),
                (!spelling).then(|| ui.text("Needs macOS", "Krever macOS")),
                settings.spellcheck_enabled && spelling,
                spelling,
                |s| s.spellcheck_enabled ^= true,
            ))
            .child(toggle(
                "prose-grammar",
                ui.text("Grammar", "Grammatikk"),
                Some(ui.text("Checked on this computer", "Sjekkes på denne maskinen")),
                options.grammar,
                true,
                |s| s.prose.grammar ^= true,
            ))
            .when(spelling, |body| {
                let chosen = if !missing.is_empty() {
                    format!(
                        "{} {}",
                        ui.text("Not installed:", "Ikke installert:"),
                        missing.join(", ")
                    )
                } else if settings.spellcheck_languages.is_empty() {
                    ui.text("System languages", "Systemspråk").to_owned()
                } else {
                    settings
                        .spellcheck_languages
                        .iter()
                        .map(|s| prose::language_name(s, ui))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                body.child(
                    h_flex()
                        .w_full()
                        .gap_3()
                        .py_1()
                        .justify_between()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(ui.text("Languages", "Språk"))
                                .child(crate::dialogs::hint(chosen, cx)),
                        )
                        .child(self.language_menu(settings, cx)),
                )
            });
        if self.unavailable {
            body = body.child(crate::dialogs::problem(
                "spelling-unavailable",
                ui.text(
                    "Spelling is unavailable. Check your languages.",
                    "Stavekontroll er utilgjengelig. Sjekk språkvalgene.",
                ),
                cx,
            ));
        }
        let status = if self.document.is_none() {
            ui.text(
                "Open an editable note to review it.",
                "Åpne et redigerbart notat for å se forslag.",
            )
        } else if self.scan.is_some() {
            ui.text("Checking locally…", "Sjekker lokalt…")
        } else if self.snapshot.is_none() {
            ui.text(
                "Enable spelling or grammar for suggestions.",
                "Slå på stavekontroll eller grammatikk for å få forslag.",
            )
        } else if let (Some(f), Some((_, text))) = (self.findings.front(), &self.snapshot) {
            let category = if f.grammar.is_some() {
                ui.text("Grammar", "Grammatikk")
            } else {
                ui.text("Spelling", "Stavekontroll")
            };
            let line = text[..f.range.start]
                .bytes()
                .filter(|&b| b == b'\n')
                .count()
                + 1;
            let original = &text[f.range.clone()];
            body = body.child(
                v_flex()
                    .mt_2()
                    .p_3()
                    .gap_2()
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().muted)
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .justify_between()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_semibold()
                                    .child(original.to_owned()),
                            )
                            .child(crate::dialogs::hint(
                                format!("{category} · {} {line}", ui.text("Line", "Linje")),
                                cx,
                            )),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .children(self.suggestions.iter().enumerate().map(|(i, fix)| {
                                let fix = fix.clone();
                                Button::new(("prose-replace", i))
                                    .label(fix.clone())
                                    .accessibility_label(format!(
                                        "{} {fix}",
                                        ui.text("Replace with", "Erstatt med")
                                    ))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.act(Some(&fix), window, cx)
                                    }))
                            }))
                            .child(
                                Button::new("review-ignore")
                                    .ghost()
                                    .label(if f.grammar.is_some() {
                                        ui.text("Ignore once", "Ignorer én gang")
                                    } else {
                                        ui.text("Ignore word", "Ignorer ord")
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.act(None, window, cx)
                                    })),
                            ),
                    ),
            );
            if self.suggestions.is_empty() {
                ui.text("No replacements found.", "Fant ingen erstatninger.")
            } else {
                ui.text(
                    "Choose a replacement or ignore this suggestion.",
                    "Velg en erstatning eller ignorer forslaget.",
                )
            }
        } else {
            ui.text("No more suggestions.", "Ingen flere forslag.")
        };
        body.child(crate::dialogs::hint(status, cx).mt_1())
            .into_any_element()
    }
}
