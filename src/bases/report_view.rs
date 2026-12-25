//! Read-only preview. The entire row opens its source, including task lines.
use super::{takes_press, BaseView, Computed, SpecSrc};
use crate::workspace_design::TypeScale as _;

use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::rc::Rc;

fn columns(values: impl IntoIterator<Item = String>) -> Div {
    h_flex().w_full().gap_2().children(
        values
            .into_iter()
            .map(|value| div().flex_1().min_w_0().truncate().child(value)),
    )
}

impl BaseView {
    pub(super) fn render_report(&self, result: Rc<Computed>, cx: &Context<Self>) -> AnyElement {
        let lang = self
            .workspace
            .upgrade()
            .map(|ws| ws.read(cx).language())
            .unwrap_or_default();
        let theme = cx.theme();
        let called = result.view_names.get(self.view_ix).cloned();
        let frame = v_flex()
            .id("base-page")
            .role(Role::Group)
            .aria_label(called.unwrap_or_else(|| "Database".into()))
            .track_focus(&self.places.focus)
            .w_full()
            .p_2()
            .gap_1()
            .text_label()
            .text_color(theme.foreground);
        if let Some(error) = &result.error {
            let script = error == "dataviewjs";
            let own_file = matches!(self.spec_src, SpecSrc::Doc(_));
            let title = if script {
                lang.text("Rísta does not run scripts", "Rísta kjører ikke skript")
            } else {
                lang.text(
                    "This view cannot be shown",
                    "Denne visningen kan ikke vises",
                )
            };
            let hint = if script {
                lang.text(
                    "Use LIST or TABLE in a dataview block instead.",
                    "Bruk LIST eller TABLE i en dataview-blokk i stedet.",
                )
            } else if own_file {
                lang.text(
                    "Something in the file is not understood. Open the source and check what is named below.",
                    "Noe i filen blir ikke forstått. Åpne kilden og kontroller det som er nevnt under.",
                )
            } else {
                lang.text(
                    "Check the view, fields and expressions in the source.",
                    "Kontroller visningen, feltene og uttrykkene i kilden.",
                )
            };
            // What the reader of the file needs: where it went wrong.
            let detail = (!script).then(|| {
                div()
                    .text_caption()
                    .text_color(theme.muted_foreground)
                    .child(error.clone())
            });
            let label = format!("{title}. {hint} {error}");
            let this = cx.entity();
            let frame = frame.when(result.view_names.len() > 1, |d| {
                d.child(h_flex().flex_wrap().gap_1().children(
                    result.view_names.iter().enumerate().map(|(i, name)| {
                        let this = this.clone();
                        Button::new(("report-view", i))
                            .debug_selector(|| format!("report-view-{i}"))
                            .map(|button| takes_press(button, &self.workspace))
                            .small()
                            .ghost()
                            .label(name.clone())
                            .when(i == self.view_ix, |b| b.bg(theme.secondary))
                            .on_click(move |_, _, cx| {
                                this.update(cx, |view, cx| {
                                    view.view_ix = i;
                                    view.sort = None;
                                    cx.notify();
                                })
                            })
                    }),
                ))
            });
            // A database file has the pane to itself. A report inside a note
            // stays as small as the lines around it.
            if own_file {
                return frame
                    .child(
                        crate::dialogs::empty_state(assets::IconName::CircleAlert, title, hint, cx)
                            .id("report-alert")
                            .role(Role::Alert)
                            .aria_label(label)
                            .children(detail.map(|detail| detail.max_w(px(480.)).text_center()))
                            .child(
                                Button::new("report-source")
                                    .small()
                                    .label(lang.text("Edit source", "Rediger kilden"))
                                    .on_click({
                                        // The pane this file is in, which need
                                        // not be the one that has focus.
                                        let workspace = self.workspace.clone();
                                        let source = match &self.spec_src {
                                            SpecSrc::Doc(doc) => Some(doc.entity_id()),
                                            _ => None,
                                        };
                                        move |_, window, cx| {
                                            let Some(source) = source else {
                                                return;
                                            };
                                            let _ = workspace.update(cx, |workspace, cx| {
                                                workspace.edit_source_of(source, window, cx)
                                            });
                                        }
                                    }),
                            ),
                    )
                    .into_any_element();
            }
            return frame
                .child(
                    h_flex()
                        .id("report-alert")
                        .role(Role::Alert)
                        .aria_label(label)
                        .items_start()
                        .gap_2()
                        .child(
                            Icon::new(assets::IconName::CircleAlert)
                                .size(px(14.))
                                .mt(px(2.))
                                .text_color(theme.danger),
                        )
                        .child(
                            v_flex()
                                .min_w_0()
                                .gap_0p5()
                                .child(div().font_medium().child(title))
                                .child(
                                    div()
                                        .text_caption()
                                        .text_color(theme.muted_foreground)
                                        .child(hint),
                                )
                                .children(detail),
                        ),
                )
                .into_any_element();
        }
        let mut headers = result.headers.clone();
        for (name, col) in headers.iter_mut().zip(&result.columns) {
            *name = match (col.as_str(), name.as_str()) {
                ("file.basename", "file.basename") => lang.text("Note", "Notat"),
                ("file.day", "file.day") => lang.text("Date", "Dato"),
                ("file.path", "Path") => lang.text("Path", "Sti"),
                ("file.folder", "Folder") => lang.text("Folder", "Mappe"),
                ("file.mtime", "Modified") => lang.text("Modified", "Endret"),
                ("file.ctime", "Created") => lang.text("Created", "Opprettet"),
                ("file.links", "Links") => lang.text("Links", "Lenker"),
                ("file.backlinks", "Backlinks") => lang.text("Backlinks", "Tilbakelenker"),
                ("file.size", "Size") => lang.text("Size", "Størrelse"),
                ("file.starred", "Starred") => lang.text("Starred", "Favoritt"),
                ("file.embeds", "Embeds") => lang.text("Embeds", "Innebygginger"),
                _ => continue,
            }
            .into();
        }
        if result.kind == "task" {
            headers.push(lang.text("Open task", "Åpen oppgave").into());
        }
        let count = result.rows.len();
        let workspace = self.workspace.clone();
        let root = self.vault.read(cx).root.clone().unwrap_or_default();
        let total = format!("{}: {count}", lang.text("Results", "Treff"));
        let frame = frame.child(
            h_flex()
                .id("report-status")
                .role(Role::Status)
                .aria_label(format!("{} · {total}", result.view_names[0]))
                .justify_between()
                .px_2()
                .text_caption()
                .text_color(theme.muted_foreground)
                .child(result.view_names[0].clone())
                .child(total),
        );
        if count == 0 {
            return frame
                .child(div().px_2().child(lang.text("No results", "Ingen treff")))
                .into_any_element();
        }
        frame
            .when(result.kind != "list", |d| {
                d.child(
                    div()
                        .px_2()
                        .py_1()
                        .text_caption()
                        .bg(theme.secondary)
                        .child(columns(headers.clone())),
                )
            })
            .child(
                uniform_list("report-rows", count, move |range, _, _| {
                    range
                        .map(|i| {
                            let row = &result.rows[i];
                            let path = row.path.clone();
                            let line = row.line;
                            let ws = workspace.clone();
                            let relative =
                                path.strip_prefix(&root).unwrap_or(&path).to_string_lossy();
                            let title = format!("{} {relative}", lang.text("Open", "Åpne"));
                            let fields = headers
                                .iter()
                                .zip(&row.cells)
                                .map(|(h, c)| format!("{h}: {}", c.shown()))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let label = format!("{title} · {fields}");
                            Button::new(("report-row", i))
                                .debug_selector(|| format!("report-row-{i}"))
                                .map(|row| takes_press(row, &ws))
                                .ghost()
                                .small()
                                .w_full()
                                .tooltip(label)
                                .child(columns(row.cells.iter().map(|c| c.shown())))
                                .on_click(move |_, window, cx| {
                                    let _ = ws.update(cx, |ws, cx| {
                                        ws.navigate_search_result(path.clone(), line, window, cx)
                                    });
                                })
                        })
                        .collect::<Vec<_>>()
                })
                .with_sizing_behavior(ListSizingBehavior::Infer)
                .max_h(px(250.))
                .w_full(),
            )
            .into_any_element()
    }
}
