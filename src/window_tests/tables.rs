//! A table that is changed where it is drawn stays drawn, and what is typed
//! next lands where the caret is.
use super::{close, in_view, message, save_outside, start, vault, Open};
use crate::settings::{PropertiesVisibility, Settings, ViewMode};
use gpui_kit::{
    point, px, size, AppContext as _, Bounds, ClipboardItem, Context, MouseButton, Pixels,
    ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, Window,
};

const NOTE: &str = "Above.\n\n| A | B |\n| --- | --- |\n| one | two |\n| three | four |\n\n\
                    Below the table.\n\n## A heading\n\n- An item\n- [ ] A task\n\n\
                    ```\nSome code\n```\n\nLast.\n";

fn open(note: &str, view_mode: ViewMode, cx: &mut TestAppContext) -> (tempfile::TempDir, Open) {
    let settings = Settings {
        properties_visibility: PropertiesVisibility::Expanded,
        ..in_view(view_mode)
    };
    open_with(&settings, note, cx)
}

fn open_with(
    settings: &Settings,
    note: &str,
    cx: &mut TestAppContext,
) -> (tempfile::TempDir, Open) {
    let (folder, root) = vault(note);
    start(settings, cx);
    let open = Open::new(&root, cx);
    let window = VisualTestContext::from_window(open.record.window, cx);
    window.simulate_resize(size(px(1000.), px(900.)));
    open.update(cx, |_, window, _| window.activate_window());
    (folder, open)
}

fn drawn_at(open: &Open, name: &'static str, cx: &mut TestAppContext) -> Option<Bounds<Pixels>> {
    VisualTestContext::from_window(open.record.window, cx).debug_bounds(name)
}

fn click(open: &Open, name: &'static str, cx: &mut TestAppContext) {
    let bounds = drawn_at(open, name, cx).unwrap_or_else(|| panic!("{name} is not drawn"));
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    drawn.simulate_click(bounds.origin + point(px(28.), px(14.)), Default::default());
}

fn click_middle(open: &Open, name: &'static str, cx: &mut TestAppContext) {
    let bounds = drawn_at(open, name, cx).unwrap_or_else(|| panic!("{name} is not drawn"));
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    drawn.simulate_click(bounds.center(), Default::default());
}

fn keys(open: &Open, keys: &str, cx: &mut TestAppContext) {
    cx.simulate_keystrokes(open.record.window, keys);
}

fn type_in(open: &Open, text: &str, cx: &mut TestAppContext) {
    cx.simulate_input(open.record.window, text);
}

/// What waits for the next frame, which no test window draws by itself.
fn next_frame(open: &Open, cx: &mut TestAppContext) {
    let next = cx.update_window(open.record.window, |_, window, cx| {
        window.simulate_next_frame(cx)
    });
    next.unwrap();
    cx.run_until_parked();
}

/// Preview reads the note a moment after it changes.
fn wait_for_preview(open: &Open, cx: &mut TestAppContext) {
    open.update(cx, |_, _, cx| {
        open.doc.update(cx, |doc, cx| doc.resync_preview(cx))
    });
}

/// Opens the menu of what is drawn as `name`, and picks a row of it.
fn choose(open: &Open, name: &'static str, picks: &str, cx: &mut TestAppContext) {
    let at = drawn_at(open, name, cx).unwrap().center();
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    drawn.simulate_mouse_down(at, MouseButton::Right, Default::default());
    drawn.simulate_mouse_up(at, MouseButton::Right, Default::default());
    keys(open, picks, cx);
    next_frame(open, cx);
}

/// Types a letter where the caret is by now, and says what the note is.
fn letter(open: &Open, cx: &mut TestAppContext) -> String {
    type_in(open, "Q", cx);
    open.text(cx)
}

fn drawn(open: &Open, cx: &mut TestAppContext) -> bool {
    drawn_at(open, "note-table-cell-1-0", cx).is_some()
}

/// The table is a table again whatever the row of the changed cell needs, and
/// the letter is where the same click puts it with no cell open.
#[gpui_kit::test]
fn a_click_after_a_cell_is_changed_lands_where_it_was(cx: &mut TestAppContext) {
    const LONG: &str = " and much more than there is room for on one line of a column";
    for before in [None, Some("live-block-0")] {
        for name in [
            "live-block-2",
            "live-block-3",
            "live-block-4",
            "live-block-5",
            "live-block-6",
            "live-column",
            "note-table-cell-2-1",
        ] {
            let mut texts = ["", " y", LONG].map(|typed| {
                let (_folder, open) = open(NOTE, ViewMode::Live, cx);
                if let Some(before) = before {
                    click(&open, before, cx);
                }
                if !typed.is_empty() {
                    click(&open, "note-table-cell-1-0", cx);
                    keys(&open, "end", cx);
                    type_in(&open, typed, cx);
                }
                click(&open, name, cx);
                assert!(drawn(&open, cx), "{before:?}, {typed:?}, {name}");
                let mut text = letter(&open, cx);
                if name.starts_with("note-table-cell") {
                    // It is in the field, and the caret of the note as it was.
                    assert!(!text.contains('Q'));
                    keys(&open, "enter", cx);
                    text = open.text(cx);
                }
                close(open.record.window, cx);
                text.replacen(&format!("one{typed}"), "one", 1)
            });
            assert!(texts[0].contains('Q'), "{name}");
            texts.sort();
            assert_eq!(texts[0], texts[2], "{before:?}, {name}");
        }
    }
}

#[gpui_kit::test]
fn escape_after_a_saved_cell_goes_back_to_the_text(cx: &mut TestAppContext) {
    let now = NOTE.replace("one", "one y");
    for (view_mode, caret, then) in [
        (ViewMode::Live, "Abo", now.replace("Abo", "AboQ")),
        (ViewMode::Live, "La", now.replace("La", "LaQ")),
        // In the table itself, which would be text with the caret in it.
        (ViewMode::Live, "| thr", now.clone()),
        (ViewMode::Split, "Abo", now.replace("Abo", "AboQ")),
        (ViewMode::Split, "| thr", now.replace("thr", "thrQ")),
    ] {
        let (_folder, open) = open(NOTE, view_mode, cx);
        open.update(cx, |_, _, cx| {
            let editor = open.doc.read(cx).editor.clone();
            editor.update(cx, |editor, cx| {
                let at = editor.value().find(caret).unwrap() + caret.len();
                editor.set_selected_range(at..at, cx)
            })
        });
        click(&open, "note-table-cell-1-0", cx);
        keys(&open, "end", cx);
        type_in(&open, " y", cx);
        keys(&open, "secondary-s escape", cx);
        assert!(drawn(&open, cx), "{view_mode:?}, {caret}");
        assert_eq!(letter(&open, cx), then, "{view_mode:?}");
        assert!(drawn(&open, cx), "{view_mode:?}, {caret}");
        close(open.record.window, cx);
    }
}

/// A note with everything in it that can be changed without its text open.
const DRAWN: &str = "---\ndone: false\nstatus: draft\n---\nAbove.\n\n\
                     | A | B |\n| --- | --- |\n| one | two |\n\n- [ ] A task\n- Other\n\n\
                     ```base\nfilters:\n  and:\n    - status != \"\"\nviews:\n  - type: table\n    \
                     name: All\n    order: [file.name, status]\n```\n\nBelow.\n";

#[gpui_kit::test]
fn what_is_changed_where_it_is_drawn_leaves_the_caret_alone(cx: &mut TestAppContext) {
    type Act = fn(&Open, &mut TestAppContext);
    const ROWS: &str = "| A | B |\n| --- | --- |\n| one | two |\n";
    const LINED_UP: &str = "| A   | B   |\n| --- | --- |\n| one | two |\n|     |     |\n";
    // What is changed, how, and whether the keyboard is in the text after it.
    // A button that was clicked keeps it, as every button does.
    let acts: [(&str, Act, [&str; 2], bool); 10] = [
        (
            "a task",
            |open, cx| click_middle(open, "live-task-11", cx),
            ["[ ]", "[x]"],
            true,
        ),
        (
            "a property",
            |open, cx| click_middle(open, "property-row-0", cx),
            ["done: false", "done: true"],
            false,
        ),
        (
            "a database cell and Return",
            |open, cx| {
                click_middle(open, "base-cell-0-1", cx);
                keys(open, "end", cx);
                type_in(open, " more", cx);
                keys(open, "enter", cx);
            },
            ["draft", "draft more"],
            true,
        ),
        (
            "a database cell and Tab",
            |open, cx| {
                click_middle(open, "base-cell-0-1", cx);
                keys(open, "end", cx);
                type_in(open, " more", cx);
                keys(open, "tab", cx);
            },
            ["draft", "draft more"],
            true,
        ),
        (
            "a table cell and Return",
            |open, cx| {
                click_middle(open, "note-table-cell-1-1", cx);
                keys(open, "end", cx);
                type_in(open, " more", cx);
                keys(open, "enter", cx);
            },
            ["two", "two more"],
            true,
        ),
        (
            "a row from Tab",
            |open, cx| {
                click_middle(open, "note-table-cell-1-1", cx);
                keys(open, "tab escape", cx);
            },
            [ROWS, LINED_UP],
            true,
        ),
        (
            "a row from the menu",
            |open, cx| choose(open, "note-table-cell-1-1", "down down enter", cx),
            [ROWS, LINED_UP],
            true,
        ),
        (
            "a row from its button",
            |open, cx| click_middle(open, "table-add-row", cx),
            ["| one | two |\n", "| one | two |\n|  |  |\n"],
            false,
        ),
        (
            "a column from its button",
            |open, cx| click_middle(open, "table-add-col", cx),
            [
                ROWS,
                "| A | B |   |\n| --- | --- | --- |\n| one | two |   |\n",
            ],
            false,
        ),
        (
            "a cell, then a task",
            |open, cx| {
                click_middle(open, "note-table-cell-1-1", cx);
                keys(open, "end", cx);
                type_in(open, " more", cx);
                // The keyboard is in the cell still.
                click_middle(open, "live-task-11", cx);
                keys(open, "enter", cx);
            },
            ["two |\n\n- [ ]", "two more |\n\n- [x]"],
            true,
        ),
    ];
    for (name, act, [was, now], in_text) in acts {
        for caret in ["live-block-0", "live-block-5"] {
            for undone in [false, true] {
                let (_folder, open) = open(DRAWN, ViewMode::Live, cx);
                click(&open, caret, cx);
                let marked = letter(&open, cx);
                keys(&open, "backspace", cx);
                act(&open, cx);
                let changed = |note: &str| match undone {
                    true => note.to_owned(),
                    false => note.replacen(was, now, 1),
                };
                if undone {
                    // The task and the cell are two steps.
                    for _ in 0..if name.contains("then") { 2 } else { 1 } {
                        keys(&open, "secondary-z", cx);
                        next_frame(&open, cx);
                    }
                }
                assert_eq!(open.text(cx), changed(DRAWN), "{name}, {undone}");
                assert!(drawn(&open, cx), "{name}, {undone}");
                let then = if in_text { &marked } else { DRAWN };
                assert_eq!(letter(&open, cx), changed(then), "{name}, {undone}");
                assert!(drawn(&open, cx), "{name}, {undone}");
                close(open.record.window, cx);
            }
        }
    }
}

/// The field clips what is outside its line, so a line lower than the note's
/// cuts the foot of g, y and p.
#[gpui_kit::test]
fn an_open_table_cell_has_room_for_whole_letters(cx: &mut TestAppContext) {
    for view_mode in [ViewMode::Live, ViewMode::Preview] {
        for (editor_font_size, ui_font_size) in [(10., 13.), (16., 13.), (16., 20.), (32., 11.)] {
            let settings = Settings {
                editor_font_size,
                ui_font_size,
                ..in_view(view_mode)
            };
            let (_folder, open) = open_with(&settings, NOTE, cx);
            let row = drawn_at(&open, "note-table-cell-1-0", cx).unwrap();
            let below = drawn_at(&open, "note-table-cell-2-0", cx).unwrap();
            click_middle(&open, "note-table-cell-1-0", cx);
            type_in(&open, "gyp", cx);
            let field = drawn_at(&open, "table-cell-field", cx).unwrap();
            let line = open.workspace.read_with(cx, |ws, cx| {
                ws.table_input.read(cx).range_to_bounds(&(0..1)).unwrap()
            });
            let says = format!("{view_mode:?}, {editor_font_size}, {ui_font_size}: {line:?}");
            let leading = settings.note_metrics(&Default::default()).line_height;
            let height = px(editor_font_size * leading).round();
            assert_eq!(line.size.height, height, "{says}");
            assert!(
                field.top() < line.top() && line.bottom() < field.bottom(),
                "{says}"
            );
            assert_eq!(
                drawn_at(&open, "note-table-cell-1-0", cx),
                Some(row),
                "{says}"
            );
            assert_eq!(
                drawn_at(&open, "note-table-cell-2-0", cx),
                Some(below),
                "{says}"
            );
            close(open.record.window, cx);
        }
    }
}

/// What marks a quote or a list item stands before the first cell and is no
/// cell.
#[gpui_kit::test]
fn a_table_in_a_quote_or_a_list_is_changed_as_any_other(cx: &mut TestAppContext) {
    let quotes = [["", ""], ["> ", "> "], [">", ">"], ["> > ", "> > "]];
    let lists = [["- ", "  "], ["2. ", "   "], ["- > ", "  > "]];
    let live = quotes.iter().map(|marks| (ViewMode::Live, marks));
    let preview = quotes.iter().chain(&lists);
    for (view_mode, marks) in live.chain(preview.map(|marks| (ViewMode::Preview, marks))) {
        let [first, rest] = marks;
        let note = |rows: &[&str]| {
            let rows = rows.join(&format!("\n{rest}"));
            format!("Above.\n\n{first}{rows}\n\nBelow.\n")
        };
        let rows = ["| A | B |", "| --- | --- |", "| one | two |"];
        let (_folder, open) = open(&note(&rows), view_mode, cx);
        let holds = |text: &str, cx: &mut TestAppContext| {
            let field = open.workspace.read_with(cx, |ws, _| ws.table_input.clone());
            let shown = field.read_with(cx, |field, _| field.value());
            assert_eq!(shown, text, "{view_mode:?}, {marks:?}");
        };
        let is = |rows: &[&str], cx: &mut TestAppContext| {
            assert_eq!(open.text(cx), note(rows), "{view_mode:?}, {marks:?}");
        };

        click_middle(&open, "note-table-cell-0-0", cx);
        holds("A", cx);
        keys(&open, "end", cx);
        type_in(&open, "|x", cx);
        keys(&open, "enter", cx);
        holds("one", cx);
        keys(&open, "end", cx);
        type_in(&open, "!", cx);
        keys(&open, "tab", cx);
        holds("two", cx);
        is(&["| A\\|x | B |", "| --- | --- |", "| one! | two |"], cx);

        // From the last cell Tab adds a row.
        keys(&open, "tab", cx);
        holds("", cx);
        type_in(&open, "3", cx);
        keys(&open, "enter", cx);
        let lined_up = [
            "| A\\|x | B   |",
            "| ---- | --- |",
            "| one! | two |",
            "| 3 |     |",
        ];
        is(&lined_up, cx);
        wait_for_preview(&open, cx);

        // Down past what is done to the row, to moving the column.
        choose(
            &open,
            "note-table-cell-1-1",
            "down down down down down down down enter",
            cx,
        );
        let moved = [
            "| B   | A\\|x |",
            "| --- | ---- |",
            "| two | one! |",
            "|     | 3    |",
        ];
        is(&moved, cx);
        wait_for_preview(&open, cx);

        click_middle(&open, "table-add-col", cx);
        wait_for_preview(&open, cx);
        // A list item cuts off what is below its last line, so the upper half.
        let add_row = drawn_at(&open, "table-add-row", cx).unwrap();
        let mut window = VisualTestContext::from_window(open.record.window, cx);
        window.simulate_click(add_row.origin + point(px(12.), px(6.)), Default::default());
        let more = [
            "| B   | A\\|x |   |",
            "| --- | ---- | --- |",
            "| two | one! |   |",
            "|     | 3    |   |",
            "|  |  |  |",
        ];
        is(&more, cx);
        close(open.record.window, cx);
    }
}

/// A row need not begin with a bar. An empty cell there, or the mark of a
/// list, would end the table.
#[gpui_kit::test]
fn a_table_without_bars_at_its_edges_stays_a_table(cx: &mut TestAppContext) {
    for mark in ["", "> "] {
        for (typed, row) in [("x", "x | two"), ("- x", "| - x | two"), ("", "|  | two")] {
            let rows = ["A | B", "--- | ---", "one | two"].join(&format!("\n{mark}"));
            let (_folder, open) = open(&format!("{mark}{rows}\n"), ViewMode::Preview, cx);
            click_middle(&open, "note-table-cell-1-0", cx);
            keys(&open, "secondary-a backspace", cx);
            type_in(&open, typed, cx);
            keys(&open, "enter", cx);
            let row = format!("{mark}{row}");
            assert_eq!(open.text(cx).lines().last(), Some(row.as_str()));
            click_middle(&open, "table-add-col", cx);
            wait_for_preview(&open, cx);
            assert!(
                drawn_at(&open, "note-table-cell-1-2", cx).is_some(),
                "{row}"
            );
            close(open.record.window, cx);
        }
    }
}

/// The row of dashes is not on show, and comes before a new row.
#[gpui_kit::test]
fn a_table_with_only_a_heading_gets_a_row_and_a_column(cx: &mut TestAppContext) {
    for mark in ["", "> "] {
        let note = format!("{mark}| A |\n{mark}| --- |\n\nBelow.\n");
        let (_folder, open) = open(&note, ViewMode::Live, cx);
        click_middle(&open, "table-add-row", cx);
        click_middle(&open, "table-add-col", cx);
        let rows = ["| A |   |", "| --- | --- |", "|  |   |"].join(&format!("\n{mark}"));
        assert_eq!(open.text(cx), format!("{mark}{rows}\n\nBelow.\n"));
        assert!(drawn(&open, cx), "{mark}");
        close(open.record.window, cx);
    }
}

/// The whole quote is text while the caret is anywhere in it. A table with a
/// bar in a link in its heading is a paragraph to the parser.
#[gpui_kit::test]
fn a_cell_in_a_quote_with_the_caret_in_it_stays_drawn(cx: &mut TestAppContext) {
    const QUOTE: &str =
        "Above.\n\n> Said.\n>\n> | A |\n> | --- |\n> | one |\n>\n> More.\n\nBelow.\n";
    const LINK: &str = "Above.\n\n| [[Pier|a]] |\n| --- |\n| one |\n\nBelow.\n";
    for (note, caret) in [(QUOTE, "Sai"), (QUOTE, "on"), (QUOTE, "Mor"), (LINK, "on")] {
        let (_folder, open) = open(note, ViewMode::Live, cx);
        open.update(cx, |_, _, cx| {
            let editor = open.doc.read(cx).editor.clone();
            editor.update(cx, |editor, cx| {
                let at = editor.value().find(caret).unwrap() + caret.len();
                editor.set_selected_range(at..at, cx)
            })
        });
        click_middle(&open, "note-table-cell-1-0", cx);
        keys(&open, "end", cx);
        type_in(&open, "!", cx);
        keys(&open, "enter", cx);
        assert!(drawn(&open, cx), "{caret}");
        assert!(writes_nothing(&open, cx), "{caret}");
        click(&open, "live-block-0", cx);
        let text = letter(&open, cx);
        assert!(text.starts_with("Abo") && text.contains('Q'), "{text:?}");
        assert_eq!(text.replace('Q', ""), note.replace("one", "one!"));
        assert!(drawn(&open, cx), "{caret}");
        close(open.record.window, cx);
    }
}

/// A cell is written anew with each change. One space more before the first
/// every time makes its line code at last.
#[gpui_kit::test]
fn a_first_cell_without_a_bar_is_changed_again_and_again(cx: &mut TestAppContext) {
    let both = [ViewMode::Live, ViewMode::Preview];
    for ([first, rest], view_modes) in [
        (["", ""], &both[..]),
        (["   ", "   "], &both),
        (["> ", "> "], &both),
        (["- ", "  "], &both[1..]),
    ] {
        for view_mode in view_modes {
            for (name, [heading, row]) in [
                ("note-table-cell-0-0", ["Axxxxx", "one"]),
                ("note-table-cell-1-0", ["A", "onexxxxx"]),
            ] {
                let note = |heading: &str, row: &str| {
                    format!(
                        "Above.\n\n{first}{heading} | B\n{rest}--- | ---\n{rest}{row} | two\n\n\
                         Below.\n"
                    )
                };
                let (_folder, open) = open(&note("A", "one"), *view_mode, cx);
                for _ in 0..5 {
                    click_middle(&open, name, cx);
                    keys(&open, "end x enter escape", cx);
                    wait_for_preview(&open, cx);
                }
                assert_eq!(open.text(cx), note(heading, row), "{view_mode:?}");
                assert!(drawn(&open, cx), "{view_mode:?}, {first:?}");
                close(open.record.window, cx);
            }
        }
    }
}

/// With no bar after it, an empty cell at the end of a row is none.
#[gpui_kit::test]
fn a_last_cell_without_a_bar_can_be_emptied_and_filled_again(cx: &mut TestAppContext) {
    for line_end in ["\n", "\r\n"] {
        for mark in ["", "> "] {
            for (name, was) in [("note-table-cell-0-1", "B"), ("note-table-cell-1-1", "two")] {
                let note = |last: &str| {
                    ["A | B", "--- | ---", "one | two", "", "Below."]
                        .map(|line| format!("{mark}{line}{line_end}"))
                        .concat()
                        .replace(&format!("| {was}"), last)
                };
                let (_folder, open) = open(&note(&format!("| {was}")), ViewMode::Preview, cx);
                for (typed, last) in [("", "|  |"), ("x", "| x |")] {
                    click_middle(&open, name, cx);
                    keys(&open, "secondary-a backspace", cx);
                    type_in(&open, typed, cx);
                    keys(&open, "enter escape", cx);
                    wait_for_preview(&open, cx);
                    assert_eq!(open.text(cx), note(last), "{typed:?}");
                    assert!(drawn_at(&open, name, cx).is_some(), "{mark:?}, {typed:?}");
                }
                close(open.record.window, cx);
            }
        }
    }
}

/// Everything that is typed where no caret is: nothing of it is written, and
/// no table is text after it.
fn writes_nothing(open: &Open, cx: &mut TestAppContext) -> bool {
    let before = open.text(cx);
    cx.write_to_clipboard(ClipboardItem::new_string("pasted".into()));
    type_in(open, "Q", cx);
    keys(open, "enter Q backspace Q delete Q tab Q secondary-v Q", cx);
    keys(open, "left Q right Q home Q end Q", cx);
    open.text(cx) == before && drawn(open, cx)
}

/// The caret is not moved to what is beside the table, where a letter would
/// break a fence, a mark or the properties. With none in other text the
/// letters wait for a click or an arrow, also those of who goes on after the
/// last cell.
#[gpui_kit::test]
fn what_is_typed_after_escape_from_a_cell_waits_for_a_click(cx: &mut TestAppContext) {
    const TABLE: &str = "| A | B |\n| --- | --- |\n| one | two |\n";
    const BASE: &str = "```base\nviews:\n  - type: table\n    name: All\n```\n";
    let after = |above: &str| format!("{above}\n{TABLE}");
    let before = |below: &str| format!("{TABLE}\n{below}");
    for note in [
        before("```rust\ncode\n```\n"),
        before(BASE),
        before("![[a.png]]\n"),
        before("## Next\n"),
        before("- item\n"),
        before("> said\n"),
        before("Text.\n"),
        after("---\nstatus: draft\n---"),
        after("---\nstatus: draft\n---\n"),
        after("```rust\ncode\n```\n"),
        after(&TABLE.replace("one", "other")),
        after("# Heading"),
        TABLE.to_owned(),
        "> Said.\n>\n> | A | B |\n> | --- | --- |\n> | one | two |\n".to_owned(),
    ] {
        for placed in [false, true] {
            for leave in ["escape", "x secondary-s escape", "x enter escape"] {
                let first = if placed {
                    ViewMode::Source
                } else {
                    ViewMode::Live
                };
                let (_folder, open) = open(&note, first, cx);
                if placed {
                    // A click in the row in Source is the last one there was.
                    let editor = open.doc.read_with(cx, |doc, _| doc.editor.clone());
                    let one = note.find("one").unwrap();
                    let at = editor.read_with(cx, |editor, _| {
                        editor.range_to_bounds(&(one..one + 1)).unwrap().origin
                    });
                    let mut window = VisualTestContext::from_window(open.record.window, cx);
                    window.simulate_click(at + point(px(1.), px(5.)), Default::default());
                    keys(&open, "secondary-1", cx);
                    assert!(!drawn(&open, cx) || note.contains("other"));
                    keys(&open, "escape", cx);
                }
                click_middle(&open, "note-table-cell-1-0", cx);
                keys(&open, "end", cx);
                keys(&open, leave, cx);
                let now = match leave {
                    "escape" => note.clone(),
                    _ => note.replace("one", "onex"),
                };
                let says = format!("{note:?}, {placed}, {leave}");
                assert_eq!(open.text(cx), now, "{says}");
                assert!(writes_nothing(&open, cx), "{says}: {:?}", open.text(cx));
                if leave != "escape" {
                    keys(&open, "secondary-z", cx);
                    next_frame(&open, cx);
                    assert_eq!(open.text(cx), note, "{says}");
                    assert!(writes_nothing(&open, cx), "{says}: {:?}", open.text(cx));
                }
                close(open.record.window, cx);
            }
        }
    }
}

/// The keyboard is not shut out of the note after a cell.
#[gpui_kit::test]
fn the_arrows_open_the_text_after_a_cell(cx: &mut TestAppContext) {
    const NOTE: &str = "Above.\n\n| A | B |\n| --- | --- |\n| one | two |\n\nBelow.\n";
    for (key, now) in [("down", "QAbove."), ("up", "Below.Q")] {
        let (_folder, open) = open(NOTE, ViewMode::Live, cx);
        click_middle(&open, "note-table-cell-1-0", cx);
        keys(&open, "escape enter", cx);
        type_in(&open, "Q", cx);
        assert_eq!(open.text(cx), NOTE);
        keys(&open, key, cx);
        type_in(&open, "Q", cx);
        assert_eq!(open.text(cx), NOTE.replace(&now.replace('Q', ""), now));
        close(open.record.window, cx);
    }
}

/// The command leaves the caret in the first cell of its table.
#[gpui_kit::test]
fn a_new_table_is_filled_in_and_left_with_escape(cx: &mut TestAppContext) {
    for note in ["", "Text.\n", "---\nstatus: draft\n---\n"] {
        let (_folder, open) = open(note, ViewMode::Live, cx);
        click_middle(&open, "live-column", cx);
        let insert = crate::actions::RunPaletteCommand {
            id: "insert_table".into(),
        };
        cx.dispatch_action(open.record.window, insert);
        keys(&open, "escape", cx);
        click_middle(&open, "note-table-cell-0-0", cx);
        keys(&open, "h tab i enter escape", cx);
        assert!(open.text(cx).starts_with(note), "{note:?}");
        assert!(open.text(cx).contains("| h | i |\n"), "{note:?}");
        assert!(writes_nothing(&open, cx), "{note:?}: {:?}", open.text(cx));
        close(open.record.window, cx);
    }
}

/// Another program adds a line above while the last cell is open. What comes
/// after the table can have bars as well, and is no row of it.
#[gpui_kit::test]
fn tab_adds_a_row_to_its_own_table_after_a_change_above(cx: &mut TestAppContext) {
    let both = [ViewMode::Live, ViewMode::Preview];
    for ([first, rest], below, view_modes) in [
        (["", ""], "\nBelow.", &both[..]),
        (["> ", "> "], "> - x | y", &both),
        (
            ["> ", "> "],
            "> > | C | D |\n> > | --- | --- |\n> > | five | six |",
            &both,
        ),
        (["- ", "  "], "- next | item", &both[1..]),
        (
            ["- ", "  "],
            "- | C | D |\n  | --- | --- |\n  | five | six |",
            &both[1..],
        ),
    ] {
        for view_mode in view_modes {
            let note = |rows: &[&str]| {
                let rows = rows.join(&format!("\n{rest}"));
                format!("Above.\n\n{first}{rows}\n{below}\n")
            };
            // One row more than the table after it, so the name is its own.
            let rows = ["| A | B |", "| --- | --- |", "| 1 | 2 |", "| 3 | 4 |"];
            let (folder, open) = open(&note(&rows), *view_mode, cx);
            click_middle(&open, "note-table-cell-2-1", cx);
            let root = folder.path().canonicalize().unwrap();
            let theirs = note(&rows).replace("Above.", "Above.\n\nMore.");
            save_outside(&open, &root, &theirs, cx);
            wait_for_preview(&open, cx);
            keys(&open, "end ! tab x tab y enter", cx);
            let lined_up = [
                "| A   | B   |",
                "| --- | --- |",
                "| 1   | 2   |",
                "| 3   | 4!  |",
                "| x | y |",
            ];
            let now = note(&lined_up).replace("Above.", "Above.\n\nMore.");
            assert_eq!(open.text(cx), now, "{view_mode:?}");
            assert_eq!(message(&open, cx), None, "{view_mode:?}");
            close(open.record.window, cx);
        }
    }
}

/// The bar of a link in the heading is one more to the parser, which sees no
/// table then. Tab does the same with a change above as without one.
#[gpui_kit::test]
fn tab_stays_in_its_table_with_a_link_in_the_heading(cx: &mut TestAppContext) {
    for ([first, rest], below, view_mode) in [
        (["", ""], "\nBelow.", ViewMode::Live),
        (["", ""], "## x | y", ViewMode::Live),
        (["-\t", "\t"], "\nBelow.", ViewMode::Preview),
        (["> ", "> "], "> - x | y", ViewMode::Live),
        (["> ", "> "], "> - x | y", ViewMode::Preview),
        (["> ", ">"], "> > | x | y |", ViewMode::Preview),
        (["- ", "  "], "- next | item", ViewMode::Preview),
        (["- ", "  "], "next | item", ViewMode::Preview),
        (["- > ", "  > "], "  next | item", ViewMode::Preview),
    ] {
        let rows = ["| [[a|b]] | B |", "| --- | --- |", "| 1 | 2 |", "| 3 | 4 |"];
        let note = format!(
            "Above.\n\n{first}{}\n{below}\n",
            rows.join(&format!("\n{rest}"))
        );
        let more = |note: &str| note.replace("Above.", "Above.\n\nMore.");
        let texts = [false, true].map(|changed| {
            let (folder, open) = open(&note, view_mode, cx);
            click_middle(&open, "note-table-cell-2-1", cx);
            if changed {
                let root = folder.path().canonicalize().unwrap();
                save_outside(&open, &root, &more(&note), cx);
                wait_for_preview(&open, cx);
            }
            keys(&open, "end ! tab x tab y enter", cx);
            let text = open.text(cx);
            close(open.record.window, cx);
            text
        });
        let says = format!("{first:?}, {below:?}, {view_mode:?}");
        assert_eq!(texts[1], more(&texts[0]), "{says}");
        assert!(texts[1].ends_with(&format!("\n{below}\n")), "{says}");
        assert_eq!(texts[0].lines().count(), note.lines().count() + 1, "{says}");
    }
}

/// The caret is at the top and out of sight. The text beside the table stays
/// where it was scrolled to.
#[gpui_kit::test]
fn a_changed_cell_leaves_the_text_beside_it_in_place(cx: &mut TestAppContext) {
    let note = format!("| A | B |\n| --- | --- |\n{}", "| one | two |\n".repeat(80));
    let (_folder, open) = open(&note, ViewMode::Split, cx);
    wait_for_preview(&open, cx);
    let scrolled = |open: &Open, cx: &mut TestAppContext| {
        open.doc
            .read_with(cx, |doc, cx| doc.editor.read(cx).scroll_offset())
    };
    let mut window = VisualTestContext::from_window(open.record.window, cx);
    window.simulate_event(ScrollEvent {
        position: point(px(400.), px(400.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-300.))),
        ..Default::default()
    });
    let before = scrolled(&open, cx);
    assert!(before.y < px(-100.), "{before:?}");
    click_middle(&open, "note-table-cell-14-1", cx);
    type_in(&open, "x", cx);
    keys(&open, "enter", cx);
    assert!(open.text(cx).contains('x'));
    assert_eq!(scrolled(&open, cx), before);
}

/// Words are selected in the field with the pointer, and the button is let go
/// beside it. That is no click on the table or the database.
#[gpui_kit::test]
fn a_drag_out_of_a_field_opens_no_text(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    for name in ["note-table-cell-1-0", "base-cell-0-1", "base-search"] {
        for (right, down) in [(0., 60.), (260., 0.), (0., -60.)] {
            let (_folder, open) = open(DRAWN, ViewMode::Live, cx);
            let from = drawn_at(&open, name, cx).unwrap().center();
            click_middle(&open, name, cx);
            next_frame(&open, cx);
            let to = from + point(px(right), px(down));
            let mut window = VisualTestContext::from_window(open.record.window, cx);
            window.simulate_mouse_down(from, MouseButton::Left, Default::default());
            window.simulate_mouse_move(to, MouseButton::Left, Default::default());
            window.simulate_mouse_up(to, MouseButton::Left, Default::default());
            next_frame(&open, cx);
            assert_eq!(letter(&open, cx), DRAWN, "{name}, {right}, {down}");
            let in_field = open.update(cx, |_, window, cx| {
                (window.focused_input(cx)).is_some_and(|field| field.as_input().is_some())
            });
            assert!(in_field, "{name}, {right}, {down}");
            close(open.record.window, cx);
        }
    }
}

/// Runs a command as the menu bar and the palette do.
fn run(open: &Open, id: &str, cx: &mut TestAppContext) {
    let command = crate::actions::RunPaletteCommand { id: id.into() };
    cx.dispatch_action(open.record.window, command);
    next_frame(open, cx);
}

/// Puts the caret in Source at the word, wherever it is in the note.
fn find(open: &Open, word: &str, cx: &mut TestAppContext) {
    keys(open, "secondary-f", cx);
    type_in(open, word, cx);
    keys(open, "enter escape", cx);
}

/// Scrolls the note until what is drawn as `name` is in the window.
fn reach(open: &Open, name: &'static str, cx: &mut TestAppContext) {
    for _ in 0..200 {
        if drawn_at(open, name, cx).is_some_and(|at| at.bottom() < px(860.)) {
            return;
        }
        let mut window = VisualTestContext::from_window(open.record.window, cx);
        window.simulate_event(ScrollEvent {
            position: point(px(700.), px(400.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-120.))),
            ..Default::default()
        });
    }
    panic!("{name} is not in sight");
}

/// Live has no caret after Escape from a cell. The note's own has not moved
/// for that, and Source and Split write there, in sight and in the table.
#[gpui_kit::test]
fn source_and_split_have_the_caret_where_it_was_before_a_cell(cx: &mut TestAppContext) {
    const TABLE: &str = "| A | B |\n| --- | --- |\n| one | two |\n\nEnd.\n";
    let long = "A line of text.\n\n".repeat(60);
    for above in [
        "---\nstatus: draft\n---\n\nText.\n\n",
        "---\nstatus: draft\n---\n",
        "# Heading\n\n",
        "",
        &format!("---\nstatus: draft\n---\n\n{long}"),
    ] {
        for leave in ["escape", "end x enter escape"] {
            for view in ["secondary-2", "secondary-3"] {
                let note = format!("{above}{TABLE}");
                let (_folder, open) = open(&note, ViewMode::Source, cx);
                find(&open, "one", cx);
                keys(&open, "secondary-1", cx);
                keys(&open, "escape", cx);
                reach(&open, "note-table-cell-1-0", cx);
                click_middle(&open, "note-table-cell-1-0", cx);
                keys(&open, leave, cx);
                let now = open.text(cx);
                let says = format!("{:.40}, {leave}, {view}", above);
                assert!(writes_nothing(&open, cx), "{says}");

                keys(&open, view, cx);
                type_in(&open, "qwert", cx);
                let text = open.text(cx);
                assert_eq!(text, now.replacen("| one", "| qwertone", 1), "{says}");
                let seen = open.doc.read_with(cx, |doc, cx| {
                    let editor = doc.editor.read(cx);
                    let caret = editor.selected_range();
                    let caret = editor.range_to_bounds(&caret)?;
                    let pane = editor.input_bounds();
                    Some(caret.top() >= pane.top() && caret.bottom() <= pane.bottom())
                });
                assert_eq!(seen, Some(true), "{says}");

                // Back in Live it is a caret someone placed.
                keys(&open, "secondary-1", cx);
                assert!(!drawn(&open, cx), "{says}");
                assert_eq!(letter(&open, cx), text.replace("qwert", "qwertQ"), "{says}");
                close(open.record.window, cx);
            }
        }
    }
}

/// The same after a table that was just put in, which has the caret in its
/// first cell.
#[gpui_kit::test]
fn a_new_table_has_the_caret_in_source_and_split(cx: &mut TestAppContext) {
    for note in ["", "Text.\n", "# Heading\n", "---\nstatus: draft\n---\n"] {
        for view in ["secondary-2", "secondary-3"] {
            let (_folder, open) = open(note, ViewMode::Live, cx);
            click_middle(&open, "live-column", cx);
            run(&open, "insert_table", cx);
            keys(&open, "escape", cx);
            click_middle(&open, "note-table-cell-0-0", cx);
            keys(&open, "h tab i enter escape", cx);
            let now = open.text(cx);
            assert!(writes_nothing(&open, cx), "{note:?}");
            // Preview shows no caret, and gives none back.
            keys(&open, "secondary-4", cx);
            keys(&open, "secondary-1", cx);
            assert!(writes_nothing(&open, cx), "{note:?}");

            keys(&open, view, cx);
            type_in(&open, "qwert", cx);
            let text = open.text(cx);
            assert_eq!(text.replace("qwert", ""), now, "{note:?}, {view}");
            let line = text.lines().find(|line| line.contains("qwert")).unwrap();
            assert!(line.starts_with("| ") && line.ends_with("i |"), "{text:?}");
            close(open.record.window, cx);
        }
    }
}

/// An undo takes the cell back and places no caret. One that takes back what
/// was written in the text does, and so does a search. Letters and commands
/// change the note there.
#[gpui_kit::test]
fn a_real_place_in_live_gives_the_caret_back(cx: &mut TestAppContext) {
    let places = ["undo", "search", "click", "link"];
    for (how, command) in places.iter().flat_map(|how| [(*how, false), (*how, true)]) {
        let (_folder, open) = open(NOTE, ViewMode::Live, cx);
        click(&open, "live-block-3", cx);
        keys(&open, "end enter Q", cx);
        let written = open.text(cx);
        keys(&open, "secondary-2", cx);
        find(&open, "one", cx);
        keys(&open, "secondary-1 escape", cx);
        click_middle(&open, "note-table-cell-1-0", cx);
        keys(&open, "end x enter escape", cx);
        keys(&open, "secondary-z", cx);
        next_frame(&open, cx);
        assert_eq!(letter(&open, cx), written, "{how}");
        assert!(drawn(&open, cx), "{how}");
        match how {
            "undo" => {
                keys(&open, "secondary-z", cx);
                next_frame(&open, cx);
            }
            "search" => find(&open, "Below", cx),
            "link" => {
                open.update(cx, |ws, window, cx| {
                    ws.open_wikilink("#A heading", window, cx)
                });
                next_frame(&open, cx);
            }
            _ => click(&open, "live-block-2", cx),
        }
        let before = open.text(cx);
        if command {
            run(&open, "insert_horizontal_rule", cx);
            let after = open.text(cx);
            let rules = [&after, &before].map(|text| text.matches("---").count());
            assert_eq!(rules[0], rules[1] + 1, "{how}: {:?}", message(&open, cx));
        } else {
            let after = letter(&open, cx);
            assert_eq!(after.len(), before.len() + 1, "{how}: {after:?}");
        }
        assert!(drawn(&open, cx), "{how}");
        close(open.record.window, cx);
    }
}

const PUTS_IN: [&str; 7] = [
    "insert_link",
    "insert_horizontal_rule",
    "insert_callout",
    "insert_date",
    "insert_time",
    "insert_table",
    "insert_footnote",
];

/// In a note just opened, and after Escape from a cell with the caret in the
/// table.
#[gpui_kit::test]
fn a_command_with_no_caret_in_live_asks_for_a_click(cx: &mut TestAppContext) {
    let marks = [
        "toggle_bold",
        "heading_1",
        "toggle_task_list",
        "delete_line",
    ];
    for note in [NOTE, DRAWN] {
        for left_a_cell in [false, true] {
            for id in marks.iter().chain(&PUTS_IN) {
                let (_folder, open) = open(note, ViewMode::Source, cx);
                if left_a_cell {
                    find(&open, "two", cx);
                }
                keys(&open, "secondary-1", cx);
                if left_a_cell {
                    keys(&open, "escape", cx);
                    click_middle(&open, "note-table-cell-1-0", cx);
                    keys(&open, "escape", cx);
                }
                run(&open, id, cx);
                let says = message(&open, cx);
                assert_eq!(says.as_deref(), Some("Click in the text first."), "{id}");
                assert_eq!(open.text(cx), note, "{id}, {left_a_cell}");
                assert!(drawn(&open, cx), "{id}, {left_a_cell}");
                close(open.record.window, cx);
            }
        }
    }
}

/// Nothing shows where a picture, a link or a template would go. Without a
/// cell opened, they go where the caret is.
#[gpui_kit::test]
fn a_file_put_in_after_a_cell_asks_for_a_click(cx: &mut TestAppContext) {
    type Act = fn(
        &mut crate::app::Workspace,
        &std::path::Path,
        &mut Window,
        &mut Context<crate::app::Workspace>,
    );
    let acts: [(&str, Act); 4] = [
        ("a picture", |ws, file, window, cx| {
            ws.import_paths(&[file.with_file_name("Tide.png")], window, cx);
        }),
        ("a pasted picture", |ws, _, window, cx| {
            ws.import_image_bytes(&[1, 2, 3], "png", window, cx);
        }),
        ("a file in the tree", |ws, file, window, cx| {
            ws.insert_tree_link(file, window, cx);
        }),
        ("a template", |ws, file, window, cx| {
            let doc = ws.active_doc().unwrap().clone();
            ws.insert_template(doc, file, window, cx);
        }),
    ];
    for (name, act) in acts {
        for left_a_cell in [false, true] {
            let (folder, open) = open(NOTE, ViewMode::Source, cx);
            let root = folder.path().canonicalize().unwrap();
            let file = root.join("Boat.md");
            std::fs::write(&file, "A boat.\n").unwrap();
            std::fs::write(root.join("Tide.png"), "").unwrap();
            find(&open, "one", cx);
            keys(&open, "secondary-1", cx);
            if left_a_cell {
                keys(&open, "escape", cx);
                click_middle(&open, "note-table-cell-1-0", cx);
                keys(&open, "escape", cx);
            }
            open.update(cx, |ws, window, cx| act(ws, &file, window, cx));
            next_frame(&open, cx);
            let asked = message(&open, cx).as_deref() == Some("Click in the text first.");
            assert_eq!(asked, left_a_cell, "{name}");
            assert_eq!(open.text(cx) == NOTE, left_a_cell, "{name}");
            close(open.record.window, cx);
        }
    }
}

/// There is only one place in a note with no text, so none is asked for.
#[gpui_kit::test]
fn a_command_puts_its_text_in_a_new_note(cx: &mut TestAppContext) {
    type Act = fn(&Open, &mut TestAppContext);
    let begun: [(&str, Act); 4] = [
        ("empty", |_, _| {}),
        ("a title", |open, cx| {
            click_middle(open, "live-inline-title", cx);
            keys(open, "secondary-a", cx);
            type_in(open, "Plan", cx);
            keys(open, "enter", cx);
        }),
        ("a heading", |open, cx| {
            click_middle(open, "live-column", cx);
            type_in(open, "# Plan", cx);
        }),
        ("a heading, left", |open, cx| {
            click_middle(open, "live-column", cx);
            type_in(open, "# Plan", cx);
            keys(open, "escape", cx);
        }),
    ];
    for (name, begin) in begun {
        for id in PUTS_IN {
            let (_folder, mut open) = open("Text.\n", ViewMode::Live, cx);
            cx.dispatch_action(open.record.window, crate::actions::NewFile);
            next_frame(&open, cx);
            open.doc = open
                .workspace
                .read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
            assert_eq!(open.text(cx), "", "{name}, {id}");
            begin(&open, cx);
            let before = open.text(cx);
            run(&open, id, cx);
            let text = open.text(cx);
            assert_ne!(text, before, "{name}, {id}: {:?}", message(&open, cx));
            close(open.record.window, cx);
        }
    }
}

/// The key is held down, or the window draws slowly, and more is undone than
/// there is. The cell's text is not left selected for the next letter.
#[gpui_kit::test]
fn undo_again_and_again_leaves_the_caret_where_it_was(cx: &mut TestAppContext) {
    let marked = NOTE.replace("Above.", "Above.Q");
    for (changes, cells) in [("x enter escape", 1), ("x tab end y enter escape", 2)] {
        for undos in cells..cells + 3 {
            let (_folder, open) = open(NOTE, ViewMode::Live, cx);
            click(&open, "live-block-0", cx);
            keys(&open, "end", cx);
            click_middle(&open, "note-table-cell-1-0", cx);
            keys(&open, "end", cx);
            keys(&open, changes, cx);
            for _ in 0..undos {
                keys(&open, "secondary-z", cx);
            }
            next_frame(&open, cx);
            assert_eq!(open.text(cx), NOTE, "{changes}, {undos}");
            assert_eq!(letter(&open, cx), marked, "{changes}, {undos}");
            assert!(drawn(&open, cx), "{changes}, {undos}");
            close(open.record.window, cx);
        }
    }
}
