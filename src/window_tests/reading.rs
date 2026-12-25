//! The text of a page as a screen reader gets it: what it says from the top
//! down, and that Narrator, VoiceOver and Orca can go through it. Each asks
//! AccessKit's own text ranges, and so do these tests.
use super::{draw, in_view, start, type_in_a_table, vault, Board, Open, TABLE};
use crate::headless::{close, ScreenReader};
use crate::settings::{Language, Settings, ViewMode};
use accesskit_consumer::{Node, TextPosition, Tree};
use gpui_kit::{point, px, Role, TestAppContext};
use unicode_segmentation::UnicodeSegmentation as _;

/// A block of every kind that is drawn.
const PAGE: &str = "\
---
status: draft
tags: [sea, boat]
---
# Harbour

The *tide* turns at [[Embedded]].[^1]

> [!warning] Low water
> Wait for noon.
>
> - [ ] Look
>
> | Hour | Tide |
> | --- | --- |
> | 12 | high |

- one
  - deeper
    1. deepest
- two

- [x] done
- [ ] open
  - under

7. seven

   More of it.
8. eight

   ```
   Mind the step.
   ```
9. a ![[Vega.png|30]]
10. <b>ten</b>

| Boat | Berth |
| --- | --- |
| [[Embedded\\|Vega]] | |
| Lyra | **4** |

> Quoted.

```rust
let boats = 2;

let berths = 4;
```

$$
x^2
$$

![[Vega.png|300]]

![[Embedded]]

![[Boats.base]]

```columns
Left.
:::colsep:::
Right.
```

Then $y^2$ is all.

[^1]: Said so.
";

fn folder(note: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let (folder, root) = vault(note);
    let picture = image::RgbImage::new(30, 30);
    picture.save(root.join("Vega.png")).unwrap();
    let embedded = "---\nhidden: yes\n---\nFrom another note.\n\n- [ ] with a task\n";
    std::fs::write(root.join("Embedded.md"), embedded).unwrap();
    std::fs::write(
        root.join("Boats.base"),
        "views:\n  - type: table\n    name: All\n",
    )
    .unwrap();
    (folder, root)
}

fn read(reader: &ScreenReader, cx: &mut TestAppContext) -> Tree {
    Tree::new(reader.update(cx), false)
}

/// Every node, from the top down.
fn nodes<'a>(node: Node<'a>, found: &mut Vec<Node<'a>>) {
    found.push(node);
    for child in node.children() {
        nodes(child, found);
    }
}

fn all(tree: &Tree) -> Vec<Node<'_>> {
    let mut found = vec![];
    nodes(tree.state().root(), &mut found);
    found
}

/// The whole of each text that is not a field.
fn documents(tree: &Tree) -> Vec<String> {
    let texts = all(tree).into_iter();
    let texts = texts.filter(|node| node.role() == Role::Document && node.supports_text_ranges());
    texts.map(|node| node.document_range().text()).collect()
}

/// What the note is heard as, a line at a time, from the group with its name.
/// While the text has the keyboard, the name is on that and not on the group.
fn heard(tree: &Tree, name: &str) -> Vec<String> {
    let page = all(tree).into_iter().find_map(|node| {
        let node = Some(node).filter(|node| node.label().as_deref() == Some(name))?;
        match node.role() {
            Role::Group => Some(node),
            Role::Document => node.parent(),
            _ => None,
        }
    });
    let page = page.unwrap_or_else(|| panic!("no page {name}"));
    let mut inside = vec![];
    nodes(page, &mut inside);
    let mut lines = vec![];
    for node in inside {
        match node.role() {
            Role::Document => lines.extend(node.document_range().text().lines().map(str::to_owned)),
            Role::Heading => lines.extend(node.label()),
            Role::Label => lines.extend(node.value()),
            _ => {}
        }
    }
    lines
}

/// Goes through each text in the window by every unit a screen reader has, to
/// its end and back.
///
/// AccessKit finds a paragraph, and the number of a line, by going back a line
/// at a time until it is there. A step that gets nowhere never ends, and the
/// app stands still with it. So each step has to get somewhere.
fn walk(tree: &Tree) -> usize {
    let texts: Vec<_> = all(tree)
        .into_iter()
        .filter(|node| node.supports_text_ranges())
        .collect();
    for text in &texts {
        let whole = text.document_range().text();
        let mut places = vec![text.document_start()];
        while let Some(here) = places.last().filter(|here| !here.is_document_end()) {
            let next = here.forward_to_character_start();
            assert!(next > *here, "no letter after {here:?} in {whole:?}");
            assert!(places.len() <= whole.chars().count(), "no end to {whole:?}");
            places.push(next);
        }
        for here in &places {
            let at = here.to_raw();
            let forward = |unit: &str, there: TextPosition| {
                assert!(there > *here, "no {unit} after {at:?} in {whole:?}");
            };
            let back = |unit: &str, there: TextPosition| {
                assert!(there < *here, "no {unit} before {at:?} in {whole:?}");
            };
            if !here.is_document_end() {
                forward("letter", here.forward_to_character_end());
                forward("word", here.forward_to_word_start());
                forward("word", here.forward_to_word_end());
                forward("line", here.forward_to_line_start());
                forward("line", here.forward_to_line_end());
            }
            if !here.is_document_start() {
                back("letter", here.backward_to_character_start());
                back("word", here.backward_to_word_start());
                back("line", here.backward_to_line_start());
            }
        }
        for (ix, here) in places.iter().enumerate() {
            if !here.is_document_end() {
                assert!(here.forward_to_paragraph_start() > *here);
                assert!(here.forward_to_paragraph_end() > *here);
                assert!(here.forward_to_page_end().is_document_end());
            }
            if !here.is_document_start() {
                assert!(here.backward_to_paragraph_start() < *here);
                assert!(here.backward_to_page_start().is_document_start());
            }
            let before = whole.graphemes(true).take(ix);
            let line = before.filter(|letter| letter.ends_with('\n')).count();
            assert_eq!(here.to_line_index(), line, "{ix} in {whole:?}");
        }
    }
    texts.len()
}

/// Opens a note in a view, and gives what there is to read.
fn opened<R>(
    note: &str,
    view: ViewMode,
    cx: &mut TestAppContext,
    look: impl FnOnce(&Open, &ScreenReader, &mut TestAppContext) -> R,
) -> R {
    let (_folder, root) = folder(note);
    start(&in_view(view), cx);
    let open = Open::new(&root, cx);
    let reader = ScreenReader::start(open.record.window, cx);
    let _ = draw(&open, cx);
    let seen = look(&open, &reader, cx);
    close(open.record.window, cx);
    seen
}

/// Every line of the page once, where it is drawn, in one text.
#[gpui_kit::test]
fn preview_and_live_are_read_from_the_top_down(cx: &mut TestAppContext) {
    let (texts, lines) = opened(PAGE, ViewMode::Preview, cx, |_, reader, cx| {
        let tree = read(reader, cx);
        (documents(&tree).len(), heard(&tree, "Preview · Note.md"))
    });
    assert_eq!(texts, 1);
    assert_eq!(
        lines,
        [
            "status: draft",
            "tags: sea, boat",
            "Harbour",
            "The tide turns at Embedded.[1]",
            "warning — Low water",
            "Wait for noon.",
            "☐ Look",
            "Hour",
            "Tide",
            "12",
            "high",
            "• one",
            "• deeper",
            "A. deepest",
            "• two",
            "☑ done",
            "☐ open",
            "• under",
            "7. seven",
            "More of it.",
            "8. eight",
            "Mind the step.",
            "9. a Vega",
            "10. ten",
            "Boat",
            "Berth",
            "Vega",
            "",
            "Lyra",
            "4",
            "Quoted.",
            "let boats = 2;",
            "",
            "let berths = 4;",
            "x²",
            "Vega",
            "From another note.",
            "☐ with a task",
            "Database: Boats.base",
            "Left.",
            "Right.",
            "Then y² is all.",
            "[1] Said so.",
        ]
    );

    // Live counts the lists as they are nested, has the mark or the checkbox
    // of an item beside it, and shows these signs as they are written.
    let in_live = lines.iter().flat_map(|line| match line.as_str() {
        "The tide turns at Embedded.[1]" => vec!["The tide turns at Embedded.[^1]"],
        "• deeper" => vec!["◦", "deeper"],
        "A. deepest" => vec!["a.", "deepest"],
        "☑ done" => vec!["done"],
        "☐ open" => vec!["open"],
        "x²" => vec!["$$\nx^2\n$$"],
        "Then y² is all." => vec!["Then $y^2$ is all."],
        line => match line.split_once(' ') {
            Some((mark @ ("•" | "7." | "8." | "9." | "10."), text)) => vec![mark, text],
            _ => vec![line],
        },
    });
    let lines = opened(PAGE, ViewMode::Live, cx, |_, reader, cx| {
        heard(&read(reader, cx), "Note")
    });
    assert_eq!(lines, in_live.collect::<Vec<_>>());
}

/// The introduction of a folder, and the cards of a board.
#[gpui_kit::test]
fn a_folder_and_a_card_are_read_from_the_top_down(cx: &mut TestAppContext) {
    let note =
        "Boats.\n\n> [!note] Mind this\n> - [ ] The tide\n\n| A | B |\n| --- | --- |\n| c | d |\n";
    let expected = "Boats.\nnote — Mind this\n☐ The tide\nA\nB\nc\nd";
    let (_folder, root) = folder("Text.\n");
    std::fs::create_dir(root.join("Fleet")).unwrap();
    std::fs::write(root.join("Fleet/README.md"), note).unwrap();
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let reader = ScreenReader::start(open.record.window, cx);
    open.update(cx, |ws, window, cx| {
        ws.open_folder_page(root.join("Fleet"), window, cx)
    });
    let _ = draw(&open, cx);
    assert_eq!(documents(&read(&reader, cx)), [expected]);
    close(open.record.window, cx);

    let board = Board::new(&root, "Fleet.canvas", &[note], cx);
    let reader = ScreenReader::start(board.record.window, cx);
    assert_eq!(documents(&read(&reader, cx)), [expected]);
}

/// A callout reads what is shown of it, and an embedded note what is in its
/// file.
#[gpui_kit::test]
fn what_is_read_follows_what_is_drawn(cx: &mut TestAppContext) {
    let note = "> [!note]- Tide\n> Low.\n\n![[Embedded]]\n";
    let (_folder, root) = folder(note);
    start(&in_view(ViewMode::Preview), cx);
    let open = Open::new(&root, cx);
    let reader = ScreenReader::start(open.record.window, cx);
    let text = |cx: &mut TestAppContext| {
        let _ = draw(&open, cx);
        documents(&read(&reader, cx)).concat()
    };
    let embedded = "From another note.\n☐ with a task";
    assert_eq!(text(cx), format!("note — Tide\n{embedded}"));
    let mut drawn = draw(&open, cx);
    let header = drawn.debug_bounds("callout-header").unwrap();
    drawn.simulate_click(header.center(), Default::default());
    assert_eq!(text(cx), format!("note — Tide\nLow.\n{embedded}"));
    std::fs::write(root.join("Embedded.md"), "Changed since.\n").unwrap();
    // A page looks for its embedded notes again once the vault has heard of a
    // change, and not for every frame.
    assert_eq!(text(cx), format!("note — Tide\nLow.\n{embedded}"));
    open.update(cx, |ws, _, cx| {
        ws.vault.update(cx, |vault, cx| vault.refresh(cx))
    });
    assert_eq!(text(cx), "note — Tide\nLow.\nChanged since.");
}

/// The checkbox of a task comes after the page, and is called what the task
/// says and not how it is written.
#[gpui_kit::test]
fn a_task_in_preview_is_called_what_it_says(cx: &mut TestAppContext) {
    let note = "- [ ] Buy [[Embedded|boat]] ![[Vega.png]]\n  - under\n- [x] **done**\n- plain\n\
                - [ ] <!-- later -->\n  - [ ] first\n- [ ] <br>\n\n  ```\n  code\n  ```\n\
                - [ ] one\n  line\n\n  More of it.\n";
    let names = opened(note, ViewMode::Preview, cx, |_, reader, cx| {
        let nodes = reader.nodes(cx).into_iter();
        let boxes = nodes.filter(|node| node.is(Role::CheckBox));
        boxes.map(|node| node.name).collect::<Vec<_>>()
    });
    let expected = [
        "Buy boat Vega",
        "done",
        "Task on line 5",
        "first",
        "Task on line 7",
        "one line",
    ];
    assert_eq!(names, expected);
}

/// One with nothing in it is called the same in Live, also under properties.
#[gpui_kit::test]
fn a_task_that_says_nothing_is_called_after_its_line(cx: &mut TestAppContext) {
    let note = "---\nstatus: draft\n---\n\n- [ ] <!-- later -->\n- [x] <br>\n\n\
                > [!note]\n> - [ ] <br>\n";
    for (language, names) in [
        (
            Language::English,
            ["Task on line 5", "Task on line 6", "Task"],
        ),
        (
            Language::Norwegian,
            ["Oppgave på linje 5", "Oppgave på linje 6", "Oppgave"],
        ),
    ] {
        for view in [ViewMode::Preview, ViewMode::Live] {
            let (_folder, root) = folder(note);
            let settings = Settings {
                language,
                ..in_view(view)
            };
            start(&settings, cx);
            let open = Open::new(&root, cx);
            let reader = ScreenReader::start(open.record.window, cx);
            let _ = draw(&open, cx);
            assert_eq!(reader.names(Role::CheckBox, cx), names, "{view:?}");
            close(open.record.window, cx);
        }
    }
}

/// A screen reader starts at the place of the keyboard, and gets text only of
/// the text itself. The keyboard stays with the page around it.
#[gpui_kit::test]
fn a_note_in_preview_has_the_keyboard_at_its_text(cx: &mut TestAppContext) {
    let note = "# One\n\nText of it.\n\n- [ ] task\n\n[web](https://a.no)\n\n![[Boats.base]]\n";
    let (_folder, root) = folder(note);
    std::fs::write(root.join("Empty.md"), "").unwrap();
    start(&in_view(ViewMode::Preview), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    // The role and name of the place, and the names of what is around it.
    let place = |cx: &mut TestAppContext| {
        let _ = draw(&open, cx);
        let here = reader.focus(cx);
        let tree = read(&reader, cx);
        let nodes = all(&tree).into_iter();
        let mut nodes = nodes.filter(|node| node.role() == Role::Document);
        let text = nodes.next().expect("one text");
        assert!(nodes.next().is_none(), "one text");
        let around = std::iter::successors(text.parent(), |node| node.parent());
        // Not the window, which is called after the folder.
        let around = around.filter(|node| !node.is_root());
        let around = around.filter_map(|node| node.label());
        (here.role, here.name, around.collect::<Vec<_>>())
    };
    let is = |role: &str, name: &str, around: &[&str]| {
        let around = around.iter().map(|name| name.to_string());
        (role.to_owned(), name.to_owned(), around.collect::<Vec<_>>())
    };
    let on_text = is("Document", "Preview · Note.md", &["Editor pane"]);
    let in_page = |role, name| is(role, name, &["Preview · Note.md", "Editor pane"]);
    assert_eq!(place(cx), on_text);
    open.update(cx, |ws, window, _| {
        assert!(ws.focus_handle.is_focused(window))
    });
    let tree = read(&reader, cx);
    let text = tree.state().focus_in_tree().document_range().text();
    assert_eq!(text, "One\nText of it.\n☐ task\nweb\nDatabase: Boats.base");

    // Tab goes to what is in the text.
    let steps = ["Add property", "task", "web"].map(|name| {
        for _ in 0..40 {
            if place(cx).1 == name {
                break;
            }
            cx.simulate_keystrokes(window, "tab");
        }
        place(cx)
    });
    let expected = [
        in_page("Button", "Add property"),
        in_page("CheckBox", "task"),
        in_page("Link", "web"),
    ];
    assert_eq!(steps, expected);
    cx.simulate_keystrokes(window, "tab");
    assert_eq!(place(cx), in_page("TextInput", "Search or prop=value"));
    open.update(cx, |ws, window, cx| ws.refocus(window, cx));
    assert_eq!(place(cx), on_text);

    // A click in the text gives it the keyboard itself.
    let text = open.update(cx, |ws, _, cx| ws.docs[0].entity.read(cx).preview.clone());
    let at = text.read_with(cx, |text, _| text.bounds().origin);
    let mut drawn = draw(&open, cx);
    drawn.simulate_click(at + point(px(20.), px(60.)), Default::default());
    assert_eq!(place(cx), on_text);
    open.update(cx, |_, window, cx| {
        assert!(text.read(cx).focus_handle().is_focused(window))
    });
    cx.simulate_keystrokes(window, "secondary-a secondary-c");
    let copied = cx.read_from_clipboard().and_then(|copied| copied.text());
    assert!(copied.is_some_and(|text| text.contains("Text of it.")));
    cx.simulate_keystrokes(window, "tab");
    assert_eq!(place(cx), in_page("CheckBox", "task"));

    // The way back from the search in a note.
    open.update(cx, |ws, window, cx| {
        let page = ws.docs[0].entity.read(cx).preview_focus.clone();
        page.focus(window, cx);
    });
    assert_eq!(place(cx), on_text);

    open.update(cx, |ws, window, cx| {
        ws.open_document(root.join("Empty.md"), window, cx);
    });
    let empty = is("Document", "Preview · Empty.md", &["Editor pane"]);
    assert_eq!(place(cx), empty);

    // Beside its source, the field has the keyboard until the text is clicked.
    open.update(cx, |ws, window, cx| {
        ws.open_document(root.join("Note.md"), window, cx);
        ws.set_view_mode(ViewMode::Split, window, cx);
    });
    let (role, _, around) = place(cx);
    assert_eq!(role, "MultilineTextInput");
    assert_eq!(around, ["Preview · Note.md", "Editor pane"]);
}

/// A callout, a task and an embedded note are read as a part of the page, so a
/// click in one is a click in the page.
#[gpui_kit::test]
fn a_click_anywhere_in_the_text_of_preview_is_at_the_text(cx: &mut TestAppContext) {
    let note = "Text of it.\n\n> [!note] Mind this\n> The tide.\n>\n> > [!tip] Deep\n\
                > > Water.\n>\n> | A | B |\n> | --- | --- |\n> | c | d |\n\n\
                - [ ] task\n  - under\n\n![[Embedded]]\n\n[web](https://a.no)\n";
    let (_folder, root) = folder(note);
    start(&in_view(ViewMode::Preview), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    let place = |cx: &mut TestAppContext| {
        let _ = draw(&open, cx);
        let here = reader.focus(cx);
        (here.role, here.name)
    };
    let on_text = ("Document".to_owned(), "Preview · Note.md".to_owned());
    let text = open.update(cx, |ws, _, cx| ws.docs[0].entity.read(cx).preview.clone());
    let bounds = text.read_with(cx, |text, _| text.bounds());
    let mut views = Vec::new();
    for y in (0..f32::from(bounds.size.height) as usize).step_by(8) {
        // Beside the checkboxes, and not on the link.
        let at = bounds.origin + point(px(60.), px(y as f32));
        draw(&open, cx).simulate_click(at, Default::default());
        assert_eq!(place(cx), on_text, "{y}");
        views.push(open.update(cx, |_, window, cx| window.focused(cx).unwrap()));
    }
    views.dedup();
    assert!(views.len() > 8, "{}", views.len());
}

/// A reader is also on for programs that only look for a window or a field, so
/// the pointer has to work as without one.
#[gpui_kit::test]
fn a_link_in_a_list_has_the_hand_with_a_reader_on(cx: &mut TestAppContext) {
    let (_folder, root) = folder("- [[Embedded]]\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let hand = |cx: &mut TestAppContext| {
        let mut drawn = draw(&open, cx);
        let row = drawn.debug_bounds("live-block-0").unwrap();
        (0..200).step_by(10).any(|x| {
            let at = point(row.left() + px(x as f32), row.center().y);
            drawn.simulate_mouse_move(at, None, Default::default());
            drawn.update(|window, _| window.refresh());
            drawn.run_until_parked();
            drawn.read(|cx| cx.debug_state())["windows"][0]["cursor_style"] == "PointingHand"
        })
    };
    assert!(hand(cx));
    let _reader = ScreenReader::start(open.record.window, cx);
    assert!(hand(cx), "not with a reader on");
}

#[gpui_kit::test]
fn a_screen_reader_gets_through_every_text(cx: &mut TestAppContext) {
    let long = format!("# Long\n\n{}\n\nAfter.\n", "a line of words ".repeat(40));
    let blocks = [
        "",
        "\n",
        "Text.\n",
        "- [ ] open\n- [x] done\n",
        "- [ ] open\n  - [ ] under\n    - deeper\n      1. deepest\n- plain\n",
        "- one\n\n  More of it.\n  - two\n    - three\n",
        "- [ ] \n- [ ] \n",
        "| A | B |\n| --- | --- |\n| c | d |\n",
        "| | |\n| --- | --- |\n| | |\n",
        "> [!note] Mind this\n> The tide turns.\n",
        "> [!note]- Shut\n> Not seen.\n",
        "> [!note]\n> > [!tip]\n> > - [ ] deep\n",
        "```columns\nLeft.\n:::colsep:::\n- [ ] right\n```\n",
        "Before.\n\n![[Embedded]]\n",
        "![[Boats.base]]\n",
        "```base\nviews:\n  - type: table\n    name: All\n```\n",
        "Word.[^1]\n\n[^1]: Said so.\n",
        "Å så blåst 🐚 e\u{301}n dag.\n\n---\n\n$$\nx^2\n$$\n",
        long.as_str(),
        PAGE,
    ];
    let mut walked = 0;
    for note in blocks {
        for view in [ViewMode::Preview, ViewMode::Live, ViewMode::Source] {
            opened(note, view, cx, |open, reader, cx| {
                println!("{view:?} of {note:?}");
                walked += walk(&read(reader, cx));
                // With the line at the caret as a field.
                open.update(cx, |ws, window, cx| {
                    if let Some(live) = ws.docs[ws.active.unwrap()].live.clone() {
                        live.update(cx, |live, cx| live.focus_block_for_line(1, window, cx));
                    }
                });
                let _ = draw(open, cx);
                walk(&read(reader, cx));
            });
        }
    }
    assert!(walked > 2 * blocks.len(), "{walked}");
    for view in [ViewMode::Preview, ViewMode::Live] {
        opened(TABLE, view, cx, |open, reader, cx| {
            type_in_a_table(open, cx);
            let _ = draw(open, cx);
            walk(&read(reader, cx));
        });
    }
}
