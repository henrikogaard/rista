//! A note's title, its parts and its cells, and the toolbar of a database.
use super::{
    closes, draw, in_view, live, message, start, type_in_a_database, type_in_a_table, vault,
    vault_with_cells, Open, BOAT, TABLE,
};
use crate::settings::{Language, Settings, ViewMode};
use crate::vault::VaultEvent;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{point, px, size, Bounds, Pixels, TestAppContext};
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
