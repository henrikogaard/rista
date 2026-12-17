//! Search and navigation are local to the sheet. Entries only identify
//! destinations, so finding a shortcut never dispatches its command.
use super::*;
use crate::accessibility::ActionExt;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Enter, MoveDown, MoveUp};
use gpui_kit::component::Icon;

pub(super) struct Navigation {
    pub search: Entity<InputState>,
    pub page: Option<Target>,
    results: Vec<Target>,
    selected: usize,
    pub(super) scroll: ScrollHandle,
    results_scroll: ScrollHandle,
    focus_control: bool,
}

impl Navigation {
    pub fn new(search: Entity<InputState>) -> Self {
        Self {
            search,
            page: None,
            results: Self::categories(),
            selected: 0,
            scroll: ScrollHandle::new(),
            results_scroll: ScrollHandle::new(),
            focus_control: false,
        }
    }

    fn categories() -> Vec<Target> {
        Category::ALL
            .iter()
            .copied()
            .map(Target::Category)
            .collect()
    }
}

pub(super) fn search_prompt(language: Language) -> &'static str {
    language.text(
        "Search settings and shortcuts…",
        "Søk i innstillinger og snarveier…",
    )
}

pub(crate) fn scope_tabs(language: Language, name: &str, show_app: bool, cx: &App) -> TabBar {
    let app = language.text("App defaults", "Standardvalg");
    let vault = language.text("This vault", "Dette hvelvet");
    let ring = cx.theme().ring;
    TabBar::new("settings-scope")
        .segmented()
        .selected_index(usize::from(show_app))
        .children([vault, app].into_iter().enumerate().map(|(ix, label)| {
            Tab::new()
                .label(label)
                .aria_label(if ix == 0 {
                    format!("{vault} · {name}")
                } else {
                    app.to_string()
                })
                .tab_index(0)
                .when(ix == usize::from(show_app), |tab| tab.font_semibold())
                .focus_visible(move |style| style.border_2().border_color(ring))
        }))
}

impl SettingsView {
    fn filtering_shortcuts(&self) -> bool {
        matches!(
            self.nav.page,
            Some(Target::Category(Category::Shortcuts) | Target::Setting(Setting::Hotkeys))
        )
    }

    pub(crate) fn active_search(&self) -> &Entity<InputState> {
        if self.filtering_shortcuts() {
            &self.hotkey_search
        } else {
            &self.nav.search
        }
    }

    pub(crate) fn open(
        &mut self,
        target: Option<Target>,
        settings: &Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.app_defaults = false;
        self.preview = Default::default();
        self.other_preview = Default::default();
        self.sync_settings(settings, Refresh::Scope, window, cx);
        self.nav
            .search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.refresh_results(cx);
        self.navigate(target, window, cx);
    }

    fn navigate(&mut self, page: Option<Target>, window: &mut Window, cx: &mut Context<Self>) {
        self.recording = None;
        self.expanded_shortcut = None;
        self.choosing_spell_languages = false;
        if !self.spell_language_search.read(cx).value().is_empty() {
            self.spell_language_search
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        if let Some(Target::Setting(
            id @ (Setting::Gallery | Setting::WritingTypography | Setting::Vault),
        )) = page
        {
            // Keep the search mounted underneath the panel. A palette jump
            // arrives while the workspace is already being updated.
            self.nav
                .search
                .update(cx, |input, cx| input.focus(window, cx));
            let workspace = self.workspace.clone();
            let language = self.settings_cache.language;
            window.defer(cx, move |window, cx| match id {
                Setting::Gallery => {
                    let _ = workspace.update(cx, |ws, cx| theme::gallery::open(ws, window, cx));
                }
                Setting::WritingTypography => crate::typography::open(workspace, window, cx),
                _ => crate::scoped_preferences::open(workspace, language, window, cx),
            });
            cx.notify();
            return;
        }
        self.nav.page = page;
        self.nav.focus_control = page.is_some() && !self.filtering_shortcuts();
        self.nav.scroll.set_offset(Point::default());
        if page.is_none() {
            self.update_results(cx);
        } else if self.filtering_shortcuts() {
            self.hotkey_search
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.active_search().update(cx, |input, cx| {
            input.focus(window, cx);
            if page.is_none() {
                input.select_all(window, cx);
            }
        });
        cx.notify();
    }

    pub(super) fn refresh_results(&mut self, cx: &mut Context<Self>) {
        self.nav.selected = 0;
        self.nav.results_scroll.set_offset(Point::default());
        self.update_results(cx);
    }

    fn update_results(&mut self, cx: &mut Context<Self>) {
        let query = self.nav.search.read(cx).value();
        self.nav.results = if query.trim().is_empty() {
            Navigation::categories()
        } else {
            let root = self.shortcut_root();
            let index = entries(self.settings_cache.language, |id| {
                hotkeys::shortcut_for(cx, root.as_deref(), id)
            });
            catalog::search(&index, &query)
        };
        self.nav
            .results
            .retain(|target| target.available(&self.settings_cache));
        self.nav.page = None;
        self.nav.selected = self
            .nav
            .selected
            .min(self.nav.results.len().saturating_sub(1));
        self.nav.focus_control = false;
        self.recording = None;
        cx.notify();
    }

    fn open_selected(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        // A single-line input propagates Return after submission. Consume it
        // here so a subsequent input change cannot reset the selected result.
        cx.stop_propagation();
        if self.nav.page.is_some() {
            if self.filtering_shortcuts() && self.matching_shortcuts(cx).is_empty() {
                return;
            }
            self.nav.focus_control = true;
            cx.notify();
        } else if let Some(target) = self.nav.results.get(self.nav.selected).copied() {
            self.navigate(Some(target), window, cx);
        }
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self.nav.page.is_some() {
            self.update_results(cx);
        }
        let len = self.nav.results.len();
        if len > 0 {
            self.nav.selected =
                (self.nav.selected as isize + delta).rem_euclid(len as isize) as usize;
            self.nav.results_scroll.scroll_to_item(self.nav.selected);
            cx.notify();
        }
    }

    fn results(&self, language: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let root = self.shortcut_root();
        let colors = cx.theme().colors;
        let metrics = crate::workspace_design::Metrics::get(cx);
        v_flex()
            .id("settings-results")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.nav.results_scroll)
            .gap_0p5()
            .when(self.nav.results.is_empty(), |view| {
                view.child(
                    div()
                        .id("settings-empty")
                        .role(Role::Status)
                        .text_label()
                        .p_2()
                        .child(language.text(
                            "No matching settings or shortcuts. Try a different search.",
                            "Ingen treff i innstillinger eller snarveier. Prøv et annet søk.",
                        )),
                )
            })
            .children(
                self.nav
                    .results
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(ix, target)| {
                        let name = target.label(language);
                        let group = target.category().label(language);
                        let hint = match target {
                            Target::Shortcut(spec) => {
                                hotkeys::shortcut_for(cx, root.as_deref(), spec.id)
                                    .map(|key| catalog::key_label(&key))
                                    .unwrap_or_else(|| {
                                        language.text("Unbound", "Ikke tilordnet").into()
                                    })
                            }
                            _ if group == name => String::new(),
                            _ => group.to_string(),
                        };
                        let label = if hint.is_empty() {
                            name.to_string()
                        } else {
                            format!("{name} · {hint}")
                        };
                        let row = h_flex()
                            .id(("settings-result", ix))
                            .named_action(label, colors.ring)
                            .w_full()
                            .h(metrics.row)
                            .flex_shrink_0()
                            .cursor_pointer()
                            .px_2()
                            .gap_2()
                            .rounded(cx.theme().radius)
                            .when(ix == self.nav.selected, |row| {
                                row.bg(colors.muted)
                                    .text_color(colors.foreground)
                                    .font_medium()
                                    .aria_selected(true)
                            })
                            .when(ix != self.nav.selected, |row| {
                                row.hover(move |s| s.bg(colors.muted.opacity(0.55)))
                            })
                            .child(div().flex_1().min_w_0().truncate().text_label().child(name))
                            .child(
                                div()
                                    .max_w(px(148.))
                                    .truncate()
                                    .text_caption()
                                    .text_color(colors.muted_foreground)
                                    .child(hint),
                            )
                            .child(
                                Icon::new(IconName::ChevronRight)
                                    .size_3p5()
                                    .text_color(colors.muted_foreground),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.nav.selected = ix;
                                this.navigate(Some(target), window, cx)
                            }));
                        // Keep one scroll child per destination. Headings are
                        // attached to their first row and never take focus.
                        let heading = match target {
                            Target::Setting(_) if ix == 0 => {
                                language.text("Settings", "Innstillinger")
                            }
                            Target::Shortcut(_)
                                if ix == 0
                                    || !matches!(self.nav.results[ix - 1], Target::Shortcut(_)) =>
                            {
                                group
                            }
                            _ => return row.into_any_element(),
                        };
                        v_flex()
                            .flex_shrink_0()
                            .when(ix > 0, |block| block.mt_2())
                            .child(
                                metrics
                                    .section(heading, cx)
                                    .id(("settings-group", ix))
                                    .role(Role::Heading)
                                    .aria_label(heading)
                                    .px_2()
                                    .py_1()
                                    .font_semibold(),
                            )
                            .child(row)
                            .into_any_element()
                    }),
            )
    }

    fn scope_bar(&self, language: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let app = language.text("App defaults", "Standardvalg");
        let mut bar = h_flex().w_full().flex_none().gap_2().px_1();
        let Some(root) = &self.settings_cache.last_vault else {
            return bar.child(div().text_label().font_semibold().child(app));
        };
        let name = root
            .file_name()
            .unwrap_or(root.as_os_str())
            .to_string_lossy();
        let target = if self.app_defaults {
            language
                .text("Overrides stay in place", "Egne valg beholdes")
                .to_owned()
        } else {
            name.to_string()
        };
        bar = bar.child(
            scope_tabs(language, &name, self.app_defaults, cx).on_click(cx.listener(
                |this, &ix: &usize, window, cx| {
                    if this.app_defaults == (ix == 1) {
                        return;
                    }
                    // Commit a focused folder field in its original scope before switching.
                    this.active_search()
                        .update(cx, |input, cx| input.focus(window, cx));
                    cx.defer_in(window, move |this, window, cx| {
                        let Some(ws) = this.workspace.upgrade() else {
                            return;
                        };
                        this.app_defaults = ix == 1;
                        std::mem::swap(&mut this.preview, &mut this.other_preview);
                        this.recording = None;
                        this.hotkey_notice = None;
                        let values = this.control_values(ws.read(cx).settings(), cx);
                        this.sync_settings(&values, Refresh::Scope, window, cx);
                        if this.nav.page.is_none() {
                            this.refresh_results(cx);
                        }
                    });
                },
            )),
        );
        bar.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_caption()
                .text_color(cx.theme().muted_foreground)
                .child(target),
        )
    }

    fn preview_bar(&self, language: Language, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .w_full()
            .flex_wrap()
            .justify_end()
            .gap_2()
            .py_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                Button::new("settings-cancel-preview")
                    .small()
                    .ghost()
                    .label(language.text("Cancel preview", "Avbryt forhåndsvisning"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let (Some(root), Some(ws)) =
                            (this.shortcut_root(), this.workspace.upgrade())
                        {
                            let mut app = cx.global::<WindowManager>().settings.clone();
                            if this.preview.restore_vault(&mut app, &root)
                                && !ws.update(cx, |ws, cx| ws.save_app_defaults(app, cx))
                            {
                                return;
                            }
                        }
                        let preview = std::mem::take(&mut this.preview);
                        this.apply_patch(cx, |s| preview.restore(s), window, false);
                        this.preview = Default::default();
                        this.active_search()
                            .update(cx, |input, cx| input.focus(window, cx));
                        cx.notify();
                    })),
            )
            .child(
                Button::new("settings-keep")
                    .small()
                    .label(language.text("Keep changes", "Behold endringer"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.preview = Default::default();
                        this.active_search()
                            .update(cx, |input, cx| input.focus(window, cx));
                        cx.notify();
                    })),
            )
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.studio_settings(cx).unwrap_or_default();
        let language = settings.language;
        if std::mem::take(&mut self.nav.focus_control) {
            // The input immediately precedes the controls in tab order. Wait
            // until the destination has actually mounted before focusing it.
            let handle = self.active_search().focus_handle(cx);
            window.on_next_frame(move |window, cx| {
                if handle.is_focused(window) {
                    window.focus_next(cx);
                }
            });
        }
        v_flex()
            .size_full()
            .gap_2()
            .pb_2()
            .when(
                self.nav
                    .page
                    .is_none_or(|page| page.has_scope_selector(&settings)),
                |view| view.child(self.scope_bar(language, cx)),
            )
            .when(self.nav.page.is_none(), |view| {
                view.child(
                    h_flex()
                        .h(px(28.))
                        .px_1()
                        .justify_between()
                        .child(div().text_label().font_semibold().child(
                            if self.nav.search.read(cx).value().is_empty() {
                                language.text("Categories", "Kategorier")
                            } else {
                                language.text("Results", "Treff")
                            },
                        ))
                        .child(
                            div()
                                .text_caption()
                                .text_color(cx.theme().muted_foreground)
                                .child(
                                    language.text(
                                        "Changes save immediately",
                                        "Endringer lagres straks",
                                    ),
                                ),
                        ),
                )
            })
            .when_some(self.nav.page, |view, page| {
                let category = page.category();
                view.child(
                    h_flex()
                        .w_full()
                        .gap_1()
                        .min_h(px(28.))
                        .flex_wrap()
                        .child(
                            Button::new("settings-back")
                                .small()
                                .ghost()
                                .icon(IconName::ChevronLeft)
                                .label(if self.nav.search.read(cx).value().is_empty() {
                                    language.text("Categories", "Kategorier")
                                } else {
                                    language.text("Results", "Treff")
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.navigate(None, window, cx)
                                })),
                        )
                        .when(matches!(page, Target::Category(_)), |row| {
                            row.child(
                                div()
                                    .text_label()
                                    .font_semibold()
                                    .child(category.label(language)),
                            )
                        })
                        .when(!matches!(page, Target::Category(_)), |row| {
                            row.child(
                                Button::new("show-category")
                                    .small()
                                    .ghost()
                                    .label(category.label(language))
                                    .accessibility_label(format!(
                                        "{} {}",
                                        language.text("Show", "Vis"),
                                        category.label(language)
                                    ))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.navigate(Some(Target::Category(category)), window, cx);
                                    })),
                            )
                        }),
                )
            })
            .child(
                div()
                    .w_full()
                    .capture_action(cx.listener(Self::open_selected))
                    .when(!self.filtering_shortcuts(), |view| {
                        view.capture_action(
                            cx.listener(|this, _: &MoveUp, _, cx| this.move_selection(-1, cx)),
                        )
                        .capture_action(
                            cx.listener(|this, _: &MoveDown, _, cx| this.move_selection(1, cx)),
                        )
                    })
                    .child(
                        Input::new(self.active_search())
                            .aria_label(if self.filtering_shortcuts() {
                                language.text("Search shortcuts", "Søk etter snarveier")
                            } else {
                                search_prompt(language)
                            })
                            .prefix(Icon::new(IconName::Search).size_4())
                            .cleanable(true)
                            .w_full(),
                    ),
            )
            .child(match self.nav.page {
                Some(page) => self
                    .controls(page, &settings, window, cx)
                    .into_any_element(),
                None => self.results(language, cx).into_any_element(),
            })
            .when(self.filtering_shortcuts(), |view| {
                view.child(self.shortcut_footer(language, cx))
            })
            .when(self.preview.active(), |view| {
                view.child(self.preview_bar(language, cx))
            })
    }
}
