//! What the keyboard reaches, what a screen reader hears there, and what has
//! room in a low window or in larger text.
use super::*;
use crate::headless::press;
use crate::settings::{Language, ViewMode};

#[gpui_kit::test]
fn the_foot_of_a_list_to_choose_from_shows_in_a_low_window(cx: &mut TestAppContext) {
    let (_folder, root) = vault("# Plan\n");
    for name in 0..40 {
        std::fs::write(root.join(format!("Note {name}.md")), "").unwrap();
    }
    for ui_font_size in [13., 16., 20.] {
        let settings = Settings {
            ui_font_size,
            language: Language::Norwegian,
            ..Default::default()
        };
        start(&settings, cx);
        let open = Open::new(&root, cx);
        for (what, keys) in [("notes", "secondary-p"), ("commands", "secondary-k")] {
            for height in [900., 560., 480., 360.] {
                let drawn = draw(&open, cx);
                drawn.simulate_resize(size(px(720.), px(height)));
                cx.simulate_keystrokes(open.record.window, keys);
                let mut drawn = draw(&open, cx);
                let at = format!("{what} at {ui_font_size} in {height}");
                let foot = drawn.debug_bounds("picker-foot").expect(&at);
                let dialog = drawn.debug_bounds("dialog-0").expect(&at);
                // All of the dialog shows, with its margin, and all of its foot.
                assert!(dialog.top() >= px(15.), "{at}: {dialog:?}");
                assert!(dialog.bottom() <= px(height - 15.), "{at}: {dialog:?}");
                assert!(
                    foot.bottom() <= dialog.bottom(),
                    "{at}: {foot:?} {dialog:?}"
                );
                // The list gets the room that is left.
                if height <= 480. {
                    let room = px(height - 32.) - dialog.size.height;
                    assert!(room < px(6.), "{at}: {dialog:?}");
                }
                cx.simulate_keystrokes(open.record.window, "escape");
            }
        }
        close(open.record.window, cx);
    }
}

#[gpui_kit::test]
fn the_hint_in_the_search_of_a_database_shows_whole_in_larger_text(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    std::fs::write(root.join("Fleet.base"), "views:\n  - type: table\n").unwrap();
    for ui_font_size in [13., 16., 20.] {
        for (language, hint) in [
            (Language::English, "Search or prop=value"),
            (Language::Norwegian, "Søk eller felt=verdi"),
        ] {
            let settings = Settings {
                language,
                ui_font_size,
                ..Default::default()
            };
            start(&settings, cx);
            let open = Open::with(&root, "Fleet.base", cx);
            let mut drawn = draw(&open, cx);
            let field = drawn.debug_bounds("base-search").unwrap().size.width;
            let hint = drawn.update(|window, _| {
                let run = window.text_style().to_run(hint.len());
                let size = window.rem_size() * 0.875;
                let line = window
                    .text_system()
                    .shape_line(hint.into(), size, &[run], None);
                // The field has a border and 10 px at both ends.
                line.width + px(22.)
            });
            assert!(field >= hint, "{field} for {hint} at {ui_font_size}");
            close(open.record.window, cx);
        }
    }
}

/// Another program gives the vault a card that stays.
fn problem(open: &Open, cx: &mut TestAppContext) {
    open.update(cx, |ws, _, cx| ws.note_problem("Could not open it.", cx));
}

#[gpui_kit::test]
fn escape_closes_a_problem_when_nothing_else_wants_the_key(cx: &mut TestAppContext) {
    for view_mode in [ViewMode::Live, ViewMode::Source, ViewMode::Preview] {
        let (_folder, root) = vault("Text.\n");
        start(&in_view(view_mode), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        problem(&open, cx);
        // A list to choose from comes first.
        cx.simulate_keystrokes(window, "secondary-k escape");
        assert!(message(&open, cx).is_some(), "{view_mode:?}");
        // So does the search in the note.
        if view_mode == ViewMode::Source {
            cx.simulate_keystrokes(window, "secondary-f escape");
            assert!(message(&open, cx).is_some());
        }
        cx.simulate_keystrokes(window, "escape");
        assert_eq!(message(&open, cx), None, "{view_mode:?}");

        // A note leaves by itself, and an offer is made once.
        open.update(cx, |ws, _, cx| ws.note_status("Copied.", cx));
        cx.simulate_keystrokes(window, "escape");
        assert!(message(&open, cx).is_some(), "{view_mode:?}");
        open.update(cx, |ws, _, cx| {
            ws.note_offer(None, "Found settings.", "Open", |_, _, _| {}, cx)
        });
        cx.simulate_keystrokes(window, "escape");
        assert!(message(&open, cx).is_some(), "{view_mode:?}");
        assert_eq!(open.text(cx), "Text.\n");
    }
}

#[gpui_kit::test]
fn an_open_block_and_vim_have_escape_before_a_problem(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let live = live(&open, cx);
    open.update(cx, |_, window, cx| {
        live.update(cx, |live, cx| live.focus_block_for_line(1, window, cx))
    });
    problem(&open, cx);
    cx.simulate_keystrokes(window, "escape");
    assert!(message(&open, cx).is_some());
    cx.simulate_keystrokes(window, "escape");
    assert_eq!(message(&open, cx), None);
    close(window, cx);

    let settings = Settings {
        vim_mode: true,
        ..in_view(ViewMode::Source)
    };
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    open.update(cx, |ws, window, cx| ws.refocus(window, cx));
    problem(&open, cx);
    // Insert, a count, an operator and a selection each take one.
    for keys in ["i escape", "2 escape", "d escape", "v escape"] {
        cx.simulate_keystrokes(window, keys);
        assert!(message(&open, cx).is_some(), "{keys}");
    }
    cx.simulate_keystrokes(window, "escape");
    assert_eq!(message(&open, cx), None);
    assert_eq!(open.text(cx), "Text.\n");
}

#[gpui_kit::test]
fn escape_leaves_the_only_copy_of_what_was_not_saved(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |ws, _, cx| ws.note_lost_words("Not saved: “one”.", cx));
    cx.simulate_keystrokes(open.record.window, "escape escape");
    assert_eq!(message(&open, cx).as_deref(), Some("Not saved: “one”."));
}

#[gpui_kit::test]
fn the_arrows_home_and_end_move_between_the_open_notes(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    for name in ["Bow.md", "Mast.md", "Stern.md"] {
        std::fs::write(root.join(name), "Text.\n").unwrap();
        open.update(cx, |ws, window, cx| {
            ws.open_document_new_tab(root.join(name), window, cx)
        });
    }
    draw(&open, cx);
    let at = |cx: &mut TestAppContext| {
        let focus = ScreenReader::start(window, cx).focus(cx);
        assert_eq!(focus.role, "Tab");
        focus.name
    };
    open.update(cx, |ws, window, cx| {
        ws.docs[0].tab.clone().focus(window, cx)
    });
    assert_eq!(at(cx), "Note");
    for (keys, name) in [
        ("right", "Bow"),
        ("right right", "Stern"),
        ("right", "Note"),
        ("left", "Stern"),
        ("home", "Note"),
        ("end", "Stern"),
        ("left", "Mast"),
        // These are for other things.
        ("up", "Mast"),
        ("shift-left", "Mast"),
        // From the button that closes it to the next note.
        ("tab right", "Stern"),
        ("left", "Mast"),
    ] {
        press(window, keys, cx);
        assert_eq!(at(cx), name, "{keys}");
    }
    // Nothing opens on the way.
    let shown = |cx: &mut TestAppContext| {
        let path = open
            .workspace
            .read_with(cx, |ws, cx| ws.active_document_path(cx));
        path.unwrap().file_name().unwrap().to_owned()
    };
    assert_eq!(shown(cx), "Stern.md");
    press(window, "enter", cx);
    assert_eq!(shown(cx), "Mast.md");
}

/// A note in Live as the file list opens it, in a window with room for 60
/// letters in a row and 12 rows or so.
fn at_rest(note: &str, cx: &mut TestAppContext) -> (tempfile::TempDir, Open) {
    let (folder, root) = vault(note);
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |ws, window, cx| ws.refocus(window, cx));
    draw(&open, cx);
    let reader = ScreenReader::start(open.record.window, cx);
    assert_eq!(reader.focus(cx).role, "Document");
    (folder, open)
}

/// Each key, and what it leads to, until it has been drawn.
fn keys(open: &Open, keys: &'static str, cx: &mut TestAppContext) {
    for key in keys.split(' ') {
        cx.simulate_keystrokes(open.record.window, key);
        frames(open, cx);
    }
}

#[gpui_kit::test]
fn the_keyboard_gets_into_a_note_that_was_just_opened(cx: &mut TestAppContext) {
    const PROPERTIES: &str = "---\ntags: [a]\n---\n";
    const NOTE: &str = "# Plan\n\nFirst.\n\n- Bread\n- Milk\n";
    for above in ["", PROPERTIES] {
        for (typed, now) in [
            ("x", "# xPlan\n\nFirst.\n\n- Bread\n- Milk\n"),
            ("enter x", "# xPlan\n\nFirst.\n\n- Bread\n- Milk\n"),
            ("down x", "# xPlan\n\nFirst.\n\n- Bread\n- Milk\n"),
            ("up x", "# Plan\n\nFirst.\n\n- Bread\n- Milkx\n"),
            // A letter that needs more than one key, and the next one.
            ("e->é n->n", "# énPlan\n\nFirst.\n\n- Bread\n- Milk\n"),
            // Neither is a letter, and nothing shows where it would go.
            ("space tab", NOTE),
        ] {
            let (_folder, open) = at_rest(&format!("{above}{NOTE}"), cx);
            assert_eq!(open.text(cx), format!("{above}{NOTE}"));
            keys(&open, typed, cx);
            assert_eq!(open.text(cx), format!("{above}{now}"), "{typed}");
            // As many times as there are letters, at most.
            for _ in 0..2 {
                if open.text(cx) != format!("{above}{NOTE}") {
                    undo(&open, cx);
                }
            }
            assert_eq!(open.text(cx), format!("{above}{NOTE}"), "{typed}");
            close(open.record.window, cx);
        }
    }
    // Only properties, and nothing at all.
    for (note, now) in [(PROPERTIES, "---\ntags: [a]\n---\nx"), ("\n", "\nx")] {
        let (_folder, open) = at_rest(note, cx);
        keys(&open, "x", cx);
        assert_eq!(open.text(cx), now, "{note:?}");
        close(open.record.window, cx);
    }
}

#[gpui_kit::test]
fn the_keyboard_goes_on_where_it_was_after_escape(cx: &mut TestAppContext) {
    let note = "One.\n\nTwo.\n\nThree.\n";
    for back in ["x", "enter x", "down x", "up x"] {
        let (_folder, open) = at_rest(note, cx);
        keys(&open, "down down end escape", cx);
        keys(&open, back, cx);
        assert_eq!(open.text(cx), "One.\n\nTwo.x\n\nThree.\n", "{back}");
        close(open.record.window, cx);
    }
    // What was selected is not shown, so a letter does not take its place.
    let (_folder, open) = at_rest(note, cx);
    keys(&open, "down shift-right shift-right escape x", cx);
    assert_eq!(open.text(cx), "Onxe.\n\nTwo.\n\nThree.\n");
}

#[gpui_kit::test]
fn shortcuts_and_a_picture_keep_a_note_at_rest(cx: &mut TestAppContext) {
    let (folder, open) = at_rest("Text.\n", cx);
    keys(&open, "secondary-down alt-up shift-down secondary-s", cx);
    let reader = ScreenReader::start(open.record.window, cx);
    assert_eq!(reader.focus(cx).role, "Document");
    assert_eq!(open.text(cx), "Text.\n");
    let root = folder.path().canonicalize().unwrap();
    image::RgbImage::new(4, 4).save(root.join("a.png")).unwrap();
    close(open.record.window, cx);
    let open = Open::with(&root, "a.png", cx);
    let before = open.text(cx);
    keys(&open, "x enter x down x up x", cx);
    assert_eq!(open.text(cx), before);
}

#[gpui_kit::test]
fn an_accent_that_waits_for_its_letter_opens_the_note(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler as _;
    let (_folder, open) = at_rest("Text.\n", cx);
    let live = live(&open, cx);
    open.update(cx, |_, window, cx| {
        live.update(cx, |live, cx| {
            live.replace_and_mark_text_in_range(None, "´", None, window, cx);
            assert_eq!(live.marked_text_range(window, cx), Some(0..1));
            live.replace_text_in_range(None, "é", window, cx);
        })
    });
    keys(&open, "n", cx);
    assert_eq!(open.text(cx), "énText.\n");
}

/// Where the caret of Live is drawn, and on which row of how many.
fn caret(open: &Open, cx: &mut TestAppContext) -> (Pixels, usize, usize) {
    draw(open, cx);
    let live = live(open, cx);
    let editor = live.read_with(cx, |live, _| live.block_editor().clone());
    editor.read_with(cx, |editor, _| {
        let row = |at: usize| editor.range_to_bounds(&(at..at)).unwrap();
        let (first, last) = (row(0), row(editor.value().len()));
        let (caret, height) = editor.cursor_layout().unwrap();
        let rows = |y: Pixels| ((y - first.center().y) / height).round() as usize;
        (
            caret.left(),
            rows(caret.center().y),
            rows(last.center().y) + 1,
        )
    })
}

#[gpui_kit::test]
fn up_and_down_go_from_block_to_block_in_the_same_column(cx: &mut TestAppContext) {
    let note = "abcdefghij\n\nab\n\n\nklmnopqrst\n\n- uvwxyz\n";
    let (_folder, open) = at_rest(note, cx);
    // Down from the middle, past a short line and an empty one.
    keys(
        &open,
        "down right right right right right down down down X",
        cx,
    );
    let one = note.replace("klmno", "klmnoX");
    assert_eq!(open.text(cx), one);
    // To the text of an item, which begins further in.
    keys(&open, "down", cx);
    let (x, ..) = caret(&open, cx);
    keys(&open, "up", cx);
    assert!((caret(&open, cx).0 - x).abs() < px(8.));
    // Up from there to the first line, and nowhere above it.
    keys(&open, "up up up Y", cx);
    assert_eq!(open.text(cx), one.replace("abcdef", "abcdefY"));
    let last = open.text(cx);
    keys(&open, "down down down down down down down end Z", cx);
    assert_eq!(open.text(cx), last.replace("xyz", "xyzZ"));
}

#[gpui_kit::test]
fn keys_faster_than_the_frames_keep_the_column(cx: &mut TestAppContext) {
    let note = "abcdefghij\n\nklmnopqrst\n\nab\n\nuvwxyzabcd\n";
    for (typed, from, to) in [
        ("down X", "klmno", "klmnoX"),
        ("down down down X", "uvwxy", "uvwxyX"),
        ("down down down up up X", "klmno", "klmnoX"),
        ("down right X", "klmnop", "klmnopX"),
    ] {
        let (_folder, open) = at_rest(note, cx);
        keys(&open, "down right right right right right", cx);
        cx.simulate_keystrokes(open.record.window, typed);
        assert_eq!(open.text(cx), note.replace(from, to), "{typed}");
        frames(&open, cx);
        keys(&open, "Y", cx);
        let on = format!("{to}Y");
        assert_eq!(open.text(cx), note.replace(from, &on), "{typed}");
    }
}

#[gpui_kit::test]
fn up_and_down_go_row_by_row_through_a_long_paragraph(cx: &mut TestAppContext) {
    let long = "word ".repeat(120);
    let note = format!("Above it.\n\n{}\n\nBelow it.\n", long.trim());
    let (_folder, open) = at_rest(&note, cx);
    keys(&open, "down right right right", cx);
    let (x, ..) = caret(&open, cx);
    keys(&open, "down", cx);
    let (at, row, rows) = caret(&open, cx);
    assert!(rows > 3, "{rows}");
    assert_eq!((at, row), (x, 0));
    for next in 1..rows {
        keys(&open, "down", cx);
        assert_eq!(caret(&open, cx).1, next);
    }
    keys(&open, "down", cx);
    assert_eq!(caret(&open, cx), (x, 0, 1));
    // Back up into its last row, not its first.
    keys(&open, "up", cx);
    assert_eq!(caret(&open, cx), (x, rows - 1, rows));
    for next in (0..rows - 1).rev() {
        keys(&open, "up", cx);
        assert_eq!(caret(&open, cx).1, next);
    }
    keys(&open, "up X", cx);
    assert!(open.text(cx).starts_with("AboXve it."), "{}", open.text(cx));
    // From the end of a row that goes on below, the next row comes first.
    keys(&open, "down end down", cx);
    assert_eq!(caret(&open, cx).1, 1);
}

#[gpui_kit::test]
fn the_caret_stays_in_sight_from_block_to_block(cx: &mut TestAppContext) {
    let note: String = (0..60).map(|line| format!("Line {line}.\n\n")).collect();
    let (_folder, open) = at_rest(&note, cx);
    let in_sight = |cx: &mut TestAppContext| {
        draw(&open, cx);
        let live = live(&open, cx);
        live.read_with(cx, |live, cx| {
            let page = live.scroll_handle().bounds();
            let (caret, _) = live.block_editor().read(cx).cursor_layout().unwrap();
            let inside = page.dilate(px(1.));
            assert!(caret.is_contained_within(&inside), "{caret:?} in {page:?}");
        })
    };
    keys(&open, "up", cx);
    in_sight(cx);
    keys(&open, "escape", cx);
    // The first one goes on where the caret was.
    for _ in 0..60 {
        keys(&open, "up", cx);
        in_sight(cx);
    }
    keys(&open, "x", cx);
    assert!(open.text(cx).starts_with("Line 0.x"), "{}", open.text(cx));
    for _ in 0..59 {
        keys(&open, "down", cx);
        in_sight(cx);
    }
    keys(&open, "x", cx);
    assert!(open.text(cx).ends_with("Line 59.x\n\n"));
}

#[gpui_kit::test]
fn a_menu_of_suggestions_has_the_arrows_before_the_next_block(cx: &mut TestAppContext) {
    let (_folder, open) = at_rest("One.\n\nTwo.\n", cx);
    keys(&open, "down end enter", cx);
    let before = open.text(cx);
    cx.simulate_input(open.record.window, "/head");
    frames(&open, cx);
    keys(&open, "down down", cx);
    cx.simulate_input(open.record.window, "x");
    assert!(
        open.text(cx).contains("/headx"),
        "{before:?} {:?}",
        open.text(cx)
    );
}
