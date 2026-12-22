//! Persisted user settings — a small JSON file, no database.

use gpui_kit::component::theme::ThemeMode;
use gpui_kit::{App, WindowAppearance};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowGeometry {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl Default for WindowGeometry {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 800.0,
            maximized: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowSession {
    pub id: u64,
    pub geometry: Option<WindowGeometry>,
    #[serde(deserialize_with = "crate::panel_layout::read_layout")]
    pub panel_layout: crate::panel_layout::PanelLayout,
    pub properties_visibility: Option<PropertiesVisibility>,
    pub sidebar_width: Option<f32>,
    pub dock_width: Option<f32>,
    pub dock_heights: std::collections::BTreeMap<String, f32>,
    pub last_vault: Option<PathBuf>,
    pub active_folder: Option<PathBuf>,
    pub open_tabs: Vec<String>,
    pub active_tab: Option<String>,
    pub editor_session: Option<crate::editor_layout::Snapshot>,
    pub view_mode: ViewMode,
    pub pinned_tabs: Vec<String>,
    pub sidebar_collapsed: bool,
    pub inspector_open: bool,
    pub graph_dock_open: bool,
    pub agent_open: bool,
    pub toolbar_layout: crate::toolbar_layout::ToolbarLayout,
    pub panes: SidebarPanes,
    pub expanded_folders: std::collections::HashMap<String, Vec<String>>,
}

impl WindowSession {
    pub fn from_settings(id: u64, settings: &Settings) -> Self {
        Self {
            id,
            geometry: None,
            panel_layout: settings.panel_layout.clone(),
            properties_visibility: Some(settings.properties_visibility),
            sidebar_width: settings
                .sidebar_width
                .filter(|width| valid_sidebar_width(*width)),
            dock_width: settings.dock_width.filter(|width| valid_dock_width(*width)),
            dock_heights: settings.dock_heights.clone(),
            last_vault: settings.last_vault.clone(),
            active_folder: settings.active_folder.clone(),
            open_tabs: settings.open_tabs.clone(),
            active_tab: settings.active_tab.clone(),
            editor_session: settings.editor_session.clone(),
            view_mode: settings.view_mode,
            pinned_tabs: settings.pinned_tabs.clone(),
            sidebar_collapsed: settings.sidebar_collapsed,
            inspector_open: settings.inspector_open,
            graph_dock_open: settings.graph_dock_open,
            agent_open: settings.agent_open,
            toolbar_layout: settings.toolbar_layout.clone(),
            panes: settings.panes.clone(),
            expanded_folders: settings.expanded_folders.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    English,
    Norwegian,
}

impl Language {
    /// The right one of two built strings, for messages that name something.
    pub fn pick<T>(self, english: T, norwegian: T) -> T {
        match self {
            Self::English => english,
            Self::Norwegian => norwegian,
        }
    }

    pub fn text(self, english: &'static str, norwegian: &'static str) -> &'static str {
        match self {
            Self::English => english,
            Self::Norwegian => norwegian,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    #[default]
    Live,
    Source,
    Split,
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PropertiesVisibility {
    Expanded,
    #[default]
    Collapsed,
    Hidden,
}

/// What colors graph nodes: nothing, the top-level folder, or the first tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GraphColors {
    #[default]
    Off,
    Folder,
    Tag,
}

/// What the graph leaves off the map. Everything shows until it is hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GraphHidden {
    /// Notes and images with no link to or from them.
    pub orphans: bool,
    /// Links to notes that do not exist yet.
    pub unresolved: bool,
    /// Images, linked or not.
    pub attachments: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TreeSort {
    #[default]
    Name,
    Modified,
    Type,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LinkFormat {
    #[default]
    Shortest,
    Relative,
    Absolute,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(default)]
    pub(crate) vault_preferences:
        std::collections::BTreeMap<PathBuf, crate::scoped_preferences::Overrides>,
    #[serde(deserialize_with = "crate::writing::read_goals")]
    pub(crate) writing_goals: crate::writing::Goals,
    #[serde(deserialize_with = "crate::panel_layout::read_layout")]
    pub panel_layout: crate::panel_layout::PanelLayout,
    pub vault_panels: std::collections::BTreeMap<PathBuf, crate::panel_layout::VaultPanels>,
    pub terminal_shell: String,
    pub terminal_font: String,
    pub terminal_font_size: f32,
    pub expanded_folders: std::collections::HashMap<String, Vec<String>>,
    pub folder_file_list: bool,
    pub homes: std::collections::BTreeMap<PathBuf, crate::folder::home::Home>,
    pub preview_follows_source: bool,
    pub show_heading_rail: bool,
    pub show_other_files: bool,
    pub language: Language,
    pub inspector_open: bool,
    pub graph_dock_open: bool,
    pub agent_open: bool,
    pub toolbar_layout: crate::toolbar_layout::ToolbarLayout,
    pub active_folder: Option<PathBuf>,
    pub appearance: Appearance,
    pub density: crate::workspace_design::Density,
    #[serde(deserialize_with = "deserialize_theme_name")]
    pub dark_theme: String,
    #[serde(deserialize_with = "deserialize_theme_name")]
    pub light_theme: String,
    pub properties_visibility: PropertiesVisibility,
    pub graph_colors: GraphColors,
    /// Hops from the active note the local graph shows (1–3).
    #[serde(deserialize_with = "deserialize_graph_depth")]
    pub local_graph_depth: usize,
    pub graph_hidden: GraphHidden,
    /// Source editor font, resolved by name.
    pub editor_font_family: String,
    /// Shared note size. Keep the existing on-disk key for older profiles.
    pub editor_font_size: f32,
    pub ui_font_size: f32,
    #[serde(deserialize_with = "crate::typography::deserialize")]
    pub typography: crate::style_snippets::Typography,
    pub column_width: Option<f32>,
    pub soft_wrap: bool,
    pub show_line_numbers: bool,
    #[serde(default)]
    pub vim_mode: bool,
    pub prose: crate::prose::Options,
    pub spellcheck_enabled: bool,
    pub spellcheck_languages: Vec<String>,
    #[serde(default)]
    pub extract_behavior: crate::note_composer::ExtractBehavior,
    pub tab_size: usize,
    pub view_mode: ViewMode,
    pub sidebar_collapsed: bool,
    pub sidebar_width: Option<f32>,
    #[serde(default)]
    pub dock_width: Option<f32>,
    #[serde(default)]
    pub dock_heights: std::collections::BTreeMap<String, f32>,
    /// Sentence focus and its remembered strength are app preferences.
    pub focus_mode: bool,
    pub focus_dimming: crate::sentence_focus::Dimming,
    /// Typewriter mode: keep the caret vertically centred while typing.
    pub typewriter_mode: bool,
    /// The folder that was open last — reopened on launch.
    pub last_vault: Option<std::path::PathBuf>,
    /// Recently opened vaults, most recent first — the "Open recent vault" list.
    #[serde(default)]
    pub recent_vaults: Vec<std::path::PathBuf>,
    /// When each recent vault was last opened, in seconds since 1970. A
    /// vault from before this was kept has no entry and shows no date.
    pub recent_vault_opened: std::collections::BTreeMap<PathBuf, i64>,
    /// Vault-relative folder pasted/dropped images are copied into
    /// (the "attachment folder path").
    pub attachments_dir: String,
    #[serde(default)]
    pub link_format: LinkFormat,
    #[serde(default)]
    pub user_ignore_filters: Vec<String>,
    /// Vault-relative folder the template picker and the daily-note
    /// template live in (the template folder setting).
    #[serde(default = "default_templates_dir")]
    pub templates_dir: String,
    /// Vault-relative folder daily notes are created in (the daily-notes "new file location"; empty = vault root).
    #[serde(default)]
    pub daily_dir: String,
    /// Daily-note filename pattern in Moment syntax, e.g.
    /// `YYYY-MM-DD` → `2026-10-05.md` (the daily-notes
    /// "date format").
    #[serde(default = "default_daily_format")]
    pub daily_format: String,
    /// Vault-relative folder "New unique note" creates notes in (empty = vault root).
    #[serde(default)]
    pub unique_note_dir: String,
    /// Unique-note filename prefix in Moment syntax, e.g.
    /// `YYYYMMDDHHmm` → `202610091430.md` (the Zettelkasten prefix).
    #[serde(default = "default_unique_note_format")]
    pub unique_note_format: String,
    /// Periodic notes (the Periodic Notes plugin's settings): folder
    /// (empty = vault root) and Moment filename format per period.
    #[serde(default)]
    pub weekly_dir: String,
    #[serde(default = "default_weekly_format")]
    pub weekly_format: String,
    #[serde(default)]
    pub monthly_dir: String,
    #[serde(default = "default_monthly_format")]
    pub monthly_format: String,
    #[serde(default)]
    pub quarterly_dir: String,
    #[serde(default = "default_quarterly_format")]
    pub quarterly_format: String,
    #[serde(default)]
    pub yearly_dir: String,
    #[serde(default = "default_yearly_format")]
    pub yearly_format: String,
    /// A period uses its conventional file unless the entry overrides it.
    /// An empty value explicitly disables the conventional template.
    #[serde(default)]
    pub period_templates: std::collections::BTreeMap<String, String>,
    /// Folder templates: vault-relative folder (`""` = root) → template
    /// path relative to the vault. New notes in that folder start from it.
    #[serde(default)]
    pub folder_templates: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub vault_settings_import_dismissed: Vec<String>,
    /// Starred notes — absolute paths, shown pinned at the sidebar top.
    pub starred: Vec<String>,
    pub bookmarks: crate::bookmarks::Bookmarks,
    /// Which sidebar panes are expanded — persists across launches.
    pub panes: SidebarPanes,
    /// Document tabs open when the app closed — restored on launch.
    pub open_tabs: Vec<String>,
    /// Active tab's path (one of `open_tabs`) when the app closed.
    pub active_tab: Option<String>,
    /// The pane tree restored after the flat tab compatibility fields.
    #[serde(default)]
    pub editor_session: Option<crate::editor_layout::Snapshot>,
    /// Which `.base` view (index into `views:`) each opened `.base`
    /// file was last left on — note path → view index.
    pub base_views: std::collections::HashMap<String, usize>,
    /// Interactive header sort per `.base` view —
    /// `{path}::{view_name}` → (column header, descending).
    pub base_sorts: std::collections::HashMap<String, (String, bool)>,
    /// Pinned document tabs — survive close-others/close-right and
    /// show a pin glyph instead of the × button.
    pub pinned_tabs: Vec<String>,
    /// Readable line length — cap the editor at a centered column
    /// (the editor setting).
    pub readable_width: bool,
    /// File-tree ordering — the explorer offers name/modified.
    pub tree_sort: TreeSort,
    /// Persisted independent workspaces. Empty means the legacy flat fields
    /// should be migrated into one window by the window manager.
    #[serde(default)]
    pub window_sessions: Vec<WindowSession>,
    #[serde(default)]
    pub active_window_id: Option<u64>,
    #[serde(default)]
    pub workspace_layouts: std::collections::BTreeMap<String, WindowSession>,
    /// Presets describe presentation only. Never restore tabs from this catalog.
    #[serde(default)]
    pub workspace_presets: std::collections::BTreeMap<PathBuf, crate::workspace_presets::Catalog>,
    /// Style snippets enabled for all notes.
    #[serde(default)]
    pub enabled_style_snippets: Vec<String>,
}

fn default_true() -> bool {
    true
}

fn default_templates_dir() -> String {
    "templates".to_string()
}

fn default_daily_format() -> String {
    "YYYY-MM-DD".to_string()
}

fn default_unique_note_format() -> String {
    "YYYYMMDDHHmm".to_string()
}

/// ISO weeks — Monday-first like the calendar. Periodic Notes' own
/// default, `gggg-[W]ww`, also works (the calendar then starts Sunday).
fn default_weekly_format() -> String {
    "GGGG-[W]WW".to_string()
}

fn default_monthly_format() -> String {
    "YYYY-MM".to_string()
}

fn default_quarterly_format() -> String {
    "YYYY-[Q]Q".to_string()
}

fn default_yearly_format() -> String {
    "YYYY".to_string()
}

/// A periodic-note cadence. `Day` is the daily note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Day,
    Week,
    Month,
    Quarter,
    Year,
}

impl Period {
    pub const ALL: [Period; 5] = [
        Period::Day,
        Period::Week,
        Period::Month,
        Period::Quarter,
        Period::Year,
    ];

    /// `daily`, `weekly`, … — also the template file stem
    /// (`<templates_dir>/weekly.md`).
    pub fn name(self) -> &'static str {
        match self {
            Period::Day => "daily",
            Period::Week => "weekly",
            Period::Month => "monthly",
            Period::Quarter => "quarterly",
            Period::Year => "yearly",
        }
    }

    /// `date` moved by `n` periods (negative goes back); month steps
    /// clamp to the month's last day.
    pub fn shift(self, date: chrono::NaiveDate, n: i32) -> chrono::NaiveDate {
        let months = |m: i32| {
            let step = chrono::Months::new(m.unsigned_abs());
            if m >= 0 {
                date.checked_add_months(step)
            } else {
                date.checked_sub_months(step)
            }
            .unwrap_or(date)
        };
        match self {
            Period::Day => date + chrono::Duration::days(n as i64),
            Period::Week => date + chrono::Duration::weeks(n as i64),
            Period::Month => months(n),
            Period::Quarter => months(n * 3),
            Period::Year => months(n * 12),
        }
    }
}

pub const DEFAULT_NOTE_SIZE: f32 = 16.;
pub const DEFAULT_LINE_HEIGHT: f32 = 1.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NoteMetrics {
    pub size: f32,
    pub line_height: f32,
}

/// Period filenames use the start of the chosen date in every entry point.
/// A dot inside a Moment pattern is literal, not a file extension.
pub(crate) fn period_filename(date: chrono::NaiveDate, format: &str) -> String {
    let name = crate::bases::format_moment(date.and_time(chrono::NaiveTime::MIN), format);
    format!("{name}.md")
}

impl Settings {
    pub(crate) fn note_metrics(
        &self,
        typography: &crate::style_snippets::Typography,
    ) -> NoteMetrics {
        NoteMetrics {
            size: typography.body_size.unwrap_or(self.editor_font_size),
            line_height: typography.line_height.unwrap_or(DEFAULT_LINE_HEIGHT),
        }
    }

    /// Folder and Moment filename format for `period`'s notes.
    pub fn period(&self, period: Period) -> (&str, &str) {
        match period {
            Period::Day => (&self.daily_dir, &self.daily_format),
            Period::Week => (&self.weekly_dir, &self.weekly_format),
            Period::Month => (&self.monthly_dir, &self.monthly_format),
            Period::Quarter => (&self.quarterly_dir, &self.quarterly_format),
            Period::Year => (&self.yearly_dir, &self.yearly_format),
        }
    }

    pub fn period_mut(&mut self, period: Period) -> (&mut String, &mut String) {
        match period {
            Period::Day => (&mut self.daily_dir, &mut self.daily_format),
            Period::Week => (&mut self.weekly_dir, &mut self.weekly_format),
            Period::Month => (&mut self.monthly_dir, &mut self.monthly_format),
            Period::Quarter => (&mut self.quarterly_dir, &mut self.quarterly_format),
            Period::Year => (&mut self.yearly_dir, &mut self.yearly_format),
        }
    }
}

/// Expanded/collapsed state of the optional sidebar sections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarPanes {
    #[serde(default = "default_true")]
    pub starred: bool,
    #[serde(default = "default_true")]
    pub outline: bool,
    #[serde(default = "default_true")]
    pub backlinks: bool,
    #[serde(default = "default_true")]
    pub outgoing: bool,
    #[serde(default = "default_true")]
    pub tasks: bool,
    #[serde(default = "default_true")]
    pub calendar: bool,
    #[serde(default = "default_true")]
    pub tags: bool,
}

impl Default for SidebarPanes {
    fn default() -> Self {
        Self {
            starred: true,
            outline: true,
            backlinks: true,
            outgoing: true,
            tasks: true,
            calendar: true,
            tags: true,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            vault_preferences: Default::default(),
            writing_goals: Default::default(),
            panel_layout: Default::default(),
            vault_panels: Default::default(),
            terminal_shell: String::new(),
            terminal_font: if cfg!(target_os = "macos") {
                "Menlo"
            } else if cfg!(windows) {
                "Consolas"
            } else {
                "monospace"
            }
            .into(),
            terminal_font_size: 13.,
            expanded_folders: Default::default(),
            folder_file_list: false,
            homes: Default::default(),
            preview_follows_source: true,
            show_heading_rail: true,
            show_other_files: false,
            language: Language::default(),
            inspector_open: false,
            graph_dock_open: false,
            agent_open: false,
            toolbar_layout: Default::default(),
            active_folder: None,
            appearance: Appearance::Dark,
            density: Default::default(),
            dark_theme: crate::theme::NIGHT_THEME_NAME.to_string(),
            light_theme: crate::theme::DAY_THEME_NAME.to_string(),
            properties_visibility: PropertiesVisibility::default(),
            graph_colors: GraphColors::default(),
            local_graph_depth: 1,
            graph_hidden: GraphHidden::default(),
            editor_font_family: "SF Mono".to_string(),
            editor_font_size: DEFAULT_NOTE_SIZE,
            ui_font_size: 13.0,
            typography: Default::default(),
            column_width: None,
            soft_wrap: true,
            show_line_numbers: false,
            vim_mode: false,
            prose: Default::default(),
            spellcheck_enabled: cfg!(target_os = "macos"),
            spellcheck_languages: Vec::new(),
            extract_behavior: crate::note_composer::ExtractBehavior::default(),
            tab_size: 4,
            view_mode: ViewMode::Live,
            sidebar_collapsed: false,
            sidebar_width: None,
            dock_width: None,
            dock_heights: Default::default(),
            focus_mode: false,
            focus_dimming: Default::default(),
            typewriter_mode: false,
            last_vault: None,
            recent_vaults: Vec::new(),
            recent_vault_opened: std::collections::BTreeMap::new(),
            attachments_dir: "attachments".to_string(),
            link_format: LinkFormat::Shortest,
            user_ignore_filters: Vec::new(),
            templates_dir: default_templates_dir(),
            daily_dir: String::new(),
            daily_format: default_daily_format(),
            unique_note_dir: String::new(),
            unique_note_format: default_unique_note_format(),
            weekly_dir: String::new(),
            weekly_format: default_weekly_format(),
            monthly_dir: String::new(),
            monthly_format: default_monthly_format(),
            quarterly_dir: String::new(),
            quarterly_format: default_quarterly_format(),
            yearly_dir: String::new(),
            yearly_format: default_yearly_format(),
            period_templates: Default::default(),
            folder_templates: Default::default(),
            vault_settings_import_dismissed: Vec::new(),
            starred: Vec::new(),
            bookmarks: crate::bookmarks::Bookmarks::default(),
            panes: SidebarPanes::default(),
            open_tabs: Vec::new(),
            active_tab: None,
            editor_session: None,
            base_views: std::collections::HashMap::new(),
            base_sorts: std::collections::HashMap::new(),
            pinned_tabs: Vec::new(),
            readable_width: true,
            tree_sort: TreeSort::default(),
            window_sessions: Vec::new(),
            active_window_id: None,
            workspace_layouts: Default::default(),
            workspace_presets: Default::default(),
            enabled_style_snippets: Vec::new(),
        }
    }
}

pub(crate) fn valid_sidebar_width(width: f32) -> bool {
    width.is_finite() && (200.0..=420.0).contains(&width)
}

pub(crate) fn valid_dock_width(width: f32) -> bool {
    width.is_finite() && (220.0..=520.0).contains(&width)
}

/// Insert `root` at the front of `recent`: deduplicated, newest first, capped
/// at ten entries. Used for the "Open recent vault" list.
pub(crate) fn push_recent_vault(recent: &mut Vec<PathBuf>, root: &std::path::Path) {
    const MAX_RECENT_VAULTS: usize = 10;
    recent.retain(|existing| existing != root);
    recent.insert(0, root.to_path_buf());
    recent.truncate(MAX_RECENT_VAULTS);
}

/// Note that `root` was opened at `now`, and forget the vaults that have
/// left the recent list.
pub(crate) fn stamp_recent_vault(
    opened: &mut std::collections::BTreeMap<PathBuf, i64>,
    recent: &[PathBuf],
    root: &std::path::Path,
    now: i64,
) {
    opened.insert(root.to_path_buf(), now);
    opened.retain(|vault, _| recent.contains(vault));
}

/// Tests save settings as the app does, but never to the writer's profile.
/// Each runs on a thread of its own, and each thread has its own folder.
#[cfg(test)]
pub fn config_dir() -> PathBuf {
    thread_local! {
        static DIR: tempfile::TempDir =
            tempfile::tempdir().expect("tests need a temporary folder");
    }
    DIR.with(|dir| dir.path().to_path_buf())
}

#[cfg(not(test))]
pub fn config_dir() -> PathBuf {
    directories::ProjectDirs::from("no", "ogard", "rista")
        .map(|dirs| dirs.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn deserialize_theme_name<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<String, D::Error> {
    let name = String::deserialize(deserializer)?;
    Ok(match name.as_str() {
        "Rísta Night" => "Slate Night".into(),
        "Rísta Day" => "Slate Day".into(),
        _ => name,
    })
}

fn deserialize_graph_depth<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<usize, D::Error> {
    Ok(usize::deserialize(deserializer)?.clamp(1, 3))
}

pub fn config_path() -> PathBuf {
    config_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        let path = config_path();
        let mut settings: Self = match std::fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        };
        settings.bookmarks.migrate_stars(&settings.starred);
        settings
    }

    pub fn save(&self) {
        let dir = config_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(config_path(), json);
        }
    }

    pub(crate) fn save_checked(&self) -> std::io::Result<()> {
        use std::io::Write;
        use std::sync::atomic::{AtomicU64, Ordering};

        static TEMP_ID: AtomicU64 = AtomicU64::new(0);
        let path = config_path();
        let parent = path.parent().unwrap_or_else(|| std::path::Path::new("."));
        std::fs::create_dir_all(parent)?;
        let temporary = parent.join(format!(
            ".settings.{}.{}.tmp",
            std::process::id(),
            TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let serialized = serde_json::to_vec_pretty(self)?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let result = (|| {
            file.write_all(&serialized)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            std::fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    }

    /// Resolve the appearance pref into a concrete mode — `System`
    /// follows the OS appearance reported by the windowing layer.
    pub fn theme_mode(&self, cx: &mut App) -> ThemeMode {
        match self.appearance {
            Appearance::Dark => ThemeMode::Dark,
            Appearance::Light => ThemeMode::Light,
            Appearance::System => match cx.window_appearance() {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
                _ => ThemeMode::Light,
            },
        }
    }
}

/// Monospace families tried, in order, when the chosen editor font is not
/// installed: macOS, then common Linux, then Windows defaults.
const MONOSPACE_FALLBACKS: &[&str] = &[
    "Menlo",
    "DejaVu Sans Mono",
    "Ubuntu Mono",
    "Noto Sans Mono",
    "Liberation Mono",
    "Cascadia Mono",
    "Consolas",
];

/// The editor font the text system can load: `requested` when it is
/// installed, otherwise the first installed monospace fallback. "SF Mono"
/// ships inside Apple's apps but is not a family other apps can select, and
/// no Linux or Windows system has it, so without this the editor silently
/// falls back to a proportional font.
pub fn resolve_editor_font<'a>(requested: &'a str, installed: &[String]) -> &'a str {
    let has = |name: &str| installed.iter().any(|family| family == name);
    if has(requested) {
        return requested;
    }
    MONOSPACE_FALLBACKS
        .iter()
        .copied()
        .find(|family| has(family))
        .unwrap_or(requested)
}

/// Editor font candidates for the settings picker.
pub const EDITOR_FONTS: &[&str] = &[
    "SF Pro Text",
    "Inter",
    "Georgia",
    "iA Writer Duo",
    "SF Mono",
    "Menlo",
    "JetBrains Mono",
    "iA Writer Mono",
    "New York",
    "Charter",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_saves_to_its_own_folder_and_not_the_writers_profile() {
        let profile = directories::ProjectDirs::from("no", "ogard", "rista").unwrap();
        let mine = config_dir();
        assert!(!mine.starts_with(profile.config_dir()));
        assert_eq!(config_dir(), mine);
        assert_ne!(std::thread::spawn(config_dir).join().unwrap(), mine);

        let settings = Settings {
            sidebar_width: Some(311.),
            ..Settings::default()
        };
        settings.save();
        assert!(mine.join("settings.json").is_file());
        assert_eq!(Settings::load().sidebar_width, Some(311.));
    }

    #[test]
    fn note_zoom_uses_existing_preferences_and_respects_explicit_snippets() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"editor_font_size":22,"ui_font_size":11}"#).unwrap();
        let mut typography = crate::style_snippets::Typography::default();
        assert_eq!(
            settings.note_metrics(&typography),
            NoteMetrics {
                size: 22.,
                line_height: DEFAULT_LINE_HEIGHT
            }
        );
        settings.ui_font_size = 14.;
        typography.line_height = Some(1.8);
        assert_eq!(
            settings.note_metrics(&typography),
            NoteMetrics {
                size: 22.,
                line_height: 1.8
            }
        );
        typography.body_size = Some(32.);
        settings.editor_font_size = DEFAULT_NOTE_SIZE;
        assert_eq!(
            settings.note_metrics(&typography),
            NoteMetrics {
                size: 32.,
                line_height: 1.8
            }
        );
    }

    #[test]
    fn editor_font_falls_back_to_an_installed_monospace_family() {
        let installed = ["Helvetica".to_string(), "Menlo".to_string()];
        assert_eq!(resolve_editor_font("SF Mono", &installed), "Menlo");
        assert_eq!(resolve_editor_font("Helvetica", &installed), "Helvetica");
        let linux = ["DejaVu Sans".to_string(), "DejaVu Sans Mono".to_string()];
        assert_eq!(resolve_editor_font("SF Mono", &linux), "DejaVu Sans Mono");
        let without_mono = ["Helvetica".to_string()];
        assert_eq!(resolve_editor_font("SF Mono", &without_mono), "SF Mono");
    }

    #[test]
    fn older_settings_keep_defaults_and_new_preferences_roundtrip() {
        let mut settings: Settings = serde_json::from_str(r#"{"appearance":"light"}"#).unwrap();
        assert_eq!(
            settings.extract_behavior,
            crate::note_composer::ExtractBehavior::Link
        );
        assert_eq!(
            settings.properties_visibility,
            PropertiesVisibility::Collapsed
        );
        assert_eq!(settings.spellcheck_enabled, cfg!(target_os = "macos"));
        assert!(settings.spellcheck_languages.is_empty());
        assert!(!settings.vim_mode);
        settings.vim_mode = true;
        assert_eq!(settings.dark_theme, crate::theme::NIGHT_THEME_NAME);
        assert!(!settings.show_other_files);
        settings.show_other_files = true;
        settings.tree_sort = TreeSort::Type;
        settings.dark_theme = "Rose Night".into();
        settings.light_theme = "Fjord Day".into();
        settings.properties_visibility = PropertiesVisibility::Hidden;
        settings.spellcheck_enabled = true;
        settings.spellcheck_languages = vec!["en_US".into(), "nb_NO".into()];
        settings.extract_behavior = crate::note_composer::ExtractBehavior::Embed;
        let restored: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(restored.dark_theme, "Rose Night");
        assert!(restored.show_other_files);
        assert_eq!(restored.tree_sort, TreeSort::Type);
        assert_eq!(restored.light_theme, "Fjord Day");
        assert_eq!(restored.properties_visibility, PropertiesVisibility::Hidden);
        assert!(restored.spellcheck_enabled);
        assert!(restored.vim_mode);
        assert_eq!(
            restored.spellcheck_languages,
            vec!["en_US".to_string(), "nb_NO".to_string()]
        );
        assert_eq!(
            restored.extract_behavior,
            crate::note_composer::ExtractBehavior::Embed
        );
    }

    #[test]
    fn a_recent_vault_keeps_the_time_it_was_last_opened() {
        let mut recent = Vec::new();
        let mut opened = std::collections::BTreeMap::new();
        for (index, at) in [(0, 100), (1, 200), (0, 300)] {
            let root = PathBuf::from(format!("/v{index}"));
            push_recent_vault(&mut recent, &root);
            stamp_recent_vault(&mut opened, &recent, &root, at);
        }
        assert_eq!(opened[std::path::Path::new("/v0")], 300);
        assert_eq!(opened[std::path::Path::new("/v1")], 200);
        // A vault that drops off the list takes its time with it.
        for index in 2..12 {
            let root = PathBuf::from(format!("/v{index}"));
            push_recent_vault(&mut recent, &root);
            stamp_recent_vault(&mut opened, &recent, &root, 400);
        }
        assert_eq!(opened.len(), recent.len());
        assert!(!opened.contains_key(std::path::Path::new("/v1")));
        // A profile from before the times were kept still loads.
        let old: Settings = serde_json::from_str(r#"{"recent_vaults":["/v0"]}"#).unwrap();
        assert!(old.recent_vault_opened.is_empty());
    }

    #[test]
    fn graph_settings_default_roundtrip_and_clamp_depth() {
        let old: Settings = serde_json::from_str(r#"{"appearance":"light"}"#).unwrap();
        assert_eq!(old.graph_colors, GraphColors::Off);
        assert_eq!(old.local_graph_depth, 1);
        // A profile from before the filters shows everything.
        assert_eq!(old.graph_hidden, GraphHidden::default());
        assert!(!old.graph_hidden.orphans);
        let mut settings = old;
        settings.graph_colors = GraphColors::Tag;
        settings.local_graph_depth = 3;
        settings.graph_hidden.orphans = true;
        let restored: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(restored.graph_colors, GraphColors::Tag);
        assert_eq!(restored.local_graph_depth, 3);
        assert!(restored.graph_hidden.orphans);
        assert!(!restored.graph_hidden.unresolved);
        let partial: Settings =
            serde_json::from_str(r#"{"graph_hidden":{"attachments":true}}"#).unwrap();
        assert!(partial.graph_hidden.attachments && !partial.graph_hidden.orphans);
        let high: Settings = serde_json::from_str(r#"{"local_graph_depth":9}"#).unwrap();
        assert_eq!(high.local_graph_depth, 3);
        let low: Settings = serde_json::from_str(r#"{"local_graph_depth":0}"#).unwrap();
        assert_eq!(low.local_graph_depth, 1);
    }

    #[test]
    fn theme_defaults_migrate_only_legacy_original_names() {
        let defaults: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(defaults.dark_theme, "Graphite Night");
        assert_eq!(defaults.light_theme, "Graphite Day");
        let migrated: Settings =
            serde_json::from_str(r#"{"dark_theme":"Rísta Night","light_theme":"Rísta Day"}"#)
                .unwrap();
        assert_eq!(migrated.dark_theme, "Slate Night");
        assert_eq!(migrated.light_theme, "Slate Day");
        let custom: Settings =
            serde_json::from_str(r#"{"dark_theme":"Fjord Night","light_theme":"Rose Day"}"#)
                .unwrap();
        assert_eq!(custom.dark_theme, "Fjord Night");
        assert_eq!(custom.light_theme, "Rose Day");
        let preserved: Settings = serde_json::from_str(
            r#"{"dark_theme":"Mono Night","light_theme":"Custom Quiet","appearance":"light"}"#,
        )
        .unwrap();
        assert_eq!(preserved.dark_theme, "Mono Night");
        assert_eq!(preserved.light_theme, "Custom Quiet");
        let graphite: Settings =
            serde_json::from_str(r#"{"dark_theme":"Graphite Night","light_theme":"Graphite Day"}"#)
                .unwrap();
        assert_eq!(graphite.dark_theme, "Graphite Night");
        assert_eq!(graphite.light_theme, "Graphite Day");
    }

    #[test]
    fn workspace_density_preserves_older_profiles_and_custom_palettes() {
        for (value, expected) in [
            (None, "compact"),
            (Some("compact"), "compact"),
            (Some("comfortable"), "comfortable"),
            (Some("spacious"), "spacious"),
            (Some("future"), "compact"),
        ] {
            let mut profile = serde_json::json!({"dark_theme":"Ink", "ui_font_size": 15.});
            if let Some(value) = value {
                profile["density"] = value.into();
            }
            let settings: Settings = serde_json::from_value(profile).unwrap();
            let saved = serde_json::to_value(settings).unwrap();
            assert_eq!(saved["density"], expected);
            assert_eq!(saved["dark_theme"], "Ink");
            assert_eq!(saved["ui_font_size"], 15.);
        }
    }

    #[test]
    fn sidebar_width_is_limited_to_supported_range() {
        assert!(valid_sidebar_width(200.));
        assert!(valid_sidebar_width(320.));
        assert!(valid_sidebar_width(420.));
        assert!(!valid_sidebar_width(199.));
        assert!(!valid_sidebar_width(421.));
        assert!(!valid_sidebar_width(f32::NAN));
    }
}

#[cfg(test)]
mod period_tests {
    use super::Period;
    use chrono::NaiveDate;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn periods_shift_by_their_own_length() {
        assert_eq!(Period::Day.shift(d(2026, 12, 31), 1), d(2027, 1, 1));
        assert_eq!(Period::Week.shift(d(2026, 10, 9), -1), d(2026, 10, 2));
        assert_eq!(Period::Month.shift(d(2026, 1, 31), 1), d(2026, 2, 28));
        assert_eq!(Period::Quarter.shift(d(2026, 11, 15), 1), d(2027, 2, 15));
        assert_eq!(Period::Year.shift(d(2028, 2, 29), -1), d(2027, 2, 28));
    }
}

#[cfg(test)]
mod recent_vault_tests {
    use super::push_recent_vault;
    use std::path::{Path, PathBuf};

    #[test]
    fn home_choices_survive_a_settings_round_trip_without_changing_legacy_defaults() {
        let raw = serde_json::json!({
            "folder_file_list": true,
            "homes": {"/vault": {
                "recent": ["/vault/P/Note.md"],
                "folders": {
                    "/vault": {"files": false, "layout": "list"},
                    "/vault/P": {"hidden": ["recent"], "order": ["pinned", "notes"]}
                }
            }}
        });
        let settings: super::Settings = serde_json::from_value(raw.clone()).unwrap();
        let saved = serde_json::to_value(settings).unwrap();
        assert_eq!(saved["folder_file_list"], true);
        let home = &saved["homes"]["/vault"];
        assert_eq!(home["recent"], raw["homes"]["/vault"]["recent"]);
        assert_eq!(home["folders"]["/vault"]["layout"], "list");
        assert_eq!(home["folders"]["/vault"]["files"], false);
        assert_eq!(home["folders"]["/vault/P"]["hidden"][0], "recent");
        assert_eq!(home["folders"]["/vault/P"]["order"][0], "pinned");
    }

    #[test]
    fn recents_dedupe_move_to_front_and_cap() {
        let mut recent = Vec::new();
        push_recent_vault(&mut recent, Path::new("/a"));
        push_recent_vault(&mut recent, Path::new("/b"));
        push_recent_vault(&mut recent, Path::new("/a"));
        assert_eq!(recent, vec![PathBuf::from("/a"), PathBuf::from("/b")]);

        for index in 0..12 {
            push_recent_vault(&mut recent, Path::new(&format!("/v{index}")));
        }
        assert_eq!(recent.len(), 10);
        assert_eq!(recent[0], PathBuf::from("/v11"));
    }
}
