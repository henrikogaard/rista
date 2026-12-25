//! A note's title, its parts and its cells, and the toolbar of a database.
use super::{
    closes, draw, in_view, live, message, start, type_in_a_database, type_in_a_table, vault,
    vault_with_cells, Open, BOAT, TABLE,
};
use crate::headless::{close, ScreenReader};
use crate::settings::{Language, Settings, ViewMode};
use crate::vault::VaultEvent;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    point, px, size, AppContext as _, Bounds, Focusable as _, MouseButton, MouseDownEvent, Pixels,
    PlatformInput, Role, TestAppContext,
};
use std::path::{Path, PathBuf};

/// Where the title above a note is, while it is not a field.
fn title(open: &Open, cx: &mut TestAppContext) -> Option<Bounds<Pixels>> {
    draw(open, cx).debug_bounds("live-inline-title")
}

#[gpui_kit::test]
fn escape_in_the_title_of_a_note_renames_nothing(cx: &mut TestAppContext) {
    let (_folder, root) = vault("First.\n\nLast.\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let live = live(&open, cx);
    open.update(cx, |_, window, cx| {
        window.activate_window();
        live.update(cx, |live, cx| live.focus_block_for_line(3, window, cx))
    });
    cx.simulate_keystrokes(window, "end");
    let place = title(&open, cx).unwrap();
    // In the first paragraph.
    let text = point(place.left() + px(8.), place.bottom() + px(24.));
    let click =
        |at, cx: &mut TestAppContext| draw(&open, cx).simulate_click(at, Default::default());

    click(place.center(), cx);
    assert_eq!(title(&open, cx), None);
    cx.simulate_keystrokes(window, "end");
    cx.simulate_input(window, " more");
    cx.simulate_keystrokes(window, "escape");
    assert!(title(&open, cx).is_some());
    // The keyboard is back where it was in the note.
    cx.simulate_input(window, "x");
    assert_eq!(open.text(cx), "First.\n\nLast.x\n");
    // A note with changes that are not saved is not renamed at all.
    cx.simulate_keystrokes(window, "secondary-s");
    click(text, cx);
    assert!(root.join("Note.md").exists());
    // The next time the field has the title, and not what was typed.
    click(place.center(), cx);
    cx.simulate_keystrokes(window, "end");
    cx.simulate_input(window, " two");
    click(text, cx);
    assert_eq!(open.text(cx), "First.\n\nLast.x\n");
    assert!(root.join("Note two.md").exists());
    assert!(!root.join("Note.md").exists());
}

#[gpui_kit::test]
fn a_title_that_is_refused_can_be_corrected(cx: &mut TestAppContext) {
    let (_folder, root) = vault("First.\n");
    std::fs::write(root.join("Boat.md"), "Boat.\n").unwrap();
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    open.update(cx, |_, window, _| window.activate_window());
    let mut reader = ScreenReader::start(window, cx);
    let place = title(&open, cx).unwrap().center();
    draw(&open, cx).simulate_click(place, Default::default());
    // Typed first is a name that another note has.
    cx.simulate_keystrokes(window, "secondary-a");
    cx.simulate_input(window, "Boat");
    reader.said(cx);
    for refusal in ["That destination already exists.", "Invalid note title"] {
        cx.simulate_keystrokes(window, "enter");
        assert_eq!(reader.said(cx), [refusal]);
        assert_eq!(reader.focus(cx).name, "Note title");
        assert_eq!(title(&open, cx), None);
        cx.simulate_input(window, ":");
    }
    // Nor does the name go away while the one that has it is looked at.
    go_and_come_back(&open, cx);
    assert_eq!(reader.said(cx), Vec::<String>::new());
    assert_eq!(reader.focus(cx).name, "Note title");
    cx.simulate_keystrokes(window, "backspace backspace s enter");
    assert!(root.join("Boats.md").exists());
    assert!(title(&open, cx).is_some());
    assert_eq!(after_the_message(&open, cx), ("Renamed".into(), None));
    cx.simulate_input(window, "x");
    assert_eq!(open.text(cx), "xFirst.\n");
    // Escape gives up a name that was refused.
    cx.simulate_keystrokes(window, "secondary-s");
    let place = title(&open, cx).unwrap().center();
    draw(&open, cx).simulate_click(place, Default::default());
    cx.simulate_input(window, ":");
    cx.simulate_keystrokes(window, "enter");
    assert_eq!(message(&open, cx).as_deref(), Some("Invalid note title"));
    cx.simulate_keystrokes(window, "escape");
    assert_eq!(message(&open, cx), None);
    assert!(title(&open, cx).is_some());
    assert!(root.join("Boats.md").exists());
}

/// The message that shows, and the one that comes back when it has left.
fn after_the_message(open: &Open, cx: &mut TestAppContext) -> (String, Option<String>) {
    let shown = message(open, cx).unwrap();
    open.update(cx, |ws, _, cx| {
        ws.put_note_away();
        cx.notify();
    });
    (shown, message(open, cx))
}

/// To another window, and back with the keyboard.
fn go_and_come_back(open: &Open, cx: &mut TestAppContext) {
    draw(open, cx).deactivate_window();
    open.update(cx, |_, window, _| window.activate_window());
    draw(open, cx);
}

#[gpui_kit::test]
fn a_name_that_is_refused_can_be_corrected(cx: &mut TestAppContext) {
    let (_folder, root) = vault("First.\n");
    std::fs::write(root.join("Boat.md"), "Boat.\n").unwrap();
    start(&in_view(ViewMode::Source), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    open.update(cx, |_, window, _| window.activate_window());
    let mut reader = ScreenReader::start(window, cx);
    let (refusal, no_name) = (
        "That destination already exists.",
        "Use a name without .. or any of : < > \" | ? *",
    );

    // In its dialog, which says why itself.
    let note = root.join("Note.md");
    open.update(cx, |ws, window, cx| {
        ws.show_rename_dialog(note.clone(), window, cx)
    });
    draw(&open, cx);
    reader.said(cx);
    cx.simulate_input(window, "Boat");
    for refusal in [refusal, no_name] {
        cx.simulate_keystrokes(window, "enter");
        assert_eq!(reader.said(cx), [refusal]);
        assert_eq!(message(&open, cx), None);
        assert_eq!(reader.focus(cx).name, "Name or path");
        cx.simulate_input(window, ":");
    }
    cx.simulate_keystrokes(window, "backspace backspace s enter");
    let note = root.join("Boats.md");
    assert!(note.exists());
    assert!(!open.update(cx, |_, window, cx| window.has_active_dialog(cx)));

    // In its row in the file list. A card with words that are only there waits
    // under what is said about the name.
    let lost = "“Two” was not saved.";
    open.update(cx, |ws, window, cx| {
        ws.note_lost_words(lost, cx);
        ws.begin_tree_rename(note.clone(), window, cx)
    });
    draw(&open, cx);
    reader.said(cx);
    cx.simulate_input(window, "Boat");
    for refusal in [refusal, no_name] {
        cx.simulate_keystrokes(window, "enter");
        assert_eq!(reader.said(cx), [refusal]);
        assert_eq!(reader.focus(cx).name, "Name");
        cx.simulate_input(window, ":");
    }
    go_and_come_back(&open, cx);
    assert_eq!(reader.focus(cx).name, "Name");
    cx.simulate_keystrokes(window, "backspace backspace");
    cx.simulate_input(window, " two");
    cx.simulate_keystrokes(window, "enter");
    assert!(root.join("Boat two.md").exists());
    reader.said(cx);
    assert_eq!(
        after_the_message(&open, cx),
        ("Renamed".into(), Some(lost.into()))
    );
    assert_eq!(reader.said(cx), [lost]);

    // The old name again, or Escape, gives up the new one.
    for (typed, ends) in [("Boat two", "enter"), ("Boat", "escape")] {
        open_name(&open, true, cx);
        cx.simulate_keystrokes(window, "secondary-a");
        cx.simulate_input(window, "Boat");
        cx.simulate_keystrokes(window, "enter");
        assert_eq!(message(&open, cx).as_deref(), Some(refusal), "{ends}");
        cx.simulate_keystrokes(window, "secondary-a");
        cx.simulate_input(window, typed);
        cx.simulate_keystrokes(window, ends);
        assert_eq!(message(&open, cx).as_deref(), Some(lost), "{ends}");
    }
    // One that is refused as the keyboard leaves was not given up.
    open_name(&open, true, cx);
    cx.simulate_keystrokes(window, "secondary-a");
    cx.simulate_input(window, "Boat");
    draw(&open, cx);
    open.update(cx, |ws, window, cx| ws.refocus(window, cx));
    draw(&open, cx);
    assert_eq!(message(&open, cx).as_deref(), Some(refusal));
    open.update(cx, |ws, _, cx| ws.note_status("Copied", cx));
    let then = ("Copied".into(), Some(refusal.into()));
    assert_eq!(after_the_message(&open, cx), then);
}

/// The chosen row of the file list, whether the list has the keyboard, and how
/// far down it is.
fn file_list(open: &Open, cx: &mut TestAppContext) -> (Option<String>, bool, Pixels) {
    draw(open, cx);
    open.update(cx, |ws, window, cx| {
        let tree = ws.vault.read(cx).tree.clone();
        let keyboard = tree.focus_handle(cx).is_focused(window);
        let tree = tree.read(cx);
        let row = tree.selected_item().map(|item| item.label.to_string());
        let scroll = tree.scroll_handle().0.borrow().base_handle.offset().y;
        (row, keyboard, scroll)
    })
}

/// A click on a row of the file list, without what it opens.
fn choose(open: &Open, path: &Path, cx: &mut TestAppContext) {
    let row = path.to_string_lossy().into_owned().into();
    open.update(cx, |ws, window, cx| {
        let tree = ws.vault.read(cx).tree.clone();
        tree.update(cx, |tree, cx| {
            let ix = tree.index_of(&row).unwrap();
            tree.set_selected_index(Some(ix), cx);
            tree.focus(window, cx);
        })
    });
    draw(open, cx);
}

fn filter(open: &Open, words: &str, cx: &mut TestAppContext) {
    open.update(cx, |ws, _, cx| {
        ws.vault.update(cx, |vault, cx| {
            vault.explorer_query = words.into();
            vault.filter_tree(cx);
        })
    });
}

/// A file made by something else, and the list read again.
fn appears(open: &Open, path: &Path, cx: &mut TestAppContext) {
    std::fs::write(path, "").unwrap();
    open.update(cx, |ws, _, cx| {
        ws.vault.update(cx, |vault, cx| vault.refresh(cx))
    });
}

#[gpui_kit::test]
fn a_chosen_file_stays_chosen_when_the_list_changes(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    for name in (0..80).map(|ix| format!("Boat {ix:02}.md")) {
        std::fs::write(root.join(name), "").unwrap();
    }
    start(&in_view(ViewMode::Source), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |ws, _, cx| ws.reveal_file(&root.join("Boat 50.md"), cx));
    draw(&open, cx);
    choose(&open, &root.join("Boat 40.md"), cx);
    let before = file_list(&open, cx);
    assert_eq!((before.0.as_deref(), before.1), (Some("Boat 40.md"), true));
    assert!(before.2 < px(-100.), "{before:?}");
    for keyboard in [true, false] {
        if !keyboard {
            open.update(cx, |ws, window, cx| ws.refocus(window, cx));
        }
        let now = (before.0.clone(), keyboard, before.2);
        for words in ["", "boat"] {
            filter(&open, words, cx);
            // One that came above it in the list.
            let name = format!("Boat 0{keyboard}{words}.md");
            appears(&open, &root.join(name), cx);
            assert_eq!(file_list(&open, cx), now, "{words}");
        }
        filter(&open, "", cx);
        assert_eq!(file_list(&open, cx), now);
    }
    // Its new place can be out of sight.
    choose(&open, &root.join("Boat 40.md"), cx);
    cx.simulate_keystrokes(open.record.window, "f2");
    let scroll = file_list(&open, cx).2;
    assert!(scroll < px(-100.));
    cx.simulate_input(open.record.window, "Yacht");
    cx.simulate_keystrokes(open.record.window, "enter");
    let now = (Some("Yacht.md".into()), true, scroll);
    assert_eq!(file_list(&open, cx), now);
    // It goes with its file.
    std::fs::remove_file(root.join("Yacht.md")).unwrap();
    appears(&open, &root.join("Last.md"), cx);
    assert_eq!(file_list(&open, cx).0, None);
}

#[gpui_kit::test]
fn a_new_name_in_the_file_list_keeps_the_row_and_the_open_folder(cx: &mut TestAppContext) {
    for words in ["", "trips"] {
        let (_folder, root) = vault("Text.\n");
        // As the list has them, with the slashes of the system.
        let at = |name: &str| name.split('/').fold(root.clone(), |at, part| at.join(part));
        std::fs::create_dir_all(at("Trips/Trips north")).unwrap();
        for name in ["Trips/South.md", "Trips/Trips north/Quay.md"] {
            std::fs::write(at(name), "Text.\n").unwrap();
        }
        for name in (0..80).map(|ix| format!("Boat {ix:02}.md")) {
            std::fs::write(root.join(name), "").unwrap();
        }
        start(&in_view(ViewMode::Source), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        open.update(cx, |_, window, _| window.activate_window());
        for folder in ["Trips", "Trips/Trips north"] {
            choose(&open, &at(folder), cx);
            cx.simulate_keystrokes(window, "right");
        }
        filter(&open, words, cx);
        choose(&open, &root.join("Trips"), cx);
        cx.simulate_keystrokes(window, "f2");
        draw(&open, cx);
        cx.simulate_input(window, "Old trips");
        cx.simulate_keystrokes(window, "enter");
        let list = file_list(&open, cx);
        assert_eq!(list, (Some("Old trips".into()), true, px(0.)), "{words}");
        let mut drawn = draw(&open, cx);
        assert!(drawn.debug_bounds("tree-Trips north").is_some(), "{words}");

        // F2 goes on from the same row, and Escape stays on it.
        cx.simulate_keystrokes(window, "f2");
        assert!(open.update(cx, |ws, _, _| ws.tree_rename.is_some()));
        cx.simulate_keystrokes(window, "escape");
        assert_eq!(file_list(&open, cx), list);
        cx.simulate_keystrokes(window, "down");
        assert_eq!(file_list(&open, cx).0.as_deref(), Some("Trips north"));

        filter(&open, "", cx);
        let folders = ["Old trips", "Old trips/Trips north"];
        let folders = folders.map(|name| at(name).to_string_lossy().into_owned());
        open.workspace.read_with(cx, |ws, cx| {
            assert_eq!(ws.vault.read(cx).expanded_folders(), folders);
            let kept = &ws.settings.expanded_folders[&*root.to_string_lossy()];
            assert_eq!(*kept, folders);
        });
        assert!(draw(&open, cx).debug_bounds("tree-Quay").is_some());

        // From the menu of another row than the chosen one.
        let note = at("Old trips/South.md");
        open.update(cx, |ws, window, cx| ws.begin_tree_rename(note, window, cx));
        draw(&open, cx);
        cx.simulate_input(window, "West");
        cx.simulate_keystrokes(window, "enter");
        assert_eq!(file_list(&open, cx).0.as_deref(), Some("West.md"));
        close(window, cx);
    }
}

/// Opens the name of the note for writing, in the file list or as its title.
fn open_name(open: &Open, in_tree: bool, cx: &mut TestAppContext) {
    if in_tree {
        let note = open.doc.read_with(cx, |doc, _| doc.path.clone());
        open.update(cx, |ws, window, cx| ws.begin_tree_rename(note, window, cx));
    } else {
        let place = title(open, cx).unwrap().center();
        draw(open, cx).simulate_click(place, Default::default());
    }
    draw(open, cx);
    cx.simulate_keystrokes(open.record.window, "end");
}

/// Back from another window with a click under the text, where a click writes
/// a new line. The press comes before the window is drawn as the one in front.
fn come_back_with_a_click(open: &Open, cx: &mut TestAppContext) {
    let below = draw(open, cx).debug_bounds("live-column").unwrap().center();
    let press = PlatformInput::MouseDown(MouseDownEvent {
        position: below,
        click_count: 1,
        ..Default::default()
    });
    cx.update_window(open.record.window, |_, window, cx| {
        window.activate_window();
        window.dispatch_event(press, cx);
    })
    .unwrap();
    draw(open, cx).simulate_mouse_up(below, MouseButton::Left, Default::default());
    draw(open, cx);
}

/// Nothing is renamed by going to another window. A click that brings this one
/// back to the front keeps the name, like any other click beside the field.
#[gpui_kit::test]
fn a_name_waits_while_another_window_is_in_front(cx: &mut TestAppContext) {
    for in_tree in [false, true] {
        let (_folder, root) = vault("First.\n");
        start(&in_view(ViewMode::Live), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        open.update(cx, |_, window, _| window.activate_window());
        open_name(&open, in_tree, cx);
        cx.simulate_input(window, " two");
        draw(&open, cx).deactivate_window();
        draw(&open, cx);
        assert!(root.join("Note.md").exists(), "in the tree: {in_tree}");
        come_back_with_a_click(&open, cx);
        assert!(root.join("Note two.md").exists(), "in the tree: {in_tree}");
        close(window, cx);
    }
}

/// The note got its new name while its title was open behind another window.
#[gpui_kit::test]
fn a_title_nobody_changed_is_no_new_name(cx: &mut TestAppContext) {
    type Rename = fn(&Open, &Path, &mut TestAppContext);
    let renames: &[(&str, Rename)] = &[
        ("in another window", |_, root, cx| {
            let other = Open::new(root, cx);
            let note = root.join("Note.md");
            other.update(cx, |ws, window, cx| {
                assert!(ws.rename_note_inline(note, "Boat".into(), window, cx))
            });
        }),
        // Windows has no identity of a file that shows it is the same one.
        #[cfg(unix)]
        ("in another program", |open, root, cx| {
            let [from, to] = ["Note.md", "Boat.md"].map(|name| root.join(name));
            std::fs::rename(&from, &to).unwrap();
            let renamed = notify::Event::new(notify::EventKind::Any);
            let batch = [renamed.add_path(from).add_path(to)];
            open.update(cx, |ws, _, cx| {
                (ws.vault).update(cx, |vault, cx| vault.apply_watcher_batch(&batch, cx))
            });
        }),
    ];
    for (place, rename) in renames.iter().copied() {
        for (typed, shows, then) in [
            ("end", "Boat", "Boat.md"),
            ("x backspace", "Boat", "Boat.md"),
            // This one is meant.
            ("x", "Notex", "Notex.md"),
        ] {
            let (_folder, root) = vault("First.\n");
            start(&in_view(ViewMode::Live), cx);
            let open = Open::new(&root, cx);
            open.update(cx, |_, window, _| window.activate_window());
            open_name(&open, false, cx);
            cx.simulate_keystrokes(open.record.window, typed);
            draw(&open, cx).deactivate_window();
            rename(&open, &root, cx);
            draw(&open, cx);
            assert!(root.join("Boat.md").exists(), "{place}, {typed:?}");
            let field = live(&open, cx).read_with(cx, |live, _| live.title_input().clone());
            let field = field.read_with(cx, |field, _| field.value().to_string());
            come_back_with_a_click(&open, cx);
            let notes = super::lost_cells::files(&root);
            assert_eq!(
                (&*field, notes),
                (shows, vec![then.to_owned()]),
                "{place}, {typed:?}"
            );
            for window in cx.windows() {
                close(window, cx);
            }
        }
    }
}

/// A space at an end of a file name is not one that was typed.
#[gpui_kit::test]
fn a_name_with_a_space_at_its_end_is_left_alone(cx: &mut TestAppContext) {
    for in_tree in [false, true] {
        for closing in [false, true] {
            for (typed, then) in [
                ("end", "Boat .md"),
                ("x backspace", "Boat .md"),
                // These are meant.
                ("backspace", "Boat.md"),
                ("x", "Boat x.md"),
            ] {
                let (_folder, root) = vault("First.\n");
                std::fs::rename(root.join("Note.md"), root.join("Boat .md")).unwrap();
                start(&in_view(ViewMode::Live), cx);
                let open = Open::with(&root, "Boat .md", cx);
                open.update(cx, |_, window, _| window.activate_window());
                open_name(&open, in_tree, cx);
                cx.simulate_keystrokes(open.record.window, typed);
                match closing {
                    true => assert!(closes(&open, cx)),
                    false => open.update(cx, |ws, window, cx| ws.refocus(window, cx)),
                }
                draw(&open, cx);
                let place = format!("in the tree: {in_tree}, closing: {closing}, {typed:?}");
                assert_eq!(super::lost_cells::files(&root), [then], "{place}");
                close(open.record.window, cx);
            }
        }
    }
}

/// A name that is still being written when its window goes away.
#[gpui_kit::test]
fn a_typed_name_is_given_before_the_window_closes(cx: &mut TestAppContext) {
    type Act = fn(&Open, &mut TestAppContext);
    let acts: [(&str, Act); 3] = [
        ("close the window", |open, cx| assert!(closes(open, cx))),
        ("quit", |_, cx| {
            cx.update(|cx| cx.defer(crate::windows::quit));
            cx.run_until_parked();
        }),
        // The Dock, a logout and an update do not ask the windows.
        ("the system ends the app", |_, cx| {
            cx.update(|cx| cx.shutdown())
        }),
    ];
    let mut lost = Vec::new();
    for (name, act) in acts {
        for in_tree in [false, true] {
            for behind in [false, true] {
                let (_folder, root) = vault("First.\n");
                std::fs::write(root.join("Other.md"), "[[Note]]\n").unwrap();
                let settings = Settings {
                    starred: vec![root.join("Note.md").to_string_lossy().into()],
                    ..in_view(ViewMode::Live)
                };
                start(&settings, cx);
                let open = Open::new(&root, cx);
                let other = Open::with(&root, "Other.md", cx);
                open.update(cx, |_, window, _| window.activate_window());
                open_name(&open, in_tree, cx);
                cx.simulate_input(open.record.window, " two");
                if behind {
                    draw(&open, cx).deactivate_window();
                }
                if name != "close the window" {
                    // Not saved yet, and the new name changes this note too.
                    other.type_text("New. ", cx);
                }
                act(&open, cx);
                let text = std::fs::read_to_string(root.join("Other.md")).unwrap();
                let starred = cx.update(|cx| {
                    let windows = cx.global::<crate::windows::WindowManager>();
                    windows.settings.starred.clone()
                });
                let star = root.join("Note two.md").to_string_lossy().into_owned();
                if !root.join("Note two.md").exists()
                    || !text.ends_with("[[Note two]]\n")
                    || starred != [star]
                {
                    lost.push((name, in_tree, behind, text, starred));
                }
                for window in cx.windows() {
                    close(window, cx);
                }
            }
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

#[gpui_kit::test]
fn a_name_that_is_refused_keeps_the_window_open(cx: &mut TestAppContext) {
    for in_tree in [false, true] {
        let (_folder, root) = vault("First.\n");
        std::fs::write(root.join("Notes.md"), "Other.\n").unwrap();
        start(&in_view(ViewMode::Live), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        open.update(cx, |_, window, _| window.activate_window());
        open_name(&open, in_tree, cx);
        cx.simulate_input(window, "s");
        let reader = ScreenReader::start(window, cx);
        for quits in [false, true] {
            draw(&open, cx).deactivate_window();
            match quits {
                false => assert!(!closes(&open, cx)),
                true => cx.update(|cx| cx.defer(crate::windows::quit)),
            }
            cx.run_until_parked();
            let quitting = |cx: &mut gpui_kit::App| {
                let windows = cx.global::<crate::windows::WindowManager>();
                windows.quitting || windows.restoring
            };
            assert!(!cx.update(quitting), "in the tree: {in_tree}");
            let said = message(&open, cx);
            assert_eq!(said.as_deref(), Some("That destination already exists."));
            // The next round has to say it anew.
            open.update(cx, |ws, _, _| ws.clear_notes());
            let field = if in_tree { "Name" } else { "Note title" };
            assert_eq!(reader.focus(cx).name, field);
            cx.simulate_keystrokes(window, "escape");
            draw(&open, cx);
            open_name(&open, in_tree, cx);
            cx.simulate_input(window, "s");
        }
        // Escape gives the name up.
        cx.simulate_keystrokes(window, "escape");
        assert!(closes(&open, cx));
        assert!(root.join("Note.md").exists());
        close(window, cx);
    }
}

/// Its field is gone from the page, and so is the way to correct it.
#[gpui_kit::test]
fn a_refused_name_that_is_not_on_show_keeps_no_window_open(cx: &mut TestAppContext) {
    for in_tree in [false, true] {
        let (_folder, root) = vault("First.\n");
        std::fs::write(root.join("Notes.md"), "Other.\n").unwrap();
        start(&in_view(ViewMode::Live), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        open.update(cx, |_, window, _| window.activate_window());
        open_name(&open, in_tree, cx);
        cx.simulate_input(window, "s");
        draw(&open, cx).deactivate_window();
        open.update(cx, |ws, window, cx| {
            if in_tree {
                std::fs::remove_file(root.join("Note.md")).unwrap();
                ws.vault.update(cx, |vault, cx| vault.refresh(cx));
            } else {
                ws.open_document_new_tab(root.join("Notes.md"), window, cx);
            }
            window.activate_window();
        });
        draw(&open, cx);
        assert!(closes(&open, cx), "in the tree: {in_tree}");
        close(window, cx);
    }
}

/// Another program took the file, and there is nothing to give a name.
#[gpui_kit::test]
fn a_name_for_a_file_that_is_gone_keeps_no_window_open(cx: &mut TestAppContext) {
    for in_tree in [false, true] {
        for quits in [false, true] {
            let (_folder, root) = vault("First.\n");
            start(&in_view(ViewMode::Live), cx);
            let open = Open::new(&root, cx);
            open.update(cx, |_, window, _| window.activate_window());
            open_name(&open, in_tree, cx);
            cx.simulate_input(open.record.window, "s");
            std::fs::remove_file(root.join("Note.md")).unwrap();
            match quits {
                false => assert!(closes(&open, cx), "in the tree: {in_tree}"),
                true => {
                    cx.update(|cx| cx.defer(crate::windows::quit));
                    cx.run_until_parked();
                    let quitting = |cx: &mut gpui_kit::App| {
                        cx.global::<crate::windows::WindowManager>().quitting
                    };
                    assert!(cx.update(quitting), "in the tree: {in_tree}");
                }
            }
            assert_eq!(message(&open, cx), None);
            close(open.record.window, cx);
        }
    }
}

#[gpui_kit::test]
fn an_extracted_heading_leaves_its_blank_lines(cx: &mut TestAppContext) {
    use crate::note_composer::ExtractBehavior;
    let part = "## Part\n\nMoved.\n";
    let note = format!("# One\n\n{part}\n\n## Next\n\nLast.");
    start(&in_view(ViewMode::Source), cx);
    for (heading, behavior, left, moved) in [
        (
            3,
            ExtractBehavior::Link,
            note.replace(part, "[[New]]\n"),
            part,
        ),
        (
            3,
            ExtractBehavior::Embed,
            note.replace(part, "![[New]]\n"),
            part,
        ),
        // With nothing in its place its blank lines are not needed.
        (
            3,
            ExtractBehavior::Nothing,
            note.replace(&format!("{part}\n\n"), ""),
            part,
        ),
        (
            8,
            ExtractBehavior::Link,
            note.replace("## Next\n\nLast.", "[[New]]\n"),
            "## Next\n\nLast.\n",
        ),
    ] {
        for ends in ["\n", "\r\n"] {
            let own = |text: &str| text.replace('\n', ends);
            let (_folder, root) = vault(&own(&note));
            let open = Open::new(&root, cx);
            open.update(cx, |ws, window, cx| {
                ws.settings.extract_behavior = behavior;
                open.doc
                    .update(cx, |doc, cx| doc.jump_to_line(heading, window, cx));
                ws.show_extract_heading_dialog(window, cx);
            });
            cx.simulate_input(open.record.window, "New");
            cx.simulate_keystrokes(open.record.window, "enter");
            let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
            assert_eq!(read("Note.md"), own(&left), "{behavior:?}");
            assert_eq!(read("New.md"), own(moved), "{behavior:?}");
        }
    }
}

#[gpui_kit::test]
fn the_toolbar_of_a_database_has_room_at_every_width(cx: &mut TestAppContext) {
    let (_folder, root) = vault("---\nstatus: draft\n---\nText.\n");
    let views = [
        "All",
        "Boats in the harbour this winter",
        "Board",
        "Repairs",
    ];
    let list: String = views
        .iter()
        .map(|name| format!("  - type: table\n    name: {name}\n    order: [file.name, status]\n"))
        .collect();
    std::fs::write(root.join("Fleet.base"), format!("views:\n{list}")).unwrap();
    let parts = ["add-view", "search", "filter", "new-note"];
    for (language, ui_font_size) in [
        (Language::English, 13.),
        (Language::Norwegian, 13.),
        (Language::Norwegian, 20.),
    ] {
        let settings = Settings {
            language,
            ui_font_size,
            ..Default::default()
        };
        start(&settings, cx);
        let open = Open::with(&root, "Fleet.base", cx);
        let mut drawn = draw(&open, cx);
        drawn.simulate_resize(size(px(2400.), px(700.)));
        let long = draw(&open, cx).debug_bounds("base-view-1").unwrap();
        drawn.simulate_click(long.center(), Default::default());
        let mut narrowest = Pixels::MAX;
        let (mut beside, mut below) = (false, false);
        for width in (80..=1600).rev().step_by(37) {
            drawn.simulate_resize(size(px(width as f32), px(700.)));
            // The toolbar learns its width as it is drawn.
            draw(&open, cx).update(|window, cx| window.simulate_next_frame(cx));
            let mut drawn = draw(&open, cx);
            let bar = drawn.debug_bounds("base-toolbar").unwrap();
            // The pane gets no narrower with the window.
            if bar.size.width == narrowest {
                break;
            }
            narrowest = bar.size.width;
            let mut places: Vec<(String, Bounds<Pixels>)> = Vec::new();
            for part in parts {
                let place = drawn.debug_bounds(&*format!("base-{part}").leak());
                places.push((part.into(), place.unwrap()));
            }
            for part in ["view-0", "view-1", "view-2", "view-3", "more-views"] {
                if let Some(place) = drawn.debug_bounds(&*format!("base-{part}").leak()) {
                    places.push((part.into(), place));
                }
            }
            let at = format!("{language:?} {ui_font_size} {bar:?}: {places:#?}");
            // The view on show has a tab, with some of its name.
            let tab = places.iter().find(|(part, _)| part == "view-1").unwrap().1;
            assert!(tab.size.width > px(2.5 * ui_font_size), "{at}");
            let search = places[1].1;
            match search.top() < tab.bottom() {
                true => beside = true,
                // Its whole name shows as long as there is room for it.
                false => {
                    below = true;
                    let room = bar.size.width - px(16. * ui_font_size);
                    assert!(tab.size.width >= long.size.width.min(room), "{at}");
                }
            }
            for (ix, (part, place)) in places.iter().enumerate() {
                assert!(place.left() >= bar.left(), "{part} {at}");
                assert!(place.right() <= bar.right(), "{part} {at}");
                for (_, other) in &places[ix + 1..] {
                    assert!(!place.intersects(other), "{part} {at}");
                }
            }
        }
        assert!(beside && below && narrowest < px(100.), "{narrowest}");
    }
}

#[gpui_kit::test]
fn a_cell_that_was_not_saved_is_named_with_its_note(cx: &mut TestAppContext) {
    type Act = fn(&Open, &Path, &mut TestAppContext);
    let acts: [(&str, Act); 7] = [
        ("close the window", |open, _, cx| assert!(!closes(open, cx))),
        ("quit", |_, _, cx| {
            cx.update(|cx| cx.defer(crate::windows::quit))
        }),
        ("close the vault", |open, _, cx| {
            open.update(cx, |ws, window, cx| assert!(!ws.close_vault(window, cx)))
        }),
        ("open a vault", |open, root, cx| {
            open.update(cx, |ws, window, cx| {
                ws.open_path(root.join("Vault"), window, cx)
            })
        }),
        ("make a vault", |open, root, cx| {
            open.update(cx, |ws, window, cx| ws.prompt_new_vault(false, window, cx));
            let new = root.join("New");
            cx.simulate_new_path_selection(|_| Some(new.clone()));
            cx.run_until_parked();
            assert!(!new.exists());
        }),
        ("close the tab", |open, _, cx| {
            cx.simulate_keystrokes(open.record.window, "secondary-w")
        }),
        ("click the cross", |open, _, cx| click_the_cross(open, cx)),
    ];
    start(&in_view(ViewMode::Live), cx);
    for (shown, note, was, typed) in [
        ("Note.md", "Note.md", "one", "one more"),
        ("Fleet.base", "Boat.md", "draft", "draft more"),
        ("Report.md", "Boat.md", "draft", "draft more"),
    ] {
        for (name, act) in acts {
            let at = format!("{shown}: {name}");
            let (_folder, root) = vault_with_cells();
            let fleet = std::fs::read_to_string(root.join("Fleet.base")).unwrap();
            let report = format!("Before.\n\n```base\n{fleet}```\n");
            std::fs::write(root.join("Report.md"), report).unwrap();
            let open = Open::with(&root, note, cx);
            if shown != note {
                // The cell's note has a tab of its own, out of sight.
                open.update(cx, |ws, window, cx| {
                    ws.open_document(root.join(shown), window, cx)
                });
                draw(&open, cx);
                type_in_a_database(&open, cx);
            } else {
                type_in_a_table(&open, cx);
            }
            // Another program changes the row, and the app has not seen it.
            let before = std::fs::read_to_string(root.join(note)).unwrap();
            let theirs = before.replace(was, "theirs");
            std::fs::write(root.join(note), &theirs).unwrap();
            open.update(cx, |ws, _, cx| {
                ws.settings.language = Language::English;
                ws.note_problem("Something else", cx)
            });
            act(&open, &root, cx);
            cx.run_until_parked();
            let kept = format!("{note} changed on disk. “{typed}” was not saved.");
            assert_eq!(message(&open, cx).as_ref(), Some(&kept), "{at}");
            // A tab with nothing unsaved in it goes. The others stay.
            let asked = draw(&open, cx).update(|window, cx| window.has_active_dialog(cx));
            let closing = at.contains("the tab") || at.contains("cross");
            assert_eq!(asked, closing && shown == note, "{at}");
            let tabs = open.workspace.read_with(cx, |ws, _| ws.docs.len());
            let all = if shown == note { 1 } else { 2 };
            assert_eq!(tabs, all - usize::from(closing && shown != note), "{at}");
            assert_eq!(open.text(cx), before.replace(was, typed), "{at}");
            assert_eq!(std::fs::read_to_string(root.join(note)).unwrap(), theirs);
            if asked && name == "click the cross" {
                // Closed without saving: there is nothing more to say.
                cx.simulate_keystrokes(open.record.window, "enter");
                let tabs = open.workspace.read_with(cx, |ws, _| ws.docs.len());
                assert_eq!((tabs, message(&open, cx)), (0, None));
                super::close(open.record.window, cx);
                continue;
            }
            if asked {
                cx.simulate_keystrokes(open.record.window, "escape");
            }

            // The same once the app has seen the change, in Norwegian, and
            // when a sync service puts the file back before it changes again.
            open.update(cx, |ws, _, _| ws.settings.language = Language::Norwegian);
            let kept = format!("{note} ble endret på disken. «{typed}» ble ikke lagret.");
            open.doc.update(cx, |doc, _| doc.hold_autosave());
            for text in [&theirs, &before, &theirs] {
                open.update(cx, |ws, _, _| ws.clear_notes());
                write_outside(&open, &root.join(note), text, cx);
                if *text == theirs {
                    assert!(!closes(&open, cx), "{at}");
                    assert_eq!(message(&open, cx).as_ref(), Some(&kept), "{at}");
                }
            }
            // The other program takes its change back: the text is saved.
            std::fs::write(root.join(note), &before).unwrap();
            assert!(closes(&open, cx), "{at}");
            assert_eq!(
                std::fs::read_to_string(root.join(note)).unwrap(),
                before.replace(was, typed)
            );
            super::close(open.record.window, cx);
        }
    }
}

/// Another program writes a file, and the app hears of it.
fn write_outside(open: &Open, path: &Path, text: &str, cx: &mut TestAppContext) {
    std::fs::write(path, text).unwrap();
    let changed = Some(vec![path.to_owned()]);
    open.update(cx, |ws, _, cx| {
        ws.vault
            .update(cx, |_, cx| cx.emit(VaultEvent::Files { changed }))
    });
}

fn show(open: &Open, path: PathBuf, cx: &mut TestAppContext) {
    open.update(cx, |ws, window, cx| ws.open_document(path, window, cx));
    draw(open, cx);
}

/// A click on the cross of the tab in front.
fn click_the_cross(open: &Open, cx: &mut TestAppContext) {
    let tab = open
        .workspace
        .read_with(cx, |ws, _| ws.doc_tokens[ws.active.unwrap()].value());
    let mut drawn = draw(open, cx);
    let cross = drawn.debug_bounds(format!("close-tab-{tab}").leak());
    drawn.simulate_click(cross.unwrap().center(), Default::default());
}

#[gpui_kit::test]
fn a_database_that_closes_speaks_of_its_own_cells(cx: &mut TestAppContext) {
    start(&in_view(ViewMode::Live), cx);
    for act in ["keys", "cross", "enter"] {
        let (_folder, root) = vault_with_cells();
        let (note, boat) = (root.join("Note.md"), root.join("Boat.md"));
        let open = Open::new(&root, cx);
        // The first tab has a cell that can't be saved.
        type_in_a_table(&open, cx);
        let theirs = TABLE.replace("one", "theirs");
        std::fs::write(&note, &theirs).unwrap();
        assert!(!closes(&open, cx));
        show(&open, boat.clone(), cx);
        show(&open, root.join("Fleet.base"), cx);
        type_in_a_database(&open, cx);
        std::fs::write(&boat, BOAT.replace("draft", "theirs")).unwrap();
        if act == "enter" {
            cx.simulate_keystrokes(open.record.window, "enter");
        }
        match act {
            "cross" => click_the_cross(&open, cx),
            _ => cx.simulate_keystrokes(open.record.window, "secondary-w"),
        }
        let said = "Boat.md changed on disk. “draft more” was not saved.";
        assert_eq!(message(&open, cx).as_deref(), Some(said), "{act}");
        let tabs = open.workspace.read_with(cx, |ws, _| ws.docs.len());
        assert_eq!(tabs, 2, "{act}");
        assert_eq!(std::fs::read_to_string(&note).unwrap(), theirs, "{act}");
        super::close(open.record.window, cx);
    }
}

#[gpui_kit::test]
fn a_database_that_closes_writes_no_note_that_is_held_back(cx: &mut TestAppContext) {
    start(&in_view(ViewMode::Live), cx);
    for name in ["Note.md", "Boat.md"] {
        let (_folder, root) = vault_with_cells();
        let (held, fleet) = (root.join(name), root.join("Fleet.base"));
        let before = std::fs::read_to_string(&held).unwrap();
        let open = Open::with(&root, name, cx);
        if name == "Boat.md" {
            show(&open, fleet.clone(), cx);
            type_in_a_database(&open, cx);
        } else {
            type_in_a_table(&open, cx);
        }
        // A sync service writes another version, and takes it back.
        std::fs::write(&held, "Theirs.\n").unwrap();
        assert!(!closes(&open, cx));
        open.doc.update(cx, |doc, _| doc.hold_autosave());
        write_outside(&open, &held, &before, cx);
        let mine = open.text(cx);
        assert_ne!(mine, before);
        if name == "Note.md" {
            show(&open, fleet, cx);
            type_in_a_database(&open, cx);
        }
        cx.simulate_keystrokes(open.record.window, "secondary-w");
        assert_eq!(open.workspace.read_with(cx, |ws, _| ws.docs.len()), 1);
        assert_eq!(std::fs::read_to_string(&held).unwrap(), before, "{name}");
        if name == "Note.md" {
            let boat = std::fs::read_to_string(root.join("Boat.md")).unwrap();
            assert_eq!(boat, BOAT.replace("draft", "draft more"));
        }
        // The person saves it.
        cx.simulate_keystrokes(open.record.window, "secondary-s");
        assert_eq!(std::fs::read_to_string(&held).unwrap(), mine, "{name}");
        super::close(open.record.window, cx);
    }
}

#[gpui_kit::test]
fn what_is_said_of_cells_is_true_for_all_that_is_not_saved(cx: &mut TestAppContext) {
    let theirs = TABLE.replace("three", "theirs");
    let cell = "Note.md changed on disk. “one more” was not saved.";
    let more = "Note.md changed on disk. Your changes were not saved.";
    start(&in_view(ViewMode::Live), cx);
    let refused = |open: &Open, cx: &mut TestAppContext| {
        open.update(cx, |ws, _, _| ws.clear_notes());
        assert!(!closes(open, cx));
        message(open, cx).unwrap()
    };
    let typed = |root: &Path, cx: &mut TestAppContext| {
        let open = Open::new(root, cx);
        type_in_a_table(&open, cx);
        open
    };

    // Two cells of a note.
    let (_folder, root) = vault_with_cells();
    let open = typed(&root, cx);
    let window = open.record.window;
    std::fs::write(root.join("Note.md"), &theirs).unwrap();
    cx.simulate_keystrokes(window, "tab end");
    cx.simulate_input(window, " also");
    assert_eq!(refused(&open, cx), more);
    assert!(open.text(cx).contains("one more") && open.text(cx).contains("two also"));
    super::close(window, cx);

    // A cell in each of two notes, and then a note that has no file yet.
    let (_folder, root) = vault_with_cells();
    let open = typed(&root, cx);
    std::fs::write(root.join("Note.md"), &theirs).unwrap();
    show(&open, root.join("Boat.md"), cx);
    show(&open, root.join("Fleet.base"), cx);
    type_in_a_database(&open, cx);
    std::fs::write(root.join("Boat.md"), "Theirs.\n").unwrap();
    let both = format!("{cell} Boat.md changed on disk. “draft more” was not saved.");
    assert_eq!(refused(&open, cx), both);
    open.update(cx, |ws, window, cx| {
        let note = crate::document::InitialDocument::default();
        ws.attach_document(note, false, window, cx);
        let new = ws.active_doc().unwrap().clone();
        new.update(cx, |doc, cx| doc.append_line("New.", window, cx));
    });
    let all = "Could not save before closing. Your changes are still open. \
               Not saved: Note.md, Boat.md, Untitled.";
    assert_eq!(refused(&open, cx), all);
    super::close(open.record.window, cx);

    // The cell is undone, and something else is written.
    let (_folder, root) = vault_with_cells();
    let open = typed(&root, cx);
    std::fs::write(root.join("Note.md"), &theirs).unwrap();
    assert_eq!(refused(&open, cx), cell);
    let window = open.record.window;
    open.update(cx, |ws, window, cx| {
        ws.on_view_source(&super::super::ViewSource, window, cx)
    });
    open.update(cx, |_, window, cx| {
        let editor = open.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx))
    });
    cx.simulate_keystrokes(window, "secondary-z");
    assert_eq!(open.text(cx), TABLE);
    cx.simulate_input(window, "New. ");
    assert_eq!(refused(&open, cx), more);
}

#[gpui_kit::test]
fn a_link_to_a_block_is_not_offered_a_sign_in_code_or_a_formula(cx: &mut TestAppContext) {
    let note = "- ```\n  a ^1\n  ```\n\n$$\nx ^2\n$$\n\nText ^id\n\n";
    let (_folder, root) = vault(note);
    start(&in_view(ViewMode::Source), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    open.update(cx, |_, window, cx| {
        let editor = open.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx))
    });
    for _ in note.lines() {
        cx.simulate_keystrokes(window, "down");
    }
    cx.simulate_input(window, "[[#^");
    cx.simulate_keystrokes(window, "enter");
    assert_eq!(open.text(cx), format!("{note}[[#^id]]"));
}

#[gpui_kit::test]
fn a_block_after_code_keeps_its_id_in_every_link(cx: &mut TestAppContext) {
    use crate::note_composer::ExtractBehavior;
    start(&in_view(ViewMode::Source), cx);
    for code in [
        "```md\n> ```js\n> x\n> ```\n```",
        "- ``` starts code\n- next",
        "- ```\n  x\n  ```",
        "````md\n```\nx\n````",
    ] {
        let note = format!("{code}\n\n## Part\n\nMiddle ^mid\n\n## Next\n\nLast.\n");
        let (_folder, root) = vault(&note);
        std::fs::write(root.join("Other.md"), "See [[Note#^mid]].\n").unwrap();
        let open = Open::new(&root, cx);
        let window = open.record.window;
        open.doc.update(cx, |doc, _| doc.hold_autosave());
        let go = |line: &str, cx: &mut TestAppContext| {
            let line = note.lines().position(|text| text == line).unwrap() + 1;
            open.update(cx, |_, window, cx| {
                window.activate_window();
                let editor = open.doc.read(cx).editor.clone();
                editor.update(cx, |editor, cx| editor.focus(window, cx));
                open.doc
                    .update(cx, |doc, cx| doc.jump_to_line(line, window, cx));
            });
        };
        // Copy link to block.
        go("Middle ^mid", cx);
        cx.dispatch_action(window, crate::actions::CopyBlockLink);
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some("[[Note#^mid]]"), "{code}");
        assert_eq!(open.text(cx), note);
        // Written by hand.
        go("Last.", cx);
        cx.simulate_keystrokes(window, "end");
        cx.simulate_input(window, " [[#^mi");
        cx.simulate_keystrokes(window, "enter");
        assert_eq!(
            open.text(cx),
            note.replace("Last.", "Last. [[#^mid]]"),
            "{code}"
        );
        cx.simulate_keystrokes(window, "secondary-s");
        // Extract this heading.
        go("## Part", cx);
        open.update(cx, |ws, window, cx| {
            ws.settings.extract_behavior = ExtractBehavior::Link;
            ws.show_extract_heading_dialog(window, cx);
        });
        cx.simulate_input(window, "New");
        cx.simulate_keystrokes(window, "enter");
        let made = std::fs::read_to_string(root.join("New.md")).unwrap();
        assert!(made.contains("Middle ^mid"), "{code} {made}");
        super::close(window, cx);
    }
}

#[gpui_kit::test]
fn words_beside_an_icon_have_the_size_of_their_row(cx: &mut TestAppContext) {
    let (_folder, root) = vault("[[Gone]]\n");
    std::fs::create_dir(root.join("Inbox")).unwrap();
    for name in ["A", "B", "Inbox/C", "Inbox/D", "Inbox/E"] {
        let text = if name.len() == 1 { "[[Note]]\n" } else { "" };
        std::fs::write(root.join(format!("{name}.md")), text).unwrap();
    }
    for ui_font_size in [13., 16., 20.] {
        let settings = Settings {
            ui_font_size,
            ..in_view(ViewMode::Live)
        };
        start(&settings, cx);
        let open = Open::new(&root, cx);
        open.update(cx, |ws, _, cx| {
            ws.reminders_due = 4;
            cx.notify();
        });
        draw(&open, cx).simulate_resize(size(px(1600.), px(800.)));
        let mut drawn = draw(&open, cx);
        for words in ["1 missing link", "2", "3", "Reminders · 4"] {
            let selector = Box::leak(format!("figure-{words}").into_boxed_str());
            let drawn = drawn.debug_bounds(selector).expect(words).size.height;
            // A line in a button is a quarter higher than its text.
            let caption = px((ui_font_size - 2.) * 1.25);
            assert!((drawn - caption).abs() < px(1.), "{words}: {drawn:?}");
        }
        let reader = ScreenReader::start(open.record.window, cx);
        let named = |name: &str, cx: &mut TestAppContext| {
            let mut names = reader.names(Role::Button, cx).into_iter();
            assert!(names.any(|button| button.starts_with(name)), "{name}");
        };
        named("Inbox · 3", cx);
        named("Reminders · 4", cx);
        close(open.record.window, cx);
    }
}
