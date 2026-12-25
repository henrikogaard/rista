mod settings_window;

pub(crate) use settings_window::{
    in_workspace, leave_settings, open_settings, show_ring, workspace_window, SettingsWindow,
};

use crate::app::Workspace;
use crate::editor_layout::{PaneMode, TabToken};
use crate::line_ends::LineEnds;
use crate::settings::{Settings, WindowSession};
use gpui_kit::component::TitleBar;
use gpui_kit::*;
use serde_json::Value;
use smol::lock::Mutex;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const MAX_RESTORED_WINDOWS: usize = 64;
/// The smallest workspace.
const MIN_WIDTH: f32 = 720.;
const MIN_HEIGHT: f32 = 480.;

const LOCAL_FIELDS: &[&str] = &[
    "last_vault",
    "panel_layout",
    "vault_panels",
    "properties_visibility",
    "active_folder",
    "open_tabs",
    "active_tab",
    "editor_session",
    "view_mode",
    "pinned_tabs",
    "sidebar_collapsed",
    "sidebar_width",
    "dock_width",
    "dock_heights",
    "inspector_open",
    "graph_dock_open",
    "agent_open",
    "toolbar_layout",
    "panes",
    "expanded_folders",
    "window_sessions",
    "active_window_id",
];

#[derive(Clone)]
pub(crate) struct WindowRecord {
    pub(crate) id: u64,
    pub(crate) window: AnyWindowHandle,
    pub(crate) workspace: WeakEntity<Workspace>,
    pub(crate) settings: Option<SettingsWindow>,
}

impl WindowRecord {
    /// The workspace's own window, or its Settings.
    pub(crate) fn owns(&self, id: WindowId) -> bool {
        self.window.window_id() == id
            || self
                .settings
                .as_ref()
                .is_some_and(|settings| settings.window.window_id() == id)
    }
}

pub(crate) struct TabWindowMove {
    pub(crate) token: TabToken,
    pub(crate) path: PathBuf,
    pub(crate) text: String,
    pub(crate) cursor: usize,
    pub(crate) pinned: bool,
    pub(crate) mode: PaneMode,
}

impl TabWindowMove {
    pub(crate) fn matches(&self, path: &std::path::Path, text: &str, conflict: bool) -> bool {
        !conflict && path == self.path && text == self.text
    }
}

pub(crate) fn move_active_document_to_new_window(cx: &mut App) {
    if let Some(record) = cx.global::<WindowManager>().active() {
        move_tab_to_new_window(record.id, None, cx);
    }
}

pub(crate) fn move_tab_to_new_window(id: u64, token: Option<TabToken>, cx: &mut App) {
    in_turn(cx, async move |cx| move_tab(id, token, cx).await).detach();
}

async fn move_tab(id: u64, token: Option<TabToken>, cx: &mut AsyncApp) {
    let prepared = cx.update(|cx| {
        let source = cx
            .global::<WindowManager>()
            .records
            .iter()
            .find(|record| record.id == id)
            .cloned()?;
        let snapshot = source.window.update(cx, |_, window, cx| {
            source.workspace.update(cx, |workspace, cx| {
                workspace.prepare_tab_window_move(token, window, cx)
            })
        });
        Some((source, snapshot.ok()?.ok()??))
    });
    let Some((source, snapshot)) = prepared else {
        return;
    };
    // The source remains mounted until the new window has loaded matching bytes.
    let Some(destination) =
        open_new_window_from_source(vec![snapshot.path.clone()], Some(source.clone()), cx).await
    else {
        return;
    };
    cx.update(|cx| {
        let accepted = destination.window.update(cx, |_, window, cx| {
            destination.workspace.update(cx, |workspace, cx| {
                workspace.accept_tab_window_move(&snapshot, window, cx)
            })
        });
        let _ = source.window.update(cx, |_, window, cx| {
            let _ = source.workspace.update(cx, |workspace, cx| {
                if matches!(accepted, Ok(Ok(true)))
                    && workspace.finish_tab_window_move(&snapshot, window, cx)
                {
                    return;
                }
                workspace.note_problem(
                    workspace.tr("Move failed; tab kept.", "Flytting feilet; fane beholdt."),
                    cx,
                );
            });
        });
        let _ = destination
            .window
            .update(cx, |_, window, _cx| window.activate_window());
    });
}

pub(crate) struct WindowManager {
    pub(crate) settings: Settings,
    pub(crate) records: Vec<WindowRecord>,
    pub(crate) next_id: u64,
    /// Until the first window of this run has opened, or all the saved ones.
    pub(crate) starting: bool,
    pub(crate) restoring: bool,
    pub(crate) quitting: bool,
    /// Where a Settings window was last put, and on which display. Kept for
    /// this run only.
    pub(crate) settings_bounds: Option<(DisplayId, Bounds<Pixels>)>,
    /// Held by what opens windows or quits. See `in_turn`.
    turn: Rc<Mutex<()>>,
}

impl Global for WindowManager {}

/// GPUI opens a window a moment after it is asked to, and something else can be
/// asked for in between. What opens windows, and quitting, takes turns: the
/// saved windows come back once, and none of them is left out as the app quits.
/// A job must not take a turn of its own.
pub(crate) fn in_turn<R: 'static>(
    cx: &App,
    job: impl AsyncFnOnce(&mut AsyncApp) -> R + 'static,
) -> Task<R> {
    let turn = cx.global::<WindowManager>().turn.clone();
    cx.spawn(async move |cx| {
        let _turn = turn.lock().await;
        job(cx).await
    })
}

#[derive(Clone)]
pub(crate) struct SharedPreferences {
    pub(crate) settings: Settings,
}

impl Global for SharedPreferences {}

impl WindowManager {
    pub(crate) fn new(mut settings: Settings) -> Self {
        normalize_sessions(&mut settings);
        let start_id = settings
            .window_sessions
            .iter()
            .map(|session| session.id)
            .max()
            .unwrap_or(0)
            .wrapping_add(1)
            .max(1);
        let next_id = next_available_id(start_id, &settings.window_sessions, &[]);
        Self {
            settings,
            records: Vec::new(),
            next_id,
            starting: true,
            restoring: false,
            quitting: false,
            settings_bounds: None,
            turn: Rc::default(),
        }
    }

    pub(crate) fn reserve_id(&mut self) -> u64 {
        let id = next_available_id(self.next_id, &self.settings.window_sessions, &self.records);
        self.next_id = id.wrapping_add(1).max(1);
        id
    }

    pub(crate) fn session(&self, id: u64) -> Option<WindowSession> {
        self.settings
            .window_sessions
            .iter()
            .find(|session| session.id == id)
            .cloned()
    }

    pub(crate) fn register(
        &mut self,
        id: u64,
        window: AnyWindowHandle,
        workspace: WeakEntity<Workspace>,
    ) {
        // The saved windows come back together.
        self.starting &= self.restoring;
        self.records.push(WindowRecord {
            id,
            window,
            workspace,
            settings: None,
        });
    }

    pub(crate) fn settings_window(&self, id: u64) -> Option<&SettingsWindow> {
        self.records
            .iter()
            .find(|record| record.id == id)?
            .settings
            .as_ref()
    }

    pub(crate) fn active(&self) -> Option<WindowRecord> {
        let id = self.settings.active_window_id?;
        self.records.iter().find(|record| record.id == id).cloned()
    }
}

pub(crate) fn install(settings: Settings, cx: &mut App) {
    let mut settings = settings;
    settings.bookmarks.migrate_stars(&settings.starred);
    settings.starred = settings.bookmarks.starred_paths();
    let manager = WindowManager::new(settings);
    cx.set_global(SharedPreferences {
        settings: manager.settings.clone(),
    });
    cx.set_global(manager);
}

pub(crate) fn open_active_document_in_new_window(cx: &mut App) {
    let record = cx
        .global::<WindowManager>()
        .active()
        .or_else(|| cx.global::<WindowManager>().records.last().cloned());
    let path = record.and_then(|record| {
        record
            .workspace
            .update(cx, |workspace, cx| workspace.active_document_path(cx))
            .ok()
            .flatten()
    });
    if let Some(path) = path {
        open_new_window(vec![path], cx).detach();
    }
}

pub(crate) async fn open_paths(paths: Vec<PathBuf>, cx: &mut AsyncApp) {
    let routed = cx.update(|cx| {
        let manager = cx.global_mut::<WindowManager>();
        let Some(record) = manager.active().or_else(|| manager.records.last().cloned()) else {
            return false;
        };
        manager.settings.active_window_id = Some(record.id);
        sync_compatibility_facade(&mut manager.settings);
        manager.settings.save();
        let routed = record.window.update(cx, |_, window, cx| {
            record.workspace.update(cx, |workspace, cx| {
                for path in &paths {
                    workspace.open_path(path.clone(), window, cx);
                }
                window.activate_window();
            })
        });
        matches!(routed, Ok(Ok(())))
    });
    if routed {
        return;
    }

    if paths.is_empty() {
        restore_startup(cx).await;
    } else {
        cx.update(|cx| {
            let manager = cx.global_mut::<WindowManager>();
            prepare_explicit_startup(&mut manager.settings);
        });
        open_workspace(paths, false, cx).await;
    }
}

pub(crate) async fn open_paths_checked(
    paths: Vec<PathBuf>,
    cx: &mut AsyncApp,
) -> Result<(), crate::cli::CliError> {
    if paths.is_empty() {
        open_paths(paths, cx).await;
        return Ok(());
    }
    // A clip is a review dialog in the last vault and tabs, so they come back
    // for it. A note that starts the app joins them, and a folder is opened
    // instead of them.
    if paths.iter().any(|path| crate::web_clip::is_clip(path)) {
        if cx.update(|cx| cx.global::<WindowManager>().records.is_empty()) {
            restore_startup(cx).await;
        }
    } else if !paths.iter().any(|path| path.is_dir()) {
        restore_before_opening(cx).await;
    }
    let Some(record) = cx.update(|cx| front_record(cx)) else {
        let mut valid = Vec::new();
        let mut first_error = None;
        for path in paths {
            match crate::cli::validate_open_path(&path) {
                Ok(path) => valid.push(path),
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        if !valid.is_empty() {
            open_paths(valid, cx).await;
        }
        return first_error.map_or(Ok(()), Err);
    };
    cx.update(|cx| {
        let mut first_error = None;
        for path in paths {
            let result = record.window.update(cx, |_, window, cx| {
                record.workspace.update(cx, |workspace, cx| {
                    workspace.cli_open_path(path, window, cx)
                })
            });
            match result {
                Ok(Ok(Ok(()))) => {}
                Ok(Ok(Err(error))) => {
                    first_error.get_or_insert(error);
                }
                _ => {
                    first_error.get_or_insert_with(cli_window_unavailable);
                }
            }
        }
        if let Some(error) = first_error {
            Err(error)
        } else {
            record
                .window
                .update(cx, |_, window, _| window.activate_window())
                .map_err(|_| cli_window_unavailable())
        }
    })
}

/// The window a request goes to when it names none.
fn front_record(cx: &App) -> Option<WindowRecord> {
    let manager = cx.global::<WindowManager>();
    manager.active().or_else(|| manager.records.last().cloned())
}

pub(crate) async fn open_cli_vault(
    vault: &Path,
    note: Option<&Path>,
    cx: &mut AsyncApp,
) -> Result<(), crate::cli::CliError> {
    let (root, note) = crate::cli::resolve_open_target(vault, note)?;
    let record = cli_vault_record(&root, cx).await?;
    let opened = record.window.update(cx, |_, window, cx| {
        record.workspace.update(cx, |workspace, cx| {
            if let Some(note) = note {
                workspace.cli_open_path(note, window, cx)?;
            }
            window.activate_window();
            Ok(())
        })
    });
    match opened {
        Ok(Ok(Ok(()))) => Ok(()),
        Ok(Ok(Err(error))) => Err(error),
        Ok(Err(_)) | Err(_) => Err(cli_window_unavailable()),
    }
}

pub(crate) async fn open_cli_search(
    vault: &Path,
    query: &str,
    cx: &mut AsyncApp,
) -> Result<(), crate::cli::CliError> {
    let root = crate::cli::canonical_vault(vault)?;
    let record = cli_vault_record(&root, cx).await?;
    let Some(workspace) = record.workspace.upgrade() else {
        return Err(cli_window_unavailable());
    };
    let query = query.to_owned();
    if record
        .window
        .update(cx, |_, window, cx| {
            crate::search::open_project_search_for(workspace.clone(), Some(&query), window, cx);
            window.activate_window();
        })
        .is_ok()
    {
        Ok(())
    } else {
        Err(cli_window_unavailable())
    }
}

pub(crate) async fn show_cli_results(
    vault: Option<&Path>,
    title: String,
    lines: Vec<String>,
    cx: &mut AsyncApp,
) -> Result<(), crate::cli::CliError> {
    let root = match vault {
        Some(vault) => crate::cli::canonical_vault(vault)?,
        None => crate::cli::canonical_vault(Path::new("."))?,
    };
    let record = cli_vault_record(&root, cx).await?;
    let shown = record.window.update(cx, |_, window, cx| {
        let result = record.workspace.update(cx, |workspace, cx| {
            workspace.show_cli_results(title, lines, window, cx);
        });
        window.activate_window();
        result.is_ok()
    });
    if matches!(shown, Ok(true)) {
        Ok(())
    } else {
        Err(cli_window_unavailable())
    }
}

pub(crate) async fn show_cli_error(error: &crate::cli::CliError, cx: &mut AsyncApp) {
    let language = cx.update(|cx| cx.global::<WindowManager>().settings.language);
    let mut record = cx.update(|cx| front_record(cx));
    if record.is_none() {
        restore_startup(cx).await;
        record = cx.update(|cx| front_record(cx));
    }
    if let Some(record) = record {
        let message = error.message(language).to_owned();
        let _ = record.window.update(cx, |_, _window, cx| {
            let _ = record
                .workspace
                .update(cx, |workspace, cx| workspace.note_problem(message, cx));
        });
    } else {
        eprintln!("{}", error.message(language));
    }
}

pub(crate) async fn confirm_cli_write(
    request: crate::cli::CliRequest,
    cx: &mut AsyncApp,
) -> Result<(), crate::cli::CliError> {
    let settings = cx.update(|cx| cx.global::<WindowManager>().settings.clone());
    let now = chrono::Local::now().naive_local();
    let (root, destination) = crate::cli::write_destination(&request.command, &settings, now)?;
    let record = cli_vault_record(&root, cx).await?;
    let opened = record.window.update(cx, |_, window, cx| {
        record.workspace.update(cx, |workspace, cx| {
            workspace.confirm_cli_write(request, settings, now, destination, window, cx);
            window.activate_window();
        })
    });
    if matches!(opened, Ok(Ok(()))) {
        Ok(())
    } else {
        Err(cli_window_unavailable())
    }
}

pub(crate) fn execute_cli_write(
    request: crate::cli::CliRequest,
    cx: &mut App,
) -> Result<Vec<String>, crate::cli::CliError> {
    let settings = cx.global::<WindowManager>().settings.clone();
    let now = chrono::Local::now().naive_local();
    execute_cli_write_with_settings(request, settings, now, cx)
}

fn execute_cli_write_with_settings(
    mut request: crate::cli::CliRequest,
    settings: Settings,
    now: chrono::NaiveDateTime,
    cx: &mut App,
) -> Result<Vec<String>, crate::cli::CliError> {
    let (root, destination) = crate::cli::write_destination(&request.command, &settings, now)?;
    let records = cx.global::<WindowManager>().records.clone();
    let mut open = false;
    for record in &records {
        let guarded = record.window.update(cx, |_, window, cx| {
            record.workspace.update(cx, |workspace, cx| {
                // A note is read again as its window is drawn, and one that is
                // minimised or covered is not.
                workspace.cli_refresh_open_document(&destination, window, cx);
                workspace.cli_guard_destination(&destination, cx)
            })
        });
        match guarded {
            Ok(Ok(Ok(found))) => open |= found,
            Ok(Ok(Err(error))) => return Err(error),
            _ => return Err(cli_window_unavailable()),
        }
    }

    // The command line adds the bytes it was given. Text from a link gets the
    // note's own line breaks, as text that is pasted does.
    if let (
        crate::cli::RequestOrigin::Url,
        crate::cli::Command::Append {
            text: Some(text), ..
        },
    ) = (&request.origin, &mut request.command)
    {
        if let Ok(note) = std::fs::read_to_string(&destination) {
            *text = LineEnds::of(&note).write(text).into_owned();
        }
    }
    if let crate::cli::Command::Append {
        text: Some(text), ..
    } = &request.command
    {
        if open {
            for record in &records {
                let appended = record.window.update(cx, |_, window, cx| {
                    record.workspace.update(cx, |workspace, cx| {
                        workspace.cli_append_open_document(&root, &destination, text, window, cx)
                    })
                });
                match appended {
                    Ok(Ok(Ok(true))) => {
                        for peer in &records {
                            let _ = peer.window.update(cx, |_, window, cx| {
                                let _ = peer.workspace.update(cx, |workspace, cx| {
                                    workspace.cli_refresh_open_document(&destination, window, cx);
                                });
                            });
                        }
                        refresh_cli_vaults(&records, &root, cx);
                        if request.origin == crate::cli::RequestOrigin::Url {
                            focus_cli_vault(&records, &root, cx);
                        }
                        return Ok(vec![destination.display().to_string()]);
                    }
                    Ok(Ok(Ok(false))) => {}
                    Ok(Ok(Err(error))) => return Err(error),
                    _ => return Err(cli_window_unavailable()),
                }
            }
        }
    }
    if matches!(
        &request.command,
        crate::cli::Command::Append { text: None, .. }
    ) {
        return Err(crate::cli::CliError::new(
            "Append text was not provided to the running instance",
            "Teksten som skal legges til ble ikke sendt til appen",
        ));
    }
    if open && matches!(&request.command, crate::cli::Command::New { .. }) {
        return Err(crate::cli::CliError::new(
            "The new-note destination is already open in Rísta",
            "Målet for det nye notatet er allerede åpent i Rísta",
        ));
    }
    let path = crate::cli::execute_write(&request.command, &settings, now, &mut std::io::empty())?;
    if open
        && matches!(
            request.command,
            crate::cli::Command::DesktopCapture(_) | crate::cli::Command::Edit(_)
        )
    {
        // Commit to disk before updating any clean editor. A failed write
        // must never leave a partial edit in an autosaving buffer.
        for record in &records {
            let _ = record.window.update(cx, |_, window, cx| {
                let _ = record.workspace.update(cx, |workspace, cx| {
                    workspace.cli_refresh_open_document(&path, window, cx);
                });
            });
        }
    }
    refresh_cli_vaults(&records, &root, cx);
    if request.origin == crate::cli::RequestOrigin::Url {
        focus_cli_vault(&records, &root, cx);
    }
    Ok(vec![path.display().to_string()])
}

pub(crate) fn execute_cli_write_confirmed(
    request: crate::cli::CliRequest,
    frozen_destination: PathBuf,
    settings: Settings,
    now: chrono::NaiveDateTime,
    cx: &mut App,
) -> Result<Vec<String>, crate::cli::CliError> {
    let (_, destination) = crate::cli::write_destination(&request.command, &settings, now)?;
    if destination != frozen_destination {
        return Err(crate::cli::CliError::new(
            "The destination changed while confirmation was open; request the action again",
            "Målet ble endret mens bekreftelsen var åpen; be om handlingen på nytt",
        ));
    }
    execute_cli_write_with_settings(request, settings, now, cx)
}

fn focus_cli_vault(records: &[WindowRecord], root: &Path, cx: &mut App) {
    for record in records {
        let _ = record.window.update(cx, |_, window, cx| {
            let _ = record.workspace.update(cx, |workspace, cx| {
                if workspace.cli_is_showing_vault(root, cx) {
                    workspace.cli_focus_after_mount(window, cx);
                }
            });
        });
    }
}

async fn cli_vault_record(
    root: &Path,
    cx: &mut AsyncApp,
) -> Result<WindowRecord, crate::cli::CliError> {
    let find = |cx: &mut App| {
        let records = cx.global::<WindowManager>().records.clone();
        records
            .iter()
            .find(|record| {
                record
                    .workspace
                    .update(cx, |workspace, cx| workspace.cli_is_showing_vault(root, cx))
                    .unwrap_or(false)
            })
            .cloned()
    };
    restore_before_opening(cx).await;
    if let Some(record) = cx.update(find) {
        return Ok(record);
    }
    // A window with nothing in it yet takes the vault.
    let taken = cx.update(|cx| {
        let active = cx.global::<WindowManager>().active();
        active.is_some_and(|record| {
            let opened = record.window.update(cx, |_, window, cx| {
                record.workspace.update(cx, |workspace, cx| {
                    workspace.is_free_for(root, cx)
                        && workspace
                            .cli_open_path(root.to_path_buf(), window, cx)
                            .is_ok()
                })
            });
            matches!(opened, Ok(Ok(true)))
        })
    });
    if !taken {
        open_workspace(vec![root.to_path_buf()], false, cx).await;
    }
    cx.update(find).ok_or_else(cli_window_unavailable)
}

fn refresh_cli_vaults(records: &[WindowRecord], root: &Path, cx: &mut App) {
    for record in records {
        let _ = record.workspace.update(cx, |workspace, cx| {
            workspace.cli_refresh_vault(root, cx);
        });
    }
}

fn cli_window_unavailable() -> crate::cli::CliError {
    crate::cli::CliError::new(
        "The requested Rísta window is unavailable",
        "Det forespurte Rísta-vinduet er ikke tilgjengelig",
    )
}

fn prepare_explicit_startup(settings: &mut Settings) {
    let view_mode = settings.view_mode;
    settings.window_sessions.clear();
    apply_session(settings, &WindowSession::default());
    settings.view_mode = view_mode;
    settings.active_window_id = None;
}

async fn open_workspace(initial_paths: Vec<PathBuf>, restore_session: bool, cx: &mut AsyncApp) {
    let (id, session, reserved) = cx.update(|cx| {
        let manager = cx.global_mut::<WindowManager>();
        let session = restore_session
            .then_some(manager.settings.active_window_id)
            .flatten()
            .and_then(|id| manager.session(id));
        match session {
            Some(session) => (session.id, Some(session), false),
            None => (manager.reserve_id(), None, true),
        }
    });
    create_workspace(id, session, initial_paths, restore_session, reserved, cx).await;
}

pub(crate) fn open_new_window(paths: Vec<PathBuf>, cx: &App) -> Task<Option<WindowRecord>> {
    in_turn(cx, async move |cx| {
        open_new_window_from_source(paths, None, cx).await
    })
}

async fn open_new_window_from_source(
    paths: Vec<PathBuf>,
    source: Option<WindowRecord>,
    cx: &mut AsyncApp,
) -> Option<WindowRecord> {
    let (id, session) = cx.update(|cx| session_for_new_window(&paths, source, cx))?;
    create_workspace(id, session, paths, false, true, cx).await
}

/// Save the note that a new window will read, and reserve the window's id.
fn session_for_new_window(
    paths: &[PathBuf],
    source: Option<WindowRecord>,
    cx: &mut App,
) -> Option<(u64, Option<WindowSession>)> {
    if let Some(path) = paths.first() {
        let path = path.canonicalize().unwrap_or_else(|_| path.clone());
        let records = cx.global::<WindowManager>().records.clone();
        for record in &records {
            let result = record.window.update(cx, |_, window, cx| {
                record.workspace.update(cx, |workspace, cx| {
                    workspace.flush_path_for_new_window(&path, window, cx)
                })
            });
            if !matches!(result, Ok(Ok(Ok(())))) {
                let _ = record.window.update(cx, |_, window, cx| {
                    window.activate_window();
                    let _ = record.workspace.update(cx, |workspace, cx| {
                        workspace.note_problem(
                            workspace.tr(
                                "Could not save this note before opening another window.",
                                "Kunne ikke lagre dette notatet før et nytt vindu åpnes.",
                            ),
                            cx,
                        );
                    });
                });
                return None;
            }
        }
    }
    let has_live_windows = !cx.global::<WindowManager>().records.is_empty();
    clear_fallback_session_without_live_windows(
        &mut cx.global_mut::<WindowManager>().settings,
        has_live_windows,
    );
    let active_record = source.or_else(|| {
        cx.global::<WindowManager>()
            .active()
            .or_else(|| cx.global::<WindowManager>().records.last().cloned())
    });
    let active_session = active_record.and_then(|record| {
        record
            .workspace
            .update(cx, |workspace, _cx| {
                WindowSession::from_settings(record.id, workspace.settings())
            })
            .ok()
    });
    let id = cx.global_mut::<WindowManager>().reserve_id();
    let session = active_session.map(|session| prepare_new_window_session(session, paths));
    Some((id, session))
}

fn prepare_new_window_session(mut session: WindowSession, paths: &[PathBuf]) -> WindowSession {
    if let Some(path) = paths.first() {
        let path = path.canonicalize().unwrap_or_else(|_| path.clone());
        let same_vault = session
            .last_vault
            .as_ref()
            .is_some_and(|root| path.starts_with(root));
        if !same_vault {
            session.last_vault = None;
            session.active_folder = None;
            session.expanded_folders.clear();
        }
    }
    session.open_tabs.clear();
    session.active_tab = None;
    session.editor_session = None;
    session.pinned_tabs.clear();
    session
}

/// The saved windows come back before the link or the note that starts Rísta
/// is opened, so that it doesn't take their place.
async fn restore_before_opening(cx: &mut AsyncApp) {
    if cx.update(|cx| cx.global::<WindowManager>().starting) {
        restore_startup(cx).await;
    }
}

async fn restore_startup(cx: &mut AsyncApp) {
    let Some((sessions, saved_active_id)) = cx.update(begin_restore) else {
        return;
    };
    for session in sessions {
        create_workspace(session.id, Some(session), Vec::new(), true, false, cx).await;
    }
    cx.update(|cx| finish_restore(saved_active_id, cx));
}

/// The sessions to open windows for and the one that was in front. `None` when
/// there are windows already.
fn begin_restore(cx: &mut App) -> Option<(Vec<WindowSession>, Option<u64>)> {
    let active_window = {
        let manager = cx.global_mut::<WindowManager>();
        if manager.records.is_empty() {
            None
        } else {
            let record = manager.active().or_else(|| manager.records.last().cloned());
            if let Some(record) = &record {
                manager.settings.active_window_id = Some(record.id);
            }
            record.map(|record| record.window)
        }
    };
    if let Some(window) = active_window {
        let _ = window.update(cx, |_, window, _cx| window.activate_window());
        return None;
    }
    let (sessions, saved_active_id) = {
        let manager = cx.global::<WindowManager>();
        (
            manager.settings.window_sessions.clone(),
            manager.settings.active_window_id,
        )
    };
    let sessions = if sessions.is_empty() {
        vec![WindowSession::from_settings(
            cx.global::<WindowManager>().next_id,
            &cx.global::<WindowManager>().settings,
        )]
    } else {
        sessions.into_iter().take(MAX_RESTORED_WINDOWS).collect()
    };
    Some((sessions, saved_active_id))
}

fn finish_restore(saved_active_id: Option<u64>, cx: &mut App) {
    let records = cx.global::<WindowManager>().records.clone();
    let mut restored = records
        .iter()
        .filter_map(|record| {
            record
                .workspace
                .update(cx, |workspace, _cx| {
                    WindowSession::from_settings(record.id, workspace.settings())
                })
                .ok()
        })
        .collect::<Vec<_>>();
    let settings = {
        let manager = cx.global_mut::<WindowManager>();
        manager.starting &= manager.records.is_empty();
        for session in &mut restored {
            session.geometry = manager.session(session.id).and_then(|saved| saved.geometry);
        }
        replace_session_snapshot(&mut manager.settings, restored, !records.is_empty());
        manager.settings.active_window_id = saved_active_id
            .filter(|id| manager.records.iter().any(|record| record.id == *id))
            .or_else(|| manager.records.first().map(|record| record.id));
        sync_compatibility_facade(&mut manager.settings);
        manager.settings.clone()
    };
    settings.save();
    cx.update_global::<SharedPreferences, _>(|shared, _cx| shared.settings = settings.clone());
    if let Some(record) = cx.global::<WindowManager>().active() {
        let _ = record
            .window
            .update(cx, |_, window, _cx| window.activate_window());
    }
}

/// GPUI 0.3.0 puts a window with its own title bar half a resize frame above
/// the place it is given on Windows. A window left at the top edge is saved
/// this much below it.
const HALF_FRAME: f32 = 4.;

/// Keep the title bar on the screen, and a window left at the top edge where
/// it was.
fn keep_title_bar_on_screen(
    mut bounds: Bounds<Pixels>,
    screens: &[Bounds<Pixels>],
) -> Bounds<Pixels> {
    if let Some(screen) = screens
        .iter()
        .find(|screen| screen.contains(&bounds.center()))
    {
        bounds.origin.y = bounds.origin.y.max(screen.top() + px(HALF_FRAME));
    }
    bounds
}

/// The part of a display that a window may take.
fn free_part(display: &dyn PlatformDisplay) -> Bounds<Pixels> {
    let visible = display.visible_bounds();
    if cfg!(any(target_os = "linux", target_os = "freebsd")) {
        below_panel(visible)
    } else {
        visible
    }
}

/// GPUI knows the whole screen on Linux and not what the desktop's panel takes
/// of it. The panels of XFCE (27 points at 100 %), GNOME (32) and KDE (44) are
/// all lower than this. The first two are at the top, where a title bar behind
/// one could not be reached.
fn below_panel(mut screen: Bounds<Pixels>) -> Bounds<Pixels> {
    const PANEL: Pixels = px(48.);
    screen.origin.y += PANEL;
    screen.size.height -= PANEL;
    screen
}

/// A display as a window that opens sees it.
#[derive(Clone, Copy)]
struct Room {
    /// Where a window can have been left.
    whole: Bounds<Pixels>,
    /// Where a window goes that no longer fits.
    free: Bounds<Pixels>,
    /// How far outside a window that fits can be saved.
    margin: Pixels,
}

/// With a compositor on Linux, the saved size and place of a window count the
/// shadow that is drawn around it.
const SHADOW: Pixels = px(20.);

impl Room {
    fn of(display: &dyn PlatformDisplay, maximized: bool) -> Self {
        let visible = display.visible_bounds();
        let mut room = Self {
            // On a Mac a part of a window can be left behind the Dock.
            whole: if cfg!(target_os = "macos") {
                display.bounds()
            } else {
                visible
            },
            // The window manager sees to the panel when it maximizes one.
            free: if maximized {
                visible
            } else {
                free_part(display)
            },
            margin: if cfg!(any(target_os = "linux", target_os = "freebsd")) {
                SHADOW
            } else {
                px(0.)
            },
        };
        if cfg!(windows) {
            room.whole.origin.y += px(HALF_FRAME);
            room.free.origin.y += px(HALF_FRAME);
        }
        room
    }
}

/// Whether enough of a window's title bar is in view to take hold of it. The
/// Dock hides it. A window left at the top is in reach, also when the menu bar
/// has grown since.
fn in_reach(window: &Bounds<Pixels>, room: &Room) -> bool {
    let top = point(room.free.left(), room.whole.top());
    let view = Bounds::from_corners(top, room.free.bottom_right());
    let bar = Bounds::new(window.origin, size(window.size.width, px(20.)));
    let seen = bar.intersect(&view).size;
    seen.width >= px(100.) && seen.height >= px(20.)
}

/// Where a window opens, and in which of the rooms. One that was `left`
/// somewhere it still fits stays as it was. Otherwise it is no larger than the
/// free part and wholly inside it, however large the display and its scale
/// were before. With `strays`, a window that only stands partly outside stays
/// too, if its title bar is in reach. Otherwise its display counts as gone.
fn place_in_room(
    left: Option<Bounds<Pixels>>,
    size: Size<Pixels>,
    min: Size<Pixels>,
    rooms: &[Room],
    strays: bool,
) -> (usize, Bounds<Pixels>) {
    let shared = |ix: usize, left: &Bounds<Pixels>| {
        let shared = rooms[ix].whole.intersect(left).size;
        f32::from(shared.width) * f32::from(shared.height)
    };
    let home = left.and_then(|left| {
        (0..rooms.len())
            .rev()
            .filter(|&ix| shared(ix, &left) > 0.)
            .max_by(|&a, &b| shared(a, &left).total_cmp(&shared(b, &left)))
            .filter(|&ix| !strays || in_reach(&left, &rooms[ix]))
            .map(|ix| (ix, left))
    });
    let Some((ix, left)) = home else {
        // A new window, or one whose display is gone.
        let free = rooms[0].free;
        let size = left.map_or(size, |left| left.size);
        let size = size.min(&free.size).max(&min);
        let centered = Bounds::centered_at(free.center(), size);
        return (0, Bounds::new(centered.origin.max(&free.origin), size));
    };
    let Room {
        whole,
        free,
        margin,
    } = rooms[ix];
    // Scaled displays round the edges.
    let slack = px(1.);
    // Linux saves a full-screen window as one that covers the display.
    let edges = |at: Bounds<Pixels>| [at.left(), at.top(), at.right(), at.bottom()];
    let mut sides = edges(left).into_iter().zip(edges(whole));
    let covers = sides.all(|(left, whole)| (left - whole).abs() <= slack);
    let no_larger = left.size.min(&whole.size) == left.size;
    if strays && no_larger && !covers {
        return (ix, left);
    }
    let along = |start: Pixels, length: Pixels, whole: [Pixels; 2], free: [Pixels; 2], min| {
        let out = margin + slack;
        if !covers && start >= whole[0] - out && start + length <= whole[1] + out {
            return (start, length);
        }
        let length = length.min(free[1] - free[0]).max(min);
        (start.min(free[1] - length).max(free[0]), length)
    };
    let (x, width) = along(
        left.left(),
        left.size.width,
        [whole.left(), whole.right()],
        [free.left(), free.right()],
        min.width,
    );
    let (y, height) = along(
        left.top(),
        left.size.height,
        [whole.top(), whole.bottom()],
        [free.top(), free.bottom()],
        min.height,
    );
    (ix, Bounds::new(point(x, y), gpui_kit::size(width, height)))
}

/// Where a workspace opens, and the display it is on when GPUI has to be told.
fn workspace_place(
    left: Option<&crate::settings::WindowGeometry>,
    min: Size<Pixels>,
    mut displays: Vec<std::rc::Rc<dyn PlatformDisplay>>,
    primary: Option<std::rc::Rc<dyn PlatformDisplay>>,
) -> (Option<DisplayId>, Bounds<Pixels>) {
    let maximized = left.is_some_and(|left| left.maximized);
    let left = left.map(|left| {
        Bounds::new(
            point(px(left.x), px(left.y)),
            size(px(left.width), px(left.height)),
        )
    });
    let new = size(px(1280.), px(800.));
    // On Wayland GPUI names no first display, and gives the others too small
    // with a scale such as 125 %. The compositor sees to the size there.
    let Some(primary) = primary else {
        return (
            None,
            left.unwrap_or_else(|| Bounds::new(Point::default(), new)),
        );
    };
    // Places on a Mac count from a corner of their own display, and GPUI
    // opens every window on the first one.
    displays.retain(|display| !cfg!(target_os = "macos") && display.id() != primary.id());
    displays.insert(0, primary);
    let rooms: Vec<_> = displays
        .iter()
        .map(|display| Room::of(display.as_ref(), maximized))
        .collect();
    let (ix, bounds) = place_in_room(left, new, min, &rooms, cfg!(target_os = "macos"));
    // Windows opens on the first display when it hears of no other.
    (cfg!(windows).then(|| displays[ix].id()), bounds)
}

/// Rísta's icon for window managers that take it from the window. The other
/// systems take it from the bundle, the program or the desktop entry.
fn window_icon() -> Option<std::sync::Arc<image::RgbaImage>> {
    static ICON: std::sync::LazyLock<Option<std::sync::Arc<image::RgbaImage>>> =
        std::sync::LazyLock::new(|| {
            let icon = image::load_from_memory(include_bytes!("../public/icon.png")).ok()?;
            // The whole picture is more than an X11 request holds.
            Some(icon.thumbnail(128, 128).into_rgba8().into())
        });
    ICON.clone()
}

/// What the windows of the app have in common.
fn window_options(bounds: WindowBounds, min_size: Size<Pixels>, cx: &App) -> WindowOptions {
    let bounds = if cfg!(windows) {
        let screens = cx
            .displays()
            .iter()
            .map(|display| display.visible_bounds())
            .collect::<Vec<_>>();
        let place = |bounds| keep_title_bar_on_screen(bounds, &screens);
        match bounds {
            WindowBounds::Windowed(bounds) => WindowBounds::Windowed(place(bounds)),
            WindowBounds::Maximized(bounds) => WindowBounds::Maximized(place(bounds)),
            WindowBounds::Fullscreen(bounds) => WindowBounds::Fullscreen(place(bounds)),
        }
    } else {
        bounds
    };
    let linux = cfg!(any(target_os = "linux", target_os = "freebsd"));
    WindowOptions {
        window_bounds: Some(bounds),
        window_min_size: Some(min_size),
        // macOS gives a new window the keyboard before it can tell VoiceOver,
        // which then never hears where the keyboard is. Whoever opens the
        // window gives it the keyboard afterwards.
        focus: !cfg!(target_os = "macos"),
        kind: WindowKind::Normal,
        // Linux window managers group windows by app id (WM_CLASS / xdg
        // app_id); macOS takes it from the bundle.
        app_id: Some("no.ogard.rista".to_string()),
        icon: linux.then(window_icon).flatten(),
        titlebar: Some(TitlebarOptions {
            // Until a vault is open. The Window menu on macOS lists only windows
            // with a title, and the bar does not draw it.
            title: Some("Rísta".into()),
            traffic_light_position: Some(point(px(12.), px(13.))),
            ..TitleBar::title_bar_options()
        }),
        // Rísta draws its own title bar with window controls; without this
        // GNOME adds an empty server-side bar above it.
        window_decorations: linux.then_some(WindowDecorations::Client),
        ..TitleBar::window_options()
    }
}

async fn create_workspace(
    id: u64,
    session: Option<WindowSession>,
    initial_paths: Vec<PathBuf>,
    restore_session: bool,
    reserved: bool,
    cx: &mut AsyncApp,
) -> Option<WindowRecord> {
    let opening = cx.update(|cx| {
        let geometry = session
            .as_ref()
            .and_then(|session| session.geometry.as_ref())
            .filter(|geometry| valid_geometry(geometry));
        let min_size = size(px(MIN_WIDTH), px(MIN_HEIGHT));
        let (display_id, bounds) =
            workspace_place(geometry, min_size, cx.displays(), cx.primary_display());
        let window_bounds = if geometry.is_some_and(|geometry| geometry.maximized) {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        };
        let mut options = window_options(window_bounds, min_size, cx);
        options.display_id = display_id;
        gpui_kit::open_window(options, cx, move |window, cx| {
            // GPUI asks for this before the window is on screen, and X11 window
            // managers do not hear it then.
            // The request is a toggle, so first let the manager say what it did.
            if cfg!(target_os = "linux") && matches!(window_bounds, WindowBounds::Maximized(_)) {
                window.on_next_frame(|window, _| {
                    if !window.is_maximized() {
                        window.zoom_window();
                    }
                });
            }
            if restore_session {
                // Until the first draw. What the workspace puts off comes
                // after it, and can be saved.
                cx.global_mut::<WindowManager>().restoring = true;
                cx.defer(|cx| cx.global_mut::<WindowManager>().restoring = false);
            }
            let mut settings = cx
                .global::<WindowManager>()
                .settings
                .clone()
                .for_vault(None);
            if let Some(session) = &session {
                apply_session(&mut settings, session);
            } else if !restore_session {
                prepare_explicit_startup(&mut settings);
            }
            let workspace = cx
                .new(|cx| Workspace::new(window, cx, id, settings, initial_paths, restore_session));
            // The first draw, and what the workspace has put off until then,
            // look the window up by its record.
            let geometry = session.and_then(|session| session.geometry);
            register_workspace(id, window.window_handle(), &workspace, geometry, cx);
            workspace
        })
    });
    let opened = opening.await.inspect_err(|error| {
        eprintln!("Rísta could not create a window: {error:#}");
    });
    cx.update(|cx| {
        let Ok((window, workspace)) = opened else {
            forget_workspace(id, reserved, cx);
            return None;
        };
        if !restore_session {
            cx.global::<WindowManager>().settings.save();
        }
        cx.activate(true);
        if cfg!(target_os = "macos") {
            let _ = window.update(cx, |_, window, _| window.activate_window());
        }
        Some(WindowRecord {
            id,
            window,
            workspace: workspace.downgrade(),
            settings: None,
        })
    })
}

fn register_workspace(
    id: u64,
    window: AnyWindowHandle,
    workspace: &Entity<Workspace>,
    geometry: Option<crate::settings::WindowGeometry>,
    cx: &mut App,
) {
    let mut session = WindowSession::from_settings(id, workspace.read(cx).settings());
    cx.update_global::<WindowManager, _>(|manager, _cx| {
        manager.next_id = next_available_id(
            manager.next_id,
            &manager.settings.window_sessions,
            &manager.records,
        );
        manager.register(id, window, workspace.downgrade());
        session.geometry = manager
            .session(id)
            .and_then(|saved| saved.geometry)
            .or(geometry);
        update_session(&mut manager.settings, session);
        if !manager.restoring || manager.settings.active_window_id.is_none() {
            manager.settings.active_window_id = Some(id);
        }
        if manager.settings.active_window_id == Some(id) {
            sync_compatibility_facade(&mut manager.settings);
        }
    });
}

/// The window for `id` did not open.
fn forget_workspace(id: u64, reserved: bool, cx: &mut App) {
    cx.update_global::<WindowManager, _>(|manager, _cx| {
        manager.records.retain(|record| record.id != id);
        if reserved {
            manager
                .settings
                .window_sessions
                .retain(|session| session.id != id);
            if manager.next_id == id.saturating_add(1) {
                manager.next_id = id;
            }
            if manager.settings.active_window_id == Some(id) {
                manager.settings.active_window_id = manager.records.last().map(|record| record.id);
            }
            if cfg!(target_os = "macos") || !manager.records.is_empty() {
                manager.settings.save();
            }
        }
    });
    if let Some(record) = front_record(cx) {
        let _ = record.workspace.update(cx, |workspace, cx| {
            workspace.note_problem(
                workspace.tr(
                    "Could not create a new window.",
                    "Kunne ikke opprette et nytt vindu.",
                ),
                cx,
            );
        });
    }
}

pub(crate) fn save_geometry(
    id: u64,
    geometry: crate::settings::WindowGeometry,
    cx: &mut Context<Workspace>,
) {
    cx.update_global::<WindowManager, _>(|manager, _cx| {
        if manager.restoring || manager.quitting {
            return;
        }
        if let Some(session) = manager
            .settings
            .window_sessions
            .iter_mut()
            .find(|session| session.id == id)
        {
            if valid_geometry(&geometry) {
                session.geometry = Some(geometry);
            }
        }
        manager.settings.save();
    });
}

fn valid_geometry(geometry: &crate::settings::WindowGeometry) -> bool {
    geometry.x.is_finite()
        && geometry.y.is_finite()
        && geometry.width.is_finite()
        && geometry.height.is_finite()
        && geometry.width >= MIN_WIDTH
        && geometry.height >= MIN_HEIGHT
        && geometry.width <= 10000.
        && geometry.height <= 10000.
}

/// The workspace, or its Settings, is in front.
pub(crate) fn activate_window(id: u64, cx: &mut Context<Workspace>) {
    cx.update_global::<WindowManager, _>(|manager, _cx| {
        if manager.restoring || manager.quitting {
            return;
        }
        manager.settings.active_window_id = Some(id);
        sync_compatibility_facade(&mut manager.settings);
        manager.settings.save();
    });
}

/// `Context::subscribe_in`, kept to the window it is given. GPUI's own hands
/// the callback the window that last drew the subscriber, and skips it once
/// that window has closed, so another window that only reads a workspace or a
/// note would take over their events.
pub(crate) fn subscribe_here<T: 'static, E: EventEmitter<V>, V: 'static>(
    emitter: &Entity<E>,
    window: &mut Window,
    cx: &mut Context<T>,
    mut on_event: impl FnMut(&mut T, &Entity<E>, &V, &mut Window, &mut Context<T>) + 'static,
) -> Subscription {
    let subscriber = cx.weak_entity();
    window.subscribe(emitter, cx, move |emitter, event, window, cx| {
        let _ = subscriber.update(cx, |this, cx| on_event(this, &emitter, event, window, cx));
    })
}

/// `Context::observe_in`, kept to the window it is given.
pub(crate) fn observe_here<T: 'static, E: 'static>(
    observed: &Entity<E>,
    window: &mut Window,
    cx: &mut Context<T>,
    mut on_notify: impl FnMut(&mut T, Entity<E>, &mut Window, &mut Context<T>) + 'static,
) -> Subscription {
    let observer = cx.weak_entity();
    window.observe(observed, cx, move |observed, window, cx| {
        let _ = observer.update(cx, |this, cx| on_notify(this, observed, window, cx));
    })
}

pub(crate) fn observe_window_closed(cx: &mut App) {
    cx.on_window_closed(|cx, closed_id| {
        let manager = cx.global_mut::<WindowManager>();
        let Some(ix) = manager
            .records
            .iter()
            .position(|record| record.owns(closed_id))
        else {
            return;
        };
        if manager.records[ix].window.window_id() != closed_id {
            // Settings are no session, so the saved ones stay as they are.
            let settings = manager.records[ix].settings.take();
            let workspace = manager.records[ix].workspace.clone();
            if settings.is_some_and(|settings| settings.hand_back) {
                cx.defer(move |cx| {
                    in_workspace(&workspace, cx, |workspace, window, cx| {
                        workspace.settings_closed(window, cx)
                    });
                });
            }
            return;
        }
        let WindowRecord { id, settings, .. } = manager.records.remove(ix);
        let live = !manager.restoring && !manager.quitting;
        if live {
            let active_is_live = manager
                .settings
                .active_window_id
                .is_some_and(|active| manager.records.iter().any(|record| record.id == active));
            if !active_is_live {
                manager.settings.active_window_id =
                    manager.records.last().map(|record| record.id).or(Some(id));
            }
            let next_active = manager
                .settings
                .active_window_id
                .filter(|active| manager.records.iter().any(|record| record.id == *active));
            remove_closed_session(&mut manager.settings, id, next_active);
            sync_compatibility_facade(&mut manager.settings);
            manager.settings.save();
        }
        if let Some(settings) = settings {
            // Alone it would edit nothing, and keep the app running where the
            // last window ends it.
            cx.defer(move |cx| {
                let _ = settings
                    .window
                    .update(cx, |_, window, _| window.remove_window());
            });
        }
    })
    .detach();
}

/// The system can end the app without `quit`: from the Dock, at a logout and for an update.
pub(crate) fn save_at_exit(cx: &mut App) {
    cx.on_app_quit(|cx| {
        let records = cx.global::<WindowManager>().records.clone();
        for record in &records {
            let _ = record.window.update(cx, |_, window, cx| {
                record.workspace.update(cx, |workspace, cx| {
                    workspace.commit_settings_text(window, cx);
                    workspace.write_open_cells(window, cx);
                    let _ = workspace.save_all(cx);
                })
            });
        }
        give_typed_names(&records, cx);
        async {}
    })
    .detach();
}

/// Gives the names that are still typed in a window, once the notes of all of
/// them are saved. `None`, or the window where one is refused.
fn give_typed_names(records: &[WindowRecord], cx: &mut App) -> Option<AnyWindowHandle> {
    let mut refused = None;
    for record in records {
        let given = record.window.update(cx, |_, window, cx| {
            (record.workspace).update(cx, |workspace, cx| workspace.give_typed_names(window, cx))
        });
        if matches!(given, Ok(Ok(false))) {
            refused = Some(record.window);
        }
    }
    refused
}

pub(crate) fn quit(cx: &mut App) {
    let records = cx
        .try_global::<WindowManager>()
        .map(|manager| manager.records.clone())
        .unwrap_or_default();
    // No preference is saved once the windows are being put away.
    for record in &records {
        let _ = record.window.update(cx, |_, window, cx| {
            record.workspace.update(cx, |workspace, cx| {
                workspace.commit_settings_text(window, cx)
            })
        });
    }
    cx.global_mut::<WindowManager>().restoring = true;
    for record in &records {
        let result = record.window.update(cx, |_, window, cx| {
            record.workspace.update(cx, |workspace, cx| {
                let written = workspace.write_open_cells(window, cx);
                let result = written.then(|| workspace.save_all(cx));
                let saved = matches!(result, Some(Ok(())));
                if !saved {
                    // A cell that could not be written has said why, and
                    // keeps the keyboard and its text.
                    if let Some(Err(unsaved)) = result {
                        workspace.note_unsaved(
                            &unsaved,
                            workspace.tr(
                                "Could not save before quitting.",
                                "Kunne ikke lagre før avslutning.",
                            ),
                            cx,
                        );
                        workspace.focus_workspace(window, cx);
                    }
                    window.activate_window();
                } else {
                    workspace.persist_tabs(cx);
                }
                saved
            })
        });
        if !matches!(&result, Ok(Ok(true))) {
            cx.global_mut::<WindowManager>().restoring = false;
            cx.global_mut::<WindowManager>().quitting = false;
            let _ = record
                .window
                .update(cx, |_, window, _| window.activate_window());
            return;
        }
    }
    // A star and a pinned tab follow the new name, and are saved with it.
    cx.global_mut::<WindowManager>().restoring = false;
    if let Some(window) = give_typed_names(&records, cx) {
        let _ = window.update(cx, |_, window, _| window.activate_window());
        return;
    }

    let mut aggregate = Settings::default();
    for record in &records {
        let geometry = record.window.update(cx, |_, window, _| {
            let bounds = window.window_bounds().get_bounds();
            crate::settings::WindowGeometry {
                x: f32::from(bounds.origin.x),
                y: f32::from(bounds.origin.y),
                width: f32::from(bounds.size.width),
                height: f32::from(bounds.size.height),
                maximized: window.is_maximized(),
            }
        });
        let session = record.workspace.update(cx, |workspace, _cx| {
            WindowSession::from_settings(record.id, workspace.settings())
        });
        if let Ok(mut session) = session {
            if let Some(geometry) = geometry.ok().filter(valid_geometry) {
                session.geometry = Some(geometry);
            } else {
                session.geometry = cx
                    .global::<WindowManager>()
                    .session(record.id)
                    .and_then(|saved| saved.geometry);
            }
            update_session(&mut aggregate, session);
        }
    }
    let manager = cx.global_mut::<WindowManager>();
    replace_session_snapshot(
        &mut manager.settings,
        aggregate.window_sessions,
        !records.is_empty(),
    );
    if !records.is_empty()
        && !manager
            .settings
            .active_window_id
            .is_some_and(|id| records.iter().any(|record| record.id == id))
    {
        manager.settings.active_window_id = records.last().map(|record| record.id);
    }
    sync_compatibility_facade(&mut manager.settings);
    manager.quitting = true;
    manager.settings.save();
    for record in &records {
        let _ = record.workspace.update(cx, |workspace, cx| {
            workspace.stop_agent_process(cx);
        });
    }
    cx.quit();
}

pub(crate) fn publish(
    id: u64,
    root: Option<&Path>,
    baseline: &Settings,
    current: &Settings,
    cx: &mut Context<Workspace>,
) -> Settings {
    let manager = cx.global::<WindowManager>();
    if manager.restoring || manager.quitting {
        return with_local_settings(manager.settings.clone(), current);
    }
    let (settings, shared_settings, changed) = {
        let manager = cx.global::<WindowManager>();
        let (mut merged, changed) = merge_preferences(
            baseline,
            current,
            &manager.settings,
            root.map(crate::scoped_preferences::Change::Edit),
        );
        let mut session = WindowSession::from_settings(id, current);
        session.geometry = manager.session(id).and_then(|session| session.geometry);
        update_session(&mut merged, session);
        sync_compatibility_facade(&mut merged);
        (merged.clone(), merged, changed)
    };
    cx.update_global::<WindowManager, _>(|manager, _cx| {
        manager.settings = settings.clone();
    });
    if changed {
        cx.update_global::<SharedPreferences, _>(|shared, _cx| {
            shared.settings = shared_settings.clone();
        });
    }
    settings.save();
    settings
}

/// Commit a change prepared against the current app snapshot, without
/// replacing any window session with this caller's projected preferences.
pub(crate) fn save_preferences(settings: Settings, cx: &mut App) -> std::io::Result<()> {
    let manager = cx.global::<WindowManager>();
    if manager.restoring || manager.quitting {
        return Err(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            "workspace lifecycle transition in progress",
        ));
    }
    settings.save_checked()?;
    cx.global_mut::<WindowManager>().settings = settings.clone();
    cx.global_mut::<SharedPreferences>().settings = settings;
    Ok(())
}

pub(crate) fn with_caller_facade(settings: Settings, current: &Settings) -> Settings {
    let sessions = settings.window_sessions.clone();
    let active_window_id = settings.active_window_id;
    let mut local = with_local_settings(settings, current);
    local.window_sessions = sessions;
    local.active_window_id = active_window_id;
    local
}

fn next_available_id(start: u64, sessions: &[WindowSession], records: &[WindowRecord]) -> u64 {
    let used = sessions
        .iter()
        .map(|session| session.id)
        .chain(records.iter().map(|record| record.id))
        .collect::<BTreeSet<_>>();
    let mut candidate = start.max(1);
    while used.contains(&candidate) {
        candidate = candidate.wrapping_add(1).max(1);
    }
    candidate
}

fn sync_compatibility_facade(settings: &mut Settings) {
    let session = settings
        .window_sessions
        .iter()
        .find(|session| Some(session.id) == settings.active_window_id)
        .or_else(|| settings.window_sessions.last())
        .cloned();
    if let Some(session) = session {
        apply_session(settings, &session);
    }
}

fn replace_session_snapshot(
    settings: &mut Settings,
    live_sessions: Vec<WindowSession>,
    has_live_windows: bool,
) {
    if has_live_windows {
        for session in &live_sessions {
            remember_panels(settings, session);
        }
        settings.window_sessions = live_sessions;
    }
}

fn clear_fallback_session_without_live_windows(settings: &mut Settings, has_live_windows: bool) {
    if !has_live_windows {
        settings.window_sessions.clear();
        settings.active_window_id = None;
    }
}

pub(crate) fn normalize_sessions(settings: &mut Settings) {
    if settings.window_sessions.is_empty() {
        settings.window_sessions = vec![WindowSession::from_settings(1, settings)];
        settings.active_window_id = Some(1);
        return;
    }

    let mut used = BTreeSet::new();
    let mut next = 1_u64;
    settings.window_sessions.truncate(MAX_RESTORED_WINDOWS);
    for session in &mut settings.window_sessions {
        if session.id == 0 || !used.insert(session.id) {
            while used.contains(&next) {
                next = next.saturating_add(1);
            }
            session.id = next;
            used.insert(next);
            next = next.saturating_add(1);
        }
    }
    if !settings
        .active_window_id
        .is_some_and(|id| used.contains(&id))
    {
        settings.active_window_id = settings.window_sessions.last().map(|session| session.id);
    }
}

pub(crate) fn merge_shared_settings(
    baseline: &Settings,
    updated: &Settings,
    authoritative: &Settings,
) -> (Settings, bool) {
    merge_preferences(baseline, updated, authoritative, None)
}

pub(crate) fn merge_preferences(
    baseline: &Settings,
    updated: &Settings,
    authoritative: &Settings,
    change: Option<crate::scoped_preferences::Change<'_>>,
) -> (Settings, bool) {
    let Ok(baseline) = serde_json::to_value(baseline) else {
        return (authoritative.clone(), false);
    };
    let Ok(mut updated) = serde_json::to_value(updated) else {
        return (authoritative.clone(), false);
    };
    let Ok(mut authoritative_value) = serde_json::to_value(authoritative) else {
        return (authoritative.clone(), false);
    };
    let mut changed = change.is_some_and(|change| {
        crate::scoped_preferences::capture(
            change,
            &baseline,
            &mut updated,
            &mut authoritative_value,
        )
    });
    changed |= merge_object(&baseline, &updated, &mut authoritative_value, true);
    if !changed {
        return (authoritative.clone(), false);
    }
    (
        serde_json::from_value(authoritative_value).unwrap_or_else(|_| authoritative.clone()),
        true,
    )
}

pub(crate) fn with_local_settings(mut settings: Settings, local: &Settings) -> Settings {
    let (Ok(mut settings_value), Ok(local_value)) =
        (serde_json::to_value(&settings), serde_json::to_value(local))
    else {
        return settings;
    };
    let (Some(settings_object), Some(local_object)) =
        (settings_value.as_object_mut(), local_value.as_object())
    else {
        return settings;
    };
    for field in LOCAL_FIELDS {
        if let Some(value) = local_object.get(*field) {
            settings_object.insert((*field).to_string(), value.clone());
        }
    }
    serde_json::from_value(settings_value).unwrap_or_else(|_| {
        settings.window_sessions = local.window_sessions.clone();
        settings.active_window_id = local.active_window_id;
        settings.panel_layout = local.panel_layout.clone();
        settings.vault_panels = local.vault_panels.clone();
        settings.properties_visibility = local.properties_visibility;
        settings.last_vault = local.last_vault.clone();
        settings.active_folder = local.active_folder.clone();
        settings.open_tabs = local.open_tabs.clone();
        settings.active_tab = local.active_tab.clone();
        settings.editor_session = local.editor_session.clone();
        settings.view_mode = local.view_mode;
        settings.pinned_tabs = local.pinned_tabs.clone();
        settings.sidebar_collapsed = local.sidebar_collapsed;
        settings.inspector_open = local.inspector_open;
        settings.graph_dock_open = local.graph_dock_open;
        settings.agent_open = local.agent_open;
        settings.toolbar_layout = local.toolbar_layout.clone();
        settings.panes = local.panes.clone();
        settings.expanded_folders = local.expanded_folders.clone();
        settings.sidebar_width = local.sidebar_width;
        settings.dock_width = local.dock_width;
        settings.dock_heights = local.dock_heights.clone();
        settings
    })
}

fn remove_closed_session(settings: &mut Settings, closed_id: u64, next_active: Option<u64>) {
    if let Some(next_active) = next_active {
        settings
            .window_sessions
            .retain(|session| session.id != closed_id);
        if settings.active_window_id == Some(closed_id) {
            settings.active_window_id = Some(next_active);
        }
    }
}

fn merge_object(baseline: &Value, updated: &Value, target: &mut Value, top_level: bool) -> bool {
    if !baseline.is_object() || !updated.is_object() || !target.is_object() {
        if baseline != updated {
            *target = updated.clone();
            return true;
        }
        return false;
    }
    let (Some(baseline), Some(updated), Some(target)) = (
        baseline.as_object(),
        updated.as_object(),
        target.as_object_mut(),
    ) else {
        return false;
    };

    let mut changed = false;
    for (key, updated_value) in updated {
        if top_level && LOCAL_FIELDS.contains(&key.as_str()) {
            continue;
        }
        let Some(baseline_value) = baseline.get(key) else {
            if target.get(key) != Some(updated_value) {
                target.insert(key.clone(), updated_value.clone());
                changed = true;
            }
            continue;
        };
        if baseline_value == updated_value {
            continue;
        }
        if let Some(target_value) = target.get_mut(key) {
            changed |= merge_object(baseline_value, updated_value, target_value, false);
        } else {
            target.insert(key.clone(), updated_value.clone());
            changed = true;
        }
    }
    for key in baseline.keys() {
        if updated.contains_key(key) || (top_level && LOCAL_FIELDS.contains(&key.as_str())) {
            continue;
        }
        if target.get(key) == baseline.get(key) && target.remove(key).is_some() {
            changed = true;
        }
    }
    changed
}

pub(crate) fn apply_session(settings: &mut Settings, session: &WindowSession) {
    settings.panel_layout = session.panel_layout.clone();
    if let Some(visibility) = session.properties_visibility {
        settings.properties_visibility = visibility;
    }
    // Legacy flat profiles and sessions stored these outside the inspector.
    for (open, panel) in [
        (session.graph_dock_open, crate::panel_layout::Panel::Graph),
        (session.agent_open, crate::panel_layout::Panel::Agent),
    ] {
        if open && !settings.panel_layout.shown(panel) {
            settings.panel_layout.select(panel);
        }
    }
    settings.dock_width = session
        .dock_width
        .filter(|width| crate::settings::valid_dock_width(*width));
    settings.dock_heights = session.dock_heights.clone();
    settings.last_vault = session.last_vault.clone();
    settings.active_folder = session.active_folder.clone();
    settings.open_tabs = session.open_tabs.clone();
    settings.active_tab = session.active_tab.clone();
    settings.editor_session = session.editor_session.clone();
    settings.view_mode = session.view_mode;
    settings.pinned_tabs = session.pinned_tabs.clone();
    settings.sidebar_collapsed = session.sidebar_collapsed;
    settings.inspector_open = session.inspector_open;
    settings.toolbar_layout = session.toolbar_layout.clone();
    settings.graph_dock_open = settings
        .panel_layout
        .shown(crate::panel_layout::Panel::Graph);
    settings.agent_open = settings
        .panel_layout
        .shown(crate::panel_layout::Panel::Agent);
    settings.panes = session.panes.clone();
    settings.expanded_folders = session.expanded_folders.clone();
    settings.sidebar_width = session
        .sidebar_width
        .filter(|width| crate::settings::valid_sidebar_width(*width));
}

fn remember_panels(settings: &mut Settings, session: &WindowSession) {
    if let Some(root) = &session.last_vault {
        settings.vault_panels.insert(
            root.clone(),
            crate::panel_layout::VaultPanels::capture(session),
        );
    }
}

pub(crate) fn update_session(settings: &mut Settings, session: WindowSession) {
    remember_panels(settings, &session);
    if let Some(existing) = settings
        .window_sessions
        .iter_mut()
        .find(|existing| existing.id == session.id)
    {
        *existing = session;
    } else {
        settings.window_sessions.push(session);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        clear_fallback_session_without_live_windows, merge_shared_settings, next_available_id,
        normalize_sessions, prepare_explicit_startup, prepare_new_window_session,
        remove_closed_session, replace_session_snapshot, sync_compatibility_facade, update_session,
        with_local_settings, Room,
    };
    use crate::settings::{Appearance, Settings, TreeSort, ViewMode, WindowSession};
    use gpui_kit::{point, px, size, Bounds, Pixels};
    use std::{
        collections::{BTreeSet, HashMap},
        path::PathBuf,
    };

    #[test]
    fn toolbar_preferences_follow_the_window_instead_of_leaking_to_other_windows() {
        let mut settings: Settings = serde_json::from_str(
            r#"{"toolbar_layout":{"show_developer_tools":false,"pinned":["words","path"]}}"#,
        )
        .unwrap();
        normalize_sessions(&mut settings);
        let snapshot = serde_json::to_value(&settings.window_sessions[0]).unwrap();
        assert_eq!(snapshot["toolbar_layout"]["show_developer_tools"], false);
        assert_eq!(
            snapshot["toolbar_layout"]["pinned"],
            serde_json::json!(["words", "path"])
        );
        let other = with_local_settings(settings, &Settings::default());
        assert_eq!(
            serde_json::to_value(other).unwrap()["toolbar_layout"]["show_developer_tools"],
            true
        );
    }

    #[test]
    fn old_flat_settings_migrate_to_one_window() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"open_tabs":["/tmp/a.md"],"view_mode":"preview"}"#).unwrap();
        normalize_sessions(&mut settings);
        assert_eq!(settings.window_sessions.len(), 1);
        assert_eq!(settings.window_sessions[0].open_tabs, vec!["/tmp/a.md"]);
        assert_eq!(settings.window_sessions[0].view_mode, ViewMode::Preview);
        assert_eq!(settings.active_window_id, Some(1));
    }

    #[test]
    fn two_window_sessions_roundtrip_without_cross_contamination() {
        let mut settings = Settings::default();
        settings.window_sessions = vec![
            WindowSession::from_settings(1, &settings),
            WindowSession::from_settings(2, &settings),
        ];
        settings.window_sessions[0].last_vault = Some(PathBuf::from("/vault/a"));
        settings.window_sessions[1].last_vault = Some(PathBuf::from("/vault/b"));
        settings.window_sessions[0].sidebar_width = Some(320.);
        settings.window_sessions[1].sidebar_width = Some(410.);
        let restored: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(
            restored.window_sessions[0].last_vault,
            Some(PathBuf::from("/vault/a"))
        );
        assert_eq!(
            restored.window_sessions[1].last_vault,
            Some(PathBuf::from("/vault/b"))
        );
        assert_eq!(restored.window_sessions[0].sidebar_width, Some(320.));
        assert_eq!(restored.window_sessions[1].sidebar_width, Some(410.));
    }

    #[test]
    fn stale_publishers_merge_distinct_fields_and_map_keys() {
        let baseline = Settings::default();
        let mut authoritative = baseline.clone();
        authoritative.appearance = Appearance::Light;
        authoritative
            .base_views
            .insert("/vault/other.base".into(), 2);
        let mut first = baseline.clone();
        first.language = crate::settings::Language::Norwegian;
        first.base_views.insert("/vault/first.base".into(), 1);
        let (authoritative, changed) = merge_shared_settings(&baseline, &first, &authoritative);
        assert!(changed);
        assert_eq!(authoritative.appearance, Appearance::Light);
        assert_eq!(authoritative.language, crate::settings::Language::Norwegian);
        assert_eq!(authoritative.base_views.get("/vault/other.base"), Some(&2));
        assert_eq!(authoritative.base_views.get("/vault/first.base"), Some(&1));
        let mut second = baseline.clone();
        second.tree_sort = TreeSort::Modified;
        second.base_views.insert("/vault/second.base".into(), 3);
        let (authoritative, changed) = merge_shared_settings(&baseline, &second, &authoritative);
        assert!(changed);
        assert_eq!(authoritative.language, crate::settings::Language::Norwegian);
        assert_eq!(authoritative.tree_sort, TreeSort::Modified);
        assert_eq!(authoritative.base_views.get("/vault/first.base"), Some(&1));
        assert_eq!(authoritative.base_views.get("/vault/second.base"), Some(&3));
    }

    #[test]
    fn publisher_does_not_acknowledge_shared_values_before_consuming_them() {
        let baseline = Settings::default();
        let mut first = baseline.clone();
        first.language = crate::settings::Language::Norwegian;
        let (authoritative, changed) = merge_shared_settings(&baseline, &first, &baseline);
        assert!(changed);

        let mut second = baseline.clone();
        second.tree_sort = TreeSort::Modified;
        let (authoritative, changed) = merge_shared_settings(&baseline, &second, &authoritative);
        assert!(changed);

        let second_baseline = second.clone();
        let (second_after_update, changed) =
            merge_shared_settings(&second_baseline, &authoritative, &second);
        assert!(changed);
        assert_eq!(
            second_after_update.language,
            crate::settings::Language::Norwegian
        );
        assert_eq!(second_after_update.tree_sort, TreeSort::Modified);
    }

    #[test]
    fn stale_map_updates_preserve_concurrent_deletions() {
        let mut baseline = Settings::default();
        baseline.base_views.insert("/vault/removed.base".into(), 1);
        let mut authoritative = baseline.clone();
        authoritative.base_views.remove("/vault/removed.base");

        let mut stale = baseline.clone();
        stale.base_views.insert("/vault/added.base".into(), 2);
        let (merged, changed) = merge_shared_settings(&baseline, &stale, &authoritative);

        assert!(changed);
        assert!(!merged.base_views.contains_key("/vault/removed.base"));
        assert_eq!(merged.base_views.get("/vault/added.base"), Some(&2));
    }

    #[test]
    fn local_session_fields_never_merge_into_shared_settings() {
        let baseline = Settings::default();
        let authoritative = baseline.clone();
        let mut updated = baseline.clone();
        updated.open_tabs = vec!["/tmp/note.md".into()];
        updated.active_folder = Some(PathBuf::from("/vault/subfolder"));
        updated.sidebar_width = Some(345.);
        updated.expanded_folders = HashMap::from([("/vault".into(), vec!["/vault/a".into()])]);
        let (merged, changed) = merge_shared_settings(&baseline, &updated, &authoritative);
        assert!(!changed);
        assert!(merged.open_tabs.is_empty());
        assert_eq!(merged.active_folder, None);
        assert_eq!(merged.sidebar_width, None);
        assert!(merged.expanded_folders.is_empty());
        let local = with_local_settings(merged, &updated);
        assert_eq!(local.open_tabs, vec!["/tmp/note.md"]);
        assert_eq!(local.active_folder, Some(PathBuf::from("/vault/subfolder")));
        assert_eq!(local.sidebar_width, Some(345.));
        assert_eq!(
            local.expanded_folders,
            HashMap::from([("/vault".into(), vec!["/vault/a".into()])])
        );
    }

    #[test]
    fn explicit_startup_replaces_saved_windows_and_preserves_view_mode() {
        let mut settings = Settings::default();
        settings.window_sessions = vec![WindowSession::from_settings(7, &settings)];
        settings.window_sessions[0].open_tabs = vec!["/saved.md".into()];
        settings.active_window_id = Some(7);
        settings.open_tabs = vec!["/saved.md".into()];
        settings.last_vault = Some(PathBuf::from("/saved-vault"));
        settings.view_mode = ViewMode::Preview;
        settings.pinned_tabs = vec!["/saved.md".into()];

        prepare_explicit_startup(&mut settings);

        assert!(settings.window_sessions.is_empty());
        assert!(settings.open_tabs.is_empty());
        assert!(settings.last_vault.is_none());
        assert_eq!(settings.view_mode, ViewMode::Preview);
        assert!(settings.pinned_tabs.is_empty());
        assert!(settings.active_window_id.is_none());

        normalize_sessions(&mut settings);
        assert_eq!(settings.window_sessions.len(), 1);
        assert_ne!(settings.window_sessions[0].id, 7);
        assert!(settings.window_sessions[0].open_tabs.is_empty());
        assert_eq!(settings.window_sessions[0].view_mode, ViewMode::Preview);
    }

    #[test]
    fn closing_one_session_removes_it_but_final_close_keeps_fallback() {
        let mut settings = Settings::default();
        settings.window_sessions = vec![
            WindowSession::from_settings(1, &settings),
            WindowSession::from_settings(2, &settings),
        ];
        settings.window_sessions[0].open_tabs = vec!["/one.md".into()];
        settings.window_sessions[1].open_tabs = vec!["/two.md".into()];
        settings.active_window_id = Some(2);

        remove_closed_session(&mut settings, 2, Some(1));
        assert_eq!(
            settings
                .window_sessions
                .iter()
                .map(|session| session.id)
                .collect::<Vec<_>>(),
            vec![1]
        );
        assert_eq!(settings.active_window_id, Some(1));

        remove_closed_session(&mut settings, 1, None);
        assert_eq!(settings.window_sessions.len(), 1);
        assert_eq!(settings.window_sessions[0].open_tabs, vec!["/one.md"]);
        assert_eq!(settings.active_window_id, Some(1));

        clear_fallback_session_without_live_windows(&mut settings, false);
        assert!(settings.window_sessions.is_empty());
        assert_eq!(settings.active_window_id, None);

        update_session(
            &mut settings,
            WindowSession::from_settings(3, &Settings::default()),
        );
        settings.active_window_id = Some(3);
        sync_compatibility_facade(&mut settings);
        assert_eq!(
            settings
                .window_sessions
                .iter()
                .map(|session| session.id)
                .collect::<Vec<_>>(),
            vec![3]
        );
        assert!(settings.open_tabs.is_empty());
    }

    #[test]
    fn quit_snapshot_replaces_saved_windows_but_keeps_no_live_fallback() {
        let mut settings = Settings::default();
        settings.window_sessions = vec![WindowSession::from_settings(1, &settings)];
        settings.window_sessions[0].open_tabs = vec!["/stale.md".into()];
        let live = vec![
            WindowSession::from_settings(2, &Settings::default()),
            WindowSession::from_settings(3, &Settings::default()),
        ];

        replace_session_snapshot(&mut settings, live, true);
        assert_eq!(
            settings
                .window_sessions
                .iter()
                .map(|session| session.id)
                .collect::<Vec<_>>(),
            vec![2, 3]
        );

        let mut fallback = Settings::default();
        fallback.window_sessions = vec![WindowSession::from_settings(4, &fallback)];
        replace_session_snapshot(&mut fallback, Vec::new(), false);
        assert_eq!(fallback.window_sessions.len(), 1);
        assert_eq!(fallback.window_sessions[0].id, 4);
    }

    #[test]
    fn compatibility_facade_tracks_only_the_selected_window() {
        let mut first = WindowSession::from_settings(1, &Settings::default());
        first.last_vault = Some(PathBuf::from("/vault/first"));
        first.open_tabs = vec!["/vault/first.md".into()];
        first.view_mode = ViewMode::Source;
        let mut second = WindowSession::from_settings(2, &Settings::default());
        second.last_vault = Some(PathBuf::from("/vault/second"));
        second.open_tabs = vec!["/vault/second.md".into()];
        second.view_mode = ViewMode::Preview;
        let mut settings = Settings::default();
        settings.window_sessions = vec![first, second];
        settings.active_window_id = Some(1);

        sync_compatibility_facade(&mut settings);
        assert_eq!(settings.last_vault, Some(PathBuf::from("/vault/first")));
        assert_eq!(settings.open_tabs, vec!["/vault/first.md"]);

        settings.window_sessions[1].last_vault = Some(PathBuf::from("/vault/background"));
        sync_compatibility_facade(&mut settings);
        assert_eq!(settings.last_vault, Some(PathBuf::from("/vault/first")));
        assert_eq!(settings.active_window_id, Some(1));

        settings.active_window_id = Some(2);
        sync_compatibility_facade(&mut settings);
        assert_eq!(
            settings.last_vault,
            Some(PathBuf::from("/vault/background"))
        );
        assert_eq!(settings.open_tabs, vec!["/vault/second.md"]);
        assert_eq!(settings.view_mode, ViewMode::Preview);
    }

    #[test]
    fn normalized_and_allocated_window_ids_are_unique_at_u64_max() {
        let mut settings = Settings::default();
        let mut maximum = WindowSession::from_settings(1, &settings);
        maximum.id = u64::MAX;
        let mut duplicate = WindowSession::from_settings(2, &settings);
        duplicate.id = u64::MAX;
        let mut zero = WindowSession::from_settings(3, &settings);
        zero.id = 0;
        settings.window_sessions = vec![maximum, duplicate, zero];

        normalize_sessions(&mut settings);

        let ids = settings
            .window_sessions
            .iter()
            .map(|session| session.id)
            .collect::<BTreeSet<_>>();
        assert_eq!(ids.len(), 3);
        assert!(!ids.contains(&0));
        assert!(ids.contains(&u64::MAX));
        let allocated = next_available_id(u64::MAX, &settings.window_sessions, &[]);
        assert_ne!(allocated, 0);
        assert!(!ids.contains(&allocated));
    }

    #[test]
    fn window_move_requires_matching_path_text_and_no_conflict() {
        let snapshot = super::TabWindowMove {
            token: Default::default(),
            path: PathBuf::from("/vault/Ø.md"),
            text: "# Hei 🌊\n".into(),
            cursor: 2,
            pinned: true,
            mode: crate::editor_layout::PaneMode::Source,
        };
        assert!(snapshot.matches(&snapshot.path, &snapshot.text, false));
        assert!(!snapshot.matches(&PathBuf::from("/vault/other.md"), &snapshot.text, false));
        assert!(!snapshot.matches(&snapshot.path, "# Hei\n", false));
        assert!(!snapshot.matches(&snapshot.path, &snapshot.text, true));
    }

    #[test]
    fn new_window_inherits_vault_but_never_inherits_tabs_or_layout() {
        let mut settings = Settings::default();
        settings.last_vault = Some(PathBuf::from("/vault"));
        settings.active_folder = Some(PathBuf::from("/vault/folder"));
        settings.open_tabs = vec!["/vault/old.md".into()];
        settings.active_tab = Some("/vault/old.md".into());
        settings.pinned_tabs = vec!["/vault/old.md".into()];
        settings.expanded_folders =
            HashMap::from([("/vault".into(), vec!["/vault/folder".into()])]);
        let source = WindowSession::from_settings(1, &settings);

        let empty = prepare_new_window_session(source.clone(), &[]);
        assert_eq!(empty.last_vault, Some(PathBuf::from("/vault")));
        assert!(empty.open_tabs.is_empty());
        assert!(empty.active_tab.is_none());
        assert!(empty.editor_session.is_none());
        assert!(empty.pinned_tabs.is_empty());

        let same_vault =
            prepare_new_window_session(source.clone(), &[PathBuf::from("/vault/new.md")]);
        assert_eq!(same_vault.last_vault, Some(PathBuf::from("/vault")));

        let outside = prepare_new_window_session(source, &[PathBuf::from("/other/new.md")]);
        assert!(outside.last_vault.is_none());
        assert!(outside.active_folder.is_none());
        assert!(outside.expanded_folders.is_empty());
    }

    #[test]
    fn publication_suppression_preserves_each_workspace_local_snapshot() {
        let baseline = Settings::default();
        let mut authoritative = baseline.clone();
        authoritative.language = crate::settings::Language::Norwegian;
        let mut current = baseline.clone();
        current.open_tabs = vec!["/workspace.md".into()];
        current.view_mode = ViewMode::Preview;
        let restored = with_local_settings(authoritative.clone(), &current);

        assert_eq!(restored.language, crate::settings::Language::Norwegian);
        assert_eq!(restored.open_tabs, vec!["/workspace.md"]);
        assert_eq!(restored.view_mode, ViewMode::Preview);
        assert!(authoritative.open_tabs.is_empty());
    }

    #[test]
    fn checked_publication_result_keeps_caller_local_state_and_shared_sessions() {
        let mut window_a = Settings::default();
        window_a.last_vault = Some(PathBuf::from("/vault/a"));
        window_a.open_tabs = vec!["/vault/a/note.md".into()];
        window_a.active_tab = Some("/vault/a/note.md".into());
        let mut window_b = Settings::default();
        window_b.last_vault = Some(PathBuf::from("/vault/b"));
        window_b.open_tabs = vec!["/vault/b/note.md".into()];
        window_b.active_tab = Some("/vault/b/note.md".into());
        window_b.view_mode = ViewMode::Preview;

        let mut persisted = Settings::default();
        persisted.window_sessions = vec![
            WindowSession::from_settings(1, &window_a),
            WindowSession::from_settings(2, &window_b),
        ];
        persisted.active_window_id = Some(1);
        sync_compatibility_facade(&mut persisted);
        let persisted_sessions = persisted.window_sessions.clone();
        let mut current_window_b = window_b.clone();
        current_window_b.window_sessions = vec![persisted_sessions[1].clone()];
        current_window_b.active_window_id = Some(2);

        let caller_settings = super::with_caller_facade(persisted.clone(), &current_window_b);
        assert_eq!(caller_settings.last_vault, Some(PathBuf::from("/vault/b")));
        assert_eq!(caller_settings.open_tabs, vec!["/vault/b/note.md"]);
        assert_eq!(
            caller_settings.active_tab.as_deref(),
            Some("/vault/b/note.md")
        );
        assert_eq!(caller_settings.view_mode, ViewMode::Preview);
        assert_eq!(caller_settings.window_sessions.len(), 2);
        assert_eq!(
            caller_settings.window_sessions[0].last_vault,
            Some(PathBuf::from("/vault/a"))
        );
        assert_eq!(
            caller_settings.window_sessions[1].last_vault,
            Some(PathBuf::from("/vault/b"))
        );
        assert_eq!(persisted.last_vault, Some(PathBuf::from("/vault/a")));
        assert_eq!(persisted.open_tabs, vec!["/vault/a/note.md"]);
        assert_eq!(persisted.window_sessions.len(), 2);
        assert_eq!(
            persisted.window_sessions[0].last_vault,
            Some(PathBuf::from("/vault/a"))
        );
        assert_eq!(
            persisted.window_sessions[1].last_vault,
            Some(PathBuf::from("/vault/b"))
        );
    }

    /// The Window menu on macOS leaves out a window without a title.
    #[gpui_kit::test]
    fn a_window_has_a_title_before_a_vault_is_open(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{px, size, Bounds, WindowBounds};
        let bounds = WindowBounds::Windowed(Bounds::default());
        let options = cx.update(|cx| super::window_options(bounds, size(px(1.), px(1.)), cx));
        let title = options.titlebar.unwrap().title;
        assert_eq!(title.as_deref(), Some("Rísta"));
    }

    #[cfg(target_os = "macos")]
    #[gpui_kit::test]
    fn a_window_gets_the_keyboard_when_it_can_tell_where_it_is(cx: &mut gpui_kit::TestAppContext) {
        let bounds = gpui_kit::WindowBounds::Windowed(area(0., 0., 900., 640.));
        let options = cx.update(|cx| super::window_options(bounds, size(px(1.), px(1.)), cx));
        assert!(!options.focus);
        crate::headless::start(&Settings::default(), cx);
        for _ in 0..2 {
            let window = crate::headless::open_window(Vec::new(), cx).window;
            cx.run_until_parked();
            let active = |window: &mut gpui_kit::Window| window.is_window_active();
            assert!(cx.update(|cx| window.update(cx, |_, window, _| active(window)).unwrap()));
        }
    }

    #[test]
    fn the_title_bar_stays_on_the_screen() {
        let screens = [area(0., 0., 1280., 752.), area(0., -1080., 1920., 1040.)];
        let top = |bounds| super::keep_title_bar_on_screen(bounds, &screens).origin.y;
        assert_eq!(top(area(0., 0., 1280., 752.)), px(4.));
        assert_eq!(top(area(0., 4., 1280., 748.)), px(4.));
        assert_eq!(top(area(100., 30., 800., 600.)), px(30.));
        assert_eq!(top(area(0., -1080., 1280., 752.)), px(-1076.));
    }

    fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    /// A display on Linux, where a window can be left behind the panel.
    fn linux(whole: Bounds<Pixels>) -> Room {
        Room {
            whole,
            free: super::below_panel(whole),
            margin: super::SHADOW,
        }
    }

    /// One on the other systems.
    fn other(whole: Bounds<Pixels>, free: Bounds<Pixels>) -> Room {
        let margin = px(0.);
        Room {
            whole,
            free,
            margin,
        }
    }

    fn placed(left: Option<Bounds<Pixels>>, rooms: &[Room], strays: bool) -> (usize, [f32; 4]) {
        let min = size(px(super::MIN_WIDTH), px(super::MIN_HEIGHT));
        let new = size(px(1280.), px(800.));
        let (ix, at) = super::place_in_room(left, new, min, rooms, strays);
        let at = [at.left(), at.top(), at.size.width, at.size.height];
        (ix, at.map(|side| f32::from(side).round()))
    }

    #[test]
    fn a_window_fits_a_display_that_got_another_scale() {
        // Left at 100 % on a display of 1280 × 800, under a panel of 27.
        let left = area(0., 27., 1280., 773.);
        for (scale, expected) in [
            (1., [0., 27., 1280., 773.]),
            (1.25, [0., 48., 1024., 592.]),
            (1.5, [0., 48., 853., 485.]),
            // No smaller than a workspace gets.
            (2., [0., 48., 720., 480.]),
        ] {
            let rooms = [linux(area(0., 0., 1280. / scale, 800. / scale))];
            assert_eq!(placed(Some(left), &rooms, false), (0, expected), "{scale}");
        }
        // The same on Windows, over a taskbar of 40.
        for (scale, expected) in [
            (1., [100., 60., 1700., 900.]),
            (1.25, [0., 4., 1536., 824.]),
            (1.5, [0., 4., 1280., 680.]),
            (2., [0., 4., 960., 500.]),
        ] {
            let free = area(0., 4., 1920. / scale, 1080. / scale - 40.);
            let rooms = [other(free, free)];
            let left = area(100., 60., 1700., 900.);
            assert_eq!(placed(Some(left), &rooms, false), (0, expected), "{scale}");
        }
    }

    #[test]
    fn a_window_stays_where_it_fits_and_comes_back_from_a_lost_display() {
        let rooms = [
            linux(area(0., 0., 1920., 1080.)),
            linux(area(1920., 0., 2560., 1440.)),
            linux(area(-1280., 0., 1280., 800.)),
        ];
        for (left, expected) in [
            // It fits, also behind the panel and at the other displays.
            (area(40., 0., 900., 640.), (0, [40., 0., 900., 640.])),
            (
                area(2000., 100., 2400., 1300.),
                (1, [2000., 100., 2400., 1300.]),
            ),
            (
                area(-1200., 50., 1000., 700.),
                (2, [-1200., 50., 1000., 700.]),
            ),
            // Over the edge between two, it goes to the one with most of it.
            (
                area(1800., 100., 1200., 700.),
                (1, [1920., 100., 1200., 700.]),
            ),
            (
                area(1000., 900., 1000., 700.),
                (0, [920., 380., 1000., 700.]),
            ),
        ] {
            assert_eq!(placed(Some(left), &rooms, false), expected);
        }
        // The display it was on is gone.
        let one = &rooms[..1];
        for (left, expected) in [
            (area(2000., 100., 1000., 700.), [460., 214., 1000., 700.]),
            (area(2000., 100., 2400., 1300.), [0., 48., 1920., 1032.]),
        ] {
            assert_eq!(placed(Some(left), one, false), (0, expected));
        }
        // A new window is as large as there is room for.
        assert_eq!(placed(None, one, false), (0, [320., 164., 1280., 800.]));
        let small = [linux(area(0., 0., 1280., 800.))];
        assert_eq!(placed(None, &small, false), (0, [0., 48., 1280., 752.]));
    }

    #[test]
    fn a_maximized_or_full_screen_window_keeps_to_its_display() {
        let whole = area(0., 0., 1280., 800.);
        // The window manager keeps a maximized window clear of the panel.
        let maximized = [other(whole, whole)];
        assert_eq!(
            placed(Some(whole), &maximized, false),
            (0, [0., 0., 1280., 800.])
        );
        // What it goes back to still fits after another scale.
        let scaled = area(0., 0., 1024., 640.);
        let scaled = [other(scaled, scaled)];
        assert_eq!(
            placed(Some(area(100., 100., 1100., 700.)), &scaled, false),
            (0, [0., 0., 1024., 640.])
        );
        // Linux saves a full-screen window as one that covers the display.
        let covered = placed(Some(whole), &[linux(whole)], false);
        assert_eq!(covered, (0, [0., 48., 1280., 752.]));
    }

    /// With a compositor, 20 points on each side of what is saved are shadow.
    #[test]
    fn a_shadow_does_not_make_a_window_too_large() {
        for (screen, seen) in [
            // From the panel to the bottom, and from side to side.
            (area(0., 0., 1920., 1080.), area(0., 27., 1200., 1053.)),
            (area(0., 0., 1920., 1080.), area(0., 27., 1920., 1053.)),
            (area(0., 0., 1280., 800.), area(0., 27., 1280., 773.)),
            (area(0., 0., 1280., 800.), area(480., 320., 800., 480.)),
        ] {
            let saved = area(
                f32::from(seen.left()) - 20.,
                f32::from(seen.top()) - 20.,
                f32::from(seen.size.width) + 40.,
                f32::from(seen.size.height) + 40.,
            );
            let sides = [
                saved.left(),
                saved.top(),
                saved.size.width,
                saved.size.height,
            ];
            let expected = (0, sides.map(f32::from));
            assert_eq!(placed(Some(saved), &[linux(screen)], false), expected);
        }
        // One that is too large for another reason still is.
        let saved = area(-20., 7., 1320., 813.);
        let screen = linux(area(0., 0., 1024., 640.));
        let expected = (0, [0., 48., 1024., 592.]);
        assert_eq!(placed(Some(saved), &[screen], false), expected);
    }

    /// GPUI names no first display on Wayland, and the sizes it gives are wrong.
    #[gpui_kit::test]
    fn the_compositor_sees_to_the_size_on_wayland(cx: &mut gpui_kit::TestAppContext) {
        let min = size(px(super::MIN_WIDTH), px(super::MIN_HEIGHT));
        let left = crate::settings::WindowGeometry {
            width: 2400.,
            height: 1300.,
            ..Default::default()
        };
        let displays = cx.update(|cx| cx.displays());
        assert!(displays[0].bounds().size.width < px(2400.));
        for displays in [displays, Vec::new()] {
            let place = |left| super::workspace_place(left, min, displays.clone(), None);
            assert_eq!(place(Some(&left)), (None, area(0., 0., 2400., 1300.)));
            assert_eq!(place(None), (None, area(0., 0., 1280., 800.)));
        }
    }

    #[test]
    fn a_window_partly_off_the_screen_stays_there_on_a_mac() {
        let rooms = [other(area(0., 0., 1440., 900.), area(0., 25., 1440., 805.))];
        for (left, expected) in [
            (area(900., 500., 1000., 700.), [900., 500., 1000., 700.]),
            (area(-300., 200., 1000., 700.), [-300., 200., 1000., 700.]),
            (area(1300., 805., 1000., 700.), [1300., 805., 1000., 700.]),
            // Behind the Dock.
            (area(1300., 860., 1000., 700.), [220., 78., 1000., 700.]),
            (area(170., 840., 1100., 560.), [170., 148., 1100., 560.]),
            // From a display that is gone: too little to take hold of.
            (area(1400., 300., 1100., 800.), [170., 28., 1100., 800.]),
            (area(1430., 880., 1000., 500.), [220., 178., 1000., 500.]),
            (area(-950., 300., 1000., 500.), [220., 178., 1000., 500.]),
            (area(200., 890., 1000., 500.), [220., 178., 1000., 500.]),
            // One from a larger display does not fit however it stands.
            (area(200., 100., 1900., 1000.), [0., 25., 1440., 805.]),
        ] {
            assert_eq!(placed(Some(left), &rooms, true), (0, expected));
        }
        // A Dock at the side, and a taller menu bar than the window was under.
        let rooms = [other(
            area(0., 0., 1512., 982.),
            area(70., 38., 1442., 944.),
        )];
        for (left, expected) in [
            (area(-900., 300., 1000., 500.), [291., 260., 1000., 500.]),
            (area(-830., 300., 1000., 500.), [-830., 300., 1000., 500.]),
            (area(200., 25., 1000., 700.), [200., 25., 1000., 700.]),
        ] {
            assert_eq!(placed(Some(left), &rooms, true), (0, expected));
        }
    }

    #[gpui_kit::test]
    fn a_window_on_linux_has_an_icon_an_x11_request_holds(cx: &mut gpui_kit::TestAppContext) {
        let icon = super::window_icon().unwrap();
        assert_eq!(icon.dimensions(), (128, 128));
        assert_eq!(icon.get_pixel(64, 64).0[3], 255);
        let bounds = gpui_kit::WindowBounds::Windowed(area(0., 0., 900., 640.));
        let options = cx.update(|cx| super::window_options(bounds, size(px(720.), px(480.)), cx));
        let linux = cfg!(any(target_os = "linux", target_os = "freebsd"));
        assert_eq!(options.icon.is_some(), linux);
    }
}
