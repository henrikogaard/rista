use super::*;
use crate::export::{ExportError, Format, Options, Output, Paper, Style};
use gpui_kit::component::live_region::LiveRegion;
use std::sync::Arc;

/// Changes the file format in the export dialog that is already open.
pub(super) type SetFormat = Rc<dyn Fn(Format, &mut Window, &mut App)>;

/// What the Export window makes. The first three are files of the open note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ExportKind {
    Pdf,
    Html,
    Docx,
    Page,
    Site,
}

impl ExportKind {
    const ALL: [Self; 5] = [Self::Pdf, Self::Html, Self::Docx, Self::Page, Self::Site];

    fn of(format: Format) -> Self {
        match format {
            Format::Pdf => Self::Pdf,
            Format::Html => Self::Html,
            Format::Docx => Self::Docx,
        }
    }

    fn format(self) -> Option<Format> {
        match self {
            Self::Pdf => Some(Format::Pdf),
            Self::Html => Some(Format::Html),
            Self::Docx => Some(Format::Docx),
            Self::Page | Self::Site => None,
        }
    }

    fn label(self, l: Language) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Html => "HTML",
            Self::Docx => "Word",
            Self::Page => l.text("Web page", "Nettside"),
            Self::Site => l.text("Website", "Nettsted"),
        }
    }

    /// One line on what the choice gives.
    fn detail(self, l: Language) -> &'static str {
        match self {
            Self::Pdf => l.text(
                "This note as fixed pages with its own fonts.",
                "Dette notatet som faste sider med notatets skrifttyper.",
            ),
            Self::Html => l.text(
                "This note as one offline page. Fonts depend on the device.",
                "Dette notatet som én frakoblet nettside. Skrifttypene avhenger av enheten.",
            ),
            Self::Docx => l.text(
                "This note as editable text on light pages. Fonts and page breaks may vary.",
                "Dette notatet som redigerbar tekst på lyse sider. Skrifttyper og sideskift kan variere.",
            ),
            Self::Page => l.text(
                "This note as a page in a local folder. You check it in your browser first, and can update or remove it later.",
                "Dette notatet som en side i en lokal mappe. Du kontrollerer den i nettleseren først, og kan oppdatere eller fjerne den senere.",
            ),
            Self::Site => l.text(
                "Notes you choose as a small website in a local folder.",
                "Notater du velger, som et lite nettsted i en lokal mappe.",
            ),
        }
    }
}

/// The row that makes the three export dialogs one window. A kind that
/// needs another dialog swaps this one for it; `in_place` changes the file
/// format without leaving. `first` is the kind the dialog opened with, which
/// gets the keyboard.
pub(super) fn export_kinds(
    current: ExportKind,
    first: (ExportKind, &FocusHandle),
    language: Language,
    workspace: &WeakEntity<Workspace>,
    busy: bool,
    in_place: Option<SetFormat>,
    cx: &App,
) -> Div {
    let ui = Metrics::get(cx);
    let note = workspace
        .upgrade()
        .is_some_and(|workspace| workspace.read(cx).has_note_to_export(cx));
    let mut row = h_flex().flex_wrap().gap_1();
    for (index, kind) in ExportKind::ALL.into_iter().enumerate() {
        // PDF pages are laid out by the system's own printing.
        if kind == ExportKind::Pdf && !cfg!(target_os = "macos") {
            continue;
        }
        let available = kind == current || kind == ExportKind::Site || note;
        let workspace = workspace.clone();
        let in_place = in_place.clone();
        row = row.child(
            ui.choice(
                Button::new(("export-kind", index))
                    .ghost()
                    .small()
                    .label(kind.label(language)),
                kind == current,
                cx,
            )
            .when(kind == first.0, |button| button.track_focus(first.1))
            .disabled(busy || !available)
            .when(!available, |button| {
                button.tooltip(language.text("Open a note first", "Åpne et notat først"))
            })
            .on_click(move |event, window, cx| {
                if kind == current {
                    // Return goes on with what is chosen, as from the heading.
                    if matches!(event, ClickEvent::Keyboard(key) if key.button == KeyboardButton::Enter)
                    {
                        let confirm = gpui_kit::base::actions::Confirm { secondary: false };
                        window.dispatch_action(Box::new(confirm), cx);
                    }
                    return;
                }
                if let (Some(format), Some(set)) = (kind.format(), &in_place) {
                    set(format, window, cx);
                    return;
                }
                window.close_dialog(cx);
                let workspace = workspace.clone();
                window.defer(cx, move |window, cx| {
                    let _ = workspace.update(cx, |ws, cx| ws.open_export(kind, window, cx));
                });
            }),
        );
    }
    v_flex().w_full().gap_1p5().child(row).child(
        div()
            .text_label()
            .text_color(cx.theme().muted_foreground)
            .child(current.detail(language)),
    )
}

impl Workspace {
    fn has_note_to_export(&self, cx: &App) -> bool {
        self.active_doc()
            .is_some_and(|doc| crate::folder::home::is_note(&doc.read(cx).path))
    }

    /// The Export window, on the kind the reader asked for.
    pub(super) fn open_export(
        &mut self,
        kind: ExportKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match kind.format() {
            Some(format) => self.export_note(format, window, cx),
            None if kind == ExportKind::Page => self.publish_note(window, cx),
            None => self.open_site_export(window, cx),
        }
    }

    /// Export from a menu: PDF where the system can make one.
    pub(super) fn export_from_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let kind = if cfg!(target_os = "macos") {
            ExportKind::Pdf
        } else {
            ExportKind::Html
        };
        self.open_export(kind, window, cx);
    }

    pub(super) fn export_note(
        &mut self,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if format == Format::Pdf && !cfg!(target_os = "macos") {
            self.note_problem(ExportError::Unsupported.message(self.settings.language), cx);
            return;
        }
        let Some(doc) = self
            .active_doc()
            .filter(|_| self.has_note_to_export(cx))
            .cloned()
        else {
            self.note_status(
                self.tr("Open a Markdown note first", "Åpne et Markdown-notat først"),
                cx,
            );
            return;
        };
        let doc = doc.read(cx);
        let source = doc.path.clone();
        let text = doc.editor.read(cx).value().to_string();
        let root = doc.vault_root.clone();
        let files = self.vault.read(cx).attachment_path_snapshot();
        let language = self.settings.language;
        let note_style = doc.resolved_style.clone();
        let name = source
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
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
        let workspace = cx.weak_entity();
        let options = Rc::new(RefCell::new(Options {
            format,
            ..Default::default()
        }));
        let error = Rc::new(RefCell::new(None::<SharedString>));
        let margin = cx.new(|cx| InputState::new(window, cx).default_value("20"));
        let confirm: DialogConfirm = Rc::new({
            let (view, options, margin, error) =
                (view.clone(), options.clone(), margin.clone(), error.clone());
            move |_, window, cx| {
                let value = margin
                    .read(cx)
                    .value()
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok();
                let chosen = *options.borrow();
                let opts = Options {
                    // A page on a screen has no margins to get wrong.
                    margin_mm: if chosen.format == Format::Html {
                        Options::default().margin_mm
                    } else {
                        value.unwrap_or(f64::NAN)
                    },
                    ..chosen
                };
                if !opts.valid() {
                    *error.borrow_mut() = crate::dialogs::refused(
                        language
                            .text(
                                "Enter a margin between 5 and 50 mm.",
                                "Skriv inn en marg mellom 5 og 50 mm.",
                            )
                            .into(),
                        cx,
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
                window.defer(cx, move |window, cx| {
                    view.update(cx, |this, cx| {
                        this.save_export_snapshot(
                            source, text, root, files, style, opts, window, cx,
                        );
                    });
                });
                true
            }
        });
        self.refocus(window, cx);
        let opened_with = ExportKind::of(format);
        let first = cx.focus_handle();
        let keyboard = first.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let ui = Metrics::get(cx);
            let margin_label = language.text("Margins (mm, 5–50)", "Marger (mm, 5–50)");
            let row = || {
                h_flex()
                    .w_full()
                    .min_h(ui.row)
                    .gap(ui.gap)
                    .flex_wrap()
                    .items_center()
                    .justify_between()
            };
            let state = *options.borrow();
            let format = state.format;
            let show_details = expanded.get();
            let details_label = language.text("What is exported", "Hva som eksporteres");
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
            let set_format: SetFormat = Rc::new({
                let (options, error) = (options.clone(), error.clone());
                move |format, window, _| {
                    options.borrow_mut().format = format;
                    *error.borrow_mut() = None;
                    window.refresh();
                }
            });
            let view = view.clone();
            dialog
                .named_dialog(
                    language.text("Export", "Eksporter"),
                    DialogSize::Medium,
                    language,
                    cx,
                )
                .child(
                    v_flex()
                        .gap(ui.inset)
                        .text_label()
                        .child(export_kinds(
                            ExportKind::of(format),
                            (opened_with, &first),
                            language,
                            &workspace,
                            false,
                            Some(set_format),
                            cx,
                        ))
                        .child(
                            v_flex()
                                .w_full()
                                .child(
                                    row()
                                        .child(ui.section(language.text("Note", "Notat"), cx))
                                        .child(div().min_w_0().truncate().child(name.clone())),
                                )
                                .when(format != Format::Html, |col| {
                                    col.child(
                                        row()
                                            .child(ui.section(
                                                language.text("Paper size", "Papirstørrelse"),
                                                cx,
                                            ))
                                            .child(paper),
                                    )
                                    .child(
                                        row().child(ui.section(margin_label, cx)).child(
                                            Input::new(&margin)
                                                .small()
                                                .aria_label(margin_label)
                                                .w(px(100.)),
                                        ),
                                    )
                                })
                                .when(format != Format::Docx, |col| {
                                    col.child(
                                        row()
                                            .child(ui.section(
                                                language.text("Appearance", "Utseende"),
                                                cx,
                                            ))
                                            .child(theme),
                                    )
                                }),
                        )
                        .when(!summary.borrow().is_empty(), |col| {
                            col.child(LiveRegion::new("export-summary", summary.borrow().clone()))
                        })
                        .child(
                            h_flex().child(
                                h_flex()
                                    .id("export-details")
                                    .named_fold(details_label, show_details, cx)
                                    .min_h(ui.row)
                                    .gap_1()
                                    .rounded(cx.theme().radius)
                                    .cursor_pointer()
                                    .text_size(ui.label)
                                    .text_color(colors.muted_foreground)
                                    .hover(move |style| style.text_color(colors.foreground))
                                    .child(
                                        Icon::new(if show_details {
                                            assets::IconName::ChevronDown
                                        } else {
                                            assets::IconName::ChevronRight
                                        })
                                        .with_size(ui.icon),
                                    )
                                    .child(details_label)
                                    .on_click({
                                        let expanded = expanded.clone();
                                        move |_, window, _| {
                                            expanded.set(!expanded.get());
                                            window.refresh();
                                        }
                                    }),
                            ),
                        )
                        .when(show_details, |col| {
                            col.child(
                                v_flex()
                                    .gap_1()
                                    .text_color(colors.muted_foreground)
                                    .child(language.text(
                                        "Only this note is exported, including unsaved edits. Choose a new filename.",
                                        "Bare dette notatet eksporteres, også ulagrede endringer. Velg et nytt filnavn.",
                                    ))
                                    .child(language.text(
                                        "Local images, math and Mermaid become pictures. Unavailable content appears as a placeholder or source text.",
                                        "Lokale bilder, matematikk og Mermaid blir bilder. Utilgjengelig innhold vises som plassholder eller kildetekst.",
                                    )),
                            )
                        })
                        .when_some(error.borrow().clone(), |col, error| {
                            col.child(crate::dialogs::refusal("export-error", error, cx))
                        }),
                )
                .footer(dialog_footer(
                    language.text("Cancel", "Avbryt"),
                    (
                        "export-choose",
                        language.text("Choose destination…", "Velg plassering…"),
                    ),
                    confirm.clone(),
                ))
                .on_ok({
                    let confirm = confirm.clone();
                    move |event, window, cx| confirm(event, window, cx)
                })
                .on_close(move |_, window, cx| {
                    view.update(cx, |this, cx| this.refocus(window, cx));
                })
        });
        window.defer(cx, move |window, cx| keyboard.focus(window, cx));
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
            let Some(destination) = crate::file_dialog::chosen(receiver, window).await else {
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
            let exported = destination.clone();
            let result = match result {
                Ok(bytes) => {
                    window
                        .background_executor()
                        .spawn(async move { crate::export::save(&destination, &bytes) })
                        .await
                }
                Err(error) => Err(error),
            };
            let _ = view.update(window, |this, cx| match result {
                Ok(()) => this.note_action(
                    language.text("Note exported", "Notatet er eksportert"),
                    language.text("Show", "Vis"),
                    move |_, _, cx| cx.reveal_path(crate::native_path::desktop(&exported)),
                    cx,
                ),
                Err(error) => this.note_problem(error.message(language), cx),
            });
        })
        .detach();
    }
}
