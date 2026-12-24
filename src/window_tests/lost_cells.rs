//! Another program takes the cell away while someone writes in it. The next
//! keys were meant for the cell, so they must not end up in the note.
use super::{
    close, in_view, live, message, save_outside, start, type_in_a_database, vault, Board, Open,
    TableCell, BOAT,
};
use crate::actions::RunPaletteCommand;
use crate::settings::{Settings, ViewMode};
use crate::table_edit::Step;
use crate::vault::VaultEvent;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    point, px, size, AppContext as _, ClipboardItem, KeyBinding, MouseButton, MouseDownEvent,
    ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

const NOTE: &str =
    "Above.\n\n| A | B |\n| --- | --- |\n| one | two |\n| three | four |\n\n- [ ] Below.\n";

/// The caret in the first line of a note in Live, where a note just opened has
/// none.
fn place_caret(open: &Open, cx: &mut TestAppContext) {
    if open.workspace.read_with(cx, |ws, _| ws.settings.view_mode) == ViewMode::Live {
        let live = live(open, cx);
        open.update(cx, |_, window, cx| {
            live.update(cx, |live, cx| live.focus_block_for_line(1, window, cx))
        });
    }
}

/// Writes in the cell on `row`, the way someone does who wrote in another one
/// before and left it with Escape.
fn type_in_row(open: &Open, row: usize, text: &str, cx: &mut TestAppContext) {
    let path = open.doc.read_with(cx, |doc, _| doc.path.clone());
    open.update(cx, |ws, window, cx| {
        window.activate_window();
        let cell = TableCell {
            path: Some(path),
            start: 3,
            end: 6,
            cols: 2,
            row,
            col: 0,
            live: ws.settings.view_mode == ViewMode::Live,
        };
        ws.begin_table_cell(cell, window, cx);
    });
    cx.simulate_keystrokes(open.record.window, "end");
    cx.simulate_input(open.record.window, text);
}

/// Everything that is typed in a cell: letters, a dead key and what comes of
/// it, the keys that leave a cell, paste, undo and the marks for italic.
fn go_on_typing(open: &Open, cx: &mut TestAppContext) {
    let window = open.record.window;
    cx.write_to_clipboard(ClipboardItem::new_string("pasted".into()));
    cx.simulate_input(window, " def dd x ø's");
    cx.simulate_keystrokes(window, "]->¨ o->ö ( -");
    cx.simulate_keystrokes(window, "enter shift-enter backspace delete space");
    cx.simulate_keystrokes(window, "tab x space enter shift-tab x space enter");
    cx.simulate_keystrokes(window, "tab tab tab tab tab tab x left up down x");
    cx.simulate_keystrokes(window, "secondary-v secondary-x secondary-z secondary-i");
    cx.simulate_keystrokes(window, "secondary-enter alt-down secondary-d secondary-/");
    cx.simulate_input(window, "ghi");
}

/// Someone writes `typed` in `row`. The note's own caret stands in its first
/// line, and an `!` was written in the other row first.
fn write_in_row(open: &Open, row: usize, typed: &str, cx: &mut TestAppContext) {
    place_caret(open, cx);
    type_in_row(open, 3 - row, "!", cx);
    cx.simulate_keystrokes(open.record.window, "enter escape escape secondary-s");
    type_in_row(open, row, typed, cx);
}

/// The same in the first row, which another program then changes.
fn lose_the_row(open: &Open, root: &Path, cx: &mut TestAppContext) -> String {
    write_in_row(open, 1, "sixty", cx);
    let theirs = NOTE.replace("three", "three!").replace("one", "theirs");
    save_outside(open, root, &theirs, cx);
    theirs
}

/// How the app hears that another program saved a file.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Heard {
    /// The note is read again before the window draws.
    Before,
    /// Only the file changes, and the app finds that as the window draws.
    Drawing,
    /// The same, with the other program's window in front of this one.
    Behind,
}

const HEARD: [Heard; 3] = [Heard::Before, Heard::Drawing, Heard::Behind];

/// Another program writes to `name`, or deletes it.
fn change_outside(
    open: &Open,
    root: &Path,
    (name, text): (&str, Option<&str>),
    heard: Heard,
    cx: &mut TestAppContext,
) {
    if heard == Heard::Behind {
        VisualTestContext::from_window(open.record.window, cx).deactivate_window();
    }
    match text {
        Some(text) if name == "Note.md" && heard == Heard::Before => {
            save_outside(open, root, text, cx)
        }
        Some(text) => std::fs::write(root.join(name), text).unwrap(),
        None => {
            std::fs::remove_file(root.join(name)).unwrap();
            open.update(cx, |ws, _, cx| {
                ws.vault.update(cx, |vault, cx| vault.refresh(cx))
            });
        }
    }
    let changed = Some(vec![root.join(name)]);
    open.update(cx, |ws, _, cx| {
        ws.vault
            .update(cx, |_, cx| cx.emit(VaultEvent::Files { changed }))
    });
    open.update(cx, |_, window, _| window.activate_window());
}

const NOT_SHOWN: &str = "The open cell is no longer shown.";

fn resting(open: &Open, cx: &mut TestAppContext) -> bool {
    open.update(cx, |ws, window, _| ws.resting.is_focused(window))
}

fn dialog(open: &Open, cx: &mut TestAppContext) -> bool {
    open.update(cx, |_, window, cx| window.has_active_dialog(cx))
}

fn files(root: &Path) -> Vec<String> {
    let mut names = std::fs::read_dir(root)
        .unwrap()
        .map(|file| file.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.'))
        .collect::<Vec<_>>();
    names.sort();
    names
}

/// The keyboard is in the note again: a letter changes it.
fn writes(open: &Open, cx: &mut TestAppContext) -> bool {
    let before = open.text(cx);
    cx.simulate_input(open.record.window, "Q");
    open.text(cx) != before
}

#[gpui_kit::test]
fn what_is_typed_after_a_table_cell_went_away_goes_nowhere(cx: &mut TestAppContext) {
    fn without(note: &str, rows: &[&str]) -> String {
        note.split_inclusive('\n')
            .filter(|line| !rows.iter().any(|row| line.starts_with(row)))
            .collect()
    }
    // What another program does, the row someone writes in, and what they
    // typed. Only a table that is still there has a place for it.
    type Change = fn(&str) -> String;
    let cases: [(&str, usize, &str, Change); 8] = [
        ("the row changed", 1, "sixty", |note| {
            note.replace("one", "theirs")
        }),
        ("nothing was typed", 1, "", |note| {
            note.replace("one", "theirs")
        }),
        ("the row is gone", 1, "sixty", |note| {
            without(note, &["| one"])
        }),
        ("the last row is gone", 2, "sixty", |note| {
            without(note, &["| three"])
        }),
        ("every row is gone", 2, "sixty", |note| {
            without(note, &["| one", "| three"])
        }),
        ("the table is gone", 1, "sixty", |note| {
            without(note, &["|"])
        }),
        ("the table is code", 1, "sixty", |note| {
            note.replace("| A |", "```\n| A |")
                .replace("\n\n- [", "\n```\n\n- [")
        }),
        ("out of view", 1, "sixty", |note| {
            format!("{}{note}", "Line.\n\n".repeat(20))
        }),
    ];
    let mut wrong = Vec::new();
    for (view_mode, vim_mode) in [
        (ViewMode::Live, false),
        (ViewMode::Split, false),
        (ViewMode::Split, true),
        (ViewMode::Preview, false),
    ] {
        for (name, row, typed, change) in cases {
            for heard in HEARD {
                let (_folder, root) = vault(NOTE);
                let settings = Settings {
                    vim_mode,
                    ..in_view(view_mode)
                };
                start(&settings, cx);
                let open = Open::new(&root, cx);
                let window = open.record.window;
                VisualTestContext::from_window(window, cx)
                    .simulate_resize(size(px(1000.), px(600.)));
                write_in_row(&open, row, typed, cx);
                let theirs = change(&open.text(cx));
                change_outside(&open, &root, ("Note.md", Some(&theirs)), heard, cx);

                let word = ["one", "three"][row - 1];
                let (mut says, mut note) = ("The table row changed in Note.md.".into(), theirs);
                if name == "out of view" {
                    says = NOT_SHOWN.to_string();
                    note = note.replace(word, &format!("{word}{typed}"));
                } else if !typed.is_empty() {
                    says += &format!(" “{word}{typed}” was not saved.");
                }
                // Live draws the whole note, and the cell is open still.
                let open_still = view_mode == ViewMode::Live && name == "out of view";
                let said = message(&open, cx);
                let rests = resting(&open, cx);
                if open_still {
                    cx.simulate_input(window, "!");
                    note = note.replace("sixty", "sixty!");
                } else {
                    go_on_typing(&open, cx);
                }
                let tabs = open.workspace.read_with(cx, |ws, _| ws.docs.len());
                let quiet = !dialog(&open, cx) && tabs == 1 && files(&root) == ["Note.md"];
                cx.simulate_keystrokes(window, "secondary-s");
                let saved = std::fs::read_to_string(root.join("Note.md")).unwrap();
                if said != (!open_still).then_some(says)
                    || rests == open_still
                    || !quiet
                    || [open.text(cx), saved].iter().any(|text| *text != note)
                {
                    let text = open.text(cx);
                    wrong.push((view_mode, vim_mode, name, heard, said, rests, text));
                }
                close(window, cx);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Scrolls a long note until its table is out of view.
fn scroll_away(open: &Open, cx: &mut TestAppContext) {
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    drawn.simulate_resize(size(px(1000.), px(600.)));
    for _ in 0..20 {
        drawn.simulate_event(ScrollEvent {
            position: point(px(800.), px(400.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-200.))),
            ..Default::default()
        });
    }
}

/// The table is scrolled away, and its row is there still.
#[gpui_kit::test]
fn a_table_cell_scrolled_out_of_view_is_written(cx: &mut TestAppContext) {
    for view_mode in [ViewMode::Live, ViewMode::Split, ViewMode::Preview] {
        let note = format!("{NOTE}{}", "\nLine.\n".repeat(200));
        let (_folder, root) = vault(&note);
        start(&in_view(view_mode), cx);
        let open = Open::new(&root, cx);
        write_in_row(&open, 1, "sixty", cx);
        scroll_away(&open, cx);
        let note = note.replace("three", "three!").replace("one", "onesixty");
        if resting(&open, cx) {
            assert_eq!(message(&open, cx).as_deref(), Some(NOT_SHOWN));
            assert_eq!(open.text(cx), note, "{view_mode:?}");
            go_on_typing(&open, cx);
        } else {
            assert_eq!(view_mode, ViewMode::Live);
        }
        cx.simulate_keystrokes(open.record.window, "secondary-s");
        let saved = std::fs::read_to_string(root.join("Note.md")).unwrap();
        assert_eq!(saved, note, "{view_mode:?}");
    }
}

/// Closes the open card with a click, and says what is open after it.
fn close_card(open: &Open, cx: &mut TestAppContext) -> Option<String> {
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let card = drawn.debug_bounds("status-message").unwrap();
    drawn.simulate_click(card.center(), Default::default());
    message(open, cx)
}

/// Words that were not saved stand in their card only, so it is there still
/// when one that says less is closed. So is the card about a save that waits.
#[gpui_kit::test]
fn a_card_that_says_less_closes_none_that_says_more(cx: &mut TestAppContext) {
    const LOST: &str = "The table row changed in Note.md. “onesixty” was not saved.";
    const PAUSED: &str = "Saving paused. Check the file or save a copy.";
    let long = format!("{NOTE}{}", "\nLine.\n".repeat(200));
    for view_mode in [ViewMode::Live, ViewMode::Split, ViewMode::Preview] {
        for (says, then) in [
            (LOST, "The table row changed in Note.md."),
            (LOST, NOT_SHOWN),
            (PAUSED, NOT_SHOWN),
        ] {
            // Live draws the whole note, and keeps the cell.
            if view_mode == ViewMode::Live && then == NOT_SHOWN {
                continue;
            }
            let (_folder, root) = vault(&long);
            start(&in_view(view_mode), cx);
            let open = Open::new(&root, cx);
            let theirs = long.replace("one", "theirs");
            let file = ("Note.md", Some(&*theirs));
            if says == LOST {
                type_in_row(&open, 1, "sixty", cx);
                change_outside(&open, &root, file, Heard::Drawing, cx);
            } else {
                open.type_text("Mine. ", cx);
                std::fs::write(root.join("Note.md"), &theirs).unwrap();
                cx.simulate_keystrokes(open.record.window, "secondary-s");
            }
            assert_eq!(message(&open, cx).as_deref(), Some(says), "{view_mode:?}");

            // Another cell goes away, with nothing typed in it.
            type_in_row(&open, 2, "", cx);
            if then == NOT_SHOWN {
                scroll_away(&open, cx);
            } else {
                let again = theirs.replace("three", "again");
                let file = ("Note.md", Some(&*again));
                change_outside(&open, &root, file, Heard::Drawing, cx);
            }
            assert_eq!(message(&open, cx).as_deref(), Some(then), "{view_mode:?}");
            assert_eq!(close_card(&open, cx).as_deref(), Some(says));
            assert_eq!(close_card(&open, cx), None, "{view_mode:?}: {says}");
        }
    }
}

#[gpui_kit::test]
fn escape_or_a_click_says_where_to_write_next(cx: &mut TestAppContext) {
    for (view_mode, click) in [
        (ViewMode::Live, false),
        (ViewMode::Live, true),
        (ViewMode::Split, false),
    ] {
        let (_folder, root) = vault(NOTE);
        start(&in_view(view_mode), cx);
        let open = Open::new(&root, cx);
        lose_the_row(&open, &root, cx);
        // Nothing gives the keyboard back on its own.
        save_outside(&open, &root, &NOTE.replace("one", "again"), cx);
        cx.executor().advance_clock(Duration::from_secs(3));
        cx.run_until_parked();
        let mut drawn = VisualTestContext::from_window(open.record.window, cx);
        drawn.deactivate_window();
        open.update(cx, |_, window, _| window.activate_window());
        assert!(!writes(&open, cx), "{view_mode:?}");

        if click {
            let column = drawn.debug_bounds("live-column").unwrap();
            drawn.simulate_click(column.origin + point(px(30.), px(30.)), Default::default());
        } else {
            cx.simulate_keystrokes(open.record.window, "escape");
        }
        assert!(writes(&open, cx), "{view_mode:?}, click: {click}");
    }
}

#[gpui_kit::test]
fn the_shortcuts_work_where_the_keyboard_rests(cx: &mut TestAppContext) {
    for view_mode in [ViewMode::Live, ViewMode::Split, ViewMode::Preview] {
        let (_folder, root) = vault(NOTE);
        std::fs::write(root.join("Other.md"), "Other.\n").unwrap();
        start(&in_view(view_mode), cx);
        let other = Open::with(&root, "Other.md", cx);
        let window = other.record.window;
        place_caret(&other, cx);
        other.update(cx, |ws, window, cx| {
            ws.open_document(root.join("Note.md"), window, cx)
        });
        let doc = other
            .workspace
            .read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
        let open = Open {
            record: other.record.clone(),
            workspace: other.workspace.clone(),
            doc,
        };
        let theirs = lose_the_row(&open, &root, cx);

        for open_dialog in ["secondary-k", "secondary-p", "secondary-shift-f"] {
            cx.simulate_keystrokes(window, open_dialog);
            assert!(dialog(&open, cx), "{view_mode:?}: {open_dialog}");
            open.update(cx, |ws, window, cx| {
                window.close_dialog(cx);
                ws.rest_keyboard(window, cx);
            });
        }
        cx.simulate_keystrokes(window, "secondary-f");
        let finds = open.workspace.read_with(cx, |ws, _| ws.note_find.is_some());
        assert!(finds, "{view_mode:?}");
        cx.simulate_keystrokes(window, "escape");
        open.update(cx, |ws, window, cx| ws.rest_keyboard(window, cx));
        cx.simulate_keystrokes(window, "secondary-i");
        assert_eq!(
            message(&open, cx).as_deref(),
            Some("Click in the text first.")
        );
        assert_eq!(open.text(cx), theirs, "{view_mode:?}");

        open.type_text("Mine. ", cx);
        cx.simulate_keystrokes(window, "secondary-s");
        let saved = std::fs::read_to_string(root.join("Note.md")).unwrap();
        assert!(saved.contains("Mine. "), "{view_mode:?}: {saved}");

        // The next note gets the keyboard, as it does from any other place.
        cx.simulate_keystrokes(window, "secondary-w");
        other.workspace.read_with(cx, |ws, _| {
            assert_eq!(ws.active_doc(), Some(&other.doc), "{view_mode:?}")
        });
        if view_mode != ViewMode::Preview {
            assert!(writes(&other, cx), "{view_mode:?}");
        }
    }
}

/// The note's own caret is above the table, or above the database. Every
/// command that writes there waits, by the keys it has or by those someone
/// gave it, also while a cell is open.
#[gpui_kit::test]
fn nothing_is_written_at_a_caret_the_keyboard_has_left(cx: &mut TestAppContext) {
    const ASKS: &str = "Click in the text first.";
    let own = |id: &str| RunPaletteCommand { id: id.into() };
    let keys = [
        "secondary-i",
        "secondary-d",
        "secondary-/",
        "secondary-shift-k",
        "secondary-enter",
        "alt-up",
        "alt-down",
        "f7",
    ];
    for view_mode in [ViewMode::Live, ViewMode::Split, ViewMode::Preview] {
        for place in ["at rest", "in a table", "in a database"] {
            let (_folder, root, open) = if place == "in a database" {
                write_in_the_fleet(view_mode, cx)
            } else {
                let (folder, root) = vault(NOTE);
                start(&in_view(view_mode), cx);
                let open = Open::new(&root, cx);
                match place {
                    "at rest" => _ = lose_the_row(&open, &root, cx),
                    _ => write_in_row(&open, 1, " more", cx),
                }
                (folder, root, open)
            };
            let window = open.record.window;
            cx.update(|cx| cx.bind_keys([KeyBinding::new("f7", own("toggle_bold"), None)]));
            let note = open.text(cx);
            let waits = |did: &str, cx: &mut TestAppContext| {
                let said = message(&open, cx);
                assert_eq!(said.as_deref(), Some(ASKS), "{view_mode:?} {place}: {did}");
                assert_eq!(open.text(cx), note, "{view_mode:?} {place}: {did}");
                open.update(cx, |ws, _, _| ws.clear_notes());
            };
            for key in keys {
                cx.simulate_keystrokes(window, key);
                waits(key, cx);
            }
            let commands = crate::hotkeys::commands();
            for id in commands.iter().map(|command| command.id) {
                if crate::hotkeys::writes_at_caret(id) {
                    let action = crate::hotkeys::action(id).unwrap();
                    open.update(cx, |_, window, cx| window.dispatch_action(action, cx));
                    waits(id, cx);
                }
            }
            open.update(cx, |_, window, cx| {
                window.dispatch_action(Box::new(own("copy_link")), cx)
            });
            assert_eq!(message(&open, cx).as_deref(), Some("Copied [[Note]]"));

            // The cell has the keyboard still, and its own undo.
            open.update(cx, |ws, _, _| ws.clear_notes());
            cx.simulate_keystrokes(window, "secondary-z");
            let asks = (place == "at rest").then_some(ASKS);
            assert_eq!(message(&open, cx).as_deref(), asks);
            assert_eq!(open.text(cx), note);
            cx.simulate_keystrokes(window, "secondary-a");
            cx.simulate_input(window, "mine");
            cx.simulate_keystrokes(window, "enter");
            let boat = std::fs::read_to_string(root.join("Boat.md")).ok();
            match place {
                "at rest" => assert_eq!(open.text(cx), note),
                "in a table" => assert_eq!(open.text(cx), note.replace("one", "mine")),
                _ => assert_eq!(boat, Some(BOAT.replace("draft", "mine"))),
            }
            close(window, cx);
        }
    }
}

#[gpui_kit::test]
fn a_cell_that_cannot_be_written_opens_no_other_cell(cx: &mut TestAppContext) {
    let (_folder, root) = vault(NOTE);
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    type_in_row(&open, 1, "sixty", cx);
    let theirs = NOTE.replace("one", "theirs");
    open.update(cx, |ws, window, cx| {
        let editor = open.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| {
            editor.set_value(theirs.clone(), window, cx)
        });
        ws.leave_table_cell(Step::Down, window, cx);
    });
    cx.simulate_input(open.record.window, "def");
    cx.simulate_keystrokes(open.record.window, "enter");
    assert_eq!(
        message(&open, cx).as_deref(),
        Some("The table row changed in Note.md. “onesixty” was not saved.")
    );
    assert_eq!(open.text(cx), theirs);
}

#[gpui_kit::test]
fn escape_in_a_cell_goes_back_to_the_note(cx: &mut TestAppContext) {
    for view_mode in [ViewMode::Live, ViewMode::Split] {
        let (_folder, root) = vault(NOTE);
        start(&in_view(view_mode), cx);
        let open = Open::new(&root, cx);
        place_caret(&open, cx);
        type_in_row(&open, 2, "!", cx);
        cx.simulate_keystrokes(open.record.window, "enter escape");
        type_in_row(&open, 1, "sixty", cx);
        cx.simulate_keystrokes(open.record.window, "escape");
        assert_eq!(open.text(cx), NOTE.replace("three", "three!"));
        assert!(writes(&open, cx), "{view_mode:?}");
    }
}

const FLEET: &str = "Above.\n\n```base\nfilters:\n  and:\n    - status == \"draft\"\n\
                     views:\n  - type: table\n    name: All\n    order: [file.name, status]\n\
                     ```\n\nBelow.\n";

/// A note that shows a database of one other note, with the note's caret in
/// its first line and ` more` typed in the database's cell.
fn write_in_the_fleet(
    view_mode: ViewMode,
    cx: &mut TestAppContext,
) -> (tempfile::TempDir, PathBuf, Open) {
    let (folder, root) = vault(FLEET);
    std::fs::write(root.join("Boat.md"), BOAT).unwrap();
    start(&in_view(view_mode), cx);
    let open = Open::new(&root, cx);
    place_caret(&open, cx);
    type_in_a_database(&open, cx);
    (folder, root, open)
}

#[gpui_kit::test]
fn what_is_typed_after_a_database_cell_went_away_goes_nowhere(cx: &mut TestAppContext) {
    let done = BOAT.replace("draft", "done");
    let fleet = FLEET.replace("name: All", "name: Fleet");
    let below = format!("{}{FLEET}", "Line.\n\n".repeat(20));
    let changed = "status changed in Boat.md. “draft more” was not saved.";
    let deleted = "Boat.md was moved or deleted. “draft more” was not saved.";
    // What another program does to which file, and why the cell can't be
    // written. Without a reason it is, since its row is still there.
    let cases = [
        ("out of the view", ("Boat.md", Some(&*done)), Some(changed)),
        ("deleted", ("Boat.md", None), Some(deleted)),
        ("another definition", ("Note.md", Some(&*fleet)), None),
        ("no database", ("Note.md", Some("Above.\n\nBelow.\n")), None),
        ("far below", ("Note.md", Some(&*below)), None),
    ];
    let mut wrong = Vec::new();
    for view_mode in [ViewMode::Live, ViewMode::Split, ViewMode::Preview] {
        for (name, change, reason) in cases {
            for heard in HEARD {
                let (_folder, root, open) = write_in_the_fleet(view_mode, cx);
                let window = open.record.window;
                VisualTestContext::from_window(window, cx)
                    .simulate_resize(size(px(1000.), px(600.)));
                change_outside(&open, &root, change, heard, cx);
                // Live draws the whole note, and the cell is open still.
                let open_still = view_mode == ViewMode::Live && name == "far below";
                let (said, rests) = (message(&open, cx), resting(&open, cx));
                let mut more = "draft more".to_string();
                if open_still {
                    cx.simulate_input(window, "!");
                    more += "!";
                } else {
                    go_on_typing(&open, cx);
                }
                let quiet = !dialog(&open, cx);
                // A window behind another hears that the field is gone, but
                // not that it lost the keyboard: the cell waits for a save.
                let behind = heard == Heard::Behind;
                let says = reason.filter(|_| !behind).unwrap_or(NOT_SHOWN);
                cx.simulate_keystrokes(window, "secondary-s");
                let (now, note) = (message(&open, cx), open.text(cx));
                let boat = std::fs::read_to_string(root.join("Boat.md")).ok();
                let theirs = match change {
                    ("Note.md", Some(text)) => (text, Some(BOAT.replace("draft", &more))),
                    (_, boat) => (FLEET, boat.map(str::to_owned)),
                };
                if said.as_deref() != (!open_still).then_some(says)
                    || rests == open_still
                    || !quiet
                    || reason.is_some() && now.as_deref() != reason
                    || (note.as_str(), boat.clone()) != theirs
                {
                    wrong.push((view_mode, name, heard, said, rests, now, note, boat));
                }
                close(window, cx);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[gpui_kit::test]
fn a_database_cell_that_cannot_be_written_gives_no_note_the_keyboard(cx: &mut TestAppContext) {
    for view_mode in [ViewMode::Live, ViewMode::Split, ViewMode::Preview] {
        let (_folder, root, open) = write_in_the_fleet(view_mode, cx);
        let done = BOAT.replace("draft", "done");
        std::fs::write(root.join("Boat.md"), &done).unwrap();
        cx.simulate_keystrokes(open.record.window, "enter");
        let says = "status changed in Boat.md. “draft more” was not saved.";
        assert_eq!(message(&open, cx).as_deref(), Some(says));
        go_on_typing(&open, cx);
        assert_eq!(open.text(cx), FLEET, "{view_mode:?}");
        let boat = std::fs::read_to_string(root.join("Boat.md")).unwrap();
        assert_eq!(boat, done, "{view_mode:?}");
    }
}

#[gpui_kit::test]
fn closing_the_tab_of_an_open_cell_goes_to_the_next_note(cx: &mut TestAppContext) {
    for (view_mode, note) in [
        (ViewMode::Live, FLEET),
        (ViewMode::Split, FLEET),
        (ViewMode::Live, NOTE),
        (ViewMode::Split, NOTE),
    ] {
        let (_folder, root) = vault(note);
        std::fs::write(root.join("Boat.md"), BOAT).unwrap();
        std::fs::write(root.join("Other.md"), "Other.\n").unwrap();
        start(&in_view(view_mode), cx);
        let open = Open::with(&root, "Other.md", cx);
        place_caret(&open, cx);
        open.update(cx, |ws, window, cx| {
            ws.open_document(root.join("Note.md"), window, cx)
        });
        write_in_a_cell(&open, cx);
        cx.simulate_keystrokes(open.record.window, "secondary-w");
        assert!(writes(&open, cx), "{view_mode:?}");
        assert_eq!(message(&open, cx), None, "{view_mode:?}");
    }
}

/// The note in front in the same window.
fn in_front(open: &Open, cx: &mut TestAppContext) -> Open {
    let doc = open
        .workspace
        .read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
    Open {
        record: open.record.clone(),
        workspace: open.workspace.clone(),
        doc,
    }
}

/// Types ` more` in the note in front: in its database, or in its table.
fn write_in_a_cell(open: &Open, cx: &mut TestAppContext) {
    let open = in_front(open, cx);
    match open.text(cx) == NOTE {
        true => type_in_row(&open, 1, " more", cx),
        false => type_in_a_database(&open, cx),
    }
}

/// The keyboard waits only when a cell went away by itself.
#[gpui_kit::test]
fn what_someone_does_themselves_leaves_no_keyboard_behind(cx: &mut TestAppContext) {
    type Act = fn(&Open, &Path, &mut TestAppContext);
    let acts: [(&str, Act); 8] = [
        ("Source", |open, _, cx| {
            cx.simulate_keystrokes(open.record.window, "secondary-2")
        }),
        ("Preview", |open, _, cx| {
            cx.simulate_keystrokes(open.record.window, "secondary-e")
        }),
        ("the palette and back", |open, _, cx| {
            cx.simulate_keystrokes(open.record.window, "secondary-k escape")
        }),
        ("the next tab", |open, _, cx| {
            cx.simulate_keystrokes(open.record.window, "ctrl-tab")
        }),
        ("close the tab", |open, _, cx| {
            cx.simulate_keystrokes(open.record.window, "secondary-w")
        }),
        ("move the tab", |open, _, cx| {
            let id = open.record.id;
            cx.update(|cx| crate::windows::move_tab_to_new_window(id, None, cx));
            cx.run_until_parked();
        }),
        ("save a copy", |open, root, cx| {
            open.update(cx, |ws, window, cx| {
                ws.on_save_as(&crate::actions::SaveFileAs, window, cx)
            });
            cx.simulate_new_path_selection(|_| Some(root.join("New.md")));
        }),
        ("close the folder", |open, _, cx| {
            cx.dispatch_action(open.record.window, crate::actions::CloseFolder)
        }),
    ];
    let mut left = Vec::new();
    for note in [FLEET, NOTE] {
        for view_mode in [ViewMode::Live, ViewMode::Split] {
            for (name, act) in acts {
                let (_folder, root) = vault(note);
                std::fs::write(root.join("Boat.md"), BOAT).unwrap();
                start(&in_view(view_mode), cx);
                let open = Open::new(&root, cx);
                place_caret(&open, cx);
                write_in_a_cell(&open, cx);
                act(&open, &root, cx);
                for _ in 0..3 {
                    cx.run_until_parked();
                    open.update(cx, |_, window, _| window.refresh());
                }
                let said = message(&open, cx);
                if resting(&open, cx) || said.as_deref() == Some(NOT_SHOWN) {
                    left.push((note == NOTE, view_mode, name, said));
                }
            }
        }
    }
    assert!(left.is_empty(), "{left:#?}");
}

const FIELD_NOT_SHOWN: &str = "The field you were typing in is no longer shown.";

/// Puts the keyboard in the name of Boat.md in the file tree.
fn rename_in_the_tree(open: &Open, root: &Path, cx: &mut TestAppContext) {
    open.update(cx, |ws, window, cx| {
        ws.begin_tree_rename(root.join("Boat.md"), window, cx)
    });
}

fn click_on(open: &Open, name: &'static str, cx: &mut TestAppContext) {
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let at = drawn.debug_bounds(name).unwrap_or_else(|| panic!("{name}"));
    drawn.simulate_click(at.center(), Default::default());
}

/// A field goes away with what it is drawn in: a file in the tree, a database,
/// the title of a note.
#[gpui_kit::test]
fn what_is_typed_after_a_field_went_away_goes_nowhere(cx: &mut TestAppContext) {
    type Act = fn(&Open, &Path, &mut TestAppContext);
    let titled = format!("# Note\n\n{FLEET}");
    let renamed = FLEET.replace("name: All", "name: Fleet");
    let fields: [(&str, Act, (&str, Option<&str>), &[ViewMode]); 3] = [
        (
            "a name in the tree",
            rename_in_the_tree,
            ("Boat.md", None),
            &[ViewMode::Live, ViewMode::Split],
        ),
        (
            "the search of a database",
            |open, _, cx| click_on(open, "base-search", cx),
            ("Note.md", Some(&renamed)),
            &[ViewMode::Live, ViewMode::Split],
        ),
        (
            "the title",
            |open, _, cx| click_on(open, "live-inline-title", cx),
            ("Note.md", Some(&titled)),
            &[ViewMode::Live],
        ),
    ];
    let mut wrong = Vec::new();
    for (name, begin, theirs, view_modes) in fields {
        for view_mode in view_modes {
            // Before a letter is typed as well: the first can be for the note.
            for typed in ["Bo", ""] {
                // Settings can be open all the while, behind the other windows.
                let ways = HEARD.map(|heard| (heard, false));
                for (heard, settings) in ways.into_iter().chain([(Heard::Behind, true)]) {
                    // A name is given when its window is left.
                    if theirs.1.is_none() && heard == Heard::Behind {
                        continue;
                    }
                    let (_folder, root) = vault(FLEET);
                    std::fs::write(root.join("Boat.md"), BOAT).unwrap();
                    start(&in_view(*view_mode), cx);
                    let open = Open::new(&root, cx);
                    let window = VisualTestContext::from_window(open.record.window, cx);
                    window.simulate_resize(size(px(1400.), px(800.)));
                    open.update(cx, |_, window, _| window.activate_window());
                    if settings {
                        cx.simulate_keystrokes(open.record.window, "secondary-,");
                        back_in_front(&open, cx);
                    }
                    if *view_mode == ViewMode::Live {
                        click_on(&open, "live-block-0", cx);
                    }
                    begin(&open, &root, cx);
                    for _ in 0..3 {
                        open.update(cx, |_, window, _| window.refresh());
                    }
                    cx.simulate_input(open.record.window, typed);
                    let in_field = open.update(cx, |_, window, cx| {
                        (window.focused_input(cx)).is_some_and(|field| field.as_input().is_some())
                    });
                    assert!(in_field, "{name}, {view_mode:?}, {typed:?}, {heard:?}");
                    change_outside(&open, &root, theirs, heard, cx);
                    let note = open.text(cx);
                    let was = files(&root);
                    let says = message(&open, cx);
                    // A name is given as by a click elsewhere, and that is
                    // said in place of this, also when it can't be.
                    let given = typed == "Bo" && name != "the search of a database";
                    let said = says.as_deref() == Some(FIELD_NOT_SHOWN) || given && says.is_some();
                    go_on_typing(&open, cx);
                    let same = open.text(cx) == note && files(&root) == was;
                    cx.simulate_keystrokes(open.record.window, "escape");
                    if !same || !said || !writes(&open, cx) {
                        wrong.push((name, *view_mode, typed, heard, settings, same, says));
                    }
                    close(open.record.window, cx);
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The search of a database in a card has no use for these keys once it is
/// empty.
#[gpui_kit::test]
fn a_key_too_many_in_a_card_s_database_leaves_the_board_alone(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    std::fs::write(root.join("Boat.md"), BOAT).unwrap();
    start(&Settings::default(), cx);
    let base = &FLEET["Above.\n\n".len()..FLEET.len() - "\nBelow.\n".len()];
    let board = Board::new(&root, "Board.canvas", &[base], cx);
    let open = Open {
        record: board.record.clone(),
        workspace: board.workspace.clone(),
        doc: board.doc.clone(),
    };
    let window = open.record.window;
    let mut drawn = VisualTestContext::from_window(window, cx);
    // The card is selected, and then the field in it gets the keyboard.
    let corner = board.card(0, cx).bottom_left() + point(px(6.), px(-6.));
    drawn.simulate_click(corner, Default::default());
    let board_now = open.text(cx);
    click_on(&open, "base-search", cx);
    cx.simulate_input(window, "ab");
    cx.simulate_keystrokes(
        window,
        "backspace backspace backspace delete left right up down",
    );
    assert_eq!(open.text(cx), board_now);
    // On the board itself the same key takes the card away.
    drawn.simulate_click(corner, Default::default());
    cx.simulate_keystrokes(window, "backspace");
    assert_ne!(open.text(cx), board_now);
}

/// The same when it is the text of a card on a board, where a letter or
/// Backspace would act on the board itself.
#[gpui_kit::test]
fn what_is_typed_after_a_card_went_away_changes_no_board(cx: &mut TestAppContext) {
    for heard in HEARD {
        let (_folder, root) = vault("Text.\n");
        start(&Settings::default(), cx);
        let board = Board::new(&root, "Board.canvas", &["One", "Two"], cx);
        let open = Open {
            record: board.record.clone(),
            workspace: board.workspace.clone(),
            doc: board.doc.clone(),
        };
        open.update(cx, |_, window, _| window.activate_window());
        let mut drawn = VisualTestContext::from_window(open.record.window, cx);
        let at = board.card(0, cx).center();
        for click_count in [1, 2] {
            drawn.simulate_event(MouseDownEvent {
                position: at,
                click_count,
                button: MouseButton::Left,
                ..Default::default()
            });
            drawn.simulate_mouse_up(at, MouseButton::Left, Default::default());
        }
        cx.simulate_input(open.record.window, "more ");
        assert!(open.text(cx).contains("more"), "{heard:?}");
        cx.simulate_keystrokes(open.record.window, "secondary-s");
        for _ in 0..3 {
            open.update(cx, |_, window, _| window.refresh());
        }
        let theirs = open.text(cx).replace("Two", "Theirs");
        change_outside(&open, &root, ("Board.canvas", Some(&theirs)), heard, cx);
        assert_eq!(open.text(cx), theirs, "{heard:?}");
        let says = message(&open, cx);
        assert_eq!(says.as_deref(), Some(FIELD_NOT_SHOWN), "{heard:?}");
        cx.simulate_keystrokes(open.record.window, "backspace delete n right enter");
        assert_eq!(open.text(cx), theirs, "{heard:?}");
        close(open.record.window, cx);
    }
}

/// The window is behind another for a while, and then in front.
fn back_in_front(open: &Open, cx: &mut TestAppContext) {
    for _ in 0..3 {
        open.update(cx, |_, window, _| window.refresh());
    }
    open.update(cx, |_, window, _| window.activate_window());
}

/// The keyboard waits only when a field went away by itself. Who closes it, or
/// what it is in, writes in the note next.
#[gpui_kit::test]
fn a_field_someone_closes_gives_the_note_the_keyboard(cx: &mut TestAppContext) {
    use crate::actions::{CloseTab, ToggleSidebar, ToggleZen, ViewSource};
    type Act = fn(&Open, &Path, &mut TestAppContext);
    const TREE_FILTER: Act = |open, _, cx| click_on(open, "notes-filter", cx);
    const SEARCH: Act = |open, _, cx| click_on(open, "base-search", cx);
    const TITLE: Act = |open, _, cx| click_on(open, "live-inline-title", cx);
    // Settings has a window of its own, and the note's is in front again later.
    const SETTINGS: Act = |open, _, cx| {
        cx.simulate_keystrokes(open.record.window, "secondary-,");
        back_in_front(open, cx);
    };
    let acts: [(&str, Act, Act); 15] = [
        ("Settings, from a title", TITLE, SETTINGS),
        ("Settings, from a name", rename_in_the_tree, SETTINGS),
        ("a page of Settings by its command", TITLE, |open, _, cx| {
            let id = "theme_gallery".into();
            cx.dispatch_action(open.record.window, RunPaletteCommand { id });
            back_in_front(open, cx);
        }),
        ("the tree with its key", TREE_FILTER, |open, _, cx| {
            cx.simulate_keystrokes(open.record.window, "secondary-b")
        }),
        ("the tree in the menu bar", TREE_FILTER, |open, _, cx| {
            cx.dispatch_action(open.record.window, ToggleSidebar)
        }),
        ("all but the text", TREE_FILTER, |open, _, cx| {
            cx.dispatch_action(open.record.window, ToggleZen)
        }),
        ("a name, by a click", rename_in_the_tree, |open, _, cx| {
            click_on(open, "live-block-2", cx)
        }),
        ("a database, by a click", SEARCH, |open, _, cx| {
            click_on(open, "live-block-2", cx)
        }),
        ("Live with its key", SEARCH, |open, _, cx| {
            cx.simulate_keystrokes(open.record.window, "secondary-2")
        }),
        ("Live in the menu bar", SEARCH, |open, _, cx| {
            cx.dispatch_action(open.record.window, ViewSource)
        }),
        ("a title with Return", TITLE, |open, _, cx| {
            cx.simulate_keystrokes(open.record.window, "enter")
        }),
        ("a title by a click", TITLE, |open, _, cx| {
            click_on(open, "live-block-2", cx)
        }),
        ("a button held down", TREE_FILTER, |open, _, cx| {
            let mut drawn = VisualTestContext::from_window(open.record.window, cx);
            let at = drawn.debug_bounds("notes-filter").unwrap().center();
            drawn.simulate_mouse_down(at, MouseButton::Left, Default::default());
            for _ in 0..5 {
                open.update(cx, |_, window, _| window.refresh());
            }
            let mut drawn = VisualTestContext::from_window(open.record.window, cx);
            drawn.simulate_mouse_up(at, MouseButton::Left, Default::default());
        }),
        ("the tab in the menu bar", TITLE, |open, _, cx| {
            cx.dispatch_action(open.record.window, CloseTab)
        }),
        ("the tab in its own menu", SEARCH, |open, _, cx| {
            let window = open.record.window;
            let frame = |cx: &mut TestAppContext| {
                cx.update_window(window, |_, window, cx| window.simulate_next_frame(cx))
                    .unwrap();
                cx.run_until_parked();
            };
            // The row of tabs is measured in the frame after it was drawn.
            frame(cx);
            let tab = open.workspace.read_with(cx, |ws, _| {
                let tabs = &ws.tab_viewports[&ws.layout.focused()].scroll;
                tabs.bounds_for_item(1).unwrap().center()
            });
            let mut drawn = VisualTestContext::from_window(window, cx);
            drawn.simulate_mouse_down(tab, MouseButton::Right, Default::default());
            drawn.simulate_mouse_up(tab, MouseButton::Right, Default::default());
            cx.simulate_keystrokes(window, "down down down down down down down down down");
            cx.simulate_keystrokes(window, "enter");
            frame(cx);
        }),
    ];
    let mut wrong = Vec::new();
    for (name, begin, close_it) in acts {
        // Its button does not close a filter that is in use, and one is a
        // moment after the letter.
        let held = name == "a button held down";
        for typed in ["", "B"].into_iter().take(if held { 1 } else { 2 }) {
            let (_folder, root) = vault(FLEET);
            std::fs::write(root.join("Boat.md"), BOAT).unwrap();
            std::fs::write(root.join("Other.md"), "Other.\n").unwrap();
            start(&in_view(ViewMode::Live), cx);
            let other = Open::with(&root, "Other.md", cx);
            let window = VisualTestContext::from_window(other.record.window, cx);
            window.simulate_resize(size(px(1400.), px(800.)));
            click_on(&other, "live-block-0", cx);
            other.update(cx, |ws, window, cx| {
                window.activate_window();
                ws.open_document_new_tab(root.join("Note.md"), window, cx)
            });
            let open = in_front(&other, cx);
            click_on(&open, "live-block-0", cx);
            begin(&open, &root, cx);
            cx.simulate_input(open.record.window, typed);
            for _ in 0..3 {
                open.update(cx, |_, window, _| window.refresh());
            }
            let in_field = open.update(cx, |_, window, cx| {
                (window.focused_input(cx)).is_some_and(|field| field.as_input().is_some())
            });
            assert!(in_field, "{name}");
            close_it(&open, &root, cx);
            for _ in 0..3 {
                open.update(cx, |_, window, _| window.refresh());
            }
            let says = message(&open, cx);
            let rests = resting(&open, cx);
            let open = in_front(&open, cx);
            if rests || says.as_deref() == Some(FIELD_NOT_SHOWN) || !writes(&open, cx) {
                wrong.push((name, typed, rests, says));
            }
            close(open.record.window, cx);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Keys that only write or move in a field close none, also when another
/// program takes it away right after them.
#[gpui_kit::test]
fn a_key_in_a_field_is_not_the_one_that_closed_it(cx: &mut TestAppContext) {
    let titled = format!("# Note\n\n{FLEET}");
    let renamed = FLEET.replace("name: All", "name: Fleet");
    for (field, theirs) in [("live-inline-title", titled), ("base-search", renamed)] {
        for key in [
            "backspace",
            "left",
            "shift-home",
            "secondary-a",
            "secondary-c",
        ] {
            let (_folder, root) = vault(FLEET);
            std::fs::write(root.join("Boat.md"), BOAT).unwrap();
            start(&in_view(ViewMode::Live), cx);
            let open = Open::new(&root, cx);
            open.update(cx, |_, window, _| window.activate_window());
            click_on(&open, "live-block-0", cx);
            click_on(&open, field, cx);
            for _ in 0..3 {
                open.update(cx, |_, window, _| window.refresh());
            }
            cx.simulate_keystrokes(open.record.window, key);
            let theirs = ("Note.md", Some(&*theirs));
            change_outside(&open, &root, theirs, Heard::Drawing, cx);
            let note = open.text(cx);
            assert!(resting(&open, cx), "{field}, {key}");
            go_on_typing(&open, cx);
            assert_eq!(open.text(cx), note, "{field}, {key}");
            close(open.record.window, cx);
        }
    }
}

/// The row leaves the database with its new value, and those below move up.
/// The click was made before that, and opens the cell it was made on.
#[gpui_kit::test]
fn a_click_after_a_database_cell_is_changed_lands_where_it_was(cx: &mut TestAppContext) {
    for view_mode in [ViewMode::Live, ViewMode::Split, ViewMode::Preview] {
        let (_folder, root) = vault(FLEET);
        let boats = ["Boat.md", "Canoe.md", "Dinghy.md"].map(|name| root.join(name));
        for boat in &boats {
            std::fs::write(boat, BOAT).unwrap();
        }
        start(&in_view(view_mode), cx);
        let open = Open::new(&root, cx);
        type_in_a_database(&open, cx);
        click_on(&open, "base-cell-2-1", cx);
        cx.simulate_keystrokes(open.record.window, "end");
        cx.simulate_input(open.record.window, " too");
        cx.simulate_keystrokes(open.record.window, "enter");
        let now = boats.map(|boat| std::fs::read_to_string(boat).unwrap());
        let status = |more| BOAT.replace("draft", &format!("draft{more}"));
        assert_eq!(now, [" more", "", " too"].map(status), "{view_mode:?}");
        close(open.record.window, cx);
    }
}

/// The window is dragged by its title bar, and no button is let go in it. The
/// cell is written when the pointer is back.
#[gpui_kit::test]
fn a_cell_is_written_after_the_window_was_dragged(cx: &mut TestAppContext) {
    for note in [NOTE, FLEET] {
        let (_folder, root) = vault(note);
        std::fs::write(root.join("Boat.md"), BOAT).unwrap();
        start(&in_view(ViewMode::Live), cx);
        let open = Open::new(&root, cx);
        place_caret(&open, cx);
        write_in_a_cell(&open, cx);
        let mut drawn = VisualTestContext::from_window(open.record.window, cx);
        let bar = point(px(500.), px(8.));
        drawn.simulate_mouse_down(bar, MouseButton::Left, Default::default());
        let back = point(px(500.), px(300.));
        drawn.simulate_mouse_move(back, None, Default::default());
        let boat = std::fs::read_to_string(root.join("Boat.md")).unwrap();
        let written = [open.text(cx), boat]
            .iter()
            .any(|text| text.contains(" more"));
        assert!(written, "{note}");
        close(open.record.window, cx);
    }
}
