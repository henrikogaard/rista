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

impl Render for HistoryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = self.language;
        let norwegian = language == Language::Norwegian;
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

        let mut list = v_flex().w_full().py_1();
        if self.snapshots.is_empty() {
            list = list.child(
                div()
                    .px_3()
                    .py_2()
                    .text_label()
                    .text_color(cx.theme().muted_foreground)
                    .child(language.text(
                        "No snapshots yet — history is taken on each save.",
                        "Ingen øyeblikksbilder ennå — historikk tas ved hver lagring.",
                    )),
            );
        }
        for (index, (timestamp, _)) in self.snapshots.iter().enumerate() {
            let kind = if index < self.local_count {
                language.text("Local recovery", "Lokal gjenoppretting")
            } else {
                language.text("Page history", "Sidehistorikk")
            };
            let label = format!(
                "{} · {} · {}",
                kind,
                crate::history::format_epoch(*timestamp),
                index + 1
            );
            list = list.child(
                div()
                    .id(("history-row", index))
                    .named_action(label.clone(), cx.theme().ring)
                    .w_full()
                    .px_3()
                    .py_1p5()
                    .rounded(cx.theme().radius)
                    .cursor_pointer()
                    .when(Some(index) == selected, |row| row.bg(cx.theme().secondary))
                    .hover(|style| style.bg(cx.theme().muted))
                    .child(
                        div()
                            .text_label()
                            .text_color(cx.theme().foreground)
                            .child(label),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected = Some(index);
                        this.failed = false;
                        cx.notify();
                    })),
            );
        }

        v_flex()
            .w_full()
            .gap_2()
            .child(
                div()
                    .id("history-list")
                    .max_h(px(220.))
                    .overflow_y_scroll()
                    .child(list),
            )
            .when(self.failed || (selected.is_some() && preview.is_none()), |this| this.child(
                div().text_label().text_color(cx.theme().danger).child(language.text(
                    "Could not restore safely. Check the file and reopen history.",
                    "Kunne ikke gjenopprette trygt. Kontroller filen og åpne historikken på nytt."))))
            .when_some(preview, |this, (snapshot, diff, identical)| {
                let newline_only = !identical && diff.is_empty();
                let path = self.path.clone();
                this.child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_caption()
                                .text_color(cx.theme().muted_foreground)
                                .child(if identical {
                                    language.text(
                                        "This version matches the current text.",
                                        "Denne versjonen er lik gjeldende tekst.",
                                    )
                                } else if newline_only {
                                    language.text(
                                        "Only line endings or trailing whitespace differ.",
                                        "Bare linjeskift eller etterfølgende mellomrom skiller.",
                                    )
                                } else {
                                    language.text(
                                        "Changes if you restore this version:",
                                        "Endringer hvis du gjenoppretter denne versjonen:",
                                    )
                                }),
                        )
                        .when(!diff.is_empty(), |this| {
                            this.child(
                                div()
                                    .id("history-diff")
                                    .max_h(px(240.))
                                    .overflow_y_scroll()
                                    .child(render_patch(&diff, cx)),
                            )
                        })
                        .child(
                            Button::new("history-restore")
                                .primary()
                                .small()
                                .label(if norwegian {
                                    "Gjenopprett denne versjonen"
                                } else {
                                    "Restore this version"
                                })
                                .disabled(identical)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if doc.read(cx).path != path || doc.read(cx).composer_source(cx) != current
                                        || doc.update(cx, |doc, cx| doc.preserve_draft(cx)).is_err() {
                                        this.failed = true;
                                        cx.notify();
                                        return;
                                    }
                                    doc.update(cx, |doc, cx| doc.restore_text(snapshot.clone(), window, cx));
                                    window.close_dialog(cx);
                                })),
                        ),
                )
            })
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
        .text_label()
        .children(patch_body(diff).map(|line| {
            let text = match line.split_at_checked(1) {
                Some((sign @ ("+" | "-"), rest)) => format!("{sign} {rest}"),
                _ => line.to_string(),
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
    fn patch_body_is_empty_for_an_empty_diff() {
        assert_eq!(patch_body("").count(), 0);
    }
}
