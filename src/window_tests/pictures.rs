//! Pictures that can't be shown, and the handle on the ones that can.
use super::{draw, in_view, save_outside, start, vault, Open};
use crate::settings::ViewMode;
use gpui_kit::http_client::{http, FakeHttpClient};
use gpui_kit::{point, px, size, Bounds, Pixels, TestAppContext, VisualTestContext};
use std::sync::{Arc, Mutex};

/// The picture or the message, the handle, and the column they are in.
type Drawn = (Bounds<Pixels>, Option<Bounds<Pixels>>, Bounds<Pixels>);

fn picture(open: &Open, cx: &mut TestAppContext) -> Drawn {
    let mut drawn = draw(open, cx);
    let column = open
        .doc
        .read_with(&drawn, |doc, cx| doc.preview.read(cx).bounds());
    (
        drawn.debug_bounds("resizable-picture").unwrap(),
        drawn.debug_bounds("image-resize-corner"),
        column,
    )
}

/// Clicks down the start of the page until the app says something.
fn message(open: &Open, cx: &mut TestAppContext) -> Option<String> {
    open.update(cx, |ws, _, _| ws.status_note = None);
    let mut drawn = draw(open, cx);
    let page = open
        .doc
        .read_with(&drawn, |doc, cx| doc.preview.read(cx).bounds());
    (0..12).find_map(|row| {
        let link = page.origin + point(px(8.), px(6. * row as f32));
        drawn.simulate_click(link, Default::default());
        drawn.run_until_parked();
        open.workspace.read_with(&drawn, |ws, _| {
            ws.status_note
                .as_ref()
                .map(|note| note.message().to_owned())
        })
    })
}

#[gpui_kit::test]
fn a_click_says_which_picture_is_missing(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&in_view(ViewMode::Preview), cx);
    let open = Open::new(&root, cx);
    for (name, stem) in [
        ("chart.png", "chart"),
        ("not here.png", "not here"),
        ("a [b] (c) 100%25 <d>.png", "a [b] (c) 100%25 <d>"),
        ("Ålesund & co.png", "Ålesund & co"),
        ("Sea #3.png", ""),
    ] {
        save_outside(&open, &root, &format!("![[{name}|60]]\n"), cx);
        let said = format!("No file named “{name}”");
        assert_eq!(message(&open, cx), Some(said));
        let words = open
            .doc
            .read_with(cx, |doc, cx| doc.preview.read(cx).rendered_text());
        assert_eq!(words.as_str().trim(), stem);
        // Nor was a note made for it.
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1, "{name}");
    }
}

/// `![[Note#Part.png]]` is a part of the note when there is one, and a picture
/// that is there is never called missing.
#[gpui_kit::test]
fn a_note_before_the_number_sign_is_still_a_note(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    std::fs::write(root.join("Shots.md"), "## Low tide.png\n\n![](low.png)\n").unwrap();
    image::RgbImage::new(20, 20)
        .save(root.join("Sea #9.png"))
        .unwrap();
    start(&in_view(ViewMode::Preview), cx);
    for (embed, shown) in [
        ("![[Shots#Low tide.png]]", true),
        ("![[Shots#No such part.png]]", false),
        ("![[Sea #9.png]]", false),
    ] {
        std::fs::write(root.join("Note.md"), format!("{embed}\n")).unwrap();
        let open = Open::new(&root, cx);
        let note = draw(&open, cx).debug_bounds("image-note");
        assert_eq!(note.is_some(), shown, "{embed}");
        let said = message(&open, cx).unwrap_or_default();
        assert!(!said.starts_with("No file"), "{embed}: {said}");
        super::close(open.record.window, cx);
    }
}

const SMALL_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"/>"#;

/// A web where `slow.png` never answers and only a badge is found.
/// Gives every address that was asked for.
fn web(cx: &mut TestAppContext) -> Arc<Mutex<Vec<String>>> {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    let client = FakeHttpClient::create(move |request| {
        let url = request.uri().to_string();
        seen.lock().unwrap().push(url.clone());
        async move {
            if url.ends_with("slow.png") {
                std::future::pending::<()>().await;
            }
            let (status, body) = match url.contains("badge") {
                true => (200, SMALL_SVG),
                false => (404, ""),
            };
            Ok(http::Response::builder()
                .status(status)
                .body(body.into())
                .unwrap())
        }
    });
    cx.update(|cx| cx.set_http_client(client));
    asked
}

#[gpui_kit::test]
fn a_web_picture_out_of_reach_leaves_a_line_of_ordinary_size(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    std::fs::write(root.join("broken.png"), "no picture").unwrap();
    start(&in_view(ViewMode::Preview), cx);
    let asked = web(cx);
    let open = Open::new(&root, cx);
    save_outside(&open, &root, "![[broken.png]]\n", cx);
    let line = picture(&open, cx).0.size.height;
    let long = "a-very-long-address-without-a-break-".repeat(12);
    let address = format!("https://example.invalid/{long}photo.png");
    for note in [
        format!("![photo]({address})\n"),
        format!("![photo|20]({address})\n"),
        format!("- a\n  - b\n    - c\n      - ![photo]({address})\n"),
    ] {
        save_outside(&open, &root, &note, cx);
        for width in [1200., 700.] {
            VisualTestContext::from_window(open.record.window, cx)
                .simulate_resize(size(px(width), px(800.)));
            let (message, handle, column) = picture(&open, cx);
            let shown = draw(&open, cx).debug_bounds("image-note");
            assert_eq!(shown, Some(message), "{note}");
            assert!(message.size.height >= line, "{note}: {message:?}");
            assert!(message.size.width > px(200.), "{note}: {message:?}");
            assert!(message.right() <= column.right(), "{note}: {message:?}");
            assert_eq!(handle, None);
        }
    }
    // Until there is an answer, there is nothing to say.
    save_outside(&open, &root, "![](https://a.no/slow.png)\n", cx);
    let (waiting, handle, _) = picture(&open, cx);
    assert!(waiting.size.height <= px(1.), "{waiting:?}");
    assert_eq!(handle, None);
    assert_eq!(draw(&open, cx).debug_bounds("image-note"), None);
    let asked = asked.lock().unwrap();
    assert_eq!(*asked, [address, "https://a.no/slow.png".into()]);
}

#[gpui_kit::test]
fn the_handle_covers_no_message_and_no_small_picture(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    for (name, width, height) in [("wide", 300, 60), ("icon", 20, 20), ("line", 3000, 30)] {
        image::RgbImage::new(width, height)
            .save(root.join(format!("{name}.png")))
            .unwrap();
    }
    std::fs::write(root.join("small.svg"), SMALL_SVG).unwrap();
    std::fs::write(root.join("broken.png"), "no picture").unwrap();
    start(&in_view(ViewMode::Preview), cx);
    web(cx);
    let open = Open::new(&root, cx);
    for (note, drawn, beside) in [
        ("![[wide.png]]", (300., 60.), Some(false)),
        ("![[wide.png|200]]", (200., 40.), Some(false)),
        ("![[wide.png|60]]", (60., 12.), Some(true)),
        ("![[wide.png|20]]", (20., 4.), Some(true)),
        ("![[icon.png]]", (20., 20.), Some(true)),
        ("![[icon.png|100x100]]", (100., 100.), Some(false)),
        ("![[small.svg]]", (24., 24.), Some(true)),
        ("![](https://a.no/badge)", (24., 24.), Some(true)),
        ("![](https://a.no/badge.svg?a=1)", (24., 24.), Some(true)),
        // As wide as the column, which has no room beside it.
        ("![[line.png]]", (0., 0.), None),
        ("![[broken.png]]", (0., 0.), None),
        ("![[broken.png|300x200]]", (0., 0.), None),
    ] {
        save_outside(&open, &root, &format!("{note}\n"), cx);
        let (picture, handle, column) = picture(&open, cx);
        assert_eq!(handle.is_some(), beside.is_some(), "{note}");
        let (Some(handle), Some(beside)) = (handle, beside) else {
            continue;
        };
        assert_eq!(picture.size, size(px(drawn.0), px(drawn.1)), "{note}");
        let start = if beside {
            picture.right()
        } else {
            picture.right() - handle.size.width
        };
        assert_eq!(handle.left(), start, "{note}");
        assert!(handle.right() <= column.right(), "{note}");
    }
}

#[gpui_kit::test]
fn the_handle_beside_a_small_picture_makes_it_larger(cx: &mut TestAppContext) {
    let (_folder, root) = vault("![[icon.png]]\n");
    image::RgbImage::new(20, 20)
        .save(root.join("icon.png"))
        .unwrap();
    start(&in_view(ViewMode::Preview), cx);
    let open = Open::new(&root, cx);
    let handle = picture(&open, cx).1.unwrap().center();
    let to = handle + point(px(80.), px(0.));
    super::drag(open.record.window, handle, to, cx);
    assert_eq!(open.text(cx), "![[icon.png|100x100]]\n");
    let (picture, handle, _) = picture(&open, cx);
    assert_eq!(picture.size, size(px(100.), px(100.)));
    assert_eq!(handle.unwrap().right(), picture.right());
}

#[gpui_kit::test]
fn a_picture_with_a_size_shows_in_a_table(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    image::RgbImage::new(300, 100)
        .save(root.join("wide.png"))
        .unwrap();
    for mode in [ViewMode::Preview, ViewMode::Live] {
        start(&in_view(mode), cx);
        let table = "| Picture | Place |\n| --- | --- |\n| ![[wide.png\\|60]] | Pier |\n";
        std::fs::write(root.join("Note.md"), table).unwrap();
        let open = Open::new(&root, cx);
        let picture = draw(&open, cx).debug_bounds("local-image").unwrap();
        // With a border of one point.
        assert_eq!(picture.size, size(px(62.), px(22.)), "{mode:?}");
        super::close(open.record.window, cx);
    }
}
