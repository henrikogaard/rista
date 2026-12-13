//! Review downloaded clips as plain Markdown. Nothing from the page is
//! rendered as HTML, fetched, or used as a vault or folder preference.
use super::*;
use crate::web_clip::{self, Clip};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Textarea, TextareaState};
use std::sync::Arc;

impl Workspace {
    pub(super) fn open_web_clip(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |view, window| {
            let result = smol::unblock(move || Clip::read(&path)).await;
            let _ = window.update(|window, cx| {
                view.update(cx, |this, cx| match result {
                    Ok(clip) => this.review_web_clip(clip, window, cx),
                    Err(error) => {
                        this.note_status(error.message(this.settings.language).to_owned(), cx)
                    }
                })
            });
        })
        .detach();
    }

    fn review_web_clip(&self, clip: Clip, window: &mut Window, cx: &mut Context<Self>) {
        let language = self.settings.language;
        let vault = self.vault.read(cx).root.clone().unwrap_or_default();
        let workspace = cx.weak_entity();
        let form = cx.new(|cx| {
            let mut field =
                |text: String| cx.new(|cx| InputState::new(window, cx).default_value(text));
            ClipForm {
                workspace,
                language,
                title: field(clip.title.clone()),
                source: field(clip.source.clone()),
                date: field(clip.created.format(web_clip::DATE_FORMAT).to_string()),
                vault: field(vault.to_string_lossy().into_owned()),
                folder: field(crate::inbox::INBOX_DIR.into()),
                body: cx
                    .new(|cx| TextareaState::new(window, cx).default_value(clip.markdown.clone())),
                thumbnails: clip
                    .images
                    .iter()
                    .map(|i| {
                        i.png
                            .as_ref()
                            .map(|png| Arc::new(Image::from_bytes(ImageFormat::Png, png.clone())))
                    })
                    .collect(),
                clip,
                error: None,
            }
        });
        let focus = form.read(cx).title.clone();
        window.open_dialog(cx, move |dialog, window, _| {
            let form = form.clone();
            dialog
                .title(language.text("Review web clip", "Se gjennom nettutklipp"))
                .w(px(620.).min(window.viewport_size().width - px(24.)))
                .overlay_closable(false)
                .child(form.clone())
                .on_ok(|_, _, _| false)
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("clip-cancel")
                                .label(language.text("Cancel", "Avbryt"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("clip-save")
                                .primary()
                                .label(language.text("Save clip", "Lagre utklipp"))
                                .on_click(move |_, window, cx| {
                                    form.update(cx, |this, cx| this.save(window, cx))
                                }),
                        ),
                )
        });
        window.defer(cx, move |window, cx| {
            focus.update(cx, |input, cx| input.focus(window, cx))
        });
    }
}

struct ClipForm {
    workspace: WeakEntity<Workspace>,
    language: Language,
    title: Entity<InputState>,
    source: Entity<InputState>,
    date: Entity<InputState>,
    vault: Entity<InputState>,
    folder: Entity<InputState>,
    body: Entity<TextareaState>,
    thumbnails: Vec<Option<Arc<Image>>>,
    clip: Clip,
    error: Option<String>,
}

impl ClipForm {
    fn choose_vault(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.language.text("Choose vault", "Velg hvelv").into()),
        });
        cx.spawn_in(window, async move |view, window| {
            if let Ok(Ok(Some(paths))) = paths.await {
                if let Some(root) = paths.first() {
                    let _ = window.update(|window, cx| {
                        view.update(cx, |this, cx| {
                            this.vault.update(cx, |field, cx| {
                                field.set_value(root.to_string_lossy().into_owned(), window, cx)
                            });
                            cx.notify();
                        })
                    });
                }
            }
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = PathBuf::from(self.vault.read(cx).value().as_ref());
        self.clip.title = self.title.read(cx).value().to_string();
        self.clip.source = self.source.read(cx).value().to_string();
        self.clip.markdown = self.body.read(cx).value().to_string();
        let result = web_clip::parse_date(&self.date.read(cx).value()).and_then(|date| {
            self.clip.created = date;
            self.clip.save(&root, self.folder.read(cx).value().trim())
        });
        match result {
            Err(error) => {
                self.error = Some(error.message(self.language).to_owned());
                cx.notify();
            }
            Ok(path) => {
                window.close_dialog(cx);
                let _ = self.workspace.update(cx, |workspace, cx| {
                    workspace.cli_refresh_vault(&root, cx);
                    workspace.note_status(
                        format!(
                            "{} {}",
                            self.language.text("Saved", "Lagret"),
                            path.display()
                        ),
                        cx,
                    );
                });
            }
        }
    }
}

impl Render for ClipForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.language;
        let muted = cx.theme().muted_foreground;
        let label = |name: &'static str| div().text_xs().text_color(muted).child(name);
        let field = |name: &'static str, input: &Entity<InputState>| {
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(label(name))
                .child(Input::new(input).small().aria_label(name))
        };
        let md = "Markdown";
        let mut content = v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(field(lang.text("Title", "Tittel"), &self.title))
                    .child(
                        div()
                            .w(px(178.))
                            .child(field(lang.text("Captured", "Tidspunkt"), &self.date)),
                    ),
            )
            .child(field(lang.text("Source URL", "Nettadresse"), &self.source))
            .child(
                v_flex()
                    .gap_1()
                    .child(label(md))
                    .child(Textarea::new(&self.body).aria_label(md).h(px(124.))),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_end()
                    .child(field(lang.text("Vault", "Hvelv"), &self.vault))
                    .child(
                        Button::new("clip-browse")
                            .small()
                            .label(lang.text("Choose…", "Velg…"))
                            .on_click(cx.listener(Self::choose_vault)),
                    )
                    .child(div().w(px(170.)).child(field(
                        lang.text("Folder · blank for root", "Mappe · tomt for roten"),
                        &self.folder,
                    ))),
            );
        if !self.clip.images.is_empty() {
            content = content.child(label(lang.text(
                "Save local images · others keep their link or description",
                "Lagre bilder lokalt · andre beholder lenken eller beskrivelsen",
            )));
        }
        for (index, image) in self.clip.images.iter().enumerate() {
            let name = format!("{} · {}", index + 1, image.alt);
            let row = h_flex().gap_2().text_xs().w_full();
            let row = if let Some(preview) = &self.thumbnails[index] {
                row.child(
                    img(preview.clone())
                        .size(px(36.))
                        .object_fit(ObjectFit::Contain),
                )
                .child(
                    Checkbox::new(("clip-image", index))
                        .checked(image.include)
                        .accessibility_label(name.clone())
                        .label(name)
                        .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                            this.clip.images[index].include = *checked;
                            cx.notify();
                        })),
                )
            } else {
                let notice = format!("{} · {name}", lang.text("Unavailable", "Utilgjengelig"));
                row.text_color(muted).child(
                    div()
                        .id(("clip-missing", index))
                        .role(gpui::Role::Label)
                        .aria_label(notice.clone())
                        .child(notice),
                )
            };
            content = content.child(row);
            if !image.include {
                if let Some(url) = &image.url {
                    content = content.child(
                        div()
                            .id(("clip-link", index))
                            .role(gpui::Role::Label)
                            .aria_label(url.clone())
                            .text_xs()
                            .text_color(muted)
                            .truncate()
                            .child(url.clone()),
                    );
                }
            }
        }
        if self.clip.omitted > 0 {
            content = content.child(div().text_xs().child(format!(
                "{} {}",
                self.clip.omitted,
                lang.text(
                    "additional images left as links or text",
                    "ekstra bilder beholdt som lenker eller tekst"
                )
            )));
        }
        let max_height = (window.viewport_size().height - px(210.)).clamp(px(100.), px(530.));
        v_flex()
            .w_full()
            .gap_1()
            // Multiline inputs normally indent on Tab and insert a line on
            // secondary Enter. Keep the same form navigation in every field.
            .capture_action::<input::IndentInline>(|_, window, cx| {
                cx.stop_propagation();
                window.focus_next(cx);
            })
            .capture_action::<input::OutdentInline>(|_, window, cx| {
                cx.stop_propagation();
                window.focus_prev(cx);
            })
            .capture_action::<input::Enter>(cx.listener(
                |this, event: &input::Enter, window, cx| {
                    if event.secondary {
                        cx.stop_propagation();
                        this.save(window, cx);
                    }
                },
            ))
            .child(ScrollableElement::overflow_y_scrollbar(
                content.max_h(max_height),
            ))
            .when_some(self.error.clone(), |form, error| {
                form.child(
                    div()
                        .id("clip-error")
                        .role(gpui::Role::Alert)
                        .aria_label(error.clone())
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            })
            .child(label(if cfg!(target_os = "macos") {
                lang.text(
                    "⌘↩ to save · Esc to cancel",
                    "⌘↩ for å lagre · Esc for å avbryte",
                )
            } else {
                lang.text(
                    "Ctrl+Enter to save · Esc to cancel",
                    "Ctrl+Enter for å lagre · Esc for å avbryte",
                )
            }))
    }
}
