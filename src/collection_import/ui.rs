use super::{preview, Language, Path, Plan, Status};
use crate::dialogs::{from_home_path, hint, home_path, DialogExt, DialogSize};
use gpui_kit::base::StyledExt as _;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputState},
        v_flex, ActiveTheme, Disableable, WindowExt,
    },
    prelude::FluentBuilder,
    *,
};
use std::sync::Arc;

const PAGE: usize = 8;

pub(crate) fn open(lang: Language, root: Option<&Path>, window: &mut Window, cx: &mut App) {
    let default = root
        .map(|path| home_path(&path.join(lang.text("Imported notes", "Importerte notater"))))
        .unwrap_or_default();
    let source = cx.new(|cx| InputState::new(window, cx));
    let destination = cx.new(|cx| InputState::new(window, cx).default_value(default));
    let view = cx.new(|cx| ImportView {
        lang,
        _paths: [&source, &destination].map(|field| cx.observe(field, |_, _, cx| cx.notify())),
        source: source.clone(),
        destination,
        stage: Stage::Choose,
        page: 0,
        message: None,
    });
    window.open_dialog(cx, move |dialog, _, cx| {
        let submit = view.clone();
        let cancel = view.clone();
        dialog
            .locked_dialog(
                lang.text("Import notes", "Importer notater"),
                DialogSize::Medium,
                cx,
            )
            .overlay_closable(false)
            .child(view.clone())
            .on_ok(move |_, window, cx| {
                // Return in a path field can only preview, never authorize writes.
                submit.update(cx, |this, cx| this.preview(window, cx));
                false
            })
            .on_cancel(move |_, _, cx| !matches!(cancel.read(cx).stage, Stage::Writing))
    });
    window.defer(cx, move |window, cx| {
        source.update(cx, |s, cx| s.focus(window, cx))
    });
}

enum Stage {
    Choose,
    Scanning,
    Review(Arc<Plan>),
    Writing,
    Done(Arc<Plan>),
}

struct ImportView {
    lang: Language,
    source: Entity<InputState>,
    destination: Entity<InputState>,
    _paths: [Subscription; 2],
    stage: Stage,
    page: usize,
    message: Option<String>,
}

impl ImportView {
    fn preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Choose) {
            return;
        }
        let source = from_home_path(&self.source.read(cx).value());
        let destination = from_home_path(&self.destination.read(cx).value());
        let lang = self.lang;
        // The field is away until the folder is read, and the dialog takes the
        // keyboard from it.
        let field = [&self.source, &self.destination]
            .into_iter()
            .find(|field| field.focus_handle(cx).is_focused(window))
            .cloned();
        self.stage = Stage::Scanning;
        self.message = None;
        self.page = 0;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = smol::unblock(move || preview(&source, &destination, lang)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(plan) => this.stage = Stage::Review(Arc::new(plan)),
                    Err(message) => {
                        this.stage = Stage::Choose;
                        this.message = Some(message);
                        if let Some(field) = field {
                            field.update(cx, |field, cx| field.focus(window, cx));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        let Stage::Review(plan) = &self.stage else {
            return;
        };
        if !plan.can_apply() || plan.new_count() == 0 {
            return;
        }
        let plan = plan.clone();
        self.stage = Stage::Writing;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (result, plan) = smol::unblock(move || (plan.apply(), plan)).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(_) => this.stage = Stage::Done(plan),
                    Err(message) => {
                        this.stage = Stage::Choose;
                        this.message = Some(message);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn field(
        &self,
        field: &Entity<InputState>,
        label: &'static str,
        browse: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let field = field.clone();
        crate::dialogs::field(
            label,
            h_flex()
                .w_full()
                .gap_2()
                .child(Input::new(&field).aria_label(label).flex_1().min_w_0())
                .child(
                    Button::new(browse)
                        .label(self.lang.text("Choose…", "Velg…"))
                        .accessibility_label(browse)
                        .on_click(cx.listener(move |_, _, window, cx| {
                            let field = field.clone();
                            let receiver = cx.prompt_for_paths(PathPromptOptions {
                                files: false,
                                directories: true,
                                multiple: false,
                                prompt: Some(browse.into()),
                            });
                            cx.spawn_in(window, async move |view, window| {
                                let paths = crate::file_dialog::chosen(receiver, window).await;
                                if let Some(paths) = paths {
                                    if let Some(path) = paths.first() {
                                        let _ = window.update(|window, cx| {
                                            view.update(cx, |_, cx| {
                                                field.update(cx, |s, cx| {
                                                    s.set_value(home_path(path), window, cx);
                                                    s.focus(window, cx);
                                                })
                                            })
                                        });
                                    }
                                }
                            })
                            .detach();
                        })),
                ),
            cx,
        )
    }

    fn form(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.lang;
        let apps = [
            (
                "Notion",
                l.text(
                    "Export as Markdown & CSV, then unzip. Databases stay CSV files.",
                    "Eksporter som Markdown og CSV, og pakk ut. Databaser forblir CSV-filer.",
                ),
            ),
            (
                "Bear",
                l.text(
                    "Export as Markdown with tags and attachments.",
                    "Eksporter som Markdown med emneknagger og vedlegg.",
                ),
            ),
            (
                "Apple Notes",
                l.text(
                    "Export as Markdown on macOS 26 or later.",
                    "Eksporter som Markdown på macOS 26 eller nyere.",
                ),
            ),
        ];
        v_flex()
            .w_full()
            .gap_4()
            .child(v_flex().w_full().gap_1p5().children(apps.map(|(app, how)| {
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_3()
                    .child(div().w(px(84.)).flex_none().font_medium().child(app))
                    .child(hint(how, cx).flex_1().min_w_0())
            })))
            .child(self.field(
                &self.source,
                l.text("Exported notes", "Eksporterte notater"),
                l.text("Choose export folder", "Velg eksportmappe"),
                cx,
            ))
            .child(self.field(
                &self.destination,
                l.text("Import into", "Importer til"),
                l.text("Choose destination folder", "Velg målmappe"),
                cx,
            ))
            .child(hint(
                l.text(
                    "Preview shows what would happen. Nothing is written yet.",
                    "Forhåndsvisningen viser hva som ville skje. Ingenting skrives ennå.",
                ),
                cx,
            ))
    }

    fn report(&self, plan: &Plan, done: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.lang;
        let notes = plan.files.iter().filter(|f| f.note).count();
        let conflicts = plan
            .files
            .iter()
            .filter(|f| f.status == Status::Conflict)
            .count();
        let total = plan.warnings.len() + plan.files.len();
        let start = self.page * PAGE;
        let end = (start + PAGE).min(total);
        let heading = if done {
            l.text("Import complete", "Import fullført")
        } else if conflicts > 0 {
            l.text(
                "Resolve conflicts or choose another folder. Nothing will be overwritten.",
                "Løs konfliktene eller velg en annen mappe. Ingenting overskrives.",
            )
        } else if notes == 0 {
            l.text(
                "No Markdown notes found. Choose an unpacked export.",
                "Fant ingen Markdown-notater. Velg en utpakket eksport.",
            )
        } else if plan.new_count() == 0 {
            l.text(
                "All files are already present.",
                "Alle filene finnes allerede.",
            )
        } else {
            l.text(
                "Preview · Identical files will be skipped.",
                "Forhåndsvisning · Identiske filer hoppes over.",
            )
        };
        let rows = (start..end)
            .map(|i| {
                let (warning, row) = if let Some(warning) = plan.warnings.get(i) {
                    (true, warning.clone())
                } else {
                    let entry = &plan.files[i - plan.warnings.len()];
                    let action = match entry.status {
                        Status::New if done => l.text("Written", "Skrevet"),
                        Status::New => l.text("New", "Ny"),
                        Status::Identical => l.text("Identical", "Identisk"),
                        Status::Conflict => l.text("Conflict", "Konflikt"),
                    };
                    (
                        entry.status == Status::Conflict,
                        format!("{action} · {}", entry.path.display()),
                    )
                };
                div()
                    .flex_none()
                    .when(warning, |row| row.text_color(cx.theme().danger))
                    .child(row)
            })
            .collect::<Vec<_>>();
        let counts = [
            (l.text("Notes", "Notater"), notes),
            (l.text("Attachments", "Vedlegg"), plan.files.len() - notes),
            (
                if done {
                    l.text("Written", "Skrevet")
                } else {
                    l.text("New", "Nye")
                },
                plan.new_count(),
            ),
            (l.text("Conflicts", "Konflikter"), conflicts),
            (l.text("Warnings", "Varsler"), plan.warnings.len()),
        ];
        v_flex()
            .w_full()
            .gap_3()
            .child(div().font_medium().child(heading))
            .child(hint(
                format!(
                    "{} → {}",
                    home_path(&plan.source),
                    home_path(&plan.destination)
                ),
                cx,
            ))
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_4()
                    .children(counts.map(|(name, count)| {
                        h_flex()
                            .gap_1()
                            .child(div().font_semibold().child(count.to_string()))
                            .child(hint(name, cx))
                    })),
            )
            .child(
                v_flex()
                    .bg(cx.theme().muted)
                    .p_3()
                    .rounded(cx.theme().radius)
                    .gap_1()
                    .children(rows),
            )
            .when(total > PAGE, |view| {
                view.child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("previous")
                                .label(l.text("Previous", "Forrige"))
                                .disabled(start == 0)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.page = this.page.saturating_sub(1);
                                    cx.notify();
                                })),
                        )
                        .child(format!("{}–{end} / {total}", start + 1))
                        .child(
                            Button::new("next")
                                .label(l.text("Next", "Neste"))
                                .disabled(end == total)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if end < total {
                                        this.page += 1;
                                        cx.notify();
                                    }
                                })),
                        ),
                )
            })
    }
}

impl Render for ImportView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.lang;
        let mut actions = h_flex().justify_end().gap_2();
        if !matches!(self.stage, Stage::Writing) {
            let close = if matches!(self.stage, Stage::Done(_)) {
                l.text("Done", "Ferdig")
            } else {
                l.text("Cancel", "Avbryt")
            };
            actions = actions.child(
                Button::new("close-import")
                    .label(close)
                    .on_click(|_, w, cx| w.close_dialog(cx)),
            );
        }
        let body = match &self.stage {
            Stage::Choose => {
                actions = actions.child(
                    Button::new("preview-import")
                        .primary()
                        .label(l.text("Preview", "Forhåndsvis"))
                        .on_click(cx.listener(|this, _, window, cx| this.preview(window, cx))),
                );
                self.form(cx).into_any_element()
            }
            Stage::Scanning => div()
                .child(l.text("Reading export…", "Leser eksport…"))
                .into_any_element(),
            Stage::Writing => div()
                .child(l.text(
                    "Checking and writing files…",
                    "Kontrollerer og skriver filer…",
                ))
                .into_any_element(),
            Stage::Review(plan) => {
                actions = actions
                    .child(
                        Button::new("back-import")
                            .label(l.text("Back", "Tilbake"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.stage = Stage::Choose;
                                this.source.update(cx, |s, cx| s.focus(window, cx));
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("apply-import")
                            .primary()
                            .label(l.text("Import", "Importer"))
                            .disabled(!plan.can_apply() || plan.new_count() == 0)
                            .on_click(cx.listener(|this, _, _, cx| this.apply(cx))),
                    );
                self.report(plan, false, cx).into_any_element()
            }
            Stage::Done(plan) => self.report(plan, true, cx).into_any_element(),
        };
        v_flex()
            .id("collection-import")
            .role(Role::Dialog)
            .aria_label(l.text("Import notes", "Importer notater"))
            .w_full()
            .gap_3()
            .text_base()
            .child(body)
            .when_some(self.message.clone(), |v, message| {
                v.child(crate::dialogs::problem("import-problem", message, cx))
            })
            .child(actions)
    }
}
