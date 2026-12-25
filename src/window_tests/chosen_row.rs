//! Where a screen reader finds the keyboard while the arrows choose in a list
//! or a menu. How Orca, Narrator or VoiceOver says it is not tested here.
use super::*;
use crate::headless::{close, press, Node};
use crate::settings::ViewMode;
use gpui_kit::{ScrollDelta, ScrollEvent};

/// The row that is marked as chosen, beside the current one in the outline.
fn chosen_row(reader: &ScreenReader, cx: &mut TestAppContext) -> Option<Node> {
    let mut nodes = reader.nodes(cx);
    nodes.retain(|node| node.is(Role::ListBoxOption) && node.selected == Some(true));
    nodes.retain(|node| !node.name.starts_with("Current section"));
    assert!(nodes.len() < 2, "{nodes:?}");
    nodes.pop()
}

/// That row is the place of the keyboard.
fn at_chosen_row(reader: &ScreenReader, cx: &mut TestAppContext) -> Node {
    let row = chosen_row(reader, cx).expect("a row is chosen");
    assert_eq!(reader.focus(cx), row);
    row
}

fn at_field(reader: &ScreenReader, cx: &mut TestAppContext) -> Node {
    let field = reader.focus(cx);
    assert!(field.is(Role::TextInput), "{field:?}");
    field
}

fn notes(count: usize) -> (tempfile::TempDir, PathBuf) {
    let (folder, root) = vault("Boats.\n");
    for ix in 0..count {
        std::fs::write(root.join(format!("Note {ix:03}.md")), "Text.\n").unwrap();
    }
    (folder, root)
}

fn wheel(window: AnyWindowHandle, by: f32, cx: &mut TestAppContext) {
    let mut drawn = VisualTestContext::from_window(window, cx);
    let position = drawn.debug_bounds("dialog-0").unwrap().center();
    drawn.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(by))),
        ..Default::default()
    });
    drawn.run_until_parked();
}

/// A key, or text, after which the field is the place again.
type Other = (&'static str, fn(AnyWindowHandle, &mut TestAppContext));

const OTHERS: [Other; 6] = [
    ("a letter", |window, cx| cx.simulate_input(window, "t")),
    ("left", |window, cx| press(window, "left", cx)),
    // Already there.
    ("end", |window, cx| press(window, "end end", cx)),
    ("shift-home", |window, cx| press(window, "shift-home", cx)),
    ("all", |window, cx| {
        cx.simulate_keystrokes(window, "secondary-a")
    }),
    ("the wheel", |window, cx| wheel(window, -4_000., cx)),
];

#[gpui_kit::test]
fn the_arrows_are_followed_in_quick_open(cx: &mut TestAppContext) {
    let (_folder, root) = notes(600);
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    cx.simulate_keystrokes(window, "secondary-p");
    let field = at_field(&reader, cx);
    // Down through more rows than there is room for, and back.
    let mut names = Vec::new();
    for _ in 0..40 {
        press(window, "down", cx);
        names.push(at_chosen_row(&reader, cx).name);
    }
    names.dedup();
    assert_eq!(names.len(), 40);
    names.pop();
    for name in names.iter().rev() {
        press(window, "up", cx);
        assert_eq!(&at_chosen_row(&reader, cx).name, name);
    }
    // Up from the first row goes around to the last, and down again.
    press(window, "up", cx);
    let first = at_chosen_row(&reader, cx);
    press(window, "up", cx);
    let last = at_chosen_row(&reader, cx);
    assert_eq!(last.name, "Note 599.md");
    press(window, "down", cx);
    assert_eq!(at_chosen_row(&reader, cx), first);
    for (what, act) in OTHERS {
        press(window, "down", cx);
        at_chosen_row(&reader, cx);
        act(window, cx);
        assert_eq!(at_field(&reader, cx).name, field.name, "{what}");
    }
    // One row, and none.
    cx.simulate_keystrokes(window, "secondary-a");
    cx.simulate_input(window, "note 321");
    at_field(&reader, cx);
    press(window, "down", cx);
    assert_eq!(at_chosen_row(&reader, cx).name, "Note 321.md");
    cx.simulate_input(window, "x");
    press(window, "down up", cx);
    at_field(&reader, cx);
    press(window, "backspace", cx);
    press(window, "up", cx);
    at_chosen_row(&reader, cx);
    // Escape empties the field and then closes the list, and the next one
    // starts at its field.
    cx.simulate_keystrokes(window, "escape");
    at_field(&reader, cx);
    press(window, "down", cx);
    at_chosen_row(&reader, cx);
    cx.simulate_keystrokes(window, "escape");
    let left = reader.focus(cx);
    assert!(
        !left.is(Role::ListBoxOption) && !left.is(Role::TextInput),
        "{left:?}"
    );
    cx.simulate_keystrokes(window, "secondary-p");
    assert_eq!(at_field(&reader, cx).name, field.name);
}

#[gpui_kit::test]
fn the_pointer_leaves_the_field_the_place_of_the_keyboard(cx: &mut TestAppContext) {
    let (_folder, root) = notes(20);
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    cx.simulate_keystrokes(window, "secondary-p");
    let point_at = |name: &str, cx: &mut TestAppContext| {
        let mut drawn = VisualTestContext::from_window(window, cx);
        let row = drawn.debug_bounds(format!("row:{name}").leak()).unwrap();
        drawn.simulate_mouse_move(row.center(), None, Default::default());
        drawn.run_until_parked();
    };
    cx.simulate_input(window, "note");
    point_at("Note 003.md", cx);
    assert_eq!(chosen_row(&reader, cx).unwrap().name, "Note 003.md");
    at_field(&reader, cx);
    cx.simulate_input(window, " 0");
    at_field(&reader, cx);
    // The arrows go on from the row under the pointer, until it moves on.
    point_at("Note 004.md", cx);
    press(window, "down", cx);
    assert_eq!(at_chosen_row(&reader, cx).name, "Note 005.md");
    point_at("Note 002.md", cx);
    assert_eq!(chosen_row(&reader, cx).unwrap().name, "Note 002.md");
    at_field(&reader, cx);
}

#[gpui_kit::test]
fn the_arrows_are_followed_among_commands(cx: &mut TestAppContext) {
    let (_folder, root) = notes(3);
    std::fs::write(root.join("Note.md"), "# Plan\n\n## Boat\n").unwrap();
    let mut settings = in_view(ViewMode::Live);
    settings.toolbar_layout.show_developer_tools = true;
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    // From the last row, which is a setting, up through every kind of row.
    for query in ["", "boat", "note 00", "line numbers"] {
        cx.simulate_keystrokes(window, "secondary-k");
        cx.simulate_input(window, query);
        at_field(&reader, cx);
        for _ in 0..30 {
            press(window, "up", cx);
            at_chosen_row(&reader, cx);
        }
        for _ in 0..4 {
            press(window, "down", cx);
            at_chosen_row(&reader, cx);
        }
        cx.simulate_keystrokes(window, "secondary-a backspace escape");
    }
    open.update(cx, |ws, window, cx| ws.open_tools_for(None, window, cx));
    at_field(&reader, cx);
    press(window, "down", cx);
    at_chosen_row(&reader, cx);
}

/// The item names the row, so what the row holds says only what is beside that.
#[gpui_kit::test]
fn a_row_says_its_name_once(cx: &mut TestAppContext) {
    let (_folder, root) = notes(1);
    std::fs::write(root.join("Empty.md"), "").unwrap();
    std::fs::write(root.join("Note.md"), "# Plan\n\nBoats.\n").unwrap();
    let mut settings = in_view(ViewMode::Live);
    settings.toolbar_layout.show_developer_tools = true;
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    let before = reader.names(Role::Label, cx);
    // The names of the rows, and what stands beside them.
    let rows = |cx: &mut TestAppContext| {
        let names = reader.names(Role::ListBoxOption, cx);
        let mut beside = reader.names(Role::Label, cx);
        for text in &before {
            let at = beside.iter().position(|label| label == text).unwrap();
            beside.remove(at);
        }
        for text in &beside {
            assert!(!names.iter().any(|name| text.contains(name)), "{text}");
        }
        (names.len(), beside)
    };
    cx.simulate_keystrokes(window, "secondary-p");
    let (count, mut beside) = rows(cx);
    beside.sort();
    // An empty note has nothing beside its name.
    assert_eq!((count, beside), (3, vec!["Boats.".into(), "Text.".into()]));
    cx.simulate_keystrokes(window, "escape secondary-k");
    assert!(!rows(cx).1.is_empty());
    cx.simulate_input(window, "plan");
    assert!(rows(cx).1.contains(&"L1".into()));
    cx.simulate_keystrokes(window, "escape escape");
    open.update(cx, |ws, window, cx| ws.open_tools_for(None, window, cx));
    // Only the shell has another name than its program.
    assert_eq!(rows(cx).1.len(), 1);
}

#[gpui_kit::test]
fn the_arrows_are_followed_in_the_search_of_a_vault(cx: &mut TestAppContext) {
    let (_folder, root) = notes(30);
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    cx.simulate_keystrokes(window, "secondary-shift-f");
    let answer = |text: &str, cx: &mut TestAppContext| {
        cx.simulate_keystrokes(window, "secondary-a");
        cx.simulate_input(window, text);
        for _ in 0..100 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(200));
            cx.run_until_parked();
            if !reader.names(Role::ListBoxOption, cx).is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    answer("text", cx);
    let field = at_field(&reader, cx);
    let mut names = Vec::new();
    for _ in 0..35 {
        press(window, "down", cx);
        names.push(at_chosen_row(&reader, cx).name);
    }
    names.dedup();
    assert_eq!(names.len(), 29, "it stops at the last of 30");
    for _ in 0..35 {
        press(window, "up", cx);
        at_chosen_row(&reader, cx);
    }
    for (what, act) in OTHERS {
        press(window, "down", cx);
        at_chosen_row(&reader, cx);
        act(window, cx);
        assert_eq!(at_field(&reader, cx).name, field.name, "{what}");
        answer("text", cx);
    }
    // A file changes on disk, and the rows go until the answer is there again.
    press(window, "down", cx);
    at_chosen_row(&reader, cx);
    open.update(cx, |ws, _, cx| {
        ws.vault_entity()
            .update(cx, |_, cx| cx.emit(VaultEvent::Files { changed: None }))
    });
    at_field(&reader, cx);
    answer("text", cx);
    // A click on a row chooses it and gives the keyboard to the field.
    press(window, "down", cx);
    let at = at_chosen_row(&reader, cx);
    let mut drawn = VisualTestContext::from_window(window, cx);
    let list = drawn.debug_bounds("dialog-0").unwrap();
    let other = point(list.left() + px(100.), list.center().y);
    drawn.simulate_click(other, Default::default());
    drawn.run_until_parked();
    assert_ne!(chosen_row(&reader, cx).unwrap(), at);
    at_field(&reader, cx);
    cx.simulate_input(window, "nothing has this");
    press(window, "down up", cx);
    at_field(&reader, cx);
}

/// The lists for a link, a tag, a block and an emoji come up while someone
/// writes, and what is written is what is told until an arrow is pressed.
#[gpui_kit::test]
fn the_arrows_are_followed_in_the_lists_of_a_note(cx: &mut TestAppContext) {
    // What makes the note the place again, with the list gone or not.
    let others: [Other; 6] = [
        ("a letter", |window, cx| cx.simulate_input(window, "o")),
        ("backspace", |window, cx| press(window, "backspace", cx)),
        ("left", |window, cx| press(window, "left", cx)),
        ("escape", |window, cx| press(window, "escape", cx)),
        ("enter", |window, cx| press(window, "enter", cx)),
        ("the wheel", |window, cx| {
            let mut drawn = VisualTestContext::from_window(window, cx);
            drawn.simulate_event(ScrollEvent {
                position: point(px(500.), px(500.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(-10.))),
                ..Default::default()
            });
        }),
    ];
    for view in [ViewMode::Source, ViewMode::Split, ViewMode::Live] {
        let (_folder, root) = notes(60);
        std::fs::write(root.join("Tags.md"), "#boat #bow #berth\n").unwrap();
        start(&in_view(view), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        let reader = ScreenReader::start(window, cx);
        let at_note = |what: &str, cx: &mut TestAppContext| {
            let _ = draw(&open, cx);
            let note = reader.focus(cx);
            let what = format!("{what}, {view:?}: {note:?}");
            assert!(note.is(Role::MultilineTextInput), "{what}");
        };
        for typed in ["[[n", "#b", "/h", ":sm"] {
            let list = |cx: &mut TestAppContext| {
                typing::put(&open, "", cx);
                cx.simulate_input(window, typed);
                at_note(typed, cx);
                let row = chosen_row(&reader, cx);
                row.unwrap_or_else(|| panic!("no list for {typed} in {view:?}"))
                    .name
            };
            let first = list(cx);
            press(window, "down", cx);
            let next = at_chosen_row(&reader, cx).name;
            assert_ne!(first, next);
            press(window, "up", cx);
            assert_eq!(at_chosen_row(&reader, cx).name, first);
            // Around to the last, which is further down than there is room for.
            press(window, "up", cx);
            assert_ne!(at_chosen_row(&reader, cx).name, first);
            press(window, "down", cx);
            assert_eq!(at_chosen_row(&reader, cx).name, first);
            for (what, act) in &others {
                list(cx);
                press(window, "down", cx);
                assert_eq!(at_chosen_row(&reader, cx).name, next);
                act(window, cx);
                at_note(&format!("{typed}, {what}"), cx);
            }
        }
        close(window, cx);
    }
}

/// The values a column has are offered under the cell that is being written in.
#[gpui_kit::test]
fn the_arrows_are_followed_in_a_cell_of_a_database(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    for (name, properties) in [
        ("Ark", "status: done\ntags: [sea]"),
        ("Bow", "status: active\ntags: [sail, oar]"),
        ("Cog", "status: late\ntags: []"),
    ] {
        let text = format!("---\n{properties}\n---\nText.\n");
        std::fs::write(root.join(format!("{name}.md")), text).unwrap();
    }
    let fleet = "filters: file.name != \"Note.md\"\nviews:\n  - type: table\n    name: All\n    \
                 order: [file.name, status, tags]\n";
    std::fs::write(root.join("Fleet.base"), fleet).unwrap();
    start(&in_view(ViewMode::Live), cx);
    let open = Open::with(&root, "Fleet.base", cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    let keys = |keys: &'static str, cx: &mut TestAppContext| {
        for key in keys.split(' ') {
            press(window, key, cx);
            frames(&open, cx);
        }
    };
    let field = |cx: &mut TestAppContext| at_field(&reader, cx).name;
    frames(&open, cx);
    keys("right enter", cx);
    assert_eq!(field(cx), "Edit status · Ark");
    let row = |cx: &mut TestAppContext| at_chosen_row(&reader, cx).name;
    // Past either end of the list the field has the arrows again.
    keys("down", cx);
    let first = row(cx);
    keys("down", cx);
    let second = row(cx);
    assert_ne!(first, second);
    keys("up", cx);
    assert_eq!(row(cx), first);
    keys("up", cx);
    assert_eq!(field(cx), "Edit status · Ark");
    keys("up down", cx);
    assert_eq!(field(cx), "Edit status · Ark");
    for (what, act) in &OTHERS[..5] {
        keys("down", cx);
        row(cx);
        act(window, cx);
        assert_eq!(field(cx), "Edit status · Ark", "{what}");
        // As it was, with all of its values again.
        keys("escape enter", cx);
    }
    // A value of a list is taken, and the field goes on.
    keys("escape right enter down", cx);
    let taken = row(cx);
    keys("enter", cx);
    assert_eq!(field(cx), "Edit tags · Ark");
    keys("enter escape", cx);
    let boat = std::fs::read_to_string(root.join("Ark.md")).unwrap();
    assert!(boat.contains(&taken), "{taken} in {boat}");
}

/// A row is named by where it is drawn, and that changes with the view while
/// the note keeps the keyboard and its list.
#[gpui_kit::test]
fn a_note_that_gets_another_view_lets_the_row_go(cx: &mut TestAppContext) {
    let (_folder, root) = notes(20);
    start(&in_view(ViewMode::Source), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    typing::put(&open, "", cx);
    cx.simulate_input(window, "[[n");
    for view in [ViewMode::Split, ViewMode::Source] {
        press(window, "down", cx);
        let row = at_chosen_row(&reader, cx);
        open.update(cx, |ws, window, cx| ws.set_view_mode(view, window, cx));
        let _ = draw(&open, cx);
        assert_eq!(chosen_row(&reader, cx).unwrap().name, row.name, "{view:?}");
        let note = reader.focus(cx);
        assert!(note.is(Role::MultilineTextInput), "{view:?}: {note:?}");
        press(window, "down", cx);
        assert_ne!(at_chosen_row(&reader, cx).name, row.name);
    }
}

/// So does a cell, when another note comes above the one it is in.
#[gpui_kit::test]
fn a_cell_that_moves_down_lets_the_value_go(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let add = |name: &str| {
        let text = format!("---\nstatus: is {name}\n---\nText.\n");
        std::fs::write(root.join(format!("{name}.md")), text).unwrap();
    };
    for name in ["Bow", "Cog", "Dory"] {
        add(name);
    }
    let fleet = "filters: file.name != \"Note.md\"\nviews:\n  - type: table\n    name: All\n    \
                 order: [file.name, status]\n";
    std::fs::write(root.join("Fleet.base"), fleet).unwrap();
    start(&in_view(ViewMode::Live), cx);
    let open = Open::with(&root, "Fleet.base", cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    frames(&open, cx);
    for key in ["right", "enter", "down"] {
        press(window, key, cx);
        frames(&open, cx);
    }
    let row = at_chosen_row(&reader, cx);
    add("Ark");
    open.update(cx, |ws, _, cx| {
        ws.vault.update(cx, |vault, cx| vault.refresh(cx))
    });
    let _ = draw(&open, cx);
    frames(&open, cx);
    assert_eq!(chosen_row(&reader, cx).unwrap().name, row.name);
    assert_eq!(at_field(&reader, cx).name, "Edit status · Bow");
    press(window, "down", cx);
    assert_ne!(at_chosen_row(&reader, cx).name, row.name);
}

#[gpui_kit::test]
fn the_arrows_are_followed_among_the_attachments(cx: &mut TestAppContext) {
    let (_folder, root) = vault("[[Sea 07.pdf]]\n");
    for ix in 0..40 {
        std::fs::write(root.join(format!("Sea {ix:02}.pdf")), "PDF").unwrap();
    }
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    open.update(cx, |ws, window, cx| {
        ws.run_palette_hotkey("browse_attachments", window, cx)
    });
    // The files are read on another thread.
    let listed = |rows: std::ops::Range<usize>, cx: &mut TestAppContext| {
        for _ in 0..200 {
            let _ = draw(&open, cx);
            if rows.contains(&reader.names(Role::ListBoxOption, cx).len()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("no list of {rows:?}");
    };
    listed(9..40, cx);
    let field = at_field(&reader, cx);
    assert_eq!(field.name, "Filter attachments");
    let mut names = Vec::new();
    for _ in 0..45 {
        press(window, "down", cx);
        names.push(at_chosen_row(&reader, cx).name);
    }
    names.dedup();
    assert_eq!(names.len(), 39, "it stops at the last of 40");
    assert_eq!(names[6], "Sea 07.pdf, 3 B, Used");
    assert_eq!(names[38], "Sea 39.pdf, 3 B, Unused");
    for (what, act) in &OTHERS[..5] {
        cx.simulate_keystrokes(window, "secondary-a");
        cx.simulate_input(window, "sea");
        press(window, "down", cx);
        at_chosen_row(&reader, cx);
        act(window, cx);
        assert_eq!(at_field(&reader, cx).name, field.name, "{what}");
    }
    // The row goes with its file.
    cx.simulate_keystrokes(window, "secondary-a");
    cx.simulate_input(window, "sea");
    for _ in 0..45 {
        press(window, "down", cx);
    }
    assert_eq!(at_chosen_row(&reader, cx).name, names[38]);
    for ix in 8..40 {
        std::fs::remove_file(root.join(format!("Sea {ix:02}.pdf"))).unwrap();
    }
    open.update(cx, |ws, _, cx| {
        ws.vault_entity()
            .update(cx, |_, cx| cx.emit(VaultEvent::Files { changed: None }))
    });
    listed(8..9, cx);
    at_field(&reader, cx);
    press(window, "down", cx);
    at_chosen_row(&reader, cx);
    cx.simulate_input(window, "nothing has this");
    press(window, "down up", cx);
    at_field(&reader, cx);
}

/// The entry that is marked as chosen in the menu with the keyboard is the
/// place of it.
fn at_entry(reader: &ScreenReader, name: &str, cx: &mut TestAppContext) {
    let entry = reader.focus(cx);
    assert!(entry.is(Role::MenuItem), "{entry:?}");
    assert_eq!((&entry.name[..], entry.selected), (name, Some(true)));
}

#[gpui_kit::test]
fn the_arrows_are_followed_in_menus_and_the_menus_in_them(cx: &mut TestAppContext) {
    let (_folder, root) = notes(1);
    std::fs::write(root.join("Note.md"), "---\nstatus: draft\n---\n").unwrap();
    let fleet = "views:\n  - type: table\n    order: [status]\n";
    std::fs::write(root.join("Fleet.base"), fleet).unwrap();
    start(&in_view(ViewMode::Live), cx);
    let open = Open::with(&root, "Fleet.base", cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    let mut drawn = draw(&open, cx);
    let rows = drawn.debug_bounds("base-rows").unwrap();
    let heading = rows.origin + point(px(40.), px(-12.));
    drawn.simulate_mouse_down(heading, MouseButton::Right, Default::default());
    drawn.simulate_mouse_up(heading, MouseButton::Right, Default::default());
    drawn.run_until_parked();
    // Nothing is chosen yet, so the menu is the place.
    let menu = reader.focus(cx);
    assert!(menu.is(Role::Menu), "{menu:?}");
    let mut entries = reader.names(Role::MenuItem, cx);
    let mut names = Vec::new();
    for _ in &entries {
        press(window, "down", cx);
        names.push(reader.focus(cx).name);
        at_entry(&reader, &names[names.len() - 1], cx);
    }
    let (first, last) = (&names[0], &names[names.len() - 1]);
    press(window, "down", cx);
    at_entry(&reader, first, cx);
    press(window, "up", cx);
    at_entry(&reader, last, cx);
    let mut walked = names.clone();
    walked.sort();
    entries.sort();
    assert_eq!(walked, entries);
    // Into the menu of an entry, and back to the entry.
    while reader.focus(cx).name != "Summarise" {
        press(window, "up", cx);
    }
    press(window, "right", cx);
    at_entry(&reader, "No summary", cx);
    press(window, "up", cx);
    let inner = reader.focus(cx).name;
    assert!(!names.contains(&inner), "{inner}");
    at_entry(&reader, &inner, cx);
    press(window, "left", cx);
    at_entry(&reader, "Summarise", cx);
    press(window, "down", cx);
    at_entry(&reader, "Column width…", cx);
    // The pointer chooses in a menu too, until it leaves the entries.
    drawn.simulate_mouse_move(heading + point(px(40.), px(16.)), None, Default::default());
    drawn.run_until_parked();
    at_entry(&reader, first, cx);
    drawn.simulate_mouse_move(point(px(2.), px(2.)), None, Default::default());
    drawn.run_until_parked();
    assert_eq!(reader.focus(cx), menu);
    press(window, "down", cx);
    at_entry(&reader, first, cx);
    cx.simulate_keystrokes(window, "escape");
    let left = reader.focus(cx);
    assert!(!left.is(Role::MenuItem) && !left.is(Role::Menu), "{left:?}");
}
