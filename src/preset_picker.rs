//! Preview and edit a detached draft. Only an explicit apply publishes it.
use super::*;
use crate::accessibility::{KeyboardScroll, KeyboardStopExt as _};
use crate::toolbar_layout::Tool;
use crate::workspace_design::Density;
use crate::workspace_presets::preview::{changed_controls, collapsed, group_height, Preview};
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
    scroll: KeyboardScroll,
    error: Option<&'static str>,
    managing: bool,
    include_themes: bool,
    review: Option<Review>,
    /// Says that the last press of Apply took effect.
    applied: bool,
}

struct Review {
    setup: Setup,
    json: String,
    contents: Entity<TextareaState>,
    copy_name: Option<Entity<InputState>>,
    missing: Vec<String>,
    use_themes: bool,
}

/// Lines of text as a miniature shows them: a heavier one for a title.
fn text_lines(widths: &[f32], title: bool, numbered: bool, cx: &App) -> Div {
    let ink = cx.theme().muted_foreground;
    v_flex()
        .gap(px(3.))
        .children(widths.iter().enumerate().map(|(ix, &width)| {
            let strong = title && ix == 0;
            h_flex()
                .gap(px(3.))
                .when(numbered, |row| {
                    row.child(
                        div()
                            .flex_none()
                            .size(px(2.))
                            .rounded(px(1.))
                            .bg(ink.opacity(0.35)),
                    )
                })
                .child(
                    div()
                        .h(px(if strong { 3. } else { 2. }))
                        .w(relative(width))
                        .rounded(px(1.))
                        .bg(ink.opacity(if strong { 0.75 } else { 0.4 })),
                )
        }))
}

/// A preset as a picture: where the sidebar, the page and the inspector
/// sit, and whether the page is one view or two.
fn miniature(preset: &Preset, cx: &App) -> Div {
    let t = cx.theme();
    let panels = &preset.panels;
    let dock = panels.inspector_open
        || !panels
            .layout
            .displayed(panels.inspector_open, preset.toolbar.show_developer_tools)
            .is_empty();
    let side = |widths: &[f32], title: bool| {
        div()
            .w(relative(0.24))
            .flex_none()
            .p(px(4.))
            .bg(t.sidebar)
            .child(text_lines(widths, title, false, cx))
    };
    let page = |source: bool| {
        div().flex_1().min_w_0().p(px(5.)).child(if source {
            text_lines(&[0.7, 0.9, 0.5, 0.8], false, true, cx)
        } else {
            text_lines(&[0.5, 0.95, 0.85, 0.6], true, false, cx)
        })
    };
    h_flex()
        .w_full()
        .h(px(52.))
        .flex_none()
        .items_stretch()
        .overflow_hidden()
        .rounded(t.radius)
        .border_1()
        .border_color(t.border)
        .bg(t.background)
        .when(!panels.sidebar_collapsed, |picture| {
            picture.child(
                side(&[0.8, 0.6, 0.9, 0.7], false)
                    .border_r_1()
                    .border_color(t.border),
            )
        })
        .child(page(matches!(
            preset.mode,
            ViewMode::Source | ViewMode::Split
        )))
        .when(preset.mode == ViewMode::Split, |picture| {
            picture.child(page(false).border_l_1().border_color(t.border))
        })
        .when(dock, |picture| {
            picture.child(
                side(&[0.6, 0.9, 0.7], true)
                    .border_l_1()
                    .border_color(t.border),
            )
        })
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
    /// Presets are chosen on a page of the settings window. `None` without a vault.
    pub(crate) fn presets_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyView> {
        let language = self.settings.language;
        let root = self.vault.read(cx).root.clone()?;
        let catalog = catalog_for(&root, cx);
        let selected = Kind::Writer.label(Language::English).to_owned();
        let name = cx.new(|cx| {
            InputState::new(window, cx).placeholder(
                language.text("Name for a copy or export", "Navn på kopi eller eksport"),
            )
        });
        let workspace = cx.weak_entity();
        let picker = cx.new(|_| Picker {
            workspace,
            root,
            language,
            draft: catalog.get(&selected).unwrap(),
            catalog,
            selected,
            name,
            scroll: Default::default(),
            error: None,
            managing: false,
            include_themes: false,
            review: None,
            applied: false,
        });
        Some(picker.into())
    }

    pub(crate) fn project_preset(
        &mut self,
        preset: Preset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
            "This vault changed. Open Workspace presets again to see the latest layout.",
            "Hvelvet er endret. Åpne Forhåndsvalg for arbeidsområdet på nytt.",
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
        let applied = crate::windows::in_workspace(&self.workspace, cx, |this, window, cx| {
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
        if applied.is_none() {
            return;
        }
        // The page stays open, so follow what was just published.
        self.catalog = catalog_for(&self.root, cx);
        if let Some(draft) = self.catalog.get(&self.selected) {
            self.draft = draft;
        }
        self.review = None;
        self.error = None;
        self.applied = true;
        cx.notify();
    }

    fn preview(&self, draft: &Preset, width: Pixels, cx: &App) -> AnyElement {
        let Some(workspace) = self.workspace.upgrade() else {
            return div().into_any_element();
        };
        let workspace = workspace.read(cx);
        let l = self.language;
        let t = cx.theme();
        let ui = Metrics::get(cx);
        let panels = &draft.panels;
        let width = f32::from(width).max(1.);
        // Only the focused pane changes mode. Account for the columns that
        // will still share its space when the workspace folds the sidebar.
        let minimum_page = (!workspace.narrow_sidebar_requested).then(|| {
            if workspace.folder.is_some() || workspace.graph.is_some() {
                return 0.;
            }
            let split = draft.mode == ViewMode::Split;
            let columns = if matches!(workspace.layout.root(), Node::Group(_)) {
                1 + usize::from(split)
            } else if split == (workspace.settings.view_mode == ViewMode::Split) {
                workspace.layout.columns()
            } else {
                let mut layout = workspace.layout.clone();
                layout.set_mode(
                    layout.focused(),
                    if split {
                        PaneMode::Split
                    } else {
                        PaneMode::Live
                    },
                );
                layout.columns()
            };
            if columns > 1 {
                (workspace.settings.editor_font_size * 15.).max(288.) * columns as f32
            } else {
                0.
            }
        });
        let preview = Preview::new(
            draft,
            width,
            !workspace.settings.bookmarks.items.is_empty(),
            minimum_page,
        );
        let mut description = Vec::new();
        let mut hidden = Vec::new();
        // Reserve enough space for labels even on an unusually wide screen.
        let side = |size: f32, title: &'static str| {
            v_flex()
                .w(relative((size / width).clamp(0.18, 0.38)))
                .flex_none()
                .min_w_0()
                .bg(t.sidebar)
                .child(
                    h_flex()
                        .px_1p5()
                        .py_1()
                        .gap_1()
                        .child(div().min_w_0().truncate().font_semibold().child(title))
                        .when(width >= 620., |row| {
                            row.child(
                                div()
                                    .ml_auto()
                                    .text_color(t.muted_foreground)
                                    .child(format!("{size:.0} px")),
                            )
                        }),
                )
        };
        let mut layout = h_flex()
            .items_stretch()
            .min_h(px(if preview.sidebar == 0. && preview.dock == 0. {
                88.
            } else {
                112.
            }))
            .flex_none()
            .border_1()
            .border_color(t.border)
            .rounded(t.radius)
            .overflow_hidden()
            .bg(t.background);
        if preview.sidebar > 0. {
            let title = l.text("Sidebar", "Sidepanel");
            description.push(format!("{title} {:.0} px", preview.sidebar));
            let mut sidebar = side(preview.sidebar, title)
                .border_r_1()
                .border_color(t.border);
            for section in preview.sections {
                let label = section.label(l);
                let collapsed = match section {
                    Section::Calendar => !panels.panes.calendar,
                    Section::Pinned => !panels.panes.starred,
                    _ => false,
                };
                description.push(if collapsed {
                    format!("{label} ({})", l.text("collapsed", "sammenfoldet"))
                } else {
                    label.into()
                });
                sidebar = sidebar.child(
                    h_flex()
                        .min_h(ui.caption + px(8.))
                        .px_1p5()
                        .gap_1()
                        .when(section == Section::Notes, |row| row.flex_grow_1())
                        .when(collapsed, |row| {
                            row.child(Icon::new(assets::IconName::ChevronRight).size_3())
                        })
                        .child(div().min_w_0().truncate().child(label)),
                );
            }
            layout = layout.child(sidebar);
        } else {
            hidden.push(if panels.sidebar_collapsed {
                l.text("Sidebar hidden", "Sidepanel skjult")
            } else {
                l.text(
                    "Sidebar folded at this width",
                    "Sidepanel skjult ved denne bredden",
                )
            });
        }
        for &view in preview.views {
            description.push(view.label(l).to_owned());
            let (icon, label) = match view {
                Tool::Source => (assets::IconName::Code, l.text("Source", "Kilde")),
                Tool::Preview => (assets::IconName::Eye, l.text("Preview", "Forhåndsvisning")),
                _ => (assets::IconName::SquarePen, l.text("Live", "Direkte")),
            };
            layout =
                layout.child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .when(
                            view == Tool::Preview && draft.mode == ViewMode::Split,
                            |pane| pane.border_l_1().border_color(t.border),
                        )
                        .child(
                            h_flex()
                                .max_w_full()
                                .gap_1()
                                .child(Icon::new(icon).size_4().text_color(t.muted_foreground))
                                .child(div().min_w_0().truncate().font_medium().child(label)),
                        )
                        .child(div().w(relative(0.6)).max_w(px(220.)).child(
                            if view == Tool::Source {
                                text_lines(&[0.7, 0.9, 0.5, 0.8], false, true, cx)
                            } else {
                                text_lines(&[0.5, 0.95, 0.85, 0.6], true, false, cx)
                            },
                        )),
                );
        }
        if preview.dock > 0. {
            let title = if preview.groups.len() == 1 && preview.groups[0].active == Panel::Agent {
                Panel::Agent.label(l)
            } else {
                l.text("Inspector", "Inspektør")
            };
            description.push(format!("{title} {:.0} px", preview.dock));
            let mut dock = side(preview.dock, title)
                .border_l_1()
                .border_color(t.border);
            if preview.groups.is_empty() {
                let empty = l.text("No panels", "Ingen paneler");
                description.push(empty.into());
                dock = dock.child(div().px_1p5().text_color(t.muted_foreground).child(empty));
            }
            for group in preview.groups {
                let tabbed = group.tabs.len() > 1;
                let folded = collapsed(panels, group.active);
                let mut row = h_flex()
                    .flex_wrap()
                    .gap_0p5()
                    .px_0p5()
                    .py_0p5()
                    .flex_grow(group_height(panels, group.active))
                    .border_t_1()
                    .border_color(t.border)
                    .when(folded, |row| {
                        row.child(Icon::new(assets::IconName::ChevronRight).size_3())
                    });
                let mut names = Vec::new();
                for tab in group.tabs {
                    let active = tab == group.active;
                    let label = tab.label(l);
                    names.push(if tabbed && active {
                        format!("{label} ({})", l.text("active", "aktiv"))
                    } else {
                        label.into()
                    });
                    row = row.child(
                        div()
                            .max_w_full()
                            .truncate()
                            .px_1()
                            .py_0p5()
                            .when(tabbed && active, |tab| {
                                tab.rounded(t.radius)
                                    .font_semibold()
                                    .bg(t.muted_foreground.opacity(0.20))
                            })
                            .when(!active, |tab| tab.text_color(t.muted_foreground))
                            .child(label),
                    );
                }
                let mut name = names.join(", ");
                if folded {
                    name.push_str(l.text(" (collapsed)", " (sammenfoldet)"));
                }
                description.push(name);
                dock = dock.child(row);
            }
            layout = layout.child(dock);
        } else {
            hidden.push(l.text("Inspector hidden", "Inspektør skjult"));
        }
        let mut details = changed_controls(&workspace.settings.toolbar_layout, &draft.toolbar, l);
        if !hidden.is_empty() {
            details.insert(0, hidden.join(" · "));
        }
        if workspace.zen && (preview.sidebar > 0. || preview.dock > 0.) {
            details.push(
                l.text(
                    "Panels appear when you leave Zen.",
                    "Panelene vises når du går ut av Zen.",
                )
                .into(),
            );
        }
        description.extend(details.iter().cloned());
        v_flex()
            .id("layout-preview")
            .role(Role::Status)
            .aria_label(description.join(" · "))
            .flex_none()
            .gap_1()
            .text_size(ui.caption)
            .child(layout)
            .children(
                details
                    .into_iter()
                    .map(|line| div().text_color(t.muted_foreground).child(line)),
            )
            .into_any_element()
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
            let Some(paths) = crate::file_dialog::chosen(receiver, window).await else { return };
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
            let Some(path) = crate::file_dialog::chosen(receiver, window).await else {
                return;
            };
            let result = window
                .background_executor()
                .spawn(async move { setup::write_new(&path, &json) })
                .await;
            let _ = window.update(|_, cx| {
                view.update(cx, |this, cx| {
                    let l = this.language;
                    if result.is_ok() {
                        this.review = None;
                        this.error = None;
                        cx.notify();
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

    /// The workspace the setup is for, not the window this page is shown in.
    fn viewport(&self, cx: &App) -> Size<Pixels> {
        self.workspace
            .upgrade()
            .map(|workspace| workspace.read(cx).viewport)
            .unwrap_or_default()
    }

    fn render_review(&self, review: &Review, cx: &Context<Self>) -> Div {
        let l = self.language;
        let size = self.viewport(cx);
        let ui = Metrics::get(cx);
        let importing = review.copy_name.is_some();
        let heading = if importing {
            l.text("Import setup", "Importer oppsett")
        } else {
            l.text("Export setup", "Eksporter oppsett")
        };
        let mut body = v_flex().w_full().flex_none().gap_2().text_label().child(
            div()
                .font_semibold()
                .child(format!("{heading} · {}", review.setup.name)),
        );
        let mut actions = h_flex().flex_wrap().justify_end().gap_2().child(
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
            body = body.child(self.preview(&draft, size.width, cx))
                .child(div().text_caption().child(format!("{} · {}", mode.label(l), l.text(
                    "A new copy in this vault. Developer tools stay hidden. Undo last apply restores your layout.",
                    "En ny kopi i dette hvelvet. Utviklerverktøy skjules. Angre siste bruk gjenoppretter oppsettet.",
                ))));
            if let Some(themes) = &review.setup.themes {
                if review.missing.is_empty() {
                    let label = l.text("Use themes in this vault", "Bruk temaer i dette hvelvet");
                    body = body.child(
                        div()
                            .text_caption()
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
                        .text_caption()
                        .child(status),
                );
            }
            let name = l.text(
                "Name for the imported copy",
                "Navn på den importerte kopien",
            );
            body = body
                .child(div().text_caption().child(name))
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
            .child(div().text_caption().font_medium().child(label))
            .child(
                Textarea::new(&review.contents)
                    .aria_label(label)
                    .readonly(true)
                    .h(px(if importing { 134. } else { 300. })),
            );
        v_flex()
            .w_full()
            .gap_2()
            .child(body)
            .when_some(self.error, |body, error| {
                body.child(
                    div()
                        .id("setup-error")
                        .role(Role::Status)
                        .aria_label(error)
                        .text_label()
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
            return self.render_review(review, cx).into_any_element();
        }
        let l = self.language;
        let ui = Metrics::get(cx);
        let mut choices = h_flex()
            .id("preset-choices")
            .w_full()
            .flex_wrap()
            .gap_1()
            // Two rows of cards. The pictures in them keep their size, so
            // smaller text needs no less room.
            .max_h((window.rem_size() * (184. / 13.)).max(px(184.)))
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        let (ring, fill) = (cx.theme().ring, cx.theme().muted_foreground);
        for (i, (key, label)) in self.catalog.entries(l).into_iter().enumerate() {
            let selected = key == self.selected;
            // The chosen card shows the draft, so a change below is seen in it.
            let shape = if selected {
                Some(self.draft.clone())
            } else {
                self.catalog.get(&key)
            };
            choices = choices.child(
                div()
                    .id(("preset", i))
                    .named_action(label.clone(), ring)
                    .aria_selected(selected)
                    .v_flex()
                    .w(px(120.))
                    .p_1()
                    .gap_1()
                    .rounded(cx.theme().radius)
                    .border_2()
                    .border_color(gpui::transparent_black())
                    .cursor_pointer()
                    .hover(move |card| card.bg(fill.opacity(0.10)))
                    .when(selected, |card| card.bg(fill.opacity(0.20)))
                    .when_some(shape, |card, shape| card.child(miniature(&shape, cx)))
                    .child(
                        div()
                            .px_0p5()
                            .truncate()
                            .text_label()
                            .when(selected, |name| name.font_semibold())
                            .child(label),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(draft) = this.catalog.get(&key) {
                            this.selected = key.clone();
                            this.draft = draft;
                            this.error = None;
                            this.applied = false;
                            this.name
                                .update(cx, |name, cx| name.set_value("", window, cx));
                            cx.notify();
                        }
                    }))
                    .keyboard_stop(),
            );
        }
        let mut modes = h_flex().gap_1().flex_wrap();
        for (i, (mode, label)) in [
            (ViewMode::Live, l.text("Live", "Direkte")),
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
                l.text("Sidebar", "Sidepanel"),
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
                l.text("Folder colours", "Mappefarger"),
                panels.layout.folder_colors,
                |d| d.panels.layout.folder_colors = !d.panels.layout.folder_colors,
                cx,
            ));
        let spacing = match panels.layout.density {
            None => l.text("Default spacing", "Standardavstand"),
            Some(Density::Compact) => l.text("Compact", "Kompakt"),
            Some(Density::Comfortable) => l.text("Comfortable", "Behagelig"),
            Some(Density::Spacious) => l.text("Spacious", "Romslig"),
        };
        styles = styles.child(
            Button::new("preset-spacing")
                .small()
                .ghost()
                .label(format!("{spacing} ↻"))
                .accessibility_label(format!(
                    "{} · {spacing}",
                    l.text("Change sidebar density", "Endre tetthet i sidepanelet")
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
        let apply_label = if self.catalog.get(&self.selected).as_ref() == Some(&self.draft) {
            l.text("Apply", "Bruk")
        } else {
            l.text("Save and apply", "Lagre og bruk")
        };
        let caption = |text: &'static str| {
            div()
                .text_caption()
                .text_color(cx.theme().muted_foreground)
                .child(text)
        };
        let row = |label, controls: Div| {
            h_flex()
                .w_full()
                .gap_1()
                .child(caption(label).w(px(98.)).flex_none().font_medium())
                .child(controls.flex_1().min_w_0())
                .keyboard_stop()
        };
        let content = v_flex()
            .flex_none()
            .gap_2()
            .child(choices.follows_keyboard(&self.scroll))
            .child(self.preview(&self.draft, self.viewport(cx).width, cx))
            .when_some(self.draft.themes.as_ref(), |col, themes| {
                col.child(div().text_caption().child(format!(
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
            .child(row(l.text("Sidebar style", "Sidepanelstil"), styles))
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
                            .ghost()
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
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("preset-manage")
                            .small()
                            .ghost()
                            .min_h(ui.target)
                            .icon(if self.managing {
                                assets::IconName::ChevronDown
                            } else {
                                assets::IconName::ChevronRight
                            })
                            .label(l.text("Manage", "Administrer"))
                            .toggled(self.managing)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.managing = !this.managing;
                                this.error = None;
                                cx.notify();
                            })),
                    )
                    .keyboard_stop(),
            )
            .when(self.managing, |content| {
                content.child(self.management(cx).keyboard_stop())
            })
            .when_some(self.error, |el, error| {
                el.child(
                    div()
                        .id("preset-error")
                        .role(Role::Status)
                        .text_label()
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
            .child(content)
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
                            .text_label()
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
                    .when(
                        self.applied && apply_label == l.text("Apply", "Bruk"),
                        |row| {
                            row.child(
                                div()
                                    .id("preset-applied")
                                    .role(Role::Status)
                                    .text_label()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(l.text(
                                        "Applied to the workspace window",
                                        "Brukt i arbeidsvinduet",
                                    )),
                            )
                        },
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
                    )
                    .keyboard_stop(),
            )
            .into_any_element()
    }
}

impl Picker {
    fn management(&self, cx: &Context<Self>) -> Div {
        let l = self.language;
        let ui = Metrics::get(cx);
        v_flex()
            .flex_none()
            .gap_2()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(div().min_w(px(160.)).flex_1().child(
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
                            .ghost()
                            .label(l.text("Import setup…", "Importer oppsett…"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.choose_setup(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("preset-export")
                            .small()
                            .ghost()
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
    }
}

#[cfg(test)]
mod tests {
    use super::{Commit, Kind, Picker};
    use crate::headless::{open_note, open_settings, start};
    use crate::settings::{Language, Settings};
    use gpui_kit::{AppContext, TestAppContext};

    #[gpui_kit::test]
    fn a_preset_is_applied_to_the_workspace_and_taken_back(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::write(root.join("Note.md"), "One line.\n").unwrap();
        start(&Settings::default(), cx);
        let record = open_note(&root, "Note.md", cx);
        let settings = open_settings(record.id, cx);
        let ws = record.workspace.upgrade().unwrap();
        let shown = |cx: &mut TestAppContext| {
            cx.run_until_parked();
            ws.read_with(cx, |ws, _| {
                let settings = ws.settings();
                (settings.view_mode, settings.sidebar_collapsed)
            })
        };
        let before = shown(cx);
        let page = cx
            .update_window(settings, |_, window, cx| {
                ws.update(cx, |ws, cx| ws.presets_page(window, cx))
                    .unwrap()
                    .downcast::<Picker>()
                    .unwrap()
            })
            .unwrap();
        let commit = |action, cx: &mut TestAppContext| {
            cx.update_window(settings, |_, window, cx| {
                page.update(cx, |page, cx| {
                    page.commit(action, window, cx);
                    assert_eq!(page.error, None);
                    assert!(page.applied);
                })
            })
            .unwrap();
        };
        let (mode, collapsed) = page.update(cx, |page, _| {
            page.selected = Kind::Developer.label(Language::English).into();
            page.draft = page.catalog.get(&page.selected).unwrap();
            (page.draft.mode, page.draft.panels.sidebar_collapsed)
        });
        assert_ne!((mode, collapsed), before);
        commit(Commit::Apply, cx);
        assert_eq!(shown(cx), (mode, collapsed));
        commit(Commit::Restore, cx);
        assert_eq!(shown(cx), before);
    }
}
