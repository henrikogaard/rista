//! Rísta — a local-first Markdown editor carved in Rust + GPUI.
//!
//! Nordic restraint: quiet surfaces, honest files, no chrome you didn't ask for.

#[cfg(target_os = "macos")]
mod about;

mod accessibility;
mod actions;
mod agent;
mod app;
mod attachments;
mod bases;
pub use bases::{base_diagnostics, dataview_diagnostic};
mod bookmarks;
mod canvas;
mod canvas_history;
mod canvas_lod;
mod canvas_view;
mod cli;
#[cfg(target_os = "macos")]
mod cli_install;
mod cli_ipc;
mod collection_import;
mod completion_menu;
mod daily_carryover;
mod date_field;
mod date_phrase;
mod decorations;
mod dialogs;
mod document;
mod editor_layout;
mod emoji;
mod explorer;
mod export;
mod extensions;
mod external_file;
mod file_dialog;
mod file_preview;
mod folder;
mod graph;
mod graph_layout;
#[cfg(test)]
mod headless;
mod history;
mod hotkeys;
mod http;
mod image_resize;
mod inbox;
mod line_ends;
mod link_health;
mod live_editor;
mod markdown_tree;
mod math;
mod media;
mod menus;
mod mermaid;
mod native_path;
mod note_composer;
mod note_icons;
mod pairs;
mod panel_layout;
mod pdf;
mod pdf_backend;
mod preview;
mod properties;
mod prose;
mod publish;
mod query_embed;
mod schedule_tasks;
mod scoped_preferences;
mod search;
pub mod search_query;
pub mod search_service;
mod sentence_focus;
mod settings;
mod settings_panel;
mod site;
mod slash;
mod spellcheck;
mod style_snippets;
mod table_edit;
mod task_plan;
mod templater;
mod terminal;
mod terminal_session;
mod theme;
mod toolbar_layout;
mod typography;
mod updater;
mod vault;
mod vault_check;
mod vault_move;
mod vault_settings_import;
mod vim;
mod web_clip;
mod windows;
mod workspace_design;
mod workspace_presets;
mod writing;

use crate::actions::*;
use gpui_kit::component::input;
use gpui_kit::*;

fn install_style_snippet_runtime(cx: &mut App) {
    let directory = style_snippets::snippets_dir();
    // Every test starts the app, and what watches the folder stays for as long
    // as the process. Linux allows fewer than a run needs, so a test reads the
    // folder once, before its first window.
    if cfg!(test) {
        let _ = std::fs::create_dir_all(&directory);
        let snapshot = style_snippets::scan(&directory);
        cx.set_global(style_snippets::StyleSnippetCatalog::new(snapshot));
        return;
    }
    let parent = directory.parent().unwrap_or(&directory).to_path_buf();
    let (tx, rx) = smol::channel::bounded::<style_snippets::ReloadRequest>(1);
    let queue = style_snippets::StyleSnippetReloadQueue::new(tx);
    cx.set_global(style_snippets::StyleSnippetCatalog::new(
        style_snippets::Catalog::default(),
    ));
    cx.set_global(queue.clone());
    queue.request_startup();

    cx.spawn(async move |cx| {
        let setup_directory = directory.clone();
        let setup_parent = parent.clone();
        let setup_queue = queue.clone();
        let (watcher, _) = smol::unblock(move || {
            use notify::Watcher;

            let directory_ready = std::fs::create_dir_all(&setup_directory).is_ok();
            let observed_directory = setup_directory.clone();
            let watcher =
                notify::recommended_watcher(move |event: Result<notify::Event, notify::Error>| {
                    match event {
                        Ok(event) if event.kind.is_access() => {}
                        Ok(event) => {
                            let replaced =
                                event.paths.iter().any(|path| path == &observed_directory);
                            if event.paths.iter().any(|path| {
                                path == &observed_directory || path.starts_with(&observed_directory)
                            }) {
                                setup_queue.request_filesystem(false, replaced);
                            }
                        }
                        Err(_) => setup_queue.request_filesystem(true, false),
                    }
                });
            let Ok(mut watcher) = watcher else {
                return (None, true);
            };
            let parent_watched = watcher
                .watch(&setup_parent, notify::RecursiveMode::NonRecursive)
                .is_ok();
            let directory_watched = directory_ready
                && watcher
                    .watch(&setup_directory, notify::RecursiveMode::NonRecursive)
                    .is_ok();
            (
                Some(style_snippets::StyleSnippetWatcher::new(
                    watcher,
                    parent_watched,
                    directory_watched,
                )),
                !parent_watched || !directory_watched,
            )
        })
        .await;

        while let Ok(request) = rx.recv().await {
            if request == style_snippets::ReloadRequest::Filesystem {
                smol::Timer::after(std::time::Duration::from_millis(250)).await;
            }
            while rx.try_recv().is_ok() {}

            let scan_directory = directory.clone();
            let snapshot = smol::unblock(move || {
                let _ = std::fs::create_dir_all(&scan_directory);
                style_snippets::scan(&scan_directory)
            })
            .await;
            let replaced = queue.take_directory_replaced();
            let watcher_error = queue.take_watcher_error();
            let directory_watched = watcher
                .as_ref()
                .is_some_and(|watcher| watcher.watch_directory(&directory, replaced));
            let watcher_warning = watcher
                .as_ref()
                .is_none_or(|watcher| !watcher.parent_watched())
                || !directory_watched
                || watcher_error
                || queue.watcher_error_pending();
            cx.update(|cx| {
                let current = cx.try_global::<style_snippets::StyleSnippetCatalog>();
                let changed = current.is_none_or(|current| {
                    current.snapshot.as_ref() != &snapshot
                        || current.watcher_warning != watcher_warning
                });
                if changed {
                    let catalog = style_snippets::StyleSnippetCatalog::new(snapshot);
                    cx.set_global(if watcher_warning {
                        catalog.with_watcher_warning()
                    } else {
                        catalog
                    });
                }
            });
        }
    })
    .detach();
}

struct MenuSubscription {
    _subscription: Subscription,
}

impl Global for MenuSubscription {}

/// Under the performance probe, says how long the process had run when a
/// phase of the start ended. The first call starts the clock.
#[cfg(feature = "perf-probe")]
pub(crate) fn startup_phase(name: &str) {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let start = *START.get_or_init(std::time::Instant::now);
    if std::env::var_os("RISTA_PERF_NOTES").is_some() {
        println!(
            "PERF startup_{name} {:.3}",
            start.elapsed().as_secs_f64() * 1000.
        );
    }
}

/// Explorer opens a console window for a console program. Let go of it when no
/// shell shares it. A shell still waits for the command and gets its output,
/// exit code and pipes.
#[cfg(windows)]
fn release_own_console() -> bool {
    use std::io::IsTerminal;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleProcessList(ids: *mut u32, count: u32) -> u32;
        fn FreeConsole() -> i32;
        fn SetStdHandle(id: u32, handle: *mut std::ffi::c_void) -> i32;
    }
    // Standard input, output and error. A redirected stream keeps its handle.
    let streams = [
        (-10_i32 as u32, std::io::stdin().is_terminal()),
        (-11_i32 as u32, std::io::stdout().is_terminal()),
        (-12_i32 as u32, std::io::stderr().is_terminal()),
    ];
    let mut ids = [0; 2];
    // One is this process alone. Zero means there is no console.
    if unsafe { GetConsoleProcessList(ids.as_mut_ptr(), 2) } != 1 || unsafe { FreeConsole() } == 0 {
        return false;
    }
    for (id, console) in streams {
        if console {
            // Writes to a null handle do nothing. A stale one could come to
            // name another file.
            unsafe { SetStdHandle(id, std::ptr::null_mut()) };
        }
    }
    true
}

/// Say why the app stops when Explorer started it and nobody can read stderr.
#[cfg(windows)]
fn show_startup_error(message: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(
            owner: *mut std::ffi::c_void,
            text: *const u16,
            title: *const u16,
            kind: u32,
        ) -> i32;
    }
    const MB_ICONINFORMATION: u32 = 0x40;
    const MB_SETFOREGROUND: u32 = 0x1_0000;
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
    let (text, title) = (wide(message), wide("Rísta"));
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_ICONINFORMATION | MB_SETFOREGROUND,
        );
    }
}

/// What every window needs before the first one opens. Tests start here too.
fn install(cx: &mut App) {
    theme::register_window_theme(cx);
    gpui_kit::init(cx);
    pairs::install(cx);
    pdf::init(cx);
    theme::install_themes(cx);
    #[cfg(feature = "perf-probe")]
    startup_phase("kit");

    let settings = settings::Settings::load();
    install_style_snippet_runtime(cx);
    windows::install(settings.clone(), cx);
    windows::observe_window_closed(cx);
    windows::save_at_exit(cx);
    // Menus and key equivalents belong to the active window. Rebuild only
    // when switching between layouts with different availability or language.
    let mut previous = (
        settings.language,
        settings.toolbar_layout.show_developer_tools,
    );
    let subscription = cx.observe_global::<windows::WindowManager>(move |cx| {
        let settings = &cx.global::<windows::WindowManager>().settings;
        let current = (
            settings.language,
            settings.toolbar_layout.show_developer_tools,
        );
        if current != previous {
            previous = current;
            hotkeys::refresh(cx);
        }
    });
    cx.set_global(MenuSubscription {
        _subscription: subscription,
    });
    theme::apply(&settings, cx);
    apply_ui_settings(&settings, cx);

    hotkeys::initialize(cx, internal_keymap());
}

fn main() {
    #[cfg(feature = "perf-probe")]
    startup_phase("main");
    let mut args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let json = args.first().is_some_and(|arg| arg == "--json");
    let startup = if json {
        args.remove(0);
        cli::parse_argv(args).and_then(|startup| {
            if matches!(startup, cli::Startup::Headless(_)) {
                Ok(startup)
            } else {
                Err(cli::CliError::new(
                    "Use --json with a headless command. Run 'rista --help'.",
                    "Bruk --json med en kommando uten vindu. Kjør «rista --help».",
                ))
            }
        })
    } else if args == ["--desktop-capture"] {
        cli::desktop::read_request(&mut std::io::stdin().lock())
    } else {
        cli::parse_argv(args)
    };
    let startup = match startup {
        Ok(startup) => startup,
        Err(error) => {
            let settings = settings::Settings::load();
            error.report(cli::settings_language(&settings), json, 2);
        }
    };
    #[cfg(windows)]
    let no_console;
    let startup = match startup {
        cli::Startup::Help => {
            let settings = settings::Settings::load();
            println!("{}", cli::help(cli::settings_language(&settings)));
            return;
        }
        cli::Startup::Version => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            return;
        }
        cli::Startup::Headless(mut request) => {
            let settings = settings::Settings::load();
            let result = if cli::is_read_only(&request.command) {
                cli::run_read_only(&request.command, json)
            } else {
                cli::execute_write_coordinated(
                    &mut request,
                    &settings,
                    chrono::Local::now().naive_local(),
                    &mut std::io::stdin().lock(),
                )
                .and_then(|paths| cli::format_paths(paths, json))
            };
            let lines = result
                .unwrap_or_else(|error| error.report(cli::settings_language(&settings), json, 1));
            for line in lines {
                println!("{line}");
            }
            return;
        }
        cli::Startup::Gui(requests) => {
            #[cfg(windows)]
            {
                no_console = release_own_console();
            }
            if let Err(error) = cli::validate_gui_startup(&requests) {
                let settings = settings::Settings::load();
                eprintln!("{}", error.message(cli::settings_language(&settings)));
                std::process::exit(2);
            }
            requests
        }
    };
    // Hold the profile through the event loop. Until Windows has forwarding,
    // a second process cannot safely update the session or an open buffer.
    #[cfg(windows)]
    let _profile_lock = cli_ipc::lock_profile(&settings::config_path()).unwrap_or_else(|error| {
        let settings = settings::Settings::load();
        let message = error.message(cli::settings_language(&settings));
        eprintln!("{message}");
        if no_console {
            show_startup_error(message);
        }
        std::process::exit(1);
    });
    #[cfg(unix)]
    let (ipc_paths, ipc_lock, ipc_listener) = {
        let (paths, attempt) = match cli_ipc::try_lock(&settings::config_path()) {
            Ok(result) => result,
            Err(error) => {
                let settings = settings::Settings::load();
                eprintln!("{}", error.message(cli::settings_language(&settings)));
                std::process::exit(1);
            }
        };
        match attempt {
            cli_ipc::LockAttempt::Acquired(lock) => {
                let listener = match cli_ipc::bind_locked(&paths, &lock) {
                    Ok(listener) => listener,
                    Err(error) => {
                        let settings = settings::Settings::load();
                        eprintln!("{}", error.message(cli::settings_language(&settings)));
                        std::process::exit(1);
                    }
                };
                (paths, lock, listener)
            }
            cli_ipc::LockAttempt::Busy => {
                let requests = if startup.is_empty() {
                    vec![cli::CliRequest {
                        command: cli::Command::OpenPaths { paths: Vec::new() },
                        origin: cli::RequestOrigin::Legacy,
                    }]
                } else {
                    startup.clone()
                };
                for request in requests {
                    let request = cli::normalize_request_paths(&request);
                    let response = cli_ipc::forward(&paths, &request)
                        .unwrap_or_else(cli::CliResponse::failure);
                    if let Err(error) = response.result {
                        let settings = settings::Settings::load();
                        eprintln!("{}", error.message(cli::settings_language(&settings)));
                        std::process::exit(1);
                    }
                }
                return;
            }
        }
    };
    let (open_url_tx, open_url_rx) = smol::channel::unbounded::<Vec<String>>();
    #[cfg(unix)]
    let (ipc_tx, ipc_rx) = smol::channel::unbounded::<cli_ipc::PendingRequest>();
    #[cfg(unix)]
    let ipc_running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    #[cfg(unix)]
    let ipc_server_running = ipc_running.clone();
    #[cfg(unix)]
    let ipc_thread = std::thread::spawn(move || {
        cli_ipc::serve(ipc_listener, ipc_tx, ipc_server_running);
    });
    #[cfg(target_os = "macos")]
    accessibility::forward_focus();
    let app = typography::spacing::application()
        // AllAssets embeds the full lucide set — the default `Assets` bundle
        // only covers ~100 icons, which silently blanked several IconName
        // variants we use (Table, SquareKanban, ListTodo, FileClock…).
        .with_assets(gpui_kit::assets::AllAssets)
        .with_http_client(http::client());
    app.on_open_urls(move |urls| {
        let _ = open_url_tx.try_send(urls);
    });
    app.on_reopen(|cx| {
        windows::in_turn(cx, async |cx| windows::open_paths(Vec::new(), cx).await).detach();
    });
    #[cfg(any(target_os = "linux", windows))]
    let failed = std::rc::Rc::new(std::cell::Cell::new(false));
    #[cfg(any(target_os = "linux", windows))]
    let startup_failed = failed.clone();
    #[cfg(feature = "perf-probe")]
    startup_phase("app");
    app.run(move |cx| {
        #[cfg(feature = "perf-probe")]
        startup_phase("loop");
        install(cx);
        #[cfg(feature = "perf-probe")]
        startup_phase("settings");
        #[cfg(target_os = "macos")]
        cx.on_action(|_: &About, _cx| {
            about::show();
        });
        #[cfg(target_os = "macos")]
        cx.on_action(|_: &DesktopCapture, cx| {
            if !cli::desktop::launch_helper() {
                windows::in_turn(cx, async |cx| {
                    windows::show_cli_error(
                        &cli::CliError::new(
                            "Open Desktop Capture from the packaged app, or use Quick Capture.",
                            "Åpne skrivebordsnotat fra apppakken, eller bruk hurtignotat.",
                        ),
                        cx,
                    )
                    .await
                })
                .detach();
            }
        });
        // Global actions still hold the dispatching window. Release that borrow
        // before visiting every workspace through its window handle.
        cx.on_action(|_: &Quit, cx| {
            windows::in_turn(cx, async |cx| cx.update(windows::quit)).detach();
        });
        cx.on_action(|_: &NewWindow, cx| {
            windows::open_new_window(Vec::new(), cx).detach();
        });
        cx.on_action(|_: &OpenInNewWindow, cx| {
            cx.defer(windows::open_active_document_in_new_window);
        });
        cx.on_action(|_: &MoveToNewWindow, cx| {
            cx.defer(windows::move_active_document_to_new_window);
        });
        cx.on_action(|action: &OpenPathInNewWindow, cx| {
            let path = std::path::PathBuf::from(&action.path);
            windows::open_new_window(vec![path], cx).detach();
        });
        cx.activate(true);

        cx.spawn(async move |cx| {
            answer_cli_requests(startup, cx).await;
            #[cfg(feature = "perf-probe")]
            startup_phase("window");
            #[cfg(any(target_os = "linux", windows))]
            if cx.update(|cx| cx.global::<windows::WindowManager>().records.is_empty()) {
                startup_failed.set(true);
                #[cfg(target_os = "linux")]
                eprintln!("Check your graphical session and Vulkan driver (vulkaninfo --summary).");
                cx.update(|cx| cx.quit());
                return;
            }
            #[cfg(unix)]
            cx.spawn(async move |cx| {
                while let Ok((request, reply)) = ipc_rx.recv().await {
                    let response = answer_cli_requests(vec![request], cx).await;
                    let _ = reply.send(response);
                }
            })
            .detach();
            // A note that Rísta was started with is waiting already.
            while let Ok(urls) = open_url_rx.try_recv() {
                answer_urls(urls, cx).await;
            }
            // Sparkle asks its question once, in front of the windows there
            // are then. Those that open after it would cover it.
            updater::start();
            while let Ok(urls) = open_url_rx.recv().await {
                answer_urls(urls, cx).await;
            }
        })
        .detach();
    });
    #[cfg(unix)]
    {
        ipc_running.store(false, std::sync::atomic::Ordering::Release);
        let _ = ipc_thread.join();
        let _ = cli_ipc::remove_owned_socket(&ipc_paths);
        drop(ipc_lock);
    }
    #[cfg(any(target_os = "linux", windows))]
    if failed.get() {
        std::process::exit(1);
    }
}

/// Open the files and do what the links ask for that macOS hands over.
async fn answer_urls(urls: Vec<String>, cx: &mut AsyncApp) {
    for url in urls {
        let request = if url::Url::parse(&url)
            .ok()
            .filter(|url| url.scheme() == "file")
            .is_some()
        {
            cli::parse_file_url(&url).map(|path| cli::CliRequest {
                command: cli::Command::OpenPaths { paths: vec![path] },
                origin: cli::RequestOrigin::Legacy,
            })
        } else {
            cli::parse_url(&url)
        };
        match request {
            Ok(request) => {
                answer_cli_requests(vec![request], cx).await;
            }
            Err(error) => {
                cx.update(|cx| {
                    windows::in_turn(cx, async move |cx| {
                        windows::show_cli_error(&error, cx).await
                    })
                })
                .await;
            }
        }
    }
}

/// Do what was asked for on the command line or by a link, when no other
/// windows are opening.
async fn answer_cli_requests(
    requests: Vec<cli::CliRequest>,
    cx: &mut AsyncApp,
) -> cli::CliResponse {
    cx.update(|cx| {
        windows::in_turn(cx, async move |cx| {
            dispatch_cli_requests(requests, cx).await
        })
    })
    .await
}

async fn dispatch_cli_requests(
    requests: Vec<cli::CliRequest>,
    cx: &mut AsyncApp,
) -> cli::CliResponse {
    let mut output = Vec::new();
    if requests.is_empty() {
        windows::open_paths(Vec::new(), cx).await;
        return cli::CliResponse::success(Vec::new());
    }
    for request in requests {
        let result: Result<Vec<String>, cli::CliError> = async {
            match &request.command {
                cli::Command::Open { vault, note } => {
                    if note.is_none() && request.origin == cli::RequestOrigin::Terminal {
                        // A folder is opened instead of the saved windows.
                        cx.update(|cx| {
                            cx.global_mut::<windows::WindowManager>().starting = false;
                        });
                    }
                    windows::open_cli_vault(vault, note.as_deref(), cx).await?;
                    Ok(Vec::new())
                }
                cli::Command::OpenPaths { paths } => {
                    windows::open_paths_checked(paths.clone(), cx).await?;
                    Ok(Vec::new())
                }
                cli::Command::Search { vault, query } => {
                    windows::open_cli_search(vault, query, cx).await?;
                    Ok(Vec::new())
                }
                cli::Command::Query { vault, .. } | cli::Command::Tasks { vault, .. } => {
                    let lines = cli::run_read_only(&request.command, false)?;
                    let language = cx.update(interface_language);
                    let title = if matches!(request.command, cli::Command::Tasks { .. }) {
                        language.text("Open tasks", "Åpne oppgaver")
                    } else {
                        language.text("Matching notes", "Notattreff")
                    };
                    windows::show_cli_results(
                        Some(vault),
                        format!("{title} ({})", lines.len()),
                        lines,
                        cx,
                    )
                    .await?;
                    Ok(Vec::new())
                }
                cli::Command::Links { vault, .. } | cli::Command::Backlinks { vault, .. } => {
                    let lines = cli::run_read_only(&request.command, false)?;
                    let language = cx.update(interface_language);
                    let count = lines.len();
                    let title = match (&request.command, language) {
                        (cli::Command::Links { .. }, settings::Language::English) => {
                            format!("Local links ({count})")
                        }
                        (cli::Command::Links { .. }, settings::Language::Norwegian) => {
                            format!("Lokale lenker ({count})")
                        }
                        (_, settings::Language::English) => format!("Backlinks ({count})"),
                        (_, settings::Language::Norwegian) => {
                            format!("Tilbakekoblinger ({count})")
                        }
                    };
                    windows::show_cli_results(vault.as_deref(), title, lines.clone(), cx).await?;
                    Ok(lines)
                }
                cli::Command::DesktopCapture(_) => {
                    cx.update(|cx| windows::execute_cli_write(request.clone(), cx))
                }
                cli::Command::New { .. }
                | cli::Command::Edit(_)
                | cli::Command::Daily { .. }
                | cli::Command::Append { .. }
                | cli::Command::Inbox { .. } => {
                    if request.origin == cli::RequestOrigin::Url {
                        windows::confirm_cli_write(request.clone(), cx).await?;
                        Ok(Vec::new())
                    } else {
                        cx.update(|cx| windows::execute_cli_write(request.clone(), cx))
                    }
                }
            }
        }
        .await;
        match result {
            Ok(lines) => output.extend(lines),
            Err(error) => {
                if !matches!(request.command, cli::Command::DesktopCapture(_)) {
                    windows::show_cli_error(&error, cx).await;
                }
                return cli::CliResponse::failure(error);
            }
        }
    }
    cli::CliResponse::success(output)
}

fn interface_language(cx: &mut App) -> settings::Language {
    cx.global::<windows::WindowManager>().settings.language
}

/// The interface and Source font family are global. Note sizes resolve per document.
fn apply_ui_settings(settings: &settings::Settings, cx: &mut App) {
    typography::apply(settings, cx);
}

pub(crate) fn internal_keymap() -> Vec<KeyBinding> {
    let undo_key = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    let redo_key = if cfg!(target_os = "macos") {
        "cmd-shift-z"
    } else {
        "ctrl-y"
    };
    let mut bindings = vec![
        KeyBinding::new("f6", FocusFiles, Some("Rista")),
        KeyBinding::new("enter", OpenTreeEntry, Some("Tree")),
        KeyBinding::new("f2", RenameTreeEntry, Some("Tree")),
        KeyBinding::new("escape", FocusEditor, Some("Tree")),
        // Tab would reach a button, and the next space press it.
        KeyBinding::new("tab", NoAction {}, Some("RistaResting")),
        KeyBinding::new("shift-tab", NoAction {}, Some("RistaResting")),
        KeyBinding::new("escape", FocusEditor, Some("RistaResting")),
        KeyBinding::new(
            "escape",
            gpui_kit::base::actions::Cancel,
            Some("RistaSettings"),
        ),
        KeyBinding::new(undo_key, input::Undo, Some("RistaPreview")),
        KeyBinding::new(redo_key, input::Redo, Some("RistaPreview")),
        KeyBinding::new(undo_key, input::Undo, Some("RistaLivePreview")),
        KeyBinding::new(redo_key, input::Redo, Some("RistaLivePreview")),
        KeyBinding::new(undo_key, input::Undo, Some("RistaLiveBlock")),
        KeyBinding::new(redo_key, input::Redo, Some("RistaLiveBlock")),
        KeyBinding::new(undo_key, input::Undo, Some("Rista")),
        KeyBinding::new(redo_key, input::Redo, Some("Rista")),
        // "RistaEditor" scopes these to the document editor, so that
        // search/dialog inputs still type the plain characters.
        KeyBinding::new("(", PairInsert { pair: "()" }, Some("RistaEditor")),
        KeyBinding::new("[", PairInsert { pair: "[]" }, Some("RistaEditor")),
        KeyBinding::new("{", PairInsert { pair: "{}" }, Some("RistaEditor")),
        KeyBinding::new("\"", PairInsert { pair: "\"\"" }, Some("RistaEditor")),
        KeyBinding::new("'", PairInsert { pair: "''" }, Some("RistaEditor")),
        KeyBinding::new("`", PairInsert { pair: "``" }, Some("RistaEditor")),
        KeyBinding::new("~", PairInsert { pair: "~~" }, Some("RistaEditor")),
        KeyBinding::new("=", PairInsert { pair: "==" }, Some("RistaEditor")),
        KeyBinding::new("%", PairInsert { pair: "%%" }, Some("RistaEditor")),
        KeyBinding::new("$", PairInsert { pair: "$$" }, Some("RistaEditor")),
        KeyBinding::new(")", PairInsert { pair: "()" }, Some("RistaEditor")),
        KeyBinding::new("]", PairInsert { pair: "[]" }, Some("RistaEditor")),
        KeyBinding::new("}", PairInsert { pair: "{}" }, Some("RistaEditor")),
    ];
    if !cfg!(target_os = "macos") {
        for ctx in [
            "RistaPreview",
            "RistaLivePreview",
            "RistaLiveBlock",
            "Rista",
        ] {
            bindings.push(KeyBinding::new("ctrl-shift-z", input::Redo, Some(ctx)));
        }
    }
    bindings
}

fn menus(language: settings::Language, developer_tools: bool) -> Vec<Menu> {
    let mut app_items = vec![
        MenuItem::separator(),
        MenuItem::Action {
            name: language.text("About Rísta", "Om Rísta").into(),
            action: Box::new(About),
            os_action: None,
            checked: false,
            disabled: false,
        },
    ];
    // Only builds that link Sparkle can actually check.
    if crate::updater::AVAILABLE {
        app_items.push(MenuItem::Action {
            name: language
                .text("Check for Updates…", "Se etter oppdateringer…")
                .into(),
            action: Box::new(CheckForUpdates),
            os_action: None,
            checked: false,
            disabled: false,
        });
    }
    #[cfg(target_os = "macos")]
    app_items.push(MenuItem::action(
        language.text("Settings…", "Innstillinger…"),
        OpenSettings,
    ));
    app_items.push(MenuItem::separator());
    #[cfg(target_os = "macos")]
    app_items.push(MenuItem::Action {
        name: language
            .text("Desktop Capture…", "Skrivebordsnotat…")
            .into(),
        action: Box::new(DesktopCapture),
        os_action: None,
        checked: false,
        disabled: false,
    });
    #[cfg(target_os = "macos")]
    app_items.push(MenuItem::Action {
        name: language
            .text(
                "Install Command-Line Tool",
                "Installer kommandolinjeverktøy",
            )
            .into(),
        action: Box::new(InstallCli),
        os_action: None,
        checked: false,
        disabled: false,
    });
    app_items.extend([
        MenuItem::os_submenu(
            language.text("Services", "Tjenester"),
            SystemMenuType::Services,
        ),
        MenuItem::separator(),
        MenuItem::Action {
            name: language.text("Quit Rísta", "Avslutt Rísta").into(),
            action: Box::new(Quit),
            os_action: None,
            checked: false,
            disabled: false,
        },
    ]);
    // The four titles stay English in every language. GPUI finds the Window
    // menu by that name, and the bundle is English, so AppKit knows Edit and
    // View by theirs when it adds Emoji & Symbols and Enter Full Screen.
    let mut menus = vec![
        Menu::new("Rísta").items(app_items),
        Menu::new("File").items([
            MenuItem::Action {
                name: language.text("New Window", "Nytt vindu").into(),
                action: Box::new(NewWindow),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language
                    .text("Open in New Window", "Åpne i nytt vindu")
                    .into(),
                action: Box::new(OpenInNewWindow),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language
                    .text("Move to New Window", "Flytt til nytt vindu")
                    .into(),
                action: Box::new(MoveToNewWindow),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::separator(),
            MenuItem::Action {
                name: language.text("New File", "Ny fil").into(),
                action: Box::new(NewFile),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("New Canvas", "Nytt canvas").into(),
                action: Box::new(NewCanvas),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("New Folder", "Ny mappe").into(),
                action: Box::new(NewFolder),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::separator(),
            MenuItem::Action {
                name: language.text("Open File…", "Åpne fil…").into(),
                action: Box::new(OpenFile),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Open Folder…", "Åpne mappe…").into(),
                action: Box::new(OpenFolder),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Open Daily Note", "Åpne dagsnotat").into(),
                action: Box::new(OpenDailyNote),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Close Folder", "Lukk mappe").into(),
                action: Box::new(CloseFolder),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::separator(),
            MenuItem::Action {
                name: language.text("Save", "Lagre").into(),
                action: Box::new(SaveFile),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Save As…", "Lagre som…").into(),
                action: Box::new(SaveFileAs),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::separator(),
            MenuItem::action(
                language.text("Export as PDF…", "Eksporter som PDF…"),
                RunPaletteCommand {
                    id: "export_pdf".into(),
                },
            ),
            MenuItem::action(
                language.text("Export as HTML…", "Eksporter som HTML…"),
                RunPaletteCommand {
                    id: "export_html".into(),
                },
            ),
            MenuItem::action(
                language.text("Export as DOCX…", "Eksporter som DOCX…"),
                RunPaletteCommand {
                    id: "export_docx".into(),
                },
            ),
            MenuItem::separator(),
            MenuItem::Action {
                name: language.text("Close Tab", "Lukk fane").into(),
                action: Box::new(CloseTab),
                os_action: None,
                checked: false,
                disabled: false,
            },
        ]),
        Menu::new("Edit").items([
            MenuItem::Action {
                name: language.text("Undo", "Angre").into(),
                action: Box::new(input::Undo),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Redo", "Gjør om").into(),
                action: Box::new(input::Redo),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::separator(),
            MenuItem::Action {
                name: language.text("Cut", "Klipp ut").into(),
                action: Box::new(input::Cut),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Copy", "Kopier").into(),
                action: Box::new(input::Copy),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Paste", "Lim inn").into(),
                action: Box::new(input::Paste),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Delete", "Slett").into(),
                action: Box::new(CanvasDelete),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Select All", "Merk alt").into(),
                action: Box::new(input::SelectAll),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::separator(),
            MenuItem::action(
                language.text("Prose Assistance…", "Skrivehjelp…"),
                ProseAssistance,
            ),
            MenuItem::Action {
                name: language.text("Find in Note…", "Finn i notat…").into(),
                action: Box::new(input::Search),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language
                    .text("Search Vault Contents…", "Søk i hvelvets innhold…")
                    .into(),
                action: Box::new(OpenProjectSearch),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::separator(),
            MenuItem::Action {
                name: language.text("Duplicate Line", "Dupliser linjen").into(),
                action: Box::new(DuplicateBlock),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Toggle Comment", "Kommentar av/på").into(),
                action: Box::new(ToggleComment),
                os_action: None,
                checked: false,
                disabled: false,
            },
        ]),
        Menu::new("View").items([
            MenuItem::Action {
                name: language
                    .text("Live Preview", "Direkteforhåndsvisning")
                    .into(),
                action: Box::new(ViewLive),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Source", "Kilde").into(),
                action: Box::new(ViewSource),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Split", "Delt").into(),
                action: Box::new(ViewSplit),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Preview", "Forhåndsvisning").into(),
                action: Box::new(ViewPreview),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language
                    .text("Toggle Edit/Preview", "Veksle redigering/forhåndsvisning")
                    .into(),
                action: Box::new(ToggleEditPreview),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::separator(),
            MenuItem::Action {
                name: language.text("Graph View", "Grafvisning").into(),
                action: Box::new(OpenGraph),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Local Graph", "Lokal graf").into(),
                action: Box::new(OpenLocalGraph),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language
                    .text("Toggle Local Graph Panel", "Vis/skjul lokalt grafpanel")
                    .into(),
                action: Box::new(ToggleLocalGraphPanel),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language
                    .text("Toggle Agent Panel", "Vis/skjul agentpanel")
                    .into(),
                action: Box::new(ToggleAgentPanel),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::separator(),
            MenuItem::Action {
                name: language.text("Zoom In", "Zoom inn").into(),
                action: Box::new(ZoomIn),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Zoom Out", "Zoom ut").into(),
                action: Box::new(ZoomOut),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Reset Zoom", "Tilbakestill zoom").into(),
                action: Box::new(ZoomReset),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::separator(),
            MenuItem::Action {
                name: language.text("Navigate Back", "Gå tilbake").into(),
                action: Box::new(NavigateBack),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Navigate Forward", "Gå frem").into(),
                action: Box::new(NavigateForward),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::separator(),
            MenuItem::Action {
                name: language.text("Toggle Sidebar", "Veksle sidepanel").into(),
                action: Box::new(ToggleSidebar),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Toggle Theme", "Veksle tema").into(),
                action: Box::new(ToggleTheme),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Zen Mode", "Zen-modus").into(),
                action: Box::new(ToggleZen),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::action(
                language.text("Sentence Focus", "Setningsfokus"),
                ToggleSentenceFocus,
            ),
            MenuItem::action(
                language.text("Typewriter Mode", "Skrivemaskinmodus"),
                ToggleTypewriter,
            ),
            MenuItem::action(
                language.text("Writing Focus…", "Skrivefokus…"),
                WritingFocus,
            ),
            MenuItem::separator(),
            MenuItem::Action {
                name: language
                    .text(
                        "Quick Switcher · Files and Folders…",
                        "Hurtigåpning · Filer og mapper…",
                    )
                    .into(),
                action: Box::new(QuickOpen),
                os_action: None,
                checked: false,
                disabled: false,
            },
            MenuItem::Action {
                name: language.text("Command Palette…", "Kommandopalett…").into(),
                action: Box::new(OpenCommandPalette),
                os_action: None,
                checked: false,
                disabled: false,
            },
            #[cfg(not(target_os = "macos"))]
            MenuItem::action(language.text("Settings…", "Innstillinger…"), OpenSettings),
        ]),
        Menu::new("Window"),
    ];
    if !developer_tools {
        for menu in &mut menus {
            menu.items.retain(|item| {
                !matches!(item, MenuItem::Action { action, .. }
                if hotkeys::developer_action(action.as_ref()))
            });
        }
    }
    menus
}
