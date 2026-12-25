use crate::actions::*;
use crate::scoped_preferences::Bindings;
use crate::settings::{self, Language};
use crate::windows::WindowManager;
use gpui_kit::component::input;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

type ActionFactory = fn() -> Box<dyn Action>;

#[derive(Clone, Copy)]
enum CommandTarget {
    Action(ActionFactory),
    Palette,
}

#[derive(Clone, Copy)]
pub(crate) struct CommandSpec {
    pub(crate) id: &'static str,
    pub(crate) english: &'static str,
    pub(crate) norwegian: &'static str,
    pub(crate) default: Option<&'static str>,
    context: Option<&'static str>,
    target: CommandTarget,
}

impl CommandSpec {
    pub(crate) fn label(self, language: Language) -> &'static str {
        language.text(self.english, self.norwegian)
    }
}

macro_rules! action_command {
    ($id:literal, $english:literal, $norwegian:literal, $default:expr, $context:expr, $action:path) => {
        CommandSpec {
            id: $id,
            english: $english,
            norwegian: $norwegian,
            default: $default,
            context: $context,
            target: CommandTarget::Action(|| Box::new($action)),
        }
    };
}

const ACTION_COMMANDS: &[CommandSpec] = &[
    action_command!(
        "new_window",
        "New window",
        "Nytt vindu",
        None,
        None,
        NewWindow
    ),
    action_command!(
        "open_in_new_window",
        "Open in New Window",
        "Åpne i nytt vindu",
        None,
        None,
        OpenInNewWindow
    ),
    action_command!(
        "move_to_new_window",
        "Move to New Window",
        "Flytt til nytt vindu",
        None,
        None,
        MoveToNewWindow
    ),
    action_command!(
        "new_file",
        "New file",
        "Ny fil",
        Some("secondary-n"),
        None,
        NewFile
    ),
    action_command!(
        "new_folder",
        "New folder",
        "Ny mappe",
        Some("secondary-shift-n"),
        None,
        NewFolder
    ),
    action_command!(
        "open_file",
        "Open file",
        "Åpne fil",
        Some("secondary-o"),
        None,
        OpenFile
    ),
    action_command!(
        "open_folder",
        "Open folder",
        "Åpne mappe",
        Some("secondary-shift-o"),
        None,
        OpenFolder
    ),
    action_command!(
        "open_daily_note",
        "Open daily note",
        "Åpne dagsnotat",
        Some("secondary-shift-d"),
        None,
        OpenDailyNote
    ),
    action_command!(
        "quick_capture",
        "Quick capture",
        "Hurtignotat",
        Some("secondary-shift-i"),
        None,
        QuickCapture
    ),
    action_command!("open_inbox", "Inbox", "Innboks", None, None, OpenInbox),
    action_command!(
        "close_folder",
        "Close folder",
        "Lukk mappe",
        None,
        None,
        CloseFolder
    ),
    action_command!("save", "Save", "Lagre", Some("secondary-s"), None, SaveFile),
    action_command!(
        "save_as",
        "Save as",
        "Lagre som",
        Some("secondary-shift-s"),
        None,
        SaveFileAs
    ),
    action_command!(
        "close_tab",
        "Close tab",
        "Lukk fane",
        Some("secondary-w"),
        None,
        CloseTab
    ),
    action_command!(
        "reopen_tab",
        "Reopen closed tab",
        "Gjenåpne lukket fane",
        Some("secondary-shift-t"),
        None,
        ReopenTab
    ),
    action_command!(
        "move_line_up",
        "Move line up",
        "Flytt linje opp",
        Some("alt-up"),
        None,
        MoveLineUp
    ),
    action_command!(
        "move_line_down",
        "Move line down",
        "Flytt linje ned",
        Some("alt-down"),
        None,
        MoveLineDown
    ),
    action_command!(
        "toggle_checkbox",
        "Toggle checkbox",
        "Veksle avkryssing",
        Some("secondary-enter"),
        None,
        ToggleCheckbox
    ),
    action_command!(
        "schedule_task",
        "Schedule task…",
        "Planlegg oppgave…",
        Some("secondary-shift-m"),
        None,
        ScheduleTask
    ),
    action_command!(
        "toggle_italic",
        "Toggle italic",
        "Veksle kursiv",
        Some("secondary-i"),
        None,
        ToggleItalic
    ),
    action_command!(
        "duplicate_block",
        "Duplicate block",
        "Dupliser blokk",
        Some("secondary-d"),
        None,
        DuplicateBlock
    ),
    action_command!(
        "delete_line",
        "Delete line",
        "Slett linje",
        Some("secondary-shift-k"),
        None,
        DeleteLine
    ),
    action_command!(
        "toggle_comment",
        "Toggle comment",
        "Veksle kommentar",
        Some("secondary-/"),
        None,
        ToggleComment
    ),
    action_command!(
        "copy_block_link",
        "Copy link to block",
        "Kopier blokklenke",
        None,
        None,
        CopyBlockLink
    ),
    action_command!(
        "copy_block_embed",
        "Copy block embed",
        "Kopier blokkinnbygging",
        None,
        None,
        CopyBlockEmbed
    ),
    action_command!(
        "next_tab",
        "Next tab",
        "Neste fane",
        Some("ctrl-tab"),
        None,
        NextTab
    ),
    action_command!(
        "previous_tab",
        "Previous tab",
        "Forrige fane",
        Some("ctrl-shift-tab"),
        None,
        PrevTab
    ),
    action_command!(
        "split_pane_right",
        "Split pane right",
        "Del felt til høyre",
        None,
        None,
        SplitPaneRight
    ),
    action_command!(
        "split_pane_down",
        "Split pane down",
        "Del felt ned",
        None,
        None,
        SplitPaneDown
    ),
    action_command!(
        "next_pane",
        "Next pane",
        "Neste redigeringsfelt",
        Some("secondary-alt-right"),
        None,
        NextPane
    ),
    action_command!(
        "previous_pane",
        "Previous pane",
        "Forrige redigeringsfelt",
        Some("secondary-alt-left"),
        None,
        PrevPane
    ),
    action_command!(
        "search_next_result",
        "Next search result",
        "Neste søkeresultat",
        Some("down"),
        Some("ProjectSearch"),
        SearchNextResult
    ),
    action_command!(
        "search_previous_result",
        "Previous search result",
        "Forrige søkeresultat",
        Some("up"),
        Some("ProjectSearch"),
        SearchPreviousResult
    ),
    action_command!(
        "navigate_back",
        "Navigate back",
        "Gå tilbake",
        Some("secondary-["),
        None,
        NavigateBack
    ),
    action_command!(
        "navigate_forward",
        "Navigate forward",
        "Gå frem",
        Some("secondary-]"),
        None,
        NavigateForward
    ),
    action_command!(
        "follow_link",
        "Open link under cursor",
        "Åpne lenke under markøren",
        Some("alt-enter"),
        None,
        FollowLink
    ),
    action_command!(
        "toggle_sidebar",
        "Toggle sidebar",
        "Veksle sidepanel",
        Some("secondary-b"),
        None,
        ToggleSidebar
    ),
    action_command!(
        "toggle_zen",
        "Toggle Zen mode",
        "Veksle Zen-modus",
        Some("secondary-shift-enter"),
        None,
        ToggleZen
    ),
    action_command!(
        "toggle_focus_mode",
        "Toggle sentence focus",
        "Veksle setningsfokus",
        Some("secondary-alt-j"),
        None,
        ToggleSentenceFocus
    ),
    action_command!(
        "toggle_typewriter_mode",
        "Toggle typewriter mode",
        "Veksle skrivemaskinmodus",
        Some("secondary-alt-t"),
        None,
        ToggleTypewriter
    ),
    action_command!(
        "prose_assistance",
        "Prose assistance…",
        "Skrivehjelp…",
        Some("secondary-;"),
        None,
        ProseAssistance
    ),
    action_command!(
        "writing_focus",
        "Writing focus…",
        "Skrivefokus…",
        None,
        None,
        WritingFocus
    ),
    action_command!(
        "view_live",
        "Live preview",
        "Direkteforhåndsvisning",
        Some("secondary-1"),
        None,
        ViewLive
    ),
    action_command!(
        "view_source",
        "Source mode",
        "Kildemodus",
        Some("secondary-2"),
        None,
        ViewSource
    ),
    action_command!(
        "view_split",
        "Split mode",
        "Delt visning",
        Some("secondary-3"),
        None,
        ViewSplit
    ),
    action_command!(
        "view_preview",
        "Preview mode",
        "Forhåndsvisning",
        Some("secondary-4"),
        None,
        ViewPreview
    ),
    action_command!(
        "toggle_edit_preview",
        "Toggle edit preview",
        "Veksle redigeringsforhåndsvisning",
        Some("secondary-e"),
        None,
        ToggleEditPreview
    ),
    action_command!(
        "zoom_in",
        "Zoom in",
        "Zoom inn",
        Some("secondary-="),
        None,
        ZoomIn
    ),
    action_command!(
        "zoom_out",
        "Zoom out",
        "Zoom ut",
        Some("secondary--"),
        None,
        ZoomOut
    ),
    action_command!(
        "zoom_reset",
        "Reset zoom",
        "Tilbakestill zoom",
        Some("secondary-0"),
        None,
        ZoomReset
    ),
    action_command!(
        "open_graph",
        "Open graph",
        "Åpne graf",
        Some("secondary-g"),
        None,
        OpenGraph
    ),
    action_command!(
        "open_local_graph",
        "Open local graph",
        "Åpne lokal graf",
        None,
        None,
        OpenLocalGraph
    ),
    action_command!(
        "close_graph",
        "Close graph",
        "Lukk graf",
        Some("escape"),
        Some("RistaGraph"),
        CloseGraph
    ),
    action_command!(
        "toggle_local_graph_panel",
        "Toggle local graph panel",
        "Veksle lokalt grafpanel",
        None,
        None,
        ToggleLocalGraphPanel
    ),
    action_command!(
        "toggle_agent_panel",
        "Toggle agent panel",
        "Veksle agentpanel",
        None,
        None,
        ToggleAgentPanel
    ),
    action_command!(
        "open_command_palette",
        "Open command palette",
        "Åpne kommandopalett",
        Some("secondary-k"),
        None,
        OpenCommandPalette
    ),
    action_command!(
        "quick_open",
        "Quick switcher · Files and folders",
        "Hurtigåpning · Filer og mapper",
        Some("secondary-p"),
        None,
        QuickOpen
    ),
    action_command!(
        "open_project_search",
        "Search vault contents",
        "Søk i hvelvets innhold",
        Some("secondary-shift-f"),
        None,
        OpenProjectSearch
    ),
    action_command!(
        "open_settings",
        "Open settings",
        "Åpne innstillinger",
        Some("secondary-,"),
        None,
        OpenSettings
    ),
    action_command!(
        "toggle_terminal",
        "Toggle terminal",
        "Veksle terminal",
        Some("secondary-j"),
        None,
        ToggleTerminal
    ),
    action_command!(
        "open_tools",
        "Run a tool…",
        "Kjør et verktøy…",
        None,
        None,
        OpenTools
    ),
    action_command!(
        "toggle_theme",
        "Toggle theme",
        "Veksle tema",
        None,
        None,
        ToggleTheme
    ),
    action_command!(
        "check_for_updates",
        "Check for updates",
        "Se etter oppdateringer",
        None,
        None,
        CheckForUpdates
    ),
    action_command!("quit", "Quit", "Avslutt", Some("secondary-q"), None, Quit),
    action_command!("about", "About", "Om", None, None, About),
    action_command!(
        "find_in_note",
        "Find in note",
        "Finn i notat",
        Some("secondary-f"),
        None,
        input::Search
    ),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KeymapConfig {
    bindings: BTreeMap<String, Option<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeymapFile {
    version: u32,
    bindings: BTreeMap<String, Option<String>>,
}

#[derive(Serialize)]
struct KeymapFileRef<'a> {
    version: u32,
    bindings: &'a BTreeMap<String, Option<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HotkeyNotice {
    InvalidFile,
    UnsupportedVersion(u32),
    UnknownCommand(String),
    InvalidShortcut(String),
    Conflict(&'static str, Option<&'static str>),
    VaultFallback(Box<Self>),
    SaveFailed,
}

impl HotkeyNotice {
    pub(crate) fn message(&self, language: Language) -> String {
        match self {
            Self::InvalidFile => language
                .text(
                    "Could not read keymap.json; default shortcuts are active.",
                    "Kunne ikke lese keymap.json; standardsnarveiene er aktive.",
                )
                .to_string(),
            Self::UnsupportedVersion(version) => format!(
                "{} {version}",
                language.text(
                    "Unsupported keymap.json version:",
                    "Ustøttet versjon av keymap.json:",
                )
            ),
            Self::UnknownCommand(id) => format!(
                "{} {id}",
                language.text(
                    "Unknown command in keymap.json:",
                    "Ukjent handling i keymap.json:",
                )
            ),
            Self::InvalidShortcut(id) => format!(
                "{} {id}",
                language.text(
                    "Invalid shortcut for command:",
                    "Ugyldig snarvei for handling:",
                )
            ),
            Self::Conflict(id, other) => {
                let label = |id| command(id).map(|spec| spec.label(language)).unwrap_or(id);
                let other = other
                    .map(label)
                    .unwrap_or_else(|| language.text("an editor shortcut", "en editorsnarvei"));
                match language {
                    Language::English => format!(
                        "Shortcut conflict between “{}” and “{other}”. Choose another shortcut.",
                        label(id)
                    ),
                    Language::Norwegian => format!(
                        "Snarveien for «{}» kolliderer med «{other}». Velg en annen snarvei.",
                        label(id)
                    ),
                }
            }
            Self::VaultFallback(notice) => format!(
                "{} {}",
                notice.message(language),
                language.text(
                    "App shortcuts are active until the vault shortcuts are fixed.",
                    "Appens snarveier brukes til snarveiene for hvelvet er rettet.",
                )
            ),
            Self::SaveFailed => language
                .text(
                    "Could not save shortcuts. Previous bindings remain active.",
                    "Kunne ikke lagre snarveiene. Tidligere snarveier er fortsatt aktive.",
                )
                .to_string(),
        }
    }

    pub(crate) fn startup_message(&self, language: Language) -> String {
        if matches!(
            self,
            Self::InvalidFile | Self::SaveFailed | Self::VaultFallback(_)
        ) {
            return self.message(language);
        }
        format!(
            "{} {}",
            self.message(language),
            language.text(
                "Default shortcuts are active.",
                "Standardsnarveiene er aktive.",
            )
        )
    }
}

#[derive(Clone)]
struct HotkeyRuntime {
    framework: Vec<KeyBinding>,
    defaults: Vec<KeyBinding>,
    internal: Vec<KeyBinding>,
    config: KeymapConfig,
    active: KeymapConfig,
    warning: Option<HotkeyNotice>,
    vault_warning: Option<(PathBuf, HotkeyNotice)>,
}

impl Global for HotkeyRuntime {}

fn palette_spec(id: &str) -> Option<CommandSpec> {
    crate::app::PaletteCmd::ALL
        .iter()
        .find(|command| command.id() == id)
        .map(|command| CommandSpec {
            id: command.id(),
            english: command.label(),
            norwegian: command.label_norwegian(),
            default: None,
            context: None,
            target: CommandTarget::Palette,
        })
}

pub(crate) fn command(id: &str) -> Option<CommandSpec> {
    ACTION_COMMANDS
        .iter()
        .copied()
        .find(|command| command.id == id)
        .or_else(|| palette_spec(id))
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let mut commands = ACTION_COMMANDS.to_vec();
    for palette_command in crate::app::PaletteCmd::ALL {
        if !ACTION_COMMANDS
            .iter()
            .any(|command| command.id == palette_command.id())
        {
            if let Some(spec) = palette_spec(palette_command.id()) {
                commands.push(spec);
            }
        }
    }
    commands
}

/// How the shortcut list is divided, in the order the groups are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Group {
    Files,
    Dates,
    Writing,
    View,
    Navigation,
    App,
}

impl Group {
    pub(crate) fn label(self, language: Language) -> &'static str {
        match self {
            Self::Files => language.text("Files and notes", "Filer og notater"),
            Self::Dates => language.text("Dates and tasks", "Datoer og oppgaver"),
            Self::Writing => language.text("Writing", "Skriving"),
            Self::View => language.text("View", "Visning"),
            Self::Navigation => language.text("Finding your way", "Finne frem"),
            Self::App => language.text("Windows and app", "Vinduer og app"),
        }
    }
}

/// Commands listed under a group by name. The rest are sorted by prefix in
/// `group`, and anything left over is about files.
const DATES: &[&str] = &[
    "open_daily_note",
    "open_weekly_note",
    "open_monthly_note",
    "open_quarterly_note",
    "open_yearly_note",
    "previous_periodic_note",
    "next_periodic_note",
    "append_daily_note",
    "carry_over_tasks",
    "schedule_task",
    "task_agenda",
    "edit_task_date",
    "go_to_date",
    "insert_date",
    "insert_time",
];
const WRITING: &[&str] = &[
    "toggle_bold",
    "toggle_italic",
    "toggle_highlight",
    "toggle_strikethrough",
    "toggle_code",
    "toggle_quote",
    "toggle_comment",
    "toggle_checkbox",
    "toggle_bulleted_list",
    "toggle_numbered_list",
    "toggle_task_list",
    "format_table",
    "delete_line",
    "duplicate_block",
];
const VIEW: &[&str] = &[
    "toggle_edit_preview",
    "toggle_sidebar",
    "toggle_zen",
    "toggle_focus_mode",
    "toggle_typewriter_mode",
    "toggle_readable_width",
    "toggle_theme",
    "toggle_local_graph_panel",
    "toggle_agent_panel",
    "toggle_terminal",
    "toggle_heading_rail",
    "focus_heading_rail",
    "writing_focus",
    "writing_goals",
    "prose_assistance",
    "arrange_panels",
    "edit_properties",
    "browse_tags",
    "open_backlinks",
    "open_outline",
];
const NAVIGATION: &[&str] = &[
    "quick_open",
    "open_command_palette",
    "open_project_search",
    "find_in_note",
    "search_next_result",
    "search_previous_result",
    "navigate_back",
    "navigate_forward",
    "follow_link",
    "next_tab",
    "previous_tab",
    "close_tab",
    "reopen_tab",
    "close_other_tabs",
    "close_tabs_right",
    "close_all_tabs",
    "toggle_pin",
    "next_pane",
    "previous_pane",
    "open_graph",
    "open_local_graph",
    "close_graph",
    "open_random_note",
    "open_link_health",
    "open_inbox",
];
const APP: &[&str] = &[
    "new_window",
    "open_in_new_window",
    "move_to_new_window",
    "open_folder",
    "close_folder",
    "open_recent_vault",
    "open_settings",
    "theme_gallery",
    "writing_typography",
    "workspace_presets",
    "save_workspace",
    "load_workspace",
    "rename_workspace",
    "delete_workspace",
    "transfer_preferences",
    "import_vault_settings",
    "assess_vault",
    "open_tools",
    "check_for_updates",
    "about",
    "quit",
];

/// The group a command is listed under.
pub(crate) fn group(id: &str) -> Group {
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| id.starts_with(prefix));
    if DATES.contains(&id) {
        Group::Dates
    } else if WRITING.contains(&id)
        || starts(&["heading_", "insert_", "move_line_", "copy_", "extract_"])
    {
        Group::Writing
    } else if VIEW.contains(&id) || starts(&["view_", "zoom_", "split_pane_"]) {
        Group::View
    } else if NAVIGATION.contains(&id) {
        Group::Navigation
    } else if APP.contains(&id) {
        Group::App
    } else {
        Group::Files
    }
}

/// Whether the command changes the note where its caret stands.
pub(crate) fn writes_at_caret(id: &str) -> bool {
    id.starts_with("insert_")
        || group(id) == Group::Writing && !matches!(id, "copy_link" | "copy_link_to_heading")
}

/// The command's action, so a menu row can show the keys bound to it.
pub(crate) fn action(id: &str) -> Option<Box<dyn Action>> {
    command(id).map(action_for)
}

fn action_for(spec: CommandSpec) -> Box<dyn Action> {
    match spec.target {
        CommandTarget::Action(factory) => factory(),
        CommandTarget::Palette => Box::new(RunPaletteCommand {
            id: spec.id.to_string(),
        }),
    }
}

fn binding_for(spec: CommandSpec, shortcut: &str, cx: &App) -> Result<KeyBinding, HotkeyNotice> {
    if shortcut.trim().is_empty() {
        return Err(HotkeyNotice::InvalidShortcut(spec.id.to_string()));
    }
    let context = spec
        .context
        .map(|context| KeyBindingContextPredicate::parse(context).map(Rc::new))
        .transpose()
        .map_err(|_| HotkeyNotice::InvalidShortcut(spec.id.to_string()))?;
    KeyBinding::load(shortcut, action_for(spec), context, false, None, cx)
        .map_err(|_| HotkeyNotice::InvalidShortcut(spec.id.to_string()))
}

/// One keystroke of a shortcut. `secondary` is Command on a Mac and Control on
/// the other systems.
pub(crate) fn parse_keystroke(stroke: &str) -> Result<Keystroke, InvalidKeystrokeError> {
    const OS: OperatingSystem = if cfg!(target_os = "macos") {
        OperatingSystem::Mac
    } else if cfg!(windows) {
        OperatingSystem::Windows
    } else {
        OperatingSystem::Linux
    };
    Keystroke::parse_with_os(stroke, OS)
}

fn parse_keystrokes(shortcut: &str) -> Result<Vec<Keystroke>, HotkeyNotice> {
    let strokes = shortcut
        .split_whitespace()
        .map(|stroke| {
            parse_keystroke(stroke).map_err(|_| HotkeyNotice::InvalidShortcut(String::new()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if strokes.is_empty() {
        return Err(HotkeyNotice::InvalidShortcut(String::new()));
    }
    Ok(strokes)
}

fn sequences_conflict(first: &[Keystroke], second: &[Keystroke]) -> bool {
    let shared_len = first.len().min(second.len());
    shared_len > 0 && first[..shared_len] == second[..shared_len]
}

fn binding_sequence(binding: &KeyBinding) -> Vec<Keystroke> {
    binding
        .keystrokes()
        .iter()
        .map(|stroke| stroke.inner().clone())
        .collect()
}

fn binding_is_overridden(binding: &KeyBinding, config: &KeymapConfig) -> bool {
    config
        .bindings
        .keys()
        .any(|id| command(id).is_some_and(|spec| action_for(spec).partial_eq(binding.action())))
}

fn is_custom_assignment(spec: CommandSpec, config: &KeymapConfig) -> bool {
    matches!(
        config.bindings.get(spec.id),
        Some(Some(shortcut)) if Some(shortcut.as_str()) != spec.default
    )
}

fn validate_conflicts(
    framework: &[KeyBinding],
    defaults: &[KeyBinding],
    internal: &[KeyBinding],
    config: &KeymapConfig,
    cx: &App,
) -> Result<(), HotkeyNotice> {
    let all_commands = commands();
    for command in all_commands.iter().copied() {
        let Some(custom) = config.bindings.get(command.id) else {
            continue;
        };
        let Some(custom) = custom.as_deref() else {
            continue;
        };
        if !is_custom_assignment(command, config) {
            continue;
        }
        let candidate = parse_keystrokes(custom)
            .map_err(|_| HotkeyNotice::InvalidShortcut(command.id.to_string()))?;
        for other in all_commands
            .iter()
            .copied()
            .filter(|other| other.id != command.id)
        {
            let other_shortcut = config
                .bindings
                .get(other.id)
                .cloned()
                .unwrap_or_else(|| other.default.map(str::to_string));
            let Some(other_shortcut) = other_shortcut else {
                continue;
            };
            if sequences_conflict(&candidate, &parse_keystrokes(&other_shortcut)?) {
                return Err(HotkeyNotice::Conflict(command.id, Some(other.id)));
            }
        }

        let mut retained = framework
            .iter()
            .chain(defaults.iter())
            .chain(internal.iter())
            .filter(|binding| !binding_is_overridden(binding, config));
        if retained.any(|binding| sequences_conflict(&candidate, &binding_sequence(binding))) {
            return Err(HotkeyNotice::Conflict(command.id, None));
        }

        let _ = binding_for(command, custom, cx)?;
    }
    Ok(())
}

fn resolve_bindings(
    framework: &[KeyBinding],
    defaults: &[KeyBinding],
    internal: &[KeyBinding],
    config: &KeymapConfig,
    cx: &App,
) -> Result<Vec<KeyBinding>, HotkeyNotice> {
    validate_conflicts(framework, defaults, internal, config, cx)?;
    let mut resolved = framework
        .iter()
        .filter(|binding| !binding_is_overridden(binding, config))
        .cloned()
        .collect::<Vec<_>>();
    resolved.extend(
        defaults
            .iter()
            .filter(|binding| !binding_is_overridden(binding, config))
            .cloned(),
    );
    resolved.extend(internal.iter().cloned());
    for (id, shortcut) in &config.bindings {
        if let Some(shortcut) = shortcut {
            let spec = command(id).ok_or_else(|| HotkeyNotice::UnknownCommand(id.clone()))?;
            resolved.push(binding_for(spec, shortcut, cx)?);
        }
    }
    // Some layouts have a dedicated + key. Keep the existing = shortcut
    // and give custom bindings (including unbinding Zoom In) precedence.
    if !config.bindings.contains_key("zoom_in") {
        let plus = binding_for(command("zoom_in").unwrap(), "secondary-+", cx)?;
        let sequence = binding_sequence(&plus);
        if !resolved
            .iter()
            .any(|b| sequences_conflict(&sequence, &binding_sequence(b)))
        {
            resolved.push(plus);
        }
    }
    Ok(resolved)
}

fn default_bindings(cx: &App) -> Result<Vec<KeyBinding>, HotkeyNotice> {
    ACTION_COMMANDS
        .iter()
        .filter_map(|spec| spec.default.map(|shortcut| (*spec, shortcut)))
        .map(|(spec, shortcut)| binding_for(spec, shortcut, cx))
        .collect()
}

fn keymap_path() -> PathBuf {
    settings::config_dir().join("keymap.json")
}

fn parse_config(source: &str) -> Result<KeymapConfig, HotkeyNotice> {
    let file: KeymapFile = serde_json::from_str(source).map_err(|_| HotkeyNotice::InvalidFile)?;
    if file.version != 1 {
        return Err(HotkeyNotice::UnsupportedVersion(file.version));
    }
    let mut bindings = file.bindings;
    let mut assigned = Vec::new();
    for (id, shortcut) in &bindings {
        let spec = command(id).ok_or_else(|| HotkeyNotice::UnknownCommand(id.clone()))?;
        if let Some(shortcut) = shortcut {
            assigned.push(
                parse_keystrokes(shortcut)
                    .map_err(|_| HotkeyNotice::InvalidShortcut(spec.id.to_string()))?,
            );
        }
    }
    // Existing assignments take precedence over defaults added later.
    for id in [
        "toggle_focus_mode",
        "toggle_typewriter_mode",
        "prose_assistance",
    ] {
        if bindings.contains_key(id) {
            continue;
        }
        if let Some(default) = command(id).and_then(|spec| spec.default) {
            let keys = parse_keystrokes(default)?;
            if assigned
                .iter()
                .any(|other| sequences_conflict(&keys, other))
            {
                bindings.insert(id.into(), None);
            }
        }
    }
    Ok(KeymapConfig { bindings })
}

fn read_config(path: &Path) -> Result<KeymapConfig, HotkeyNotice> {
    match fs::read_to_string(path) {
        Ok(source) => parse_config(&source),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(KeymapConfig::default()),
        Err(_) => Err(HotkeyNotice::InvalidFile),
    }
}

fn atomic_write(path: &Path, config: &KeymapConfig) -> std::io::Result<()> {
    static TEMP_ID: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = parent.join(format!(
        ".{file_name}.{}.{}.tmp",
        std::process::id(),
        TEMP_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let serialized = serde_json::to_vec_pretty(&KeymapFileRef {
        version: 1,
        bindings: &config.bindings,
    })?;
    let result = (|| {
        file.write_all(&serialized)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn rebuild_runtime(
    runtime: &HotkeyRuntime,
    config: &KeymapConfig,
    cx: &App,
) -> Result<Vec<KeyBinding>, HotkeyNotice> {
    resolve_bindings(
        &runtime.framework,
        &runtime.defaults,
        &runtime.internal,
        config,
        cx,
    )
}

pub(crate) fn developer_action(action: &dyn Action) -> bool {
    ToggleAgentPanel.partial_eq(action)
        || ToggleTerminal.partial_eq(action)
        || OpenTools.partial_eq(action)
        || InstallCli.partial_eq(action)
}

pub(crate) fn refresh(cx: &mut App) {
    let runtime = cx.global::<HotkeyRuntime>();
    if let Ok(bindings) = rebuild_runtime(runtime, &runtime.config, cx) {
        replace_bindings(cx, bindings);
    }
}

fn replace_bindings(cx: &mut App, mut bindings: Vec<KeyBinding>) {
    let preferences = cx
        .try_global::<crate::windows::WindowManager>()
        .map(|manager| {
            (
                manager.settings.language,
                manager.settings.toolbar_layout.show_developer_tools,
            )
        });
    if matches!(preferences, Some((_, false))) {
        bindings.retain(|binding| !developer_action(binding.action()));
    }
    cx.clear_key_bindings();
    cx.bind_keys(bindings);
    // Native menu key equivalents are snapshots, not live keymap references.
    if let Some((language, developer_tools)) = preferences {
        cx.set_menus(crate::menus(language, developer_tools));
    }
}

fn apply_runtime(cx: &mut App, config: KeymapConfig, warning: Option<HotkeyNotice>) {
    let runtime = cx.global::<HotkeyRuntime>().clone();
    let resolved = resolve_bindings(
        &runtime.framework,
        &runtime.defaults,
        &runtime.internal,
        &config,
        cx,
    )
    .unwrap_or_else(|_| {
        runtime
            .framework
            .iter()
            .chain(runtime.defaults.iter())
            .chain(runtime.internal.iter())
            .cloned()
            .collect()
    });
    replace_bindings(cx, resolved);
    let state = cx.global_mut::<HotkeyRuntime>();
    state.active = config.clone();
    state.config = config;
    state.warning = warning;
}

/// Keys that `gpui-kit` took after people had chosen their own. A saved
/// shortcut on one of them would be refused, and the whole file with it. In
/// Vim's Normal mode Control-H and Control-K would delete text, and the menu of
/// the editor is made ready by the click that opens it, not by Shift-F10.
const LATER_KIT_KEYS: &[&str] = if cfg!(target_os = "macos") {
    &[
        "ctrl-b",
        "ctrl-f",
        "ctrl-h",
        "ctrl-k",
        "shift-f10",
        "shift-pageup",
        "shift-pagedown",
    ]
} else {
    &[
        "ctrl-insert",
        "shift-insert",
        "shift-f10",
        "shift-pageup",
        "shift-pagedown",
    ]
};

/// What the kit binds, without [`LATER_KIT_KEYS`].
fn framework_bindings(cx: &App) -> Vec<KeyBinding> {
    let later = LATER_KIT_KEYS.iter().flat_map(|key| parse_keystrokes(key));
    let later = later.collect::<Vec<_>>();
    let mut bindings = Vec::new();
    bindings.extend(cx.key_bindings().borrow().bindings().cloned());
    bindings.retain(|binding| !later.contains(&binding_sequence(binding)));
    bindings
}

pub(crate) fn initialize(cx: &mut App, internal: Vec<KeyBinding>) {
    let framework = framework_bindings(cx);
    let defaults = default_bindings(cx).expect("built-in shortcut definitions must be valid");
    let mut runtime = HotkeyRuntime {
        framework,
        defaults,
        internal,
        config: KeymapConfig::default(),
        active: KeymapConfig::default(),
        warning: None,
        vault_warning: None,
    };
    match read_config(&keymap_path()) {
        Ok(config) => match rebuild_runtime(&runtime, &config, cx) {
            Ok(_) => runtime.config = config,
            Err(notice) => runtime.warning = Some(notice),
        },
        Err(notice) => runtime.warning = Some(notice),
    }
    let resolved = resolve_bindings(
        &runtime.framework,
        &runtime.defaults,
        &runtime.internal,
        &runtime.config,
        cx,
    )
    .expect("default key bindings must be valid");
    replace_bindings(cx, resolved);
    runtime.active = runtime.config.clone();
    cx.set_global(runtime);
}

pub(crate) fn shortcut_label(cx: &App, id: &str) -> Option<String> {
    Some(
        shortcut(cx, id)?
            .split_whitespace()
            .map(|stroke| {
                parse_keystroke(stroke)
                    .ok()
                    .map(|key| gpui_kit::component::kbd::Kbd::format(&key))
            })
            .collect::<Option<Vec<_>>>()?
            .join(" "),
    )
}

pub(crate) fn effective_shortcut(config: &KeymapConfig, id: &str) -> Option<String> {
    match config.bindings.get(id) {
        Some(Some(shortcut)) => Some(shortcut.clone()),
        Some(None) => None,
        None => command(id).and_then(|spec| spec.default.map(str::to_string)),
    }
}

pub(crate) fn scoped_binding<'a>(
    cx: &'a App,
    root: Option<&Path>,
    id: &str,
) -> Option<&'a Option<String>> {
    let root = root?;
    if cx
        .global::<HotkeyRuntime>()
        .vault_warning
        .as_ref()
        .is_some_and(|(path, _)| path == root)
    {
        return None;
    }
    cx.global::<WindowManager>()
        .settings
        .vault_preferences
        .get(root)?
        .bindings
        .get(id)
}

pub(crate) fn shortcut(cx: &App, id: &str) -> Option<String> {
    match cx.try_global::<HotkeyRuntime>() {
        Some(runtime) => effective_shortcut(&runtime.active, id),
        None => command(id).and_then(|spec| spec.default.map(str::to_string)),
    }
}

pub(crate) fn hint(cx: &App, id: &str, label: &str) -> String {
    match shortcut_label(cx, id) {
        Some(keys) => format!("{label} ({keys})"),
        None => label.to_owned(),
    }
}

pub(crate) fn shortcut_for(cx: &App, root: Option<&Path>, id: &str) -> Option<String> {
    scoped_binding(cx, root, id)
        .cloned()
        .unwrap_or_else(|| effective_shortcut(&cx.global::<HotkeyRuntime>().config, id))
}

// Key dispatch and native menu equivalents are app-wide. Swap them only
// for the key window. Keep the user's keymap.json as the immutable base.
pub(crate) fn activate(root: Option<&Path>, cx: &mut App) {
    let runtime = cx.global::<HotkeyRuntime>();
    let mut config = runtime.config.clone();
    if let Some(overrides) = root.and_then(|path| {
        cx.global::<WindowManager>()
            .settings
            .vault_preferences
            .get(path)
    }) {
        config.bindings.extend(overrides.bindings.clone());
    }
    if config == runtime.active {
        if runtime.vault_warning.is_some() {
            cx.global_mut::<HotkeyRuntime>().vault_warning = None;
        }
        return;
    }
    match rebuild_runtime(runtime, &config, cx) {
        Ok(bindings) => {
            replace_bindings(cx, bindings);
            let state = cx.global_mut::<HotkeyRuntime>();
            state.active = config;
            state.vault_warning = None;
        }
        Err(notice) => {
            // Preserve any app-level warning and never show rejected overrides as active.
            apply_runtime(cx, runtime.config.clone(), runtime.warning.clone());
            cx.global_mut::<HotkeyRuntime>().vault_warning = root.map(|path| {
                (
                    path.to_owned(),
                    HotkeyNotice::VaultFallback(Box::new(notice)),
                )
            });
        }
    }
}

pub(crate) fn validate(cx: &App, bindings: &Bindings) -> Result<(), HotkeyNotice> {
    let runtime = cx.global::<HotkeyRuntime>();
    let config = merge_imported_config(runtime.config.clone(), bindings)?;
    rebuild_runtime(runtime, &config, cx).map(|_| ())
}

pub(crate) fn app_bindings(cx: &App) -> &Bindings {
    &cx.global::<HotkeyRuntime>().config.bindings
}

/// Check the combined selection, including app changes inherited in other vaults.
pub(crate) fn validate_transfer(
    cx: &App,
    bindings: &Bindings,
    settings: &settings::Settings,
) -> Result<(), HotkeyNotice> {
    let runtime = cx.global::<HotkeyRuntime>();
    if read_config(&keymap_path())? != runtime.config {
        return Err(HotkeyNotice::InvalidFile);
    }
    let config = merge_imported_config(KeymapConfig::default(), bindings)?;
    rebuild_runtime(runtime, &config, cx)?;
    for overrides in settings.vault_preferences.values() {
        if !overrides.bindings.is_empty() {
            let scoped = merge_imported_config(config.clone(), &overrides.bindings)?;
            rebuild_runtime(runtime, &scoped, cx)?;
        }
    }
    Ok(())
}

pub(crate) fn warning(cx: &App) -> Option<HotkeyNotice> {
    cx.try_global::<HotkeyRuntime>().and_then(|runtime| {
        runtime
            .vault_warning
            .as_ref()
            .map(|(_, warning)| warning.clone())
            .or_else(|| runtime.warning.clone())
    })
}

fn commit_config(cx: &mut App, config: KeymapConfig) -> Result<(), HotkeyNotice> {
    let runtime = cx.global::<HotkeyRuntime>().clone();
    for overrides in cx
        .global::<WindowManager>()
        .settings
        .vault_preferences
        .values()
    {
        if !overrides.bindings.is_empty() {
            let scoped = merge_imported_config(config.clone(), &overrides.bindings)?;
            rebuild_runtime(&runtime, &scoped, cx)?;
        }
    }
    let bindings = prepare_config_commit(&runtime, &config, &keymap_path(), cx)?;
    replace_bindings(cx, bindings);
    let state = cx.global_mut::<HotkeyRuntime>();
    state.active = config.clone();
    state.config = config;
    state.warning = None;
    Ok(())
}

fn edit_bindings(
    cx: &mut App,
    root: Option<&Path>,
    edit: impl FnOnce(&mut Bindings),
) -> Result<(), HotkeyNotice> {
    let Some(root) = root else {
        let mut config = cx.global::<HotkeyRuntime>().config.clone();
        edit(&mut config.bindings);
        return commit_config(cx, config);
    };
    let mut settings = cx.global::<WindowManager>().settings.clone();
    let overrides = settings
        .vault_preferences
        .entry(root.to_owned())
        .or_default();
    edit(&mut overrides.bindings);
    validate(cx, &overrides.bindings)?;
    if *overrides == Default::default() {
        settings.vault_preferences.remove(root);
    }
    crate::windows::save_preferences(settings, cx).map_err(|_| HotkeyNotice::SaveFailed)
}

pub(crate) fn imported_bindings_snapshot(
    cx: &App,
    root: &Path,
    imported: &BTreeMap<String, Option<String>>,
) -> BTreeMap<String, Option<String>> {
    imported
        .keys()
        .map(|id| (id.clone(), shortcut_for(cx, Some(root), id)))
        .collect()
}

fn merge_imported_config(
    mut config: KeymapConfig,
    imported: &BTreeMap<String, Option<String>>,
) -> Result<KeymapConfig, HotkeyNotice> {
    for (id, shortcut) in imported {
        if command(id).is_none() {
            return Err(HotkeyNotice::UnknownCommand(id.clone()));
        }
        config.bindings.insert(id.clone(), shortcut.clone());
    }
    Ok(config)
}

fn prepare_config_commit(
    runtime: &HotkeyRuntime,
    config: &KeymapConfig,
    path: &Path,
    cx: &App,
) -> Result<Vec<KeyBinding>, HotkeyNotice> {
    let bindings = resolve_bindings(
        &runtime.framework,
        &runtime.defaults,
        &runtime.internal,
        config,
        cx,
    )?;
    atomic_write(path, config).map_err(|_| HotkeyNotice::SaveFailed)?;
    Ok(bindings)
}

pub(crate) fn set_binding(
    cx: &mut App,
    root: Option<&Path>,
    id: &str,
    shortcut: Option<String>,
) -> Result<(), HotkeyNotice> {
    if command(id).is_none() {
        return Err(HotkeyNotice::UnknownCommand(id.to_string()));
    }
    if let Some(shortcut) = &shortcut {
        parse_keystrokes(shortcut).map_err(|_| HotkeyNotice::InvalidShortcut(id.to_string()))?;
    }
    edit_bindings(cx, root, |bindings| {
        bindings.insert(id.to_string(), shortcut);
    })
}

pub(crate) fn reset_command(
    cx: &mut App,
    root: Option<&Path>,
    id: &str,
) -> Result<(), HotkeyNotice> {
    if command(id).is_none() {
        return Err(HotkeyNotice::UnknownCommand(id.to_string()));
    }
    edit_bindings(cx, root, |bindings| {
        bindings.remove(id);
    })
}

pub(crate) fn reset_all(cx: &mut App, root: Option<&Path>) -> Result<(), HotkeyNotice> {
    edit_bindings(cx, root, |bindings| bindings.clear())
}

pub(crate) fn reload(cx: &mut App) {
    let runtime = cx.global::<HotkeyRuntime>().clone();
    match read_config(&keymap_path()) {
        Ok(config) => match resolve_bindings(
            &runtime.framework,
            &runtime.defaults,
            &runtime.internal,
            &config,
            cx,
        ) {
            Ok(bindings) => {
                replace_bindings(cx, bindings);
                let state = cx.global_mut::<HotkeyRuntime>();
                state.active = config.clone();
                state.config = config;
                state.warning = None;
            }
            Err(notice) => apply_runtime(cx, KeymapConfig::default(), Some(notice)),
        },
        Err(notice) => apply_runtime(cx, KeymapConfig::default(), Some(notice)),
    }
}

#[cfg(test)]
mod tests {
    use super::merge_imported_config;
    use super::{
        binding_sequence, command, commands, default_bindings, effective_shortcut,
        framework_bindings, input, parse_config, parse_keystrokes, prepare_config_commit,
        read_config, rebuild_runtime, resolve_bindings, App, HotkeyNotice, HotkeyRuntime,
        KeyBinding, KeymapConfig, ACTION_COMMANDS, LATER_KIT_KEYS,
    };
    use gpui_kit::TestAppContext;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;

    fn test_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("rista-hotkeys-{name}-{}", std::process::id()))
    }

    fn test_bindings(cx: &App) -> Vec<KeyBinding> {
        default_bindings(cx).unwrap()
    }

    /// A shortcut that is refused takes the whole file with it.
    #[gpui_kit::test]
    fn shortcuts_saved_before_the_kit_took_their_key_still_work(cx: &mut TestAppContext) {
        let cx = &mut cx.app.borrow_mut();
        gpui_kit::init(cx);
        let framework = framework_bindings(cx);
        let defaults = test_bindings(cx);
        for key in LATER_KIT_KEYS {
            let source = format!(r#"{{"version":1,"bindings":{{"toggle_theme":"{key}"}}}}"#);
            let config = parse_config(&source).unwrap();
            let resolved = resolve_bindings(&framework, &defaults, &[], &config, cx);
            assert!(resolved.is_ok(), "{key}: {:?}", resolved.err());
        }
        // Find is the kit's own, and stays.
        let find = parse_keystrokes("secondary-f").unwrap();
        assert!(framework.iter().any(|b| binding_sequence(b) == find));
    }

    #[test]
    fn native_vault_shortcuts_follow_the_editor_modifier_and_focus_bindings() {
        let modifier = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        for (id, key) in [
            ("open_folder", "shift-o"),
            ("open_file", "o"),
            ("new_file", "n"),
            ("save", "s"),
            ("save_as", "shift-s"),
            ("find_in_note", "f"),
            ("open_project_search", "shift-f"),
            ("open_command_palette", "k"),
            ("view_live", "1"),
            ("view_source", "2"),
            ("view_split", "3"),
            ("view_preview", "4"),
        ] {
            let shortcut = command(id).unwrap().default.unwrap();
            assert_eq!(
                parse_keystrokes(shortcut).unwrap(),
                parse_keystrokes(&format!("{modifier}-{key}")).unwrap(),
                "{id}"
            );
        }
        let internal = crate::internal_keymap();
        for (key, action) in [
            ("f6", &crate::actions::FocusFiles as &dyn gpui_kit::Action),
            ("escape", &crate::actions::FocusEditor),
        ] {
            assert!(internal
                .iter()
                .any(|binding| binding.action().partial_eq(action)
                    && binding.predicate().is_some()
                    && binding_sequence(binding) == parse_keystrokes(key).unwrap()));
        }
    }

    #[test]
    fn note_zoom_shortcuts_match_the_printed_keys() {
        for (id, key) in [("zoom_in", "="), ("zoom_out", "-"), ("zoom_reset", "0")] {
            let binding = command(id).unwrap().default.unwrap();
            assert_eq!(parse_keystrokes(binding).unwrap()[0].key, key);
        }
    }

    #[gpui_kit::test]
    fn note_zoom_plus_respects_rebindings_and_explicit_unbinding(cx: &mut TestAppContext) {
        let cx = &cx.app.borrow();
        let defaults = test_bindings(cx);
        let has_plus = |config: &KeymapConfig| {
            resolve_bindings(&[], &defaults, &[], config, cx)
                .unwrap()
                .iter()
                .any(|b| {
                    b.action().partial_eq(&crate::actions::ZoomIn)
                        && binding_sequence(b) == parse_keystrokes("secondary-+").unwrap()
                })
        };
        assert!(has_plus(&KeymapConfig::default()));
        for config in [
            r#"{"version":1,"bindings":{"zoom_in":null}}"#,
            r#"{"version":1,"bindings":{"zoom_in":"secondary-9"}}"#,
            r#"{"version":1,"bindings":{"save":"secondary-+"}}"#,
        ] {
            assert!(!has_plus(&parse_config(config).unwrap()));
        }
    }

    #[gpui_kit::test]
    fn hiding_tools_filters_native_menus_and_remapped_actions_without_losing_bindings(
        cx: &mut TestAppContext,
    ) {
        let cx = &cx.app.borrow();
        let config = parse_config(r#"{"version":1,"bindings":{"toggle_agent_panel":"cmd-alt-8","open_command_palette":"cmd-alt-9"}}"#).unwrap();
        let defaults = test_bindings(cx);
        let resolve = || resolve_bindings(&[], &defaults, &[], &config, cx).unwrap();
        let mut visible = resolve();
        let bound = |bindings: &[KeyBinding], key: &str| {
            bindings
                .iter()
                .any(|b| binding_sequence(b) == parse_keystrokes(key).unwrap())
        };
        assert!(bound(&visible, "cmd-alt-8"));
        visible.retain(|binding| !super::developer_action(binding.action()));
        assert!(!bound(&visible, "cmd-alt-8"));
        assert!(bound(&visible, "cmd-alt-9"));
        assert!(bound(&resolve(), "cmd-alt-8"));
        for show in [false, true] {
            let menus = crate::menus(crate::settings::Language::English, show);
            assert_eq!(menus.iter().flat_map(|m| &m.items).any(|item| {
                matches!(item, gpui_kit::MenuItem::Action { action, .. } if super::developer_action(action.as_ref()))
            }), show);
        }
    }

    #[test]
    fn hotkey_registry_has_unique_snake_case_ids() {
        let commands = commands();
        let mut ids = commands
            .iter()
            .map(|command| command.id)
            .collect::<Vec<_>>();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), commands.len());
        assert!(commands.len() > ACTION_COMMANDS.len());
        assert!(crate::app::PaletteCmd::ALL
            .iter()
            .all(|palette_command| command(palette_command.id()).is_some()));
        assert!(commands.iter().all(|command| command
            .id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')));
    }

    #[test]
    fn prose_shortcut_respects_existing_keymaps() {
        let config = parse_config(r#"{"version":1,"bindings":{"save":"secondary-;"}}"#).unwrap();
        assert_eq!(effective_shortcut(&config, "prose_assistance"), None);
        assert_eq!(
            effective_shortcut(&config, "save").as_deref(),
            Some("secondary-;")
        );
    }

    #[gpui_kit::test]
    fn sentence_focus_defaults_yield_to_existing_keymaps(cx: &mut TestAppContext) {
        let cx = &cx.app.borrow();
        let config = parse_config(r#"{"version":1,"bindings":{"save":"secondary-alt-j","toggle_typewriter_mode":"ctrl-9"}}"#).unwrap();
        resolve_bindings(&[], &test_bindings(cx), &[], &config, cx).unwrap();
        assert_eq!(
            effective_shortcut(&config, "save").as_deref(),
            Some("secondary-alt-j")
        );
        assert_eq!(effective_shortcut(&config, "toggle_focus_mode"), None);
        assert_eq!(
            effective_shortcut(&config, "toggle_typewriter_mode").as_deref(),
            Some("ctrl-9")
        );
        let defaults = KeymapConfig::default();
        for (id, key) in [
            ("toggle_focus_mode", "secondary-alt-j"),
            ("toggle_typewriter_mode", "secondary-alt-t"),
            ("toggle_zen", "secondary-shift-enter"),
        ] {
            assert_eq!(effective_shortcut(&defaults, id).as_deref(), Some(key));
        }
    }

    #[test]
    fn imported_bindings_preserve_unrelated_shortcuts() {
        let mut existing = KeymapConfig::default();
        existing
            .bindings
            .insert("new_file".into(), Some("secondary-shift-n".into()));
        existing
            .bindings
            .insert("save".into(), Some("secondary-alt-s".into()));
        let imported = BTreeMap::from([
            ("save".to_string(), Some("secondary-s".to_string())),
            ("open_daily_note".to_string(), None),
        ]);

        let merged = merge_imported_config(existing, &imported).unwrap();
        assert_eq!(
            merged.bindings.get("new_file"),
            Some(&Some("secondary-shift-n".to_string()))
        );
        assert_eq!(
            merged.bindings.get("save"),
            Some(&Some("secondary-s".to_string()))
        );
        assert_eq!(merged.bindings.get("open_daily_note"), Some(&None));
    }

    #[test]
    fn hotkey_keymap_rejects_invalid_files_without_losing_default_semantics() {
        assert!(matches!(
            parse_config(r#"{"version":2,"bindings":{}}"#),
            Err(HotkeyNotice::UnsupportedVersion(2))
        ));
        assert!(matches!(
            parse_config(r#"{"version":1,"bindings":{"not_a_command":"cmd-x"}}"#),
            Err(HotkeyNotice::UnknownCommand(id)) if id == "not_a_command"
        ));
        assert!(matches!(
            parse_config(r#"{"version":1,"bindings":{"new_file":"not-a-real-key"}}"#),
            Err(HotkeyNotice::InvalidShortcut(id)) if id == "new_file"
        ));
        let config = parse_config(r#"{"version":1,"bindings":{"save":null}}"#).unwrap();
        assert_eq!(effective_shortcut(&config, "save"), None);
        assert_eq!(
            effective_shortcut(&KeymapConfig::default(), "save").as_deref(),
            Some("secondary-s")
        );
    }

    #[gpui_kit::test]
    fn hotkey_override_unbind_and_reset_rebuild_from_the_framework_snapshot(
        cx: &mut TestAppContext,
    ) {
        let cx = &cx.app.borrow();
        let framework = vec![KeyBinding::new("cmd-f", input::Search, None)];
        let defaults = test_bindings(cx);
        let config = parse_config(r#"{"version":1,"bindings":{"find_in_note":"ctrl-f"}}"#).unwrap();
        let overridden = resolve_bindings(&framework, &defaults, &[], &config, cx).unwrap();
        assert!(overridden.iter().any(|binding| {
            binding.action().partial_eq(&input::Search)
                && binding_sequence(binding) == parse_keystrokes("ctrl-f").unwrap()
        }));
        assert!(!overridden.iter().any(|binding| {
            binding.action().partial_eq(&input::Search)
                && binding_sequence(binding) == parse_keystrokes("cmd-f").unwrap()
        }));

        let unbound = parse_config(r#"{"version":1,"bindings":{"find_in_note":null}}"#).unwrap();
        let result = resolve_bindings(&framework, &defaults, &[], &unbound, cx).unwrap();
        assert!(!result
            .iter()
            .any(|binding| binding.action().partial_eq(&input::Search)));

        let reset =
            resolve_bindings(&framework, &defaults, &[], &KeymapConfig::default(), cx).unwrap();
        assert!(reset
            .iter()
            .any(|binding| binding.action().partial_eq(&input::Search)));
        let repeated =
            resolve_bindings(&framework, &defaults, &[], &KeymapConfig::default(), cx).unwrap();
        assert_eq!(reset.len(), repeated.len());
    }

    #[gpui_kit::test]
    fn hotkey_new_file_menu_binding_tracks_override_unbind_and_reset(cx: &mut TestAppContext) {
        let cx = &cx.app.borrow();
        let defaults = test_bindings(cx);
        for (source, expected) in [
            (
                r#"{"version":1,"bindings":{"new_file":"secondary-alt-n"}}"#,
                Some("secondary-alt-n"),
            ),
            (r#"{"version":1,"bindings":{"new_file":null}}"#, None),
            (r#"{"version":1,"bindings":{}}"#, Some("secondary-n")),
        ] {
            let config = parse_config(source).unwrap();
            let bindings = resolve_bindings(&[], &defaults, &[], &config, cx).unwrap();
            let keymap = gpui_kit::Keymap::new(bindings);
            let bindings = keymap.bindings_for_action(&crate::actions::NewFile);
            let sequences = bindings.map(binding_sequence).collect::<Vec<_>>();
            let expected = expected
                .map(|shortcut| parse_keystrokes(shortcut).unwrap())
                .into_iter()
                .collect::<Vec<_>>();
            assert_eq!(sequences, expected);
        }
    }

    #[test]
    fn hotkey_malformed_file_preserves_bytes_and_falls_back_to_defaults() {
        let path = test_path("malformed");
        let bytes = br#"{"version":1,"bindings":{"new_file":"cmd-s""#;
        fs::write(&path, bytes).unwrap();
        assert!(matches!(read_config(&path), Err(HotkeyNotice::InvalidFile)));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(
            effective_shortcut(&KeymapConfig::default(), "new_file").as_deref(),
            Some("secondary-n")
        );
        let _ = fs::remove_file(path);
    }

    #[gpui_kit::test]
    fn hotkey_atomic_write_failure_preserves_existing_saved_bytes(cx: &mut TestAppContext) {
        let cx = &cx.app.borrow();
        let parent = test_path("write-failure");
        let bytes = b"saved keymap bytes";
        fs::write(&parent, bytes).unwrap();
        let target = parent.join("keymap.json");
        let runtime = HotkeyRuntime {
            framework: Vec::new(),
            defaults: test_bindings(cx),
            internal: Vec::new(),
            config: KeymapConfig::default(),
            active: KeymapConfig::default(),
            warning: None,
            vault_warning: None,
        };
        let before = runtime.config.clone();
        assert!(matches!(
            prepare_config_commit(&runtime, &KeymapConfig::default(), &target, cx),
            Err(HotkeyNotice::SaveFailed)
        ));
        assert_eq!(runtime.config, before);
        assert_eq!(fs::read(&parent).unwrap(), bytes);
        let _ = fs::remove_file(parent);
    }

    #[gpui_kit::test]
    fn discovery_menus_and_hints_follow_swapped_and_unbound_vault_keys(cx: &mut TestAppContext) {
        let cx = &cx.app.borrow();
        let defaults = test_bindings(cx);
        let app = KeymapConfig::default();
        for source in [
            r#"{"version":1,"bindings":{"quick_open":"secondary-k","open_command_palette":"secondary-p"}}"#,
            r#"{"version":1,"bindings":{"quick_open":null,"open_command_palette":null,"open_project_search":null}}"#,
        ] {
            let overrides = parse_config(source).unwrap().bindings;
            let config = merge_imported_config(app.clone(), &overrides).unwrap();
            let bindings = resolve_bindings(&[], &defaults, &[], &config, cx).unwrap();
            let keymap = gpui_kit::Keymap::new(bindings);
            for language in [super::Language::English, super::Language::Norwegian] {
                let menus = crate::menus(language, true);
                for id in ["quick_open", "open_command_palette", "open_project_search"] {
                    let spec = command(id).unwrap();
                    let action = super::action_for(spec);
                    let expected = effective_shortcut(&config, id);
                    let labels = menus
                        .iter()
                        .flat_map(|menu| &menu.items)
                        .filter_map(|item| match item {
                            gpui_kit::MenuItem::Action {
                                name, action: item, ..
                            } if action.partial_eq(item.as_ref()) => Some(name),
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    assert_eq!(labels.len(), 1, "{id}");
                    let actual = keymap
                        .bindings_for_action(action.as_ref())
                        .map(binding_sequence)
                        .collect::<Vec<_>>();
                    let expected = expected
                        .map(|keys| parse_keystrokes(&keys).unwrap())
                        .into_iter()
                        .collect::<Vec<_>>();
                    assert_eq!(actual, expected);
                }
            }
        }
        assert_eq!(
            effective_shortcut(&app, "quick_open").as_deref(),
            Some("secondary-p")
        );
    }

    #[test]
    fn menu_items_follow_the_language_and_the_titles_stay_english() {
        let english = crate::menus(super::Language::English, true);
        let norwegian = crate::menus(super::Language::Norwegian, true);
        // macOS finds File, Edit, View and Window by these names.
        for menus in [&english, &norwegian] {
            let titles: Vec<_> = menus.iter().map(|menu| menu.name.to_string()).collect();
            assert_eq!(titles, ["Rísta", "File", "Edit", "View", "Window"]);
        }
        for (en, nb) in english.iter().zip(&norwegian) {
            assert_eq!(en.items.len(), nb.items.len());
            for (en, nb) in en.items.iter().zip(&nb.items) {
                match (en, nb) {
                    (
                        gpui_kit::MenuItem::Action { name: en, .. },
                        gpui_kit::MenuItem::Action { name: nb, .. },
                    ) => assert_ne!(en, nb, "{en} has no Norwegian name"),
                    (gpui_kit::MenuItem::SystemMenu(en), gpui_kit::MenuItem::SystemMenu(nb)) => {
                        assert_ne!(en.name, nb.name)
                    }
                    // A separator or a submenu sits in the same place in both.
                    (en, nb) => assert_eq!(std::mem::discriminant(en), std::mem::discriminant(nb)),
                }
            }
        }
    }

    #[gpui_kit::test]
    fn discovery_conflict_names_both_actions_in_each_language(cx: &mut TestAppContext) {
        let cx = &cx.app.borrow();
        let config =
            parse_config(r#"{"version":1,"bindings":{"quick_open":"secondary-k"}}"#).unwrap();
        let notice = resolve_bindings(&[], &test_bindings(cx), &[], &config, cx)
            .err()
            .expect("the palette already has this shortcut");
        for language in [super::Language::English, super::Language::Norwegian] {
            let message = notice.message(language);
            for id in ["quick_open", "open_command_palette"] {
                assert!(
                    message.contains(command(id).unwrap().label(language)),
                    "{message}"
                );
            }
        }
    }

    #[gpui_kit::test]
    fn hotkey_normalized_modifier_aliases_conflict(cx: &mut TestAppContext) {
        let cx = &cx.app.borrow();
        let defaults = test_bindings(cx);
        let config = parse_config(
            r#"{"version":1,"bindings":{"new_file":"ctrl-alt-z","open_file":"alt-ctrl-z"}}"#,
        )
        .unwrap();
        assert!(matches!(
            resolve_bindings(&[], &defaults, &[], &config, cx),
            Err(HotkeyNotice::Conflict(..))
        ));
    }

    #[gpui_kit::test]
    fn hotkey_rebuild_retains_contextual_framework_and_internal_bindings(cx: &mut TestAppContext) {
        let cx = &cx.app.borrow();
        let framework = vec![KeyBinding::new("cmd-f", input::Search, Some("Editor"))];
        let internal = crate::internal_keymap();
        let defaults = test_bindings(cx);
        let runtime = HotkeyRuntime {
            framework: framework.clone(),
            defaults: defaults.clone(),
            internal: internal.clone(),
            config: KeymapConfig::default(),
            active: KeymapConfig::default(),
            warning: None,
            vault_warning: None,
        };
        let config = parse_config(r#"{"version":1,"bindings":{"new_file":"ctrl-alt-z"}}"#).unwrap();
        let rebuilt = rebuild_runtime(&runtime, &config, cx).unwrap();
        for baseline in framework.iter().chain(internal.iter()) {
            let predicate = baseline.predicate().unwrap();
            assert!(rebuilt.iter().any(|binding| {
                binding_sequence(binding) == binding_sequence(baseline)
                    && binding
                        .predicate()
                        .is_some_and(|actual| std::rc::Rc::ptr_eq(&actual, &predicate))
                    && binding.action().partial_eq(baseline.action())
            }));
        }
    }

    #[gpui_kit::test]
    fn hotkey_conflicts_reject_equal_and_prefix_collisions(cx: &mut TestAppContext) {
        let cx = &cx.app.borrow();
        let defaults = test_bindings(cx);
        let unchanged_default =
            parse_config(r#"{"version":1,"bindings":{"new_file":"cmd-n","open_file":"cmd-n"}}"#)
                .unwrap();
        assert!(matches!(
            resolve_bindings(&[], &defaults, &[], &unchanged_default, cx),
            Err(HotkeyNotice::Conflict(..))
        ));
        // `secondary` resolves like the defaults on every platform (Cmd on
        // macOS, Ctrl elsewhere), so these collide everywhere.
        let equal =
            parse_config(r#"{"version":1,"bindings":{"new_file":"secondary-shift-n"}}"#).unwrap();
        assert!(matches!(
            resolve_bindings(&[], &defaults, &[], &equal, cx),
            Err(HotkeyNotice::Conflict(..))
        ));
        let prefix =
            parse_config(r#"{"version":1,"bindings":{"new_file":"secondary-k secondary-s"}}"#)
                .unwrap();
        assert!(matches!(
            resolve_bindings(&[], &defaults, &[], &prefix, cx),
            Err(HotkeyNotice::Conflict(..))
        ));
    }

    #[gpui_kit::test]
    fn hotkey_custom_assignment_cannot_take_a_retained_framework_shortcut(cx: &mut TestAppContext) {
        let cx = &cx.app.borrow();
        let framework = vec![KeyBinding::new("cmd-f", input::Search, None)];
        let defaults = test_bindings(cx);
        let config = parse_config(r#"{"version":1,"bindings":{"new_file":"cmd-f"}}"#).unwrap();
        assert!(matches!(
            resolve_bindings(&framework, &defaults, &[], &config, cx),
            Err(HotkeyNotice::Conflict(..))
        ));
    }

    #[test]
    fn shortcut_groups_name_real_commands_and_none_is_empty() {
        use super::{group, Group, APP, DATES, NAVIGATION, VIEW, WRITING};
        let ids: Vec<_> = commands().into_iter().map(|spec| spec.id).collect();
        for (wanted, named) in [
            (Group::Dates, DATES),
            (Group::Writing, WRITING),
            (Group::View, VIEW),
            (Group::Navigation, NAVIGATION),
            (Group::App, APP),
        ] {
            let unknown: Vec<_> = named.iter().filter(|id| !ids.contains(id)).collect();
            assert!(unknown.is_empty(), "{wanted:?} names {unknown:?}");
            assert!(named.iter().all(|id| group(id) == wanted), "{wanted:?}");
        }
        for wanted in [
            Group::Files,
            Group::Dates,
            Group::Writing,
            Group::View,
            Group::Navigation,
            Group::App,
        ] {
            assert!(ids.iter().any(|id| group(id) == wanted), "{wanted:?}");
        }
        for (id, wanted) in [
            ("new_file", Group::Files),
            ("view_preview", Group::View),
            ("split_pane_right", Group::View),
            ("open_settings", Group::App),
            ("quick_open", Group::Navigation),
        ] {
            assert!(ids.contains(&id), "{id}");
            assert_eq!(group(id), wanted, "{id}");
        }
    }
}
