//! Settings in a window of their own, beside a real workspace.
use super::fields::Field;
use super::{Category, Setting, SettingsView, Target};
use crate::actions::{CloseFolder, CloseTab, OpenSettings};
use crate::app::Workspace;
use crate::headless::{close, open_note, open_window, start};
use crate::settings::{Appearance, Settings, WindowSession};
use crate::vault::VaultEvent;
use crate::windows::{self, SettingsWindow, WindowManager, WindowRecord};
use crate::workspace_design::Density;
use gpui_kit::component::{ActiveTheme, WindowExt as _};
use gpui_kit::{
    px, size, AnyWindowHandle, AppContext, Bounds, Context, Entity, Focusable as _, Hsla, Pixels,
    TestAppContext, VisualTestContext, Window,
};
use std::path::{Path, PathBuf};

mod beside;
mod fit;
mod keyboard;
mod speech;

fn vault(name: &str) -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap().join(name);
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Note.md"), "One line.\n").unwrap();
    (folder, root)
}

struct Open {
    id: u64,
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
}

impl Open {
    fn new(root: &Path, cx: &mut TestAppContext) -> Self {
        let WindowRecord {
            id,
            window,
            workspace,
            ..
        } = open_note(root, "Note.md", cx);
        let workspace = workspace.upgrade().unwrap();
        let open = Self {
            id,
            window,
            workspace,
        };
        open.update(cx, |_, window, _| window.activate_window());
        open
    }

    fn update<R>(
        &self,
        cx: &mut TestAppContext,
        change: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        let result = cx
            .update_window(self.window, |_, window, cx| {
                self.workspace
                    .update(cx, |workspace, cx| change(workspace, window, cx))
            })
            .unwrap();
        cx.run_until_parked();
        result
    }

    /// Ask for Settings as a menu, a key or a button in the workspace does.
    fn settings(&self, target: Option<Target>, cx: &mut TestAppContext) -> Shown {
        self.update(cx, |ws, window, cx| ws.open_settings_at(target, window, cx));
        self.shown(cx).expect("Settings have a window")
    }

    fn shown(&self, cx: &TestAppContext) -> Option<Shown> {
        cx.read(|cx| {
            let manager = cx.global::<WindowManager>();
            manager.settings_window(self.id).cloned().map(Shown)
        })
    }

    fn saved(&self, cx: &TestAppContext) -> serde_json::Value {
        self.workspace
            .read_with(cx, |ws, _| serde_json::to_value(ws.settings()).unwrap())
    }

    fn active(&self, cx: &mut TestAppContext) -> bool {
        is_active(self.window, cx)
    }
}

struct Shown(SettingsWindow);

impl Shown {
    fn update<R>(
        &self,
        cx: &mut TestAppContext,
        change: impl FnOnce(&mut SettingsView, &mut Window, &mut Context<SettingsView>) -> R,
    ) -> R {
        let result = cx
            .update_window(self.0.window, |_, window, cx| {
                self.0
                    .view
                    .update(cx, |view, cx| change(view, window, cx))
                    .unwrap()
            })
            .unwrap();
        cx.run_until_parked();
        result
    }

    fn set(&self, cx: &mut TestAppContext, change: impl FnOnce(&mut Settings)) {
        self.update(cx, |view, window, cx| {
            view.update_setting(cx, change, window)
        });
    }

    /// Type in the folder for attachments and stay in the field.
    fn type_folder(&self, folder: &str, cx: &mut TestAppContext) {
        self.update(cx, |view, window, cx| {
            let files = Target::Category(Category::Files);
            if view.nav.page != Some(files) {
                view.navigate(Some(files), window, cx);
            }
        });
        self.update(cx, |view, window, cx| {
            view.attachments_input.update(cx, |input, cx| {
                input.set_value(folder.to_owned(), window, cx);
                input.focus(window, cx);
            });
        });
        self.update(cx, |view, window, cx| {
            let (field, typed) = view.typed(window, cx).unwrap();
            assert_eq!((field, typed.as_ref()), (Field::Attachments, folder));
        });
    }

    fn folder(&self, cx: &mut TestAppContext) -> String {
        self.update(cx, |view, _, cx| {
            view.attachments_input.read(cx).value().to_string()
        })
    }

    fn title(&self, cx: &TestAppContext) -> String {
        VisualTestContext::from_window(self.0.window, cx)
            .window_title()
            .unwrap()
    }

    fn bounds(&self, cx: &mut TestAppContext) -> Bounds<Pixels> {
        cx.update_window(self.0.window, |_, window, _| window.bounds())
            .unwrap()
    }

    fn searching(&self, cx: &mut TestAppContext) -> bool {
        self.update(cx, |view, window, cx| {
            view.active_search().focus_handle(cx).is_focused(window)
        })
    }
}

/// Let the frames pass that a page takes to mount.
fn frames(window: AnyWindowHandle, cx: &mut TestAppContext) {
    for _ in 0..5 {
        cx.update_window(window, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

fn is_active(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    cx.update_window(window, |_, window, _| window.is_window_active())
        .unwrap()
}

/// The attachment folder a vault keeps for itself, in the settings file.
fn own_folder(root: &Path) -> Option<String> {
    let kept = Settings::load().vault_preferences.remove(root)?;
    let folder = kept.values.get("attachments_dir")?;
    Some(folder.as_str().unwrap().to_owned())
}

fn file_settings() -> serde_json::Value {
    serde_json::to_value(Settings::load()).unwrap()
}

#[gpui_kit::test]
fn settings_have_one_window_per_workspace(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let first = open.settings(None, cx);
    assert_eq!(cx.windows().len(), 2);
    assert_ne!(first.0.window, open.window);
    assert_eq!(first.title(cx), "Settings – Work");
    assert!(is_active(first.0.window, cx));
    assert!(first.searching(cx));
    // The workspace fills most of the display, so its right side is covered.
    assert_eq!(first.bounds(cx).size, size(px(940.), px(700.)));
    assert_eq!(first.bounds(cx).right(), px(1920.));

    // Changes that can be cancelled and the scope belong to the visit, which
    // goes on while the window is open.
    first.set(cx, |s| s.density = Density::Spacious);
    first.update(cx, |view, window, cx| view.choose_scope(true, window, cx));
    open.update(cx, |_, window, _| window.activate_window());
    let again = open.settings(Some(Target::PANELS), cx);
    assert_eq!(again.0.window, first.0.window);
    assert_eq!(cx.windows().len(), 2);
    assert!(is_active(again.0.window, cx));
    again.update(cx, |view, _, _| {
        assert!(view.nav.page == Some(Target::PANELS));
        assert!(view.app_defaults);
        assert!(view.other_preview.active());
    });

    // Without a target the page stays and the search is ready.
    let again = open.settings(None, cx);
    assert!(again.update(cx, |view, _, _| view.nav.page == Some(Target::PANELS)));
    assert!(again.searching(cx));
}

#[gpui_kit::test]
fn settings_stay_where_they_were_put(cx: &mut TestAppContext) {
    let (_first, first) = vault("Work");
    let (_second, second) = vault("Home");
    start(&Settings::default(), cx);
    let work = Open::new(&first, cx);
    let shown = work.settings(None, cx);
    cx.simulate_window_resize(shown.0.window, size(px(760.), px(520.)));
    let placed = shown.bounds(cx);
    cx.dispatch_action(shown.0.window, CloseTab);
    assert!(work.shown(cx).is_none());
    let shown = work.settings(None, cx);
    assert_eq!(shown.bounds(cx), placed);

    // The other vault starts from there too, with both title bars in view.
    let home = Open::new(&second, cx);
    let beside = home.settings(None, cx);
    let offset = beside.bounds(cx).origin - placed.origin;
    assert_eq!((offset.x, offset.y), (px(28.), px(28.)));
}

#[gpui_kit::test]
fn two_workspaces_have_settings_of_their_own(cx: &mut TestAppContext) {
    let (_first, first) = vault("Work");
    let (_second, second) = vault("Home");
    start(&Settings::default(), cx);
    let (work, home) = (Open::new(&first, cx), Open::new(&second, cx));
    let (of_work, of_home) = (work.settings(None, cx), home.settings(None, cx));
    assert_eq!(cx.windows().len(), 4);
    assert_eq!(of_work.title(cx), "Settings – Work");
    assert_eq!(of_home.title(cx), "Settings – Home");

    of_work.set(cx, |s| {
        s.appearance = Appearance::Dark;
        s.ui_font_size = 15.;
    });
    of_home.set(cx, |s| s.appearance = Appearance::Light);
    cx.read(|cx| {
        let kept = &cx.global::<WindowManager>().settings.vault_preferences;
        assert!(kept[&first].values.contains_key("ui_font_size"));
        assert!(!kept[&second].values.contains_key("ui_font_size"));
    });

    // Each paints in the colours of its own workspace, in front or behind.
    let palette = |open: &Open, cx: &mut TestAppContext| {
        let window = open.window;
        cx.update_window(window, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
        cx.read(|cx| (cx.theme().title_bar, cx.theme().sidebar))
    };
    let (dark, light) = (palette(&work, cx), palette(&home, cx));
    assert_ne!(dark, light);
    let painted = |window: AnyWindowHandle, color: Hsla, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, _| window.refresh())
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, _| {
            window
                .painted_quads()
                .iter()
                .any(|quad| quad.background == color.into())
        })
        .unwrap()
    };
    for (shown, own, other) in [(&of_work, dark, light), (&of_home, light, dark)] {
        assert!(painted(shown.0.window, own.1, cx));
        assert!(!painted(shown.0.window, other.1, cx));
        // Settings in front make their workspace the active one.
        shown.update(cx, |_, window, _| window.activate_window());
        assert_eq!(cx.read(|cx| cx.theme().sidebar), own.1);
    }
    let active = |cx: &TestAppContext| cx.read(|cx| cx.global::<WindowManager>().active());
    assert_eq!(active(cx).unwrap().id, home.id);
    of_work.update(cx, |_, window, _| window.activate_window());
    assert_eq!(active(cx).unwrap().id, work.id);
}

#[gpui_kit::test]
fn settings_go_with_their_workspace(cx: &mut TestAppContext) {
    let (_first, first) = vault("Work");
    let (_second, second) = vault("Home");
    start(&Settings::default(), cx);
    let (work, home) = (Open::new(&first, cx), Open::new(&second, cx));
    work.settings(None, cx);
    let of_home = home.settings(None, cx);
    let sessions = |cx: &TestAppContext| {
        cx.read(|cx| {
            let settings = &cx.global::<WindowManager>().settings;
            settings
                .window_sessions
                .iter()
                .map(|session| session.id)
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(sessions(cx), [work.id, home.id]);

    close(home.window, cx);
    assert_eq!(cx.windows().len(), 2);
    assert!(!cx.windows().contains(&of_home.0.window));
    assert_eq!(sessions(cx), [work.id]);
    assert!(work.shown(cx).is_some());

    close(work.window, cx);
    assert!(cx.windows().is_empty());
    // The last workspace is kept for the next start, alone.
    let sessions = Settings::load().window_sessions;
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, work.id);
}

#[gpui_kit::test]
fn looking_at_settings_changes_nothing(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let (saved, file) = (open.saved(cx), file_settings());
    let focused = |cx: &mut TestAppContext| open.update(cx, |_, window, cx| window.focused(cx));
    let keyboard = focused(cx);
    assert!(keyboard.is_some());

    for target in [
        None,
        Some(Target::LAYOUTS),
        Some(Target::GALLERY),
        Some(Target::Category(Category::Typography)),
        Some(Target::Setting(Setting::Vault)),
        Some(Target::PANELS),
    ] {
        let shown = open.settings(target, cx);
        assert_eq!(focused(cx), keyboard, "the workspace keeps its focus");
        assert!(!open.active(cx));
        cx.simulate_keystrokes(shown.0.window, "escape");
        assert!(open.shown(cx).is_none());
        assert_eq!(cx.windows().len(), 1);
        assert!(open.active(cx), "the workspace comes forward");
        assert_eq!(focused(cx), keyboard);
    }
    assert_eq!(open.saved(cx), saved);
    assert_eq!(file_settings(), file);
}

#[gpui_kit::test]
fn settings_close_quietly_behind_another_window(cx: &mut TestAppContext) {
    let (_first, first) = vault("Work");
    let (_second, second) = vault("Home");
    start(&Settings::default(), cx);
    let (work, home) = (Open::new(&first, cx), Open::new(&second, cx));
    let shown = work.settings(None, cx);
    home.update(cx, |_, window, _| window.activate_window());
    assert!(VisualTestContext::from_window(shown.0.window, cx).simulate_close());
    close(shown.0.window, cx);
    assert!(work.shown(cx).is_none());
    assert!(home.active(cx));
    assert!(!work.active(cx));

    // In front, its close button hands over to the workspace.
    let shown = work.settings(None, cx);
    assert!(VisualTestContext::from_window(shown.0.window, cx).simulate_close());
    close(shown.0.window, cx);
    assert!(work.active(cx));
}

#[gpui_kit::test]
fn the_keyboard_returns_to_the_workspace_when_its_control_is_gone(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let gone = open.update(cx, |_, window, cx| {
        let gone = cx.focus_handle();
        gone.focus(window, cx);
        gone
    });
    let shown = open.settings(None, cx);
    cx.dispatch_action(shown.0.window, CloseTab);
    let focused = open.update(cx, |_, window, cx| window.focused(cx));
    assert!(focused.is_some());
    assert_ne!(focused, Some(gone));
}

#[gpui_kit::test]
fn escape_and_shortcuts_act_on_settings(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let shown = open.settings(Some(Target::PANELS), cx);
    shown.update(cx, |view, window, cx| view.focus.focus(window, cx));
    assert!(!shown.searching(cx));
    cx.dispatch_action(shown.0.window, OpenSettings);
    assert!(shown.searching(cx));
    // The next search takes the place of the last one.
    cx.simulate_input(shown.0.window, "wrap");
    cx.dispatch_action(open.window, OpenSettings);
    cx.simulate_input(shown.0.window, "line");
    assert_eq!(
        shown.update(cx, |view, _, cx| view.nav.search.read(cx).value()),
        "line"
    );
    cx.simulate_keystrokes(shown.0.window, "backspace backspace backspace backspace");

    // Escape ends what is most recent: the shortcut being recorded, the
    // palette that is tried on, then the window.
    shown.update(cx, |view, window, cx| {
        view.navigate(Some(Target::Category(Category::Shortcuts)), window, cx);
        view.start_hotkey_recording("close_tab".into(), window, cx);
    });
    cx.simulate_keystrokes(shown.0.window, "escape");
    assert!(shown.update(cx, |view, _, _| view.recording.is_none()));
    assert!(shown.searching(cx));

    open.update(cx, |ws, _, cx| {
        ws.window_theme = ws.window_theme.clone().tried_on();
        cx.notify();
    });
    cx.simulate_keystrokes(shown.0.window, "escape");
    assert!(open.shown(cx).is_some());
    assert!(!open
        .workspace
        .read_with(cx, |ws, _| ws.window_theme.previewing()));
    cx.simulate_keystrokes(shown.0.window, "escape");
    assert!(open.shown(cx).is_none());
}

#[gpui_kit::test]
fn a_shortcut_that_closes_settings_can_still_be_recorded(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let shown = open.settings(Some(Target::Category(Category::Shortcuts)), cx);
    let record = |cx: &mut TestAppContext| {
        shown.update(cx, |view, window, cx| {
            view.start_hotkey_recording("close_tab".into(), window, cx)
        })
    };
    record(cx);
    let close_key = if cfg!(target_os = "macos") {
        "cmd-w"
    } else {
        "ctrl-w"
    };
    cx.simulate_keystrokes(shown.0.window, close_key);
    assert!(open.shown(cx).is_some());
    assert!(shown.update(cx, |view, _, _| view.recording.is_none()));

    // The keys go to the window in front, so there is nothing to record.
    record(cx);
    open.update(cx, |_, window, _| window.activate_window());
    assert!(shown.update(cx, |view, _, _| view.recording.is_none()));

    cx.simulate_keystrokes(shown.0.window, close_key);
    assert!(open.shown(cx).is_none());
}

#[gpui_kit::test]
fn a_new_vault_starts_the_visit_again(cx: &mut TestAppContext) {
    let (_first, first) = vault("Work");
    let (_second, second) = vault("Home");
    start(&Settings::default(), cx);
    let open = Open::new(&first, cx);
    let shown = open.settings(Some(Target::Category(Category::Appearance)), cx);
    shown.set(cx, |s| s.density = Density::Spacious);
    shown.update(cx, |view, window, cx| {
        assert!(view.preview.active());
        view.choose_scope(true, window, cx);
        window.open_dialog(cx, |dialog, _, _| dialog);
    });

    open.update(cx, |ws, window, cx| {
        ws.open_path(second.clone(), window, cx)
    });
    assert_eq!(shown.title(cx), "Settings – Home");
    shown.update(cx, |view, window, cx| {
        assert!(!view.app_defaults);
        assert!(!view.preview.active() && !view.other_preview.active());
        assert!(!window.has_active_dialog(cx));
        assert!(view.nav.page == Some(Target::Category(Category::Appearance)));
        assert_eq!(view.settings_cache.last_vault.as_ref(), Some(&second));
    });
    shown.set(cx, |s| s.density = Density::Comfortable);
    cx.read(|cx| {
        let kept = &cx.global::<WindowManager>().settings.vault_preferences;
        assert_eq!(kept[&first].values["density"], "spacious");
        assert_eq!(kept[&second].values["density"], "comfortable");
    });
}

#[gpui_kit::test]
fn the_workspace_hears_its_vault_and_notes_beside_settings(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let doc = open
        .workspace
        .read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
    let key = root.to_string_lossy().to_string();
    let check = |cx: &mut TestAppContext| {
        doc.update(cx, |doc, cx| doc.save(cx).unwrap());
        open.update(cx, |_, window, cx| {
            let editor = doc.read(cx).editor.clone();
            editor.update(cx, |editor, cx| editor.insert("More. ", window, cx));
        });
        assert!(doc.read_with(cx, |doc, _| doc.dirty));
        // The folders that are open are saved by the vault's own event.
        open.update(cx, |ws, _, cx| {
            ws.change_graph_settings(|s| drop(s.expanded_folders.remove(&key)), cx)
        });
        let vault = open
            .workspace
            .read_with(cx, |ws, _| ws.vault_entity().clone());
        vault.update(cx, |_, cx| cx.emit(VaultEvent::TreeExpansion));
        cx.run_until_parked();
        assert!(open.workspace.read_with(cx, |ws, _| ws
            .settings()
            .expanded_folders
            .contains_key(&key)));
    };

    for target in [
        Target::Setting(Setting::Vault),
        Target::Category(Category::Typography),
        Target::GALLERY,
    ] {
        let shown = open.settings(Some(target), cx);
        check(cx);
        cx.dispatch_action(shown.0.window, CloseTab);
        check(cx);
    }
}

#[gpui_kit::test]
fn prompts_from_settings_open_there(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let shown = open.settings(Some(Target::LAYOUTS), cx);
    let dialogs = |cx: &mut TestAppContext| {
        [open.window, shown.0.window].map(|window| {
            cx.update_window(window, |_, window, cx| window.has_active_dialog(cx))
                .unwrap()
        })
    };
    // The page's own buttons hold the workspace and this window.
    cx.update_window(shown.0.window, |_, window, cx| {
        open.workspace
            .update(cx, |ws, cx| ws.show_workspace_name(None, window, cx))
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(dialogs(cx), [false, true]);

    // A request for another page does not take the question away.
    let again = open.settings(Some(Target::PANELS), cx);
    assert!(again.update(cx, |view, _, _| view.nav.page == Some(Target::LAYOUTS)));
    cx.simulate_keystrokes(shown.0.window, "escape");
    assert_eq!(dialogs(cx), [false, false]);
    assert!(open.shown(cx).is_some());
    shown.update(cx, |view, window, cx| {
        assert!(view.focus.contains_focused(window, cx))
    });
}

#[gpui_kit::test]
fn agent_setup_opens_once_beside_the_note(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let page = Target::Setting(Setting::Agents);
    let shown = open.settings(Some(page), cx);
    frames(shown.0.window, cx);
    let asked = |cx: &mut TestAppContext| {
        cx.update_window(open.window, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    };
    for _ in 0..2 {
        // Reached by a press or two of the same button.
        for _ in 0..3 {
            shown.update(cx, |_, window, _| window.activate_window());
            keyboard::press(shown.0.window, "space", cx);
            cx.run_until_parked();
            assert!(asked(cx) && open.active(cx));
        }
        cx.simulate_keystrokes(open.window, "escape");
        frames(open.window, cx);
        assert!(!asked(cx), "one dialog, closed once");
    }
}

#[gpui_kit::test]
fn typed_text_is_saved_however_settings_go(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let leave: [(&str, fn(&Open, &Shown, &mut TestAppContext)); 4] = [
        ("Escape", |_, shown, cx| {
            cx.simulate_keystrokes(shown.0.window, "escape")
        }),
        ("Shortcut", |_, shown, cx| {
            cx.dispatch_action(shown.0.window, CloseTab)
        }),
        ("Control", |_, shown, cx| {
            assert!(VisualTestContext::from_window(shown.0.window, cx).simulate_close());
            close(shown.0.window, cx);
        }),
        ("Workspace", |open, _, cx| {
            assert!(VisualTestContext::from_window(open.window, cx).simulate_close());
            close(open.window, cx);
        }),
    ];
    for (folder, leave) in leave {
        let shown = open.settings(None, cx);
        // Escape and what cannot be a folder leave the setting as it was.
        let kept = own_folder(&root);
        shown.type_folder("../Outside", cx);
        cx.simulate_keystrokes(shown.0.window, "escape");
        assert!(open.shown(cx).is_none());
        assert_eq!(own_folder(&root), kept);

        let shown = open.settings(None, cx);
        shown.type_folder(folder, cx);
        assert_eq!(own_folder(&root), kept, "{folder}: still being typed");
        leave(&open, &shown, cx);
        assert!(!cx.windows().contains(&shown.0.window));
        assert_eq!(own_folder(&root).as_deref(), Some(folder));
    }
    assert!(cx.windows().is_empty());
}

#[gpui_kit::test]
fn typed_text_is_saved_on_the_way_out(cx: &mut TestAppContext) {
    let (_first, first) = vault("Work");
    let (_second, second) = vault("Home");
    start(&Settings::default(), cx);
    let (work, home) = (Open::new(&first, cx), Open::new(&second, cx));
    work.settings(None, cx).type_folder("Work files", cx);
    let of_home = home.settings(None, cx);
    of_home.update(cx, |view, window, cx| view.choose_scope(true, window, cx));
    of_home.type_folder("Shared files", cx);
    // Settings behind another window were left, so only the last is pending.
    assert_eq!(own_folder(&first).as_deref(), Some("Work files"));
    work.update(cx, |_, window, _| window.activate_window());
    of_home.type_folder("All files", cx);

    cx.update(|cx| cx.defer(windows::quit));
    cx.run_until_parked();
    let saved = Settings::load();
    assert_eq!(saved.attachments_dir, "All files");
    assert_eq!(own_folder(&first).as_deref(), Some("Work files"));
    assert_eq!(own_folder(&second), None);
    let sessions = saved.window_sessions.iter().map(|session| session.id);
    assert_eq!(sessions.collect::<Vec<_>>(), [work.id, home.id]);
}

#[gpui_kit::test]
fn typed_text_is_saved_when_the_system_ends_the_app(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.settings(None, cx).type_folder("Work files", cx);
    cx.update(|cx| cx.shutdown());
    assert_eq!(own_folder(&root).as_deref(), Some("Work files"));
}

#[gpui_kit::test]
fn typed_text_stays_with_the_vault_it_was_typed_for(cx: &mut TestAppContext) {
    let (_first, first) = vault("Work");
    let (_second, second) = vault("Home");
    start(&Settings::default(), cx);
    let open = Open::new(&first, cx);
    let default = Settings::default().attachments_dir;
    let shown = open.settings(None, cx);
    shown.type_folder("Work files", cx);
    open.update(cx, |ws, window, cx| {
        ws.open_path(second.clone(), window, cx)
    });
    assert_eq!(own_folder(&first).as_deref(), Some("Work files"));
    assert_eq!(own_folder(&second), None);
    assert_eq!(shown.folder(cx), default);

    // So does a layout that opens another vault.
    open.update(cx, |ws, _, cx| {
        let mut layout = WindowSession::from_settings(0, ws.settings());
        layout.last_vault = Some(first.clone());
        let manager = cx.global_mut::<WindowManager>();
        let layouts = &mut manager.settings.workspace_layouts;
        layouts.insert("At work".into(), layout);
    });
    shown.type_folder("Home files", cx);
    open.update(cx, |ws, window, cx| {
        ws.load_workspace("At work", window, cx)
    });
    assert_eq!(shown.title(cx), "Settings – Work");
    assert_eq!(own_folder(&first).as_deref(), Some("Work files"));
    assert_eq!(own_folder(&second).as_deref(), Some("Home files"));
    assert_eq!(shown.folder(cx), "Work files");

    // Without a vault the page is about the app.
    shown.type_folder("Old files", cx);
    cx.dispatch_action(open.window, CloseFolder);
    assert_eq!(shown.title(cx), "Settings");
    assert_eq!(own_folder(&first).as_deref(), Some("Old files"));
    assert_eq!(shown.folder(cx), default);
    shown.type_folder("All files", cx);
    cx.simulate_keystrokes(shown.0.window, "enter");
    assert_eq!(Settings::load().attachments_dir, "All files");
    assert_eq!(own_folder(&first).as_deref(), Some("Old files"));
}

#[gpui_kit::test]
fn typed_text_stays_in_the_scope_it_was_typed_in(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let default = Settings::default().attachments_dir;
    let shown = open.settings(None, cx);
    shown.type_folder("Work files", cx);
    shown.update(cx, |view, window, cx| view.choose_scope(true, window, cx));
    assert_eq!(own_folder(&root).as_deref(), Some("Work files"));
    assert_eq!(Settings::load().attachments_dir, default);
    assert_eq!(shown.folder(cx), default);

    shown.type_folder("All files", cx);
    shown.update(cx, |view, window, cx| view.choose_scope(false, window, cx));
    assert_eq!(own_folder(&root).as_deref(), Some("Work files"));
    assert_eq!(Settings::load().attachments_dir, "All files");
    assert_eq!(shown.folder(cx), "Work files");
}

fn shows_a_message(shown: &Shown, cx: &mut TestAppContext) -> bool {
    cx.run_until_parked();
    VisualTestContext::from_window(shown.0.window, cx)
        .debug_bounds("status-message")
        .is_some()
}

#[gpui_kit::test]
fn a_problem_shows_in_the_window_in_front(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let shown = open.settings(None, cx);
    assert!(!shows_a_message(&shown, cx));
    open.update(cx, |ws, _, cx| ws.note_problem("Could not save.", cx));
    assert!(shows_a_message(&shown, cx));
    // Still there after a look at another app.
    VisualTestContext::from_window(shown.0.window, cx).deactivate_window();
    assert!(!shows_a_message(&shown, cx));
    shown.update(cx, |_, window, _| window.activate_window());
    assert!(shows_a_message(&shown, cx));
    open.update(cx, |_, window, _| window.activate_window());
    assert!(!shows_a_message(&shown, cx));

    // The workspace has shown it now, so it does not come back here.
    shown.update(cx, |_, window, _| window.activate_window());
    assert!(!shows_a_message(&shown, cx));
    open.update(cx, |ws, _, cx| ws.note_problem("Could not save.", cx));
    assert!(shows_a_message(&shown, cx));
}

#[gpui_kit::test]
fn a_problem_from_the_workspace_does_not_follow_into_settings(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |ws, _, cx| ws.note_problem("No such file.", cx));
    let shown = open.settings(None, cx);
    assert!(!shows_a_message(&shown, cx));
    // Nor from under a note that covered it for a while.
    open.update(cx, |ws, _, cx| ws.note_status("Copied", cx));
    assert!(!shows_a_message(&shown, cx));
    // The workspace keeps it.
    open.update(cx, |_, window, _| window.activate_window());
    let kept = VisualTestContext::from_window(open.window, cx).debug_bounds("status-message");
    assert!(kept.is_some());
}

#[gpui_kit::test]
fn settings_stay_when_their_workspace_cannot_go(cx: &mut TestAppContext) {
    let (_first, first) = vault("Work");
    let (_second, second) = vault("Home");
    start(&Settings::default(), cx);
    let open = Open::new(&first, cx);
    let shown = open.settings(None, cx);
    // The note was changed here and on disk, so it cannot be saved.
    open.update(cx, |ws, window, cx| {
        let editor = ws.active_doc().unwrap().read(cx).editor.clone();
        editor.update(cx, |editor, cx| editor.insert("Mine. ", window, cx));
    });
    std::fs::write(first.join("Note.md"), "Theirs.\n").unwrap();

    shown.type_folder("Work files", cx);
    assert!(!VisualTestContext::from_window(open.window, cx).simulate_close());
    open.update(cx, |ws, window, cx| {
        ws.open_path(second.clone(), window, cx)
    });
    assert_eq!(shown.title(cx), "Settings – Work");
    assert_eq!(shown.folder(cx), "Work files");
    assert_eq!(own_folder(&first), None, "still being typed");

    cx.update(|cx| cx.defer(windows::quit));
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2);
    assert_eq!(own_folder(&first).as_deref(), Some("Work files"));
    // The app goes on, and so does saving.
    shown.type_folder("Later files", cx);
    cx.simulate_keystrokes(shown.0.window, "enter");
    assert_eq!(own_folder(&first).as_deref(), Some("Later files"));
    assert_eq!(
        std::fs::read_to_string(first.join("Note.md")).unwrap(),
        "Theirs.\n"
    );
}
