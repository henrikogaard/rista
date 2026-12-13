//! Preview and edit a detached draft. Only an explicit apply publishes it.
use super::*;
use crate::toolbar_layout::{Bar, Tool};
use crate::workspace_design::Density;
use crate::workspace_presets::setup::{self, Setup, Themes};
use crate::workspace_presets::{apply_preset_panels, Catalog, Kind, Preset};
use gpui_kit::component::input::{Textarea, TextareaState};

struct Picker {
    workspace: WeakEntity<Workspace>,
    root: PathBuf,
    language: Language,
    catalog: Catalog,
    selected: String,
    draft: Preset,
    name: Entity<InputState>,
    error: Option<&'static str>,
    include_themes: bool,
    review: Option<Review>,
}

struct Review {
    setup: Setup,
    json: String,
    contents: Entity<TextareaState>,
    copy_name: Option<Entity<InputState>>,
    missing: Vec<String>,
    use_themes: bool,
}

fn missing_themes(themes: &Themes, language: Language, cx: &App) -> Vec<String> {
    themes.missing(
        &cx.global::<theme::ThemeCatalog>().themes,
        &cx.text_system().all_font_names(),
        language,
    )
}

fn catalog_for(root: &Path, cx: &App) -> Catalog {
    cx.global::<crate::windows::WindowManager>()
        .settings
        .workspace_presets
        .get(root)
        .cloned()
        .unwrap_or_default()
}

impl Workspace {
    pub(super) fn show_presets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = self.settings.language;
        let Some(root) = self.vault.read(cx).root.clone() else {
            self.note_status(
                language.text(
                    "Open a vault to use workspace presets.",
                    "Åpne et hvelv for å bruke forhåndsvalg.",
                ),
                cx,
            );
            return;
        };
        let catalog = catalog_for(&root, cx);
        let selected = Kind::Writer.label(Language::English).to_owned();
        let name = cx.new(|cx| {
            InputState::new(window, cx).placeholder(
                language.text("Name for a copy or export", "Navn på kopi eller eksport"),
            )
        });
        let workspace = cx.weak_entity();
        let picker = cx.new(|_| Picker {
            workspace: workspace.clone(),
            root,
            language,
            draft: catalog.get(&selected).unwrap(),
            catalog,
            selected,
            name,
            error: None,
            include_themes: false,
            review: None,
        });
        window.open_dialog(cx, move |dialog, window, _| {
            let workspace = workspace.clone();
            dialog
                .named_dialog(
                    language.text("Workspace presets", "Forhåndsvalg for arbeidsområdet"),
                    language,
                )
                .w(px(630.).min(window.viewport_size().width - px(28.)))
                .child(picker.clone())
                .on_close(move |_, window, cx| {
                    let _ = workspace.update(cx, |this, cx| {
                        this.focus_active_pane_after_mount(window, cx)
                    });
                })
        });
    }

    fn project_preset(&mut self, preset: Preset, window: &mut Window, cx: &mut Context<Self>) {
        // Stay on the same document and group. The editor retains each view's
        // selection, undo history and scroll handles, even across mode changes.
        // Defer the individual session writes so the final panel update
        // publishes the catalog, toolbar and focused mode together.
        let restoring = self.restoring_session;
        self.restoring_session = true;
        if self.settings.view_mode != preset.mode {
            self.set_view_mode(preset.mode, window, cx);
        }
        self.apply_toolbar_layout(preset.toolbar, cx);
        apply_preset_panels(preset.panels, &mut self.settings);
        if let Some(themes) = preset.themes {
            let mut settings = self.settings.clone();
            themes.apply(&mut settings);
            self.apply_settings_inner(settings, window, cx, false);
        }
        self.restoring_session = restoring;
        self.apply_panel_layout(self.settings.panel_layout.clone(), cx);
    }
}

#[derive(Clone, Copy)]
enum Commit<'a> {
    Apply,
    Copy,
    Import(&'a Preset, &'a Entity<InputState>),
    Restore,
}

impl Picker {
    fn commit(&mut self, action: Commit<'_>, window: &mut Window, cx: &mut Context<Self>) {
        let l = self.language;
        let stale = l.text(
            "This vault changed. Reopen presets to see the latest layout.",
            "Hvelvet er endret. Åpne forhåndsvalgene på nytt.",
        );
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let fresh = catalog_for(&self.root, cx);
        if workspace.read(cx).vault.read(cx).root.as_ref() != Some(&self.root)
            || fresh != self.catalog
        {
            self.error = Some(stale);
            cx.notify();
            return;
        }
        let mut catalog = fresh;
        let preset = match action {
            Commit::Restore => {
                let Some(previous) = catalog.restore() else {
                    return;
                };
                previous
            }
            Commit::Apply | Commit::Copy | Commit::Import(..) => {
                let (draft, input) = match action {
                    Commit::Import(draft, input) => (draft, Some(input)),
                    Commit::Copy => (&self.draft, Some(&self.name)),
                    _ => (&self.draft, None),
                };
                let name = if let Some(input) = input {
                    let settings = &cx.global::<crate::windows::WindowManager>().settings;
                    let Some(name) = catalog.copy_name(&input.read(cx).value(), settings) else {
                        self.error = Some(l.text(
                            "Choose an unused name of 1–80 characters.",
                            "Velg et ledig navn på 1–80 tegn.",
                        ));
                        input.update(cx, |input, cx| input.focus(window, cx));
                        cx.notify();
                        return;
                    };
                    name
                } else {
                    self.selected.clone()
                };
                let mut next = draft.clone();
                if next
                    .themes
                    .as_ref()
                    .is_some_and(|t| !missing_themes(t, l, cx).is_empty())
                {
                    next.themes = None;
                }
                let current = next.before_apply(&workspace.read(cx).settings);
                catalog.apply(name, draft.clone(), current);
                next
            }
        };
        window.close_dialog(cx);
        workspace.update(cx, |this, cx| {
            // Other windows may have published new entries while this one was idle.
            let all = &cx
                .global::<crate::windows::WindowManager>()
                .settings
                .workspace_presets;
            this.settings_baseline.workspace_presets.clone_from(all);
            this.settings.workspace_presets.clone_from(all);
            this.settings
                .workspace_presets
                .insert(self.root.clone(), catalog);
            this.project_preset(preset, window, cx);
        });
    }

    fn preview(&self, draft: &Preset, cx: &App) -> impl IntoElement {
        let l = self.language;
        let t = cx.theme();
        let panels = &draft.panels;
        let layout = &panels.layout;
        let sections = layout
            .sections
            .iter()
            .filter(|&&section| layout.visible(section))
            .map(|section| section.label(l))
            .collect::<Vec<_>>();
        let groups = layout.displayed(panels.inspector_open, draft.toolbar.show_developer_tools);
        let inspector = groups
            .iter()
            .map(|group| group.active.label(l))
            .collect::<Vec<_>>();
        let column = |names: Vec<&'static str>| {
            v_flex()
                .h_full()
                .w(relative(0.27))
                .min_w_0()
                .bg(t.sidebar)
                .p_2()
                .gap_1()
                .overflow_hidden()
                .children(names.into_iter().take(4).map(|s| div().truncate().child(s)))
        };
        let pins = Bar::ALL
            .into_iter()
            .map(|bar| draft.toolbar.visible(bar).count())
            .sum::<usize>();
        let summary = format!(
            "{} · {} {}",
            draft.kind.label(l),
            pins,
            if pins == 1 {
                l.text("pinned control", "festet kontroll")
            } else {
                l.text("pinned controls", "festede kontroller")
            }
        );
        let description = format!(
            "{} · {} · {}",
            summary,
            if panels.sidebar_collapsed {
                l.text("Sidebar hidden", "Skjult sidefelt").into()
            } else {
                sections.join(", ")
            },
            if inspector.is_empty() {
                l.text("Inspector hidden", "Skjult inspektør").into()
            } else {
                inspector.join(", ")
            }
        );
        let source = matches!(draft.mode, ViewMode::Source | ViewMode::Split);
        h_flex()
            .id("layout-preview")
            .role(Role::Status)
            .aria_label(description)
            .h(px(104.))
            .flex_none()
            .border_1()
            .border_color(t.border)
            .rounded(t.radius)
            .overflow_hidden()
            .text_xs()
            .when(!panels.sidebar_collapsed, |row| row.child(column(sections)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .bg(t.background)
                    .gap_2()
                    .child(
                        div()
                            .text_color(t.muted_foreground)
                            .truncate()
                            .child(summary),
                    )
                    .child(h_flex().w_full().justify_center().gap_2().children(
                        (0..if draft.mode == ViewMode::Split { 2 } else { 1 }).map(|i| {
                            v_flex()
                                .w(relative(0.38))
                                .gap_1()
                                .child(div().font_semibold().child(if source && i == 0 {
                                    "# Aa"
                                } else {
                                    "Aa"
                                }))
                                .children([1., 0.82, 0.93, 0.46].map(|width| {
                                    div()
                                        .w(relative(width))
                                        .h(px(2.))
                                        .bg(t.muted_foreground.opacity(0.45))
                                }))
                        }),
                    )),
            )
            .when(!inspector.is_empty(), |row| row.child(column(inspector)))
    }

    fn toggle(
        &self,
        id: &'static str,
        label: &'static str,
        active: bool,
        change: fn(&mut Preset),
        cx: &mut Context<Self>,
    ) -> Button {
        Metrics::get(cx).choice(
            Button::new(id)
                .ghost()
                .small()
                .label(label)
                .accessibility_label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    change(&mut this.draft);
                    cx.notify();
                })),
            active,
            cx,
        )
    }
}

impl Picker {
    fn review_setup(
        &mut self,
        setup: Setup,
        importing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let json = setup.json();
        let contents = cx.new(|cx| TextareaState::new(window, cx).default_value(json.clone()));
        let missing = setup
            .themes
            .as_ref()
            .map(|t| missing_themes(t, self.language, cx))
            .unwrap_or_default();
        if !importing && !missing.is_empty() {
            self.error = Some(self.language.text(
                "A theme or font is unavailable. Turn off Include current theme names to export the layout.",
                "Et tema eller en skrift mangler. Slå av Ta med gjeldende temanavn for å eksportere oppsettet.",
            ));
            cx.notify();
            return;
        }
        let copy_name = importing.then(|| {
            let settings = &cx.global::<crate::windows::WindowManager>().settings;
            let name = setup.copy_name(&self.catalog, settings);
            cx.new(|cx| InputState::new(window, cx).default_value(name))
        });
        if let Some(input) = &copy_name {
            input.update(cx, |input, cx| input.focus(window, cx));
        } else {
            contents.update(cx, |input, cx| input.focus(window, cx));
        }
        self.review = Some(Review {
            setup,
            json,
            contents,
            copy_name,
            missing,
            use_themes: false,
        });
        self.error = None;
        cx.notify();
    }

    fn preview_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let themes = self
            .include_themes
            .then(|| Themes::current(&workspace.read(cx).settings));
        let input = self.name.read(cx).value();
        let name = if input.trim().is_empty() {
            &self.selected
        } else {
            input.trim()
        };
        if let Some(setup) = Setup::export(name, &self.draft, themes) {
            self.review_setup(setup, false, window, cx);
        } else {
            self.error = Some(self.language.text(
                "Enter a public name or omit theme names. Use 1–80 letters, numbers, spaces, hyphens, underscores or parentheses.",
                "Skriv et offentlig navn eller utelat temanavn. Bruk 1–80 bokstaver, tall, mellomrom, bindestreker, understreker eller parenteser.",
            ));
            self.name.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
        }
    }

    fn choose_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                self.language
                    .text("Import setup", "Importer oppsett")
                    .into(),
            ),
        });
        cx.spawn_in(window, async move |view, window| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let setup = window.background_executor().spawn(async move { setup::read(&path) }).await;
            let _ = window.update(|window, cx| {
                view.update(cx, |this, cx| {
                    if let Some(setup) = setup {
                        this.review_setup(setup, true, window, cx);
                    } else {
                        this.error = Some(this.language.text(
                            "Cannot read this setup. Choose a Rísta workspace JSON file (version 1, up to 64 KiB).",
                            "Kan ikke lese oppsettet. Velg en JSON-fil for Rísta-arbeidsområder (versjon 1, opptil 64 KiB).",
                        ));
                        cx.notify();
                    }
                })
            });
        }).detach();
    }

    fn save_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        let json = review.json.clone();
        let dir = directories::UserDirs::new()
            .map(|dirs| dirs.home_dir().to_owned())
            .unwrap_or_default();
        let receiver = cx.prompt_for_new_path(&dir, Some("workspace.json"));
        cx.spawn_in(window, async move |view, window| {
            let Ok(Ok(Some(path))) = receiver.await else {
                return;
            };
            let result = window
                .background_executor()
                .spawn(async move { setup::write_new(&path, &json) })
                .await;
            let _ = window.update(|window, cx| {
                view.update(cx, |this, cx| {
                    let l = this.language;
                    if result.is_ok() {
                        window.close_dialog(cx);
                        let _ = this.workspace.update(cx, |workspace, cx| {
                            workspace.note_status(
                                l.text("Workspace setup exported.", "Oppsettet er eksportert."),
                                cx,
                            )
                        });
                    } else {
                        this.error = Some(l.text(
                            "Could not export. Choose a new .json file in a writable folder.",
                            "Kunne ikke eksportere. Velg en ny .json-fil i en skrivbar mappe.",
                        ));
                        cx.notify();
                    }
                })
            });
        })
        .detach();
    }

    fn render_review(&self, review: &Review, window: &Window, cx: &Context<Self>) -> Div {
        let l = self.language;
        let size = window.viewport_size();
        let ui = Metrics::get(cx);
        let importing = review.copy_name.is_some();
        let heading = if importing {
            l.text("Import setup", "Importer oppsett")
        } else {
            l.text("Export setup", "Eksporter oppsett")
        };
        let mut body = v_flex().w_full().flex_none().gap_2().text_sm().child(
            div()
                .font_semibold()
                .child(format!("{heading} · {}", review.setup.name)),
        );
        let mut actions = h_flex()
            .flex_wrap()
            .justify_end()
            .gap_2()
            .child(
                Button::new("setup-back")
                    .small()
                    .ghost()
                    .label(l.text("Back", "Tilbake"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.review = None;
                        this.error = None;
                        this.name.update(cx, |input, cx| input.focus(window, cx));
                        cx.notify();
                    })),
            )
            .child(
                Button::new("setup-cancel")
                    .small()
                    .ghost()
                    .label(l.text("Cancel", "Avbryt"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            );
        if let Some(input) = &review.copy_name {
            let (mut draft, mut warnings) =
                review
                    .setup
                    .for_screen(size.width.into(), size.height.into(), l);
            warnings.extend(review.missing.iter().cloned());
            let mode = match draft.mode {
                ViewMode::Live => Tool::Live,
                ViewMode::Source => Tool::Source,
                ViewMode::Split => Tool::Split,
                ViewMode::Preview => Tool::Preview,
            };
            body = body.child(self.preview(&draft, cx))
                .child(div().text_xs().child(format!("{} · {}", mode.label(l), l.text(
                    "A new copy in this vault. Developer tools stay hidden. Undo last apply restores your layout.",
                    "En ny kopi i dette hvelvet. Utviklerverktøy skjules. Angre siste bruk gjenoppretter oppsettet.",
                ))));
            if let Some(themes) = &review.setup.themes {
                if review.missing.is_empty() {
                    let label = l.text("Use themes in this vault", "Bruk temaer i dette hvelvet");
                    body = body.child(
                        div()
                            .text_xs()
                            .child(format!("{} / {}", themes.dark, themes.light)),
                    );
                    body = body.child(
                        h_flex().child(
                            ui.choice(
                                Button::new("setup-use-themes")
                                    .small()
                                    .ghost()
                                    .label(label)
                                    .accessibility_label(label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(review) = &mut this.review {
                                            review.use_themes = !review.use_themes;
                                            cx.notify();
                                        }
                                    })),
                                review.use_themes,
                                cx,
                            ),
                        ),
                    );
                    if review.use_themes {
                        draft.themes = Some(themes.clone());
                    }
                } else {
                    warnings.push(
                        l.text("Keeping your current themes.", "Beholder gjeldende temaer.")
                            .into(),
                    );
                }
            }
            if !warnings.is_empty() {
                let status = warnings.join(" · ");
                body = body.child(
                    div()
                        .id("setup-warnings")
                        .role(Role::Status)
                        .aria_label(status.clone())
                        .text_color(cx.theme().foreground)
                        .text_xs()
                        .child(status),
                );
            }
            let name = l.text(
                "Name for the imported copy",
                "Navn på den importerte kopien",
            );
            body = body
                .child(div().text_xs().child(name))
                .child(Input::new(input).small().aria_label(name));
            let input = input.clone();
            actions = actions.child(
                Button::new("setup-copy")
                    .small()
                    .min_h(ui.target)
                    .primary()
                    .label(l.text("Save and use copy", "Lagre og bruk kopi"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.commit(Commit::Import(&draft, &input), window, cx);
                    })),
            );
        } else {
            body = body.child(l.text(
                "Review the exact file below, including any public names. Notes, file paths, developer tools and personal settings are excluded.",
                "Kontroller filinnholdet nedenfor, også offentlige navn. Notater, filstier, utviklerverktøy og personlige innstillinger er utelatt.",
            ));
            actions = actions.child(
                Button::new("setup-save")
                    .small()
                    .min_h(ui.target)
                    .primary()
                    .label(l.text("Export file…", "Eksporter fil…"))
                    .on_click(cx.listener(|this, _, window, cx| this.save_export(window, cx))),
            );
        }
        let label = if importing {
            l.text("Incoming setup (JSON)", "Mottatt oppsett (JSON)")
        } else {
            l.text("File contents", "Filinnhold")
        };
        body = body
            .child(div().text_xs().font_medium().child(label))
            .child(
                Textarea::new(&review.contents)
                    .aria_label(label)
                    .readonly(true)
                    .h(px(if importing { 134. } else { 300. })),
            );
        v_flex()
            .w_full()
            .gap_2()
            .child(
                v_flex()
                    .id("setup-scroll")
                    .max_h((size.height - px(240.)).max(px(100.)))
                    .overflow_y_scrollbar()
                    .child(body),
            )
            .when_some(self.error, |body, error| {
                body.child(
                    div()
                        .id("setup-error")
                        .role(Role::Status)
                        .aria_label(error)
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            })
            .child(actions)
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(review) = &self.review {
            return self.render_review(review, window, cx).into_any_element();
        }
        let l = self.language;
        let ui = Metrics::get(cx);
        let mut choices = h_flex()
            .id("preset-choices")
            .w_full()
            .flex_wrap()
            .gap_1()
            .max_h(px(85.))
            .overflow_y_scroll();
        for (i, (key, label)) in self.catalog.entries(l).into_iter().enumerate() {
            let selected = key == self.selected;
            choices = choices.child(
                ui.choice(
                    Button::new(("preset", i))
                        .small()
                        .ghost()
                        .accessibility_label(label.clone())
                        .label(label)
                        .max_w(px(230.))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(draft) = this.catalog.get(&key) {
                                this.selected = key.clone();
                                this.draft = draft;
                                this.error = None;
                                this.name
                                    .update(cx, |name, cx| name.set_value("", window, cx));
                                cx.notify();
                            }
                        })),
                    selected,
                    cx,
                ),
            );
        }
        let mut modes = h_flex().gap_1().flex_wrap();
        for (i, (mode, label)) in [
            (ViewMode::Live, "Live"),
            (ViewMode::Source, l.text("Source", "Kilde")),
            (ViewMode::Split, l.text("Split", "Delt")),
            (ViewMode::Preview, l.text("Preview", "Forhåndsvisning")),
        ]
        .into_iter()
        .enumerate()
        {
            modes = modes.child(
                ui.choice(
                    Button::new(("preset-mode", i))
                        .small()
                        .ghost()
                        .label(label)
                        .accessibility_label(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.draft.mode = mode;
                            cx.notify();
                        })),
                    self.draft.mode == mode,
                    cx,
                ),
            );
        }
        let panels = &self.draft.panels;
        let toolbar = &self.draft.toolbar;
        let tools = h_flex()
            .gap_1()
            .flex_wrap()
            .child(self.toggle(
                "preset-sidebar",
                l.text("Sidebar", "Sidefelt"),
                !panels.sidebar_collapsed,
                |d| d.panels.sidebar_collapsed = !d.panels.sidebar_collapsed,
                cx,
            ))
            .child(self.toggle(
                "preset-inspector",
                l.text("Inspector", "Inspektør"),
                panels.inspector_open,
                |d| d.panels.inspector_open = !d.panels.inspector_open,
                cx,
            ))
            .child(self.toggle(
                "preset-tools",
                l.text("Developer tools", "Utviklerverktøy"),
                toolbar.show_developer_tools,
                |d| d.toolbar.show_developer_tools = !d.toolbar.show_developer_tools,
                cx,
            ))
            .child(self.toggle(
                "preset-path",
                Tool::Path.label(l),
                toolbar.pinned(Tool::Path),
                |d| {
                    d.toolbar
                        .set_pinned(Tool::Path, !d.toolbar.pinned(Tool::Path))
                },
                cx,
            ));
        let mut styles = h_flex()
            .gap_1()
            .flex_wrap()
            .child(self.toggle(
                "preset-icons",
                l.text("Folder icons", "Mappeikoner"),
                panels.layout.folder_icons,
                |d| d.panels.layout.folder_icons = !d.panels.layout.folder_icons,
                cx,
            ))
            .child(self.toggle(
                "preset-colors",
                l.text("Folder colors", "Mappefarger"),
                panels.layout.folder_colors,
                |d| d.panels.layout.folder_colors = !d.panels.layout.folder_colors,
                cx,
            ));
        let spacing = match panels.layout.density {
            None => l.text("Default spacing", "Standardavstand"),
            Some(Density::Compact) => l.text("Compact", "Kompakt"),
            Some(Density::Comfortable) => l.text("Comfortable", "Komfortabel"),
            Some(Density::Spacious) => l.text("Spacious", "Romslig"),
        };
        styles = styles.child(
            Button::new("preset-spacing")
                .small()
                .ghost()
                .label(format!("{spacing} ↻"))
                .accessibility_label(format!(
                    "{} · {spacing}",
                    l.text("Change sidebar density", "Endre tetthet i sidefeltet")
                ))
                .on_click(cx.listener(|this, _, _, cx| {
                    let density = &mut this.draft.panels.layout.density;
                    *density = match *density {
                        None => Some(Density::Compact),
                        Some(Density::Compact) => Some(Density::Comfortable),
                        Some(Density::Comfortable) => Some(Density::Spacious),
                        Some(Density::Spacious) => None,
                    };
                    cx.notify();
                })),
        );
        let hint = match self.draft.kind {
            Kind::Writer => l.text(
                "A quiet page with writing and reading controls.",
                "En rolig side med verktøy for skriving og lesing.",
            ),
            Kind::Knowledge => l.text(
                "Follow links and jump between headings in the inspector.",
                "Følg lenker og gå mellom overskrifter i inspektøren.",
            ),
            Kind::Journal => l.text(
                "Open a date in the calendar or use Quick capture in the sidebar.",
                "Velg en dato i kalenderen eller bruk Hurtignotat i sidefeltet.",
            ),
            Kind::Projects => l.text(
                "Open Home from the sidebar and review tasks in the inspector.",
                "Åpne Hjem i sidefeltet og se oppgaver i inspektøren.",
            ),
            Kind::Developer => l.text(
                "View Markdown source. Tools start only when you open them.",
                "Vis Markdown-kilden. Verktøy starter først når du åpner dem.",
            ),
        };
        let apply_label = if self.catalog.get(&self.selected).as_ref() == Some(&self.draft) {
            l.text("Apply", "Bruk")
        } else {
            l.text("Save and apply", "Lagre og bruk")
        };
        let caption = |text: &'static str| {
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(text)
        };
        let row = |label, controls: Div| {
            h_flex()
                .w_full()
                .gap_1()
                .child(caption(label).w(px(98.)).flex_none().font_medium())
                .child(controls.flex_1().min_w_0())
        };
        let content = v_flex()
            .flex_none()
            .gap_2()
            .child(choices)
            .child(self.preview(&self.draft, cx))
            .child(caption(hint))
            .when_some(self.draft.themes.as_ref(), |col, themes| {
                col.child(div().text_xs().child(format!(
                    "{} · {} / {}",
                    l.text(
                        "Vault themes if available",
                        "Hvelvtemaer hvis tilgjengelige"
                    ),
                    themes.dark,
                    themes.light
                )))
            })
            .child(row(l.text("Note view", "Notatvisning"), modes))
            .child(row(l.text("Show", "Vis"), tools))
            .child(row(l.text("Sidebar style", "Sidefeltstil"), styles))
            .child(
                h_flex()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_2()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        Button::new("preset-current")
                            .small()
                            .outline()
                            .label(l.text("Use current layout", "Bruk gjeldende oppsett"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(view) = this.workspace.upgrade() {
                                    this.draft =
                                        Preset::capture(this.draft.kind, &view.read(cx).settings);
                                    this.error = None;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("preset-reset")
                            .small()
                            .ghost()
                            .label(l.text("Reset preset", "Nullstill forhåndsvalg"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.draft = Preset::original(this.draft.kind);
                                this.error = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(div().min_w_0().flex_1().child(
                        Input::new(&self.name).small().aria_label(
                            l.text("Name for a copy or export", "Navn på kopi eller eksport"),
                        ),
                    ))
                    .child(
                        Button::new("preset-copy")
                            .small()
                            .outline()
                            .label(l.text("Save and use copy", "Lagre og bruk kopi"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.commit(Commit::Copy, window, cx)
                            })),
                    ),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_2()
                    .child(
                        Button::new("preset-import")
                            .small()
                            .outline()
                            .label(l.text("Import setup…", "Importer oppsett…"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.choose_setup(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("preset-export")
                            .small()
                            .outline()
                            .label(l.text("Export setup…", "Eksporter oppsett…"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.preview_export(window, cx)),
                            ),
                    )
                    .child(
                        ui.choice(
                            Button::new("preset-theme-names")
                                .small()
                                .ghost()
                                .label(l.text(
                                    "Include current theme names",
                                    "Ta med gjeldende temanavn",
                                ))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.include_themes = !this.include_themes;
                                    cx.notify();
                                })),
                            self.include_themes,
                            cx,
                        ),
                    ),
            )
            .when_some(self.error, |el, error| {
                el.child(
                    div()
                        .id("preset-error")
                        .role(Role::Status)
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            });
        let name = self
            .root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        v_flex()
            .w_full()
            .gap_3()
            .child(
                v_flex()
                    .id("preset-scroll")
                    .max_h((window.viewport_size().height - px(204.)).max(px(100.)))
                    .overflow_y_scrollbar()
                    .child(content),
            )
            .child(
                h_flex()
                    .pt_2()
                    .gap_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .flex_wrap()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(name),
                    )
                    .when(self.catalog.can_restore(), |row| {
                        row.child(
                            Button::new("preset-restore")
                                .small()
                                .ghost()
                                .label(l.text("Undo last apply", "Angre siste bruk"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.commit(Commit::Restore, window, cx)
                                })),
                        )
                    })
                    .child(
                        Button::new("preset-cancel")
                            .small()
                            .ghost()
                            .label(l.text("Cancel", "Avbryt"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("preset-apply")
                            .small()
                            .min_h(ui.target)
                            .primary()
                            .label(apply_label)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.commit(Commit::Apply, window, cx)
                            })),
                    ),
            )
            .into_any_element()
    }
}
