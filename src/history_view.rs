//! The Page history dialog: browse a document's saved snapshots, preview what
//! restoring one would change, and restore it.

use super::*;
use crate::document::Document;

pub struct HistoryView {
    doc: Entity<Document>,
    path: PathBuf,
    snapshots: Vec<(u64, PathBuf)>,
    selected: Option<usize>,
    local_count: usize,
    failed: bool,
    language: Language,
}

impl HistoryView {
    pub fn new(
        doc: Entity<Document>,
        root: Option<PathBuf>,
        path: PathBuf,
        language: Language,
    ) -> Self {
        let mut snapshots = crate::external_file::drafts(&path);
        let local_count = snapshots.len();
        if let Some(root) = root {
            snapshots.extend(crate::history::snapshots(&root, &path));
        }
        Self {
            doc,
            path,
            selected: (!snapshots.is_empty()).then_some(0),
            snapshots,
            local_count,
            failed: false,
            language,
        }
    }
}

/// When a version was saved, in the reader's own time: `Today 14:32`.
fn version_time(seconds: u64, today: chrono::NaiveDate, language: Language) -> String {
    let Some(at) = i64::try_from(seconds)
        .ok()
        .and_then(|seconds| chrono::TimeZone::timestamp_opt(&chrono::Local, seconds, 0).single())
    else {
        return crate::history::format_epoch(seconds);
    };
    format!(
        "{} {}",
        crate::workspace_design::day_label(at.date_naive(), today, language),
        at.format("%H:%M")
    )
}

impl Render for HistoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = self.language;
        let ui = Metrics::get(cx);
        let muted = cx.theme().muted_foreground;
        if self.snapshots.is_empty() {
            return v_flex().w_full().child(empty_state(
                assets::IconName::Clock,
                language.text("No earlier versions yet", "Ingen tidligere versjoner ennå"),
                language.text(
                    "A version is kept each time the note is saved.",
                    "En versjon tas vare på hver gang notatet lagres.",
                ),
                cx,
            ));
        }
        let selected = self.selected;
        let doc = self.doc.clone();
        let current = doc.read(cx).composer_source(cx);
        let label = self
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let preview = selected
            .and_then(|index| self.snapshots.get(index))
            .and_then(|(_, file)| crate::external_file::read(file).ok())
            .map(|snapshot| {
                // `simple_diff` compares lines, so it cannot tell a
                // newline-only change from no change; compare the text.
                let identical = current == snapshot;
                let diff = crate::agent::simple_diff(&label, &current, &snapshot);
                (snapshot, diff, identical)
            });
        let today = chrono::Local::now().date_naive();
        let mut list = v_flex().w_full().gap_0p5();
        for (index, (timestamp, _)) in self.snapshots.iter().enumerate() {
            let kind = if index < self.local_count {
                language.text("Local recovery", "Lokal gjenoppretting")
            } else {
                language.text("Saved version", "Lagret versjon")
            };
            let when = version_time(*timestamp, today, language);
            let chosen = Some(index) == selected;
            list = list.child(
                v_flex()
                    .id(("history-row", index))
                    .named_action(format!("{when} · {kind}"), cx.theme().ring)
                    .w_full()
                    .px_2()
                    .py_1()
                    .rounded(cx.theme().radius)
                    .cursor_pointer()
                    .map(|row| {
                        if chosen {
                            row.bg(cx.theme().primary.opacity(crate::workspace_design::TINT))
                        } else {
                            row.hover(|style| style.bg(cx.theme().muted.opacity(0.45)))
                        }
                    })
                    .child(div().when(chosen, |name| name.font_medium()).child(when))
                    .child(div().text_caption().text_color(muted).child(kind))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected = Some(index);
                        this.failed = false;
                        cx.notify();
                    })),
            );
        }
        // Both columns keep one height, so choosing a version moves nothing.
        let height = (window.viewport_size().height - px(280.)).clamp(px(140.), px(420.));
        let missing = self.failed || (selected.is_some() && preview.is_none());
        let state = preview.as_ref().map(|(_, diff, identical)| {
            if *identical {
                language.text(
                    "This version matches the current text.",
                    "Denne versjonen er lik gjeldende tekst.",
                )
            } else if diff.is_empty() {
                language.text(
                    "Only line endings or trailing whitespace differ.",
                    "Bare linjeskift eller etterfølgende mellomrom skiller.",
                )
            } else {
                language.text(
                    "What changes if you restore this version",
                    "Hva som endres hvis du gjenoppretter denne versjonen",
                )
            }
        });
        let comparison = v_flex()
            .flex_1()
            .min_w_0()
            .h(height)
            .gap(ui.gap)
            .children(state.map(|state| ui.section(state, cx)))
            .children(
                preview
                    .as_ref()
                    .filter(|(_, diff, _)| !diff.is_empty())
                    .map(|(_, diff, _)| {
                        div()
                            .id("history-diff")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .rounded(cx.theme().radius)
                            .border_1()
                            .border_color(cx.theme().border)
                            .p_2()
                            .child(render_patch(diff, cx))
                    }),
            );
        let restore = preview.map(|(snapshot, _, identical)| {
            let path = self.path.clone();
            Button::new("history-restore")
                .primary()
                .label(language.text("Restore this version", "Gjenopprett denne versjonen"))
                .disabled(identical)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if doc.read(cx).path != path
                        || doc.read(cx).composer_source(cx) != current
                        || doc.update(cx, |doc, cx| doc.preserve_draft(cx)).is_err()
                    {
                        this.failed = true;
                        cx.notify();
                        return;
                    }
                    doc.update(cx, |doc, cx| doc.restore_text(snapshot.clone(), window, cx));
                    window.close_dialog(cx);
                }))
        });
        v_flex()
            .w_full()
            .gap(ui.inset)
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(ui.inset)
                    .child(
                        div()
                            .id("history-list")
                            .w(px(190.))
                            .flex_none()
                            .h(height)
                            .overflow_y_scroll()
                            .child(list),
                    )
                    .child(comparison),
            )
            .when(missing, |this| {
                this.child(crate::dialogs::problem(
                    "history-error",
                    language.text(
                        "Could not restore safely. Check the file and reopen history.",
                        "Kunne ikke gjenopprette trygt. Kontroller filen og åpne historikken på nytt.",
                    ),
                    cx,
                ))
            })
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(ui.gap)
                    .child(
                        Button::new("history-close")
                            .label(language.text("Close", "Lukk"))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(
                                    Box::new(gpui_kit::base::actions::Cancel),
                                    cx,
                                )
                            }),
                    )
                    .children(restore),
            )
    }
}

/// The content lines of a `simple_diff` patch. Its three header lines
/// (`---`, `+++`, `@@`) are skipped by position, so a removed line that
/// happens to begin with `-- ` is not mistaken for a header and hidden.
fn patch_body(diff: &str) -> impl Iterator<Item = &str> {
    diff.lines().skip(3)
}

pub(super) fn render_patch(diff: &str, cx: &App) -> impl IntoElement {
    v_flex()
        .w_full()
        .font_family(cx.theme().mono_font_family.clone())
        .children(patch_body(diff).map(|line| {
            let text = match line.split_at_checked(1) {
                Some((sign @ ("+" | "-"), rest)) => format!("{sign} {rest}"),
                // The lines between two places are the same in both.
                _ => "…".to_owned(),
            };
            let row = div().w_full().px_1().rounded(cx.theme().radius).child(text);
            if line.starts_with('+') {
                row.text_color(cx.theme().foreground)
                    .bg(cx.theme().success.opacity(0.1))
            } else if line.starts_with('-') {
                row.text_color(cx.theme().foreground)
                    .bg(cx.theme().danger.opacity(0.1))
            } else {
                row.text_color(cx.theme().muted_foreground)
            }
        }))
}

#[cfg(test)]
mod tests {
    use super::patch_body;

    #[test]
    fn patch_body_keeps_content_lines() {
        let diff = "--- a.md\n+++ a.md\n@@ -1,1 +1,2 @@\n--- important warning\n+ok\n";
        let body = patch_body(diff).collect::<Vec<_>>();
        assert_eq!(body, vec!["--- important warning", "+ok"]);
    }

    #[test]
    fn a_version_is_dated_in_words_with_its_time() {
        use crate::settings::Language;
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        let noon = chrono::TimeZone::from_local_datetime(
            &chrono::Local,
            &today.and_hms_opt(12, 5, 0).unwrap(),
        )
        .single()
        .unwrap()
        .timestamp() as u64;
        assert_eq!(
            super::version_time(noon, today, Language::English),
            "Today 12:05"
        );
        assert_eq!(
            super::version_time(noon - 86_400, today, Language::Norwegian),
            "I går 12:05"
        );
    }

    #[test]
    fn patch_body_is_empty_for_an_empty_diff() {
        assert_eq!(patch_body("").count(), 0);
    }
}
