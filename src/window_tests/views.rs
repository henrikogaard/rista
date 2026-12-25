//! The keyboard and a screen reader in the views of a database.
use super::*;
use crate::headless::press;
use crate::live_editor::LiveView;
use crate::settings::ViewMode;
use gpui_kit::{accesskit, AccessibleAction, Element as _, InteractiveElement as _};
use gpui_kit::{Focusable as _, ScrollDelta, ScrollEvent};

/// A folder with `notes` and a database that shows them as `view` says.
fn database(notes: &[(String, &str)], views: &str) -> (tempfile::TempDir, PathBuf) {
    let (folder, root) = vault("Text.\n");
    for (name, properties) in notes {
        let text = format!("---\n{properties}\n---\nText.\n");
        std::fs::write(root.join(format!("{name}.md")), text).unwrap();
    }
    // In a note the database would show its own file too.
    let filters = "    - file.name != \"Note.md\"\n    - file.ext == \"md\"";
    let fleet = format!("filters:\n  and:\n{filters}\nviews:\n{views}");
    std::fs::write(root.join("Fleet.base"), fleet).unwrap();
    (folder, root)
}

fn boats() -> Vec<(String, &'static str)> {
    [
        ("Ark", "status: done\nsize: 9\nafloat: true"),
        ("Bow", "status: active\nsize: 4\nafloat: false"),
        ("Cog", "status: done\nsize: 7\nafloat: true"),
    ]
    .map(|(name, properties)| (name.to_owned(), properties))
    .to_vec()
}

fn many(count: usize) -> Vec<(String, &'static str)> {
    let status = ["status: active", "status: done", "status: late"];
    (0..count)
        .map(|ix| (format!("Boat {ix:03}"), status[ix % 3]))
        .collect()
}

const TABLE_VIEW: &str =
    "  - type: table\n    name: All\n    order: [file.name, status, size, afloat]\n";
const BOARD: &str = "  - type: kanban\n    name: Board\n    order: [file.name, status, size]\n    \
                     groupBy: status\n";

fn open(root: &Path, cx: &mut TestAppContext) -> Open {
    start(&in_view(ViewMode::Live), cx);
    let open = Open::with(root, "Fleet.base", cx);
    // The room for the tabs and the cards is known once it was drawn.
    frames(&open, cx);
    open
}

/// The role and the name of what has the keyboard after `keys`.
fn after(open: &Open, keys: &'static str, cx: &mut TestAppContext) -> (String, String) {
    for key in keys.split_whitespace() {
        press(open.record.window, key, cx);
        frames(open, cx);
    }
    let focus = ScreenReader::start(open.record.window, cx).focus(cx);
    (focus.role, focus.name)
}

/// The name of the button that has the keyboard after `keys`.
fn button(open: &Open, keys: &'static str, cx: &mut TestAppContext) -> String {
    let (role, name) = after(open, keys, cx);
    assert_eq!(role, "Button", "{keys}: {name}");
    name
}

/// The name of a group of rows. Windows reads whether it is folded by itself.
fn group(name: &str, open: bool) -> String {
    match (cfg!(windows), open) {
        (true, _) => name.to_owned(),
        (_, true) => format!("{name} · expanded"),
        (_, false) => format!("{name} · collapsed"),
    }
}

fn stops(open: &Open, cx: &mut TestAppContext) -> u64 {
    ScreenReader::start(open.record.window, cx).stops(cx)
}

#[gpui_kit::test]
fn the_arrows_go_through_a_table_and_return_opens_or_edits(cx: &mut TestAppContext) {
    let (_folder, root) = database(&boats(), TABLE_VIEW);
    let open = open(&root, cx);
    // It has the keyboard as soon as it is open.
    for (keys, name) in [
        ("", "Open Ark"),
        ("right", "status: done · Ark"),
        ("down", "status: active · Bow"),
        ("right", "size: 4 · Bow"),
        ("end", "afloat: No · Bow"),
        ("right", "afloat: No · Bow"),
        ("home", "Open Bow"),
        ("pagedown", "Open Cog"),
        ("pageup", "Sort by Name"),
        ("right up", "Sort by status"),
    ] {
        assert_eq!(button(&open, keys, cx), name, "{keys}");
    }
    // Return on a heading sorts, and again the other way.
    assert_eq!(button(&open, "enter", cx), "Sort by status · ascending");
    assert_eq!(button(&open, "down", cx), "status: active · Bow");
    assert_eq!(button(&open, "up enter", cx), "Sort by status · descending");
    assert_eq!(button(&open, "enter", cx), "Sort by status");
    // The first row again, with its field.
    let boat = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
    assert_eq!(button(&open, "down", cx), "status: done · Ark");
    let field = |keys, cx: &mut TestAppContext| {
        let (role, name) = after(&open, keys, cx);
        assert_eq!(role, "TextInput", "{keys}: {name}");
        name
    };
    assert_eq!(field("enter", cx), "Edit status · Ark");
    cx.simulate_input(open.record.window, "ly");
    assert_eq!(button(&open, "escape", cx), "status: done · Ark");
    assert!(boat("Ark.md").contains("status: done\n"));
    // Return in the field goes a row down, says whose field it is now, and the
    // arrows go on from there.
    after(&open, "enter end", cx);
    cx.simulate_input(open.record.window, "?");
    assert_eq!(field("enter", cx), "Edit status · Bow");
    assert!(boat("Ark.md").contains("status: done?\n"));
    assert_eq!(button(&open, "escape", cx), "status: active · Bow");
    // A yes or no turns where it stands.
    assert_eq!(button(&open, "end", cx), "afloat: No · Bow");
    assert_eq!(button(&open, "space", cx), "afloat: Yes · Bow");
    assert!(boat("Bow.md").contains("afloat: true\n"));
    after(&open, "home enter", cx);
    let shown = |cx: &mut TestAppContext| {
        open.workspace
            .read_with(cx, |ws, cx| ws.active_document_path(cx))
    };
    assert_eq!(shown(cx), Some(root.join("Bow.md")));
}

#[gpui_kit::test]
fn a_group_of_a_table_folds_from_the_keyboard(cx: &mut TestAppContext) {
    let views = "  - type: table\n    name: All\n    order: [file.name, status, size]\n    \
                 groupBy: status\n";
    let (_folder, root) = database(&boats(), views);
    let open = open(&root, cx);
    let state = |name: &str, cx: &mut TestAppContext| {
        let reader = ScreenReader::start(open.record.window, cx);
        reader.one(Role::Button, name, cx).expanded
    };
    let (active, done) = (group("active · 1", true), group("done · 2", true));
    assert_eq!(button(&open, "", cx), active);
    assert_eq!(state(&active, cx), Some(true));
    // The arrows keep to their column past the line of a group.
    assert_eq!(button(&open, "down right right", cx), "size: 4 · Bow");
    assert_eq!(button(&open, "down", cx), done);
    assert_eq!(button(&open, "down", cx), "size: 9 · Ark");
    let folded = group("done · 2", false);
    assert_eq!(button(&open, "up enter", cx), folded);
    assert_eq!(state(&folded, cx), Some(false));
    assert_eq!(button(&open, "down", cx), folded);
    assert_eq!(button(&open, "space down", cx), "size: 9 · Ark");
}

#[gpui_kit::test]
fn the_arrows_go_through_a_board(cx: &mut TestAppContext) {
    let (_folder, root) = database(&boats(), BOARD);
    let open = open(&root, cx);
    for (keys, name) in [
        ("", "Open Bow · status: active, size: 4"),
        ("right", "Open Ark · status: done, size: 9"),
        ("down", "Open Cog · status: done, size: 7"),
        ("down", "New · done"),
        // A shorter column has nothing beside it.
        ("left", "New · active"),
        ("right", "New · done"),
        ("home", "Open Ark · status: done, size: 9"),
        ("end", "New · done"),
    ] {
        assert_eq!(button(&open, keys, cx), name, "{keys}");
    }
    let reader = ScreenReader::start(open.record.window, cx);
    reader.one(Role::Group, "active · 1", cx);
    reader.one(Role::Group, "done · 2", cx);
    after(&open, "enter", cx);
    let made = std::fs::read_to_string(root.join("Untitled.md")).unwrap();
    assert!(made.starts_with("---\nstatus: \"done\"\n---\n"), "{made}");
}

#[gpui_kit::test]
fn a_large_view_has_no_more_stops_than_a_small_one(cx: &mut TestAppContext) {
    let views = [
        TABLE_VIEW,
        BOARD,
        "  - type: cards\n    name: Cards\n    order: [file.name, status]\n",
        "  - type: list\n    name: List\n    order: [file.name, status]\n",
    ];
    for view in views {
        let stops = [3, 120].map(|count| {
            let (_folder, root) = database(&many(count), view);
            let open = open(&root, cx);
            let stops = stops(&open, cx);
            close(open.record.window, cx);
            stops
        });
        assert_eq!(stops[0], stops[1], "{view}");
    }
}

#[gpui_kit::test]
fn what_the_arrows_are_at_is_in_sight(cx: &mut TestAppContext) {
    let wide = "  - type: table\n    name: All\n    order: [file.name, status, size]\n    \
                columnSize: {status: 260, size: 300}\n";
    let sized = size(px(760.), px(420.));
    for (view, first, keys, last) in [
        (
            BOARD,
            "card-Boat 000",
            "right right end up",
            "card-Boat 119",
        ),
        (
            wide,
            "base-cell-0-1",
            "pagedown pagedown end",
            "base-cell-20-2",
        ),
    ] {
        let (_folder, root) = database(&many(120), view);
        let open = open(&root, cx);
        draw(&open, cx).simulate_resize(sized);
        frames(&open, cx);
        let page = Bounds::new(Point::default(), sized);
        // The window clips what is outside it, and so does the database.
        let seen = |name: &'static str, cx: &mut TestAppContext| {
            let mut drawn = draw(&open, cx);
            let toolbar = drawn.debug_bounds("base-toolbar").unwrap();
            let at = drawn.debug_bounds(name).unwrap();
            let within = page.contains(&at.origin) && page.contains(&at.bottom_right());
            within && at.top() >= toolbar.bottom() && at.left() >= toolbar.left()
        };
        assert!(seen(first, cx), "{first}");
        assert!(!seen(last, cx), "{last}");
        button(&open, keys, cx);
        assert!(seen(last, cx), "{last}");
        button(&open, "home pageup pageup left left", cx);
        assert!(seen(first, cx), "{first}");
    }
}

#[gpui_kit::test]
fn the_arrows_go_from_card_to_card_as_they_lie(cx: &mut TestAppContext) {
    let cards = "  - type: cards\n    name: Cards\n    order: [file.name, status]\n    \
                 groupBy: status\n";
    let (_folder, root) = database(&many(30), cards);
    for (ui_font_size, width) in [(13., 900.), (13., 1300.), (20., 1000.)] {
        let settings = Settings {
            ui_font_size,
            ..in_view(ViewMode::Live)
        };
        start(&settings, cx);
        let open = Open::with(&root, "Fleet.base", cx);
        draw(&open, cx).simulate_resize(size(px(width), px(700.)));
        frames(&open, cx);
        let at = |keys, cx: &mut TestAppContext| {
            let name = button(&open, keys, cx);
            let name = name.strip_prefix("Open ").unwrap();
            let name = name.split(" · ").next().unwrap();
            let name = format!("card-{name}").leak();
            draw(&open, cx).debug_bounds(name).unwrap()
        };
        let first = at("pageup home", cx);
        let below = at("down", cx);
        assert_eq!(below.left(), first.left(), "{width}");
        assert!(below.top() >= first.bottom(), "{width}");
        // The one beside it, and then the last of the line.
        let beside = at("up right", cx);
        assert_eq!(beside.top(), first.top(), "{width}");
        assert!(beside.left() >= first.right(), "{width}");
        let last = at("end", cx);
        assert_eq!(last.top(), first.top(), "{width}");
        assert_eq!(at("right", cx), last, "{width}");
        // Past the end of a group to the first line of the next.
        let next = at("home down down down down", cx);
        assert_eq!(next.left(), first.left(), "{width}");
        close(open.record.window, cx);
    }
}

#[gpui_kit::test]
fn cards_and_lines_say_their_group_and_what_they_show(cx: &mut TestAppContext) {
    for kind in ["cards", "list"] {
        let view = format!(
            "  - type: {kind}\n    name: All\n    \
             order: [file.name, file.ext, size, afloat, status]\n    groupBy: status\n"
        );
        let (_folder, root) = database(&boats(), &view);
        let open = open(&root, cx);
        let bow = "Open Bow · status: active, File type: md, size: 4, afloat: No";
        assert_eq!(button(&open, "", cx), bow);
        assert_eq!(
            button(&open, "down", cx),
            "Open Ark · status: done, File type: md, size: 9, afloat: Yes"
        );
        let reader = ScreenReader::start(open.record.window, cx);
        reader.one(Role::Heading, "active · 1", cx);
        reader.one(Role::Heading, "done · 2", cx);
        if kind == "list" {
            assert!(button(&open, "end", cx).starts_with("Open Cog"));
            assert_eq!(button(&open, "home", cx), bow);
        }
        close(open.record.window, cx);
    }
}

#[gpui_kit::test]
fn the_arrows_go_along_the_tabs_of_the_views(cx: &mut TestAppContext) {
    let (_folder, root) = database(&boats(), &format!("{TABLE_VIEW}{BOARD}"));
    let open = open(&root, cx);
    let selected = |cx: &mut TestAppContext| {
        let reader = ScreenReader::start(open.record.window, cx);
        reader.one(Role::TabList, "Views", cx);
        let mut tabs = reader.nodes(cx);
        tabs.retain(|node| node.is(Role::Tab) && node.selected == Some(true));
        tabs.into_iter().map(|tab| tab.name).collect::<Vec<_>>()
    };
    let tab = |name: &str| ("Tab".to_owned(), name.to_owned());
    let mut at = after(&open, "", cx);
    for _ in 0..12 {
        if at == tab("All") {
            break;
        }
        at = after(&open, "shift-tab", cx);
    }
    assert_eq!(at, tab("All"));
    assert_eq!(after(&open, "right", cx), tab("Board"));
    assert_eq!(after(&open, "right", cx), tab("All"));
    assert_eq!(after(&open, "end", cx), tab("Board"));
    assert_eq!(selected(cx), ["Fleet.base", "All"]);
    assert_eq!(after(&open, "enter", cx), tab("Board"));
    assert_eq!(selected(cx), ["Fleet.base", "Board"]);
}

#[gpui_kit::test]
fn a_database_takes_the_keyboard_and_gives_it_on(cx: &mut TestAppContext) {
    let (_folder, root) = database(&boats(), TABLE_VIEW);
    start(&in_view(ViewMode::Live), cx);
    let open = Open::with(&root, "Note.md", cx);
    let window = open.record.window;
    open.update(cx, |ws, window, cx| {
        ws.open_document_new_tab(root.join("Fleet.base"), window, cx)
    });
    frames(&open, cx);
    assert_eq!(button(&open, "", cx), "Open Ark");
    // The keys of the app work from there, and the list gives it back.
    cx.simulate_keystrokes(window, "secondary-k");
    assert_eq!(after(&open, "", cx).0, "TextInput");
    cx.simulate_keystrokes(window, "escape");
    assert_eq!(button(&open, "right", cx), "status: done · Ark");
    // With no row on show it is at the headings, and then at a row again.
    let search = |text: &str, cx: &mut TestAppContext| {
        cx.simulate_keystrokes(window, "secondary-f");
        cx.simulate_keystrokes(window, "secondary-a backspace");
        cx.simulate_input(window, text);
        frames(&open, cx);
        open.update(cx, |ws, window, cx| ws.refocus(window, cx));
        button(&open, "", cx)
    };
    assert_eq!(search("nothing", cx), "Sort by status");
    assert_eq!(search("cog", cx), "Sort by status");
    assert_eq!(button(&open, "down", cx), "status: done · Cog");
    cx.simulate_keystrokes(window, "secondary-w");
    frames(&open, cx);
    assert_eq!(after(&open, "", cx).1, "Note");
    cx.simulate_input(window, "x");
    assert_eq!(open.text(cx), "xText.\n");
}

#[gpui_kit::test]
fn a_database_in_a_note_is_one_stop_and_writes_nothing_in_the_note(cx: &mut TestAppContext) {
    let (_folder, root) = database(&boats(), TABLE_VIEW);
    let note = format!("Above.\n\n```base\nviews:\n{TABLE_VIEW}```\n\nBelow.\n");
    std::fs::write(root.join("Note.md"), &note).unwrap();
    start(&in_view(ViewMode::Live), cx);
    let open = Open::with(&root, "Note.md", cx);
    frames(&open, cx);
    let mut at = after(&open, "", cx).1;
    for _ in 0..90 {
        if at == "Open Ark" && button(&open, "right", cx) == "status: done · Ark" {
            break;
        }
        at = after(&open, "tab", cx).1;
    }
    // A cell that was opened with the keyboard gives it back to the table.
    after(&open, "enter", cx);
    assert_eq!(button(&open, "escape", cx), "status: done · Ark");
    assert_eq!(button(&open, "down", cx), "status: active · Bow");
    cx.simulate_input(open.record.window, "x");
    assert_ne!(after(&open, "tab", cx).1, "size: 4 · Bow");
    assert_eq!(open.text(cx), note);
}

/// A click brings no caret to a note, so what is typed after it has no place
/// there. With the caret in the note it goes on there.
#[gpui_kit::test]
fn a_letter_after_a_clicked_cell_is_not_written_on_the_first_line(cx: &mut TestAppContext) {
    let (_folder, root) = database(&boats(), TABLE_VIEW);
    let spec = std::fs::read_to_string(root.join("Fleet.base")).unwrap();
    let fence = format!("Above.\n\n```base\n{spec}```\n\nBelow.\n");
    for note in [fence, "Above.\n\n![[Fleet.base]]\n\nBelow.\n".to_owned()] {
        for view_mode in [ViewMode::Live, ViewMode::Preview] {
            // The status of a boat, and whether it is afloat.
            for (cell, keys) in [
                ("base-cell-0-1", "escape"),
                ("base-cell-2-1", "enter"),
                ("base-cell-1-3", "tab shift-tab"),
            ] {
                std::fs::write(root.join("Note.md"), &note).unwrap();
                start(&in_view(view_mode), cx);
                let open = Open::with(&root, "Note.md", cx);
                frames(&open, cx);
                let mut drawn = draw(&open, cx);
                let at = drawn.debug_bounds(cell).unwrap().center();
                drawn.simulate_click(at, Default::default());
                frames(&open, cx);
                let says = format!("{view_mode:?}, {cell}, {keys}");
                let at = button(&open, keys, cx);
                assert!(at.contains(": "), "{says}: {at}");
                cx.simulate_input(open.record.window, "x");
                cx.simulate_keystrokes(open.record.window, "enter escape");
                assert_eq!(open.text(cx), note, "{says}");
                close(open.record.window, cx);
            }
        }
    }
}

#[gpui_kit::test]
fn a_click_in_a_database_file_goes_on_with_the_arrows(cx: &mut TestAppContext) {
    let (_folder, root) = database(&boats(), &format!("{TABLE_VIEW}{BOARD}"));
    let open = open(&root, cx);
    let window = open.record.window;
    let click = |name: &'static str, cx: &mut TestAppContext| {
        // The keyboard is somewhere else.
        cx.simulate_keystrokes(window, "secondary-f");
        let mut drawn = draw(&open, cx);
        let at = drawn.debug_bounds(name).unwrap();
        // The free end of the toolbar is under its padding.
        let at = match name {
            "base-toolbar" => at.origin + point(px(3.), px(3.)),
            _ => at.center(),
        };
        drawn.simulate_click(at, Default::default());
        frames(&open, cx);
    };
    // A yes or no turns, and the arrows are at it.
    click("base-cell-1-3", cx);
    assert_eq!(button(&open, "", cx), "afloat: Yes · Bow");
    assert_eq!(button(&open, "down", cx), "afloat: Yes · Cog");
    // On an empty spot they are where they were.
    click("base-toolbar", cx);
    assert_eq!(button(&open, "left", cx), "size: 7 · Cog");
    click("base-view-1", cx);
    assert_eq!(button(&open, "down", cx), "New · active");
    click("base-view-0", cx);
    assert_eq!(button(&open, "down", cx), "Open Bow");
    // A field keeps the keyboard.
    click("base-search", cx);
    assert_eq!(after(&open, "", cx).0, "TextInput");
}

/// The same tags in two notes are one group, and a list and a text that read
/// the same are two.
#[gpui_kit::test]
fn the_arrows_reach_every_row_of_groups_that_read_the_same(cx: &mut TestAppContext) {
    let notes = [
        ("A", "tags: [x]"),
        ("B", "tags: [y]"),
        ("C", "tags: [x]"),
        ("D", "tags: [y]"),
        ("E", "tags: x"),
        ("F", "tags: y"),
        ("G", "tags: 1"),
        ("H", "tags: 2"),
        ("I", "tags: \"1\""),
        ("J", "tags: \"2\""),
    ]
    .map(|(name, tags)| (name.to_owned(), tags));
    let views = "  - type: table\n    name: All\n    order: [file.name, tags]\n    \
                 groupBy: tags\n";
    let (_folder, root) = database(&notes, views);
    let open = open(&root, cx);
    let mut seen = vec![button(&open, "", cx)];
    for _ in 0..20 {
        let next = button(&open, "down", cx);
        if seen.last() == Some(&next) {
            break;
        }
        seen.push(next);
    }
    let rows: Vec<&str> = (seen.iter())
        .filter_map(|name| name.strip_prefix("Open "))
        .collect();
    let mut every = rows.clone();
    every.sort_unstable();
    let names = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"];
    assert_eq!(every, names, "{seen:#?}");
    assert_eq!(seen.len(), 10 + 8, "{seen:#?}");
}

/// A group is as wide as the columns, but what it says and its ring are not
/// scrolled out of sight with them.
#[gpui_kit::test]
fn a_group_in_a_wide_table_stays_in_sight(cx: &mut TestAppContext) {
    let views = "  - type: table\n    name: All\n    order: [file.name, status, size]\n    \
                 columnSize: {status: 460, size: 500}\n    groupBy: status\n";
    let (_folder, root) = database(&boats(), views);
    let open = open(&root, cx);
    draw(&open, cx).simulate_resize(size(px(900.), px(600.)));
    frames(&open, cx);
    let band = |cx: &mut TestAppContext| {
        let mut drawn = draw(&open, cx);
        let pane = drawn.debug_bounds("base-toolbar").unwrap();
        let band = drawn.debug_bounds("base-group-0").unwrap();
        assert_eq!((band.left(), band.right()), (pane.left(), pane.right()));
    };
    band(cx);
    let cell = |cx: &mut TestAppContext| draw(&open, cx).debug_bounds("base-cell-0-2").unwrap();
    let before = cell(cx);
    assert_eq!(button(&open, "down end", cx), "size: 4 · Bow");
    assert!(cell(cx).left() < before.left(), "it was not scrolled");
    band(cx);
    assert_eq!(button(&open, "up", cx), group("active · 1", true));
    band(cx);
    draw(&open, cx).simulate_resize(size(px(700.), px(600.)));
    frames(&open, cx);
    band(cx);
}

/// The page of the note goes along when the database reaches past its edge.
#[gpui_kit::test]
fn what_the_arrows_are_at_in_a_note_is_in_sight(cx: &mut TestAppContext) {
    let (_folder, root) = database(&many(40), TABLE_VIEW);
    let above = "Above.\n\n".repeat(3);
    let note = format!("{above}![[Fleet.base]]\n\n{}", "Below.\n\n".repeat(30));
    std::fs::write(root.join("Note.md"), &note).unwrap();
    for view_mode in [ViewMode::Live, ViewMode::Preview, ViewMode::Split] {
        start(&in_view(view_mode), cx);
        let open = Open::with(&root, "Note.md", cx);
        draw(&open, cx).simulate_resize(size(px(900.), px(420.)));
        frames(&open, cx);
        let page = |cx: &mut TestAppContext| match view_mode {
            ViewMode::Live => {
                live(&open, cx).read_with(cx, |live, _| live.scroll_handle().bounds())
            }
            _ => (open.doc).read_with(cx, |doc, cx| {
                doc.preview.read(cx).list_state().viewport_bounds()
            }),
        };
        let embeds = open.doc.read_with(cx, |doc, _| doc.base_embeds.clone());
        let fleet = embeds.lock().unwrap().values().next().unwrap().clone();
        open.update(cx, |_, window, cx| {
            let arrows = fleet.read(cx).focus_handle(cx);
            arrows.focus(window, cx);
        });
        let mut at = button(&open, "right", cx);
        // Down past the edge of the page, past that of the database, and back.
        for key in ["down"; 14]
            .into_iter()
            .chain(["pagedown", "pageup"])
            .chain(["up"; 14])
        {
            at = button(&open, key, cx);
            let row: usize = at.rsplit(' ').next().unwrap().parse().unwrap();
            let name = format!("base-cell-{row}-1").leak();
            let cell = draw(&open, cx).debug_bounds(name).unwrap();
            let page = page(cx);
            assert!(
                cell.top() >= page.top() && cell.bottom() <= page.bottom(),
                "{view_mode:?}, {key} to {at}: {cell:?} in {page:?}"
            );
        }
        assert!(at.ends_with("Boat 000"), "{at}");
        assert_eq!(open.text(cx), note);
        close(open.record.window, cx);
    }
}

/// The names of the columns and of the group are above the first one, and only
/// that brings them back.
#[gpui_kit::test]
fn the_names_above_the_first_one_come_back_with_it(cx: &mut TestAppContext) {
    let of = |kind: &str, group: &str| {
        format!("  - type: {kind}\n    name: All\n    order: [file.name, status]\n{group}")
    };
    let grouped = "    groupBy: status\n";
    let up = ["up"; 45].join(" ").leak();
    let page_up = "pageup pageup pageup pageup";
    // From the row it got to, back to the one under the name of its group.
    let to_row = ["up"; 30].join(" ").leak();
    for (view, first, back) in [
        (BOARD, "card-Boat 000", &["end home", page_up, up][..]),
        (&of("cards", grouped), "card-Boat 000", &[page_up, up]),
        (
            &of("list", grouped),
            "line-Boat 000",
            &["home", page_up, up],
        ),
        // The first line of a table is that of its headings.
        (&of("table", ""), "base-cell-0-1", &[page_up, up]),
        (
            &of("table", grouped),
            "base-cell-0-1",
            &[page_up, up, to_row],
        ),
    ] {
        let (_folder, root) = database(&many(40), view);
        let above = "Above.\n\n".repeat(3);
        let note = format!("{above}![[Fleet.base]]\n\n{}", "Below.\n\n".repeat(30));
        std::fs::write(root.join("Note.md"), note).unwrap();
        for file in ["Fleet.base", "Note.md"] {
            start(&in_view(ViewMode::Live), cx);
            let open = Open::with(&root, file, cx);
            draw(&open, cx).simulate_resize(size(px(900.), px(300.)));
            frames(&open, cx);
            if file == "Note.md" {
                let embeds = open.doc.read_with(cx, |doc, _| doc.base_embeds.clone());
                let fleet = embeds.lock().unwrap().values().next().unwrap().clone();
                open.update(cx, |_, window, cx| {
                    let arrows = fleet.read(cx).focus_handle(cx);
                    arrows.focus(window, cx);
                });
            }
            // How far down the first one is from the top of the rows.
            let at = |cx: &mut TestAppContext| {
                let mut drawn = draw(&open, cx);
                let rows = drawn.debug_bounds("base-rows").unwrap();
                (
                    drawn.debug_bounds(first).unwrap().top() - rows.top(),
                    rows.top(),
                )
            };
            let (rest, _) = at(cx);
            for back in back {
                button(&open, "down pagedown pagedown pagedown", cx);
                assert!(at(cx).0 < px(0.), "{view}, {file}: it was not scrolled");
                button(&open, back, cx);
                let (now, rows) = at(cx);
                assert_eq!(now, rest, "{view}, {file}, {back}");
                if file == "Note.md" {
                    let page =
                        live(&open, cx).read_with(cx, |live, _| live.scroll_handle().bounds());
                    // The headings of a table stand over its rows.
                    let head = if view.contains("table") {
                        px(28.)
                    } else {
                        px(0.)
                    };
                    assert!(
                        rows - head >= page.top(),
                        "{view}, {back}: {rows} in {page:?}"
                    );
                }
            }
            close(open.record.window, cx);
        }
    }
}

#[gpui_kit::test]
fn a_date_in_a_cell_is_refused_aloud_each_time(cx: &mut TestAppContext) {
    let notes = [("Ark".to_owned(), "due: 2026-03-04")];
    let view = "  - type: table\n    name: All\n    order: [file.name, due]\n";
    let (_folder, root) = database(&notes, view);
    let open = open(&root, cx);
    let window = open.record.window;
    let (role, name) = after(&open, "right enter", cx);
    assert_eq!((&*role, &*name), ("TextInput", "Edit due · Ark"));
    cx.simulate_keystrokes(window, "secondary-a");
    cx.simulate_input(window, "whenever");
    let mut reader = ScreenReader::start(window, cx);
    for _ in 0..2 {
        cx.simulate_keystrokes(window, "enter");
        frames(&open, cx);
        assert_eq!(reader.said(cx), ["Not a date I can read"]);
        assert!(reader.focus(cx).is(Role::TextInput));
    }
    let ark = std::fs::read_to_string(root.join("Ark.md")).unwrap();
    assert!(ark.contains("due: 2026-03-04\n"), "{ark}");
}

/// The first boat is in the first of `columns` with `more` others, and each
/// other column has one.
fn wide_board(columns: usize, more: usize, cx: &mut TestAppContext) -> (tempfile::TempDir, Open) {
    let status: Vec<_> = (0..columns).map(|ix| format!("status: s{ix:02}")).collect();
    let first = std::iter::repeat_n(&status[0], more);
    let boats: Vec<_> = (status.iter().chain(first).enumerate())
        .map(|(ix, status)| (format!("Boat {ix:03}"), status.as_str()))
        .collect();
    let (folder, root) = database(&boats, BOARD);
    let open = open(&root, cx);
    draw(&open, cx).simulate_resize(size(px(900.), px(600.)));
    frames(&open, cx);
    (folder, open)
}

#[gpui_kit::test]
fn the_columns_of_a_board_fill_the_page(cx: &mut TestAppContext) {
    let (_folder, root) = database(&boats(), BOARD);
    let open = open(&root, cx);
    for height in [420., 800.] {
        draw(&open, cx).simulate_resize(size(px(900.), px(height)));
        let mut drawn = draw(&open, cx);
        let page = drawn.debug_bounds("base-rows").unwrap();
        assert!(page.size.height > px(height / 2.), "{page:?}");
        for column in ["column-active", "column-done"] {
            let at = drawn.debug_bounds(column).unwrap();
            let (above, below) = (at.top() - page.top(), page.bottom() - at.bottom());
            assert!((above - below).abs() < px(1.), "{column}: {at:?} {page:?}");
            assert!(px(0.) < above && above < px(20.), "{column}: {at:?}");
        }
    }
    // One card is in this column, far above.
    let mut drawn = draw(&open, cx);
    let card = drawn.debug_bounds("card-Cog").unwrap().center();
    let onto = drawn.debug_bounds("column-active").unwrap();
    let foot = point(onto.center().x, onto.bottom() - px(20.));
    drag(open.record.window, card, foot, cx);
    let cog = std::fs::read_to_string(root.join("Cog.md")).unwrap();
    assert!(cog.contains("status: active\n"), "{cog}");
}

#[gpui_kit::test]
fn a_board_larger_than_the_page_scrolls_to_its_ends(cx: &mut TestAppContext) {
    let (_folder, open) = wide_board(12, 40, cx);
    let mut drawn = draw(&open, cx);
    let page = drawn.debug_bounds("base-rows").unwrap();
    let mut swipe = |by: Point<Pixels>| {
        drawn.simulate_event(ScrollEvent {
            position: page.center(),
            delta: ScrollDelta::Pixels(by),
            ..Default::default()
        });
        drawn.run_until_parked();
        let names = ["column-s00", "column-s11", "card-Boat 051", "card-Boat 011"];
        names.map(|name| drawn.debug_bounds(name).unwrap())
    };
    let [long, last, card, _] = swipe(point(px(0.), px(-9000.)));
    assert!(long.top() < page.top(), "{long:?}");
    assert!(last.left() > page.right(), "{last:?}");
    for (what, at) in [("column", long), ("one card beside it", last)] {
        let below = page.bottom() - at.bottom();
        assert!(px(0.) < below && below < px(20.), "{what}: {at:?} {page:?}");
    }
    assert!(card.bottom() < page.bottom(), "{card:?}");
    let [_, last, ..] = swipe(point(px(-9000.), px(0.)));
    let beside = page.right() - last.right();
    assert!(px(0.) < beside && beside < px(20.), "{last:?} {page:?}");
    let [long, _, _, card] = swipe(point(px(0.), px(9000.)));
    assert!(long.top() > page.top(), "{long:?}");
    assert!(page.contains(&card.center()), "{card:?}");
}

/// The label of a drag that goes on, and then the drag ends where it is.
fn label_in_hand(open: &Open, from: Point<Pixels>, cx: &mut TestAppContext) -> bool {
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    drawn.simulate_mouse_down(from, MouseButton::Left, Default::default());
    let to = from + point(px(12.), px(4.));
    drawn.simulate_mouse_move(to, MouseButton::Left, Default::default());
    drawn.run_until_parked();
    let label = drawn.debug_bounds("drag-label");
    drawn.simulate_mouse_up(from, MouseButton::Left, Default::default());
    drawn.run_until_parked();
    label.is_some()
}

#[gpui_kit::test]
fn what_is_dragged_has_a_name_in_the_colour_of_its_ground(cx: &mut TestAppContext) {
    let (_folder, root) = database(&boats(), BOARD);
    let open = open(&root, cx);
    for from in ["card-Cog", "tree-Cog", "base-view-0"] {
        let from = draw(&open, cx).debug_bounds(from).expect(from).center();
        assert!(label_in_hand(&open, from, cx), "{from:?}");
    }
    for dark in [true, false] {
        cx.update(|cx| {
            let mode = match dark {
                true => gpui_kit::component::ThemeMode::Dark,
                false => gpui_kit::component::ThemeMode::Light,
            };
            gpui_kit::component::Theme::change(mode, None, cx);
            let text = crate::app::drag_label(&"Cog".into(), cx).text_style().color;
            assert_eq!(text, Some(cx.theme().popover_foreground));
        });
    }
}

#[gpui_kit::test]
fn a_card_let_go_beside_the_columns_opens_nothing(cx: &mut TestAppContext) {
    let (_folder, root) = database(&boats(), BOARD);
    let open = open(&root, cx);
    let shown = |cx: &mut TestAppContext| {
        (open.workspace).read_with(cx, |ws, cx| (ws.docs.len(), ws.active_document_path(cx)))
    };
    let board = shown(cx);
    let cog = root.join("Cog.md");
    let before = std::fs::read_to_string(&cog).unwrap();
    let mut at = |name: &'static str| draw(&open, cx).debug_bounds(name).expect(name);
    let (card, tool, file) = (at("card-Cog"), at("base-search"), at("tree-Ark"));
    let (first, second) = (at("column-active"), at("column-done"));
    let beside = second.top_right() + point(px(60.), px(80.));
    let between = point((first.right() + second.left()) / 2., first.center().y);
    for to in [beside, between, tool.center()] {
        drag(open.record.window, card.center(), to, cx);
        frames(&open, cx);
        assert_eq!(shown(cx), board, "{to:?}");
        assert_eq!(std::fs::read_to_string(&cog).unwrap(), before, "{to:?}");
    }
    // A file from the list still opens there, and a card where it is clicked.
    drag(open.record.window, file.center(), beside, cx);
    assert_eq!(shown(cx).1, Some(root.join("Ark.md")));
    open.update(cx, |ws, window, cx| {
        ws.open_document(root.join("Fleet.base"), window, cx)
    });
    let card = draw(&open, cx).debug_bounds("card-Cog").unwrap().center();
    drag(open.record.window, card, card, cx);
    assert_eq!(shown(cx).1, Some(cog));
}

#[gpui_kit::test]
fn a_card_opens_in_the_pane_beside_its_board(cx: &mut TestAppContext) {
    let (_folder, root) = database(&boats(), BOARD);
    start(&in_view(ViewMode::Preview), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    open.update(cx, |ws, window, cx| {
        ws.open_document_new_tab(root.join("Fleet.base"), window, cx)
    });
    cx.dispatch_action(window, crate::actions::SplitPaneRight);
    frames(&open, cx);
    let shown = |cx: &mut TestAppContext| {
        (open.workspace).read_with(cx, |ws, cx| {
            (ws.layout.focused(), ws.active_document_path(cx))
        })
    };
    let (pane, board) = shown(cx);
    let mut drawn = draw(&open, cx);
    let page = drawn.debug_bounds("base-rows").unwrap();
    let card = drawn.debug_bounds("card-Cog").unwrap().center();
    let below = page.bottom_right() - point(px(20.), px(6.));
    drag(window, card, below, cx);
    assert_eq!(shown(cx), (pane, board));
    let beside = point(page.left() - px(80.), page.center().y);
    drag(window, card, beside, cx);
    let (other, note) = shown(cx);
    assert_eq!(note, Some(root.join("Cog.md")));
    assert_ne!(other, pane);
}

/// What is clicked in a database in a note does what it is for, and the page
/// does not open the database as text as well. Nor does it when the pointer
/// slips off before the button is let go.
#[gpui_kit::test]
fn a_click_in_an_embedded_database_stays_there(cx: &mut TestAppContext) {
    let day = chrono::Local::now().date_naive();
    let properties = format!("status: done\ndue: {day}");
    let notes: Vec<_> = (0..2)
        .map(|ix| (format!("Boat {ix}"), properties.as_str()))
        .collect();
    let of = |kind: &str| {
        format!(
            "  - type: {kind}\n    name: One\n    order: [file.name, status, due]\n    \
             groupBy: status\n    date: due\n  - type: table\n    name: Two\n"
        )
    };
    let fence = |language: &str, text: &str| format!("```{language}\n{text}\n```\n");
    let database_of = |kind: &str| (of(kind), "![[Fleet.base]]\n".to_owned());
    let mut opened = vec![];
    let report = fence("dataview", "TABLE status");
    let broken = fence(
        "base",
        &format!("filters: \"1 +\"\nviews:\n{}", of("table")),
    );
    for ((view, embed), places) in [
        (
            database_of("table"),
            &[
                "base-row-0",
                "base-heading-1",
                "base-group-0",
                "base-view-1",
                "base-new-note",
            ][..],
        ),
        (database_of("cards"), &["card-Boat 0"]),
        (database_of("list"), &["line-Boat 0"]),
        (database_of("kanban"), &["card-Boat 0", "kanban-new-0"]),
        (
            database_of("calendar"),
            &["cal-next", "cal-today", "cal-day-0"],
        ),
        (database_of("timeline"), &["timeline-item-0"]),
        ((of("table"), report), &["report-row-0"]),
        ((of("table"), broken), &["report-view-1"]),
        ((of("table"), fence("query", "Text")), &["query-Boat 0.md"]),
    ] {
        let (_folder, root) = database(&notes, &view);
        for place in places {
            std::fs::write(root.join("Note.md"), format!("Above.\n\n{embed}")).unwrap();
            start(&in_view(ViewMode::Live), cx);
            let open = Open::with(&root, "Note.md", cx);
            draw(&open, cx).simulate_resize(size(px(1100.), px(900.)));
            frames(&open, cx);
            let live = live(&open, cx);
            let mut drawn = draw(&open, cx);
            let at = drawn.debug_bounds(place).expect(place);
            // The edge of a row is beside its cells.
            let at = point(at.left() + px(4.), at.center().y);
            // Above the database, in the block it is.
            let block = drawn.debug_bounds("live-block-1").unwrap();
            let beside = point(block.center().x, block.top() + px(1.));
            let button = MouseButton::Left;
            drawn.simulate_mouse_down(at, button, Default::default());
            drawn.simulate_mouse_up(beside, button, Default::default());
            frames(&open, cx);
            let untouched =
                |cx: &mut TestAppContext| live.read_with(cx, |l, cx| l.is_untouched(cx));
            if !untouched(cx) {
                opened.push(format!("{place}, let go beside it"));
            }
            drawn.simulate_click(at, Default::default());
            frames(&open, cx);
            if !untouched(cx) {
                opened.push(place.to_string());
            }
            if *place == "base-heading-1" {
                // What has no use of its own opens the text.
                drawn.simulate_click(beside, Default::default());
                assert!(!untouched(cx));
            }
            close(open.record.window, cx);
        }
    }
    assert_eq!(opened, Vec::<String>::new());
}

/// GPUI answers a screen reader with a click in the middle of a control, which
/// in this one is a row that opens a note.
#[gpui_kit::test]
fn a_screen_reader_opens_the_text_of_a_database(cx: &mut TestAppContext) {
    let notes: Vec<_> = (0..9).map(|ix| (format!("Boat {ix}"), "")).collect();
    let (_folder, root) = database(&notes, "  - type: table\n    name: One\n");
    std::fs::write(root.join("Note.md"), "Above.\n\n![[Fleet.base]]\n").unwrap();
    start(&in_view(ViewMode::Live), cx);
    let open = Open::with(&root, "Note.md", cx);
    draw(&open, cx).simulate_resize(size(px(1100.), px(900.)));
    let reader = ScreenReader::start(open.record.window, cx);
    reader.one(Role::Button, "Edit line 3", cx);
    // A test can't send the action. A control says that it takes it, and this
    // one has nothing else that a press could be for.
    let block = LiveView::name_block(div().id("block"), String::new(), 1, live(&open, cx));
    let mut node = accesskit::Node::new(Role::Button);
    block.write_a11y_info(&mut node);
    assert!(node.supports_action(AccessibleAction::Click));
    let mut drawn = draw(&open, cx);
    let middle = drawn.debug_bounds("live-block-1").unwrap().center();
    drawn.simulate_click(middle, Default::default());
    let front = open
        .workspace
        .read_with(cx, |ws, cx| ws.active_document_path(cx));
    assert_ne!(front, Some(root.join("Note.md")));
}

#[gpui_kit::test]
fn the_rest_of_a_day_opens_with_the_keyboard_on_its_first_note(cx: &mut TestAppContext) {
    let day = chrono::Local::now().date_naive();
    let properties = format!("due: {day}");
    let notes: Vec<_> = (0..5)
        .map(|ix| (format!("Boat {ix}"), properties.as_str()))
        .collect();
    let view = "  - type: calendar\n    name: One\n    date: due\n";
    let (_folder, root) = database(&notes, view);
    start(&in_view(ViewMode::Live), cx);
    let open = Open::with(&root, "Fleet.base", cx);
    let window = open.record.window;
    open.update(cx, |_, window, _| window.activate_window());
    draw(&open, cx).simulate_resize(size(px(1100.), px(900.)));
    let reader = ScreenReader::start(window, cx);
    for _ in 0..90 {
        if reader.focus(cx).name.starts_with("+2 more") {
            break;
        }
        press(window, "tab", cx);
    }
    press(window, "enter", cx);
    frames(&open, cx);
    assert_eq!(reader.focus(cx).name, "Boat 3 · Boat 3.md");
    press(window, "enter", cx);
    let front = open
        .workspace
        .read_with(cx, |ws, cx| ws.active_document_path(cx));
    assert_eq!(front, Some(root.join("Boat 3.md")));
}
