//! The marks beside Preview, and which of them is for where the reader is.
use super::*;
use crate::headless::press;
use crate::settings::ViewMode;
use gpui_kit::{ScrollDelta, ScrollEvent};

const PARTS: usize = 12;
/// A heading and the paragraphs under it.
const BLOCKS: usize = 8;

fn note(first: impl Fn(usize) -> String) -> String {
    let words = "Words.\n\n".repeat(BLOCKS - 2);
    let part = |ix| format!("## Part {ix:02}\n\n{}\n\n{words}", first(ix));
    (0..PARTS).map(part).collect()
}

fn read(note: &str, cx: &mut TestAppContext) -> (tempfile::TempDir, Open) {
    let (folder, root) = vault(note);
    start(&in_view(ViewMode::Preview), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |_, window, _| window.activate_window());
    draw(&open, cx).simulate_resize(size(px(900.), px(600.)));
    draw(&open, cx);
    (folder, open)
}

/// The part whose mark says that the reader is there.
fn marked(open: &Open, cx: &mut TestAppContext) -> usize {
    let nodes = ScreenReader::start(open.record.window, cx).nodes(cx);
    let mut marks = nodes.into_iter();
    let mark = marks
        .find(|node| node.is(Role::ListBoxOption) && node.selected == Some(true))
        .expect("one mark is for where the reader is");
    let (_, part) = mark.name.split_once("Part ").unwrap();
    part[..2].parse().unwrap()
}

/// The part at the top of the page.
fn on_top(open: &Open, cx: &mut TestAppContext) -> usize {
    open.doc.read_with(cx, |doc, cx| {
        let top = doc.preview.read(cx).list_state().logical_scroll_top();
        top.item_ix / BLOCKS
    })
}

fn wheel(open: &Open, by: f32, cx: &mut TestAppContext) {
    let page = open
        .doc
        .read_with(cx, |doc, cx| doc.preview.read(cx).bounds());
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    drawn.simulate_event(ScrollEvent {
        position: page.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(by))),
        ..Default::default()
    });
    drawn.run_until_parked();
    frames(open, cx);
}

#[gpui_kit::test]
fn the_mark_in_preview_follows_the_page(cx: &mut TestAppContext) {
    let (_folder, open) = read(&note(|_| "Text.".into()), cx);
    assert_eq!(marked(&open, cx), 0);
    let mut seen = Vec::new();
    for by in [-400., -700., -700., 500.] {
        wheel(&open, by, cx);
        seen.push(on_top(&open, cx));
        assert_eq!(marked(&open, cx), seen[seen.len() - 1], "{by}");
    }
    assert!(seen[0] < seen[1] && seen[1] < seen[2] && seen[3] < seen[2]);
    // The last part cannot get to the top.
    wheel(&open, -90_000., cx);
    assert!(on_top(&open, cx) < PARTS - 1);
    assert_eq!(marked(&open, cx), PARTS - 1);
    wheel(&open, 90_000., cx);
    assert_eq!(marked(&open, cx), 0);

    // The marks themselves have keys, and so has the way back.
    open.update(cx, |ws, window, cx| ws.focus_rail(window, cx));
    press(open.record.window, "end up enter", cx);
    frames(&open, cx);
    assert!(on_top(&open, cx) > 1);
    assert_eq!(marked(&open, cx), PARTS - 2);
    open.update(cx, |ws, window, cx| ws.nav_back(window, cx));
    frames(&open, cx);
    assert_eq!((on_top(&open, cx), marked(&open, cx)), (0, 0));

    // The scrollbar is beside them.
    let mark = draw(&open, cx).debug_bounds("mark-0").unwrap();
    let page = open
        .doc
        .read_with(cx, |doc, cx| doc.preview.read(cx).bounds());
    let bar = point(mark.left() - px(6.), page.top() + px(12.));
    drag(open.record.window, bar, bar + point(px(0.), px(200.)), cx);
    frames(&open, cx);
    assert!(on_top(&open, cx) > 1);
    assert_eq!(marked(&open, cx), on_top(&open, cx));
}

#[gpui_kit::test]
fn a_mark_that_was_clicked_stays_until_the_page_moves(cx: &mut TestAppContext) {
    let link = |ix| match ix {
        0 => "See [[#Part 07]].".to_owned(),
        _ => "Text.".to_owned(),
    };
    let (_folder, open) = read(&note(link), cx);
    let window = open.record.window;
    let click = |name: &'static str, cx: &mut TestAppContext| {
        let mut drawn = draw(&open, cx);
        let at = drawn.debug_bounds(name).expect(name).center();
        drawn.simulate_click(at, Default::default());
        frames(&open, cx);
    };
    click("wiki-link", cx);
    assert!(on_top(&open, cx) > 0);
    assert_eq!(marked(&open, cx), 7);
    // This one is above the last page and cannot get to the top.
    click("mark-10", cx);
    assert!(on_top(&open, cx) < 10);
    assert_eq!(marked(&open, cx), 10);
    // Neither the pointer nor a key that goes nowhere moves the page.
    let page = open
        .doc
        .read_with(cx, |doc, cx| doc.preview.read(cx).bounds());
    drag(window, page.center(), page.center(), cx);
    press(window, "left", cx);
    draw(&open, cx);
    assert_eq!(marked(&open, cx), 10);
    wheel(&open, 60., cx);
    assert_eq!(marked(&open, cx), on_top(&open, cx));
    click("mark-3", cx);
    assert_eq!(marked(&open, cx), 3);
    wheel(&open, -300., cx);
    assert_eq!(marked(&open, cx), on_top(&open, cx));
}
