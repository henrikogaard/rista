use super::*;
use crate::export::{ExportError, Format, Options, Output, Paper, Style};
use std::sync::Arc;

impl Workspace {
    pub(super) fn export_note(
        &mut self,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if format == Format::Pdf && !cfg!(target_os = "macos") {
            self.note_status(ExportError::Unsupported.message(self.settings.language), cx);
            return;
        }
        let Some(doc) = self.active_doc().cloned() else {
            self.note_status(
                self.tr("Open a Markdown note first", "Åpne et Markdown-notat først"),
                cx,
            );
            return;
        };
        let doc = doc.read(cx);
        if !matches!(
            crate::file_preview::extension(&doc.path).as_str(),
            "md" | "markdown"
        ) {
            self.note_status(
                self.tr("Open a Markdown note first", "Åpne et Markdown-notat først"),
                cx,
            );
            return;
        }
        let source = doc.path.clone();
        let text = doc.editor.read(cx).value().to_string();
        let root = doc.vault_root.clone();
        let files = self.vault.read(cx).attachment_path_snapshot();
        let language = self.settings.language;
        let note_style = doc.resolved_style.clone();
        let title = match format {
            Format::Pdf => language.text("Export PDF", "Eksporter PDF"),
            Format::Html => language.text("Export HTML", "Eksporter HTML"),
            Format::Docx => language.text("Export DOCX", "Eksporter DOCX"),
        };
        let detail = match format {
            Format::Pdf => language.text(
                "Fixed pages with the note’s fonts.",
                "Faste sider med notatets skrifttyper.",
            ),
            Format::Html => language.text(
                "One offline page. Fonts depend on the device.",
                "Én frakoblet nettside. Skrifttypene avhenger av enheten.",
            ),
            Format::Docx => language.text(
                "Editable text on light pages. Fonts and page breaks may vary.",
                "Redigerbar tekst på lyse sider. Skrifttyper og sideskift kan variere.",
            ),
        };
        // Parse the same unsaved snapshot as the export, once, off the UI thread.
        let summary = Rc::new(RefCell::new(String::new()));
        let expanded = Rc::new(std::cell::Cell::new(false));
        cx.spawn_in(window, {
            let summary = summary.clone();
            let snapshot = text.clone();
            async move |_, window| {
                let changes =
                    smol::unblock(move || crate::export::export_summary(&snapshot, language)).await;
                if !changes.is_empty() {
                    *summary.borrow_mut() = changes;
                    let _ = window.update(|window, _| window.refresh());
                }
            }
        })
        .detach();
        let view = cx.entity();
        let options = Rc::new(RefCell::new(Options {
            format,
            ..Default::default()
        }));
        let error = Rc::new(RefCell::new(None::<SharedString>));
        let margin = cx.new(|cx| InputState::new(window, cx).default_value("20"));
        self.refocus(window, cx);
        window.open_alert_dialog(cx, move |dialog, window, cx| {
            let ui = Metrics::get(cx);
            let margin_label = language.text("Margins (mm, 5–50)", "Marger (mm, 5–50)");
            let row = || h_flex().w_full().gap(ui.gap).flex_wrap().justify_between();
            let state = *options.borrow();
            let show_details = expanded.get();
            let details_label = language.text("Format details", "Om formatet");
            let colors = cx.theme().colors;
            let mut paper = h_flex().gap_1();
            for (id, label, value) in [
                ("pdf-a4", "A4", Paper::A4),
                ("pdf-letter", "Letter", Paper::Letter),
            ] {
                let options = options.clone();
                paper = paper.child(
                    Button::new(id)
                        .ghost()
                        .label(label)
                        .small()
                        .map(|b| ui.choice(b, state.paper == value, cx))
                        .on_click(move |_, window, _| {
                            options.borrow_mut().paper = value;
                            window.refresh();
                        }),
                );
            }
            let mut theme = h_flex().gap_1();
            for (id, label, value) in [
                (
                    "pdf-light",
                    language.text("Light theme", "Lyst tema"),
                    false,
                ),
                (
                    "pdf-active",
                    language.text("Active theme", "Aktivt tema"),
                    true,
                ),
            ] {
                let options = options.clone();
                theme = theme.child(
                    Button::new(id)
                        .ghost()
                        .label(label)
                        .small()
                        .map(|b| ui.choice(b, state.active_theme == value, cx))
                        .on_click(move |_, window, _| {
                            options.borrow_mut().active_theme = value;
                            window.refresh();
                        }),
                );
            }
            dialog
                .title(title)
                .w(px(460.).min(window.viewport_size().width - px(32.)))
                .button_props(
                    gpui_kit::component::dialog::DialogButtonProps::default()
                        .show_cancel(true)
                        .cancel_text(language.text("Cancel", "Avbryt"))
                        .ok_text(language.text("Choose destination…", "Velg målmappe…")),
                )
                .child(
                    v_flex()
                        .gap(ui.gap)
                        .text_label()
                        .when(!summary.borrow().is_empty(), |col| {
                            col.child(div().id("export-summary").role(Role::Status)
                                .aria_label(summary.borrow().clone())
                                .child(summary.borrow().clone()))
                        })
                        .when(format != Format::Html, |col| {
                            col.child(
                                row()
                                    .child(ui.section(language.text("Paper size", "Papirstørrelse"), cx))
                                    .child(paper),
                            )
                            .child(
                                row()
                                    .child(ui.section(margin_label, cx))
                                    .child(Input::new(&margin).aria_label(margin_label).w(px(100.))),
                            )
                        })
                        .when(format != Format::Docx, |col| {
                            col.child(row()
                                .child(ui.section(language.text("Appearance", "Utseende"), cx))
                                .child(theme))
                        })
                        .child(h_flex().child(
                            h_flex().id("export-details")
                                .named_action(details_label, colors.ring)
                                .aria_expanded(show_details)
                                .min_h(ui.row)
                                .gap_1()
                                .rounded(cx.theme().radius)
                                .cursor_pointer()
                                .text_size(ui.label)
                                .text_color(colors.muted_foreground)
                                .hover(move |style| style.text_color(colors.foreground))
                                .child(Icon::new(if show_details {
                                    assets::IconName::ChevronDown
                                } else {
                                    assets::IconName::ChevronRight
                                }).with_size(ui.icon))
                                .child(details_label)
                                .on_click({
                                    let expanded = expanded.clone();
                                    move |_, window, _| {
                                        expanded.set(!expanded.get());
                                        window.refresh();
                                    }
                                }),
                        ))
                        .when(show_details, |col| col.child(
                            v_flex().gap_1()
                                .text_size(ui.caption)
                                .text_color(colors.muted_foreground)
                                .child(detail)
                                .child(language.text(
                                    "Only this note is exported, including unsaved edits. Choose a new filename.",
                                    "Bare dette notatet eksporteres, også ulagrede endringer. Velg et nytt filnavn.",
                                ))
                                .child(language.text(
                                    "Local images, math and Mermaid become pictures. Unavailable content appears as a placeholder or source text.",
                                    "Lokale bilder, matematikk og Mermaid blir bilder. Utilgjengelig innhold vises som plassholder eller kildetekst.",
                                )),
                        ))
                        .when_some(error.borrow().clone(), |col, error| {
                            col.child(div().text_label().text_color(cx.theme().danger).child(error))
                        }),
                )
                .on_ok({
                    let note_style = note_style.clone();
                    let (view, options, margin, error, source, text, root, files) = (
                        view.clone(),
                        options.clone(),
                        margin.clone(),
                        error.clone(),
                        source.clone(),
                        text.clone(),
                        root.clone(),
                        files.clone(),
                    );
                    move |_, window, cx| {
                        let value = margin
                            .read(cx)
                            .value()
                            .replace(',', ".")
                            .parse::<f64>()
                            .ok();
                        let opts = Options {
                            margin_mm: value.unwrap_or(f64::NAN),
                            ..*options.borrow()
                        };
                        if !opts.valid() {
                            *error.borrow_mut() = Some(
                                language
                                    .text(
                                        "Enter a margin between 5 and 50 mm.",
                                        "Skriv inn en marg mellom 5 og 50 mm.",
                                    )
                                    .into(),
                            );
                            window.refresh();
                            return false;
                        }
                        let style = Style::new(&view.read(cx).settings, &note_style, opts.active_theme, cx);
                        let (view, source, text, root, files) = (
                            view.clone(),
                            source.clone(),
                            text.clone(),
                            root.clone(),
                            files.clone(),
                        );
                        window.close_dialog(cx);
                        window.defer(cx, move |window, cx| {
                            view.update(cx, |this, cx| {
                                this.save_export_snapshot(
                                    source, text, root, files, style, opts, window, cx,
                                );
                            });
                        });
                        false
                    }
                })
                .on_cancel(|_, _, _| true)
                .on_close({
                    let view = view.clone();
                    move |_, window, cx| {
                        view.update(cx, |this, cx| this.refocus(window, cx));
                    }
                })
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn save_export_snapshot(
        &mut self,
        source: PathBuf,
        text: String,
        root: Option<PathBuf>,
        files: Arc<Vec<PathBuf>>,
        style: Style,
        options: Options,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let extension = options.format.extension();
        let dir = source.parent().unwrap_or(Path::new("."));
        let name = source
            .with_extension(extension)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let receiver = cx.prompt_for_new_path(dir, Some(&name));
        let language = self.settings.language;
        cx.spawn_in(window, async move |view, window| {
            let Ok(Ok(Some(destination))) = receiver.await else {
                return;
            };
            if crate::file_preview::extension(&destination) != extension {
                let _ = view.update(window, |this, cx| {
                    this.note_status(
                        format!(
                            "{} .{extension}",
                            language.text(
                                "Choose a filename ending in",
                                "Velg et filnavn som slutter med"
                            )
                        ),
                        cx,
                    )
                });
                return;
            }
            let _ = view.update(window, |this, cx| {
                this.note_status(language.text("Preparing export…", "Klargjør eksport…"), cx)
            });
            let output = window
                .background_executor()
                .spawn(async move {
                    crate::export::prepare(
                        &text,
                        &source,
                        root.as_deref(),
                        files.as_ref().as_slice(),
                        &style,
                        options,
                    )
                })
                .await;
            let result = match output {
                Err(error) => Err(error),
                Ok(Output::File(bytes)) => Ok(bytes),
                Ok(Output::Print(html)) => {
                    #[cfg(target_os = "macos")]
                    {
                        match crate::export::ExportJob::start(html, options) {
                            Err(error) => Err(error),
                            Ok(mut job) => loop {
                                if let Some(result) = job.poll() {
                                    break result;
                                }
                                smol::Timer::after(std::time::Duration::from_millis(50)).await;
                            },
                        }
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        let _ = (html, options);
                        Err::<Vec<u8>, _>(ExportError::Unsupported)
                    }
                }
            };
            let result = match result {
                Ok(bytes) => {
                    window
                        .background_executor()
                        .spawn(async move { crate::export::save(&destination, &bytes) })
                        .await
                }
                Err(error) => Err(error),
            };
            let _ = view.update(window, |this, cx| {
                this.note_status(
                    match result {
                        Ok(()) => language.text("Note exported", "Notatet er eksportert"),
                        Err(error) => error.message(language),
                    },
                    cx,
                )
            });
        })
        .detach();
    }
}
