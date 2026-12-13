//! Settings sheet — segmented controls and switches, applied live.
mod catalog;
mod navigation;
mod preview;
mod toolbars;

pub(crate) use catalog::{entries, key_label, Target};
use catalog::{Category, Setting};
use navigation::{search_prompt, Navigation};
use preview::{sync_text, Preview};

use crate::app::Workspace;
use crate::hotkeys::{self, CommandSpec, HotkeyNotice};
use crate::settings::{
    Appearance, GraphColors, Language, Period, PropertiesVisibility, Settings, ViewMode,
    EDITOR_FONTS,
};
use crate::spellcheck;
use crate::theme;
use gpui_kit::base::StyledExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::component::Disableable;
use gpui_kit::component::Sizable;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, IndexPath};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

pub struct SettingsView {
    nav: Navigation,
    preview: Preview,
    terminal_font_input: Entity<InputState>,
    terminal_size_input: Entity<InputState>,
    terminal_shell_input: Entity<InputState>,
    workspace: WeakEntity<Workspace>,
    hotkey_search: Entity<InputState>,
    spell_language_search: Entity<InputState>,
    installed_spell_languages: Vec<String>,
    capture_focus: FocusHandle,
    recording: Option<String>,
    hotkey_notice: Option<HotkeyNotice>,
    font_select: Entity<SelectState<SearchableVec<String>>>,
    font_size_select: Entity<SelectState<SearchableVec<String>>>,
    ui_size_select: Entity<SelectState<SearchableVec<String>>>,
    tab_size_select: Entity<SelectState<SearchableVec<String>>>,
    dark_theme_select: Entity<SelectState<SearchableVec<String>>>,
    light_theme_select: Entity<SelectState<SearchableVec<String>>>,
    theme_write_failed: bool,
    snippets_folder_failed: bool,
    folder_failed: Option<Setting>,
    attachments_input: Entity<InputState>,
    templates_input: Entity<InputState>,
    daily_dir_input: Entity<InputState>,
    daily_format_input: Entity<InputState>,
    unique_dir_input: Entity<InputState>,
    unique_format_input: Entity<InputState>,
    /// Folder and format inputs for the weekly … yearly notes.
    periodic_inputs: Vec<(Period, Entity<InputState>, Entity<InputState>)>,
    settings_cache: Settings,
    _subscriptions: Vec<Subscription>,
}

const FONT_SIZES: &[&str] = &[
    "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24", "25",
    "26", "27", "28",
];
const UI_SIZES: &[&str] = &["11", "12", "13", "14", "15", "16"];
const TAB_SIZES: &[&str] = &["2", "4", "8"];

impl SettingsView {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        settings: &Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = settings.clone();
        let installed_spell_languages = spellcheck::available_languages();
        let hotkey_search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(
                settings
                    .language
                    .text("Search shortcuts…", "Søk etter snarveier…"),
            )
        });
        let spell_language_search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(
                settings
                    .language
                    .text("Search installed languages…", "Søk i installerte språk…"),
            )
        });
        let capture_focus = cx.focus_handle();
        let terminal_font_input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(settings.terminal_font.clone(), window, cx);
            input
        });
        let terminal_size_input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(settings.terminal_font_size.to_string(), window, cx);
            input
        });
        let terminal_shell_input = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder("$SHELL");
            input.set_value(settings.terminal_shell.clone(), window, cx);
            input
        });

        let dark_theme_select =
            Self::theme_select(ThemeMode::Dark, &settings.dark_theme, window, cx);
        let light_theme_select =
            Self::theme_select(ThemeMode::Light, &settings.light_theme, window, cx);

        let mut families = cx.text_system().all_font_names();
        families.extend(EDITOR_FONTS.iter().map(|name| name.to_string()));
        families.push(settings.editor_font_family.clone());
        families.sort();
        families.dedup();
        let font_ix = families
            .iter()
            .position(|f| *f == settings.editor_font_family)
            .unwrap_or(0);
        let font_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(families),
                Some(IndexPath::new(font_ix)),
                window,
                cx,
            )
        });
        let size_ix = FONT_SIZES
            .iter()
            .position(|s| s.parse::<f32>().ok() == Some(settings.editor_font_size))
            .unwrap_or(4);
        let font_size_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(FONT_SIZES.iter().map(|s| s.to_string()).collect::<Vec<_>>()),
                Some(IndexPath::new(size_ix)),
                window,
                cx,
            )
        });
        let ui_ix = UI_SIZES
            .iter()
            .position(|s| s.parse::<f32>().ok() == Some(settings.ui_font_size))
            .unwrap_or(2);
        let ui_size_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(UI_SIZES.iter().map(|s| s.to_string()).collect::<Vec<_>>()),
                Some(IndexPath::new(ui_ix)),
                window,
                cx,
            )
        });
        let tab_ix = TAB_SIZES
            .iter()
            .position(|s| s.parse::<usize>().ok() == Some(settings.tab_size))
            .unwrap_or(1);
        let tab_size_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(TAB_SIZES.iter().map(|s| s.to_string()).collect::<Vec<_>>()),
                Some(IndexPath::new(tab_ix)),
                window,
                cx,
            )
        });
        let attachments_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("attachments");
            state.set_value(settings.attachments_dir.clone(), window, cx);
            state
        });
        let templates_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("templates");
            state.set_value(settings.templates_dir.clone(), window, cx);
            state
        });
        let daily_dir_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("vault root");
            state.set_value(settings.daily_dir.clone(), window, cx);
            state
        });
        let daily_format_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("YYYY-MM-DD");
            state.set_value(settings.daily_format.clone(), window, cx);
            state
        });
        let unique_dir_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("vault root");
            state.set_value(settings.unique_note_dir.clone(), window, cx);
            state
        });
        let unique_format_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("YYYYMMDDHHmm");
            state.set_value(settings.unique_note_format.clone(), window, cx);
            state
        });

        let periodic_inputs: Vec<_> = [Period::Week, Period::Month, Period::Quarter, Period::Year]
            .into_iter()
            .map(|period| {
                let (dir, format) = settings.period(period);
                let (dir, format) = (dir.to_string(), format.to_string());
                let dir_input = cx.new(|cx| {
                    let mut state = InputState::new(window, cx).placeholder("vault root");
                    state.set_value(dir, window, cx);
                    state
                });
                let format_input = cx.new(|cx| {
                    let mut state = InputState::new(window, cx);
                    state.set_value(format, window, cx);
                    state
                });
                (period, dir_input, format_input)
            })
            .collect();

        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(search_prompt(settings.language)));
        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(
            &search,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.refresh_results(cx),
                InputEvent::PressEnter { .. } => this.open_selected(window, cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &hotkey_search,
            window,
            |_this, _state, _event: &InputEvent, _window, cx| cx.notify(),
        ));
        subs.push(cx.subscribe_in(
            &spell_language_search,
            window,
            |_this, _state, _event: &InputEvent, _window, cx| cx.notify(),
        ));
        // A pair created in another window is available here too, even if
        // this vault keeps its own light and dark selections.
        subs.push(cx.observe_global_in::<theme::ThemeCatalog>(window, Self::refresh_palettes));
        for (period, dir_input, format_input) in &periodic_inputs {
            let period = *period;
            subs.push(cx.subscribe_in(
                dir_input,
                window,
                move |this, state, event: &InputEvent, window, cx| {
                    if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        return;
                    }
                    let dir = state.read(cx).value().trim().to_string();
                    if !is_vault_relative(&dir) {
                        return;
                    }
                    this.update_setting(cx, |s| *s.period_mut(period).0 = dir, window);
                },
            ));
            subs.push(cx.subscribe_in(
                format_input,
                window,
                move |this, state, event: &InputEvent, window, cx| {
                    if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        return;
                    }
                    let format = state.read(cx).value().trim().to_string();
                    if format.is_empty() {
                        return;
                    }
                    this.update_setting(cx, |s| *s.period_mut(period).1 = format, window);
                },
            ));
        }
        for (input, kind) in [
            (&terminal_font_input, 0),
            (&terminal_size_input, 1),
            (&terminal_shell_input, 2),
        ] {
            subs.push(cx.subscribe_in(
                input,
                window,
                move |this, input, event: &InputEvent, window, cx| {
                    if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        return;
                    }
                    let value = input.read(cx).value().trim().to_string();
                    this.update_setting(
                        cx,
                        |s| match kind {
                            0 => {
                                s.terminal_font = if value.is_empty() {
                                    Settings::default().terminal_font
                                } else {
                                    value
                                }
                            }
                            1 => {
                                if let Ok(size) = value.parse::<f32>() {
                                    if size.is_finite() {
                                        s.terminal_font_size = size.clamp(10., 24.);
                                    }
                                }
                            }
                            _ => s.terminal_shell = value,
                        },
                        window,
                    );
                },
            ));
        }
        for (select, dark) in [(&dark_theme_select, true), (&light_theme_select, false)] {
            subs.push(cx.subscribe_in(
                select,
                window,
                move |this, _, event: &SelectEvent<SearchableVec<String>>, window, cx| {
                    if let SelectEvent::Confirm(Some(name)) = event {
                        this.update_setting(
                            cx,
                            |s| {
                                if dark {
                                    s.dark_theme = name.clone();
                                } else {
                                    s.light_theme = name.clone();
                                }
                            },
                            window,
                        );
                    }
                },
            ));
        }
        subs.push(cx.subscribe_in(
            &font_select,
            window,
            |this, _e, event: &SelectEvent<SearchableVec<String>>, window, cx| {
                if let SelectEvent::Confirm(Some(font)) = event {
                    this.update_setting(cx, |s| s.editor_font_family = font.to_string(), window);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &font_size_select,
            window,
            |this, _e, event: &SelectEvent<SearchableVec<String>>, window, cx| {
                if let SelectEvent::Confirm(Some(size)) = event {
                    if let Ok(size) = size.parse::<f32>() {
                        this.update_setting(cx, |s| s.editor_font_size = size, window);
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &ui_size_select,
            window,
            |this, _e, event: &SelectEvent<SearchableVec<String>>, window, cx| {
                if let SelectEvent::Confirm(Some(size)) = event {
                    if let Ok(size) = size.parse::<f32>() {
                        this.update_setting(cx, |s| s.ui_font_size = size, window);
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &tab_size_select,
            window,
            |this, _e, event: &SelectEvent<SearchableVec<String>>, window, cx| {
                if let SelectEvent::Confirm(Some(size)) = event {
                    if let Ok(size) = size.parse::<usize>() {
                        this.update_setting(cx, |s| s.tab_size = size, window);
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &attachments_input,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let dir = state.read(cx).value().trim().to_string();
                // Vault-relative only: no absolute paths or traversal.
                if dir.is_empty() || !is_vault_relative(&dir) {
                    return;
                }
                this.update_setting(cx, |s| s.attachments_dir = dir, window);
            },
        ));
        subs.push(cx.subscribe_in(
            &templates_input,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let dir = state.read(cx).value().trim().to_string();
                if dir.is_empty() || !is_vault_relative(&dir) {
                    return;
                }
                this.update_setting(cx, |s| s.templates_dir = dir, window);
            },
        ));
        subs.push(cx.subscribe_in(
            &daily_dir_input,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let dir = state.read(cx).value().trim().to_string();
                if !is_vault_relative(&dir) {
                    return;
                }
                this.update_setting(cx, |s| s.daily_dir = dir, window);
            },
        ));
        subs.push(cx.subscribe_in(
            &daily_format_input,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let fmt = state.read(cx).value().trim().to_string();
                if fmt.is_empty() {
                    return;
                }
                this.update_setting(cx, |s| s.daily_format = fmt, window);
            },
        ));
        subs.push(cx.subscribe_in(
            &unique_dir_input,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let dir = state.read(cx).value().trim().to_string();
                if !is_vault_relative(&dir) {
                    return;
                }
                this.update_setting(cx, |s| s.unique_note_dir = dir, window);
            },
        ));
        subs.push(cx.subscribe_in(
            &unique_format_input,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let fmt = state.read(cx).value().trim().to_string();
                if fmt.is_empty() {
                    return;
                }
                this.update_setting(cx, |s| s.unique_note_format = fmt, window);
            },
        ));

        Self {
            nav: Navigation::new(search),
            preview: Preview::default(),
            terminal_font_input,
            terminal_size_input,
            terminal_shell_input,
            workspace,
            hotkey_search,
            spell_language_search,
            installed_spell_languages,
            capture_focus,
            recording: None,
            hotkey_notice: None,
            dark_theme_select,
            light_theme_select,
            theme_write_failed: false,
            snippets_folder_failed: false,
            folder_failed: None,
            font_select,
            font_size_select,
            ui_size_select,
            tab_size_select,
            attachments_input,
            templates_input,
            daily_dir_input,
            daily_format_input,
            unique_dir_input,
            unique_format_input,
            periodic_inputs,
            settings_cache: settings.clone(),
            _subscriptions: subs,
        }
    }

    pub(crate) fn sync_external_settings(
        &mut self,
        settings: &Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_settings(settings, true, window, cx);
    }

    fn sync_settings(
        &mut self,
        settings: &Settings,
        preserve_edits: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preview.reconcile(settings);
        let previous = &self.settings_cache;
        for (input, old, new) in [
            (
                &self.terminal_font_input,
                previous.terminal_font.as_str(),
                settings.terminal_font.as_str(),
            ),
            (
                &self.terminal_shell_input,
                previous.terminal_shell.as_str(),
                settings.terminal_shell.as_str(),
            ),
            (
                &self.attachments_input,
                previous.attachments_dir.as_str(),
                settings.attachments_dir.as_str(),
            ),
            (
                &self.templates_input,
                previous.templates_dir.as_str(),
                settings.templates_dir.as_str(),
            ),
            (
                &self.daily_dir_input,
                previous.daily_dir.as_str(),
                settings.daily_dir.as_str(),
            ),
            (
                &self.daily_format_input,
                previous.daily_format.as_str(),
                settings.daily_format.as_str(),
            ),
            (
                &self.unique_dir_input,
                previous.unique_note_dir.as_str(),
                settings.unique_note_dir.as_str(),
            ),
            (
                &self.unique_format_input,
                previous.unique_note_format.as_str(),
                settings.unique_note_format.as_str(),
            ),
        ] {
            if sync_text(old, new, input.read(cx).value().as_ref(), preserve_edits) {
                input.update(cx, |input, cx| input.set_value(new.to_string(), window, cx));
            }
        }
        let old_terminal_size = previous.terminal_font_size.to_string();
        let new_terminal_size = settings.terminal_font_size.to_string();
        if sync_text(
            &old_terminal_size,
            &new_terminal_size,
            self.terminal_size_input.read(cx).value().as_ref(),
            preserve_edits,
        ) {
            self.terminal_size_input.update(cx, |input, cx| {
                input.set_value(new_terminal_size, window, cx)
            });
        }
        for (period, directory, format) in &self.periodic_inputs {
            let (old_directory, old_format) = previous.period(*period);
            let (new_directory, new_format) = settings.period(*period);
            for (input, old, new) in [
                (directory, old_directory, new_directory),
                (format, old_format, new_format),
            ] {
                if sync_text(old, new, input.read(cx).value().as_ref(), preserve_edits) {
                    input.update(cx, |input, cx| input.set_value(new.to_string(), window, cx));
                }
            }
        }
        if previous.language != settings.language {
            self.nav.search.update(cx, |input, cx| {
                input.set_placeholder(search_prompt(settings.language), window, cx);
            });
            self.hotkey_search.update(cx, |input, cx| {
                input.set_placeholder(
                    settings
                        .language
                        .text("Search shortcuts…", "Søk etter snarveier…"),
                    window,
                    cx,
                );
            });
            self.spell_language_search.update(cx, |input, cx| {
                input.set_placeholder(
                    settings
                        .language
                        .text("Search installed languages…", "Søk i installerte språk…"),
                    window,
                    cx,
                );
            });
        }
        for (select, old, new) in [
            (
                &self.dark_theme_select,
                &previous.dark_theme,
                &settings.dark_theme,
            ),
            (
                &self.light_theme_select,
                &previous.light_theme,
                &settings.light_theme,
            ),
            (
                &self.font_select,
                &previous.editor_font_family,
                &settings.editor_font_family,
            ),
        ] {
            if old != new
                && select.read(cx).selected_value().map(String::as_str) == Some(old.as_str())
            {
                select.update(cx, |select, cx| {
                    select.set_selected_value(new, window, cx);
                });
            }
        }
        Self::sync_numeric_select(
            &self.font_size_select,
            previous.editor_font_size.to_string(),
            settings.editor_font_size.to_string(),
            FONT_SIZES,
            window,
            cx,
        );
        Self::sync_numeric_select(
            &self.ui_size_select,
            previous.ui_font_size.to_string(),
            settings.ui_font_size.to_string(),
            UI_SIZES,
            window,
            cx,
        );
        Self::sync_numeric_select(
            &self.tab_size_select,
            previous.tab_size.to_string(),
            settings.tab_size.to_string(),
            TAB_SIZES,
            window,
            cx,
        );
        let visibility_changed = previous.toolbar_layout.show_developer_tools
            != settings.toolbar_layout.show_developer_tools;
        self.settings_cache = settings.clone();
        // Cancel preview can restore a writing layout from a developer page.
        if visibility_changed && self.nav.page.is_none_or(|page| !page.available(settings)) {
            self.refresh_results(cx);
        }
        cx.notify();
    }

    fn sync_numeric_select(
        select: &Entity<SelectState<SearchableVec<String>>>,
        previous: String,
        current: String,
        values: &[&str],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if previous == current
            || select
                .read(cx)
                .selected_value()
                .map(ToString::to_string)
                .as_deref()
                != Some(previous.as_str())
        {
            return;
        }
        if let Some(index) = values.iter().position(|value| *value == current) {
            select.update(cx, |select, cx| {
                select.set_selected_index(Some(IndexPath::new(index)), window, cx);
            });
        }
    }

    fn theme_select(
        mode: ThemeMode,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SelectState<SearchableVec<String>>> {
        let names = theme::theme_names(mode, cx);
        let index = names.iter().position(|n| n == name).unwrap_or(0);
        cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(names),
                Some(IndexPath::new(index)),
                window,
                cx,
            )
        })
    }

    pub(crate) fn studio_settings(&self, cx: &App) -> Option<Settings> {
        Some(self.workspace.upgrade()?.read(cx).settings().clone())
    }

    pub(crate) fn use_pair(
        &mut self,
        dark: String,
        light: String,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.update_setting(
            cx,
            |settings| {
                settings.dark_theme = dark;
                settings.light_theme = light;
                settings.appearance = appearance;
            },
            window,
        );
    }

    fn reload_themes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        theme::install_themes(cx);
        self.update_setting(cx, |_| {}, window);
    }

    fn refresh_palettes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ws) = self.workspace.upgrade() else {
            return;
        };
        let settings = ws.read(cx).settings().clone();
        for (select, mode, name) in [
            (
                &self.dark_theme_select,
                ThemeMode::Dark,
                &settings.dark_theme,
            ),
            (
                &self.light_theme_select,
                ThemeMode::Light,
                &settings.light_theme,
            ),
        ] {
            let names = theme::theme_names(mode, cx);
            let index = names.iter().position(|n| n == name).unwrap_or(0);
            select.update(cx, |select, cx| {
                select.set_items(SearchableVec::new(names), window, cx);
                select.set_selected_index(Some(IndexPath::new(index)), window, cx);
            });
        }
        cx.notify();
    }

    fn shortcut_root(&self, cx: &App) -> Option<std::path::PathBuf> {
        self.workspace
            .upgrade()?
            .read(cx)
            .vault_entity()
            .read(cx)
            .root
            .clone()
    }

    fn apply_hotkey_result(&mut self, result: Result<(), HotkeyNotice>, cx: &mut Context<Self>) {
        self.hotkey_notice = result.err();
        self.sync_hotkey_warning(cx);
        cx.notify();
    }

    fn sync_hotkey_warning(&self, cx: &mut Context<Self>) {
        if let Some(workspace) = self.workspace.upgrade() {
            workspace.update(cx, |workspace, cx| workspace.sync_hotkey_warning(cx));
        }
    }

    fn start_hotkey_recording(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.recording = Some(id);
        self.hotkey_notice = None;
        self.capture_focus.focus(window, cx);
        cx.notify();
    }

    fn capture_hotkey(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.recording.clone() else {
            return;
        };
        window.prevent_default();
        cx.stop_propagation();
        if event.is_held {
            return;
        }
        let key = event.keystroke.key.to_lowercase();
        if matches!(
            key.as_str(),
            "shift"
                | "left_shift"
                | "right_shift"
                | "control"
                | "ctrl"
                | "left_control"
                | "right_control"
                | "left_ctrl"
                | "right_ctrl"
                | "alt"
                | "left_alt"
                | "right_alt"
                | "option"
                | "left_option"
                | "right_option"
                | "cmd"
                | "command"
                | "left_command"
                | "right_command"
                | "super"
                | "platform"
                | "function"
                | "fn"
        ) {
            return;
        }
        if matches!(key.as_str(), "escape" | "esc") {
            self.recording = None;
            self.hotkey_notice = None;
            cx.notify();
            return;
        }
        let shortcut = event.keystroke.unparse();
        let root = self.shortcut_root(cx);
        let result = hotkeys::set_binding(cx, root.as_deref(), &id, Some(shortcut));
        self.recording = None;
        self.apply_hotkey_result(result, cx);
    }

    fn shortcut_label(shortcut: Option<&str>, unbound: &str) -> gpui_kit::Div {
        let Some(shortcut) = shortcut else {
            return h_flex().child(div().text_xs().child(unbound.to_string()));
        };
        let keys = shortcut
            .split_whitespace()
            .filter_map(|stroke| Keystroke::parse(stroke).ok())
            .map(Kbd::new)
            .collect::<Vec<_>>();
        if keys.is_empty() {
            h_flex().child(div().text_xs().child(shortcut.to_string()))
        } else {
            h_flex().items_center().gap_1().children(keys)
        }
    }

    fn hotkeys_section(
        &mut self,
        language: Language,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let single = match self.nav.page {
            Some(Target::Shortcut(spec)) => Some(spec),
            _ => None,
        };
        let query = self.hotkey_search.read(cx).value().to_lowercase();
        let commands = if let Some(spec) = single {
            vec![spec]
        } else {
            hotkeys::commands()
                .into_iter()
                .filter(|spec| self.settings_cache.toolbar_layout.allows_command(spec.id))
                .filter(|spec| {
                    query.is_empty()
                        || catalog::shortcut_matches(*spec, &query, hotkeys::shortcut(cx, spec.id))
                })
                .collect()
        };
        let has_commands = !commands.is_empty();
        let unbound = language.text("Unbound", "Ikke tilordnet");
        let mut rows = v_flex()
            .max_h(px(320.))
            .overflow_y_scrollbar()
            .p_1()
            .gap_1();
        for spec in commands {
            rows = rows.child(self.hotkey_row(spec, language, unbound, cx));
        }
        if !has_commands {
            rows = rows.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(language.text("No matching shortcuts", "Ingen snarveier samsvarer")),
            );
        }

        let mut section = if single.is_some() {
            v_flex()
        } else {
            self.shortcut_header(language, cx)
        }
        .child(rows);
        if let Some(notice) = self.hotkey_notice.clone().or_else(|| hotkeys::warning(cx)) {
            section = section.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(notice.message(language)),
            );
        }
        div()
            .id("hotkeys-capture-root")
            .track_focus(&self.capture_focus)
            .when(self.recording.is_some(), |capture| {
                // The sheet handles Escape as an action before raw key events.
                capture.on_action(cx.listener(
                    |this, _: &gpui_kit::base::actions::Cancel, window, cx| {
                        this.recording = None;
                        this.nav
                            .search
                            .update(cx, |input, cx| input.focus(window, cx));
                        cx.stop_propagation();
                        cx.notify();
                    },
                ))
            })
            .capture_key_down(
                cx.listener(|this, event, window, cx| this.capture_hotkey(event, window, cx)),
            )
            .child(section)
    }

    fn shortcut_header(&self, language: Language, cx: &mut Context<Self>) -> gpui_kit::Div {
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(cx.theme().muted_foreground)
                            .child(language.text("HOTKEYS", "HURTIGTASTER")),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                Button::new("hotkeys-reset-all")
                                    .label(language.text("Reset all", "Tilbakestill alle"))
                                    .small()
                                    .ghost()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let root = this.shortcut_root(cx);
                                        let result = hotkeys::reset_all(cx, root.as_deref());
                                        this.apply_hotkey_result(result, cx);
                                    })),
                            )
                            .child(
                                Button::new("hotkeys-reload")
                                    .label(language.text("Reload", "Last på nytt"))
                                    .small()
                                    .ghost()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        hotkeys::reload(cx);
                                        hotkeys::activate(this.shortcut_root(cx).as_deref(), cx);
                                        this.hotkey_notice = None;
                                        this.sync_hotkey_warning(cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                Input::new(&self.hotkey_search)
                    .aria_label(language.text("Search shortcuts", "Søk etter snarveier"))
                    .w_full(),
            )
    }

    fn hotkey_row(
        &mut self,
        spec: CommandSpec,
        language: Language,
        unbound: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let id = spec.id.to_string();
        let root = self.shortcut_root(cx);
        let current = hotkeys::shortcut_for(cx, root.as_deref(), spec.id);
        let source = if hotkeys::scoped_binding(cx, root.as_deref(), spec.id).is_some() {
            language.text("Vault", "Hvelv")
        } else {
            language.text("App", "App")
        };
        let current_label = Self::shortcut_label(current.as_deref(), unbound);
        let inherited = hotkeys::shortcut_for(cx, None, spec.id);
        let default_label = Self::shortcut_label(
            if root.is_some() {
                inherited.as_deref()
            } else {
                spec.default
            },
            unbound,
        );
        let recording = self.recording.as_deref() == Some(spec.id);
        let record_text = if recording {
            language.text("Press a shortcut…", "Trykk en snarvei…")
        } else {
            language.text("Record", "Spill inn")
        };
        let record_id = id.clone();
        let unbind_id = id.clone();
        let reset_id = id;
        v_flex()
            .w_full()
            .min_w_0()
            .gap_1()
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_sm()
                    .child(spec.label(language)),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(source),
                    )
                    .child(current_label)
                    .child(
                        div()
                            .ml_2()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(language.text("After reset", "Etter tilbakestilling")),
                    )
                    .child(default_label),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        Button::new(format!("hotkey-record-{record_id}"))
                            .accessibility_label(format!(
                                "{} {}",
                                record_text,
                                spec.label(language)
                            ))
                            .label(record_text)
                            .small()
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_hotkey_recording(record_id.clone(), window, cx);
                            })),
                    )
                    .child(
                        Button::new(format!("hotkey-unbind-{unbind_id}"))
                            .accessibility_label(format!(
                                "{} {}",
                                language.text("Unbind", "Fjern"),
                                spec.label(language)
                            ))
                            .label(language.text("Unbind", "Fjern"))
                            .small()
                            .ghost()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let root = this.shortcut_root(cx);
                                let result =
                                    hotkeys::set_binding(cx, root.as_deref(), &unbind_id, None);
                                this.apply_hotkey_result(result, cx);
                            })),
                    )
                    .child(
                        Button::new(format!("hotkey-reset-{reset_id}"))
                            .accessibility_label(format!(
                                "{} {}",
                                language.text("Reset", "Tilbakestill"),
                                spec.label(language)
                            ))
                            .label(language.text("Reset", "Tilbakestill"))
                            .small()
                            .ghost()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let root = this.shortcut_root(cx);
                                let result = hotkeys::reset_command(cx, root.as_deref(), &reset_id);
                                this.apply_hotkey_result(result, cx);
                            })),
                    ),
            )
    }

    /// Patch the workspace settings and flush to disk + live apply.
    fn update_setting(
        &mut self,
        cx: &mut Context<Self>,
        patch: impl FnOnce(&mut Settings),
        window: &mut Window,
    ) {
        self.apply_patch(cx, patch, window, true);
    }

    fn apply_patch(
        &mut self,
        cx: &mut Context<Self>,
        patch: impl FnOnce(&mut Settings),
        window: &mut Window,
        preserve_edits: bool,
    ) {
        let Some(ws) = self.workspace.upgrade() else {
            return;
        };
        let before = ws.read(cx).settings().clone();
        let mut settings = before.clone();
        patch(&mut settings);
        self.preview.record(&before, &settings);
        ws.update(cx, |ws, cx| {
            if preserve_edits && before.toolbar_layout != settings.toolbar_layout {
                ws.apply_toolbar_layout(settings.toolbar_layout, cx);
            } else {
                ws.apply_settings(settings, window, cx);
            }
        });
        let applied = ws.read(cx).settings().clone();
        self.sync_settings(&applied, preserve_edits, window, cx);
    }

    fn density_row(&self, settings: &Settings, cx: &mut Context<Self>) -> gpui_kit::Div {
        use crate::workspace_design::Density;
        let language = settings.language;
        let label = language.text("Workspace density", "Tetthet i arbeidsområdet");
        let choices = [
            (Density::Compact, language.text("Compact", "Kompakt")),
            (
                Density::Comfortable,
                language.text("Comfortable", "Behagelig"),
            ),
            (Density::Spacious, language.text("Spacious", "Romslig")),
        ];
        let ring = cx.theme().ring;
        Self::row(
            cx,
            label,
            TabBar::new("workspace-density")
                .segmented()
                .selected_index(
                    choices
                        .iter()
                        .position(|(d, _)| *d == settings.density)
                        .unwrap_or_default(),
                )
                .children(choices.map(|(density, text)| {
                    Tab::new()
                        .label(text)
                        .aria_label(format!("{label} · {text}"))
                        .tab_index(0)
                        .when(density == settings.density, |tab| tab.font_semibold())
                        .focus_visible(move |style| style.border_2().border_color(ring))
                }))
                .on_click(cx.listener(move |this, &ix: &usize, window, cx| {
                    this.update_setting(cx, |s| s.density = choices[ix].0, window);
                })),
        )
    }

    fn row(cx: &App, label: impl Into<SharedString>, control: impl IntoElement) -> gpui_kit::Div {
        let label = label.into();
        h_flex()
            .w_full()
            .flex_wrap()
            .gap_2()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex_1()
                    .min_w(px(100.))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(label),
            )
            .child(div().flex_none().child(control))
    }
}

impl SettingsView {
    fn controls(
        &mut self,
        page: Target,
        settings: &Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let appearance_ix = match settings.appearance {
            Appearance::Dark => 0,
            Appearance::Light => 1,
            Appearance::System => 2,
        };
        let mode_ix = match settings.view_mode {
            ViewMode::Live => 0,
            ViewMode::Source => 1,
            ViewMode::Split => 2,
            ViewMode::Preview => 3,
        };
        let language_query = self
            .spell_language_search
            .read(cx)
            .value()
            .to_string()
            .to_lowercase();
        let has_invalid_spell_language = settings
            .spellcheck_languages
            .iter()
            .any(|language| !self.installed_spell_languages.contains(language));
        let source_font = settings
            .language
            .text("Source font", "Skrifttype i kildevisning");
        let note_size = settings
            .language
            .text("Note text size", "Tekststørrelse i notater");
        let interface_size = settings
            .language
            .text("Interface size", "Størrelse på grensesnitt");

        let ring = cx.theme().ring;
        let choice = |label: &'static str| {
            Tab::new()
                .label(label)
                .tab_index(0)
                .focus_visible(move |s| s.border_2().border_color(ring))
        };
        let defaults = Settings::default();
        let language = settings.language;
        let mut rows = v_flex()
            .id("settings-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.nav.scroll)
            .gap_3()
            .p_1();
        for &id in Setting::ALL
            .iter()
            .filter(|id| page.shows(**id) && Target::Setting(**id).available(settings))
        {
            let label = id.label(language);
            let control = match id {
                Setting::Mode => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Appearance", "Utseende"),
                        TabBar::new("appearance")
                            .segmented()
                            .selected_index(appearance_ix)
                            .children([
                                choice(settings.language.text("Dark", "Mørk")),
                                choice(settings.language.text("Light", "Lys")),
                                choice("System"),
                            ])
                            .on_click(cx.listener(|this, &ix, window, cx| {
                                this.update_setting(
                                    cx,
                                    |s| {
                                        s.appearance = match ix {
                                            1 => Appearance::Light,
                                            2 => Appearance::System,
                                            _ => Appearance::Dark,
                                        }
                                    },
                                    window,
                                );
                            })),
                    )),
                Setting::Toolbars => self.toolbars(settings, cx),
                Setting::Density => v_flex().gap_2()
                    .child(self.density_row(settings, cx)),
                Setting::Dark => v_flex().gap_2()
                    .child(Self::row(cx, settings.language.text("Dark palette", "Mørk palett"),
                        Select::new(&self.dark_theme_select).accessibility_label(settings.language.text("Dark palette", "Mørk palett")).w(px(180.)))),
                Setting::Light => v_flex().gap_2()
                    .child(Self::row(cx, settings.language.text("Light palette", "Lys palett"),
                        Select::new(&self.light_theme_select).accessibility_label(settings.language.text("Light palette", "Lys palett")).w(px(180.)))),
                Setting::Themes => v_flex().gap_2()
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(theme::studio::entry(cx.weak_entity(), settings.language))
                            .child(
                                Button::new("create-theme")
                                    .small()
                                    .ghost()
                                    .label(settings.language.text("Create theme…", "Lag tema…"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let Some(ws) = this.workspace.upgrade() else {
                                            return;
                                        };
                                        let settings = ws.read(cx).settings().clone();
                                        match theme::create_custom(&settings, cx) {
                                            Ok(path) => {
                                                this.theme_write_failed = false;
                                                this.reload_themes(window, cx);
                                                cx.reveal_path(&path);
                                            }
                                            Err(_) => {
                                                this.theme_write_failed = true;
                                                cx.notify();
                                            }
                                        }
                                    })),
                            )
                            .child(
                                Button::new("reload-themes")
                                    .small()
                                    .ghost()
                                    .label(settings.language.text(
                                        "Reload themes",
                                        "Last inn temaer på nytt",
                                    ))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.reload_themes(window, cx)
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(settings.language.text(
                                "For a custom palette, edit the JSON copy, reload themes and choose it in Appearance.",
                                "Rediger JSON-kopien, last inn temaer på nytt og velg den nye paletten i Utseende.",
                            )),
                    )
                    .when(self.theme_write_failed, |view| {
                        view.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().danger)
                                .child(settings.language.text(
                                    "Could not create theme file. Check folder permissions.",
                                    "Kunne ikke opprette temafilen. Sjekk mappetillatelser.",
                                )),
                        )
                    })
                    .when(
                        !cx.global::<theme::ThemeCatalog>().errors.is_empty(),
                        |view| {
                            view.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().danger)
                                    .child(format!(
                                        "{}: {}",
                                        settings.language.text(
                                            "Invalid or duplicate theme files",
                                            "Ugyldige eller dupliserte temafiler",
                                        ),
                                        cx.global::<theme::ThemeCatalog>().errors.join(", ")
                                    )),
                            )
                        },
                    ),
                Setting::Snippets => v_flex().gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(cx.theme().muted_foreground)
                            .child(settings.language.text("STYLE SNIPPETS", "STILUTDRAG")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("open-style-snippets")
                                    .small()
                                    .ghost()
                                    .label(settings.language.text(
                                        "Open folder",
                                        "Åpne mappe",
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let directory = crate::style_snippets::snippets_dir();
                                        this.snippets_folder_failed =
                                            std::fs::create_dir_all(&directory).is_err()
                                                || !directory.is_dir()
                                                || std::fs::read_dir(&directory).is_err();
                                        if !this.snippets_folder_failed {
                                            cx.reveal_path(&directory);
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("reload-style-snippets")
                                    .small()
                                    .ghost()
                                    .label(settings.language.text(
                                        "Reload",
                                        "Last inn",
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(ws) = this.workspace.upgrade() {
                                            ws.update(cx, |ws, cx| ws.reload_style_snippets(cx));
                                        }
                                    })),
                            ),
                    )
                    .when(
                        self.snippets_folder_failed,
                        |view| {
                            view.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().danger)
                                    .child(settings.language.text(
                                        "Could not open the snippets folder. Check folder permissions.",
                                        "Kunne ikke åpne utdragsmappen. Sjekk mappetillatelser.",
                                    )),
                            )
                        },
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(settings.language.text(
                                "These switches follow the current scope. A note can also select a snippet through cssclasses.",
                                "Bryterne gjelder valgt område. Et notat kan også velge et stilutdrag med cssclasses.",
                            )),
                    )
                    .children(
                        cx.global::<crate::style_snippets::StyleSnippetCatalog>()
                            .snapshot
                            .entries()
                            .keys()
                            .map(|name| {
                                let enabled = settings.enabled_style_snippets.iter().any(|item| item == name);
                                let name_for_update = name.clone();
                                Self::row(
                                    cx,
                                    name.clone(),
                                    Switch::new(format!("style-snippet-{name}")).accessibility_label(name.clone())
                                        .checked(enabled)
                                        .on_click(cx.listener(move |this, checked, window, cx| {
                                            let checked = *checked;
                                            let name = name_for_update.clone();
                                            this.update_setting(
                                                cx,
                                                move |settings| {
                                                    if checked {
                                                        if !settings.enabled_style_snippets.iter().any(|item| item == &name) {
                                                            settings.enabled_style_snippets.push(name);
                                                        }
                                                    } else {
                                                        settings.enabled_style_snippets.retain(|item| item != &name);
                                                    }
                                                },
                                                window,
                                            );
                                        })),
                                )
                            }),
                    )
                    .when(
                        cx.global::<crate::style_snippets::StyleSnippetCatalog>()
                            .snapshot
                            .entries()
                            .is_empty(),
                        |view| {
                            view.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(settings.language.text(
                                        "No snippets yet. Add JSON files in this folder and see the Style snippets guide.",
                                        "Ingen utdrag ennå. Legg til JSON-filer i mappen, og se veiledningen for stilutdrag.",
                                    )),
                            )
                        },
                    )
                    .children(
                        cx.global::<crate::style_snippets::StyleSnippetCatalog>()
                            .snapshot
                            .warnings()
                            .iter()
                            .map(|warning| {
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .v_flex()
                                    .gap_0()
                                    .child(
                                        div()
                                            .w_full()
                                            .min_w_0()
                                            .truncate()
                                            .text_xs()
                                            .text_color(cx.theme().danger)
                                            .child(warning.filename.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().danger)
                                            .child(settings.language.text(
                                            warning.reason.text().0,
                                            warning.reason.text().1,
                                        )),
                                    )
                            }),
                    )
                    .when(
                        cx.global::<crate::style_snippets::StyleSnippetCatalog>()
                            .watcher_warning,
                        |view| {
                            view.child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(cx.theme().danger)
                                    .child(settings.language.text(
                                        "Live reload is unavailable; use Reload to refresh snippets.",
                                        "Direkte oppdatering er utilgjengelig; bruk Last inn på nytt for å oppdatere utdrag.",
                                    )),
                            )
                        },
                    ),
                Setting::Font => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        source_font,
                        Select::new(&self.font_select).accessibility_label(source_font).w(px(180.)),
                    ))
                    .child(crate::typography::entry(self.workspace.clone(), settings.language)),
                Setting::Language => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings
                            .language
                            .text("Navigation language", "Navigasjonsspråk"),
                        TabBar::new("navigation-language")
                            .segmented()
                            .selected_index(usize::from(settings.language == Language::Norwegian))
                            .children([choice("English"), choice("Norsk")])
                            .on_click(cx.listener(|this, &ix, window, cx| {
                                this.update_setting(
                                    cx,
                                    |s| {
                                        s.language = if ix == 1 {
                                            Language::Norwegian
                                        } else {
                                            Language::English
                                        }
                                    },
                                    window,
                                );
                            })),
                    ))
                    .child(crate::scoped_preferences::button(self.workspace.clone(), settings.language, cx)),
                Setting::NoteSize => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        note_size,
                        Select::new(&self.font_size_select).accessibility_label(note_size).w(px(90.)),
                    )),
                Setting::UiSize => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        interface_size,
                        Select::new(&self.ui_size_select).accessibility_label(interface_size).w(px(90.)),
                    )),
                Setting::View => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Default view", "Standardvisning"),
                        TabBar::new("view-mode")
                            .segmented()
                            .selected_index(mode_ix)
                            .children([
                                choice(settings.language.text("Live", "Direkte")),
                                choice(settings.language.text("Source", "Kilde")),
                                choice(settings.language.text("Split", "Delt")),
                                choice(settings.language.text("Preview", "Forhåndsvisning")),
                            ])
                            .on_click(cx.listener(|this, &ix, window, cx| {
                                this.update_setting(
                                    cx,
                                    |s| {
                                        s.view_mode = match ix {
                                            1 => ViewMode::Source,
                                            2 => ViewMode::Split,
                                            3 => ViewMode::Preview,
                                            _ => ViewMode::Live,
                                        }
                                    },
                                    window,
                                );
                            })),
                    )),
                Setting::Wrap => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Soft wrap", "Tekstbryting"),
                        Switch::new("soft-wrap").accessibility_label(settings.language.text("Soft wrap", "Tekstbryting"))
                            .checked(settings.soft_wrap)
                            .on_click(cx.listener(|this, checked, window, cx| {
                                let checked = *checked;
                                this.update_setting(cx, |s| s.soft_wrap = checked, window);
                            })),
                    )),
                Setting::Vim => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Vim mode", "Vim-modus"),
                        Switch::new("vim-mode").accessibility_label(settings.language.text("Vim mode", "Vim-modus"))
                            .checked(settings.vim_mode)
                            .on_click(cx.listener(|this, checked, window, cx| {
                                let checked = *checked;
                                this.update_setting(cx, |s| s.vim_mode = checked, window);
                            })),
                    )),
                Setting::OtherFiles => v_flex().gap_2()
                    .child(Self::row(cx, settings.language.text("Show non-Markdown files", "Vis andre filer enn Markdown"),
                        Switch::new("show-other-files").accessibility_label(settings.language.text("Show non-Markdown files", "Vis andre filer enn Markdown"))
                            .checked(settings.show_other_files)
                            .on_click(cx.listener(|this, checked, window, cx| {
                                let checked = *checked;
                                this.update_setting(cx, |s| s.show_other_files = checked, window);
                            })))),
                Setting::Properties => v_flex().gap_2()
                    .child(Self::row(cx, settings.language.text("Properties", "Egenskaper"),
                        TabBar::new("properties-default").segmented()
                            .selected_index(match settings.properties_visibility {
                                PropertiesVisibility::Expanded => 0,
                                PropertiesVisibility::Collapsed => 1,
                                PropertiesVisibility::Hidden => 2,
                            })
                            .children([
                                choice(settings.language.text("Expanded", "Utvidet")),
                                choice(settings.language.text("Collapsed", "Sammenfoldet")),
                                choice(settings.language.text("Hidden", "Skjult")),
                            ])
                            .on_click(cx.listener(|this, &index, window, cx| this.update_setting(cx, |s| {
                                s.properties_visibility = match index {
                                    1 => PropertiesVisibility::Collapsed,
                                    2 => PropertiesVisibility::Hidden,
                                    _ => PropertiesVisibility::Expanded,
                                };
                            }, window))))),
                Setting::Lines => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Line numbers", "Linjenumre"),
                        Switch::new("line-numbers").accessibility_label(settings.language.text("Line numbers", "Linjenumre"))
                            .checked(settings.show_line_numbers)
                            .on_click(cx.listener(|this, checked, window, cx| {
                                let checked = *checked;
                                this.update_setting(cx, |s| s.show_line_numbers = checked, window);
                            })),
                    )),
                Setting::Tabs => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Tab size", "Tabulatorbredde"),
                        Select::new(&self.tab_size_select).accessibility_label(settings.language.text("Tab size", "Tabulatorbredde")).w(px(90.)),
                    )),
                Setting::Extract => v_flex().gap_2()
                    .child(
                        v_flex().w_full().gap_1()
                        .child(div().text_sm().text_color(cx.theme().muted_foreground)
                            .child(settings.language.text("After extracting text", "Etter uttrekk av tekst")))
                        .child(TabBar::new("extract-behavior")
                            .segmented()
                            .selected_index(match settings.extract_behavior {
                                crate::note_composer::ExtractBehavior::Link => 0,
                                crate::note_composer::ExtractBehavior::Embed => 1,
                                crate::note_composer::ExtractBehavior::Nothing => 2,
                            })
                            .children([
                                choice(settings.language.text("Link", "Lenke")),
                                choice(settings.language.text("Embed", "Bygg inn")),
                                choice(settings.language.text("Nothing", "Ingenting")),
                            ])
                            .on_click(cx.listener(|this, &index, window, cx| {
                                this.update_setting(
                                    cx,
                                    |settings| {
                                        settings.extract_behavior = match index {
                                            1 => crate::note_composer::ExtractBehavior::Embed,
                                            2 => crate::note_composer::ExtractBehavior::Nothing,
                                            _ => crate::note_composer::ExtractBehavior::Link,
                                        }
                                    },
                                    window,
                                );
                            })),
                    )),
                Setting::Spelling => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Spell checking", "Stavekontroll"),
                        Switch::new("spellcheck-enabled").accessibility_label(settings.language.text("Spell checking", "Stavekontroll"))
                            .disabled(!spellcheck::is_supported())
                            .checked(settings.spellcheck_enabled)
                            .on_click(cx.listener(|this, checked, window, cx| {
                                let checked = *checked;
                                this.update_setting(cx, |s| s.spellcheck_enabled = checked, window);
                            })),
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(if !spellcheck::is_supported() {
                                settings.language.text(
                                    "Spell checking is unavailable on this platform.",
                                    "Stavekontroll er ikke tilgjengelig på denne plattformen.",
                                )
                            } else {
                                settings.language.text(
                                    "Choose installed languages, or leave empty for system languages.",
                                    "Velg installerte språk, eller la listen stå tom for systemspråk.",
                                )
                            }),
                    )
                    .when(spellcheck::is_supported(), |view| {
                        view.child(Input::new(&self.spell_language_search).aria_label(settings.language.text("Search installed languages","Søk i installerte språk")).w_full())
                    })
                    .when(
                        spellcheck::is_supported() && settings.spellcheck_languages.is_empty(),
                        |view| {
                        view.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(settings.language.text(
                                    "System languages",
                                    "Systemspråk",
                                )),
                        )
                    })
                    .when(spellcheck::is_supported(), |view| {
                        view.children(settings.spellcheck_languages.iter().map(|selected_language| {
                            let selected_language = selected_language.clone();
                            let remove_language = selected_language.clone();
                            Self::row(
                                cx,
                                selected_language.clone(),
                                Button::new(format!("spell-remove-{selected_language}"))
                                    .small()
                                    .ghost()
                                    .label(settings.language.text("Remove", "Fjern"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let remove_language = remove_language.clone();
                                        this.update_setting(
                                            cx,
                                            |settings| {
                                                settings
                                                    .spellcheck_languages
                                                    .retain(|item| item != &remove_language);
                                            },
                                            window,
                                        );
                                    })),
                            )
                        }))
                    })
                    .when(
                        spellcheck::is_supported() && !settings.spellcheck_languages.is_empty(),
                        |view| {
                            view.child(
                                Button::new("spellcheck-system-languages")
                                    .small()
                                    .ghost()
                                    .label(settings.language.text(
                                        "Use system languages",
                                        "Bruk systemspråk",
                                    ))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.update_setting(
                                            cx,
                                            |settings| settings.spellcheck_languages.clear(),
                                            window,
                                        );
                                    })),
                            )
                        },
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().danger)
                            .when(
                                spellcheck::is_supported()
                                    && has_invalid_spell_language,
                                |view| {
                                    view.child(settings.language.text(
                                        "One or more selected languages are unavailable.",
                                        "Ett eller flere valgte språk er ikke tilgjengelige.",
                                    ))
                                },
                            ),
                    )
                    .when(spellcheck::is_supported(), |view| {
                        view.child(
                            div()
                                .id("spellcheck-language-list")
                                .max_h(px(160.))
                                .overflow_y_scrollbar()
                                .children(
                                    self.installed_spell_languages
                                        .iter()
                                        .filter(|language| {
                                            language.to_lowercase().contains(&language_query)
                                        })
                                        .map(|language| {
                                            let language = language.to_string();
                                            let selected = settings
                                                .spellcheck_languages
                                                .contains(&language);
                                            let language_id = language.clone();
                                            Self::row(
                                                cx,
                                                language,
                                                Switch::new(format!(
                                                    "spell-language-{language_id}"
                                                ))
                                                .accessibility_label(language_id.clone()).checked(selected)
                                                .on_click(cx.listener(
                                                    move |this, checked, window, cx| {
                                                        let checked = *checked;
                                                        let language_id = language_id.clone();
                                                        this.update_setting(
                                                            cx,
                                                            |s| {
                                                                if checked {
                                                                    if !s
                                                                        .spellcheck_languages
                                                                        .contains(&language_id)
                                                                    {
                                                                        s.spellcheck_languages
                                                                            .push(language_id.clone());
                                                                    }
                                                                } else {
                                                                    s.spellcheck_languages.retain(
                                                                        |item| item != &language_id,
                                                                    );
                                                                }
                                                            },
                                                            window,
                                                        );
                                                    },
                                                )),
                                            )
                                        }),
                                ),
                        )
                    }),
                Setting::Colors => v_flex().gap_2()
                .child(Self::row(cx, label,
                    TabBar::new("graph-colors").segmented()
                        .selected_index(match settings.graph_colors {
                            GraphColors::Off => 0,
                            GraphColors::Folder => 1,
                            GraphColors::Tag => 2,
                        })
                        .children([
                            choice(settings.language.text("Off", "Av")),
                            choice(settings.language.text("Folder", "Mappe")),
                            choice(settings.language.text("Tag", "Tagg")),
                        ])
                        .on_click(cx.listener(|this, &index, window, cx| this.update_setting(cx, |s| {
                            s.graph_colors = match index {
                                1 => GraphColors::Folder,
                                2 => GraphColors::Tag,
                                _ => GraphColors::Off,
                            };
                        }, window))))),
                Setting::Depth => v_flex().gap_2()
                .child(Self::row(cx, settings.language.text("Local depth", "Lokal dybde"),
                    TabBar::new("local-graph-depth").segmented()
                        .selected_index(settings.local_graph_depth.saturating_sub(1))
                        .children([choice("1"), choice("2"), choice("3")])
                        .on_click(cx.listener(|this, &index, window, cx| this.update_setting(cx, |s| {
                            s.local_graph_depth = index + 1;
                        }, window))))),
                Setting::TerminalFont => v_flex().gap_2()
                .child(Self::row(cx, settings.language.text("Font", "Skrifttype"), Input::new(&self.terminal_font_input).aria_label(settings.language.text("Font", "Skrifttype")).w(px(180.)))),
                Setting::TerminalSize => v_flex().gap_2()
                .child(Self::row(cx, settings.language.text("Font size", "Skriftstørrelse"), Input::new(&self.terminal_size_input).aria_label(settings.language.text("Font size", "Skriftstørrelse")).w(px(90.)))),
                Setting::Shell => v_flex().gap_2()
                .child(Self::row(cx, settings.language.text("Shell", "Kommandotolk"), Input::new(&self.terminal_shell_input).aria_label(settings.language.text("Shell", "Kommandotolk")).w(px(180.))))
                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(if cfg!(windows) {
                    settings.language.text(
                        "Leave the shell blank for Windows PowerShell. Changes apply to new tabs.",
                        "La kommandotolk stå tom for å bruke Windows PowerShell. Endringen gjelder nye faner.")
                } else { settings.language.text(
                    "Use an installed monospace or Nerd Font. Leave shell blank to use $SHELL. Shell changes apply to new tabs; existing zsh/Oh My Zsh configuration is preserved.",
                    "Bruk en installert monospace- eller Nerd Font. La kommandotolk stå tom for å bruke $SHELL. Endringen gjelder nye faner; eksisterende zsh-/Oh My Zsh-oppsett beholdes.") })),
                Setting::Attachments => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Attachment folder", "Vedleggsmappe"),
                        Input::new(&self.attachments_input).aria_label(settings.language.text("Attachment folder", "Vedleggsmappe")).w(px(180.)),
                    )),
                Setting::Templates => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Template folder", "Malmappe"),
                        Input::new(&self.templates_input).aria_label(settings.language.text("Template folder", "Malmappe")).w(px(180.)),
                    )),
                Setting::DailyFolder => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Daily note folder", "Mappe for dagsnotater"),
                        Input::new(&self.daily_dir_input).aria_label(settings.language.text("Daily note folder", "Mappe for dagsnotater")).w(px(180.)),
                    )),
                Setting::DailyFormat => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Daily note format", "Format for dagsnotater"),
                        Input::new(&self.daily_format_input).aria_label(settings.language.text("Daily note format", "Format for dagsnotater")).w(px(180.)),
                    )),
                Setting::UniqueFolder => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Unique note folder", "Mappe for unike notater"),
                        Input::new(&self.unique_dir_input).aria_label(settings.language.text("Unique note folder", "Mappe for unike notater")).w(px(180.)),
                    )),
                Setting::UniqueFormat => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Unique note format", "Format for unike notater"),
                        Input::new(&self.unique_format_input).aria_label(settings.language.text("Unique note format", "Format for unike notater")).w(px(180.)),
                    )),
                Setting::Week | Setting::Month | Setting::Quarter | Setting::Year => {
                    let (_, dir, format) = &self.periodic_inputs[match id {
                        Setting::Week => 0,
                        Setting::Month => 1,
                        Setting::Quarter => 2,
                        _ => 3,
                    }];
                    v_flex().child(Self::row(
                            cx,
                            label,
                            h_flex()
                                .gap_1()
                                .child(Input::new(dir).aria_label(format!("{} {label}", settings.language.text("Folder","Mappe"))).w(px(88.)))
                                .child(Input::new(format).aria_label(format!("{} {label}", settings.language.text("Format","Format"))).w(px(88.))),
                        ))
                }
                Setting::Hotkeys => v_flex().child(self.hotkeys_section(language, window, cx)),
                Setting::Agents => v_flex().child(
                    Button::new("agent-setup").small().label(label)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let _ = this.workspace.update(cx, |ws, cx| ws.show_agent_setup(window, cx));
                        })),
                ),
                Setting::Plugins | Setting::Config => {
                    let plugin = id == Setting::Plugins;
                    v_flex().gap_2()
                        .child(Button::new("settings-folder").small().label(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let path = if plugin { crate::extensions::user_dir() } else { crate::settings::config_dir() };
                                this.folder_failed = std::fs::create_dir_all(&path).err().map(|_| id);
                                if this.folder_failed.is_none() {
                                    cx.reveal_path(&path);
                                }
                                cx.notify();
                            })))
                        .when(self.folder_failed == Some(id), |view| {
                            view.child(div().text_xs().text_color(cx.theme().danger)
                                .child(language.text("Could not open the folder.", "Kunne ikke åpne mappen.")))
                        })
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(if plugin {
                            language.text("Tools reloads extensions when opened. Agent presets are available in the Agent panel.", "Verktøy laster inn utvidelser når panelet åpnes. Du finner agentene i agentpanelet.")
                        } else {
                            language.text("Rísta keeps app preferences in settings.json and custom shortcuts in keymap.json. Quit before editing these files.", "Rísta lagrer innstillinger i settings.json og egne snarveier i keymap.json. Avslutt før du redigerer filene.")
                        }))
                }
            };
            let block = control.flex_shrink_0().when_some(
                id.default_label(&defaults, language),
                |block, value| {
                    let reset = language.text("Reset", "Tilbakestill");
                    block.child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!(
                                        "{} · {value}",
                                        language.text("Default", "Standard")
                                    )),
                            )
                            .child(
                                Button::new(("setting-reset", id as usize))
                                    .small()
                                    .min_h(px(24.))
                                    .ghost()
                                    .label(reset)
                                    .accessibility_label(format!("{reset} {label}"))
                                    .disabled(id.is_default(settings, &defaults))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.apply_patch(cx, |s| id.reset(s), window, false);
                                        // Reset becomes disabled. Keep Tab and Escape in the sheet.
                                        this.nav
                                            .search
                                            .update(cx, |input, cx| input.focus(window, cx));
                                    })),
                            ),
                    )
                },
            );
            rows = rows.child(block);
        }
        rows
    }
}

/// A folder setting must stay inside the vault — `C:\x`, `\\server`,
/// `/x`, and `..` would let `root.join` escape it.
fn is_vault_relative(dir: &str) -> bool {
    let path = std::path::Path::new(dir);
    !path.has_root()
        && !path.is_absolute()
        && !path.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::Prefix(_)
            )
        })
}

#[cfg(test)]
mod tests {
    use super::FONT_SIZES;

    #[test]
    fn note_zoom_sizes_can_all_be_selected() {
        for size in 10..=28 {
            assert!(FONT_SIZES.contains(&size.to_string().as_str()), "{size} px");
        }
    }
}
