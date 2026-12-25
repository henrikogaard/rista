//! Two steps: edit a proposed workflow, then review a frozen expansion.
//! Creating once never changes preferences. Saving a rule never creates a file.
use super::*;
use crate::accessibility::{searchable, select_name, values, Values};
use crate::dialogs::{facts, problem, refusal};
use crate::native_path::portable;
use crate::templater::{self, Diagnostic, Expanded};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};

type Picker = Entity<SelectState<Values>>;

fn picker(items: Vec<String>, index: usize, window: &mut Window, cx: &mut App) -> Picker {
    cx.new(|cx| {
        SelectState::new(values(items, cx), Some(IndexPath::new(index)), window, cx)
            .searchable(true)
    })
}

struct Form {
    workspace: WeakEntity<Workspace>,
    root: PathBuf,
    settings: Settings,
    scope: Picker,
    period: Option<Period>,
    folder: Entity<InputState>,
    name: Entity<InputState>,
    source: Picker,
    templates_empty: bool,
    show_examples: bool,
    selection: String,
    review: Option<Review>,
    error: Option<String>,
}

struct Review {
    rule: TemplateRule,
    path: PathBuf,
    expanded: Expanded,
    markdown: Entity<TextareaState>,
    malformed: bool,
    collision: bool,
}

impl Workspace {
    pub(super) fn show_template_workflows(
        &mut self,
        folder: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.vault.read(cx).root.clone() else {
            self.note_status(self.tr("Open a folder first", "Åpne en mappe først"), cx);
            return;
        };
        let initial = folder.map(|p| vault_rel(&root, &p)).unwrap_or_default();
        let lang = self.settings.language;
        let mut scopes = vec![(
            lang.text("New note in a folder", "Nytt notat i en mappe")
                .to_string(),
            TemplateRule::current(&self.settings, None, ""),
        )];
        for (period, label) in [
            (Period::Day, lang.text("Daily", "Daglig")),
            (Period::Week, lang.text("Weekly", "Ukentlig")),
            (Period::Month, lang.text("Monthly", "Månedlig")),
            (Period::Quarter, lang.text("Quarterly", "Kvartalsvis")),
            (Period::Year, lang.text("Yearly", "Årlig")),
        ] {
            scopes.push((
                label.to_string(),
                TemplateRule::current(&self.settings, Some(period), ""),
            ));
        }
        for folder in self
            .settings
            .folder_templates
            .keys()
            .filter(|key| !key.is_empty())
        {
            scopes.push((
                format!("{} · {folder}", lang.text("Folder", "Mappe")),
                TemplateRule::current(&self.settings, None, folder),
            ));
        }
        let index = scopes
            .iter()
            .position(|(_, rule)| rule.period.is_none() && rule.folder == initial)
            .unwrap_or(0);
        let scope = picker(
            scopes.iter().map(|(label, _)| label.clone()).collect(),
            index,
            window,
            cx,
        );
        let workspace = cx.entity().downgrade();
        let selection = match self.settings.view_mode {
            ViewMode::Live => self
                .active
                .and_then(|index| self.docs.get(index)?.live.as_ref())
                .and_then(|live| live.read(cx).selected_block_text(cx)),
            ViewMode::Source | ViewMode::Split => self
                .active_doc()
                .and_then(|doc| doc.read(cx).selected_text(cx))
                .map(|(s, _)| s),
            ViewMode::Preview => None,
        }
        .unwrap_or_default();
        let settings = self.settings.clone();
        let initial = TemplateRule::current(&settings, None, &initial);
        let name = cx.new(|cx| InputState::new(window, cx).default_value(initial.name.clone()));
        let focus = name.clone();
        let folder = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(lang.text("Vault root", "Roten av hvelvet"))
                .default_value(initial.folder.clone())
        });
        let (source, templates_empty) =
            Self::template_picker(&root, &settings, &initial, window, cx);
        let form = cx.new(|cx: &mut Context<Form>| {
            cx.subscribe_in(
                &scope,
                window,
                move |form, _, event: &SelectEvent<Values>, window, cx| {
                    if let SelectEvent::Confirm(Some(label)) = event {
                        if let Some((_, rule)) = scopes.iter().find(|(name, _)| name == label) {
                            form.load(rule, window, cx);
                        }
                    }
                },
            )
            .detach();
            Form {
                workspace,
                root,
                settings,
                scope,
                period: None,
                folder,
                name,
                source,
                templates_empty,
                show_examples: false,
                selection,
                review: None,
                error: None,
            }
        });
        window.open_dialog(cx, move |dialog, _, cx| {
            let submit = form.clone();
            dialog
                .named_dialog(
                    lang.text("Template workflows", "Maler og regler"),
                    DialogSize::Medium,
                    lang,
                    cx,
                )
                .child(form.clone())
                .on_ok(move |_, window, cx| {
                    submit.update(cx, |form, cx| form.preview(window, cx));
                    false
                })
        });
        window.defer(cx, move |window, cx| {
            focus.update(cx, |input, cx| input.focus(window, cx))
        });
    }

    fn template_picker(
        root: &Path,
        settings: &Settings,
        rule: &TemplateRule,
        window: &mut Window,
        cx: &mut App,
    ) -> (Picker, bool) {
        let mut choices = vec![settings
            .language
            .text("No template", "Ingen mal")
            .to_string()];
        if let Some(period) = rule.period {
            choices.push(default_label(settings.language, period));
        }
        let files = template_files(root, &settings.templates_dir);
        choices.extend(files.iter().map(|p| vault_rel(root, p)));
        let index = match rule.template.as_deref() {
            None => 1,
            Some("") => 0,
            Some(path) => choices.iter().position(|s| s == path).unwrap_or_else(|| {
                choices.push(path.to_owned());
                choices.len() - 1
            }),
        };
        (picker(choices, index, window, cx), files.is_empty())
    }
}

fn default_label(lang: Language, period: Period) -> String {
    format!(
        "{} · {}.md",
        lang.text("Default", "Standard"),
        period.name()
    )
}

impl Form {
    fn load(&mut self, rule: &TemplateRule, window: &mut Window, cx: &mut Context<Self>) {
        self.period = rule.period;
        self.error = None;
        self.folder.update(cx, |input, cx| {
            input.set_value(rule.folder.clone(), window, cx)
        });
        self.name.update(cx, |input, cx| {
            input.set_value(rule.name.clone(), window, cx)
        });
        (self.source, self.templates_empty) =
            Workspace::template_picker(&self.root, &self.settings, rule, window, cx);
        cx.notify();
    }

    fn preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.review.is_some() {
            return;
        }
        let template = self
            .source
            .read(cx)
            .selected_value()
            .cloned()
            .and_then(|label| {
                if label == self.settings.language.text("No template", "Ingen mal") {
                    Some(String::new())
                } else if self
                    .period
                    .is_some_and(|p| label == default_label(self.settings.language, p))
                {
                    None
                } else {
                    Some(label)
                }
            });
        let rule = TemplateRule {
            period: self.period,
            template,
            folder: portable(Path::new(self.folder.read(cx).value().trim())),
            name: self.name.read(cx).value().trim().to_owned(),
        };
        let now = chrono::Local::now().naive_local();
        let prepare = || {
            let path = rule
                .destination(&self.root, now.date())
                .ok_or(TemplateProblem::Destination)?;
            let file = rule.source(&self.root, &self.settings)?;
            TemplateJob::for_note(
                &self.root,
                path,
                file.as_deref(),
                now,
                rule.period.is_some(),
            )
        };
        let mut job = match prepare() {
            Ok(job) => job,
            Err(err) => {
                self.error = crate::dialogs::refused(err.message(self.settings.language), cx);
                cx.notify();
                return;
            }
        };
        job.selection.clone_from(&self.selection);
        let malformed = templater::diagnostics(&job.template).contains(&Diagnostic::Malformed);
        let prompts = templater::prompts(&job.template);
        let view = cx.entity().downgrade();
        let done: PromptsDone = Rc::new(RefCell::new(Some(Box::new(
            move |_, answers, window, cx| {
                let _ = view.update(cx, |form, cx| {
                    match job.expand(&form.root, &answers, None) {
                        Ok(expanded) => {
                            let markdown = cx.new(|cx| {
                                TextareaState::new(window, cx).default_value(expanded.text.clone())
                            });
                            let collision = job.path.symlink_metadata().is_ok();
                            form.review = Some(Review {
                                rule,
                                path: job.path,
                                expanded,
                                markdown: markdown.clone(),
                                malformed,
                                collision,
                            });
                            form.error = None;
                            window.on_next_frame(move |window, cx| {
                                markdown.update(cx, |input, cx| input.focus(window, cx))
                            });
                        }
                        Err(err) => {
                            form.error =
                                crate::dialogs::refused(err.message(form.settings.language), cx)
                        }
                    }
                    cx.notify();
                });
            },
        ))));
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |this, cx| {
                this.ask_prompts(prompts.into(), Vec::new(), done, window, cx)
            });
        });
    }

    fn confirm(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        let rule = &review.rule;
        let result = self.workspace.update(cx, |this, cx| {
            if this.vault.read(cx).root.as_ref() != Some(&self.root) {
                return Err(TemplateProblem::Stale);
            }
            if save {
                let latest = cx
                    .global::<crate::windows::WindowManager>()
                    .settings
                    .clone();
                let effective = latest.clone().for_vault(Some(&self.root));
                let current = |settings: &Settings| {
                    TemplateRule::current(settings, rule.period, &rule.folder)
                };
                if current(&effective) != current(&self.settings)
                    || effective.templates_dir != self.settings.templates_dir
                {
                    return Err(TemplateProblem::Stale);
                }
                let mut proposed = effective.clone();
                rule.apply(&mut proposed);
                let (saved, _) = crate::windows::merge_preferences(
                    &effective,
                    &proposed,
                    &latest,
                    Some(crate::scoped_preferences::Change::Edit(&self.root)),
                );
                crate::windows::save_preferences(saved, cx).map_err(|_| TemplateProblem::Save)?;
                window.close_dialog(cx);
                this.note_status(this.tr("Template rule saved", "Malregelen er lagret"), cx);
            } else {
                template_workflows::write(&self.root, &review.path, &review.expanded.text)?;
                window.close_dialog(cx);
                this.open_template_result(review.path.clone(), &review.expanded, window, cx);
            }
            Ok(())
        });
        if let Ok(Err(err)) = result {
            self.error = crate::dialogs::refused(err.message(self.settings.language), cx);
            cx.notify();
        }
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.settings.language;
        let mut content = v_flex().w_full().gap_4();
        let mut actions = h_flex().gap_2().justify_end().child(
            Button::new("cancel-templates")
                .label(lang.text("Cancel", "Avbryt"))
                .on_click(|_, window, cx| window.close_dialog(cx)),
        );
        if let Some(review) = &self.review {
            let rule = &review.rule;
            let current = TemplateRule::current(&self.settings, rule.period, &rule.folder);
            let label = |value: &TemplateRule| match value.template.as_deref() {
                Some("") => lang.text("No template", "Ingen mal").to_owned(),
                Some(path) => path.to_string(),
                None => value
                    .period
                    .map(|p| default_label(lang, p))
                    .unwrap_or_default(),
            };
            let summary = if current.template == rule.template {
                label(rule)
            } else {
                format!("{} → {}", label(&current), label(rule))
            };
            let help = if rule.period.is_some() {
                lang.text(
                    "Save rule sets the folder, format and template for this period in this vault. Existing notes stay unchanged.",
                    "Lagre regel angir mappe, format og mal for perioden i dette hvelvet. Eksisterende notater forblir uendret.",
                )
            } else {
                lang.text(
                    "Save rule applies this template to new notes in this exact folder in this vault. The sample title and selection are never saved in the rule.",
                    "Lagre regel gjelder nye notater i akkurat denne mappen i dette hvelvet. Eksempeltittelen og utvalget lagres ikke i regelen.",
                )
            };
            content = content
                .child(
                    div()
                        .font_semibold()
                        .child(vault_rel(&self.root, &review.path)),
                )
                .child(hint(summary, cx))
                .child(
                    Textarea::new(&review.markdown)
                        .aria_label(lang.text("Expanded Markdown", "Utvidet Markdown"))
                        .readonly(true)
                        .h(px(220.)),
                )
                .when(review.malformed, |col| {
                    col.child(lang.text(
                        "A malformed tag is kept as text.",
                        "En ugyldig variabel står igjen som tekst.",
                    ))
                })
                .when(review.expanded.unsupported > 0, |col| {
                    col.child(lang.text(
                        "Unsupported tags and scripts stay as written. Scripts never run.",
                        "Ukjente uttrykk og skript beholdes som tekst. Skript kjøres aldri.",
                    ))
                })
                .when(review.collision, |col| {
                    col.child(problem(
                        "template-collision",
                        TemplateProblem::Collision.message(lang),
                        cx,
                    ))
                })
                .child(hint(help, cx));
            actions = actions
                .child(
                    Button::new("edit-rule")
                        .label(lang.text("Back", "Tilbake"))
                        .on_click(cx.listener(|form, _, window, cx| {
                            form.review = None;
                            form.error = None;
                            form.name.update(cx, |input, cx| input.focus(window, cx));
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("save-rule")
                        .label(lang.text("Save rule", "Lagre regel"))
                        .on_click(
                            cx.listener(|form, _, window, cx| form.confirm(true, window, cx)),
                        ),
                )
                .child(
                    Button::new("create-once")
                        .label(lang.text("Create once", "Opprett én gang"))
                        .primary()
                        .disabled(review.collision)
                        .on_click(
                            cx.listener(|form, _, window, cx| form.confirm(false, window, cx)),
                        ),
                );
        } else {
            let kind = lang.text("For", "Gjelder");
            let template = lang.text("Template", "Mal");
            let folder = lang.text("Folder", "Mappe");
            let name = if self.period.is_some() {
                lang.text("File name", "Filnavn")
            } else {
                lang.text("Note name", "Notatnavn")
            };
            let template_dir = match self.settings.templates_dir.as_str() {
                "" | "." => lang.text("the vault root", "roten av hvelvet"),
                dir => dir,
            };
            let becomes = TemplateRule {
                period: self.period,
                template: None,
                folder: portable(Path::new(self.folder.read(cx).value().trim())),
                name: self.name.read(cx).value().trim().to_owned(),
            }
            .destination(&self.root, chrono::Local::now().date_naive())
            .map(|path| vault_rel(&self.root, &path));
            content = content
                .child(field(
                    kind,
                    searchable(
                        &self.scope,
                        Select::new(&self.scope)
                            .accessibility_label(select_name(kind, &self.scope, cx))
                            .w_full(),
                    ),
                    cx,
                ))
                .child(
                    field(
                        template,
                        searchable(
                            &self.source,
                            Select::new(&self.source)
                                .accessibility_label(select_name(template, &self.source, cx))
                                .w_full(),
                        ),
                        cx,
                    )
                    .when(self.templates_empty, |col| {
                        let help = lang.text(
                            "No templates yet. Save a note in {folder} to add one.",
                            "Ingen maler ennå. Lagre et notat i {folder} for å lage en.",
                        );
                        col.child(hint(help.replace("{folder}", template_dir), cx))
                    }),
                )
                .child(
                    h_flex()
                        .items_start()
                        .gap_3()
                        .child(
                            field(folder, Input::new(&self.folder).aria_label(folder), cx)
                                .flex_1()
                                .min_w_0(),
                        )
                        .child(
                            field(name, Input::new(&self.name).aria_label(name), cx)
                                .flex_1()
                                .min_w_0(),
                        ),
                )
                .child(match becomes {
                    Some(path) => hint(
                        format!(
                            "{} {path}",
                            lang.text("Today this makes", "I dag gir dette")
                        ),
                        cx,
                    ),
                    None => hint(
                        lang.text(
                            "Give it a name that works as a file name.",
                            "Gi det et navn som fungerer som filnavn.",
                        ),
                        cx,
                    ),
                })
                .child(
                    h_flex().child(
                        Button::new("template-examples")
                            .ghost()
                            .ml(px(-10.))
                            .icon(if self.show_examples {
                                assets::IconName::ChevronDown
                            } else {
                                assets::IconName::ChevronRight
                            })
                            .label(lang.text("Date and tag examples", "Eksempler på datoer og felter"))
                            .on_click(cx.listener(|form, _, _, cx| {
                                form.show_examples = !form.show_examples;
                                cx.notify();
                            })),
                    ),
                )
                .when(self.show_examples, |col| {
                    col.child(facts(
                        [
                            (
                                lang.text("Dates in a file name", "Datoer i filnavn"),
                                "YYYY-MM-DD\nGGGG-[W]WW\nYYYY-[Q]Q".to_owned(),
                            ),
                            (
                                lang.text("Fields in a template", "Felter i en mal"),
                                "{{title}}\n{{date:DD.MM.YYYY}}\n{{time:HH:mm}}\n{{cursor}}\n<% tp.file.selection() %>\n<% tp.file.include('[[Note]]') %>".to_owned(),
                            ),
                        ],
                        cx,
                    ))
                });
            actions = actions.child(
                Button::new("preview-rule")
                    .label(lang.text("Preview", "Forhåndsvis"))
                    .primary()
                    .on_click(cx.listener(|form, _, window, cx| form.preview(window, cx))),
            );
        }
        content
            .when_some(self.error.clone(), |col, error| {
                col.child(refusal("template-problem", error, cx))
            })
            .child(actions)
    }
}
