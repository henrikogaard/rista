//! Preview and edit a detached draft. Only an explicit apply publishes it.
use super::*;
use crate::toolbar_layout::{Bar, Tool};
use crate::workspace_design::Density;
use crate::workspace_presets::{apply_preset_panels, Catalog, Kind, Preset};

struct Picker {
    workspace: WeakEntity<Workspace>,
    root: PathBuf,
    language: Language,
    catalog: Catalog,
    selected: String,
    draft: Preset,
    name: Entity<InputState>,
    error: Option<&'static str>,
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
            InputState::new(window, cx)
                .placeholder(language.text("Name for a copy", "Navn på kopi"))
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
        self.restoring_session = restoring;
        apply_preset_panels(preset.panels, &mut self.settings);
        self.apply_panel_layout(self.settings.panel_layout.clone(), cx);
    }
}

#[derive(Clone, Copy)]
enum Commit {
    Apply,
    Copy,
    Restore,
}

impl Picker {
    fn commit(&mut self, action: Commit, window: &mut Window, cx: &mut Context<Self>) {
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
            Commit::Apply | Commit::Copy => {
                let name = if matches!(action, Commit::Copy) {
                    let settings = &cx.global::<crate::windows::WindowManager>().settings;
                    let Some(name) = catalog.copy_name(&self.name.read(cx).value(), settings)
                    else {
                        self.error = Some(l.text(
                            "Choose an unused name of 1–80 characters.",
                            "Velg et ledig navn på 1–80 tegn.",
                        ));
                        self.name.update(cx, |input, cx| input.focus(window, cx));
                        cx.notify();
                        return;
                    };
                    name
                } else {
                    self.selected.clone()
                };
                let current = Preset::capture(self.draft.kind, &workspace.read(cx).settings);
                catalog.apply(name, self.draft.clone(), current);
                self.draft.clone()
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

    fn preview(&self, cx: &App) -> impl IntoElement {
        let l = self.language;
        let t = cx.theme();
        let panels = &self.draft.panels;
        let layout = &panels.layout;
        let sections = layout
            .sections
            .iter()
            .filter(|&&section| layout.visible(section))
            .map(|section| section.label(l))
            .collect::<Vec<_>>();
        let groups = layout.displayed(
            panels.inspector_open,
            self.draft.toolbar.show_developer_tools,
        );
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
            .map(|bar| self.draft.toolbar.visible(bar).count())
            .sum::<usize>();
        let summary = format!(
            "{} · {} {}",
            self.draft.kind.label(l),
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
        let source = matches!(self.draft.mode, ViewMode::Source | ViewMode::Split);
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
                    .child(
                        h_flex().w_full().justify_center().gap_2().children(
                            (0..if self.draft.mode == ViewMode::Split {
                                2
                            } else {
                                1
                            })
                                .map(|i| {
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
                        ),
                    ),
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

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(self.preview(cx))
            .child(caption(hint))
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
                    .child(
                        div().min_w_0().flex_1().child(
                            Input::new(&self.name)
                                .small()
                                .aria_label(l.text("Name for a copy", "Navn på kopi")),
                        ),
                    )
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
    }
}
