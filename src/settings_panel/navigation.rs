//! Search and navigation are local to the settings window. Entries only
//! identify destinations, so finding a shortcut never dispatches its command.
use super::*;
use crate::accessibility::{
    arrows_came_to, ActionExt, KeyboardScroll, KeyboardStopExt as _, Settled,
};
use crate::actions::{CloseTab, OpenSettings};
use crate::windows::{leave_settings, show_ring};
use gpui_kit::assets::IconName;
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::input::{Enter, MoveDown, MoveUp};
use gpui_kit::component::{tab::Tab, Icon, TitleBar};

/// Width of the category column at the ordinary interface size. It grows with
/// the text, but leaves a small window two thirds for the page. A name that
/// has no room for one line there takes two.
const CATEGORIES: f32 = 200.;
const CATEGORIES_SHARE: f32 = 0.32;

pub(super) struct Navigation {
    pub search: Entity<InputState>,
    /// The page on the right. `None` while the search results are listed.
    pub page: Option<Target>,
    /// The category that returns when the search is cleared.
    last: Category,
    /// The search text that produced `results`.
    query: String,
    pub(super) results: Vec<Target>,
    pub(super) selected: usize,
    pub(super) scroll: KeyboardScroll,
    results_scroll: KeyboardScroll,
    categories_scroll: KeyboardScroll,
    focus_control: bool,
    /// Marks where the page begins in tab order.
    pub(super) pane: FocusHandle,
}

impl Navigation {
    pub fn new(search: Entity<InputState>, pane: FocusHandle) -> Self {
        Self {
            search,
            page: Some(Target::Category(Category::General)),
            last: Category::General,
            query: String::new(),
            results: Vec::new(),
            selected: 0,
            scroll: Default::default(),
            results_scroll: Default::default(),
            categories_scroll: Default::default(),
            focus_control: false,
            pane,
        }
    }

    /// The row the arrows came to may go with what is listed.
    fn leave_row(&self, cx: &mut App) {
        self.search
            .update(cx, |field, cx| field.clear_active_row(cx));
    }
}

fn category_icon(category: Category) -> IconName {
    match category {
        Category::General => IconName::Settings,
        Category::Appearance => IconName::Palette,
        Category::Typography => IconName::Type,
        Category::Editor => IconName::SquarePen,
        Category::Workspace => IconName::LayoutDashboard,
        Category::Panels => IconName::PanelLeft,
        Category::Toolbars => IconName::PanelTop,
        Category::Files => IconName::Folder,
        Category::Notes => IconName::CalendarDays,
        Category::Shortcuts => IconName::Keyboard,
        Category::Extensions => IconName::Blocks,
        Category::Terminal => IconName::Terminal,
    }
}

pub(super) fn search_prompt(language: Language) -> &'static str {
    language.text("Search settings…", "Søk i innstillinger…")
}

fn scope_tabs(language: Language, name: &str, show_app: bool) -> TabBar {
    let app = language.text("App defaults", "Standardvalg");
    let vault = language.text("This vault", "Dette hvelvet");
    let choices = [(vault, format!("{vault} · {name}")), (app, app.to_owned())];
    TabBar::new("settings-scope")
        .segmented()
        .selected_index(usize::from(show_app))
        .children(choices.into_iter().enumerate().map(|(ix, (label, name))| {
            Tab::new()
                .debug_selector(|| format!("choice:{name}"))
                .label(label)
                .aria_label(name)
                .when(ix == usize::from(show_app), |tab| tab.font_semibold())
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
        self.hotkey_notice = None;
        self.preview = Default::default();
        self.other_preview = Default::default();
        self.hosted.clear();
        self.sync_settings(settings, Refresh::Scope, window, cx);
        self.nav
            .search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.nav.query.clear();
        self.nav.results.clear();
        match target {
            Some(target) => self.navigate(Some(target), window, cx),
            // Open on the first page with the search field ready.
            None => self.show(Target::Category(Category::General), window, cx),
        }
    }

    /// Edit the app defaults, or this vault's own choices. `effective` is
    /// what the window uses now.
    fn set_scope(
        &mut self,
        app_defaults: bool,
        effective: &Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.app_defaults == app_defaults {
            return;
        }
        self.app_defaults = app_defaults;
        // Pages that read their values once start again in the new scope.
        self.hosted.clear();
        std::mem::swap(&mut self.preview, &mut self.other_preview);
        self.recording = None;
        self.hotkey_notice = None;
        let values = self.control_values(effective, cx);
        self.sync_settings(&values, Refresh::Scope, window, cx);
        if self.nav.page.is_none() {
            self.refresh_results(cx);
        }
    }

    /// Text that is still being typed is for the scope on screen.
    pub(super) fn choose_scope(
        &mut self,
        app_defaults: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.app_defaults == app_defaults {
            return;
        }
        self.commit_typed(window, cx);
        self.focus_search(window, cx);
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let settings = workspace.read(cx).settings().clone();
        self.set_scope(app_defaults, &settings, window, cx);
    }

    /// The window is already open. It keeps its scope and what can still be
    /// cancelled, and without a target its page too.
    pub(crate) fn reopen(
        &mut self,
        target: Option<Target>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            Some(target) => {
                self.clear_search(window, cx);
                self.navigate(Some(target), window, cx);
            }
            None => {
                self.focus_search(window, cx);
                // What is typed next replaces an earlier search.
                self.active_search()
                    .update(cx, |input, cx| input.select_all(window, cx));
            }
        }
    }

    pub(crate) fn focus_search(&self, window: &mut Window, cx: &mut App) {
        self.active_search()
            .update(cx, |input, cx| input.focus(window, cx));
    }

    /// Bring the keyboard back to this page if it is nowhere on it.
    pub(crate) fn keep_focus(&self, window: &mut Window, cx: &mut App) {
        if !self.focus.contains_focused(window, cx) {
            self.focus_search(window, cx);
        }
    }

    fn searching(&self) -> bool {
        !self.nav.query.is_empty()
    }

    pub(super) fn categories(&self) -> Vec<Category> {
        Category::ALL
            .iter()
            .copied()
            .filter(|&category| Target::Category(category).available(&self.settings_cache))
            .collect()
    }

    /// Where an empty search leaves you.
    fn home(&self) -> Target {
        let last = Target::Category(self.nav.last);
        if last.available(&self.settings_cache) {
            last
        } else {
            Target::Category(Category::General)
        }
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.nav.query.is_empty() {
            self.nav.query.clear();
            self.nav.results.clear();
            self.nav
                .search
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    /// Show a page and move the keyboard to its first control.
    pub(super) fn navigate(
        &mut self,
        page: Option<Target>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_page(page, true, window, cx);
    }

    /// Show a page and leave the keyboard where it is.
    pub(super) fn show(&mut self, page: Target, window: &mut Window, cx: &mut Context<Self>) {
        self.set_page(Some(page), false, window, cx);
    }

    fn set_page(
        &mut self,
        page: Option<Target>,
        enter: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.recording = None;
        self.expanded_shortcut = None;
        self.choosing_spell_languages = false;
        if !self.spell_language_search.read(cx).value().is_empty() {
            self.spell_language_search
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        let page = page.or_else(|| (!self.searching()).then(|| self.home()));
        if let Some(page) = page {
            self.nav.last = page.category();
        }
        if self.nav.page != page {
            // Hosted pages read the settings when they are made. Make them
            // again on the next visit so they never show an older choice.
            self.hosted.clear();
        }
        self.nav.page = page;
        self.nav.leave_row(cx);
        self.nav.focus_control = enter && page.is_some() && !self.filtering_shortcuts();
        self.nav.scroll.set_offset(Point::default());
        if page.is_none() {
            self.update_results(cx);
        } else if self.filtering_shortcuts() {
            self.hotkey_search
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        if enter || page.is_none() {
            self.active_search().update(cx, |input, cx| {
                input.focus(window, cx);
                if page.is_none() {
                    input.select_all(window, cx);
                }
            });
        } else {
            self.nav
                .search
                .update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    /// The search field changed. Setting the same text again changes nothing.
    pub(super) fn search_changed(&mut self, cx: &mut Context<Self>) {
        if self.nav.search.read(cx).value().trim() != self.nav.query {
            self.refresh_results(cx);
        }
    }

    pub(super) fn refresh_results(&mut self, cx: &mut Context<Self>) {
        self.nav.selected = 0;
        self.nav.leave_row(cx);
        self.nav.results_scroll.set_offset(Point::default());
        self.update_results(cx);
    }

    fn update_results(&mut self, cx: &mut Context<Self>) {
        let query = self.nav.search.read(cx).value().trim().to_string();
        self.nav.results = if query.is_empty() {
            Vec::new()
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
        self.nav.page = if query.is_empty() {
            // An empty field lists nothing, so the page stays or comes back.
            Some(
                self.nav
                    .page
                    .filter(|page| page.available(&self.settings_cache))
                    .unwrap_or_else(|| self.home()),
            )
        } else {
            None
        };
        self.nav.query = query;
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

    fn move_selection(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !self.searching() {
            // With nothing typed the arrows walk the categories.
            let categories = self.categories();
            let current = self.nav.page.map_or(self.nav.last, Target::category);
            let at = categories.iter().position(|&c| c == current).unwrap_or(0) as isize;
            let next = (at + delta).rem_euclid(categories.len() as isize) as usize;
            self.show(Target::Category(categories[next]), window, cx);
            self.nav.categories_scroll.scroll_to_item(next);
            let row = [
                "settings-categories".into(),
                ("settings-category", next).into(),
            ];
            arrows_came_to("settings", row, window, cx);
            return;
        }
        if self.nav.page.is_some() {
            self.update_results(cx);
        }
        let len = self.nav.results.len();
        if len > 0 {
            self.nav.selected =
                (self.nav.selected as isize + delta).rem_euclid(len as isize) as usize;
            self.nav.results_scroll.scroll_to_item(self.nav.selected);
            let row = [
                "settings-pane".into(),
                "settings-results".into(),
                ("settings-result", self.nav.selected).into(),
            ];
            arrows_came_to("settings", row, window, cx);
            cx.notify();
        }
    }

    fn results(&self, language: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let root = self.shortcut_root();
        let colors = cx.theme().colors;
        let metrics = crate::workspace_design::Metrics::get(cx);
        let none = language.text(
            "No matching settings or shortcuts. Try a different search.",
            "Ingen treff i innstillinger eller snarveier. Prøv et annet søk.",
        );
        let found = match self.nav.results.len() {
            0 => none.to_owned(),
            1 => language.text("1 result", "1 treff").to_owned(),
            many => language.pick(format!("{many} results"), format!("{many} treff")),
        };
        v_flex()
            .id("settings-results")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.nav.results_scroll)
            .gap_0p5()
            .px_3()
            .py_3()
            .when(self.nav.results.is_empty(), |view| {
                view.child(div().text_label().p_2().child(none))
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
                        let keys = match target {
                            Target::Shortcut(spec) => Some(
                                hotkeys::shortcut_for(cx, root.as_deref(), spec.id)
                                    .map(|key| catalog::key_label(&key)),
                            ),
                            _ => None,
                        };
                        let hint = match &keys {
                            Some(Some(keys)) => keys.clone(),
                            Some(None) => language.text("Unbound", "Ikke tilordnet").into(),
                            None if group == name => String::new(),
                            None => group.to_string(),
                        };
                        // A command without keys stays quiet. Its name still says so.
                        let shown = if matches!(keys, Some(None)) {
                            "–".to_string()
                        } else {
                            hint.clone()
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
                                    .child(shown),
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
                            _ => return row.keyboard_stop(),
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
                            .keyboard_stop()
                    }),
            )
            // After the rows, which are scrolled to by their number.
            .child(Settled::new("settings-found", found))
            .follows_keyboard(&self.nav.results_scroll)
    }

    /// Which values the page edits. A window without a vault has one answer.
    fn scope_bar(&self, language: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let app = language.text("App defaults", "Standardvalg");
        let caption = |text: String| {
            div()
                .min_w_0()
                .truncate()
                .text_caption()
                .text_color(cx.theme().muted_foreground)
                .child(text)
        };
        // The name gives way, never the choice beside it.
        let bar = h_flex().min_w_0().ml_auto().gap_2();
        let Some(root) = &self.settings_cache.last_vault else {
            return bar.child(caption(app.into()));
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
        let tabs = scope_tabs(language, &name, self.app_defaults).on_click(
            cx.listener(|this, &ix: &usize, window, cx| this.choose_scope(ix == 1, window, cx)),
        );
        bar.child(caption(target).max_w(px(180.)))
            .child(div().flex_none().child(tabs))
    }

    /// The window is about to go, by any of its own controls.
    pub(crate) fn prepare_to_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_typed(window, cx);
        leave_settings(window, cx);
    }

    pub(super) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prepare_to_close(window, cx);
        window.remove_window();
    }

    /// Escape first takes off a palette that is tried on, then closes.
    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        let ended = self
            .workspace
            .update(cx, |ws, cx| ws.end_try_on(cx))
            .unwrap_or_default();
        if !ended {
            self.close(window, cx);
        }
    }

    /// Named by the vault, to tell the Settings of two workspaces apart.
    fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = crate::workspace_design::Metrics::get(cx);
        TitleBar::new()
            // The bar's own background is a gradient.
            .bg(cx.theme().title_bar)
            .h(metrics.title_height())
            .border_0()
            .on_close_window({
                let view = cx.entity();
                move |_, window, cx| view.update(cx, |view, cx| view.close(window, cx))
            })
            .child(
                div()
                    .id("settings-title")
                    .role(Role::Heading)
                    .aria_label(self.title.clone())
                    .min_w_0()
                    .truncate()
                    .text_label()
                    .font_semibold()
                    .child(self.title.clone()),
            )
    }

    /// The left column: search on top, then every category.
    fn sidebar(
        &self,
        language: Language,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors;
        // The focus ring has its room from the start, so a name never wraps
        // differently when the keyboard reaches it.
        let inset = window.rem_size() * 0.5 - px(2.);
        let metrics = crate::workspace_design::Metrics::get(cx);
        let current = self.nav.page.map(Target::category);
        let radius = cx.theme().radius;
        v_flex()
            .debug_selector(|| "settings-sidebar".into())
            .w(rems(CATEGORIES / 13.))
            .min_w(px(CATEGORIES))
            .max_w(relative(CATEGORIES_SHARE))
            .flex_none()
            .h_full()
            .bg(colors.sidebar)
            .border_r_1()
            .border_color(colors.border)
            .child(
                div()
                    .px_2()
                    .pt_3()
                    .pb_2()
                    .capture_action(cx.listener(Self::open_selected))
                    .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                        this.move_selection(-1, window, cx)
                    }))
                    .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                        this.move_selection(1, window, cx)
                    }))
                    .child(
                        Input::new(&self.nav.search)
                            .aria_label(search_prompt(language))
                            .prefix(Icon::new(IconName::Search).size_4())
                            .cleanable(true)
                            .w_full(),
                    ),
            )
            .child(
                v_flex()
                    .id("settings-categories")
                    .role(Role::TabList)
                    .aria_label(language.text("Settings pages", "Innstillingssider"))
                    .debug_selector(|| "settings-categories".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.nav.categories_scroll)
                    .px_2()
                    .gap_0p5()
                    .children(
                        self.categories()
                            .into_iter()
                            .enumerate()
                            .map(|(ix, category)| {
                                let name = category.label(language);
                                let selected = current == Some(category);
                                h_flex()
                                    .id(("settings-category", ix))
                                    .named_action(name, colors.ring)
                                    // A button is not told as selected.
                                    .role(Role::Tab)
                                    .aria_selected(selected)
                                    .w_full()
                                    .min_h(metrics.row)
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .border_2()
                                    .border_color(transparent_black())
                                    .px(inset)
                                    .gap_2()
                                    .rounded(radius)
                                    .text_label()
                                    .when(selected, |row| {
                                        row.bg(colors.muted_foreground.opacity(0.16))
                                            .text_color(colors.foreground)
                                            .font_medium()
                                    })
                                    .when(!selected, |row| {
                                        row.text_color(colors.muted_foreground).hover(move |s| {
                                            s.bg(colors.muted_foreground.opacity(0.08))
                                                .text_color(colors.foreground)
                                        })
                                    })
                                    .child(
                                        Icon::new(category_icon(category)).size_3p5().flex_none(),
                                    )
                                    .child(
                                        div()
                                            .debug_selector(|| format!("category:{name}"))
                                            .flex_1()
                                            .min_w_0()
                                            .line_height(relative(1.25))
                                            .child(name),
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.clear_search(window, cx);
                                        this.navigate(Some(Target::Category(category)), window, cx);
                                    }))
                                    .keyboard_stop()
                            }),
                    )
                    .follows_keyboard(&self.nav.categories_scroll),
            )
            .child(
                div()
                    .debug_selector(|| "settings-saved".into())
                    .flex_none()
                    .px_4()
                    .py_2()
                    .text_caption()
                    .text_color(colors.muted_foreground)
                    .child(language.text("Changes save immediately", "Endringer lagres straks")),
            )
    }

    /// Names the page and says whose values it edits.
    fn header(
        &self,
        settings: &Settings,
        language: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let page = self.nav.page;
        let muted = cx.theme().muted_foreground;
        let heading = |label: SharedString| {
            div()
                .id("settings-page")
                .debug_selector(|| "settings-page".into())
                .role(Role::Heading)
                .aria_label(label.clone())
                .min_w_0()
                .truncate()
                .font_semibold()
                .child(label)
        };
        let mut title = h_flex().flex_auto().min_w_0().gap_1().items_center();
        match page {
            None => {
                title = title.child(
                    div()
                        .font_semibold()
                        .child(language.text("Results", "Treff")),
                );
            }
            Some(page) => {
                let category = page.category();
                if self.searching() {
                    title = title.child(
                        Button::new("settings-back")
                            .small()
                            .ghost()
                            .icon(IconName::ChevronLeft)
                            .label(language.text("Results", "Treff"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.navigate(None, window, cx)),
                            ),
                    );
                }
                // Toolbars is a category with one page of the same name.
                if page.label(language) == category.label(language) {
                    title = title.child(heading(category.label(language).into()));
                } else {
                    title = title
                        .child(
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
                                    this.clear_search(window, cx);
                                    this.navigate(Some(Target::Category(category)), window, cx);
                                })),
                        )
                        .child(
                            Icon::new(IconName::ChevronRight)
                                .size_3p5()
                                .text_color(muted),
                        )
                        .child(heading(page.label(language).into()));
                }
            }
        }
        // The scope moves below the page's name when both do not fit.
        h_flex()
            .w_full()
            .min_h(px(46.))
            .flex_none()
            .flex_wrap()
            .pl_5()
            .pr_3()
            .py_1()
            .gap_x_3()
            .gap_y_1()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(title)
            .when(
                page.is_none_or(|page| page.has_scope_selector(settings)),
                |header| header.child(self.scope_bar(language, cx)),
            )
    }

    /// Take back what this visit changed that can be seen.
    pub(super) fn cancel_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(root), Some(ws)) = (self.shortcut_root(), self.workspace.upgrade()) {
            let mut app = cx.global::<WindowManager>().settings.clone();
            if self.preview.restore_vault(&mut app, &root)
                && !ws.update(cx, |ws, cx| ws.save_app_defaults(app, cx))
            {
                return;
            }
        }
        let preview = std::mem::take(&mut self.preview);
        self.apply_patch(cx, |s| preview.restore(s), window, false);
        self.preview = Default::default();
        self.focus_search(window, cx);
        cx.notify();
    }

    fn preview_bar(&self, language: Language, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .w_full()
            .flex_wrap()
            .justify_end()
            .gap_2()
            .px_5()
            .py_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                Button::new("settings-cancel-preview")
                    .small()
                    .ghost()
                    .label(language.text("Cancel preview", "Avbryt forhåndsvisning"))
                    .on_click(cx.listener(|this, _, window, cx| this.cancel_preview(window, cx))),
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

/// Step from the edge of the page to its first control. A hosted page mounts
/// a frame or two after it is asked for, and stepping past an empty page
/// would wrap around to the categories. Hold the keyboard on the
/// page until there is a control to give it to. A row of choices is a stop
/// from its second frame, so once something is `there`, step again after it.
fn enter_page(pane: FocusHandle, tries: u8, there: bool, window: &mut Window, cx: &mut App) {
    pane.focus(window, cx);
    window.focus_next(cx);
    let found = pane.contains_focused(window, cx) && !pane.is_focused(window);
    if found && (there || tries == 0) {
        return;
    }
    pane.focus(window, cx);
    if tries > 0 {
        window.on_next_frame(move |window, cx| {
            if pane.is_focused(window) {
                enter_page(pane, tries - 1, found, window, cx);
            }
        });
        window.refresh();
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.studio_settings(cx).unwrap_or_default();
        let language = settings.language;
        // A segmented control marks its choice where the words were last time.
        // When they change, draw once more. Nothing else would do it in a
        // window that is not in front.
        let words = (language, window.rem_size());
        if self.words.replace(words).is_some_and(|last| last != words) {
            let view = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(view));
        }
        if std::mem::take(&mut self.nav.focus_control) {
            // Wait until the page has mounted, then step from its edge to the
            // first control. The categories sit between the search and the page.
            let search = self.active_search().focus_handle(cx);
            let pane = self.nav.pane.clone();
            // The shortcut filter is the first control of its own page, so
            // the step starts from the filter and lands on the first command.
            let filter = self.filtering_shortcuts();
            window.on_next_frame(move |window, cx| {
                if !search.is_focused(window) {
                    return;
                }
                if filter {
                    window.focus_next(cx);
                } else {
                    enter_page(pane, 4, false, window, cx);
                }
            });
        }
        let page = self
            .nav
            .page
            .map_or(language.text("Results", "Treff"), |page| {
                page.label(language)
            });
        let pane = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.header(&settings, language, cx))
            .child(
                v_flex()
                    .id("settings-pane")
                    // It holds the keyboard until the page has a control.
                    .role(Role::Group)
                    .aria_label(page)
                    .track_focus(&self.nav.pane)
                    .flex_1()
                    .min_h_0()
                    .when(self.filtering_shortcuts(), |view| {
                        view.child(
                            div()
                                .px_5()
                                .pt_3()
                                .capture_action(cx.listener(Self::open_selected))
                                .child(
                                    Input::new(&self.hotkey_search)
                                        .aria_label(
                                            language
                                                .text("Search shortcuts", "Søk etter snarveier"),
                                        )
                                        .prefix(Icon::new(IconName::Search).size_4())
                                        .cleanable(true)
                                        .w_full(),
                                ),
                        )
                    })
                    .child(match self.nav.page {
                        Some(page) => self
                            .controls(page, &settings, window, cx)
                            .into_any_element(),
                        None => self.results(language, cx).into_any_element(),
                    }),
            )
            .when(self.filtering_shortcuts(), |view| {
                view.child(self.shortcut_footer(language, cx).px_5())
            })
            .when(self.preview.active(), |view| {
                view.child(self.preview_bar(language, cx))
            });
        // Behind this window the workspace may not be seen.
        let message = window
            .is_window_active()
            .then(|| self.workspace.update(cx, |ws, cx| ws.settings_message(cx)))
            .and_then(|message| message.ok()?);
        v_flex()
            .id("settings")
            .role(Role::Group)
            .aria_label(self.title.clone())
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .track_focus(&self.focus)
            .key_context("RistaSettings")
            .when(self.by_key, |root| {
                // Windows and Wayland tell a window where the pointer rests as
                // if it had moved there, and the ring would go.
                root.capture_key_down(cx.listener(|this, _, _, _| this.by_key = false))
                    .capture_any_mouse_down(cx.listener(|this, _, _, _| this.by_key = false))
                    .on_mouse_move(cx.listener(|this, _, window, cx| {
                        if std::mem::take(&mut this.by_key) {
                            window.defer(cx, show_ring);
                        }
                    }))
            })
            // A shortcut being recorded may be one of these.
            .when(self.recording.is_none(), |root| {
                root.on_action(cx.listener(Self::cancel))
                    .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.close(window, cx)))
                    .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                        this.focus_search(window, cx)
                    }))
            })
            .child(self.title_bar(cx))
            .child(
                h_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .child(self.sidebar(language, window, cx))
                    .child(pane),
            )
            .children(message)
    }
}
