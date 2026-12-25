//! The lists to choose from and the list of files, as they are drawn.
use super::*;
use crate::headless::press;
use crate::settings::{Language, ViewMode};
use crate::workspace_design::Density;
use gpui_kit::{ScrollDelta, ScrollEvent};

/// Notes of every kind a list shows: with a first line and without one, in a
/// folder, and with more text than there is room for.
fn library() -> (tempfile::TempDir, PathBuf) {
    let (folder, root) = vault("# Plan\n\n## Boat\n\n## House\n\nText.\n");
    let deep = root.join("A folder with a long name/and one more in that one");
    std::fs::create_dir_all(&deep).unwrap();
    for ix in 0..90 {
        let (place, text) = match ix % 4 {
            0 => (&root, String::new()),
            1 => (&root, "# One\n\nA first line.\n".into()),
            2 => (&deep, "More words than a line can hold. ".repeat(20)),
            _ => (&root, "Short.\n".into()),
        };
        let long = if ix % 5 == 0 {
            " and a name".repeat(9)
        } else {
            String::new()
        };
        std::fs::write(place.join(format!("Note {ix:03}{long}.md")), text).unwrap();
    }
    (folder, root)
}

/// The marks for the headings are a list with a choice too.
fn without_marks() -> Settings {
    Settings {
        show_heading_rail: false,
        ..Default::default()
    }
}

/// Draws until the open list is at rest, as it must come to be.
fn at_rest(open: &Open, cx: &mut TestAppContext) {
    for _ in 0..12 {
        let window = open.record.window;
        let asked = cx.update_window(window, |_, window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        if asked.unwrap() == 0 {
            return;
        }
    }
    panic!("an open list is drawn again and again");
}

/// The rows of an open list that are drawn, from the top down.
fn rows(open: &Open, cx: &mut TestAppContext) -> Vec<(String, Bounds<Pixels>)> {
    let names = ScreenReader::start(open.record.window, cx).names(Role::Label, cx);
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let mut rows: Vec<_> = (names.into_iter())
        .filter_map(|name| {
            let row = drawn.debug_bounds(format!("row:{name}").leak())?;
            Some((name, row))
        })
        .collect();
    rows.sort_by(|a, b| a.1.top().partial_cmp(&b.1.top()).unwrap());
    rows
}

/// What Return would choose. It is all in sight, and the rows are of one
/// height and none is over another. `None` for a row the kit draws.
fn chosen(open: &Open, cx: &mut TestAppContext) -> Option<String> {
    at_rest(open, cx);
    let rows = rows(open, cx);
    let height = rows.first()?.1.size.height;
    for (one, next) in rows.iter().zip(&rows[1..]) {
        assert_eq!(next.1.size.height, height, "{next:?}");
        assert!(next.1.top() >= one.1.bottom(), "{one:?} {next:?}");
    }
    let nodes = ScreenReader::start(open.record.window, cx).nodes(cx);
    let name = (nodes.into_iter())
        .find(|node| node.is(Role::ListBoxOption) && node.selected == Some(true))
        .expect("a row is chosen")
        .name;
    let mut row = rows;
    row.retain(|(said, _)| said.starts_with(&name));
    row.sort_by_key(|(said, _)| said.len());
    let (said, at) = row.into_iter().next()?;
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let dialog = drawn.debug_bounds("dialog-0").unwrap();
    let foot = drawn.debug_bounds("picker-foot");
    let end = foot.map_or(dialog.bottom() - px(24.), |foot| foot.top());
    assert!(
        at.top() >= dialog.top() + px(30.),
        "{said}: {at:?} {dialog:?}"
    );
    assert!(at.bottom() <= end, "{said}: {at:?} {end:?}");
    Some(said)
}

fn swipe(open: &Open, by: f32, cx: &mut TestAppContext) {
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let position = drawn.debug_bounds("dialog-0").unwrap().center();
    drawn.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(by))),
        ..Default::default()
    });
    drawn.run_until_parked();
    at_rest(open, cx);
}

#[gpui_kit::test]
fn a_long_list_of_notes_ends_where_it_says(cx: &mut TestAppContext) {
    let (_folder, root) = library();
    for ui_font_size in [13., 20.] {
        let settings = Settings {
            ui_font_size,
            ..without_marks()
        };
        start(&settings, cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        cx.simulate_keystrokes(window, "secondary-p");
        let first = chosen(&open, cx).unwrap();
        // The first line of a note is on its row.
        assert_eq!(first, "Note.md · Text.");
        for _ in 0..14 {
            press(window, "down", cx);
            chosen(&open, cx).unwrap();
        }
        for _ in 0..14 {
            press(window, "up", cx);
        }
        assert_eq!(chosen(&open, cx).as_ref(), Some(&first));
        // Up from the first goes around to the last.
        press(window, "up", cx);
        let last = chosen(&open, cx).unwrap();
        press(window, "down", cx);
        assert_eq!(chosen(&open, cx).as_ref(), Some(&first));
        // One swipe goes all the way as well.
        swipe(&open, -90_000., cx);
        let shown = rows(&open, cx);
        let (name, end) = shown.last().unwrap();
        assert_eq!(name, &last);
        let mut drawn = VisualTestContext::from_window(window, cx);
        let foot = drawn.debug_bounds("picker-foot").unwrap();
        let below = foot.top() - end.bottom();
        assert!(px(0.) <= below && below < px(24.), "{end:?} {foot:?}");
        close(window, cx);
    }
}

#[gpui_kit::test]
fn the_palette_shows_what_is_chosen_among_rows_of_every_kind(cx: &mut TestAppContext) {
    let (_folder, root) = library();
    let mut settings = without_marks();
    settings.language = Language::Norwegian;
    settings.toolbar_layout.show_developer_tools = true;
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    cx.simulate_keystrokes(window, "secondary-k");
    // Commands, headings, notes and tools. The last rows are for settings.
    for (query, first) in [
        ("", ""),
        ("house", "## House"),
        ("note 01", ""),
        ("skall", "Skall"),
    ] {
        cx.simulate_keystrokes(window, "secondary-a backspace");
        cx.simulate_input(window, query);
        let said = chosen(&open, cx).unwrap();
        assert!(said.starts_with(first), "{said}");
        for _ in 0..14 {
            press(window, "down", cx);
            chosen(&open, cx);
        }
        for _ in 0..16 {
            press(window, "up", cx);
            chosen(&open, cx);
        }
    }
    cx.simulate_keystrokes(window, "secondary-a backspace escape");
    open.update(cx, |ws, window, cx| ws.open_tools_for(None, window, cx));
    chosen(&open, cx).unwrap();
    press(window, "down", cx);
    chosen(&open, cx);
}

#[gpui_kit::test]
fn the_lines_of_a_folder_go_from_row_to_row(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    std::fs::create_dir_all(root.join("Trip/Day")).unwrap();
    std::fs::write(root.join("Trip/Day/Map.md"), "Map.\n").unwrap();
    std::fs::write(root.join("Trip/Day/Plan.md"), "Plan.\n").unwrap();
    start(&in_view(ViewMode::Live), cx);
    let open = Open::with(&root, "Trip/Day/Plan.md", cx);
    for density in [Density::Compact, Density::Comfortable, Density::Spacious] {
        let font = open.update(cx, |ws, _, cx| {
            ws.settings.panel_layout.density = Some(density);
            cx.notify();
            ws.settings.ui_font_size
        });
        let mut drawn = draw(&open, cx);
        let mut at = |name: &'static str| drawn.debug_bounds(name).expect(name);
        let row = density.metrics(font).row;
        for line in ["indent-1-0", "indent-2-0", "indent-2-1", "indent-3-1"] {
            assert_eq!(at(line).size, size(px(1.), row), "{line}");
        }
        assert_eq!(at("indent-2-0").top(), at("indent-1-0").bottom());
        assert_eq!(at("indent-3-0").top(), at("indent-2-0").bottom());
        assert_eq!(at("indent-3-0").left(), at("indent-1-0").left());
        assert!(at("indent-3-1").left() > at("indent-3-0").left());
    }
}
