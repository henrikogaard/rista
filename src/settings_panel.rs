//! The settings window: categories on the left, their options on the right.
//! Every change applies at once.
mod catalog;
mod navigation;
mod preview;
mod toolbars;
#[cfg(test)]
mod window_tests;

pub(crate) use catalog::{entries, field_page, key_label, Category, Target};
use catalog::{Scope, Setting};
use navigation::{search_prompt, Navigation};
use preview::{Preview, Refresh};

use crate::app::Workspace;
use crate::dialogs::AlertExt;
use crate::hotkeys::{self, CommandSpec, HotkeyNotice};
use crate::scoped_preferences::{Bindings, Overrides};
use crate::settings::{
    Appearance, GraphColors, Language, Period, PropertiesVisibility, Settings, ViewMode,
    EDITOR_FONTS,
};
use crate::spellcheck;
use crate::theme;
use crate::windows::{in_workspace, WindowManager};
use crate::workspace_design::TypeScale as _;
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
    /// The whole window, below its title bar controls.
    focus: FocusHandle,
    title: SharedString,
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
    choosing_spell_languages: bool,
    spell_system_focus: FocusHandle,
    installed_spell_languages: Vec<String>,
    capture_focus: FocusHandle,
    recording: Option<String>,
    expanded_shortcut: Option<&'static str>,
    hotkey_notice: Option<HotkeyNotice>,
    font_select: Entity<SelectState<SearchableVec<String>>>,
    font_size_select: Entity<SelectState<SearchableVec<String>>>,
    ui_size_select: Entity<SelectState<SearchableVec<String>>>,
    tab_size_select: Entity<SelectState<SearchableVec<String>>>,
    theme_write_failed: bool,
    snippets_folder_failed: bool,
    folder_failed: Option<Setting>,
    /// The tab of the Extensions page in front.
    extensions_tab: Setting,
    attachments_input: Entity<InputState>,
    templates_input: Entity<InputState>,
    daily_dir_input: Entity<InputState>,
    daily_format_input: Entity<InputState>,
    unique_dir_input: Entity<InputState>,
    unique_format_input: Entity<InputState>,
    /// Folder and format inputs for the weekly … yearly notes.
    periodic_inputs: Vec<(Period, Entity<InputState>, Entity<InputState>)>,
    settings_cache: Settings,
    /// Pages with a view of their own, made the first time they are shown.
    /// `None` while one is being made, `Some(None)` when it has nothing to show.
    hosted: Vec<(Setting, Option<Option<AnyView>>)>,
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
                this.search_changed(cx);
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
        subs.push(cx.observe_global::<theme::ThemeCatalog>(|_, cx| cx.notify()));
        subs.push(
            cx.observe_global::<crate::style_snippets::StyleSnippetCatalog>(|_, cx| cx.notify()),
        );
        subs.push(cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                let _ = this.workspace.update(cx, |ws, cx| ws.activated(cx));
            } else if this.recording.is_some() {
                // The keys now go to another window.
                this.stop_recording(window, cx);
            }
            // A problem shows in the window that is in front.
            cx.notify();
        }));
        subs.push(cx.observe_window_bounds(window, |_, window, cx| {
            let bounds = window.window_bounds().get_bounds();
            if let Some(display) = window.display(cx) {
                cx.global_mut::<WindowManager>().settings_bounds = Some((display.id(), bounds));
            }
        }));
        // The control that had the keyboard is gone, and Escape with it.
        subs.push(cx.on_focus_lost(window, |this, window, cx| {
            if !window.has_active_dialog(cx) {
                this.focus_search(window, cx);
            }
        }));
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
            focus: cx.focus_handle(),
            title: SharedString::default(),
            nav: Navigation::new(search, cx.focus_handle()),
            app_defaults: false,
            preview: Preview::default(),
            other_preview: Preview::default(),
            terminal_font_input,
            terminal_size_input,
            terminal_shell_input,
            workspace,
            hotkey_search,
            spell_language_search,
            choosing_spell_languages: false,
            spell_system_focus: cx.focus_handle(),
            installed_spell_languages,
            capture_focus,
            recording: None,
            expanded_shortcut: None,
            hotkey_notice: None,
            theme_write_failed: false,
            snippets_folder_failed: false,
            extensions_tab: Setting::PluginAccess,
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
            hosted: Vec::new(),
            _subscriptions: subs,
        }
    }

    pub(crate) fn sync_external_settings(
        &mut self,
        settings: &Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_cache.last_vault != settings.last_vault {
            // Nothing here belongs to the new vault: not the scope, not what
            // can be cancelled and not a prompt that is open.
            window.close_all_dialogs(cx);
            let page = self.nav.page.filter(|page| page.available(settings));
            self.open(page, settings, window, cx);
            return;
        }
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
        let title = window_title(settings);
        if self.title != title {
            window.set_window_title(&title);
            self.title = title;
        }
        let previous = &self.settings_cache;
        if previous.spellcheck_languages != settings.spellcheck_languages {
            self.choosing_spell_languages = false;
        }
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
        let (old, new) = (&previous.editor_font_family, &settings.editor_font_family);
        if old != new
            && self
                .font_select
                .read(cx)
                .selected_value()
                .map(String::as_str)
                == Some(old.as_str())
        {
            self.font_select.update(cx, |select, cx| {
                select.set_selected_value(new, window, cx);
            });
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

    fn shortcut_root(&self) -> Option<std::path::PathBuf> {
        if self.app_defaults {
            return None;
        }
        self.settings_cache.last_vault.clone()
    }

    fn apply_hotkey_result(&mut self, result: Result<(), HotkeyNotice>, cx: &mut Context<Self>) {
        if result.is_ok() {
            // The keymap in force is the vault's, over the app's own. Its
            // workspace only renews it while that window is in front.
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

    fn stop_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recording = None;
        self.focus_search(window, cx);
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
            self.hotkey_notice = None;
            self.stop_recording(window, cx);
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
            return h_flex().child(div().text_caption().child(unbound.to_string()));
        };
        let keys = shortcut
            .split_whitespace()
            .filter_map(|stroke| Keystroke::parse(stroke).ok())
            .map(Kbd::new)
            .collect::<Vec<_>>();
        if keys.is_empty() {
            h_flex().child(div().text_caption().child(shortcut.to_string()))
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
        let mut commands = single.map_or_else(|| self.matching_shortcuts(cx), |spec| vec![spec]);
        // Keep the catalog order inside each group.
        commands.sort_by_key(|spec| hotkeys::group(spec.id));
        let root = self.shortcut_root();
        let has_commands = !commands.is_empty();
        let unbound = language.text("Unbound", "Ikke tilordnet");
        let mut rows = v_flex().gap_0p5();
        let mut previous = None;
        for spec in commands {
            let group = hotkeys::group(spec.id);
            if single.is_none() && previous != Some(group) {
                let heading = group.label(language);
                rows = rows.child(
                    crate::workspace_design::Metrics::get(cx)
                        .section(heading, cx)
                        .id(("shortcut-group", group as usize))
                        .role(Role::Heading)
                        .aria_label(heading)
                        .when(previous.is_some(), |heading| heading.mt_3())
                        .px_1()
                        .pb_1()
                        .font_semibold()
                        .text_color(cx.theme().foreground),
                );
                previous = Some(group);
            }
            rows = rows.child(self.hotkey_row(spec, language, unbound, cx));
        }
        if !has_commands {
            rows = rows.child(
                div()
                    .text_caption()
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
                    .text_caption()
                    .text_color(cx.theme().muted_foreground)
                    .child(scope),
            )
        });
        if let Some(notice) = self.hotkey_notice.clone().or_else(|| hotkeys::warning(cx)) {
            section = section.child(
                div()
                    .text_caption()
                    .text_color(cx.theme().muted_foreground)
                    .child(notice.message(language)),
            );
        }
        div()
            .id("hotkeys-capture-root")
            .track_focus(&self.capture_focus)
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
            .py_2()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_caption()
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
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let view = view.clone();
            let root = root.clone();
            let before = before.clone();
            dialog
                .question(
                    language.text("Reset all shortcuts?", "Tilbakestille alle snarveier?"),
                    language.text("Reset all", "Tilbakestill alle"),
                    crate::theme::destructive_action(cx),
                    language,
                    cx,
                )
                .description(description.clone())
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
        // A command without keys stays quiet. Its name still says "Unbound".
        let current_label = if current.is_some() {
            Self::shortcut_label(current.as_deref(), unbound)
        } else {
            h_flex().child(
                div()
                    .text_caption()
                    .text_color(cx.theme().muted_foreground.opacity(0.6))
                    .child("–"),
            )
        };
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
                    .text_label()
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
                                .text_caption()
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
            let applied = in_workspace(&self.workspace, cx, |ws, window, cx| {
                if preserve_edits && before.toolbar_layout != values.toolbar_layout {
                    ws.apply_toolbar_layout(values.toolbar_layout, cx);
                } else {
                    ws.apply_settings(values, window, cx);
                }
            });
            if applied.is_none() {
                return;
            }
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
            if id == Setting::Spelling {
                self.choosing_spell_languages = false;
            }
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
                            .text_caption()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(name),
                    )
                },
            ))
    }

    fn spell_languages(&self, settings: &Settings, cx: &Context<Self>) -> Div {
        let language = settings.language;
        let muted = cx.theme().muted_foreground;
        let mut view = v_flex().gap_2();
        if !spellcheck::is_supported() {
            return view.child(div().text_caption().text_color(muted).child(language.text(
                "Spell checking is unavailable on this platform.",
                "Stavekontroll er ikke tilgjengelig på denne plattformen.",
            )));
        }

        // Browsing dictionaries alone must not change the system-language default.
        let selected = &settings.spellcheck_languages;
        let choosing = self.choosing_spell_languages || !selected.is_empty();
        let ring = cx.theme().ring;
        view = view.child(Self::row(
            cx,
            language.text("Languages", "Språk"),
            TabBar::new("spellcheck-languages")
                .segmented()
                .selected_index(usize::from(choosing))
                .children([
                    Tab::new()
                        .label(language.text("System languages", "Systemspråk"))
                        .track_focus(&self.spell_system_focus)
                        .tab_index(0)
                        .when(!choosing, |tab| tab.font_semibold())
                        .focus_visible(move |s| s.border_2().border_color(ring)),
                    Tab::new()
                        .label(language.text("Choose languages", "Velg språk"))
                        .tab_index(0)
                        .when(choosing, |tab| tab.font_semibold())
                        .focus_visible(move |s| s.border_2().border_color(ring)),
                ])
                .on_click(cx.listener(move |this, &index, window, cx| {
                    this.choosing_spell_languages = index == 1;
                    if index == 1 {
                        this.spell_language_search.update(cx, |input, cx| {
                            if !choosing {
                                input.set_value("", window, cx);
                            }
                            input.focus(window, cx);
                            input.select_all(window, cx);
                        });
                    } else {
                        this.spell_system_focus.focus(window, cx);
                        if !this.settings_cache.spellcheck_languages.is_empty() {
                            this.update_setting(cx, |s| s.spellcheck_languages.clear(), window);
                        }
                    }
                    cx.notify();
                })),
        ));
        if !choosing {
            return view;
        }
        let query = self
            .spell_language_search
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        view = view.child(
            Input::new(&self.spell_language_search)
                .aria_label(language.text("Search installed languages", "Søk i installerte språk"))
                .cleanable(true)
                .w_full(),
        );
        let matches = self
            .installed_spell_languages
            .iter()
            .map(|code| (code, spell_language_name(code, language)))
            .filter(|(code, name)| {
                code.to_lowercase().contains(&query) || name.to_lowercase().contains(&query)
            })
            .collect::<Vec<_>>();
        // A visible switch already lets the user remove that language.
        // Keep filtered-out and unavailable selections reachable as well.
        let mut hidden = selected
            .iter()
            .filter(|code| !matches.iter().any(|(visible, _)| visible == code))
            .peekable();
        if hidden.peek().is_some() {
            view = view.child(h_flex().gap_1().flex_wrap().children(hidden.map(|code| {
                let id = code.clone();
                let installed = self.installed_spell_languages.contains(code);
                let name = if installed {
                    spell_language_name(code, language)
                } else {
                    format!("{code} · {}", language.text("Unavailable", "Utilgjengelig"))
                };
                Button::new(format!("spell-remove-{code}"))
                    .small()
                    .ghost()
                    .icon(gpui_kit::assets::IconName::Close)
                    .accessibility_label(format!("{} · {name}", language.text("Remove", "Fjern")))
                    .label(name)
                    .when(!installed, |button| button.text_color(cx.theme().danger))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.remove_spell_language(&id, window, cx);
                        if !this.settings_cache.spellcheck_languages.is_empty() {
                            this.spell_language_search
                                .update(cx, |input, cx| input.focus(window, cx));
                        }
                    }))
            })));
        }

        if matches.is_empty() {
            return view.child(
                div()
                    .text_caption()
                    .text_color(muted)
                    .child(language.text("No matching languages", "Ingen språk funnet")),
            );
        }
        view.child(
            div()
                .id("spellcheck-language-list")
                .max_h(px(160.))
                .overflow_y_scrollbar()
                .children(matches.into_iter().map(|(code, name)| {
                    let id = code.clone();
                    Self::row(
                        cx,
                        name.clone(),
                        Switch::new(format!("spell-language-{code}"))
                            .accessibility_label(name)
                            .checked(selected.contains(code))
                            .on_click(cx.listener(move |this, checked, window, cx| {
                                if *checked {
                                    this.update_setting(
                                        cx,
                                        |s| {
                                            if !s.spellcheck_languages.contains(&id) {
                                                s.spellcheck_languages.push(id.clone());
                                            }
                                        },
                                        window,
                                    );
                                } else {
                                    this.remove_spell_language(&id, window, cx);
                                }
                            })),
                    )
                    .py_1()
                })),
        )
    }

    fn remove_spell_language(&mut self, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.update_setting(
            cx,
            |s| s.spellcheck_languages.retain(|item| item != code),
            window,
        );
        if self.settings_cache.spellcheck_languages.is_empty() {
            self.spell_system_focus.focus(window, cx);
        }
    }

    fn row(_cx: &App, label: impl IntoElement, control: impl IntoElement) -> gpui_kit::Div {
        h_flex()
            .w_full()
            .min_h(px(28.))
            .flex_wrap()
            .gap_2()
            .items_center()
            .justify_between()
            .child(div().flex_1().min_w(px(100.)).text_label().child(label))
            .child(div().flex_none().child(control))
    }

    /// A row whose name needs a sentence of explanation under it.
    fn described(
        cx: &App,
        label: impl IntoElement,
        hint: impl IntoElement,
        control: impl IntoElement,
    ) -> gpui_kit::Div {
        h_flex()
            .w_full()
            .min_h(px(28.))
            .gap_4()
            .items_center()
            .justify_between()
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(100.))
                    .gap_0p5()
                    .child(div().text_label().child(label))
                    .child(
                        div()
                            .text_caption()
                            .text_color(cx.theme().muted_foreground)
                            .child(hint),
                    ),
            )
            .child(div().flex_none().child(control))
    }

    /// A page that is too large to sit among the other rows opens in place.
    fn page_link(
        &self,
        id: Setting,
        name: &'static str,
        hint: &'static str,
        action: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        Self::described(
            cx,
            name,
            hint,
            Button::new(("settings-page-link", id as usize))
                .small()
                .label(action)
                .accessibility_label(format!("{action} {name}"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.navigate(Some(Target::Setting(id)), window, cx)
                })),
        )
    }

    /// The view behind a page, made once per visit to that page.
    /// `None` until it exists, `Some(None)` when the page has nothing to show.
    fn hosted(
        &mut self,
        id: Setting,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Option<AnyView>> {
        if let Some((_, page)) = self.hosted.iter().find(|(key, _)| *key == id) {
            return page.clone();
        }
        self.hosted.push((id, None));
        let workspace = self.workspace.clone();
        let view = cx.weak_entity();
        // These pages read which scope is selected here, so they are made
        // after this view has finished its own update.
        window.defer(cx, move |window, cx| {
            let page = match id {
                Setting::WritingTypography => crate::typography::panel(workspace, window, cx),
                Setting::Vault => Some(crate::scoped_preferences::panel(workspace, cx)),
                Setting::Gallery => workspace
                    .update(cx, |ws, cx| theme::gallery::page(ws, window, cx))
                    .ok(),
                Setting::Transfer => workspace.update(cx, |ws, cx| ws.transfer_page(cx)).ok(),
                Setting::Presets => workspace
                    .update(cx, |ws, cx| ws.presets_page(window, cx))
                    .ok()
                    .flatten(),
                Setting::Directory => workspace
                    .update(cx, |ws, cx| ws.directory_page(window, cx))
                    .ok()
                    .flatten(),
                _ => None,
            };
            let _ = view.update(cx, |this, cx| {
                if let Some(slot) = this.hosted.iter_mut().find(|(key, _)| *key == id) {
                    slot.1 = Some(page);
                    cx.notify();
                }
            });
        });
        None
    }

    /// One palette per card, drawn in its own colours.
    fn palettes(
        &self,
        dark: bool,
        current: &str,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        use crate::accessibility::ActionExt;
        use gpui_kit::component::Icon;
        let mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        let colors = cx.theme().colors;
        let radius = cx.theme().radius;
        let chosen = theme::selected_theme(cx.global::<theme::ThemeCatalog>(), current, mode)
            .name
            .clone();
        let mut grid = h_flex().w_full().flex_wrap().gap_1();
        for (ix, name) in theme::theme_names(mode, cx).into_iter().enumerate() {
            let selected = name.as_str() == chosen.as_ref();
            let Some([page, side, text, accent, quiet]) = theme::swatches(&name, mode, cx) else {
                continue;
            };
            let pick = name.clone();
            let line = |width: f32, height: f32, color: Hsla| {
                div().w(px(width)).h(px(height)).rounded_full().bg(color)
            };
            grid = grid.child(
                v_flex()
                    .id((
                        if dark {
                            "dark-palette"
                        } else {
                            "light-palette"
                        },
                        ix,
                    ))
                    .named_action(format!("{label} · {name}"), colors.ring)
                    .aria_selected(selected)
                    .cursor_pointer()
                    .w(px(134.))
                    .p_1p5()
                    .gap_1p5()
                    .rounded(radius)
                    .when(selected, |card| {
                        card.bg(colors.muted_foreground.opacity(0.16))
                    })
                    .when(!selected, |card| {
                        card.hover(move |s| s.bg(colors.muted_foreground.opacity(0.08)))
                    })
                    .child(
                        h_flex()
                            .h(px(48.))
                            .items_start()
                            .rounded_sm()
                            .overflow_hidden()
                            .border_1()
                            .border_color(colors.border)
                            .bg(page)
                            .child(div().w(px(28.)).h_full().bg(side))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .p_2()
                                    .gap_1()
                                    .child(line(40., 4., text))
                                    .child(line(72., 3., quiet))
                                    .child(line(54., 3., quiet))
                                    .child(line(28., 4., accent)),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_label()
                                    .when(selected, |name| name.font_semibold())
                                    .when(!selected, |name| {
                                        name.text_color(colors.muted_foreground)
                                    })
                                    .child(name),
                            )
                            .when(selected, |row| {
                                row.child(Icon::new(gpui_kit::assets::IconName::Check).size_3p5())
                            }),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let name = pick.clone();
                        this.update_setting(
                            cx,
                            |s| {
                                if dark {
                                    s.dark_theme = name;
                                } else {
                                    s.light_theme = name;
                                }
                            },
                            window,
                        );
                    })),
            );
        }
        v_flex()
            .gap_1p5()
            .child(div().text_label().child(label))
            .child(grid)
    }

    /// Folder, file name and the next file of one kind of dated note.
    fn note_row(
        cx: &App,
        id: Setting,
        name: &'static str,
        folder: (&'static str, &Entity<InputState>),
        format: (&'static str, &Entity<InputState>),
    ) -> gpui_kit::Div {
        let example = filename_example(
            id,
            &format.1.read(cx).value(),
            chrono::Local::now().naive_local(),
        )
        .unwrap_or_default();
        h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .child(div().w(px(104.)).flex_none().text_label().child(name))
            .child(
                div()
                    .flex_1()
                    .min_w(px(90.))
                    .child(Input::new(folder.1).aria_label(folder.0).w_full()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(90.))
                    .child(Input::new(format.1).aria_label(format.0).w_full()),
            )
            .child(
                div()
                    .id(("filename-example", id as usize))
                    .role(Role::Label)
                    .aria_label(format!("{} · {example}", format.0))
                    .w(px(128.))
                    .flex_none()
                    .truncate()
                    .text_caption()
                    .text_color(cx.theme().muted_foreground)
                    .child(example),
            )
    }

    fn note_columns(language: Language, cx: &App) -> gpui_kit::Div {
        let heading = |text: &'static str| {
            crate::workspace_design::Metrics::get(cx)
                .section(text, cx)
                .flex_1()
                .min_w(px(90.))
        };
        h_flex()
            .w_full()
            .gap_2()
            .child(div().w(px(104.)).flex_none())
            .child(heading(language.text("Folder", "Mappe")))
            .child(heading(language.text("File name", "Filnavn")))
            .child(
                heading(language.text("Next file", "Neste fil"))
                    .flex_none()
                    .w(px(128.)),
            )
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
        let snippets = cx
            .global::<crate::style_snippets::StyleSnippetCatalog>()
            .snapshot
            .clone();
        let mut rows = v_flex()
            .id("settings-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.nav.scroll)
            .gap_3()
            .px_5()
            .py_4();
        // A category lays its rows out together. A single result stands alone.
        let whole = matches!(page, Target::Category(_));
        let vault_open = settings.last_vault.is_some();
        // On pages where every control follows the selector, the selector
        // itself names the scope. Mixed pages also need a boundary at each change.
        // Extensions come in three kinds. Each has a tab of its own.
        let tabs = if page == Target::Category(Category::Extensions) {
            catalog::extension_tabs(settings)
        } else {
            Vec::new()
        };
        let tab = (tabs.len() > 1).then(|| {
            tabs.iter()
                .map(|tab| tab.0)
                .find(|id| *id == self.extensions_tab)
                .unwrap_or(tabs[0].0)
        });
        if let Some(tab) = tab {
            let ids: Vec<Setting> = tabs.iter().map(|tab| tab.0).collect();
            rows = rows.child(
                h_flex().flex_shrink_0().child(
                    TabBar::new("extensions-tabs")
                        .segmented()
                        .selected_index(ids.iter().position(|id| *id == tab).unwrap_or(0))
                        .children(
                            tabs.iter()
                                .map(|&(_, en, nb)| choice(language.text(en, nb))),
                        )
                        .on_click(cx.listener(move |this, &ix: &usize, _, cx| {
                            if let Some(&id) = ids.get(ix) {
                                this.extensions_tab = id;
                                this.nav.scroll.set_offset(Point::default());
                                cx.notify();
                            }
                        })),
                ),
            );
        }
        let shown: Vec<Setting> = page
            .controls(settings)
            .filter(|&id| tab.is_none_or(|tab| catalog::extension_tab(id) == tab))
            .collect();
        let show_headings = shown.iter().any(|id| id.scope() != Scope::Selected);
        let mut previous_scope = None;
        for id in shown {
            let label = id.label(language);
            let scope = id.scope();
            let inheritable = editing_vault && scope == Scope::Selected && !id.fields().is_empty();
            let muted = cx.theme().muted_foreground;
            let grouped_terminal = matches!(page, Target::Category(Category::Terminal));
            if grouped_terminal && id == Setting::TerminalFont {
                rows = rows.child(
                    crate::workspace_design::Metrics::get(cx)
                        .section("Terminal", cx)
                        .mt_2()
                        .font_semibold()
                        .text_color(cx.theme().foreground),
                );
            }
            if whole && id == Setting::DailyFolder {
                rows = rows.child(Self::note_columns(language, cx).mt_2());
            }
            // The row above already holds this field.
            let mut folded = false;
            let terminal_label = |text: &'static str| {
                if grouped_terminal {
                    text
                } else {
                    label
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
                        .text_caption()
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
                Setting::Dark => self.palettes(true, &settings.dark_theme, label, cx),
                Setting::Light => self.palettes(false, &settings.light_theme, label, cx),
                Setting::Gallery if whole => v_flex().child(self.page_link(
                    id,
                    label,
                    language.text(
                        "Browse more palettes, try them on this note and install the ones you like.",
                        "Se flere paletter, prøv dem på dette notatet og installer dem du liker.",
                    ),
                    language.text("Browse…", "Bla gjennom…"),
                    cx,
                )),
                Setting::Gallery => v_flex().children(self.hosted(id, window, cx).flatten()),
                Setting::Themes => v_flex().gap_2()
                    .child(Self::described(
                        cx,
                        settings.language.text("Your own palette", "Egen palett"),
                        settings.language.text(
                            "Edit the colours here, or create a JSON copy, reload themes and choose it above.",
                            "Rediger fargene her, eller lag en JSON-kopi, last inn temaer på nytt og velg den over.",
                        ),
                        h_flex()
                            .gap_1()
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
                    ))
                    .when(self.theme_write_failed, |view| {
                        view.child(
                            div()
                                .text_caption()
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
                                    .text_caption()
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
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0p5()
                                    .child(
                                        crate::workspace_design::Metrics::get(cx)
                                            .section(label, cx)
                                            .font_semibold()
                                            .text_color(cx.theme().foreground),
                                    )
                                    .child(div().text_caption().text_color(muted).child(
                                        settings.language.text(
                                            "Reusable note styles, kept as JSON files.",
                                            "Gjenbrukbare notatstiler, lagret som JSON-filer.",
                                        ),
                                    )),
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
                            )
                            .child(
                                Button::new("open-style-snippets")
                                    .small()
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
                            ),
                    )
                    .when(
                        self.snippets_folder_failed,
                        |view| {
                            view.child(
                                div()
                                    .text_caption()
                                    .text_color(cx.theme().danger)
                                    .child(settings.language.text(
                                        "Could not open the snippets folder. Check folder permissions.",
                                        "Kunne ikke åpne utdragsmappen. Sjekk mappetillatelser.",
                                    )),
                            )
                        },
                    )
                    .when(!snippets.entries().is_empty(), |view| view.child(
                        div()
                            .text_caption()
                            .text_color(cx.theme().muted_foreground)
                            .child(settings.language.text(
                                "These switches follow the current scope. A note can also select a snippet through cssclasses.",
                                "Bryterne gjelder valgt område. Et notat kan også velge et stilutdrag med cssclasses.",
                            )),
                    ))
                    .children(
                        snippets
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
                        snippets.entries().is_empty(),
                        |view| {
                            view.child(crate::dialogs::empty_panel(
                                assets::IconName::Palette,
                                settings.language.text(
                                    "No style snippets yet",
                                    "Ingen stilutdrag ennå",
                                ),
                                settings.language.text(
                                    "A snippet is a JSON file of note styles. Choose Open folder, add a file, then Reload.",
                                    "Et stilutdrag er en JSON-fil med notatstiler. Velg Åpne mappe, legg til en fil og velg Last inn.",
                                ),
                                cx,
                            ))
                        },
                    )
                    .children(
                        snippets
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
                                            .text_caption()
                                            .text_color(cx.theme().danger)
                                            .child(warning.filename.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_caption()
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
                                    .text_caption()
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
                    .gap_2()
                    .when(whole, |view| {
                        view.child(
                            crate::workspace_design::Metrics::get(cx)
                                .section(label, cx)
                                .mt_2()
                                .font_semibold()
                                .text_color(cx.theme().foreground),
                        )
                    })
                    .children(self.hosted(id, window, cx).flatten()),
                Setting::Language => v_flex().gap_2()
                    .child(Self::row(
                        cx,
                        label,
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
                Setting::Vault if whole => v_flex().child(self.page_link(
                    id,
                    if vault_open {
                        label
                    } else {
                        language.text("App defaults and note style", "Standardvalg og notatstil")
                    },
                    language.text(
                        "See every choice at a glance, put one back, and set the style classes of the open note.",
                        "Se alle valgene samlet, sett ett tilbake, og velg stilklasser for det åpne notatet.",
                    ),
                    language.text("Review…", "Se gjennom…"),
                    cx,
                )),
                Setting::Vault => v_flex().children(self.hosted(id, window, cx).flatten()),
                Setting::Transfer if whole => v_flex().child(self.page_link(
                    id,
                    label,
                    language.text(
                        "Save your choices to a file, or bring them in from another computer.",
                        "Lagre valgene dine i en fil, eller hent dem inn fra en annen maskin.",
                    ),
                    language.text("Export or import…", "Eksporter eller importer…"),
                    cx,
                )),
                Setting::Transfer => v_flex().children(self.hosted(id, window, cx).flatten()),
                Setting::Presets if whole => v_flex().child(self.page_link(
                    id,
                    label,
                    language.text(
                        "Writer, Knowledge, Journal, Projects and Developer set the note view, panels and toolbars together.",
                        "Skriving, Kunnskap, Dagbok, Prosjekter og Utvikling setter notatvisning, paneler og verktøylinjer samlet.",
                    ),
                    language.text("Choose…", "Velg…"),
                    cx,
                )),
                Setting::Presets => {
                    let page = self.hosted(id, window, cx);
                    v_flex()
                        .when(page == Some(None), |view| {
                            view.child(div().text_label().text_color(muted).child(language.text(
                                "Open a vault to use workspace presets.",
                                "Åpne et hvelv for å bruke forhåndsvalg.",
                            )))
                        })
                        .children(page.flatten())
                }
                Setting::Layouts => v_flex().children(
                    self.workspace
                        .update(cx, |ws, cx| ws.layouts_page(cx))
                        .ok(),
                ),
                Setting::Panels => v_flex().children(
                    self.workspace
                        .update(cx, |ws, cx| ws.panels_page(cx))
                        .ok(),
                ),
                Setting::PluginAccess => v_flex().children(
                    self.workspace
                        .update(cx, |ws, cx| ws.plugins_page(cx))
                        .ok(),
                ),
                Setting::Directory => {
                    let page = self.hosted(id, window, cx);
                    v_flex()
                        .gap_2()
                        .child(
                            crate::workspace_design::Metrics::get(cx)
                                .section(label, cx)
                                .font_semibold()
                                .text_color(cx.theme().foreground),
                        )
                        .when(page == Some(None), |view| {
                            view.child(div().text_label().text_color(muted).child(
                                if crate::extensions::v2::safe_mode() {
                                    language.text(
                                        "Safe mode skips all third-party plugins.",
                                        "Sikker modus hopper over alle tredjepartsutvidelser.",
                                    )
                                } else {
                                    language.text(
                                        "Open a vault to browse plugins.",
                                        "Åpne et hvelv for å finne utvidelser.",
                                    )
                                },
                            ))
                        })
                        .children(page.flatten())
                }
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
                    .child(Self::row(
                        cx,
                        label,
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
                        label,
                        Switch::new("vim-mode").accessibility_label(settings.language.text("Vim mode", "Vim-modus"))
                            .checked(settings.vim_mode)
                            .on_click(cx.listener(|this, checked, window, cx| {
                                let checked = *checked;
                                this.update_setting(cx, |s| s.vim_mode = checked, window);
                            })),
                    )),
                Setting::OtherFiles => v_flex().gap_2()
                    .child(Self::described(cx, settings.language.text("Show non-Markdown files", "Vis andre filer enn Markdown"),
                        language.text(
                            "Images, PDFs and other files appear in the file tree beside your notes.",
                            "Bilder, PDF-er og andre filer vises i filtreet sammen med notatene.",
                        ),
                        Switch::new("show-other-files").accessibility_label(settings.language.text("Show non-Markdown files", "Vis andre filer enn Markdown"))
                            .checked(settings.show_other_files)
                            .on_click(cx.listener(|this, checked, window, cx| {
                                let checked = *checked;
                                this.update_setting(cx, |s| s.show_other_files = checked, window);
                            })))),
                Setting::Properties => {
                    let choices = TabBar::new("properties-default").segmented()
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
                        }, window)));
                    v_flex().gap_1().child(if settings.last_vault.is_some() {
                        Self::described(
                            cx,
                            label,
                            language.text(
                                "This layout is saved for the current vault.",
                                "Oppsettet lagres for dette hvelvet.",
                            ),
                            choices,
                        )
                    } else {
                        Self::row(cx, label, choices)
                    })
                }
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
                    .child(Self::row(
                        cx,
                        label,
                        TabBar::new("extract-behavior")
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
                        label,
                        Switch::new("spellcheck-enabled").accessibility_label(settings.language.text("Spell checking", "Stavekontroll"))
                            .disabled(!spellcheck::is_supported())
                            .checked(settings.spellcheck_enabled)
                            .on_click(cx.listener(|this, checked, window, cx| {
                                let checked = *checked;
                                this.update_setting(cx, |s| s.spellcheck_enabled = checked, window);
                            })),
                    ))
                    .child(self.spell_languages(settings, cx)),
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
                Setting::Shown => {
                    let hidden = settings.graph_hidden;
                    let show = |id: &'static str,
                                name: &'static str,
                                shown: bool,
                                set: fn(&mut crate::settings::GraphHidden, bool)| {
                        Self::row(
                            cx,
                            name,
                            Switch::new(id)
                                .accessibility_label(name)
                                .checked(shown)
                                .on_click(cx.listener(move |this, checked: &bool, window, cx| {
                                    let hide = !*checked;
                                    this.update_setting(cx, |s| set(&mut s.graph_hidden, hide), window);
                                })),
                        )
                        .pl_3()
                    };
                    // The three switches answer one question, so its name
                    // stands over them.
                    v_flex()
                        .gap_1()
                        .child(div().min_h(px(24.)).text_label().child(label))
                        .child(show(
                            "graph-shows-orphans",
                            language.text("Notes without links", "Notater uten lenker"),
                            !hidden.orphans,
                            |hidden, hide| hidden.orphans = hide,
                        ))
                        .child(show(
                            "graph-shows-unresolved",
                            language.text("Notes not written yet", "Notater som ikke er skrevet"),
                            !hidden.unresolved,
                            |hidden, hide| hidden.unresolved = hide,
                        ))
                        .child(show(
                            "graph-shows-attachments",
                            language.text("Images", "Bilder"),
                            !hidden.attachments,
                            |hidden, hide| hidden.attachments = hide,
                        ))
                }
                Setting::TerminalFont => v_flex().gap_2()
                .child(Self::row(cx, terminal_label(language.text("Font", "Skrifttype")), Input::new(&self.terminal_font_input).aria_label(settings.language.text("Font", "Skrifttype")).w(px(180.)))),
                Setting::TerminalSize => v_flex().gap_2()
                .child(Self::row(cx, terminal_label(language.text("Font size", "Skriftstørrelse")), Input::new(&self.terminal_size_input).aria_label(settings.language.text("Font size", "Skriftstørrelse")).w(px(90.)))),
                Setting::Shell => v_flex().gap_2()
                .child(Self::row(cx, terminal_label(language.text("Shell", "Kommandotolk")), Input::new(&self.terminal_shell_input).aria_label(settings.language.text("Shell", "Kommandotolk")).w(px(180.))))
                .child(div().text_label().text_color(cx.theme().muted_foreground).child(if cfg!(windows) {
                    settings.language.text(
                        "Leave the shell blank for Windows PowerShell. Changes apply to new tabs.",
                        "La kommandotolk stå tom for å bruke Windows PowerShell. Endringen gjelder nye faner.")
                } else { settings.language.text(
                    "Use an installed monospace or Nerd Font. Leave shell blank to use $SHELL. Shell changes apply to new tabs; existing zsh/Oh My Zsh configuration is preserved.",
                    "Bruk en installert monospace- eller Nerd Font. La kommandotolk stå tom for å bruke $SHELL. Endringen gjelder nye faner; eksisterende zsh-/Oh My Zsh-oppsett beholdes.") })),
                Setting::Attachments => v_flex().gap_2()
                    .child(Self::described(
                        cx,
                        settings.language.text("Attachment folder", "Vedleggsmappe"),
                        language.text(
                            "Pasted and dropped files are saved here, inside the vault.",
                            "Filer du limer eller slipper inn, lagres her i hvelvet.",
                        ),
                        Input::new(&self.attachments_input).aria_label(settings.language.text("Attachment folder", "Vedleggsmappe")).w(px(180.)),
                    ))
                    .children(folder_error(&self.attachments_input, cx)),
                Setting::Templates => v_flex().gap_2()
                    .child(Self::described(
                        cx,
                        settings.language.text("Template folder", "Malmappe"),
                        language.text(
                            "Notes in this folder are offered when you insert or start from a template.",
                            "Notater i denne mappen tilbys når du setter inn eller starter fra en mal.",
                        ),
                        Input::new(&self.templates_input).aria_label(settings.language.text("Template folder", "Malmappe")).w(px(180.)),
                    ))
                    .children(folder_error(&self.templates_input, cx)),
                Setting::DailyFolder if whole => v_flex().gap_2()
                    .child(Self::note_row(
                        cx,
                        Setting::DailyFormat,
                        language.text("Daily", "Dag"),
                        (language.text("Daily note folder", "Mappe for dagsnotater"), &self.daily_dir_input),
                        (language.text("Daily note format", "Format for dagsnotater"), &self.daily_format_input),
                    ))
                    .children(folder_error(&self.daily_dir_input, cx)),
                Setting::UniqueFolder if whole => v_flex().gap_2()
                    .child(Self::note_row(
                        cx,
                        Setting::UniqueFormat,
                        language.text("Unique", "Unik"),
                        (language.text("Unique note folder", "Mappe for unike notater"), &self.unique_dir_input),
                        (language.text("Unique note format", "Format for unike notater"), &self.unique_format_input),
                    ))
                    .children(folder_error(&self.unique_dir_input, cx)),
                Setting::DailyFormat | Setting::UniqueFormat if whole => {
                    folded = true;
                    v_flex()
                }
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
                    if whole {
                        let name = [
                            language.text("Weekly", "Uke"),
                            language.text("Monthly", "Måned"),
                            language.text("Quarterly", "Kvartal"),
                            language.text("Yearly", "År"),
                        ][index];
                        v_flex().gap_2()
                            .child(Self::note_row(cx, id, name, (folder_label, dir), (format_label, format)))
                            .children(folder_error(dir, cx))
                    } else {
                        v_flex().gap_3()
                            .child(Self::row(cx, folder_label, Input::new(dir).aria_label(folder_label).w(px(180.))))
                            .children(folder_error(dir, cx))
                            .child(Self::format_row(cx, id, format_label, format))
                    }
                }
                Setting::Hotkeys => v_flex().child(self.hotkeys_section(language, window, cx)),
                Setting::Agents => v_flex().child(Self::described(
                    cx,
                    label,
                    language.text(
                        "Choose which agents Rísta can start, and the command each one runs.",
                        "Velg hvilke agenter Rísta kan starte, og kommandoen hver av dem kjører.",
                    ),
                    Button::new("agent-setup").small()
                        .label(language.text("Set up…", "Sett opp…"))
                        .accessibility_label(label)
                        .on_click(cx.listener(|this, _, _, cx| {
                            // Agents are set up beside their conversation.
                            in_workspace(&this.workspace, cx, |ws, window, cx| {
                                window.activate_window();
                                ws.show_agent_setup(window, cx);
                            });
                        })),
                )),
                Setting::Plugins | Setting::Config => {
                    let plugin = id == Setting::Plugins;
                    let (name, hint) = if plugin {
                        (
                            language.text("Extensions folder", "Utvidelsesmappe"),
                            language.text(
                                "JSON tools and agent presets live here. The tool list reads the folder each time it opens.",
                                "JSON-verktøy og agentoppsett ligger her. Verktøylisten leser mappen hver gang den åpnes.",
                            ),
                        )
                    } else {
                        (
                            language.text("Settings folder", "Innstillingsmappe"),
                            language.text(
                                "Rísta keeps app preferences in settings.json and custom shortcuts in keymap.json. Quit before editing these files.",
                                "Rísta lagrer innstillinger i settings.json og egne snarveier i keymap.json. Avslutt før du redigerer filene.",
                            ),
                        )
                    };
                    v_flex().gap_2()
                        .child(Self::described(cx, name, hint,
                            Button::new(("settings-folder", id as usize)).small()
                                .label(language.text("Open folder", "Åpne mappe"))
                                .accessibility_label(label)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let path = if plugin { crate::extensions::user_dir() } else { crate::settings::config_dir() };
                                    this.folder_failed = std::fs::create_dir_all(&path).err().map(|_| id);
                                    if this.folder_failed.is_none() {
                                        cx.reveal_path(&path);
                                    }
                                    cx.notify();
                                }))))
                        .when(self.folder_failed == Some(id), |view| {
                            view.child(div().text_caption().text_color(cx.theme().danger)
                                .child(language.text("Could not open the folder.", "Kunne ikke åpne mappen.")))
                        })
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
            if folded && reset_label.is_none() {
                continue;
            }
            // A folded setting has no row of its own. Name it on this line.
            let reset_label = reset_label.map(|value| {
                if folded {
                    format!("{label} · {value}")
                } else {
                    value
                }
            });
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
                                    .text_caption()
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
                                        // Reset disappears. Keep Tab and Escape in the window.
                                        this.nav
                                            .search
                                            .update(cx, |input, cx| input.focus(window, cx));
                                    })),
                            ),
                    )
                });
            let heading = scope.label(language, editing_vault);
            if show_headings && previous_scope != Some(heading) {
                rows = rows.child(
                    v_flex()
                        .flex_shrink_0()
                        .gap_1()
                        .when(previous_scope.is_some(), |group| {
                            group.border_t_1().border_color(cx.theme().border).pt_2()
                        })
                        .child(
                            crate::workspace_design::Metrics::get(cx)
                                .section(heading, cx)
                                .id(("settings-scope-heading", id as usize))
                                .role(Role::Heading)
                                .aria_label(heading)
                                .text_color(cx.theme().foreground)
                                .font_semibold(),
                        )
                        .child(block),
                );
            } else {
                rows = rows.child(block);
            }
            previous_scope = Some(heading);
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

/// Two workspaces can have their Settings open, so the vault is in the name.
fn window_title(settings: &Settings) -> SharedString {
    let name = settings.language.text("Settings", "Innstillinger");
    match settings
        .last_vault
        .as_deref()
        .and_then(|root| root.file_name())
    {
        Some(vault) => format!("{name} – {}", vault.to_string_lossy()).into(),
        None => name.into(),
    }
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
