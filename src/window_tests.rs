//! A real workspace beside a second window that reads it as it draws.
use super::{PaneMode, TableCell, ToggleSidebar, ToggleTheme, Workspace};
use crate::document::{Document, DocumentEvent};
use crate::headless::{close, in_turn, open_note, open_reader, start, ScreenReader};
use crate::settings::{Settings, WindowSession};
use crate::vault::VaultEvent;
use crate::windows::WindowRecord;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _};
use gpui_kit::{
    div, point, px, size, AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Context, Decorations,
    Entity, IntoElement, KeyDownEvent, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, PlatformInput, Point, Render, Role, Styled,
    TestAppContext, VisualTestContext, Window,
};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[path = "window_tests/caret.rs"]
mod caret;
#[path = "window_tests/chosen_row.rs"]
mod chosen_row;
#[path = "window_tests/file_dialogs.rs"]
mod file_dialogs;
#[path = "window_tests/line_ends.rs"]
mod line_ends;
#[path = "window_tests/lists.rs"]
mod lists;
#[path = "window_tests/lost_cells.rs"]
mod lost_cells;
#[path = "window_tests/notes.rs"]
mod notes;
#[path = "window_tests/pictures.rs"]
mod pictures;
#[path = "window_tests/rail.rs"]
mod rail;
#[path = "window_tests/reach.rs"]
mod reach;
#[path = "window_tests/reading.rs"]
mod reading;
#[path = "window_tests/speech.rs"]
mod speech;
#[path = "window_tests/start.rs"]
mod start;
#[path = "window_tests/tables.rs"]
mod tables;
#[path = "window_tests/typing.rs"]
mod typing;
#[path = "window_tests/views.rs"]
mod views;

/// A folder with one note, at the path the app will report for it.
fn vault(note: &str) -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    std::fs::write(root.join("Note.md"), note).unwrap();
    (folder, root)
}

struct Open {
    record: WindowRecord,
    workspace: Entity<Workspace>,
    doc: Entity<Document>,
}

impl Open {
    fn new(root: &Path, cx: &mut TestAppContext) -> Self {
        Self::with(root, "Note.md", cx)
    }

    fn with(root: &Path, note: &str, cx: &mut TestAppContext) -> Self {
        Self::of(open_note(root, note, cx), cx)
    }

    fn of(record: WindowRecord, cx: &mut TestAppContext) -> Self {
        let workspace = record.workspace.upgrade().unwrap();
        let doc = workspace.read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
        Self {
            record,
            workspace,
            doc,
        }
    }

    fn update<R>(
        &self,
        cx: &mut TestAppContext,
        change: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        let result = cx
            .update_window(self.record.window, |_, window, cx| {
                self.workspace
                    .update(cx, |workspace, cx| change(workspace, window, cx))
            })
            .unwrap();
        cx.run_until_parked();
        result
    }

    fn type_text(&self, text: &str, cx: &mut TestAppContext) {
        let doc = self.doc.clone();
        self.update(cx, |_, window, cx| {
            let editor = doc.read(cx).editor.clone();
            editor.update(cx, |editor, cx| editor.insert(text.to_owned(), window, cx));
        });
    }

    fn text(&self, cx: &mut TestAppContext) -> String {
        self.doc
            .read_with(cx, |doc, cx| doc.editor.read(cx).value().to_string())
    }

    /// A window that reads what the preference pages read as they draw.
    fn read_beside(&self, cx: &mut TestAppContext) -> AnyWindowHandle {
        let workspace = self.workspace.downgrade();
        open_reader(
            move |cx| {
                let Some(workspace) = workspace.upgrade() else {
                    return;
                };
                let workspace = workspace.read(cx);
                workspace.vault.read(cx);
                for doc in &workspace.docs {
                    doc.entity.read(cx);
                }
            },
            cx,
        )
    }
}

#[gpui_kit::test]
fn a_workspace_opens_with_its_vault_and_note(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.vault.read(cx).root.as_ref(), Some(&root));
        assert_eq!(ws.active_document_path(cx), Some(root.join("Note.md")));
    });
    assert_eq!(open.text(cx), "One line.\n");

    let second = open.read_beside(cx);
    assert_ne!(second, open.record.window);
    close(second, cx);
    assert_eq!(open.text(cx), "One line.\n");
}

/// Another program saves `text` as the open note, and the app notices.
fn save_outside(open: &Open, root: &Path, text: &str, cx: &mut TestAppContext) {
    std::fs::write(root.join("Note.md"), text).unwrap();
    open.update(cx, |ws, window, cx| {
        ws.active_doc().unwrap().clone().update(cx, |doc, cx| {
            doc.invalidate_disk_stamp();
            doc.check_external(window, cx);
        })
    });
}

#[gpui_kit::test]
fn live_goes_on_in_the_same_paragraph_after_an_outside_change(cx: &mut TestAppContext) {
    let (_folder, root) = vault("# Log\n\nFirst paragraph.\n\nSecond.\n\nThird.\n");
    let settings = Settings {
        view_mode: crate::settings::ViewMode::Live,
        ..Default::default()
    };
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let live = open.workspace.read_with(cx, |ws, _| {
        ws.docs[ws.active.unwrap()]
            .live
            .clone()
            .expect("Live is open")
    });
    open.update(cx, |_, window, cx| {
        live.update(cx, |live, cx| live.focus_block_for_line(7, window, cx))
    });
    cx.simulate_keystrokes(open.record.window, "end");
    cx.simulate_input(open.record.window, " Mine.");
    let mine = "# Log\n\nFirst paragraph.\n\nSecond.\n\nThird. Mine.\n";
    assert_eq!(open.text(cx), mine);
    open.update(cx, |_, _, cx| {
        open.doc.update(cx, |doc, cx| doc.save(cx)).unwrap()
    });

    // Text above grows, then shrinks, and the last time the paragraph goes.
    let longer = mine.replace("First", "A much longer first");
    save_outside(&open, &root, &longer, cx);
    assert_eq!(open.text(cx), longer);
    cx.simulate_input(open.record.window, " More.");
    assert_eq!(open.text(cx), longer.replace("Mine.", "Mine. More."));
    open.update(cx, |_, _, cx| {
        open.doc.update(cx, |doc, cx| doc.save(cx)).unwrap()
    });

    let shorter = "Second.\n\nThird. Mine. More.\n";
    save_outside(&open, &root, shorter, cx);
    cx.simulate_input(open.record.window, " Again.");
    assert_eq!(open.text(cx), "Second.\n\nThird. Mine. More. Again.\n");
    open.update(cx, |_, _, cx| {
        open.doc.update(cx, |doc, cx| doc.save(cx)).unwrap()
    });

    save_outside(&open, &root, "Second.\n", cx);
    cx.simulate_input(open.record.window, "!");
    let text = open.text(cx);
    assert_eq!(text.replace('!', ""), "Second.\n");
}

#[gpui_kit::test]
fn the_caret_stays_in_source_after_an_outside_change(cx: &mut TestAppContext) {
    let (_folder, root) = vault("# Log\n\nFirst paragraph.\n\nThird.\n");
    let settings = Settings {
        view_mode: crate::settings::ViewMode::Source,
        ..Default::default()
    };
    start(&settings, cx);
    let open = Open::new(&root, cx);
    open.update(cx, |_, window, cx| {
        let editor = open.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| {
            let end = editor.value().find("Third.").unwrap();
            editor.set_selected_range(end..end + 5, cx);
            editor.focus(window, cx);
        })
    });
    save_outside(
        &open,
        &root,
        "# Log\n\nA longer first paragraph.\n\nThird.\n",
        cx,
    );
    let editor = open.doc.read_with(cx, |doc, _| doc.editor.clone());
    let selected = editor.read_with(cx, |editor, _| {
        editor.value()[editor.selected_range()].to_owned()
    });
    assert_eq!(selected, "Third");
    cx.simulate_input(open.record.window, "Last");
    assert_eq!(
        open.text(cx),
        "# Log\n\nA longer first paragraph.\n\nLast.\n"
    );
}

#[gpui_kit::test]
fn norwegian_letters_on_linux_are_not_quotes_and_brackets(cx: &mut TestAppContext) {
    let (_folder, root) = vault("");
    let settings = Settings {
        view_mode: crate::settings::ViewMode::Source,
        ..Default::default()
    };
    start(&settings, cx);
    let open = Open::new(&root, cx);
    open.update(cx, |_, window, cx| {
        let editor = open.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx))
    });
    // The key's name on Linux, and what it types.
    let window = open.record.window;
    cx.simulate_keystrokes(window, "'->æ [->å \"->Æ {->Å ]->¨ ;->ø");
    assert_eq!(open.text(cx), "æåÆÅ¨ø");
    cx.simulate_keystrokes(window, "[ \" x");
    assert_eq!(open.text(cx), "æåÆÅ¨ø[\"x\"]");
    // A dead key types nothing until the next one.
    for key in ["]", "'"] {
        cx.update_window(window, |_, window, cx| {
            let press = PlatformInput::KeyDown(KeyDownEvent {
                keystroke: Keystroke {
                    key: key.into(),
                    ..Default::default()
                },
                is_held: false,
                prefer_character_input: false,
            });
            window.dispatch_event(press, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    assert_eq!(open.text(cx), "æåÆÅ¨ø[\"x\"]");
}

#[test]
fn a_key_that_ends_a_dead_key_on_windows_is_left_to_the_system() {
    let typed =
        |key: &'static str, windows| super::typed_sign(&Keystroke::parse(key).unwrap(), windows);
    // The key, what it types, and what is paired on Windows and elsewhere.
    for (key, windows, elsewhere) in [
        // Dead ~ and `, then space.
        ("space->~", None, Some("~")),
        ("space->`", None, Some("`")),
        ("space->^", None, Some("^")),
        ("space-> ", Some(" "), Some(" ")),
        // A dead key pressed twice, and one before a letter it does not take.
        ("'->''", None, None),
        ("b->~b", None, None),
        ("a->ã", Some("ã"), Some("ã")),
        // AltGr, and a sign with a key of its own.
        ("ctrl-alt-8->[", Some("["), Some("[")),
        ("`->`", Some("`"), Some("`")),
        ("enter", None, None),
    ] {
        assert_eq!(typed(key, true).as_deref(), windows, "{key} on Windows");
        assert_eq!(typed(key, false).as_deref(), elsewhere, "{key}");
    }
}

#[gpui_kit::test]
fn a_dead_key_pressed_twice_types_both_signs(cx: &mut TestAppContext) {
    let (_folder, root) = vault("");
    start(&in_view(crate::settings::ViewMode::Source), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |_, window, cx| {
        let editor = open.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx))
    });
    let window = open.record.window;
    cx.simulate_keystrokes(window, "'->'' x");
    assert_eq!(open.text(cx), "''x");
    cx.simulate_keystrokes(window, "enter space->~ x");
    assert_eq!(open.text(cx), "''x\n~x");
}

#[gpui_kit::test]
fn an_untouched_note_in_live_keeps_its_properties_on_top(cx: &mut TestAppContext) {
    let note = "---\ntags: [a]\n---\nText.\n";
    let (_folder, root) = vault(note);
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    save_outside(&open, &root, &note.replace("Text", "More text"), cx);
    cx.simulate_input(open.record.window, "x");
    assert!(open.text(cx).starts_with("---\ntags: [a]\n---\n"));

    // Nor does a caret from Source go above them.
    let live = live(&open, cx);
    open.update(cx, |_, window, cx| {
        live.update(cx, |live, cx| live.focus_block_for_line(4, window, cx));
        let editor = open.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| editor.set_selected_range(0..0, cx));
        live.update(cx, |live, cx| live.focus_active_or_first(window, cx))
    });
    cx.simulate_input(open.record.window, "y");
    let text = open.text(cx);
    assert!(text.starts_with("---\ntags: [a]\n---\n"), "{text}");
    assert!(text.contains('y'), "{text}");
}

#[gpui_kit::test]
fn an_untouched_note_in_live_is_at_rest_after_an_outside_change(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    save_outside(&open, &root, "New.\nText.\n", cx);
    let live = live(&open, cx);
    assert!(live.read_with(cx, |live, cx| live.is_untouched(cx)));
    cx.simulate_input(open.record.window, "x");
    assert_eq!(open.text(cx), "xNew.\nText.\n");
}

#[gpui_kit::test]
fn an_untouched_note_in_live_is_at_rest_after_it_gets_properties(cx: &mut TestAppContext) {
    for note in ["# First\n\nText.\n", "# First\r\n\r\nText.\r\n"] {
        let (_folder, root) = vault(note);
        start(&in_view(crate::settings::ViewMode::Live), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        open.update(cx, |ws, window, cx| {
            window.activate_window();
            let schema = ws.vault.read(cx).property_schema.clone();
            let language = ws.settings.language;
            crate::properties::open_properties(open.doc.clone(), schema, language, window, cx)
        });
        // **Add property** has the keyboard, and is pressed when the key is let
        // go.
        let mut drawn = draw(&open, cx);
        let keystroke = Keystroke::parse("space").unwrap();
        drawn.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        drawn.simulate_event(gpui_kit::KeyUpEvent { keystroke });
        let name = drawn.debug_bounds("prop-key-0").unwrap().center();
        drawn.simulate_click(name, Default::default());
        cx.simulate_input(window, "z");
        cx.simulate_keystrokes(window, "enter");
        let now = open.text(cx);
        assert!(now.starts_with("---") && now.ends_with(note), "{now}");
        let live = live(&open, cx);
        assert!(live.read_with(cx, |live, cx| live.is_untouched(cx)));
        cx.simulate_input(window, "x");
        assert_eq!(open.text(cx), now.replace("First", "xFirst"));
    }
}

#[gpui_kit::test]
fn text_in_live_never_joins_the_line_that_ends_the_properties(cx: &mut TestAppContext) {
    let (_folder, root) = vault("---\ntags: a\n---");
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let below = drawn.debug_bounds("live-column").unwrap();
    drawn.simulate_click(below.center(), Default::default());
    cx.simulate_input(open.record.window, "Hello");
    assert_eq!(open.text(cx), "---\ntags: a\n---\nHello");
}

#[gpui_kit::test]
fn a_selection_never_grows_over_what_another_program_wrote(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Intro.\n\nAlpha beta gamma.\n\nEnd.\n");
    start(&in_view(crate::settings::ViewMode::Source), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |_, window, cx| {
        let editor = open.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| {
            let start = editor.value().find("beta").unwrap();
            let end = editor.value().find("End").unwrap();
            editor.set_selected_range(start..end, cx);
            editor.focus(window, cx);
        })
    });
    let now = "Another program.\n\nIntro.\n\nAlpha beta delta.\n\nEnd.\n\nMore.\n";
    save_outside(&open, &root, now, cx);
    cx.simulate_input(open.record.window, "x");
    assert_eq!(open.text(cx), now.replace("beta", "xbeta"));
}

#[gpui_kit::test]
fn a_click_on_a_link_leaves_no_selection_behind(cx: &mut TestAppContext) {
    let (_folder, root) = vault("# Top\n\nSee [[#Top]] here.\n\nSecond.\n\nThird.\n");
    start(&in_view(crate::settings::ViewMode::Preview), cx);
    let open = Open::new(&root, cx);
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let link = drawn.debug_bounds("wiki-link").unwrap().center();
    drawn.simulate_click(link, Default::default());
    for down in [20., 60., 120.] {
        let at = link + point(px(90.), px(down));
        drawn.simulate_mouse_move(at, None, Default::default());
        drawn.run_until_parked();
    }
    let selected =
        drawn.update(|window, cx| gpui_kit::base::TextSelection::selected_text(window, cx));
    assert_eq!(selected, "");
}

/// Press at one place, move to the other and let go.
fn drag(window: AnyWindowHandle, from: Point<Pixels>, to: Point<Pixels>, cx: &mut TestAppContext) {
    let mut drawn = VisualTestContext::from_window(window, cx);
    drawn.simulate_mouse_down(from, MouseButton::Left, Default::default());
    for step in 1..=5 {
        let at = from + (to - from) * (step as f32 / 5.);
        drawn.simulate_mouse_move(at, MouseButton::Left, Default::default());
        drawn.run_until_parked();
    }
    drawn.simulate_mouse_up(to, MouseButton::Left, Default::default());
    drawn.run_until_parked();
}

/// A board with a card for each text, side by side.
struct Board {
    record: WindowRecord,
    workspace: Entity<Workspace>,
    doc: Entity<Document>,
    path: PathBuf,
}

impl Board {
    fn new(root: &Path, name: &str, cards: &[&str], cx: &mut TestAppContext) -> Self {
        let nodes: Vec<_> = cards
            .iter()
            .enumerate()
            .map(|(ix, text)| {
                serde_json::json!({
                    "id": format!("{ix}"), "type": "text", "text": text,
                    "x": ix * 400, "y": 0, "width": 300, "height": 120,
                })
            })
            .collect();
        let board = serde_json::json!({ "nodes": nodes, "edges": [] });
        Self::open(root, name, &board, cx)
    }

    fn open(root: &Path, name: &str, board: &serde_json::Value, cx: &mut TestAppContext) -> Self {
        let path = root.join(name);
        std::fs::write(&path, board.to_string()).unwrap();
        let record = open_note(root, name, cx);
        let workspace = record.workspace.upgrade().unwrap();
        let doc = workspace.read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
        Self {
            record,
            workspace,
            doc,
            path,
        }
    }

    fn card(&self, card: usize, cx: &mut TestAppContext) -> Bounds<Pixels> {
        VisualTestContext::from_window(self.record.window, cx)
            .debug_bounds(["card-0", "card-1"][card])
            .unwrap()
    }

    /// A place on the first word of a card.
    fn word(&self, card: usize, cx: &mut TestAppContext) -> Point<Pixels> {
        self.card(card, cx).origin + point(px(20.), px(18.))
    }

    /// A double click opens the first card, with the keyboard in its text.
    fn edit(&self, cx: &mut TestAppContext) {
        let position = self.word(0, cx);
        let mut drawn = VisualTestContext::from_window(self.record.window, cx);
        // Only a window in front tells that the keyboard has left the card.
        drawn.update(|window, _| window.activate_window());
        drawn.run_until_parked();
        for click_count in 1..=2 {
            drawn.simulate_event(MouseDownEvent {
                position,
                click_count,
                ..Default::default()
            });
            drawn.simulate_event(MouseUpEvent {
                position,
                click_count,
                ..Default::default()
            });
        }
        drawn.run_until_parked();
    }

    fn saved(&self, cx: &TestAppContext) -> serde_json::Value {
        let text = self
            .doc
            .read_with(cx, |doc, cx| doc.editor.read(cx).value().to_string());
        serde_json::from_str(&text).unwrap()
    }

    /// Nothing was opened, created, searched for or selected.
    fn untouched(&self, cx: &mut TestAppContext) -> bool {
        if cx.opened_url().is_some() {
            return false;
        }
        let front = self
            .workspace
            .read_with(cx, |ws, cx| ws.active_document_path(cx));
        cx.update_window(self.record.window, |_, window, cx| {
            front.as_ref() == Some(&self.path)
                && !window.has_active_dialog(cx)
                && gpui_kit::base::TextSelection::selected_text(window, cx).is_empty()
        })
        .unwrap()
    }
}

#[gpui_kit::test]
fn a_right_click_in_the_text_of_a_card_is_not_for_the_board(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&Settings::default(), cx);
    let board = Board::new(&root, "Board.canvas", &["Old", "Other"], cx);
    let window = board.record.window;
    board.edit(cx);
    let (card, other) = (board.card(0, cx), board.card(1, cx));
    let reader = ScreenReader::start(window, cx);
    let shown = |role: Role, name: &str, cx: &mut TestAppContext| {
        let mut nodes = reader.nodes(cx);
        nodes.retain(|node| node.is(role) && node.name == name);
        nodes.len()
    };
    let right_click = |at: Point<Pixels>, cx: &mut TestAppContext| {
        let mut drawn = VisualTestContext::from_window(window, cx);
        drawn.simulate_mouse_down(at, MouseButton::Right, Default::default());
        drawn.run_until_parked();
        drawn.simulate_mouse_up(at, MouseButton::Right, Default::default());
        drawn.run_until_parked();
    };
    // On a word, below the text, and near the corner of the card.
    for (x, y) in [(20., 18.), (150., 60.), (280., 100.)] {
        right_click(card.origin + point(px(x), px(y)), cx);
        reader.redraw(cx);
        assert_eq!(shown(Role::Menu, "Canvas", cx), 0, "at {x}, {y}");
        let text = shown(Role::MultilineTextInput, "Card text", cx);
        assert_eq!(text, 1, "at {x}, {y}");
    }
    right_click(other.center(), cx);
    assert_eq!(shown(Role::Menu, "Card", cx), 1);
    right_click(card.bottom_left() + point(px(20.), px(80.)), cx);
    assert_eq!(shown(Role::Menu, "Canvas", cx), 1);
}

/// On Linux the menu of a text is drawn in the window, and has the keyboard.
#[gpui_kit::test]
fn a_card_stays_open_under_the_menu_of_its_text(cx: &mut TestAppContext) {
    use gpui_kit::component::input::AnyInputState;
    let (_folder, root) = vault("Text.\n");
    start(&Settings::default(), cx);
    let board = Board::new(&root, "Board.canvas", &["Old"], cx);
    let window = board.record.window;
    let menu = board
        .workspace
        .read_with(cx, |ws, _| ws.focus_handle.clone());
    let reader = ScreenReader::start(window, cx);
    for of_the_text in [true, false] {
        board.edit(cx);
        cx.update_window(window, |_, window, cx| {
            let Some(AnyInputState::Editor(text)) = window.focused_input(cx) else {
                panic!("no card is open");
            };
            let popup = of_the_text.then(|| menu.clone());
            text.update(cx, |text, cx| text.set_selection_focus(popup, cx));
            menu.focus(window, cx);
        })
        .unwrap();
        cx.run_until_parked();
        reader.redraw(cx);
        let texts = reader.all(Role::MultilineTextInput, "Card text", cx);
        assert_eq!(texts.len(), usize::from(of_the_text));
    }
}

#[gpui_kit::test]
fn a_card_is_moved_by_the_link_in_it(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    std::fs::write(root.join("Other.md"), "Other.\n").unwrap();
    start(&Settings::default(), cx);
    for (name, text) in [
        ("Wiki.canvas", "[[Other]] here"),
        ("Plain.canvas", "[Other](Other.md) here"),
        ("Embed.canvas", "![[Missing]]"),
        ("Tag.canvas", "#other here"),
        // Last, since an address stays opened.
        ("Site.canvas", "[Site](https://example.org) here"),
    ] {
        let board = Board::new(&root, name, &[text], cx);
        let link = board.word(0, cx);
        drag(
            board.record.window,
            link,
            link + point(px(43.), px(43.)),
            cx,
        );
        assert_ne!(board.saved(cx)["nodes"][0]["x"], 0, "{name}");
        assert!(board.untouched(cx), "{name} was clicked");

        // There and back is a drag as well. A hand that shakes still clicks.
        let link = board.word(0, cx);
        let mut drawn = VisualTestContext::from_window(board.record.window, cx);
        drawn.simulate_mouse_down(link, MouseButton::Left, Default::default());
        for at in [link + point(px(9.), px(0.)), link] {
            drawn.simulate_mouse_move(at, MouseButton::Left, Default::default());
        }
        drawn.simulate_mouse_up(link, MouseButton::Left, Default::default());
        assert!(board.untouched(cx), "{name} was clicked");
        drag(board.record.window, link, link + point(px(1.), px(0.)), cx);
        assert!(!board.untouched(cx), "{name} was not clicked");
    }
}

#[gpui_kit::test]
fn a_drag_that_ends_on_a_link_does_not_open_it(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&Settings::default(), cx);
    // The text of a card opens an address wherever the press was.
    let link = "[Site](https://example.org) here";
    for name in ["frame", "card", "edge", "corner"] {
        let board = Board::new(&root, &format!("{name}.canvas"), &[link, link], cx);
        let (first, second) = (board.word(0, cx), board.word(1, cx));
        let card = board.card(0, cx);
        // A click on its empty part selects the card and shows its handles.
        let empty = first + point(px(0.), px(60.));
        drag(board.record.window, empty, empty, cx);
        let (from, to) = match name {
            "frame" => (card.origin - point(px(0.), px(40.)), first),
            "card" => (empty, second),
            "edge" => (point(card.right() - px(5.), card.center().y), second),
            _ => (card.bottom_right() - point(px(5.), px(5.)), first),
        };
        drag(board.record.window, from, to, cx);
        assert_eq!(cx.opened_url(), None, "the {name}");
        let saved = board.saved(cx);
        assert_eq!(saved["nodes"][0]["x"] != 0, name == "card", "{name}");
        assert_eq!(
            saved["nodes"][0]["width"] != 300,
            name == "corner",
            "{name}"
        );
        assert_eq!(saved["edges"][0].is_object(), name == "edge", "{name}");
    }

    // The middle button moves the whole board, until it lets go.
    let board = Board::new(&root, "board.canvas", &[link], cx);
    let from = board.word(0, cx);
    let to = from + point(px(12.), px(12.));
    let mut drawn = VisualTestContext::from_window(board.record.window, cx);
    drawn.simulate_mouse_down(from, MouseButton::Middle, Default::default());
    drawn.simulate_mouse_move(to, MouseButton::Middle, Default::default());
    drawn.run_until_parked();
    drawn.simulate_mouse_up(to, MouseButton::Middle, Default::default());
    drawn.simulate_mouse_move(to + point(px(30.), px(0.)), None, Default::default());
    drawn.run_until_parked();
    assert_eq!(cx.opened_url(), None, "the board");
    assert_eq!(board.word(0, cx), to);
}

/// No pointer tells where a key or the menu zooms. A pinch has one.
#[gpui_kit::test]
fn a_board_zooms_around_its_middle_or_the_pointer(cx: &mut TestAppContext) {
    use crate::actions::{SplitPaneRight, ZoomIn, ZoomOut};
    type Act = fn(AnyWindowHandle, &mut TestAppContext);
    let (_folder, root) = vault("Text.\n");
    start(&Settings::default(), cx);
    let board = Board::new(&root, "Board.canvas", &["One"], cx);
    let window = board.record.window;
    let near = |a: Point<Pixels>, b: Point<Pixels>| {
        (a.x - b.x).abs() < px(1.) && (a.y - b.y).abs() < px(1.)
    };
    // With shift the key is no shortcut, and the board reads it itself.
    let acts: [(&str, f32, Act); 6] = [
        ("key in", 1.2, |window, cx| {
            cx.simulate_keystrokes(window, "secondary-=")
        }),
        ("menu in", 1.2, |window, cx| {
            cx.dispatch_action(window, ZoomIn)
        }),
        ("read in", 1.2, |window, cx| {
            cx.simulate_keystrokes(window, "secondary-shift-=")
        }),
        ("key out", 1. / 1.2, |window, cx| {
            cx.simulate_keystrokes(window, "secondary--")
        }),
        ("menu out", 1. / 1.2, |window, cx| {
            cx.dispatch_action(window, ZoomOut)
        }),
        ("read out", 1. / 1.2, |window, cx| {
            cx.simulate_keystrokes(window, "secondary-shift--")
        }),
    ];
    let mut middle = Point::default();
    for pane in ["whole", "split"] {
        if pane == "split" {
            cx.dispatch_action(window, SplitPaneRight);
        }
        // This puts the only card in the middle of the pane it is in.
        cx.simulate_keystrokes(window, "secondary-0");
        let fitted = board.card(0, cx);
        assert!(!near(fitted.center(), middle), "{pane}");
        middle = fitted.center();
        let mut width = fitted.size.width;
        for (name, factor, act) in acts {
            act(window, cx);
            let card = board.card(0, cx);
            width = width * factor;
            assert!(
                (card.size.width - width).abs() < px(1.),
                "{pane}, {name}: {card:?}"
            );
            assert!(near(card.center(), middle), "{pane}, {name}: {card:?}");
        }
        // As far in as it goes, and then once more.
        for _ in 0..12 {
            cx.simulate_keystrokes(window, "secondary-=");
        }
        let card = board.card(0, cx);
        assert_eq!(card.size.width, px(1200.), "{pane}");
        assert!(near(card.center(), middle), "{pane}: {card:?}");
        cx.simulate_keystrokes(window, "secondary-=");
        assert_eq!(board.card(0, cx), card, "{pane}");
    }

    cx.simulate_keystrokes(window, "secondary-0");
    let card = board.card(0, cx);
    let at = card.origin + point(px(30.), px(20.));
    let mut drawn = VisualTestContext::from_window(window, cx);
    drawn.simulate_mouse_move(at, None, Default::default());
    drawn.simulate_event(gpui_kit::PinchEvent {
        position: at,
        delta: 0.1,
        ..Default::default()
    });
    let pinched = board.card(0, cx);
    assert!(
        near(pinched.origin, at - point(px(33.), px(22.))),
        "{card:?}, {pinched:?}"
    );

    // A card in the hand is let go where it is seen.
    let held = pinched.center();
    let to = held + point(px(40.), px(60.));
    drawn.simulate_mouse_down(held, MouseButton::Left, Default::default());
    drawn.simulate_mouse_move(to, MouseButton::Left, Default::default());
    drawn.simulate_keystrokes("secondary-=");
    drawn.simulate_mouse_move(to, MouseButton::Left, Default::default());
    let seen = board.card(0, &mut drawn);
    drawn.simulate_mouse_up(to, MouseButton::Left, Default::default());
    assert_eq!(board.card(0, cx), seen);
    assert_ne!(board.saved(cx)["nodes"][0]["y"], 0);
}

#[gpui_kit::test]
fn the_name_of_a_line_waits_until_the_line_can_hold_it(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let card = |id: &str, x: i32, y: i32| {
        serde_json::json!({
            "id": id, "type": "text", "text": "Card", "x": x, "y": y, "width": 300, "height": 120,
        })
    };
    // Every gap is 40. A line that goes down holds a name by its height.
    let content = serde_json::json!({
        "nodes": [card("0", 0, 0), card("1", 340, 0), card("2", 0, 160)],
        "edges": [
            {"id": "curved", "fromNode": "0", "toNode": "1", "label": "depends"},
            {"id": "straight", "fromNode": "0", "toNode": "1", "label": "WWW", "curve": "straight"},
            {"id": "down", "fromNode": "0", "toNode": "2", "label": "goes on in the next one"},
        ],
    });
    const LABELS: [&str; 3] = [
        "edge-label-curved",
        "edge-label-straight",
        "edge-label-down",
    ];
    for (name, ui_font_size) in [("Board.canvas", 13.), ("Large.canvas", 20.)] {
        let settings = Settings {
            ui_font_size,
            ..Default::default()
        };
        start(&settings, cx);
        let board = Board::open(&root, name, &content, cx);
        let window = board.record.window;
        let mut drawn = VisualTestContext::from_window(window, cx);
        for _ in 0..5 {
            drawn.simulate_keystrokes("secondary-=");
        }
        let sizes = LABELS.map(|label| drawn.debug_bounds(label).expect(label).size);
        let mut left_out = [0; 3];
        // Out until the cards are flat shapes, and in again.
        for key in ["secondary--", "secondary-="] {
            for _ in 0..16 {
                drawn.simulate_keystrokes(key);
                let Some(first) = drawn.debug_bounds("card-0") else {
                    assert!(LABELS
                        .iter()
                        .all(|label| drawn.debug_bounds(label).is_none()));
                    continue;
                };
                let gap = first.size.width * (40. / 300.);
                let cards = ["card-0", "card-1", "card-2"].map(|card| drawn.debug_bounds(card));
                for (ix, label) in LABELS.into_iter().enumerate() {
                    let needed = [sizes[ix].width, sizes[ix].height][usize::from(ix == 2)];
                    let shown = drawn.debug_bounds(label);
                    left_out[ix] += usize::from(shown.is_none());
                    if (gap - needed).abs() > px(1.) {
                        assert_eq!(shown.is_some(), gap > needed, "{name}, {label}, {gap:?}");
                    }
                    for card in cards.iter().flatten() {
                        let covered = shown.map(|shown| shown.intersect(card).size);
                        assert!(
                            covered.is_none_or(|size| size.width < px(1.) || size.height < px(1.)),
                            "{name}, {label}, {gap:?}"
                        );
                    }
                }
            }
        }
        assert!(left_out.iter().all(|times| *times > 1), "{left_out:?}");
        assert!(LABELS
            .iter()
            .all(|label| drawn.debug_bounds(label).is_some()));

        // The name of a selected line shows whatever room it has.
        drawn.simulate_keystrokes("secondary-0 secondary--");
        while drawn.debug_bounds("edge-label-straight").is_some() {
            drawn.simulate_keystrokes("secondary--");
        }
        let cards = ["card-0", "card-1"].map(|card| drawn.debug_bounds(card).unwrap());
        let middle = point(
            (cards[0].right() + cards[1].left()) / 2.,
            cards[0].center().y,
        );
        drawn.simulate_click(middle, Default::default());
        assert!(
            drawn.debug_bounds("edge-label-straight").is_some(),
            "{name}"
        );
        assert!(drawn.debug_bounds("edge-label-curved").is_none(), "{name}");
        assert_eq!(board.saved(&drawn), content, "{name}");
    }
}

/// Also where no zoom makes room for it between the cards.
#[gpui_kit::test]
fn every_line_has_its_name_when_the_board_is_zoomed_all_the_way_in(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&Settings::default(), cx);
    let card = |id: &str, x: i32, y: i32, height: i32| {
        serde_json::json!({
            "id": id, "type": "text", "text": "Card",
            "x": x, "y": y, "width": 300, "height": height,
        })
    };
    let mut heights = Vec::new();
    for (name, label, to, other) in [
        (
            "Long",
            "is needed before we can start on",
            "1",
            (340, 0, 120),
        ),
        ("Near", "next", "1", (302, 0, 320)),
        ("Itself", "again", "0", (340, 0, 120)),
        // Another app can write more than one line. Here they are one.
        ("Lines", "one\ntwo", "1", (0, 160, 120)),
    ] {
        let content = serde_json::json!({
            "nodes": [card("0", 0, 0, 120), card("1", other.0, other.1, other.2)],
            "edges": [{"id": "line", "fromNode": "0", "toNode": to, "label": label}],
        });
        let board = Board::open(&root, &format!("{name}.canvas"), &content, cx);
        let mut drawn = VisualTestContext::from_window(board.record.window, cx);
        // The space between the cards is in the middle of the pane.
        drawn.simulate_keystrokes("secondary-0");
        for _ in 0..16 {
            drawn.simulate_keystrokes("secondary-=");
        }
        // Out until the cards are flat shapes.
        let mut shown = Vec::new();
        while let Some(card) = drawn.debug_bounds("card-0") {
            let label = drawn.debug_bounds("edge-label-line");
            if let Some(label) = label {
                heights.push(label.size.height);
                let covered = label.intersect(&card).size;
                assert!(
                    shown.is_empty() || covered.width < px(1.) || covered.height < px(1.),
                    "{name}, {card:?}, {label:?}"
                );
            }
            shown.push(label.is_some());
            drawn.simulate_keystrokes("secondary--");
        }
        // It is there, and once it is gone it stays away.
        assert!(shown.len() > 10 && shown[0], "{name}: {shown:?}");
        assert!(shown.is_sorted_by(|a, b| a >= b), "{name}: {shown:?}");
        assert_eq!(shown[1], name == "Lines", "{name}: {shown:?}");
        assert_eq!(board.saved(&drawn), content, "{name}");
    }
    assert!(heights.iter().all(|height| *height == heights[0]));
}

/// Let go at `at`, and move there once more before the next page is drawn.
fn release_and_tremble(open: &Open, at: Point<Pixels>, cx: &mut TestAppContext) {
    cx.update_window(open.record.window, |_, window, cx| {
        let up = MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            click_count: 1,
            ..Default::default()
        };
        window.dispatch_event(PlatformInput::MouseUp(up), cx);
        let moved = MouseMoveEvent {
            position: at,
            ..Default::default()
        };
        window.dispatch_event(PlatformInput::MouseMove(moved), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_card_of_a_link_leaves_with_its_page(cx: &mut TestAppContext) {
    use crate::settings::ViewMode;
    for view_mode in [ViewMode::Live, ViewMode::Preview] {
        let (_folder, root) = vault("[[Other]]\n");
        std::fs::write(root.join("Other.md"), "[[Note]]\n").unwrap();
        if cx.read(|cx| !cx.has_global::<crate::windows::WindowManager>()) {
            start(&Settings::default(), cx);
        }
        let open = Open::new(&root, cx);
        open.update(cx, |ws, window, cx| {
            let pane = ws.layout.focused();
            let mode = match view_mode {
                ViewMode::Live => PaneMode::Live,
                _ => PaneMode::Preview,
            };
            ws.set_pane_view_mode(pane, mode, window, cx)
        });
        // Down the page until the link shows its card.
        let hover = |cx: &mut TestAppContext| {
            let window = open.record.window;
            let width = cx
                .update_window(window, |_, window, _| window.viewport_size().width)
                .unwrap();
            let mut drawn = VisualTestContext::from_window(window, cx);
            for x in (280..f32::from(width) as i32).step_by(12) {
                for y in (60..400).step_by(8) {
                    let at = point(px(x as f32), px(y as f32));
                    drawn.simulate_mouse_move(at, None, Default::default());
                    if open.workspace.read_with(&drawn, |ws, _| ws.peek.is_some()) {
                        return Some(at);
                    }
                }
            }
            None
        };
        let link = hover(cx).expect("a link shows its card");
        let mut drawn = VisualTestContext::from_window(open.record.window, cx);
        drawn.simulate_mouse_down(link, MouseButton::Left, Default::default());
        release_and_tremble(&open, link, cx);
        let (front, card) = open.workspace.read_with(cx, |ws, cx| {
            (ws.active_document_path(cx), ws.peek.is_some())
        });
        assert_eq!(front, Some(root.join("Other.md")), "{view_mode:?}");
        assert!(!card, "{view_mode:?}: the card outlived its link");
        assert!(hover(cx).is_some(), "{view_mode:?}: the next page has none");
    }
}

#[gpui_kit::test]
fn the_tooltip_of_a_property_stays_away_from_its_dialog(cx: &mut TestAppContext) {
    let (_folder, root) = vault("---\nstatus: draft\n---\nText.\n");
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let chip = drawn.debug_bounds("property-tag-0").unwrap().center();
    let shown = |drawn: &mut VisualTestContext| {
        drawn
            .executor()
            .advance_clock(std::time::Duration::from_secs(1));
        drawn.run_until_parked();
        drawn.debug_bounds("property-tip").is_some()
    };
    drawn.simulate_mouse_move(chip, None, Default::default());
    assert!(shown(&mut drawn));
    drawn.simulate_mouse_move(chip + point(px(0.), px(200.)), None, Default::default());
    assert!(!shown(&mut drawn));

    drawn.simulate_mouse_move(chip, None, Default::default());
    drawn.simulate_click(chip, Default::default());
    drawn.run_until_parked();
    assert!(drawn.update(|window, cx| window.has_active_dialog(cx)));
    assert!(!shown(&mut drawn), "the tooltip lies over the dialog");
}

#[gpui_kit::test]
fn a_long_vault_name_leaves_room_for_its_arrow_and_search(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let parent = folder.path().canonicalize().unwrap();
    start(&Settings::default(), cx);
    for (name, cut) in [
        ("Fjord", false),
        ("Coast Journal æøå #1", true),
        ("Notes from every harbour along the coast 2026", true),
    ] {
        let root = parent.join(name);
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("Note.md"), "Text.\n").unwrap();
        let open = Open::new(&root, cx);
        // As narrow as the sidebar goes.
        open.update(cx, |ws, _, cx| {
            ws.settings.sidebar_width = Some(200.);
            ws.layout_epoch += 1;
            cx.notify();
        });
        let mut drawn = VisualTestContext::from_window(open.record.window, cx);
        let button = drawn.debug_bounds("sidebar-vault-switcher").unwrap();
        let words = drawn.debug_bounds("vault-name").unwrap();
        let search = drawn.debug_bounds("sidebar-search").unwrap();
        assert!(
            button.right() <= search.left(),
            "{name}: {button:?} {search:?}"
        );
        // The arrow with its gap and the edge of the button.
        assert!(words.right() + px(17.) <= button.right(), "{name}");
        assert_eq!(button.right() + px(4.) > search.left(), cut, "{name}");
    }
}

#[gpui_kit::test]
fn a_property_goes_into_the_unsaved_note_in_front(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&in_view(crate::settings::ViewMode::Source), cx);
    let open = Open::new(&root, cx);
    let mut notes = Vec::new();
    for text in ["---\ndue: 5\n---\nOne", "---\ndue: 7\n---\nTwo"] {
        open.update(cx, |ws, window, cx| {
            let note = crate::document::InitialDocument::default();
            ws.attach_document(note, false, window, cx);
        });
        let doc = open
            .workspace
            .read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
        open.update(cx, |_, window, cx| {
            let editor = doc.read(cx).editor.clone();
            editor.update(cx, |editor, cx| editor.set_value(text, window, cx));
        });
        notes.push(doc);
    }
    open.update(cx, |ws, window, cx| {
        assert!(ws.write_note_property(PathBuf::new(), "status", "done".into(), window, cx));
    });
    let text = |ix: usize, cx: &mut TestAppContext| {
        notes[ix].read_with(cx, |doc, cx| doc.editor.read(cx).value().to_string())
    };
    assert_eq!(text(0, cx), "---\ndue: 5\n---\nOne");
    assert_eq!(text(1, cx), "---\ndue: 7\nstatus: done\n---\nTwo");
}

#[gpui_kit::test]
fn only_a_note_gets_properties(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    for name in ["Board.canvas", "Plan.base", "data.json"] {
        let path = root.join(name);
        std::fs::write(&path, "{}").unwrap();
        open.update(cx, |ws, window, cx| {
            assert!(!ws.write_note_property(path.clone(), "status", "done".into(), window, cx));
        });
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}", "{name}");
    }
}

#[gpui_kit::test]
fn a_property_typed_in_the_dialog_keeps_its_text(cx: &mut TestAppContext) {
    let note = "---\ntitle: Sprint\nrelated: ['[[A]]', '[[B, last]]']\n---\nText.\n";
    let (_folder, root) = vault(note);
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let path = root.join("Note.md");
    for (key, shown, typed, written) in [
        ("title", "Sprint", "Sprint #3", "title: 'Sprint #3'"),
        ("title", "Sprint #3", "Report: Q3", "title: 'Report: Q3'"),
        ("title", "Report: Q3", "[[Ferry]]", "title: '[[Ferry]]'"),
        ("title", "[[Ferry]]", "&x", "title: '&x'"),
        (
            "related",
            "[[A]], [[B, last]]",
            "[[A]], [[B, last]], [[C]]",
            "related:\n- '[[A]]'\n- '[[B, last]]'\n- '[[C]]'",
        ),
        (
            "related",
            "[[A]], [[B, last]], [[C]]",
            "['Smith, John', B]",
            "related:\n- Smith, John\n- B",
        ),
        (
            "related",
            "[\"Smith, John\", B]",
            "[\"Smith, John\", B, C]",
            "related:\n- Smith, John\n- B\n- C",
        ),
    ] {
        open.update(cx, |ws, window, cx| {
            ws.show_cell_dialog(path.clone(), key.into(), "?".into(), window, cx);
            assert_eq!(ws.cell_input.read(cx).value().as_ref(), shown);
            let before = ws.note_property(&path, key, cx);
            let field = ws.cell_input.clone();
            field.update(cx, |field, cx| {
                field.set_value(typed.to_owned(), window, cx)
            });
            ws.commit_cell_edit(path.clone(), key.into(), shown, before.as_ref(), window, cx)
                .unwrap();
        });
        let text = open.text(cx);
        assert!(text.contains(written), "{text}");
        assert!(text.ends_with("---\nText.\n"), "{text}");
    }
}

#[gpui_kit::test]
fn a_property_keeps_the_way_its_number_is_written(cx: &mut TestAppContext) {
    let note =
        "---\nversion: 1.10 # next\nlist: [1.0, 1e3, a]\ntext: |\n  One\n  Two\n---\nText.\n";
    let (_folder, root) = vault(note);
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let path = root.join("Note.md");
    let commit = |key: &str, shown: &str, typed: &str, cx: &mut TestAppContext| {
        open.update(cx, |ws, window, cx| {
            ws.show_cell_dialog(path.clone(), key.into(), "?".into(), window, cx);
            assert_eq!(ws.cell_input.read(cx).value().as_ref(), shown);
            let before = ws.note_property(&path, key, cx);
            let field = ws.cell_input.clone();
            field.update(cx, |field, cx| {
                field.set_value(typed.to_owned(), window, cx)
            });
            ws.commit_cell_edit(path.clone(), key.into(), shown, before.as_ref(), window, cx)
                .unwrap();
        });
        open.text(cx)
    };
    // Opened and closed, nothing is written.
    assert_eq!(commit("version", "1.10", "1.10", cx), note);
    assert_eq!(commit("list", "1.0, 1e3, a", "1.0, 1e3, a", cx), note);
    let now = note.replace("1.10", "1.20");
    assert_eq!(commit("version", "1.10", "1.20", cx), now);
    let now = now.replace(" [1.0, 1e3, a]", "\n- 2.0\n- 1e3\n- a");
    assert_eq!(commit("list", "1.0, 1e3, a", "2.0, 1e3, a", cx), now);
}

#[test]
fn a_number_becomes_the_text_it_is_written_as() {
    for (before, kind, after) in [
        ("1.10", "text", "x: '1.10'\n"),
        ("1.10", "number", "x: 1.10\n"),
        ("1.10", "list", "x:\n- 1.10\n"),
        ("'1.10'", "number", "x: 1.10\n"),
        ("[1.10, a]", "text", "x: 1.10, a\n"),
    ] {
        let note = format!("---\nx: {before}\n---\n");
        let was = crate::properties::written(&note).remove(0).1;
        let now = super::with_type(was, kind);
        let (range, new) = crate::properties::property_edit(&note, "x", Some(("x", &now))).unwrap();
        let mut note = note.clone();
        note.replace_range(range, &new);
        assert_eq!(note, format!("---\n{after}---\n"), "{before} as {kind}");
    }
}

#[test]
fn another_type_keeps_what_the_property_says() {
    let value = |text: &str| serde_yaml::from_str::<serde_yaml::Value>(text).unwrap();
    for (before, kind, after) in [
        ("['[[A]]', '[[B]]']", "list", "['[[A]]', '[[B]]']"),
        ("['[[A]]', '[[B]]']", "text", "'[[A]], [[B]]'"),
        ("'Sprint #3'", "text", "'Sprint #3'"),
        ("'Sprint #3'", "list", "['Sprint #3']"),
        ("''", "list", "[]"),
        ("'5'", "number", "5"),
        ("5", "text", "'5'"),
        ("'true'", "checkbox", "true"),
    ] {
        let changed = super::coerce_property_value(value(before), kind);
        assert_eq!(changed, value(after), "{before} as {kind}");
    }
}

#[gpui_kit::test]
fn a_template_is_not_put_into_properties_that_cannot_take_it(cx: &mut TestAppContext) {
    let (_folder, root) = vault("");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let template = "---\nstatus: draft\n---\n## Notes\n";
    for (note, expected) in [
        (
            "---\na: 1\n...\nText\n",
            Some("---\na: 1\nstatus: draft\n...\n## Notes\nText\n"),
        ),
        ("---\n{a: 1}\n---\nText\n", None),
        ("---\n<<<<<<< mine\na: 1\n=======\n---\nText\n", None),
    ] {
        open.update(cx, |_, window, cx| {
            open.doc.update(cx, |doc, cx| {
                let editor = doc.editor.clone();
                editor.update(cx, |editor, cx| editor.set_value(note, window, cx));
                let inserted = doc.insert_template(template, None, window, cx);
                assert_eq!(inserted, expected.is_some());
            })
        });
        assert_eq!(open.text(cx), expected.unwrap_or(note));
    }
}

#[gpui_kit::test]
fn a_property_is_not_written_into_a_block_that_cannot_be_read(cx: &mut TestAppContext) {
    let broken = "---\n<<<<<<< mine\ntags: [a]\n=======\ntags: [b]\n>>>>>>> theirs\n---\nText.\n";
    let (_folder, root) = vault(broken);
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    std::fs::write(root.join("Other.md"), broken).unwrap();
    for name in ["Note.md", "Other.md"] {
        let path = root.join(name);
        open.update(cx, |ws, window, cx| {
            ws.status_note = None;
            ws.set_note_property(path.clone(), "status", "done".into(), window, cx)
        });
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        let message = open.workspace.read_with(cx, |ws, _| {
            ws.status_note
                .as_ref()
                .map(|toast| toast.message().to_string())
        });
        assert!(message.unwrap().contains("can't be read"), "{name}");
    }
    assert_eq!(open.text(cx), broken);
}

#[gpui_kit::test]
fn two_workspaces_settle_after_they_paint(cx: &mut TestAppContext) {
    let (_first, first) = vault("First.\n");
    let (_second, second) = vault("Second.\n");
    start(&Settings::default(), cx);
    let first_window = Open::new(&first, cx);
    let changes = Rc::new(Cell::new(0));
    let seen = changes.clone();
    let _subscription = cx.update(|cx| {
        cx.observe(&first_window.doc, move |_, _| {
            seen.set(seen.get() + 1);
            assert!(seen.get() < 50, "the windows repaint each other");
        })
    });

    // Each paint swaps in that window's palette. The other note keeps its own.
    let second_window = Open::new(&second, cx);
    changes.set(0);
    for open in [&second_window, &first_window, &second_window] {
        open.update(cx, |_, window, _| window.refresh());
    }
    assert_eq!(changes.get(), 0);
    first_window.update(cx, |ws, window, cx| {
        ws.on_toggle_theme(&ToggleTheme, window, cx);
    });
    assert!(changes.get() > 0, "a new palette recolours the open note");
    assert_eq!(first_window.text(cx), "First.\n");
    assert_eq!(second_window.text(cx), "Second.\n");
}

#[gpui_kit::test]
fn an_edit_marks_its_note_after_another_window_read_it(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.type_text("Before. ", cx);
    assert!(open.doc.read_with(cx, |doc, _| doc.dirty));
    open.doc.update(cx, |doc, cx| doc.save(cx).unwrap());
    assert!(!open.doc.read_with(cx, |doc, _| doc.dirty));

    let second = open.read_beside(cx);
    close(second, cx);
    open.type_text("After. ", cx);
    assert!(
        open.doc.read_with(cx, |doc, _| doc.dirty),
        "the edit is in the editor, but the note does not know it changed"
    );
}

#[gpui_kit::test]
fn a_note_reports_its_caret_after_another_window_read_it(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let moves = Rc::new(Cell::new(0));
    let seen = moves.clone();
    let _subscription = cx.update(|cx| {
        cx.subscribe(&open.doc, move |_, event, _| {
            if matches!(event, DocumentEvent::Selection) {
                seen.set(seen.get() + 1);
            }
        })
    });

    let second = open.read_beside(cx);
    close(second, cx);
    let doc = open.doc.clone();
    open.update(cx, |_, _, cx| {
        let editor = doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| editor.set_selected_range(4..4, cx));
    });
    assert_eq!(moves.get(), 1);
}

#[gpui_kit::test]
fn a_workspace_hears_its_vault_and_notes_after_another_window_read_them(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let key = root.to_string_lossy().to_string();
    open.update(cx, |ws, _, _| {
        ws.settings.expanded_folders.remove(&key);
        ws.docs[0].preview = true;
    });

    let second = open.read_beside(cx);
    close(second, cx);
    cx.update(|cx| {
        let vault = open.workspace.read(cx).vault.clone();
        vault.update(cx, |_, cx| cx.emit(VaultEvent::TreeExpansion));
    });
    assert!(open
        .workspace
        .read_with(cx, |ws, _| ws.settings.expanded_folders.contains_key(&key)));

    let second = open.read_beside(cx);
    close(second, cx);
    open.doc.update(cx, |doc, cx| {
        doc.dirty = true;
        cx.emit(DocumentEvent::Changed);
    });
    assert!(!open.workspace.read_with(cx, |ws, _| ws.docs[0].preview));
}

#[gpui_kit::test]
fn a_table_cell_is_written_while_another_window_reads_the_note(cx: &mut TestAppContext) {
    let (_folder, root) = vault("| A | B |\n| --- | --- |\n| one | two |\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |_, window, _| window.activate_window());
    open.update(cx, |ws, window, cx| {
        let cell = TableCell {
            path: None,
            start: 1,
            end: 3,
            cols: 2,
            row: 1,
            col: 0,
            live: true,
        };
        ws.begin_table_cell(cell, window, cx);
        let field = ws.table_input.clone();
        field.update(cx, |field, cx| field.set_value("changed", window, cx));
    });

    open.read_beside(cx);
    open.update(cx, |ws, window, cx| {
        ws.focus_handle.focus(window, cx);
        cx.notify();
    });
    let text = open.text(cx);
    assert!(text.contains("changed"), "{text}");
}

#[gpui_kit::test]
fn a_name_in_the_tree_is_kept_while_another_window_reads_the_vault(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |_, window, _| window.activate_window());
    open.update(cx, |ws, window, cx| {
        ws.begin_tree_rename(root.join("Note.md"), window, cx);
        let field = ws.tree_rename_input.clone();
        field.update(cx, |field, cx| field.set_value("Renamed", window, cx));
    });

    let second = open.read_beside(cx);
    close(second, cx);
    let field = open
        .workspace
        .read_with(cx, |ws, _| ws.tree_rename_input.clone());
    open.update(cx, |ws, window, cx| ws.focus_handle.focus(window, cx));
    field.update(cx, |_, cx| cx.emit(InputEvent::Blur));
    assert!(root.join("Renamed.md").is_file());
}

#[gpui_kit::test]
fn the_sidebar_folds_by_the_workspace_and_not_the_window_that_asks(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let second = open.read_beside(cx);
    cx.simulate_window_resize(second, size(px(680.), px(440.)));
    let toggle_from_second = |cx: &mut TestAppContext| {
        cx.update_window(second, |_, window, cx| {
            open.workspace.update(cx, |ws, cx| {
                ws.on_toggle_sidebar(&ToggleSidebar, window, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        open.workspace.read_with(cx, |ws, _| {
            (
                ws.settings.sidebar_collapsed,
                ws.narrow_sidebar_requested,
                ws.sidebar_hidden(),
            )
        })
    };

    // Wide enough for both sides: the choice is saved, then taken back.
    open.update(cx, |ws, _, _| ws.settings.inspector_open = true);
    cx.simulate_window_resize(open.record.window, size(px(1280.), px(800.)));
    assert_eq!(toggle_from_second(cx), (true, false, true));
    assert_eq!(toggle_from_second(cx), (false, false, false));

    // Folded by its own width: shown for now, with nothing saved.
    cx.simulate_window_resize(open.record.window, size(px(810.), px(800.)));
    assert!(open.workspace.read_with(cx, |ws, _| ws.sidebar_hidden()));
    assert_eq!(toggle_from_second(cx), (false, true, false));
}

#[gpui_kit::test]
fn a_command_line_edit_keeps_the_caret_in_its_paragraph(cx: &mut TestAppContext) {
    let text = "# Log\n\nFirst.\n\nSecond.";
    let (_folder, root) = vault(text);
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let doc = open.doc.clone();
    open.update(cx, |_, _, cx| {
        let editor = doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| {
            editor.set_selected_range(text.len()..text.len(), cx)
        });
    });
    let outside = format!("---\nstatus: done\n---\n{text}");
    std::fs::write(root.join("Note.md"), &outside).unwrap();
    open.update(cx, |ws, window, cx| {
        ws.cli_refresh_open_document(&root.join("Note.md"), window, cx)
    });
    open.type_text(" Mine.", cx);
    assert_eq!(open.text(cx), format!("{outside} Mine."));
}

#[gpui_kit::test]
fn a_table_cell_follows_its_row_when_another_program_adds_one(cx: &mut TestAppContext) {
    let (_folder, root) = vault("| A | B |\n| --- | --- |\n|  | two |\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |_, window, _| window.activate_window());
    open.update(cx, |ws, window, cx| {
        let cell = TableCell {
            path: None,
            start: 1,
            end: 3,
            cols: 2,
            row: 1,
            col: 0,
            live: true,
        };
        ws.begin_table_cell(cell, window, cx);
        let field = ws.table_input.clone();
        field.update(cx, |field, cx| field.set_value("mine", window, cx));
    });
    save_outside(
        &open,
        &root,
        "| A | B |\n| --- | --- |\n|  | new |\n|  | two |\n",
        cx,
    );
    open.update(cx, |ws, window, cx| {
        ws.focus_handle.focus(window, cx);
        cx.notify();
    });
    let text = open.text(cx);
    assert!(
        text.lines()
            .any(|row| row.contains("mine") && row.contains("two")),
        "{text}"
    );
}

#[gpui_kit::test]
fn a_table_menu_never_deletes_a_row_it_was_not_opened_on(cx: &mut TestAppContext) {
    let before = "| A |\n| --- |\n| one |\n| two |\n";
    let (_folder, root) = vault(before);
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let now = "| A |\n| --- |\n| new |\n| one |\n| two |\n";
    save_outside(&open, &root, now, cx);
    open.update(cx, |ws, window, cx| {
        let cell = TableCell {
            path: None,
            start: 1,
            end: 4,
            cols: 1,
            row: 1,
            col: 0,
            live: true,
        };
        let change = crate::table_edit::TableChange::DeleteRow(1);
        ws.change_table(&cell, change, before, window, cx);
    });
    assert_eq!(open.text(cx), now);
}

#[gpui_kit::test]
fn the_property_dialog_keeps_what_another_program_wrote(cx: &mut TestAppContext) {
    let (_folder, root) = vault("---\ntags: [a]\n---\nText.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let path = root.join("Note.md");
    let before = open
        .workspace
        .read_with(cx, |ws, cx| ws.note_property(&path, "tags", cx));
    let now = "---\ntags: [a, b]\n---\nText.\n";
    save_outside(&open, &root, now, cx);
    let commit = |text: &str, cx: &mut TestAppContext| {
        open.update(cx, |ws, window, cx| {
            let field = ws.cell_input.clone();
            field.update(cx, |field, cx| field.set_value(text.to_owned(), window, cx));
            ws.commit_cell_edit(
                path.clone(),
                "tags".into(),
                "[a]",
                before.as_ref(),
                window,
                cx,
            )
        })
    };
    assert!(commit("[a]", cx).is_ok());
    assert!(commit("[a, c]", cx).is_err());
    assert_eq!(open.text(cx), now);
}

#[gpui_kit::test]
fn an_outside_change_closes_the_completion_menu(cx: &mut TestAppContext) {
    let (_folder, root) = vault("/h\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let doc = open.doc.clone();
    let menu = doc.read_with(cx, |doc, _| doc.completion_menu.clone());
    open.update(cx, |_, _, cx| {
        let editor = doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| editor.set_selected_range(2..2, cx));
    });
    open.update(cx, |_, _, cx| {
        let item = lsp_types::CompletionItem {
            label: "Heading".into(),
            ..Default::default()
        };
        menu.update(cx, |menu, cx| menu.offer(2, vec![item], cx));
    });
    save_outside(&open, &root, "Go\n", cx);
    assert!(!open.update(cx, |_, _, cx| menu.update(cx, |menu, cx| menu.dismiss(cx))));
}

/// A page of preferences reads the workspace, its vault and its notes. What
/// those listen to must name its window, or the page takes it over.
#[test]
fn workspace_and_note_events_name_their_window() {
    for (file, source) in [
        ("app.rs", include_str!("app.rs")),
        ("document.rs", include_str!("document.rs")),
        ("note_find.rs", include_str!("note_find.rs")),
        ("table_ui.rs", include_str!("table_ui.rs")),
    ] {
        for call in [".subscribe_in(", ".observe_in(", ".defer_in("] {
            assert!(
                !source.contains(call),
                "{call} in {file} follows the window that drew last"
            );
        }
    }
}

/// The workspace as a Linux window holds it, with room for the shadow and
/// the border around it.
struct Framed(Entity<Workspace>);

impl Render for Framed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p(px(21.)).child(self.0.clone())
    }
}

#[gpui_kit::test]
fn the_title_bar_ends_inside_the_frame_of_the_window(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let workspace = open.workspace.clone();
    let width = cx
        .update_window(open.record.window, |_, window, cx| {
            window.replace_root(cx, |window, cx| {
                gpui_kit::base::Root::new(cx.new(|_| Framed(workspace)), window, cx)
            });
            window.viewport_size().width
        })
        .unwrap();
    cx.run_until_parked();
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let tools = drawn.debug_bounds("workspace-tools").unwrap();
    assert!(tools.right() <= width - px(21.), "{tools:?} in {width:?}");
}

#[gpui_kit::test]
fn a_right_click_on_a_tab_does_not_reach_the_title_bar(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    // The strip keeps its measurements from the frame after it was drawn.
    for _ in 0..3 {
        cx.update_window(open.record.window, |_, window, cx| {
            window.simulate_next_frame(cx)
        })
        .unwrap();
        cx.run_until_parked();
    }
    let tabs = open.workspace.read_with(cx, |ws, _| {
        ws.tab_viewports[&ws.layout.focused()].scroll.clone()
    });
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    // Whether the title bar hears of a right click, and the tab opens a menu.
    let mut click = |decorations, on_tab| {
        drawn.simulate_window_decorations_change(open.record.window, decorations);
        drawn.update(|window, _| window.refresh());
        let tab = tabs.bounds_for_item(0).unwrap().center();
        let position = match on_tab {
            true => tab,
            false => point(tabs.bounds().right() + px(80.), tab.y),
        };
        let press = drawn.update(|window, cx| {
            let click = PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Right,
                position,
                click_count: 1,
                ..Default::default()
            });
            window.dispatch_event(click, cx)
        });
        drawn.run_until_parked();
        let menu = drawn.update(|window, _| {
            let contexts = window.context_stack();
            contexts.iter().any(|context| context.contains("PopupMenu"))
        });
        drawn.simulate_keystrokes("escape");
        drawn.run_until_parked();
        (press.propagate, menu)
    };
    assert_eq!(click(Decorations::Server, true), (false, true));
    assert_eq!(click(Decorations::Server, false), (false, true));
    // The title bar on Linux has a menu of its own, for the window.
    let own = Decorations::Client {
        tiling: Default::default(),
    };
    assert_eq!(click(own, true), (false, true));
    // GPUI's test window cannot show that menu.
    if !cfg!(target_os = "linux") {
        assert_eq!(click(own, false), (true, false));
    }
}

/// The Live view of the note in front.
fn live(open: &Open, cx: &mut TestAppContext) -> Entity<crate::live_editor::LiveView> {
    open.workspace.read_with(cx, |ws, _| {
        ws.docs[ws.active.unwrap()]
            .live
            .clone()
            .expect("Live is open")
    })
}

fn in_view(view_mode: crate::settings::ViewMode) -> Settings {
    Settings {
        view_mode,
        ..Default::default()
    }
}

#[gpui_kit::test]
fn a_wide_image_fits_the_column_in_live(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Before.\n\n![[wide.png]]\n");
    image::RgbImage::new(3000, 300)
        .save(root.join("wide.png"))
        .unwrap();
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    // As large as the picture is, then with a width of its own.
    for note in [
        "Before.\n\n![[wide.png]]\n",
        "Before.\n\n![[wide.png|2600]]\n",
        "Before.\n\n![[wide.png|2600x520]]\n",
    ] {
        save_outside(&open, &root, note, cx);
        let mut drawn = VisualTestContext::from_window(open.record.window, cx);
        for width in [1200., 900., 1200.] {
            drawn.simulate_resize(size(px(width), px(800.)));
            // The picture loads first, then the column is measured.
            for _ in 0..3 {
                drawn.update(|window, _| window.refresh());
                drawn.run_until_parked();
            }
            let image = drawn.debug_bounds("local-image").unwrap();
            let column = drawn.debug_bounds("live-column").unwrap();
            assert!(
                image.size.width > px(100.) && image.right() <= column.right(),
                "{note:?}: {image:?} in {column:?}"
            );
        }
    }
}

fn undo(open: &Open, cx: &mut TestAppContext) {
    cx.simulate_keystrokes(open.record.window, "secondary-z");
    frames(open, cx);
}

/// Live passes undo and redo on to the note in the next frame.
fn frames(open: &Open, cx: &mut TestAppContext) {
    for _ in 0..2 {
        cx.update_window(open.record.window, |_, window, cx| {
            window.simulate_next_frame(cx)
        })
        .unwrap();
        cx.run_until_parked();
    }
}

/// Draws until what was read from the disk is on the page.
fn draw(open: &Open, cx: &mut TestAppContext) -> VisualTestContext {
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    for _ in 0..4 {
        drawn.update(|window, _| window.refresh());
        drawn.run_until_parked();
    }
    drawn
}

#[gpui_kit::test]
fn a_picture_that_cannot_be_shown_leaves_a_line_of_text(cx: &mut TestAppContext) {
    use crate::settings::ViewMode;
    let (_folder, root) = vault("Before.\n");
    image::RgbImage::new(300, 200)
        .save(root.join("good.png"))
        .unwrap();
    std::fs::write(root.join("broken.png"), "no picture").unwrap();
    for view_mode in [ViewMode::Live, ViewMode::Preview] {
        start(&in_view(view_mode), cx);
        let open = Open::new(&root, cx);
        for (picture, note) in [
            ("missing.png", true),
            ("//192.0.2.1/share/x.png", true),
            ("file://192.0.2.1/share/y.png", true),
            ("broken.png", true),
            ("good.png", false),
        ] {
            save_outside(&open, &root, &format!("Before.\n\n![]({picture})\n"), cx);
            let mut drawn = draw(&open, cx);
            let line = drawn.debug_bounds("image-note");
            assert_eq!(line.is_some(), note, "{picture} in {view_mode:?}");
            // What was not found, or is on a server, is not looked for again.
            if view_mode == ViewMode::Live {
                let read = drawn.debug_bounds("local-image").is_some();
                let found = matches!(picture, "broken.png" | "good.png");
                assert_eq!(read, found, "{picture}");
            }
            if let Some(line) = line {
                assert!(
                    line.size.width > px(80.) && line.size.height > px(10.),
                    "{picture} in {view_mode:?}: {line:?}"
                );
            }
        }
        close(open.record.window, cx);
    }
}

/// The line about a picture is inside the page, also when its address is long,
/// and a small picture that can't be read is no taller than two lines.
#[gpui_kit::test]
fn the_line_about_a_picture_stays_inside_the_page(cx: &mut TestAppContext) {
    use crate::settings::ViewMode;
    let (_folder, root) = vault("Before.\n");
    std::fs::write(root.join("IMG_20241212_1234567.heic"), "no picture").unwrap();
    let long = "along the whole coast ".repeat(12);
    for view_mode in [ViewMode::Live, ViewMode::Preview] {
        start(&in_view(view_mode), cx);
        let open = Open::new(&root, cx);
        for (picture, lines) in [
            ("![[IMG_20241212_1234567.heic|20]]".to_owned(), 2.),
            (format!("![](<{long}/a.png>)"), 9.),
        ] {
            save_outside(&open, &root, &format!("Before.\n\n{picture}\n"), cx);
            let mut drawn = draw(&open, cx);
            let page = drawn.update(|window, _| window.viewport_size().width);
            let line = drawn.debug_bounds("image-note").unwrap();
            assert!(line.right() <= page, "{picture} in {view_mode:?}: {line:?}");
            assert!(
                line.size.height <= px(lines * 24.),
                "{picture} in {view_mode:?}: {line:?}"
            );
        }
        close(open.record.window, cx);
    }
}

#[gpui_kit::test]
fn a_long_link_in_the_properties_stays_inside_the_page(cx: &mut TestAppContext) {
    let long = "A long name about every boat that ever lay there ".repeat(6);
    let long = long.trim();
    let (_folder, root) = vault(&format!(
        "---\nrelated: ['[[{long}]]', '[[Start here]]']\n---\nText.\n"
    ));
    let settings = Settings {
        properties_visibility: crate::settings::PropertiesVisibility::Expanded,
        ..in_view(crate::settings::ViewMode::Live)
    };
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let mut drawn = draw(&open, cx);
    let page = drawn.update(|window, _| window.viewport_size().width);
    let [first, second] =
        ["property-link-0", "property-link-1"].map(|link| drawn.debug_bounds(link).unwrap());
    assert!(first.right() < page, "{first:?}");
    assert!(first.size.height < px(40.), "{first:?}");
    assert!(second.top() >= first.bottom(), "{first:?} {second:?}");
}

#[gpui_kit::test]
fn a_comma_stands_close_to_the_link_before_it(cx: &mut TestAppContext) {
    let (_folder, root) = vault("---\nrelated: ['[[Mål]]', '[[Start here]]']\n---\nText.\n");
    let settings = Settings {
        properties_visibility: crate::settings::PropertiesVisibility::Expanded,
        ..in_view(crate::settings::ViewMode::Live)
    };
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let mut drawn = draw(&open, cx);
    let first = drawn.debug_bounds("property-link-0").unwrap();
    let comma = drawn.debug_bounds("property-comma").unwrap();
    let second = drawn.debug_bounds("property-link-1").unwrap();
    assert_eq!(first.right(), comma.left());
    assert!(second.left() > comma.right(), "{comma:?} {second:?}");
}

#[gpui_kit::test]
fn a_window_is_named_after_its_vault(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let other = root.join("Mål");
    std::fs::create_dir(&other).unwrap();
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let title = |cx: &mut TestAppContext| {
        VisualTestContext::from_window(open.record.window, cx)
            .window_title()
            .unwrap()
    };
    // The taskbar on Linux and Windows shows only the title.
    let named = |vault: &str| match cfg!(target_os = "macos") {
        true => vault.to_string(),
        false => format!("{vault} – Rísta"),
    };
    assert_eq!(
        title(cx),
        named(&root.file_name().unwrap().to_string_lossy())
    );
    open.update(cx, |ws, window, cx| ws.open_path(other, window, cx));
    assert_eq!(title(cx), named("Mål"));
    cx.dispatch_action(open.record.window, super::CloseFolder);
    assert_eq!(title(cx), "Rísta");
}

/// Tabs from control to control through a note's properties and back to the
/// first one. No ring may move a row, a value or a tag.
#[gpui_kit::test]
fn the_focus_ring_moves_nothing_in_the_properties(cx: &mut TestAppContext) {
    use crate::settings::PropertiesVisibility;
    let (_folder, root) = vault(
        "---\nstatus: draft\ntags: [sea, boat]\nrelated: ['[[Mål]]', '[[Start here]]']\n\
         due: 2026-12-24\n---\nText.\n",
    );
    for (visibility, places) in [
        (
            PropertiesVisibility::Expanded,
            &[
                "properties-header",
                "property-row-0",
                "property-value-0",
                "property-row-1",
                "property-value-1",
                "property-row-2",
                "property-value-2",
                "property-comma",
                "property-link-1",
                "property-row-3",
                "property-value-3",
                "property-add",
            ][..],
        ),
        (
            PropertiesVisibility::Collapsed,
            &[
                "properties-header",
                "property-tag-0",
                "property-tag-1",
                "property-tag-2",
                "property-tag-3",
                "property-tag-4",
            ],
        ),
    ] {
        let settings = Settings {
            properties_visibility: visibility,
            ..in_view(crate::settings::ViewMode::Live)
        };
        start(&settings, cx);
        let open = Open::new(&root, cx);
        let mut drawn = draw(&open, cx);
        // From the top of the properties: what stands over them has rings of
        // its own.
        let mut look = |cx: &mut TestAppContext| {
            cx.run_until_parked();
            let top = drawn.debug_bounds("properties-header").unwrap().origin;
            places
                .iter()
                .map(|place| (*place, drawn.debug_bounds(place).unwrap() - top))
                .collect::<Vec<_>>()
        };
        let still = look(cx);
        let window = open.record.window;
        let mut seen = Vec::new();
        for _ in 0..60 {
            cx.simulate_keystrokes(window, "tab");
            let focus = open.update(cx, |_, window, cx| window.focused(cx));
            let now = look(cx);
            // A link on a line of its own gets its ring around it.
            for ((place, was), (_, is)) in still.iter().zip(&now) {
                let around = place.starts_with("property-link") && is.center() == was.center();
                assert!(
                    is == was || around,
                    "{visibility:?} {place}: {was:?} {is:?}"
                );
            }
            if seen.contains(&focus) {
                break;
            }
            seen.push(focus);
        }
        assert!(seen.len() > places.len(), "{visibility:?}: {}", seen.len());
    }
}

/// Over the cards of a folder page and over its list of files, in the smallest
/// window with the largest text.
#[gpui_kit::test]
fn a_folder_is_searched_in_a_field_as_high_as_the_others(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    for folder_file_list in [false, true] {
        let settings = Settings {
            folder_file_list,
            ui_font_size: 16.,
            ..Default::default()
        };
        start(&settings, cx);
        let open = Open::new(&root, cx);
        cx.simulate_window_resize(open.record.window, size(px(680.), px(440.)));
        open.update(cx, |ws, window, cx| {
            ws.open_folder_page(root.clone(), window, cx);
            ws.folder_search
                .update(cx, |search, cx| search.focus(window, cx));
        });
        let ring = cx.read(|cx| cx.theme().ring);
        let field = open.update(cx, |_, window, _| {
            let scale = window.scale_factor();
            let rings = window.painted_quads().into_iter();
            let mut rings = rings.filter(|quad| quad.border_color == ring);
            rings
                .next()
                .unwrap()
                .bounds
                .map(|side| px(side.as_f32() / scale))
        });
        assert_eq!(field.size.height, px(32.));
        assert!(
            field.size.width >= px(180.) && field.right() <= px(680.),
            "{field:?}"
        );
        close(open.record.window, cx);
    }
}

#[gpui_kit::test]
fn a_property_is_taken_away_beside_the_middle_of_its_field(cx: &mut TestAppContext) {
    let (_folder, root) = vault("---\nstatus: draft\ndone: true\n---\nText.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |ws, window, cx| {
        let schema = ws.vault.read(cx).property_schema.clone();
        let language = ws.settings.language;
        crate::properties::open_properties(open.doc.clone(), schema, language, window, cx)
    });
    let mut drawn = draw(&open, cx);
    for (field, button) in [
        ("prop-key-0", "prop-delete-0"),
        ("prop-key-1", "prop-delete-1"),
        ("prop-key-1", "prop-bool-1"),
    ] {
        let [field, beside] = [field, button].map(|place| drawn.debug_bounds(place).unwrap());
        let off = field.center().y - beside.center().y;
        assert!(off.abs() < px(1.), "{button}: {off}");
    }
    // Yes or no is as wide as the fields over and under it.
    let [name, value, remove] = ["prop-key-1", "prop-bool-1", "prop-delete-1"]
        .map(|place| drawn.debug_bounds(place).unwrap());
    assert_eq!(value.left() - name.right(), remove.left() - value.right());
}

#[gpui_kit::test]
fn return_applies_what_was_typed_in_the_properties(cx: &mut TestAppContext) {
    let note = "---\nstatus: draft\ndone: true\n---\nText.\n";
    // In the name, and in the value beside it.
    for (right, written) in [(px(0.), "status!: draft"), (px(200.), "status: draft!")] {
        let (_folder, root) = vault(note);
        start(&Settings::default(), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        open.update(cx, |ws, window, cx| {
            window.activate_window();
            let schema = ws.vault.read(cx).property_schema.clone();
            let language = ws.settings.language;
            crate::properties::open_properties(open.doc.clone(), schema, language, window, cx)
        });
        let mut drawn = draw(&open, cx);
        let name = drawn.debug_bounds("prop-key-0").unwrap().center();
        drawn.simulate_click(name + point(right, px(0.)), Default::default());
        cx.simulate_keystrokes(window, "end");
        cx.simulate_input(window, "!");
        cx.simulate_keystrokes(window, "enter");
        assert!(!open.update(cx, |_, window, cx| window.has_active_dialog(cx)));
        assert_eq!(open.text(cx), note.replace("status: draft", written));
    }
}

/// On a button Return does what Space does there, and that saves only on
/// **Apply**. The keyboard goes through the whole window with Tab.
#[gpui_kit::test]
fn return_on_a_button_of_the_properties_does_what_the_button_says(cx: &mut TestAppContext) {
    let note = "---\nstatus: draft\ndone: true\n---\nText.\n";
    let applied = note.replace("status: draft", "status: draft!");
    let mut closed_with = Vec::new();
    for stops in 0..9 {
        let [space, enter] = ["space", "enter"].map(|key| {
            let (_folder, root) = vault(note);
            start(&Settings::default(), cx);
            let open = Open::new(&root, cx);
            let window = open.record.window;
            open.update(cx, |ws, window, cx| {
                window.activate_window();
                let schema = ws.vault.read(cx).property_schema.clone();
                let language = ws.settings.language;
                crate::properties::open_properties(open.doc.clone(), schema, language, window, cx)
            });
            let mut drawn = draw(&open, cx);
            let name = drawn.debug_bounds("prop-key-0").unwrap().center();
            drawn.simulate_click(name + point(px(200.), px(0.)), Default::default());
            cx.simulate_keystrokes(window, "end");
            cx.simulate_input(window, "!");
            cx.simulate_keystrokes(window, &"tab ".repeat(stops));
            let in_a_field = open.update(cx, |_, window, cx| window.has_focused_input(cx));
            // A button is pressed when its key is let go.
            let keystroke = Keystroke::parse(key).unwrap();
            drawn.simulate_event(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            });
            drawn.simulate_event(gpui_kit::KeyUpEvent { keystroke });
            let mut drawn = draw(&open, cx);
            let rows = ["prop-key-0", "prop-key-1", "prop-key-2"]
                .map(|row| drawn.debug_bounds(row).is_some());
            let is_open = open.update(cx, |_, window, cx| window.has_active_dialog(cx));
            (in_a_field, is_open, rows, open.text(cx))
        });
        if enter.0 {
            assert_eq!((enter.1, &enter.3), (false, &applied), "{stops}");
            continue;
        }
        assert_eq!(space, enter, "{stops}");
        if !enter.1 {
            closed_with.push(enter.3);
        }
    }
    closed_with.sort();
    closed_with.dedup();
    assert_eq!(closed_with, [note.to_owned(), applied], "Close and Apply");
}

/// What **Apply** can't do, Return can't either. The window stays open with
/// what was typed, and says why.
#[gpui_kit::test]
fn return_keeps_the_properties_open_when_they_cannot_be_applied(cx: &mut TestAppContext) {
    let (_folder, root) = vault(BOAT);
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    open.update(cx, |ws, window, cx| {
        window.activate_window();
        let schema = ws.vault.read(cx).property_schema.clone();
        let language = ws.settings.language;
        crate::properties::open_properties(open.doc.clone(), schema, language, window, cx)
    });
    let mut drawn = draw(&open, cx);
    let name = drawn.debug_bounds("prop-key-0").unwrap().center();
    drawn.simulate_click(name + point(px(200.), px(0.)), Default::default());
    cx.simulate_input(window, "mine");
    let theirs = BOAT.replace("draft", "done");
    save_outside(&open, &root, &theirs, cx);
    cx.simulate_keystrokes(window, "enter");
    assert!(draw(&open, cx).debug_bounds("properties-problem").is_some());
    assert_eq!(open.text(cx), theirs);
}

#[gpui_kit::test]
fn the_active_paragraph_takes_a_new_theme(cx: &mut TestAppContext) {
    let (_folder, root) = vault("See [Quay](quay.md).\n");
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let live = live(&open, cx);
    open.update(cx, |_, window, cx| {
        live.update(cx, |live, cx| live.focus_block_for_line(1, window, cx))
    });
    let repaints = Rc::new(Cell::new(0));
    let seen = repaints.clone();
    let block = live.read_with(cx, |live, _| live.block_editor().clone());
    let _subscription = cx.update(|cx| cx.observe(&block, move |_, _| seen.set(seen.get() + 1)));
    open.update(cx, |ws, window, cx| {
        ws.on_toggle_theme(&ToggleTheme, window, cx)
    });
    assert!(repaints.get() > 0, "the paragraph keeps the old colours");
}

/// The question a `rista:` link raises for `text`.
fn ask_to_append(open: &Open, note: &Path, text: &str, cx: &mut TestAppContext) {
    let request = crate::cli::CliRequest {
        command: crate::cli::Command::Append {
            vault: note.parent().unwrap().to_owned(),
            note: note.file_name().unwrap().into(),
            text: Some(text.to_owned()),
        },
        origin: crate::cli::RequestOrigin::Url,
    };
    open.update(cx, |ws, window, cx| {
        let now = chrono::Local::now().naive_local();
        let settings = ws.settings.clone();
        ws.confirm_cli_write(request, settings, now, note.to_owned(), window, cx)
    });
}

#[gpui_kit::test]
fn a_link_shows_the_text_it_wants_to_add(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    std::fs::write(root.join("Other.md"), "Two.\n").unwrap();
    let long = "# A *line* from outside\n".repeat(400);
    ask_to_append(&open, &root.join("Other.md"), &long, cx);
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let text = drawn
        .debug_bounds("outside-text")
        .expect("the text is shown");
    let confirm = drawn.debug_bounds("confirm-cli-write").unwrap();
    assert!(text.size.height <= px(200.), "{text:?}");
    assert!(text.bottom() <= confirm.top());
    let cancel = drawn.debug_bounds("cancel-cli-write").unwrap();
    assert!(cancel.size.width < px(120.), "{cancel:?}");

    // The button is still there after the time a slow machine takes.
    std::thread::sleep(std::time::Duration::from_millis(60));
    drawn.simulate_click(confirm.center(), Default::default());
    drawn.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(root.join("Other.md")).unwrap(),
        format!("Two.\n{long}")
    );
    let message = open.workspace.read_with(cx, |ws, _| {
        ws.status_note
            .as_ref()
            .map(|toast| toast.message().to_string())
    });
    assert_eq!(message.as_deref(), Some("Saved Other.md"));
}

#[gpui_kit::test]
fn a_question_or_a_list_from_a_link_comes_in_front(cx: &mut TestAppContext) {
    use crate::cli::{CliRequest, Command, RequestOrigin};
    use crate::windows::{confirm_cli_write, show_cli_results};
    let (_folder, root) = vault("One line.\n");
    let (_elsewhere, other) = vault("Two.\n");
    start(&Settings::default(), cx);
    let asked = Open::new(&root, cx).record.window;
    let front = Open::new(&other, cx).record.window;
    for question in [true, false] {
        cx.update_window(front, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
        let request = CliRequest {
            command: Command::Append {
                vault: root.clone(),
                note: "Note.md".into(),
                text: Some("More".into()),
            },
            origin: RequestOrigin::Url,
        };
        let root = root.clone();
        in_turn(cx, async move |cx| match question {
            true => confirm_cli_write(request, cx).await,
            false => show_cli_results(Some(&root), "Open tasks".into(), Vec::new(), cx).await,
        })
        .unwrap();
        cx.run_until_parked();
        let seen = cx.update_window(asked, |_, window, cx| {
            window.is_window_active() && window.has_active_dialog(cx)
        });
        assert!(seen.unwrap(), "question: {question}");
    }
}

#[gpui_kit::test]
fn saving_paused_leaves_when_the_conflict_is_solved(cx: &mut TestAppContext) {
    use crate::external_file::Choice;
    for choice in [Choice::Both("local"), Choice::Disk, Choice::Local] {
        let (_folder, root) = vault("One line.\n");
        if cx.read(|cx| !cx.has_global::<crate::windows::WindowManager>()) {
            start(&Settings::default(), cx);
        }
        let open = Open::new(&root, cx);
        open.type_text("Mine. ", cx);
        std::fs::write(root.join("Note.md"), "Theirs.\n").unwrap();
        open.update(cx, |ws, window, cx| {
            ws.on_save(&super::SaveFile, window, cx)
        });
        let cards = |cx: &mut TestAppContext| {
            open.workspace.read_with(cx, |ws, _| {
                (ws.status_note.is_some(), !ws.status_held.is_empty())
            })
        };
        assert_eq!(cards(cx), (true, false), "{choice:?}");
        open.update(cx, |ws, _, cx| ws.note_status("Copied", cx));
        assert_eq!(cards(cx), (true, true), "{choice:?}");
        let mine = open.text(cx);
        open.update(cx, |_, window, cx| {
            open.doc.update(cx, |doc, cx| {
                let path = doc.path.clone();
                doc.resolve_comparison(&path, &mine, "Theirs.\n", choice, window, cx)
                    .unwrap()
            })
        });
        assert_eq!(cards(cx), (false, false), "{choice:?}");
    }
}

#[gpui_kit::test]
fn what_is_not_saved_is_named_until_it_can_be(cx: &mut TestAppContext) {
    use crate::{external_file::Choice, settings::Language};
    type Act = fn(&Open, &Path, &mut TestAppContext);
    let acts: [(Act, &str, &str); 4] = [
        (
            |_, _, cx| cx.update(crate::windows::quit),
            "Could not save before quitting.",
            "Kunne ikke lagre før avslutning.",
        ),
        (
            |open, _, cx| assert!(!closes(open, cx)),
            "Could not save before closing. Your changes are still open.",
            "Kunne ikke lagre før lukking. Endringene dine er fortsatt åpne.",
        ),
        (
            |open, other, cx| {
                open.update(cx, |ws, window, cx| {
                    assert!(!ws.open_vault_at(other.to_path_buf(), window, cx))
                })
            },
            "Save your changes before switching vaults.",
            "Lagre endringene før du bytter hvelv.",
        ),
        (
            |open, _, cx| cx.dispatch_action(open.record.window, super::CloseFolder),
            "Could not close the folder.",
            "Kunne ikke lukke mappen.",
        ),
    ];
    let (_other, other) = vault("Other.\n");
    for (act, en, no) in acts {
        for (language, said) in [
            (Language::English, format!("{en} Not saved: Trips/Note.md.")),
            (
                Language::Norwegian,
                format!("{no} Ikke lagret: Trips/Note.md."),
            ),
        ] {
            let (_folder, root) = vault("One line.\n");
            let note = root.join("Trips/Note.md");
            std::fs::create_dir(root.join("Trips")).unwrap();
            std::fs::rename(root.join("Note.md"), &note).unwrap();
            let settings = Settings {
                language,
                ..Default::default()
            };
            start(&settings, cx);
            let open = Open::with(&root, "Trips/Note.md", cx);
            open.type_text("Mine. ", cx);
            std::fs::write(&note, "Theirs.\n").unwrap();
            act(&open, &other, cx);
            assert_eq!(message(&open, cx).as_ref(), Some(&said));

            let mine = open.text(cx);
            open.update(cx, |_, window, cx| {
                open.doc.update(cx, |doc, cx| {
                    doc.resolve_comparison(&note, &mine, "Theirs.\n", Choice::Local, window, cx)
                        .unwrap()
                })
            });
            assert_eq!(message(&open, cx), None, "{said}");
            close(open.record.window, cx);
        }
    }
}

#[gpui_kit::test]
fn notes_that_are_not_saved_are_named_and_the_rest_counted(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    // One without a file is not saved until it has one.
    open.update(cx, |ws, window, cx| {
        ws.attach_document(Default::default(), false, window, cx);
        let new = ws.active_doc().unwrap().clone();
        new.update(cx, |doc, cx| doc.append_line("New.", window, cx));
    });
    let said = "Could not save before closing. Your changes are still open. Not saved: Untitled";
    assert!(!closes(&open, cx));
    let alone = message(&open, cx);
    assert_eq!(alone, Some(format!("{said}.")));
    // Nothing is left to save in one that was emptied.
    for (text, says) in [("", None), ("More.", None), ("Even more.", alone)] {
        open.update(cx, |ws, window, cx| {
            let new = ws.active_doc().unwrap().clone();
            new.update(cx, |doc, cx| doc.restore_text(text.into(), window, cx));
        });
        assert_eq!(message(&open, cx), says, "{text}");
        if text == "More." {
            assert!(!closes(&open, cx));
        }
    }

    for name in ["A.md", "B.md", "C.md", "D.md"] {
        let path = root.join(name);
        std::fs::write(&path, "Text.\n").unwrap();
        open.update(cx, |ws, window, cx| {
            ws.open_document_new_tab(path.clone(), window, cx);
            let note = ws.active_doc().unwrap().clone();
            note.update(cx, |doc, cx| doc.append_line("Mine.", window, cx));
        });
        std::fs::write(&path, "Theirs.\n").unwrap();
    }
    assert!(!closes(&open, cx));
    let said = format!("{said}, A.md, B.md and 2 more.");
    assert_eq!(message(&open, cx), Some(said));
}

/// One card for what is not saved in a note, however often it is told.
#[gpui_kit::test]
fn a_refusal_takes_the_place_of_the_one_before(cx: &mut TestAppContext) {
    use crate::external_file::Choice;
    let (_folder, root) = vault("One line.\n");
    let (_other, other) = vault("Other.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    // What the card says, and how many more wait under it.
    let cards = |cx: &mut TestAppContext| {
        let held = open.workspace.read_with(cx, |ws, _| ws.status_held.len());
        (message(&open, cx).unwrap_or_default(), held)
    };
    let one = |said: &str| (said.to_owned(), 0);
    let conflict = |doc: &Entity<Document>, cx: &mut TestAppContext| {
        let path = doc.read_with(cx, |doc, _| doc.path.clone());
        std::fs::write(&path, "Theirs.\n").unwrap();
        open.update(cx, |_, window, cx| {
            doc.update(cx, |doc, cx| doc.append_line("Mine.", window, cx))
        });
    };
    let solve = |doc: &Entity<Document>, cx: &mut TestAppContext| {
        open.update(cx, |_, window, cx| {
            doc.update(cx, |doc, cx| {
                let (path, mine) = (doc.path.clone(), doc.editor.read(cx).value());
                doc.resolve_comparison(&path, &mine, "Theirs.\n", Choice::Local, window, cx)
                    .unwrap()
            })
        })
    };
    let paused = "Saving paused. Check the file or save a copy.";
    conflict(&open.doc, cx);
    for _ in 0..2 {
        cx.dispatch_action(window, super::SaveFile);
        assert_eq!(cards(cx), one(paused));
        cx.update(crate::windows::quit);
        let said = "Could not save before quitting. Not saved: Note.md.";
        assert_eq!(cards(cx), one(said));
        open.update(cx, |ws, window, cx| {
            assert!(!ws.open_vault_at(other.clone(), window, cx))
        });
        let said = "Save your changes before switching vaults. Not saved: Note.md.";
        assert_eq!(cards(cx), one(said));
    }

    // Two notes, and the message is over when both of them can be saved.
    std::fs::write(root.join("Two.md"), "Two.\n").unwrap();
    let two = open.update(cx, |ws, window, cx| {
        ws.open_document_new_tab(root.join("Two.md"), window, cx);
        ws.active_doc().unwrap().clone()
    });
    conflict(&two, cx);
    let said = "Could not close the folder. Not saved: Note.md, Two.md.";
    for _ in 0..2 {
        cx.dispatch_action(window, super::CloseFolder);
        assert_eq!(cards(cx), one(said));
    }
    solve(&open.doc, cx);
    assert_eq!(cards(cx), one(said));
    solve(&two, cx);
    assert_eq!(cards(cx), one(""));
    cx.dispatch_action(window, super::CloseFolder);
    let (tabs, vault) = open
        .workspace
        .read_with(cx, |ws, cx| (ws.docs.len(), ws.vault.read(cx).root.clone()));
    assert_eq!((tabs, vault), (0, None));
    assert_eq!(cards(cx), one(""));
}

/// Rísta looks at the open notes when another file changes, also after its own
/// save. This one is as it was on the disk then, and still can't be written.
#[gpui_kit::test]
fn a_refusal_stays_until_the_note_is_saved(cx: &mut TestAppContext) {
    start(&Settings::default(), cx);
    let (_folder, root) = vault("One line.\n");
    let (note, other) = (root.join("Note.md"), root.join("Other.md"));
    std::fs::write(&other, "Other.\n").unwrap();
    let writable = std::fs::metadata(&note).unwrap().permissions();
    let mut locked = writable.clone();
    locked.set_readonly(true);
    let open = Open::new(&root, cx);
    let said = "Could not save before closing. Your changes are still open. Not saved: Note.md.";
    let refuse = |cx: &mut TestAppContext| {
        open.type_text("Mine. ", cx);
        std::fs::set_permissions(&note, locked.clone()).unwrap();
        assert!(!closes(&open, cx));
        for _ in 0..2 {
            assert_eq!(message(&open, cx).as_deref(), Some(said));
            let changed = Some(vec![other.clone()]);
            open.update(cx, |ws, _, cx| {
                ws.vault
                    .update(cx, |_, cx| cx.emit(VaultEvent::Files { changed }))
            });
            assert!(!open.doc.read_with(cx, |doc, _| doc.conflict));
        }
        std::fs::set_permissions(&note, writable.clone()).unwrap();
    };
    refuse(cx);
    cx.dispatch_action(open.record.window, super::SaveFile);
    assert_eq!(message(&open, cx), None);
    assert_eq!(std::fs::read_to_string(&note).unwrap(), open.text(cx));

    // A layout without the note saves it and closes its tab.
    refuse(cx);
    open.update(cx, |ws, window, cx| {
        let mut layout = WindowSession::from_settings(0, ws.settings());
        layout.editor_session = None;
        layout.open_tabs = vec![other.to_string_lossy().into()];
        let manager = cx.global_mut::<crate::windows::WindowManager>();
        let layouts = &mut manager.settings.workspace_layouts;
        layouts.insert("Other".into(), layout);
        ws.load_workspace("Other", window, cx)
    });
    assert_eq!(std::fs::read_to_string(&note).unwrap(), open.text(cx));
    let loaded = message(&open, cx);
    assert_eq!(loaded.as_deref(), Some("Workspace layout loaded"));
    open.update(cx, |ws, _, _| ws.put_note_away());
    assert_eq!(message(&open, cx), None);
}

/// Its own change is undone, and the file is another by then. Nothing is lost,
/// but it is that note the window stays open for.
#[gpui_kit::test]
fn a_note_that_was_undone_is_named_until_it_is_closed(cx: &mut TestAppContext) {
    start(&Settings::default(), cx);
    for (closed, gone) in [("tab", false), ("tab", true), ("folder", false)] {
        let (_folder, root) = vault("One line.\n");
        let open = Open::new(&root, cx);
        let window = open.record.window;
        open.type_text("Mine. ", cx);
        match gone {
            true => std::fs::remove_file(root.join("Note.md")).unwrap(),
            false => std::fs::write(root.join("Note.md"), "Theirs.\n").unwrap(),
        }
        open.update(cx, |_, window, cx| {
            open.doc.update(cx, |doc, cx| {
                doc.restore_text("One line.\n".into(), window, cx)
            })
        });
        assert!(!closes(&open, cx));
        let said = "Could not save before closing. Your changes are still open. \
                    Not saved: Note.md.";
        assert_eq!(message(&open, cx).as_deref(), Some(said), "{closed} {gone}");
        match closed {
            "tab" => cx.simulate_keystrokes(window, "secondary-w"),
            _ => cx.dispatch_action(window, super::CloseFolder),
        }
        let tabs = open.workspace.read_with(cx, |ws, _| ws.docs.len());
        assert_eq!((tabs, message(&open, cx)), (0, None), "{closed} {gone}");
        close(window, cx);
    }
}

#[gpui_kit::test]
fn a_link_says_what_it_saved_in_the_open_note(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    ask_to_append(&open, &root.join("Note.md"), "More.", cx);
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let confirm = drawn.debug_bounds("confirm-cli-write").unwrap();
    drawn.simulate_click(confirm.center(), Default::default());
    drawn.run_until_parked();
    assert_eq!(open.text(cx), "One line.\nMore.");
    let message = open.workspace.read_with(cx, |ws, _| {
        ws.status_note
            .as_ref()
            .map(|toast| toast.message().to_string())
    });
    assert_eq!(message.as_deref(), Some("Saved Note.md"));
}

/// Give the running app what is typed after `rista`. Its window is not drawn in
/// between, as when it is minimised.
fn rista(
    command: &str,
    root: &Path,
    args: &[&str],
    cx: &mut TestAppContext,
) -> Result<(), crate::cli::CliError> {
    let mut typed = vec![command.into(), root.as_os_str().to_owned()];
    typed.extend(args.iter().map(std::ffi::OsString::from));
    let crate::cli::Startup::Headless(request) = crate::cli::parse_argv(typed).unwrap() else {
        panic!("{command} opens a window");
    };
    cx.update(|cx| crate::windows::execute_cli_write(request, cx))
        .map(|_| ())
}

#[gpui_kit::test]
fn a_command_line_append_reads_what_another_program_wrote_first(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    let note = root.join("Note.md");
    let saved = || std::fs::read_to_string(&note).unwrap();
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    std::fs::write(&note, "Theirs.\n").unwrap();
    rista("append", &root, &["Note.md", "Mine.\n"], cx).unwrap();
    assert_eq!(saved(), "Theirs.\nMine.\n");
    assert_eq!(open.text(cx), saved());

    // Also when the file has the same size and time as before.
    let before = std::fs::metadata(&note).unwrap();
    let same = saved().replace("Theirs", "Others");
    std::fs::write(&note, &same).unwrap();
    let file = std::fs::File::options().write(true).open(&note).unwrap();
    file.set_modified(before.modified().unwrap()).unwrap();
    let after = std::fs::metadata(&note).unwrap();
    assert_eq!(
        (after.len(), after.modified().unwrap()),
        (before.len(), before.modified().unwrap())
    );
    rista("append", &root, &["Note.md", "Yes.\n"], cx).unwrap();
    assert_eq!(saved(), same + "Yes.\n");

    // A link does the same.
    std::fs::write(&note, "Theirs again.\n").unwrap();
    ask_to_append(&open, &note, "More.\n", cx);
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let confirm = drawn.debug_bounds("confirm-cli-write").unwrap();
    drawn.simulate_click(confirm.center(), Default::default());
    drawn.run_until_parked();
    assert_eq!(saved(), "Theirs again.\nMore.\n");

    // So does a command that changes the file itself.
    std::fs::write(&note, "- [ ] Water the roses\n").unwrap();
    let tasks = crate::cli::Command::Tasks {
        vault: root.clone(),
        filter: String::new(),
    };
    let listed = crate::cli::run_read_only(&tasks, false).unwrap();
    let revision = listed[0].rsplit_once('[').unwrap().1.trim_end_matches(']');
    let done = ["Note.md", "1", "complete", "--expect", revision];
    rista("task", &root, &done, cx).unwrap();
    assert!(saved().starts_with("- [x] Water the roses"), "{}", saved());
    assert_eq!(open.text(cx), saved());
}

#[gpui_kit::test]
fn a_command_line_append_says_why_it_cannot(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    let note = root.join("Note.md");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.type_text("Mine. ", cx);
    let mine = open.text(cx);
    let mut refused = |reason: &str| {
        let error = rista("append", &root, &["Note.md", "More.\n"], cx).unwrap_err();
        assert!(error.english.contains(reason), "{}", error.english);
    };
    refused("unsaved");
    std::fs::write(&note, "Theirs.\n").unwrap();
    refused("changed on disk");
    refused("changed on disk");
    // Neither text is lost, and the note asks which one to keep.
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "Theirs.\n");
    assert_eq!(open.text(cx), mine);
    open.doc.read_with(cx, |doc, _| {
        assert_eq!(doc.file_state, Some(crate::external_file::State::Conflict))
    });
}

/// The draft that is left when the app is stopped while it saves `text`.
fn cut_off_save(note: &Path, text: &str) {
    let mut staged = None;
    let profile = crate::settings::config_dir();
    crate::external_file::publish(&profile, note, text, || {
        staged = crate::external_file::drafts(note).into_iter().next();
        Ok(())
    })
    .unwrap();
    std::fs::write(staged.expect("a draft is staged").1, text).unwrap();
}

#[gpui_kit::test]
fn a_draft_from_a_save_that_was_cut_off_is_offered_once(cx: &mut TestAppContext) {
    use crate::settings::Language;
    for (language, said) in [
        (Language::English, "A newer draft of Note.md was kept."),
        (
            Language::Norwegian,
            "Et nyere utkast av Note.md er tatt vare på.",
        ),
    ] {
        let (_folder, root) = vault("Old.\n");
        let settings = Settings {
            language,
            ..Default::default()
        };
        start(&settings, cx);
        cut_off_save(&root.join("Note.md"), "Newer.\n");
        let open = Open::new(&root, cx);
        assert_eq!(open.text(cx), "Old.\n");
        assert_eq!(message(&open, cx).as_deref(), Some(said));
        // It waits while the person writes, and leads to the draft.
        open.type_text("More. ", cx);
        assert_eq!(message(&open, cx).as_deref(), Some(said));
        let mut drawn = VisualTestContext::from_window(open.record.window, cx);
        let action = drawn.debug_bounds("status-action").unwrap();
        drawn.simulate_click(action.center(), Default::default());
        drawn.run_until_parked();
        let dialog = open.update(cx, |_, window, cx| window.has_active_dialog(cx));
        assert!(dialog, "{said}");
        assert_eq!(message(&open, cx), None);
        close(open.record.window, cx);

        let again = Open::new(&root, cx);
        assert_eq!(message(&again, cx), None);
        close(again.record.window, cx);
    }
}

/// At the start one saved note is missing, and another file will not open.
#[gpui_kit::test]
fn a_problem_does_not_take_the_offer_of_a_draft_away(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Old.\n");
    let path = |name: &str| root.join(name).to_string_lossy().into_owned();
    std::fs::write(root.join("Second.md"), "Text.\n").unwrap();
    let mut settings = Settings::default();
    let mut session = WindowSession::from_settings(3, &settings);
    session.last_vault = Some(root.clone());
    session.open_tabs = vec![path("Note.md"), path("Third.md"), path("Second.md")];
    session.active_tab = Some(path("Second.md"));
    settings.active_window_id = Some(3);
    settings.window_sessions = vec![session];
    start(&settings, cx);
    cut_off_save(&root.join("Note.md"), "Newer.\n");
    let second = vec![root.join("Second.md")];
    let open = async |cx: &mut AsyncApp| crate::windows::open_paths_checked(second, cx).await;
    in_turn(cx, open).unwrap();
    cx.run_until_parked();
    let open = Open::of(
        cx.read(|cx| {
            let manager = cx.global::<crate::windows::WindowManager>();
            manager.records[0].clone()
        }),
        cx,
    );
    let said = |cx: &mut TestAppContext| message(&open, cx).unwrap_or_default();
    assert!(said(cx).contains("its file is missing"), "{}", said(cx));
    open.update(cx, |ws, _, _| ws.put_note_away());
    let offer = "A newer draft of Note.md was kept.";
    assert_eq!(said(cx), offer);
    open.update(cx, |ws, _, cx| ws.note_problem("Could not open", cx));
    assert_eq!(said(cx), "Could not open");
    open.update(cx, |ws, _, _| ws.put_note_away());
    assert_eq!(said(cx), offer);
    open.update(cx, |ws, _, _| ws.put_note_away());
    assert_eq!(message(&open, cx), None);
}

#[gpui_kit::test]
fn opening_page_history_answers_the_offer_of_a_draft(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Old.\n");
    start(&Settings::default(), cx);
    cut_off_save(&root.join("Note.md"), "Newer.\n");
    let open = Open::new(&root, cx);
    assert!(message(&open, cx).is_some());
    open.update(cx, |ws, window, cx| ws.show_history(window, cx));
    assert_eq!(message(&open, cx), None);
}

/// What a window says in its card.
fn message(open: &Open, cx: &mut TestAppContext) -> Option<String> {
    open.workspace.read_with(cx, |ws, _| {
        let card = ws.status_note.as_ref();
        card.map(|toast| toast.message().to_string())
    })
}

fn closes(open: &Open, cx: &mut TestAppContext) -> bool {
    VisualTestContext::from_window(open.record.window, cx).simulate_close()
}

const TABLE: &str = "| A | B |\n| --- | --- |\n| one | two |\n| three | four |\n";

/// The first cell under the heading as a field, with ` more` typed after what
/// it held.
fn type_in_a_table(open: &Open, cx: &mut TestAppContext) {
    let path = open.doc.read_with(cx, |doc, _| doc.path.clone());
    open.update(cx, |ws, window, cx| {
        window.activate_window();
        let cell = TableCell {
            path: Some(path),
            start: 1,
            end: 4,
            cols: 2,
            row: 1,
            col: 0,
            live: ws.settings.view_mode == crate::settings::ViewMode::Live,
        };
        ws.begin_table_cell(cell, window, cx);
    });
    cx.simulate_keystrokes(open.record.window, "end");
    cx.simulate_input(open.record.window, " more");
}

/// The same in the database's second column.
fn type_in_a_database(open: &Open, cx: &mut TestAppContext) {
    open.update(cx, |_, window, _| window.activate_window());
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    let cell = drawn.debug_bounds("base-cell-0-1").unwrap().center();
    drawn.simulate_click(cell, Default::default());
    cx.simulate_keystrokes(open.record.window, "end");
    cx.simulate_input(open.record.window, " more");
}

const BOAT: &str = "---\nstatus: draft\n---\nText.\n";

/// A vault with a table, a note with a property and a database of that note.
fn vault_with_cells() -> (tempfile::TempDir, PathBuf) {
    let (folder, root) = vault(TABLE);
    std::fs::write(root.join("Boat.md"), BOAT).unwrap();
    let fleet = "filters:\n  and:\n    - file.name == \"Boat.md\"\n\
                 views:\n  - type: table\n    name: All\n    order: [file.name, status]\n";
    std::fs::write(root.join("Fleet.base"), fleet).unwrap();
    std::fs::create_dir(root.join("Vault")).unwrap();
    (folder, root)
}

#[gpui_kit::test]
fn an_open_cell_is_saved_with_the_notes(cx: &mut TestAppContext) {
    type Act = fn(&Open, &Path, &mut TestAppContext);
    let acts: [(&str, Act); 11] = [
        ("save", |open, _, cx| {
            cx.simulate_keystrokes(open.record.window, "secondary-s")
        }),
        ("close the tab", |open, _, cx| {
            cx.simulate_keystrokes(open.record.window, "secondary-w")
        }),
        ("close the window", |open, _, cx| assert!(closes(open, cx))),
        ("move the tab", |open, _, cx| {
            let id = open.record.id;
            cx.update(|cx| crate::windows::move_tab_to_new_window(id, None, cx));
            cx.run_until_parked();
            assert!(open.workspace.read_with(cx, |ws, _| ws.docs.is_empty()));
        }),
        ("open in a new window", |_, _, cx| {
            cx.update(crate::windows::open_active_document_in_new_window)
        }),
        ("look at another note", |open, root, cx| {
            open.update(cx, |ws, window, cx| {
                ws.docs[0].preview = true;
                ws.preview_document(root.join("Vault.md"), window, cx)
            });
            assert!(closes(open, cx));
        }),
        ("open another note", |open, root, cx| {
            open.update(cx, |ws, window, cx| {
                ws.open_document(root.join("Vault.md"), window, cx)
            });
            assert!(closes(open, cx));
        }),
        ("switch vault", |open, root, cx| {
            let other = root.join("Vault");
            open.update(cx, |ws, window, cx| ws.open_path(other, window, cx))
        }),
        ("load a layout", |open, root, cx| {
            open.update(cx, |ws, window, cx| {
                let mut layout = WindowSession::from_settings(0, ws.settings());
                layout.editor_session = None;
                layout.open_tabs = vec![root.join("Vault.md").to_string_lossy().into()];
                let manager = cx.global_mut::<crate::windows::WindowManager>();
                let layouts = &mut manager.settings.workspace_layouts;
                layouts.insert("Other".into(), layout);
                ws.load_workspace("Other", window, cx)
            });
        }),
        ("close the folder", |open, _, cx| {
            cx.dispatch_action(open.record.window, super::CloseFolder)
        }),
        ("quit", |_, _, cx| {
            cx.update(|cx| cx.defer(crate::windows::quit))
        }),
    ];
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let mut lost = Vec::new();
    for (name, act) in acts {
        for table in [true, false] {
            let (_folder, root) = vault_with_cells();
            std::fs::write(root.join("Vault.md"), "Other.\n").unwrap();
            let (shown, note) = match table {
                true => ("Note.md", "Note.md"),
                false => ("Fleet.base", "Boat.md"),
            };
            let open = Open::with(&root, shown, cx);
            match table {
                true => type_in_a_table(&open, cx),
                false => type_in_a_database(&open, cx),
            }
            act(&open, &root, cx);
            cx.run_until_parked();
            let saved = std::fs::read_to_string(root.join(note)).unwrap();
            let expected = match table {
                true => TABLE.replace("one", "one more"),
                false => BOAT.replace("draft", "draft more"),
            };
            if saved != expected {
                lost.push((name, shown, saved));
            }
            for window in cx.windows() {
                close(window, cx);
            }
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

/// The Dock, a logout and an update end the app without asking the windows.
#[gpui_kit::test]
fn what_is_written_is_saved_when_the_system_ends_the_app(cx: &mut TestAppContext) {
    let (_folder, root) = vault_with_cells();
    std::fs::write(root.join("Open.md"), "Text.\n").unwrap();
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::with(&root, "Open.md", cx);
    open.type_text("New. ", cx);
    let table = Open::with(&root, "Note.md", cx);
    // A new note has no file to be saved in. The others are saved all the same.
    table.update(cx, |ws, window, cx| {
        let note = crate::document::InitialDocument::default();
        ws.attach_document(note, false, window, cx);
        ws.docs.reverse();
        let untitled = ws.docs[0].entity.clone();
        untitled.update(cx, |doc, cx| doc.append_line("Not saved.", window, cx));
        ws.open_document(root.join("Note.md"), window, cx);
    });
    type_in_a_table(&table, cx);
    let fleet = Open::with(&root, "Fleet.base", cx);
    type_in_a_database(&fleet, cx);
    cx.update(|cx| cx.shutdown());
    let notes = ["Open.md", "Note.md", "Boat.md"]
        .map(|note| std::fs::read_to_string(root.join(note)).unwrap());
    let table = TABLE.replace("one", "one more");
    let boat = BOAT.replace("draft", "draft more");
    assert_eq!(notes, ["New. Text.\n".to_owned(), table, boat]);
}

#[gpui_kit::test]
fn a_copy_gets_the_cell_that_is_open_in_its_note(cx: &mut TestAppContext) {
    let note = format!(
        "{BOAT}\n```base\nviews:\n  - type: table\n    name: All\n    \
         order: [file.name, status]\n```\n"
    );
    let (_folder, root) = vault(&note);
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    type_in_a_database(&open, cx);
    open.update(cx, |ws, window, cx| {
        ws.on_save_as(&super::SaveFileAs, window, cx)
    });
    cx.simulate_new_path_selection(|_| Some(root.join("New.md")));
    cx.run_until_parked();
    let new = std::fs::read_to_string(root.join("New.md")).unwrap();
    assert!(new.starts_with("---\nstatus: draft more\n"), "{new}");
    assert_eq!(std::fs::read_to_string(root.join("Note.md")).unwrap(), note);
    assert_eq!(message(&open, cx), None);
}

#[gpui_kit::test]
fn a_cell_is_written_when_one_in_another_database_opens(cx: &mut TestAppContext) {
    let (_folder, root) = vault_with_cells();
    let fleet = std::fs::read_to_string(root.join("Fleet.base")).unwrap();
    std::fs::write(root.join("Other.base"), fleet.replace("Boat", "Ship")).unwrap();
    std::fs::write(root.join("Ship.md"), BOAT).unwrap();
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::with(&root, "Fleet.base", cx);
    type_in_a_database(&open, cx);
    // A window behind another one hears nothing of a field that goes away.
    VisualTestContext::from_window(open.record.window, cx).deactivate_window();
    open.update(cx, |ws, window, cx| {
        ws.open_path(root.join("Other.base"), window, cx)
    });
    cx.run_until_parked();
    type_in_a_database(&open, cx);
    assert!(closes(&open, cx));
    for note in ["Boat.md", "Ship.md"] {
        let text = std::fs::read_to_string(root.join(note)).unwrap();
        assert_eq!(text, BOAT.replace("draft", "draft more"), "{note}");
    }
}

/// A bar is written `\|` in a table, and people who know that type it so.
#[gpui_kit::test]
fn a_bar_in_a_cell_is_no_new_column(cx: &mut TestAppContext) {
    let (_folder, root) = vault(TABLE);
    start(&in_view(crate::settings::ViewMode::Live), cx);
    for typed in ["|x", "\\|x"] {
        std::fs::write(root.join("Note.md"), TABLE).unwrap();
        let open = Open::new(&root, cx);
        type_in_a_table(&open, cx);
        // Saved with the field open, and once more with what it holds then.
        for (more, held) in [(typed, "one more\\|x"), ("y", "one more\\|xy")] {
            cx.simulate_input(open.record.window, more);
            cx.simulate_keystrokes(open.record.window, "secondary-s");
            assert_eq!(open.text(cx), TABLE.replace("one", held), "{typed}");
        }
        close(open.record.window, cx);
    }
}

/// The norm in `$\\|x\\|$` is `\|`, and the table has one backslash more.
#[gpui_kit::test]
fn a_cell_with_a_backslash_before_its_bar_keeps_it(cx: &mut TestAppContext) {
    let note = TABLE.replace("one", r"$\\|x\\|$");
    let (_folder, root) = vault(&note);
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    type_in_a_table(&open, cx);
    cx.simulate_keystrokes(open.record.window, "secondary-s");
    let more = note.replace("x\\\\|$", "x\\\\|$ more");
    assert_eq!(open.text(cx), more);
    // Tab opens the next cell, and shift-tab this one again.
    cx.simulate_keystrokes(open.record.window, "tab shift-tab tab");
    assert_eq!(open.text(cx), more);
}

/// What is saved is not said to be lost when the row changes after that.
#[gpui_kit::test]
fn a_saved_cell_with_a_bar_is_not_missed(cx: &mut TestAppContext) {
    let (_folder, root) = vault(TABLE);
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    type_in_a_table(&open, cx);
    cx.simulate_input(open.record.window, "\\|x");
    cx.simulate_keystrokes(open.record.window, "secondary-s");
    save_outside(&open, &root, &TABLE.replace("one", "theirs"), cx);
    assert_eq!(
        message(&open, cx).as_deref(),
        Some("The table row changed in Note.md.")
    );
}

#[gpui_kit::test]
fn a_card_gets_what_the_notes_in_its_new_column_hold(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    std::fs::write(root.join("Kari.md"), "Kari.\n").unwrap();
    start(&Settings::default(), cx);
    // The property, two notes, and what each holds after `B` was dropped on
    // the column of `A`, and then on it once more.
    for (by, a, b, after) in [
        (
            "owner",
            "owner: '[[Kari|K]]'\n",
            "owner: x\n",
            "owner: '[[Kari|K]]'\n",
        ),
        (
            "owner",
            "owner: '[[Kari]]'\n",
            "owner: '[[Nobody]]'\n",
            "owner: '[[Kari]]'\n",
        ),
        (
            "owner",
            "owner: '[[Kari|K]]'\n",
            "owner: '[[Kari]]'\n",
            "owner: '[[Kari]]'\n",
        ),
        (
            "version",
            "version: 1.10\n",
            "version: 2\n",
            "version: 1.10\n",
        ),
        (
            "version",
            "version: 1.10\n",
            "version: 1.1\n",
            "version: 1.1\n",
        ),
        ("owner", "name: x\n", "owner: y\nname: z\n", "name: z\n"),
        (
            "owner",
            "owner:\n  name: x\n  age: 3\n",
            "owner: y\n",
            "owner:\n  name: x\n  age: 3\n",
        ),
        (
            "owner",
            "owner: ['Smith, John', 1.10]\n",
            "owner: [y]\n",
            "owner:\n- Smith, John\n- 1.10\n",
        ),
        (
            "version",
            "version: !!float 5\n",
            "version: 2\n",
            "version: 5.0\n",
        ),
        // `A` has its tag in the text.
        ("tags", "name: x\n", "tags: [land]\n", "tags:\n- '#sea'\n"),
    ] {
        let note = |held: &str, text: &str| format!("---\n{held}---\n{text}\n");
        let tag = if by == "tags" { "#sea" } else { "Text." };
        std::fs::write(root.join("A.md"), note(a, tag)).unwrap();
        std::fs::write(root.join("B.md"), note(b, "Text.")).unwrap();
        let board = format!(
            "filters:\n  or:\n    - file.name == \"A.md\"\n    - file.name == \"B.md\"\n\
             views:\n  - type: kanban\n    name: All\n    groupBy: {by}\n    \
             order: [file.name, {by}]\n    sort: [{{property: file.name}}]\n"
        );
        std::fs::write(root.join("Board.base"), board).unwrap();
        let open = Open::with(&root, "Board.base", cx);
        for _ in 0..2 {
            cx.run_until_parked();
            let mut drawn = VisualTestContext::from_window(open.record.window, cx);
            let [card, onto] =
                ["card-B", "card-A"].map(|card| drawn.debug_bounds(card).unwrap().center());
            drag(open.record.window, card, onto, cx);
        }
        assert_eq!(
            std::fs::read_to_string(root.join("B.md")).unwrap(),
            note(after, "Text."),
            "{a} {b}"
        );
        for window in cx.windows() {
            close(window, cx);
        }
    }
}

#[gpui_kit::test]
fn a_new_card_has_its_property_once(cx: &mut TestAppContext) {
    let (_folder, root) = vault(BOAT);
    let board = "filters:\n  and:\n    - status == \"draft\"\n\
                 views:\n  - type: kanban\n    name: All\n    groupBy: status\n    \
                 order: [file.name, status]\n";
    std::fs::write(root.join("Board.base"), board).unwrap();
    start(&Settings::default(), cx);
    let open = Open::with(&root, "Board.base", cx);
    let mut drawn = draw(&open, cx);
    let card = drawn.debug_bounds("card-Note").unwrap();
    let below = point(card.center().x, card.bottom() + px(18.));
    drawn.simulate_click(below, Default::default());
    drawn.run_until_parked();
    let new = std::fs::read_to_string(root.join("Untitled.md")).unwrap();
    assert_eq!(new.matches("status:").count(), 1, "{new}");
    assert!(!crate::properties::unreadable(&new), "{new}");
}

#[gpui_kit::test]
fn a_link_leaves_a_window_to_the_vault_it_waits_for(cx: &mut TestAppContext) {
    use crate::windows::{open_cli_vault, WindowManager};
    let (_folder, root) = vault("Text.\n");
    let (_disk, disk) = vault("");
    let away = disk.join("Away");
    let settings = Settings {
        last_vault: Some(away.clone()),
        ..Default::default()
    };
    start(&settings, cx);
    let mut saved_after = |vault: &Path| {
        let vault = vault.to_path_buf();
        in_turn(cx, async move |cx| open_cli_vault(&vault, None, cx).await).unwrap();
        cx.run_until_parked();
        let first = cx.read(|cx| cx.global::<WindowManager>().records[0].window);
        cx.update_window(first, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
        let sessions = Settings::load().window_sessions.into_iter();
        let vaults: Vec<_> = sessions.filter_map(|saved| saved.last_vault).collect();
        vaults
    };
    let both = vec![away.clone(), root.clone()];
    assert_eq!(saved_after(&root), both);
    // The disk is connected, and a link to its vault opens it in its window.
    std::fs::create_dir(&away).unwrap();
    assert_eq!(saved_after(&away), both);
}

/// The notes that are open in a window, with the one in front last.
fn notes(record: &WindowRecord, cx: &mut TestAppContext) -> Vec<String> {
    let workspace = record.workspace.upgrade().unwrap();
    let notes = workspace.read_with(cx, |ws, cx| {
        let front = ws.active_document_path(cx);
        let open = ws.docs.iter().map(|doc| doc.entity.read(cx).path.clone());
        let mut notes: Vec<_> = open.filter(|path| Some(path) != front.as_ref()).collect();
        notes.extend(front);
        notes
    });
    let name = |path: &PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
    notes.iter().map(name).collect()
}

/// Rísta was quit with two tabs of a vault in a small window, and is started
/// by `open`. Whether the first window is that one again, and the notes in each
/// window with the one in front last.
fn started_by(
    saved: bool,
    open: impl AsyncFnOnce(&mut AsyncApp) -> Result<(), crate::cli::CliError> + 'static,
    root: &Path,
    cx: &mut TestAppContext,
) -> (bool, Vec<Vec<String>>) {
    let place = Bounds::new(point(px(40.), px(50.)), size(px(900.), px(640.)));
    let mut settings = Settings::default();
    if saved {
        let path = |name: &str| root.join(name).to_string_lossy().into_owned();
        let mut session = WindowSession::from_settings(3, &settings);
        session.last_vault = Some(root.to_path_buf());
        session.open_tabs = vec![path("Note.md"), path("Second.md")];
        session.active_tab = Some(path("Second.md"));
        session.geometry = Some(crate::settings::WindowGeometry {
            x: place.origin.x.into(),
            y: place.origin.y.into(),
            width: place.size.width.into(),
            height: place.size.height.into(),
            maximized: false,
        });
        settings.active_window_id = Some(3);
        settings.window_sessions = vec![session];
    }
    start(&settings, cx);
    in_turn(cx, open).unwrap();
    cx.run_until_parked();
    let manager = |cx: &App| cx.global::<crate::windows::WindowManager>().records.clone();
    let records = cx.read(manager);
    let first = cx.update_window(records[0].window, |_, window, _| window.bounds());
    let mut windows = Vec::new();
    for record in records {
        windows.push(notes(&record, cx));
        close(record.window, cx);
    }
    (first.unwrap() == place, windows)
}

#[gpui_kit::test]
fn a_start_from_a_note_or_a_link_keeps_the_saved_tabs(cx: &mut TestAppContext) {
    use crate::windows::{open_cli_vault, open_paths_checked};
    let (_folder, root) = vault("Text.\n");
    let (_elsewhere, other) = vault("Other.\n");
    for note in ["Second.md", "Third.md"] {
        std::fs::write(root.join(note), "Text.\n").unwrap();
    }
    std::fs::write(other.join("Far.md"), "Text.\n").unwrap();
    let mut from_file = |saved, path: PathBuf| {
        let open = async |cx: &mut AsyncApp| open_paths_checked(vec![path], cx).await;
        started_by(saved, open, &root, cx)
    };
    let tabs = |notes: &[&str]| notes.iter().map(|note| note.to_string()).collect();
    let all = tabs(&["Note.md", "Second.md", "Third.md"]);
    assert_eq!(from_file(true, root.join("Third.md")), (true, vec![all]));
    let one = tabs(&["Second.md", "Note.md"]);
    assert_eq!(from_file(true, root.join("Note.md")), (true, vec![one]));
    let far = tabs(&["Note.md", "Second.md", "Far.md"]);
    assert_eq!(from_file(true, other.join("Far.md")), (true, vec![far]));
    let third = tabs(&["Third.md"]);
    assert_eq!(
        from_file(false, root.join("Third.md")),
        (false, vec![third])
    );
    // A folder is opened instead of what was saved.
    assert_eq!(from_file(true, other.clone()), (false, vec![tabs(&[])]));

    let mut from_link = |saved, vault: &Path, note: &str| {
        let (vault, note) = (vault.to_path_buf(), PathBuf::from(note));
        let open = async move |cx: &mut AsyncApp| open_cli_vault(&vault, Some(&note), cx).await;
        started_by(saved, open, &root, cx)
    };
    let all = tabs(&["Note.md", "Second.md", "Third.md"]);
    assert_eq!(from_link(true, &root, "Third.md"), (true, vec![all]));
    // Another vault gets its own window, as in a Rísta that runs already.
    let beside = vec![tabs(&["Note.md", "Second.md"]), tabs(&["Far.md"])];
    assert_eq!(from_link(true, &other, "Far.md"), (true, beside));
    let third = tabs(&["Third.md"]);
    assert_eq!(from_link(false, &root, "Third.md"), (false, vec![third]));

    // `rista open` with a folder is a start from a folder.
    let mut from_terminal = |note: Option<&str>| {
        let request = crate::cli::CliRequest {
            command: crate::cli::Command::Open {
                vault: other.clone(),
                note: note.map(PathBuf::from),
            },
            origin: crate::cli::RequestOrigin::Terminal,
        };
        let open = async |cx: &mut AsyncApp| {
            let response = crate::dispatch_cli_requests(vec![request], cx).await;
            response.result.map(drop)
        };
        started_by(true, open, &root, cx)
    };
    assert_eq!(from_terminal(None), (false, vec![tabs(&[])]));
    let beside = vec![tabs(&["Note.md", "Second.md"]), tabs(&["Far.md"])];
    assert_eq!(from_terminal(Some("Far.md")), (true, beside));
}

/// On a Mac Rísta goes on without a window.
#[gpui_kit::test]
fn a_closed_window_stays_closed_when_a_link_or_a_note_opens(cx: &mut TestAppContext) {
    use crate::windows::{open_cli_vault, open_paths_checked, WindowManager};
    let (_folder, root) = vault("Text.\n");
    let (_elsewhere, other) = vault("Other.\n");
    start(&Settings::default(), cx);
    for link in [true, false] {
        let closed = Open::new(&root, cx);
        close(closed.record.window, cx);
        let to = other.clone();
        in_turn(cx, async move |cx| match link {
            true => open_cli_vault(&to, None, cx).await,
            false => open_paths_checked(vec![to.join("Note.md")], cx).await,
        })
        .unwrap();
        cx.run_until_parked();
        let records = cx.read(|cx| cx.global::<WindowManager>().records.clone());
        assert_eq!(records.len(), 1, "link: {link}");
        let workspace = records[0].workspace.upgrade().unwrap();
        let shown = workspace.read_with(cx, |ws, cx| ws.vault.read(cx).root.clone());
        assert_eq!(shown, link.then(|| other.clone()));
        close(records[0].window, cx);
    }
}

#[gpui_kit::test]
fn a_saved_cell_stays_open_and_is_one_step_to_undo(cx: &mut TestAppContext) {
    let (_folder, root) = vault_with_cells();
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let write = |shown: &str, note: &str, cx: &mut TestAppContext| {
        let open = Open::with(&root, shown, cx);
        let window = open.record.window;
        match shown {
            "Fleet.base" => type_in_a_database(&open, cx),
            _ => type_in_a_table(&open, cx),
        }
        cx.simulate_keystrokes(window, "left left");
        cx.simulate_keystrokes(window, "secondary-s");
        cx.simulate_input(window, "-");
        cx.simulate_keystrokes(window, "secondary-s");
        let text = std::fs::read_to_string(root.join(note)).unwrap();
        (open, text)
    };
    let (_, text) = write("Fleet.base", "Boat.md", cx);
    assert_eq!(text, BOAT.replace("draft", "draft mo-re"));
    let (open, text) = write("Note.md", "Note.md", cx);
    assert_eq!(text, TABLE.replace("one", "one mo-re"));

    let window = open.record.window;
    open.update(cx, |ws, window, cx| {
        ws.on_view_source(&super::ViewSource, window, cx)
    });
    open.update(cx, |_, window, cx| {
        let editor = open.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx))
    });
    cx.simulate_keystrokes(window, "secondary-z");
    assert_eq!(open.text(cx), TABLE.replace("one", "one more"));
    cx.simulate_keystrokes(window, "secondary-z");
    assert_eq!(open.text(cx), TABLE);
    cx.simulate_keystrokes(window, "secondary-z");
    assert_eq!(open.text(cx), TABLE);
}

#[gpui_kit::test]
fn a_new_note_is_saved_with_its_open_cell(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One line.\n");
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let mut open = Open::new(&root, cx);
    open.update(cx, |ws, window, cx| {
        let note = crate::document::InitialDocument::default();
        ws.attach_document(note, false, window, cx);
    });
    open.doc = open
        .workspace
        .read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
    open.type_text(TABLE, cx);
    type_in_a_table(&open, cx);
    cx.simulate_keystrokes(open.record.window, "secondary-s");
    // The window can still be typed in while it asks for the name.
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_input(open.record.window, " yet");
    cx.simulate_new_path_selection(|_| Some(root.join("New.md")));
    cx.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(root.join("New.md")).unwrap(),
        TABLE.replace("one", "one more yet")
    );
}

#[gpui_kit::test]
fn a_cell_that_cannot_be_saved_keeps_its_text(cx: &mut TestAppContext) {
    let (_folder, root) = vault_with_cells();
    start(&in_view(crate::settings::ViewMode::Live), cx);
    // Another program changes the row, and the app has not seen it yet.
    let open = Open::new(&root, cx);
    type_in_a_table(&open, cx);
    let theirs = TABLE.replace("one", "theirs");
    std::fs::write(root.join("Note.md"), &theirs).unwrap();
    assert!(!closes(&open, cx));
    cx.update(|cx| cx.defer(crate::windows::quit));
    cx.run_until_parked();
    assert_eq!(
        message(&open, cx).as_deref(),
        Some("Note.md changed on disk. “one more” was not saved.")
    );
    assert_eq!(open.text(cx), TABLE.replace("one", "one more"));
    let note = std::fs::read_to_string(root.join("Note.md")).unwrap();
    assert_eq!(note, theirs);
    std::fs::write(root.join("Note.md"), TABLE).unwrap();
    assert!(closes(&open, cx));
    close(open.record.window, cx);

    let open = Open::with(&root, "Fleet.base", cx);
    let window = open.record.window;
    type_in_a_database(&open, cx);
    let theirs = BOAT.replace("draft", "done");
    std::fs::write(root.join("Boat.md"), &theirs).unwrap();
    let kept = "status changed in Boat.md. “draft more” was not saved.";
    for act in 0..5 {
        open.update(cx, |ws, _, _| ws.clear_notes());
        match act {
            0 => assert!(!closes(&open, cx)),
            1 => cx.simulate_keystrokes(window, "secondary-w"),
            2 => open.update(cx, |ws, window, cx| {
                ws.open_path(root.join("Vault"), window, cx)
            }),
            3 => {
                open.update(cx, |ws, window, cx| ws.prompt_new_vault(false, window, cx));
                cx.simulate_new_path_selection(|_| Some(root.join("New")));
                cx.run_until_parked();
                assert!(!root.join("New").exists());
            }
            _ => cx.update(|cx| cx.defer(crate::windows::quit)),
        }
        cx.run_until_parked();
        assert_eq!(message(&open, cx).as_deref(), Some(kept), "{act}");
    }
    // The text is still in the cell. Escape lets go of it.
    std::fs::write(root.join("Boat.md"), BOAT).unwrap();
    cx.simulate_keystrokes(window, "secondary-s");
    let note = std::fs::read_to_string(root.join("Boat.md")).unwrap();
    assert_eq!(note, BOAT.replace("draft", "draft more"));
    cx.simulate_input(window, "!");
    std::fs::write(root.join("Boat.md"), &theirs).unwrap();
    cx.simulate_keystrokes(window, "escape");
    assert!(closes(&open, cx));
    let note = std::fs::read_to_string(root.join("Boat.md")).unwrap();
    assert_eq!(note, theirs);
}

#[gpui_kit::test]
fn a_cell_out_of_sight_does_not_keep_the_window_open(cx: &mut TestAppContext) {
    let (_folder, root) = vault_with_cells();
    let fleet = "filters:\n  and:\n    - status == \"draft\"\n\
                 views:\n  - type: table\n    name: All\n    order: [file.name, status]\n";
    std::fs::write(root.join("Fleet.base"), fleet).unwrap();
    start(&Settings::default(), cx);
    let open = Open::with(&root, "Fleet.base", cx);
    type_in_a_database(&open, cx);
    // A window behind another one hears nothing of a field that goes away.
    VisualTestContext::from_window(open.record.window, cx).deactivate_window();
    std::fs::write(root.join("Boat.md"), BOAT.replace("draft", "done")).unwrap();
    open.update(cx, |ws, _, cx| {
        ws.vault
            .update(cx, |_, cx| cx.emit(VaultEvent::Files { changed: None }))
    });
    let mut drawn = VisualTestContext::from_window(open.record.window, cx);
    assert!(drawn.debug_bounds("base-cell-0-1").is_none());
    assert!(!closes(&open, cx));
    assert_eq!(
        message(&open, cx).as_deref(),
        Some("status changed in Boat.md. “draft more” was not saved.")
    );
    assert!(closes(&open, cx));
}

#[gpui_kit::test]
fn a_cell_that_lost_its_row_names_the_note(cx: &mut TestAppContext) {
    let (_folder, root) = vault_with_cells();
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    type_in_a_table(&open, cx);
    save_outside(&open, &root, &TABLE.replace("one", "theirs"), cx);
    assert_eq!(
        message(&open, cx).as_deref(),
        Some("The table row changed in Note.md. “one more” was not saved.")
    );
    assert_eq!(open.text(cx), TABLE.replace("one", "theirs"));
}

#[gpui_kit::test]
fn a_cell_says_that_its_note_is_gone(cx: &mut TestAppContext) {
    let (_folder, root) = vault_with_cells();
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::with(&root, "Fleet.base", cx);
    type_in_a_database(&open, cx);
    std::fs::rename(root.join("Boat.md"), root.join("Ship.md")).unwrap();
    assert!(!closes(&open, cx));
    assert_eq!(
        message(&open, cx).as_deref(),
        Some("Boat.md was moved or deleted. “draft more” was not saved.")
    );
    assert!(!root.join("Boat.md").exists());
}

#[gpui_kit::test]
fn a_property_saved_from_a_cell_moves_the_headings(cx: &mut TestAppContext) {
    let note = "---\nstatus: draft\n---\n# Top\n\n```base\nviews:\n  - type: table\n    \
                name: All\n    order: [file.name, due]\n```\n";
    let (_folder, root) = vault(note);
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let heading = |cx: &mut TestAppContext| {
        open.workspace
            .read_with(cx, |ws, cx| ws.doc_headings(cx)[0].clone())
    };
    let before = heading(cx);
    type_in_a_database(&open, cx);
    cx.simulate_keystrokes(open.record.window, "secondary-s");
    let saved = note.replace("draft\n", "draft\ndue: more\n");
    assert_eq!(
        std::fs::read_to_string(root.join("Note.md")).unwrap(),
        saved
    );
    assert_ne!(heading(cx), before);
}

#[gpui_kit::test]
fn properties_that_cannot_be_read_are_said_at_once(cx: &mut TestAppContext) {
    let (_folder, root) = vault_with_cells();
    let broken = BOAT.replace("status", "<<<<<<< mine\nstatus: a\n=======\nstatus");
    let unreadable = "The properties of this note can't be read. Correct them in Source first.";
    start(&in_view(crate::settings::ViewMode::Live), cx);
    for (name, says) in [("Note.md", false), ("Boat.md", true)] {
        std::fs::write(root.join("Boat.md"), &broken).unwrap();
        let open = Open::with(&root, name, cx);
        open.update(cx, |ws, window, cx| ws.show_properties(window, cx));
        let mut drawn = VisualTestContext::from_window(open.record.window, cx);
        assert_eq!(drawn.debug_bounds("properties-problem").is_some(), says);
        // The property is not asked for when there is no place for it.
        let asked = open.update(cx, |ws, window, cx| {
            window.close_all_dialogs(cx);
            ws.show_add_property_dialog(window, cx);
            window.has_active_dialog(cx)
        });
        assert_eq!(asked, !says);
        assert_eq!(message(&open, cx).as_deref(), says.then_some(unreadable));
    }

    let open = Open::with(&root, "Fleet.base", cx);
    type_in_a_database(&open, cx);
    assert_eq!(message(&open, cx).as_deref(), Some(unreadable));
    // The markers came while the cell was open and empty.
    std::fs::write(root.join("Boat.md"), "Text.\n").unwrap();
    open.update(cx, |ws, _, _| ws.clear_notes());
    type_in_a_database(&open, cx);
    assert_eq!(message(&open, cx), None);
    std::fs::write(root.join("Boat.md"), &broken).unwrap();
    cx.simulate_keystrokes(open.record.window, "enter");
    let lost = format!("{unreadable} “more” was not saved.");
    assert_eq!(message(&open, cx), Some(lost));
    let note = std::fs::read_to_string(root.join("Boat.md")).unwrap();
    assert_eq!(note, broken);
}
