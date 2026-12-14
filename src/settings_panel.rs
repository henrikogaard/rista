//! Settings sheet — segmented controls and switches, applied live.
mod catalog;
mod navigation;
mod preview;
mod toolbars;

pub(crate) use catalog::{entries, key_label, Target};
use catalog::{Category, Setting};
use navigation::{search_prompt, Navigation};
use preview::{Preview, Refresh};

use crate::app::Workspace;
use crate::hotkeys::{self, CommandSpec, HotkeyNotice};
use crate::scoped_preferences::{Bindings, Overrides};
use crate::settings::{
    Appearance, GraphColors, Language, Period, PropertiesVisibility, Settings, ViewMode,
    EDITOR_FONTS,
};
use crate::spellcheck;
use crate::theme;
use crate::windows::WindowManager;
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
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, IndexPath, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

pub struct SettingsView {
    nav: Navigation,
    pub(crate) app_defaults: bool,
    preview: Preview,
    other_preview: Preview,
    terminal_font_input: Entity<InputState>,
    terminal_size_input: Entity<InputState>,
    terminal_shell_input: Entity<InputState>,
    workspace: WeakEntity<Workspace>,
    hotkey_search: Entity<InputState>,
    spell_language_search: Entity<InputState>,
    installed_spell_languages: Vec<String>,
    capture_focus: FocusHandle,
    recording: Option<String>,
    expanded_shortcut: Option<&'static str>,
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
            let mut state = InputState::new(window, cx)
                .placeholder(settings.language.text("Vault root", "Hvelvrot"));
            state.set_value(settings.daily_dir.clone(), window, cx);
            state
        });
        let daily_format_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("YYYY-MM-DD");
            state.set_value(settings.daily_format.clone(), window, cx);
            state
        });
        let unique_dir_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder(settings.language.text("Vault root", "Hvelvrot"));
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
                    let mut state = InputState::new(window, cx)
                        .placeholder(settings.language.text("Vault root", "Hvelvrot"));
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
        subs.push(cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refresh_results(cx);
            }
        }));
        subs.push(
            cx.subscribe(&hotkey_search, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.expanded_shortcut = None;
                    this.nav.scroll.set_offset(Point::default());
                    cx.notify();
                }
            }),
        );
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
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                    if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        return;
                    }
                    let dir = state.read(cx).value().trim().to_string();
                    if !valid_folder(&dir, false) {
                        return;
                    }
                    this.update_setting(cx, |s| *s.period_mut(period).0 = dir, window);
                },
            ));
            subs.push(cx.subscribe_in(
                format_input,
                window,
                move |this, state, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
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
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
                if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let dir = state.read(cx).value().trim().to_string();
                // Vault-relative only: no absolute paths or traversal.
                if !valid_folder(&dir, true) {
                    return;
                }
                this.update_setting(cx, |s| s.attachments_dir = dir, window);
            },
        ));
        subs.push(cx.subscribe_in(
            &templates_input,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
                if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let dir = state.read(cx).value().trim().to_string();
                if !valid_folder(&dir, true) {
                    return;
                }
                this.update_setting(cx, |s| s.templates_dir = dir, window);
            },
        ));
        subs.push(cx.subscribe_in(
            &daily_dir_input,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
                if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let dir = state.read(cx).value().trim().to_string();
                if !valid_folder(&dir, false) {
                    return;
                }
                this.update_setting(cx, |s| s.daily_dir = dir, window);
            },
        ));
        subs.push(cx.subscribe_in(
            &daily_format_input,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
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
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
                if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let dir = state.read(cx).value().trim().to_string();
                if !valid_folder(&dir, false) {
                    return;
                }
                this.update_setting(cx, |s| s.unique_note_dir = dir, window);
            },
        ));
        subs.push(cx.subscribe_in(
            &unique_format_input,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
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
            app_defaults: false,
            preview: Preview::default(),
            other_preview: Preview::default(),
            terminal_font_input,
            terminal_size_input,
            terminal_shell_input,
            workspace,
            hotkey_search,
            spell_language_search,
            installed_spell_languages,
            capture_focus,
            recording: None,
            expanded_shortcut: None,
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
        let app = &cx.global::<WindowManager>().settings;
        let defaults = app_controls(app, settings);
        let (active, other) = if self.app_defaults {
            (&defaults, settings)
        } else {
            (settings, &defaults)
        };
        self.other_preview.reconcile(other);
        let overrides = settings
            .last_vault
            .as_deref()
            .and_then(|root| app.vault_preferences.get(root));
        self.preview.reconcile_vault(overrides);
        self.other_preview.reconcile_vault(overrides);
        self.sync_settings(active, Refresh::Update, window, cx);
    }

    fn sync_settings(
        &mut self,
        settings: &Settings,
        refresh: Refresh,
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
            if refresh.sync_text(old, new, input.read(cx).value().as_ref()) {
                input.update(cx, |input, cx| input.set_value(new.to_string(), window, cx));
            }
        }
        let old_terminal_size = previous.terminal_font_size.to_string();
        let new_terminal_size = settings.terminal_font_size.to_string();
        if refresh.sync_text(
            &old_terminal_size,
            &new_terminal_size,
            self.terminal_size_input.read(cx).value().as_ref(),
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
                if refresh.sync_text(old, new, input.read(cx).value().as_ref()) {
                    input.update(cx, |input, cx| input.set_value(new.to_string(), window, cx));
                }
            }
        }
        if previous.language != settings.language {
            for input in [&self.daily_dir_input, &self.unique_dir_input]
                .into_iter()
                .chain(self.periodic_inputs.iter().map(|(_, input, _)| input))
            {
                input.update(cx, |input, cx| {
                    input.set_placeholder(
                        settings.language.text("Vault root", "Hvelvrot"),
                        window,
                        cx,
                    )
                });
            }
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
        let ws = self.workspace.upgrade()?;
        Some(self.control_values(ws.read(cx).settings(), cx))
    }

    fn control_values(&self, effective: &Settings, cx: &App) -> Settings {
        if self.app_defaults {
            app_controls(&cx.global::<WindowManager>().settings, effective)
        } else {
            effective.clone()
        }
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
        let settings = self.control_values(ws.read(cx).settings(), cx);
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

    fn shortcut_root(&self) -> Option<std::path::PathBuf> {
        if self.app_defaults {
            return None;
        }
        self.settings_cache.last_vault.clone()
    }

    fn apply_hotkey_result(&mut self, result: Result<(), HotkeyNotice>, cx: &mut Context<Self>) {
        if result.is_ok() && self.app_defaults {
            // Editing the app keymap must not switch dispatch away from this vault.
            hotkeys::activate(self.settings_cache.last_vault.as_deref(), cx);
        }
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
            self.active_search()
                .update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
            return;
        }
        let shortcut = event.keystroke.unparse();
        let root = self.shortcut_root();
        let result = hotkeys::set_binding(cx, root.as_deref(), &id, Some(shortcut));
        self.recording = None;
        self.apply_hotkey_result(result, cx);
        self.active_search()
            .update(cx, |input, cx| input.focus(window, cx));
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

    fn matching_shortcuts(&self, cx: &App) -> Vec<CommandSpec> {
        let query = self.hotkey_search.read(cx).value().to_lowercase();
        let root = self.shortcut_root();
        hotkeys::commands()
            .into_iter()
            .filter(|spec| self.settings_cache.toolbar_layout.allows_command(spec.id))
            .filter(|spec| {
                query.is_empty()
                    || catalog::shortcut_matches(
                        *spec,
                        &query,
                        hotkeys::shortcut_for(cx, root.as_deref(), spec.id),
                    )
            })
            .collect()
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
        let commands = single.map_or_else(|| self.matching_shortcuts(cx), |spec| vec![spec]);
        let root = self.shortcut_root();
        let has_commands = !commands.is_empty();
        let unbound = language.text("Unbound", "Ikke tilordnet");
        let mut rows = v_flex().gap_1();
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

        let mut section = v_flex().gap_1().when(single.is_some(), |section| {
            let scope = if root.is_some() {
                language.text("Vault shortcut", "Snarvei i hvelvet")
            } else {
                language.text("App shortcut", "Snarvei i appen")
            };
            section.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(scope),
            )
        });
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
                        this.active_search()
                            .update(cx, |input, cx| input.focus(window, cx));
                        cx.stop_propagation();
                        cx.notify();
                    },
                ))
            })
            .capture_key_down(
                cx.listener(|this, event, window, cx| this.capture_hotkey(event, window, cx)),
            )
            .child(section.child(rows))
    }

    // Count the bindings that reset_all actually clears, including unbound
    // commands and entries hidden by the filter or by the current toolbar.
    fn shortcut_overrides<'a>(root: Option<&std::path::Path>, cx: &'a App) -> Option<&'a Bindings> {
        match root {
            Some(root) => cx
                .global::<crate::windows::WindowManager>()
                .settings
                .vault_preferences
                .get(root)
                .map(|prefs| &prefs.bindings),
            None => Some(hotkeys::app_bindings(cx)),
        }
    }

    fn shortcut_footer(&self, language: Language, cx: &mut Context<Self>) -> gpui_kit::Div {
        let root = self.shortcut_root();
        let count = Self::shortcut_overrides(root.as_deref(), cx).map_or(0, Bindings::len);
        let scope = match &root {
            Some(path) => format!(
                "{} · {}",
                language.text("Vault", "Hvelv"),
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
            ),
            None => language
                .text("App defaults", "Standardvalg i appen")
                .to_string(),
        };
        h_flex()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_2()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(scope.clone()),
            )
            .child(
                Button::new("hotkeys-reload")
                    .label(language.text("Reload", "Last på nytt"))
                    .small()
                    .ghost()
                    .on_click(cx.listener(|this, _, _, cx| {
                        hotkeys::reload(cx);
                        hotkeys::activate(this.settings_cache.last_vault.as_deref(), cx);
                        this.hotkey_notice = None;
                        this.sync_hotkey_warning(cx);
                        cx.notify();
                    })),
            )
            .when(count > 0, |footer| {
                footer.child(
                    Button::new("hotkeys-reset-all")
                        .label(format!(
                            "{} ({count})…",
                            language.text("Reset all", "Tilbakestill alle")
                        ))
                        .small()
                        .ghost()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if this.shortcut_root() == root {
                                this.confirm_shortcut_reset(language, &scope, window, cx);
                            }
                        })),
                )
            })
    }

    fn confirm_shortcut_reset(
        &self,
        language: Language,
        scope: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.shortcut_root();
        let Some(before) = Self::shortcut_overrides(root.as_deref(), cx).cloned() else {
            return;
        };
        let view = cx.entity();

        let description = format!(
            "{scope}\n{} · {}\n{}",
            language.text("Custom shortcuts", "Egne snarveier"),
            before.len(),
            language.text(
                "This includes shortcuts outside the current filter.",
                "Dette omfatter også snarveier utenfor filteret."
            )
        );
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let view = view.clone();
            let root = root.clone();
            let before = before.clone();
            dialog
                .title(language.text("Reset all shortcuts?", "Tilbakestille alle snarveier?"))
                .description(description.clone())
                .button_props(
                    gpui_kit::component::dialog::DialogButtonProps::default()
                        .show_cancel(true)
                        .cancel_text(language.text("Cancel", "Avbryt"))
                        .ok_text(language.text("Reset all", "Tilbakestill alle")),
                )
                .on_ok(move |_, window, cx| {
                    view.update(cx, |this, cx| {
                        if this.shortcut_root() == root
                            && Self::shortcut_overrides(root.as_deref(), cx) == Some(&before)
                        {
                            let result = hotkeys::reset_all(cx, root.as_deref());
                            this.apply_hotkey_result(result, cx);
                        }
                        this.active_search()
                            .update(cx, |input, cx| input.focus(window, cx));
                    });
                    true
                })
        })
    }

    fn hotkey_row(
        &mut self,
        spec: CommandSpec,
        language: Language,
        unbound: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let id = spec.id.to_string();
        let root = self.shortcut_root();
        let current = hotkeys::shortcut_for(cx, root.as_deref(), spec.id);
        let custom = Self::shortcut_overrides(root.as_deref(), cx)
            .is_some_and(|bindings| bindings.contains_key(spec.id));
        let current_label = Self::shortcut_label(current.as_deref(), unbound);
        use crate::accessibility::ActionExt;
        use gpui_kit::assets::IconName;
        use gpui_kit::component::Icon;
        let single = matches!(self.nav.page, Some(Target::Shortcut(_)));
        let expanded = single || self.expanded_shortcut == Some(spec.id);
        let mut heading = h_flex()
            .w_full()
            .min_h(px(28.))
            .flex_wrap()
            .gap_1()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w(px(120.))
                    .text_sm()
                    .child(spec.label(language)),
            )
            .child(current_label);
        if !single {
            let name = format!(
                "{} · {}",
                spec.label(language),
                current.as_deref().unwrap_or(unbound)
            );
            let colors = cx.theme().colors;
            heading = heading.child(
                Icon::new(if expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size_3p5()
                .text_color(colors.muted_foreground),
            );
            let summary = div()
                .id(SharedString::from(format!("binding-{id}")))
                .named_action(name, colors.ring)
                .aria_expanded(expanded)
                .rounded_md()
                .px_1()
                .cursor_pointer()
                .hover(move |style| style.bg(colors.muted))
                .child(heading)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.expanded_shortcut = (!expanded).then_some(spec.id);
                    cx.notify();
                }));
            heading = v_flex().child(summary);
            if !expanded {
                return heading;
            }
        }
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
            .pb_1()
            .child(heading)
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
                    .when(current.is_some(), |row| {
                        row.child(
                            Button::new(format!("hotkey-unbind-{unbind_id}"))
                                .accessibility_label(format!(
                                    "{} {}",
                                    language.text("Unbind", "Fjern"),
                                    spec.label(language)
                                ))
                                .label(language.text("Unbind", "Fjern"))
                                .small()
                                .ghost()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let root = this.shortcut_root();
                                    let result =
                                        hotkeys::set_binding(cx, root.as_deref(), &unbind_id, None);
                                    this.apply_hotkey_result(result, cx);
                                    this.active_search()
                                        .update(cx, |input, cx| input.focus(window, cx));
                                })),
                        )
                    })
                    .when(custom, |row| {
                        row.child(
                            Button::new(format!("hotkey-reset-{reset_id}"))
                                .accessibility_label(format!(
                                    "{} {}",
                                    language.text("Reset", "Tilbakestill"),
                                    spec.label(language)
                                ))
                                .label(language.text("Reset", "Tilbakestill"))
                                .small()
                                .ghost()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let root = this.shortcut_root();
                                    let result =
                                        hotkeys::reset_command(cx, root.as_deref(), &reset_id);
                                    this.apply_hotkey_result(result, cx);
                                    this.active_search()
                                        .update(cx, |input, cx| input.focus(window, cx));
                                })),
                        )
                    })
                    .when(custom, |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(language.text("After reset", "Etter tilbakestilling")),
                        )
                        .child(default_label)
                    }),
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
        let before = self.control_values(ws.read(cx).settings(), cx);
        let mut settings = before.clone();
        patch(&mut settings);
        let overrides = self.overrides(cx).cloned();
        if self.app_defaults {
            let app = &cx.global::<WindowManager>().settings;
            let (merged, changed) = crate::windows::merge_shared_settings(&before, &settings, app);
            if changed && !ws.update(cx, |ws, cx| ws.save_app_defaults(merged, cx)) {
                return;
            }
        }
        if !self.app_defaults
            || before.view_mode != settings.view_mode
            || before.properties_visibility != settings.properties_visibility
            || before.toolbar_layout != settings.toolbar_layout
        {
            let values = if self.app_defaults {
                app_controls(ws.read(cx).settings(), &settings)
            } else {
                settings
            };
            ws.update(cx, |ws, cx| {
                if preserve_edits && before.toolbar_layout != values.toolbar_layout {
                    ws.apply_toolbar_layout(values.toolbar_layout, cx);
                } else {
                    ws.apply_settings(values, window, cx);
                }
            });
        }
        let applied = self.control_values(ws.read(cx).settings(), cx);
        self.preview.record(&before, &applied);
        let current = self.overrides(cx);
        self.preview.record_vault(overrides.as_ref(), current);
        let refresh = if preserve_edits {
            Refresh::Update
        } else {
            Refresh::Reset
        };
        self.sync_settings(&applied, refresh, window, cx);
    }

    fn overrides<'a>(&self, cx: &'a App) -> Option<&'a Overrides> {
        let root = self.shortcut_root()?;
        cx.global::<WindowManager>()
            .settings
            .vault_preferences
            .get(&root)
    }

    fn reset_setting(
        &mut self,
        id: Setting,
        inherit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !inherit {
            self.apply_patch(cx, |s| id.reset(s), window, false);
            return;
        }
        let (Some(root), Some(ws)) = (self.shortcut_root(), self.workspace.upgrade()) else {
            return;
        };
        let mut app = cx.global::<WindowManager>().settings.clone();
        let before = app.vault_preferences.get(&root).cloned();
        for key in id.fields() {
            crate::scoped_preferences::reset(&mut app, Some(&root), key);
        }
        if ws.update(cx, |ws, cx| ws.save_app_defaults(app, cx)) {
            self.preview
                .record_vault(before.as_ref(), self.overrides(cx));
        }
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

    fn format_row(
        cx: &App,
        id: Setting,
        label: &'static str,
        input: &Entity<InputState>,
    ) -> gpui_kit::Div {
        let preview = filename_example(
            id,
            &input.read(cx).value(),
            chrono::Local::now().naive_local(),
        );
        v_flex()
            .gap_1()
            .child(Self::row(
                cx,
                label,
                Input::new(input).aria_label(label).w(px(180.)),
            ))
            .child(h_flex().w_full().justify_end().min_h(px(16.)).when_some(
                preview,
                |row, name| {
                    row.child(
                        div()
                            .id(("filename-example", id as usize))
                            .role(Role::Label)
                            .aria_label(format!("{label} · {name}"))
                            .w(px(180.))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(name),
                    )
                },
            ))
    }

    fn row(cx: &App, label: impl IntoElement, control: impl IntoElement) -> gpui_kit::Div {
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
        let editing_vault = self.shortcut_root().is_some();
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
            let inheritable = id != Setting::Properties
                && editing_vault
                && id.fields().iter().any(|key| {
                    crate::scoped_preferences::FIELDS
                        .iter()
                        .any(|field| field.0 == *key)
                });
            let scope = match id {
                Setting::View => Some(language.text("Active pane only", "Bare aktiv rute")),
                Setting::Properties => {
                    Some(language.text("This window only", "Bare dette vinduet"))
                }
                _ if editing_vault && !inheritable && !id.fields().is_empty() => {
                    Some(language.text("All vaults", "Alle hvelv"))
                }
                _ => None,
            };
            let muted = cx.theme().muted_foreground;
            let scoped_label = |name: &'static str| {
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_x_2()
                    .text_sm()
                    .text_color(muted)
                    .child(name)
                    .when_some(scope, |row, text| {
                        row.child(div().text_xs().child(format!("· {text}")))
                    })
            };
            // Keep one scope heading for the contiguous terminal fields. A direct
            // search result shows the same scope beside its own label.
            let grouped_terminal = matches!(page, Target::Category(Category::Terminal));
            if grouped_terminal && id == Setting::TerminalFont {
                rows = rows.child(scoped_label("Terminal").mt_2());
            }
            let terminal_label = |text: &'static str| {
                if grouped_terminal {
                    div().child(text)
                } else {
                    scoped_label(text)
                }
            };
            let folder_error = |input: &Entity<InputState>, cx: &App| {
                let required = matches!(id, Setting::Attachments | Setting::Templates);
                (!valid_folder(input.read(cx).value().trim(), required)).then(|| {
                    let message = language.text(
                        "Enter a folder inside the vault. The previous folder is still in use.",
                        "Angi en mappe i hvelvet. Forrige mappe er fortsatt i bruk.",
                    );
                    div()
                        .id(("folder-error", id as usize))
                        .role(Role::Status)
                        .aria_label(format!("{label} · {message}"))
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(message)
                })
            };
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
                Setting::Gallery => v_flex().child(
                    Button::new("settings-theme-gallery").small().label(format!("{label}…"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            let _ = this.workspace.update(cx, |ws, cx| theme::gallery::open(ws, window, cx));
                        })),
                ),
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
                                        let Some(settings) = this.studio_settings(cx) else {
                                            return;
                                        };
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
                    )),
                Setting::WritingTypography => v_flex()
                    .child(crate::typography::entry(self.workspace.clone(), settings.language)),
                Setting::Language => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        scoped_label(label),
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
                    )),
                Setting::Vault => v_flex()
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
                Setting::View => v_flex().gap_1()
                    .child(scoped_label(label))
                    .child(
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
                    ),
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
                        scoped_label(label),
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
                Setting::Properties => v_flex().gap_1()
                    .child(scoped_label(label))
                    .child(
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
                            }, window)))),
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
                        .child(scoped_label(label))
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
                        scoped_label(label),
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
                            let remove_language = selected_language.clone();
                            let name = if self.installed_spell_languages.contains(selected_language) {
                                spell_language_name(selected_language, language)
                            } else {
                                selected_language.clone()
                            };
                            Self::row(
                                cx,
                                name.clone(),
                                Button::new(format!("spell-remove-{selected_language}"))
                                    .small()
                                    .ghost()
                                    .label(language.text("Remove", "Fjern"))
                                    .accessibility_label(format!("{} · {name}", language.text("Remove", "Fjern")))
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
                                        .map(|code| (code, spell_language_name(code, language)))
                                        .filter(|(code, name)| {
                                            code.to_lowercase().contains(&language_query)
                                                || name.to_lowercase().contains(&language_query)
                                        })
                                        .map(|(code, name)| {
                                            let selected = settings.spellcheck_languages.contains(code);
                                            let language_id = code.clone();
                                            Self::row(
                                                cx,
                                                name.clone(),
                                                Switch::new(format!(
                                                    "spell-language-{language_id}"
                                                ))
                                                .accessibility_label(name).checked(selected)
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
                                            ).py_1()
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
                .child(Self::row(cx, terminal_label(language.text("Font", "Skrifttype")), Input::new(&self.terminal_font_input).aria_label(settings.language.text("Font", "Skrifttype")).w(px(180.)))),
                Setting::TerminalSize => v_flex().gap_2()
                .child(Self::row(cx, terminal_label(language.text("Font size", "Skriftstørrelse")), Input::new(&self.terminal_size_input).aria_label(settings.language.text("Font size", "Skriftstørrelse")).w(px(90.)))),
                Setting::Shell => v_flex().gap_2()
                .child(Self::row(cx, terminal_label(language.text("Shell", "Kommandotolk")), Input::new(&self.terminal_shell_input).aria_label(settings.language.text("Shell", "Kommandotolk")).w(px(180.))))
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
                    ))
                    .children(folder_error(&self.attachments_input, cx)),
                Setting::Templates => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Template folder", "Malmappe"),
                        Input::new(&self.templates_input).aria_label(settings.language.text("Template folder", "Malmappe")).w(px(180.)),
                    ))
                    .children(folder_error(&self.templates_input, cx)),
                Setting::DailyFolder => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Daily note folder", "Mappe for dagsnotater"),
                        Input::new(&self.daily_dir_input).aria_label(settings.language.text("Daily note folder", "Mappe for dagsnotater")).w(px(180.)),
                    ))
                    .children(folder_error(&self.daily_dir_input, cx)),
                Setting::DailyFormat => Self::format_row(cx, id, label, &self.daily_format_input),
                Setting::UniqueFolder => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        settings.language.text("Unique note folder", "Mappe for unike notater"),
                        Input::new(&self.unique_dir_input).aria_label(settings.language.text("Unique note folder", "Mappe for unike notater")).w(px(180.)),
                    ))
                    .children(folder_error(&self.unique_dir_input, cx)),
                Setting::UniqueFormat => Self::format_row(cx, id, label, &self.unique_format_input),
                Setting::Week | Setting::Month | Setting::Quarter | Setting::Year => {
                    let (index, folder_label, format_label) = match id {
                        Setting::Week => (0, language.text("Weekly note folder", "Mappe for ukesnotater"), language.text("Weekly note format", "Format for ukesnotater")),
                        Setting::Month => (1, language.text("Monthly note folder", "Mappe for månedsnotater"), language.text("Monthly note format", "Format for månedsnotater")),
                        Setting::Quarter => (2, language.text("Quarterly note folder", "Mappe for kvartalsnotater"), language.text("Quarterly note format", "Format for kvartalsnotater")),
                        _ => (3, language.text("Yearly note folder", "Mappe for årsnotater"), language.text("Yearly note format", "Format for årsnotater")),
                    };
                    let (_, dir, format) = &self.periodic_inputs[index];
                    v_flex().gap_3()
                        .child(Self::row(cx, folder_label, Input::new(dir).aria_label(folder_label).w(px(180.))))
                        .children(folder_error(dir, cx))
                        .child(Self::format_row(cx, id, format_label, format))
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
            let reset_label = if inheritable {
                self.overrides(cx)
                    .filter(|prefs| {
                        id.fields()
                            .iter()
                            .any(|key| prefs.values.contains_key(*key))
                    })
                    .map(|_| {
                        language
                            .text("Vault override", "Eget valg for hvelvet")
                            .to_owned()
                    })
            } else {
                id.default_label(&defaults, language)
                    .filter(|_| !id.is_default(settings, &defaults))
                    .map(|value| format!("{} · {value}", language.text("Default", "Standard")))
            };
            let block = control
                .flex_shrink_0()
                .when_some(reset_label, |block, value| {
                    let reset = if inheritable {
                        language.text("Use app value", "Bruk appverdi")
                    } else {
                        language.text("Reset", "Tilbakestill")
                    };
                    block.child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(value),
                            )
                            .child(
                                Button::new(("setting-reset", id as usize))
                                    .small()
                                    .min_h(px(24.))
                                    .ghost()
                                    .label(reset)
                                    .accessibility_label(format!("{reset} {label}"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.reset_setting(id, inheritable, window, cx);
                                        // Reset disappears. Keep Tab and Escape in the sheet.
                                        this.nav
                                            .search
                                            .update(cx, |input, cx| input.focus(window, cx));
                                    })),
                            ),
                    )
                });
            rows = rows.child(block);
        }
        rows
    }
}

fn filename_example(id: Setting, pattern: &str, now: chrono::NaiveDateTime) -> Option<String> {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return None;
    }
    Some(if id == Setting::UniqueFormat {
        format!("{}.md", crate::bases::format_moment(now, pattern))
    } else {
        crate::settings::period_filename(now.date(), pattern)
    })
}

// Use the app language even when it differs from the system locale.
// Only installed spell-check identifiers reach Foundation.
fn spell_language_name(code: &str, language: Language) -> String {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSLocale, NSString};
        let locale =
            NSLocale::localeWithLocaleIdentifier(&NSString::from_str(language.text("en", "nb")));
        let name = locale
            .localizedStringForLocaleIdentifier(&NSString::from_str(code))
            .to_string();
        if !name.is_empty() && name != code {
            return name;
        }
    }
    crate::prose::language_name(code, language)
}

// Editing defaults must never replace the active pane, panel or toolbar layout.
// Apply the same projection in reverse for local edits made on the defaults page.
fn app_controls(app: &Settings, window: &Settings) -> Settings {
    let mut values = app.clone();
    values.last_vault.clone_from(&window.last_vault);
    values.toolbar_layout.clone_from(&window.toolbar_layout);
    values.view_mode = window.view_mode;
    values.properties_visibility = window.properties_visibility;
    values
}

/// A folder setting must stay inside the vault — `C:\x`, `\\server`,
/// `/x`, and `..` would let `root.join` escape it.
fn valid_folder(dir: &str, required: bool) -> bool {
    (!required || !dir.is_empty())
        && !dir.starts_with(['/', '\\'])
        && !matches!(dir.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic())
        && !dir.split(['/', '\\']).any(|part| part == "..")
}

#[cfg(test)]
mod tests {
    use super::{app_controls, valid_folder, Settings, ViewMode, FONT_SIZES};

    #[test]
    fn filename_examples_use_period_midnight_and_unique_note_time() {
        use super::{filename_example, Setting};
        let now = chrono::NaiveDate::from_ymd_opt(2021, 1, 1)
            .unwrap()
            .and_hms_opt(13, 45, 0)
            .unwrap();
        for (id, pattern, expected) in [
            (
                Setting::DailyFormat,
                " DD.MM.YYYY-HHmm ",
                "01.01.2021-0000.md",
            ),
            (Setting::UniqueFormat, "YYYYMMDDHHmm", "202101011345.md"),
            (Setting::Week, "GGGG-[W]WW", "2020-W53.md"),
            (Setting::Quarter, "YYYY-[Q]Q", "2021-Q1.md"),
        ] {
            assert_eq!(
                filename_example(id, pattern, now).as_deref(),
                Some(expected)
            );
        }
        assert!(filename_example(Setting::Year, " ", now).is_none());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn installed_languages_use_the_current_ui_language_and_keep_region_names() {
        use crate::settings::Language::{English, Norwegian};
        let name = |id, ui| super::spell_language_name(id, ui).to_lowercase();
        assert!(name("nb", English).contains("norwegian"));
        assert!(name("nn", Norwegian).contains("nynorsk"));
        assert!(name("en_CA", Norwegian).contains("engelsk"));
        assert!(name("en_CA", English).contains("canada"));
        assert_ne!(name("en_US", English), name("en_CA", English));
    }

    #[test]
    fn editing_app_defaults_preserves_explicit_overrides_and_window_values() {
        let root = std::path::Path::new("Work");
        let mut app = Settings::default();
        app.vault_preferences
            .entry(root.to_owned())
            .or_default()
            .values
            .insert("editor_font_size".into(), 22.into());
        let mut window = app.clone().for_vault(Some(root));
        window.last_vault = Some(root.to_owned());
        window.view_mode = ViewMode::Source;
        let before = app_controls(&app, &window);
        assert_eq!(before.view_mode, ViewMode::Source);
        assert_eq!(before.editor_font_size, app.editor_font_size);
        let mut edited = before.clone();
        edited.editor_font_size = 18.;
        edited.view_mode = ViewMode::Preview;
        let (saved, changed) = crate::windows::merge_shared_settings(&before, &edited, &app);
        assert!(changed);
        assert_eq!(saved.view_mode, app.view_mode);
        assert_eq!(saved.last_vault, app.last_vault);
        assert_eq!(saved.clone().for_vault(Some(root)).editor_font_size, 22.);
        assert_eq!(
            saved
                .for_vault(Some(std::path::Path::new("Home")))
                .editor_font_size,
            18.
        );
    }

    #[test]
    fn relative_folder_fields_allow_the_root_only_for_optional_paths() {
        assert!(valid_folder("", false));
        assert!(!valid_folder("", true));
        assert!(valid_folder("Loggbok/Øya", true));
        for path in [
            "/tmp",
            "notes/../out",
            r"C:\Drafts",
            r"\\server",
            r"docs\..\out",
        ] {
            assert!(!valid_folder(path, false), "{path}");
        }
    }

    #[test]
    fn note_zoom_sizes_can_all_be_selected() {
        for size in 10..=28 {
            assert!(FONT_SIZES.contains(&size.to_string().as_str()), "{size} px");
        }
    }
}
