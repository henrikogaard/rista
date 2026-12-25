//! Review downloaded clips as plain Markdown. Nothing from the page is
//! rendered as HTML, fetched, or used as a vault or folder preference.
use super::*;
use crate::dialogs::{from_home_path, home_path};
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
                        this.note_problem(error.message(this.settings.language).to_owned(), cx)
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
                vault: field(home_path(&vault)),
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
        window.open_dialog(cx, move |dialog, _, cx| {
            let form = form.clone();
            dialog
                .named_dialog(
                    language.text("Review web clip", "Se gjennom nettutklipp"),
                    DialogSize::Medium,
                    language,
                    cx,
                )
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
            if let Some(paths) = crate::file_dialog::chosen(paths, window).await {
                if let Some(root) = paths.first() {
                    let _ = window.update(|window, cx| {
                        view.update(cx, |this, cx| {
                            this.vault.update(cx, |field, cx| {
                                field.set_value(home_path(root), window, cx)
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
        let root = from_home_path(&self.vault.read(cx).value());
        self.clip.title = self.title.read(cx).value().to_string();
        self.clip.source = self.source.read(cx).value().to_string();
        self.clip.markdown = self.body.read(cx).value().to_string();
        let result = web_clip::parse_date(&self.date.read(cx).value()).and_then(|date| {
            self.clip.created = date;
            self.clip.save(&root, self.folder.read(cx).value().trim())
        });
        match result {
            Err(error) => {
                self.error = crate::dialogs::refused(error.message(self.language).to_owned(), cx);
                cx.notify();
            }
            Ok(path) => {
                window.close_dialog(cx);
                let _ = self.workspace.update(cx, |workspace, cx| {
                    workspace.cli_refresh_vault(&root, cx);
                    let shown = crate::dialogs::shown_path(&path, Some(&root));
                    workspace.note_action(
                        format!("{} {shown}", self.language.text("Saved", "Lagret")),
                        self.language.text("Open", "Åpne"),
                        move |workspace, window, cx| {
                            workspace.open_document(path.clone(), window, cx)
                        },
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
        let field = |name: &'static str, input: &Entity<InputState>| {
            field(name, Input::new(input).aria_label(name), cx)
                .flex_1()
                .min_w_0()
        };
        let text = lang.text("Text", "Tekst");
        let mut content = v_flex()
            .w_full()
            .gap_4()
            .child(field(lang.text("Title", "Tittel"), &self.title))
            .child(
                h_flex()
                    .gap_3()
                    .child(field(lang.text("From", "Fra"), &self.source))
                    .child(
                        div()
                            .w(px(178.))
                            .flex_none()
                            .child(field(lang.text("Saved on", "Hentet"), &self.date)),
                    ),
            )
            .child(crate::dialogs::field(
                text,
                Textarea::new(&self.body).aria_label(text).h(px(160.)),
                cx,
            ))
            .child(
                h_flex()
                    .gap_3()
                    .items_end()
                    .child(field(
                        lang.text("Save in vault", "Lagre i hvelvet"),
                        &self.vault,
                    ))
                    .child(
                        Button::new("clip-browse")
                            .label(lang.text("Choose…", "Velg…"))
                            .on_click(cx.listener(Self::choose_vault)),
                    )
                    .child(
                        div()
                            .w(px(150.))
                            .flex_none()
                            .child(field(lang.text("Folder", "Mappe"), &self.folder)),
                    ),
            );
        if !self.clip.images.is_empty() {
            content = content.child(hint(
                lang.text(
                    "Images to save with the note. The rest keep their link.",
                    "Bilder som lagres med notatet. Resten beholder lenken.",
                ),
                cx,
            ));
        }
        for (index, image) in self.clip.images.iter().enumerate() {
            let name = format!("{} · {}", index + 1, image.alt);
            let row = h_flex().gap_2().text_label().w_full();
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
                        .aria_value(notice.clone())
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
                            .aria_value(url.clone())
                            .text_label()
                            .text_color(muted)
                            .truncate()
                            .child(url.clone()),
                    );
                }
            }
        }
        if self.clip.omitted > 0 {
            content = content.child(hint(
                match (lang, self.clip.omitted) {
                    (Language::English, 1) => "1 image stays a link.".to_owned(),
                    (Language::English, n) => format!("{n} images stay links."),
                    (Language::Norwegian, 1) => "1 bilde beholdes som lenke.".to_owned(),
                    (Language::Norwegian, n) => format!("{n} bilder beholdes som lenker."),
                },
                cx,
            ));
        }
        let max_height = (window.viewport_size().height - px(210.)).clamp(px(100.), px(530.));
        v_flex()
            .w_full()
            .gap_3()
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
                form.child(crate::dialogs::refusal("clip-error", error, cx))
            })
            .child(hint(
                lang.text("⌘↩ saves the clip.", "⌘↩ lagrer utklippet.")
                    .replace(
                        '⌘',
                        if cfg!(target_os = "macos") {
                            "⌘"
                        } else {
                            "Ctrl+"
                        },
                    ),
                cx,
            ))
    }
}
