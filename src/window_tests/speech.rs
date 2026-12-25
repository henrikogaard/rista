//! What a screen reader is given: names, roles and the texts it says by
//! itself. How Orca, Narrator or VoiceOver reads them is not tested here.
use super::{draw, frames, in_view, start, type_in_a_table, vault, Board, Open, TABLE};
use crate::dialogs::{AlertExt as _, DialogExt as _, Prompt};
use crate::headless::{close, Node, ScreenReader};
use crate::panel_layout::Panel;
use crate::settings::{Language, PropertiesVisibility, Settings, ViewMode};
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::input::InputState;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    point, px, AppContext as _, MouseButton, MouseDownEvent, Role, TestAppContext,
    VisualTestContext,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// Longer than a count waits before it is said.
const PAUSE: Duration = Duration::from_secs(1);

fn norwegian(view_mode: ViewMode) -> Settings {
    Settings {
        language: Language::Norwegian,
        ..in_view(view_mode)
    }
}

#[gpui_kit::test]
fn a_question_has_the_keyboard_with_its_name_and_text(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&norwegian(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let mut reader = ScreenReader::start(window, cx);
    let answers = Rc::new(Cell::new(0));
    let ask = |cx: &mut TestAppContext| {
        let answers = answers.clone();
        open.update(cx, move |_, window, cx| {
            window.activate_window();
            window.open_alert_dialog(cx, move |dialog, _, cx| {
                let answers = answers.clone();
                dialog
                    .question(
                        "Slette notatet?",
                        "Du kan hente det tilbake.",
                        "Slett",
                        ButtonVariant::Danger,
                        Language::Norwegian,
                        cx,
                    )
                    .on_ok(move |_, _, _| {
                        answers.set(answers.get() + 1);
                        true
                    })
            });
        });
        frames(&open, cx);
    };

    ask(cx);
    let question = reader.focus(cx);
    assert!(question.is(Role::AlertDialog), "{question:?}");
    let text = "Du kan hente det tilbake.";
    assert_eq!(question.name, format!("Slette notatet? {text}"));
    assert_eq!(question.description, None);
    // The text is there to look around in as well, and nothing says it twice.
    reader.one(Role::Paragraph, text, cx);
    assert_eq!(reader.said(cx), Vec::<String>::new());

    cx.simulate_keystrokes(window, "tab");
    assert!(reader.focus(cx).is(Role::Button));
    cx.simulate_keystrokes(window, "escape");
    ask(cx);
    cx.simulate_keystrokes(window, "enter");
    assert_eq!(answers.get(), 1);
    open.update(cx, |_, window, cx| {
        assert!(!window.has_active_dialog(cx));
    });
}

#[gpui_kit::test]
fn a_form_says_its_title_and_every_refusal(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&norwegian(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let mut reader = ScreenReader::start(window, cx);
    open.update(cx, |_, window, cx| {
        window.activate_window();
        let name = cx.new(|cx| InputState::new(window, cx));
        Prompt {
            title: "Ny mappe".into(),
            fields: vec![("Navn", name)],
            hint: Some("Skråstrek lager flere."),
            action: "Lag",
            language: Language::Norwegian,
        }
        .open(window, cx, |_, _| Err("Skriv et navn.".into()));
    });
    frames(&open, cx);
    // The field has the keyboard, so the title is said when it turns up.
    let field = reader.focus(cx);
    assert!(field.is(Role::TextInput), "{field:?}");
    assert_eq!(field.name, "Navn");
    let title = match cfg!(windows) {
        true => Role::Status,
        false => Role::Dialog,
    };
    reader.one(title, "Ny mappe", cx);
    reader.one(Role::Button, "Lukk", cx);
    // The hint is read by who looks for it.
    reader.one(Role::Label, "Skråstrek lager flere.", cx);
    assert_eq!(reader.said(cx), ["Ny mappe"]);
    reader.redraw(cx);
    assert_eq!(reader.said(cx), Vec::<String>::new());

    for _ in 0..2 {
        cx.simulate_keystrokes(window, "enter");
        assert_eq!(reader.said(cx), ["Skriv et navn."]);
        reader.redraw(cx);
        assert_eq!(reader.said(cx), Vec::<String>::new());
    }
}

#[gpui_kit::test]
fn a_dialog_of_buttons_has_the_keyboard_with_its_name(cx: &mut TestAppContext) {
    use crate::dialogs::DialogSize;
    let (_folder, root) = vault("Text.\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let mut reader = ScreenReader::start(open.record.window, cx);
    open.update(cx, |_, window, cx| {
        window.activate_window();
        window.open_dialog(cx, |dialog, _, cx| {
            dialog.named_dialog("Panels", DialogSize::Small, Language::English, cx)
        });
    });
    frames(&open, cx);
    let dialog = reader.focus(cx);
    assert!(dialog.is(Role::Dialog), "{dialog:?}");
    assert_eq!(dialog.name, "Panels");
    assert_eq!(reader.said(cx), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_message_is_said_when_it_turns_up_and_when_it_comes_again(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |_, window, _| window.activate_window());
    let mut reader = ScreenReader::start(open.record.window, cx);
    for _ in 0..2 {
        open.update(cx, |ws, _, cx| ws.note_status("Copied", cx));
        assert_eq!(reader.said(cx), ["Copied"]);
        for _ in 0..3 {
            reader.redraw(cx);
            assert_eq!(reader.said(cx), Vec::<String>::new());
        }
    }
    // One element has the text, and not the card around it too.
    let nodes = reader.nodes(cx);
    assert_eq!(nodes.iter().filter(|node| node.name == "Copied").count(), 1);

    // A problem that waited behind a message is said when it is back.
    open.update(cx, |ws, _, cx| ws.note_problem("Could not save.", cx));
    assert_eq!(reader.said(cx), ["Could not save."]);
    open.update(cx, |ws, _, cx| ws.note_status("Copied", cx));
    assert_eq!(reader.said(cx), ["Copied"]);
    open.update(cx, |ws, _, cx| {
        ws.put_note_away();
        cx.notify();
    });
    assert_eq!(reader.said(cx), ["Could not save."]);
}

#[gpui_kit::test]
fn the_count_of_a_search_is_said_once_it_settles(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One boat, two boats.\n");
    start(&in_view(ViewMode::Source), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let mut reader = ScreenReader::start(window, cx);
    open.update(cx, |_, window, cx| {
        window.activate_window();
        let editor = open.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx));
    });
    cx.simulate_keystrokes(window, "secondary-f");
    let field = reader.focus(cx);
    assert_eq!(field.name, "Find in note");
    for letter in ["b", "o", "a", "t"] {
        cx.simulate_input(window, letter);
        assert_eq!(reader.said(cx), Vec::<String>::new());
    }
    cx.executor().advance_clock(PAUSE);
    assert_eq!(reader.said(cx), ["1 of 2"]);
    reader.redraw(cx);
    cx.executor().advance_clock(PAUSE);
    assert_eq!(reader.said(cx), Vec::<String>::new());
    // The field keeps its name while the count changes.
    assert_eq!(reader.focus(cx).name, "Find in note");
    cx.simulate_keystrokes(window, "enter");
    cx.executor().advance_clock(PAUSE);
    assert_eq!(reader.said(cx), ["2 of 2"]);
}

#[gpui_kit::test]
fn a_picker_says_once_that_nothing_matches(cx: &mut TestAppContext) {
    for none in [
        "No matches. Try a shorter name or part of a path.",
        "No matches. Try another keyword or search the vault.",
        "No tool by that name.",
    ] {
        let (_folder, root) = vault("Text.\n");
        start(&in_view(ViewMode::Source), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        open.update(cx, |ws, window, cx| {
            window.activate_window();
            match none {
                _ if none.contains("path") => ws.open_quick_for(String::new(), window, cx),
                _ if none.contains("tool") => ws.open_tools_for(None, window, cx),
                _ => ws.open_palette(window, cx),
            }
        });
        let mut reader = ScreenReader::start(window, cx);
        reader.said(cx);
        for letter in ["q", "x", "z"] {
            cx.simulate_input(window, letter);
            assert_eq!(reader.said(cx), Vec::<String>::new(), "{none}");
        }
        cx.executor().advance_clock(PAUSE);
        assert_eq!(reader.said(cx), [none]);
        // One more letter changes nothing.
        cx.simulate_input(window, "q");
        cx.executor().advance_clock(PAUSE);
        assert_eq!(reader.said(cx), Vec::<String>::new(), "{none}");
        close(window, cx);
    }
}

#[gpui_kit::test]
fn files_have_a_list_with_a_name_and_a_level_each(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    std::fs::create_dir(root.join("Boats")).unwrap();
    std::fs::write(root.join("Boats/Vega.md"), "Text.\n").unwrap();
    start(&norwegian(ViewMode::Live), cx);
    let open = Open::with(&root, "Boats/Vega.md", cx);
    let reader = ScreenReader::start(open.record.window, cx);
    let _ = draw(&open, cx);
    reader.one(Role::Group, "Filer", cx);
    let level = |name: &str, cx: &mut TestAppContext| {
        let rows = reader.nodes(cx);
        let row = rows
            .into_iter()
            .find(|node| node.level.is_some() && node.name.ends_with(name));
        row.unwrap_or_else(|| panic!("no row for {name}")).level
    };
    assert_eq!(level("Boats", cx), Some(0));
    assert_eq!(level("Vega", cx), Some(1));
}

#[gpui_kit::test]
fn a_folder_without_notes_is_read_as_the_other_rows(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    for folder in ["Boats", "Boats/Old", "Pictures"] {
        std::fs::create_dir(root.join(folder)).unwrap();
    }
    start(&norwegian(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    open.update(cx, |_, window, _| window.activate_window());
    let _ = draw(&open, cx);
    let row = |keys, cx: &mut TestAppContext| {
        cx.simulate_keystrokes(window, keys);
        let _ = draw(&open, cx);
        let row = reader.focus(cx);
        assert!(row.is(Role::Button), "{keys}: {row:?}");
        (row.name, row.level.unwrap())
    };
    let pictures = ("Åpne mappe Pictures".to_owned(), 0);
    assert_eq!(row("f6 up", cx), pictures);
    // The name in the row does not say the same again.
    reader.one(Role::Button, &pictures.0, cx);
    // Return opens its page as elsewhere, and F6 goes back to the row.
    cx.simulate_keystrokes(window, "enter");
    let _ = draw(&open, cx);
    assert_eq!(reader.focus(cx).name, "Pictures");
    assert_eq!(row("f6", cx), pictures);
    // Further in it says how far.
    assert_eq!(row("up right down", cx), ("Åpne mappe Old".to_owned(), 1));
}

#[gpui_kit::test]
fn a_heading_in_live_is_a_heading_and_its_text_is_there_once(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Top.\n\n## The harbour\n\nA line of text.\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let reader = ScreenReader::start(open.record.window, cx);
    let heading = reader.one(Role::Heading, "The harbour", cx);
    assert_eq!(heading.level, Some(1));
    let rows = reader.nodes(cx);
    let (rows, texts): (Vec<_>, Vec<_>) = rows
        .into_iter()
        .partition(|node| node.is(Role::Button) && node.name.starts_with("Edit line"));
    assert!(!rows.is_empty());
    for row in rows {
        assert_eq!(row.value.is_some(), cfg!(target_os = "macos"), "{row:?}");
    }
    for text in ["The harbour", "A line of text."] {
        let has = |node: &Node| node.name.contains(text) || node.value.as_deref() == Some(text);
        let with_it: Vec<_> = texts.iter().filter(|node| has(node)).collect();
        assert_eq!(with_it.len(), 1, "{with_it:#?}");
    }
}

#[gpui_kit::test]
fn a_cell_is_named_after_its_heading_and_row(cx: &mut TestAppContext) {
    let (_folder, root) = vault(&TABLE.replace("| A | B |", "| **Boat** | |"));
    start(&norwegian(ViewMode::Preview), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    type_in_a_table(&open, cx);
    let _ = draw(&open, cx);
    assert_eq!(reader.focus(cx).name, "Boat, rad 2");
    cx.simulate_keystrokes(window, "tab");
    let _ = draw(&open, cx);
    assert_eq!(reader.focus(cx).name, "Celle, rad 2");
    cx.simulate_keystrokes(window, "tab");
    let _ = draw(&open, cx);
    assert_eq!(reader.focus(cx).name, "Boat, rad 3");
}

/// The text of the page, with what every block and cell says.
fn page(note: &str, settings: &Settings, cx: &mut TestAppContext) -> String {
    let (_folder, root) = vault(note);
    image::RgbImage::new(30, 30)
        .save(root.join("Vega.png"))
        .unwrap();
    start(settings, cx);
    let open = Open::new(&root, cx);
    let reader = ScreenReader::start(open.record.window, cx);
    let _ = draw(&open, cx);
    reader.text(cx)
}

#[gpui_kit::test]
fn preview_reads_properties_callouts_formulas_and_pictures(cx: &mut TestAppContext) {
    let note = "---\nstatus: draft\ntags: [sea, boat]\n---\n\
                > [!note]\n> Mind the tide.\n\n\
                > [!warning] Low water\n> Wait for noon.\n\n\
                $$\nx^2\n$$\n\n\
                ![[Vega.png|300]]\n\n![The harbour|300](Vega.png)\n\n![](Vega.png)\n";
    let shown = |properties_visibility| Settings {
        properties_visibility,
        ..in_view(ViewMode::Preview)
    };
    let text = page(note, &shown(PropertiesVisibility::Expanded), cx);
    let read: Vec<_> = text.lines().filter(|line| !line.is_empty()).collect();
    assert_eq!(
        read,
        [
            "status: draft",
            "tags: sea, boat",
            "Note",
            "Mind the tide.",
            "warning — Low water",
            "Wait for noon.",
            "x²",
            "Vega",
            "The harbour",
            "Vega.png",
        ]
    );
    let text = page(note, &shown(PropertiesVisibility::Hidden), cx);
    assert!(!text.contains("draft"), "{text}");
    assert!(text.contains("Mind the tide."), "{text}");
}

/// A second block of a kind lost what was drawn in it: its text and its
/// buttons had the names of those in the first.
#[gpui_kit::test]
fn preview_reads_every_block_of_a_kind(cx: &mut TestAppContext) {
    for block in [
        "> [!note]\n> first\n",
        "- [ ] first\n",
        "| first |\n| --- |\n| more |\n",
        "```columns\nfirst\n```\n",
    ] {
        let other = block.replace("first", "second");
        let note = format!("{block}\nBetween.\n\n{other}");
        let text = page(&note, &in_view(ViewMode::Preview), cx);
        for word in ["first", "second"] {
            let lines = text.lines().map(|line| line.trim_start_matches("☐ "));
            let count = lines.filter(|line| *line == word).count();
            assert_eq!(count, 1, "{word} of {note} in {text}");
        }
    }
}

#[gpui_kit::test]
fn a_menu_has_a_name(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&norwegian(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    let note = root.join("Note.md");
    let menu = |name: &str, cx: &mut TestAppContext| {
        reader.one(Role::Menu, name, cx);
        cx.simulate_keystrokes(window, "escape");
        assert_eq!(reader.names(Role::Menu, cx), Vec::<String>::new());
    };
    let at = point(px(200.), px(200.));
    open.update(cx, |ws, window, cx| {
        window.activate_window();
        ws.show_file_menu(note, false, at, window, cx)
    });
    menu("Note.md", cx);
    open.update(cx, |ws, window, cx| ws.show_bookmark_actions(window, cx));
    menu("Bokmerkehandlinger", cx);
    open.update(cx, |ws, window, cx| {
        ws.on_writing_focus(&crate::actions::WritingFocus, window, cx)
    });
    menu("Skrivefokus", cx);
    let vaults = draw(&open, cx).debug_bounds("vault-name").unwrap();
    draw(&open, cx).simulate_click(vaults.center(), Default::default());
    menu("Hvelv", cx);
    // More notes than there is room for, and the row of one in a database.
    for name in 0..12 {
        let note = root.join(format!("Note {name}.md"));
        std::fs::write(&note, "Text.\n").unwrap();
        open.update(cx, |ws, window, cx| {
            ws.open_document_new_tab(note, window, cx)
        });
    }
    // The room for the tabs is known once they were drawn.
    frames(&open, cx);
    let picker = draw(&open, cx).debug_bounds("open-notes").unwrap();
    draw(&open, cx).simulate_click(picker.center(), Default::default());
    menu("Åpne notater", cx);
    let board = "views:\n  - type: kanban\n    order: [file.name]\n";
    std::fs::write(root.join("Fleet.base"), board).unwrap();
    open.update(cx, |ws, window, cx| {
        ws.open_document_new_tab(root.join("Fleet.base"), window, cx)
    });
    let mut drawn = draw(&open, cx);
    let card = drawn.debug_bounds("card-Note").unwrap().center();
    drawn.simulate_mouse_down(card, MouseButton::Right, Default::default());
    drawn.simulate_mouse_up(card, MouseButton::Right, Default::default());
    menu("Note.md", cx);
}

/// Every text and every field in the workspace, with all panels in sight.
#[gpui_kit::test]
fn every_text_and_field_has_a_name(cx: &mut TestAppContext) {
    let (_folder, root) = vault(
        "---\nstatus: draft\ndue: 2026-12-24\n---\n# Boats\n\n- [ ] Paint\n\nSee [[Vega]] and [[Nowhere]]. #sea\n",
    );
    std::fs::write(root.join("Vega.md"), "# Vega\n\nSee [[Note]].\n").unwrap();
    let settings = Settings {
        inspector_open: true,
        ..norwegian(ViewMode::Live)
    };
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let reader = ScreenReader::start(open.record.window, cx);
    for panel in [
        Panel::Properties,
        Panel::Outline,
        Panel::Links,
        Panel::Tasks,
        Panel::Tags,
        Panel::Graph,
        Panel::Agent,
    ] {
        open.update(cx, |ws, _, cx| ws.show_panel(panel, cx));
        let _ = draw(&open, cx);
        assert_eq!(reader.ill_named(cx), [], "{panel:?}");
    }
    // A count beside an icon is not its name.
    let names = reader.names(Role::Button, cx);
    for name in ["Tilbakelenker (1)", "1 manglende lenke"] {
        assert!(names.iter().any(|n| n.starts_with(name)), "{names:#?}");
    }
    let window = open.record.window;
    open.update(cx, |_, window, _| window.activate_window());
    cx.simulate_keystrokes(window, "secondary-1 secondary-f");
    let _ = draw(&open, cx);
    assert_eq!(reader.ill_named(cx), [], "the search in the note");
}

#[gpui_kit::test]
fn where_the_caret_is_can_be_read_and_is_not_said(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&in_view(ViewMode::Source), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let mut reader = ScreenReader::start(window, cx);
    open.update(cx, |_, window, cx| {
        window.activate_window();
        let editor = open.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx));
    });
    reader.one(Role::Label, "Ln 1, Col 1", cx);
    cx.simulate_keystrokes(window, "right");
    reader.one(Role::Label, "Ln 1, Col 2", cx);
    assert_eq!(reader.said(cx), Vec::<String>::new());
}

/// A panel that has not changed is drawn from its last frame, but not while a
/// screen reader is on: it would lose what is in it.
#[gpui_kit::test]
fn a_panel_stays_in_the_tree_when_only_the_page_is_drawn_again(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let settings = Settings {
        inspector_open: true,
        ..in_view(ViewMode::Live)
    };
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let reader = ScreenReader::start(open.record.window, cx);
    for panel in [Panel::Agent, Panel::Graph] {
        open.update(cx, |ws, _, cx| ws.show_panel(panel, cx));
        let _ = draw(&open, cx);
        let whole = reader.nodes(cx).len();
        for _ in 0..3 {
            open.update(cx, |_, _, cx| cx.notify());
            assert_eq!(reader.nodes(cx).len(), whole, "{panel:?}");
        }
    }
}

#[gpui_kit::test]
fn a_date_and_a_card_are_named_as_fields(cx: &mut TestAppContext) {
    let (_folder, root) = vault("---\ndue: 2026-12-24\n---\nText.\n");
    start(&norwegian(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let reader = ScreenReader::start(open.record.window, cx);
    let note = root.join("Note.md");
    open.update(cx, |ws, window, cx| {
        window.activate_window();
        ws.show_date_dialog(note, "due".into(), "2026-12-24".into(), window, cx)
    });
    let _ = draw(&open, cx);
    reader.one(Role::ComboBox, "due", cx);
    cx.simulate_keystrokes(open.record.window, "escape");
    open.update(cx, |ws, window, cx| {
        let schema = ws.vault.read(cx).property_schema.clone();
        let language = ws.settings.language;
        crate::properties::open_properties(open.doc.clone(), schema, language, window, cx)
    });
    let _ = draw(&open, cx);
    reader.one(Role::ComboBox, "Verdi for due", cx);
    assert_eq!(reader.ill_named(cx), []);

    let board = Board::new(&root, "Board.canvas", &["A card"], cx);
    let window = board.record.window;
    let reader = ScreenReader::start(window, cx);
    let card = board.word(0, cx);
    VisualTestContext::from_window(window, cx).simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position: card,
        modifiers: Default::default(),
        click_count: 2,
        first_mouse: false,
    });
    let field = reader.focus(cx);
    assert!(field.is(Role::MultilineTextInput), "{field:?}");
    assert_eq!(field.name, "Korttekst");
}

/// Runs a command of the palette that opens a form.
fn form(id: &str, note: &str, cx: &mut TestAppContext) -> (tempfile::TempDir, Open, ScreenReader) {
    let (folder, root) = vault(note);
    start(&in_view(ViewMode::Source), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    open.update(cx, |ws, window, cx| {
        window.activate_window();
        ws.refocus(window, cx);
    });
    let mut reader = ScreenReader::start(window, cx);
    let id = id.into();
    cx.dispatch_action(window, crate::actions::RunPaletteCommand { id });
    frames(&open, cx);
    reader.said(cx);
    (folder, open, reader)
}

#[gpui_kit::test]
fn a_form_refuses_as_often_as_it_is_asked(cx: &mut TestAppContext) {
    let forms = [
        (
            "edit_task_date",
            "- [ ] Paint\n",
            "whenever",
            "Click a day, or write a date such as next friday.",
        ),
        (
            "export_pdf",
            "Text.\n",
            "2",
            "Enter a margin between 5 and 50 mm.",
        ),
    ];
    // Only a Mac makes PDF files.
    let here = if cfg!(target_os = "macos") { 2 } else { 1 };
    for (id, note, typed, refusal) in forms.into_iter().take(here) {
        let (_folder, open, mut reader) = form(id, note, cx);
        let window = open.record.window;
        if id == "export_pdf" {
            for _ in 0..12 {
                if reader.focus(cx).is(Role::TextInput) {
                    break;
                }
                cx.simulate_keystrokes(window, "tab");
            }
        }
        cx.simulate_keystrokes(window, "secondary-a");
        cx.simulate_input(window, typed);
        cx.executor().advance_clock(PAUSE);
        reader.said(cx);
        for _ in 0..3 {
            cx.simulate_keystrokes(window, "enter");
            assert_eq!(reader.said(cx), [refusal], "{id}");
            reader.redraw(cx);
            assert_eq!(reader.said(cx), Vec::<String>::new(), "{id}");
        }
        close(window, cx);
    }
}

#[gpui_kit::test]
fn a_date_says_the_day_it_is_read_as_and_when_it_is_none(cx: &mut TestAppContext) {
    let soon = chrono::Local::now().date_naive() + chrono::Duration::days(3);
    let soon = crate::date_phrase::label(soon, false);
    for id in ["go_to_date", "schedule_task"] {
        let (_folder, open, mut reader) = form(id, "- [ ] Paint\n", cx);
        let window = open.record.window;
        assert_eq!(reader.focus(cx).name, "Date");
        // Nothing is said before someone writes.
        cx.executor().advance_clock(PAUSE);
        assert_eq!(reader.said(cx), Vec::<String>::new(), "{id}");
        let wanted = "Click a day, or write a date such as next friday.";
        for _ in 0..2 {
            cx.simulate_keystrokes(window, "enter");
            assert_eq!(reader.said(cx), [wanted], "{id}");
        }
        for letter in ["i", "n", " ", "3", " ", "d", "a", "y", "s"] {
            cx.simulate_input(window, letter);
            assert_eq!(reader.said(cx), Vec::<String>::new(), "{id}");
        }
        cx.executor().advance_clock(PAUSE);
        assert_eq!(reader.said(cx), [soon.as_str()], "{id}");
        cx.simulate_keystrokes(window, "secondary-a");
        cx.simulate_input(window, "whenever");
        cx.executor().advance_clock(PAUSE);
        assert_eq!(reader.said(cx), ["Not a date I can read"], "{id}");
        for _ in 0..2 {
            cx.simulate_keystrokes(window, "enter");
            assert_eq!(reader.said(cx), ["Not a date I can read"], "{id}");
        }
        close(window, cx);
    }
}

#[gpui_kit::test]
fn every_page_tells_which_one_it_is(cx: &mut TestAppContext) {
    let (_folder, root) = vault("# Coast\n\nText.\n");
    std::fs::create_dir(root.join("Coast")).unwrap();
    std::fs::write(root.join("Coast/Skerry.md"), "Text.\n").unwrap();
    std::fs::write(root.join("Board.canvas"), r#"{"nodes":[],"edges":[]}"#).unwrap();
    std::fs::write(root.join("Sea.png"), "").unwrap();
    std::fs::write(root.join("Broken.base"), "views: 3\n").unwrap();
    let mut settings = norwegian(ViewMode::Preview);
    settings.toolbar_layout.show_developer_tools = true;
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    open.update(cx, |_, window, _| window.activate_window());
    let told = |name: &str, cx: &mut TestAppContext| {
        frames(&open, cx);
        let page = reader.focus(cx);
        // The text of a note itself, and the group around anything else.
        let text = name.starts_with("Forhåndsvisning");
        let role = if text { "Document" } else { "Group" };
        assert_eq!((&*page.role, &*page.name), (role, name));
    };
    let show = |file: &str, cx: &mut TestAppContext| {
        open.update(cx, |ws, window, cx| {
            ws.open_document(root.join(file), window, cx);
        });
    };

    for (file, name) in [
        ("Sea.png", "Redigeringsfelt · Sea.png"),
        ("Board.canvas", "Board.canvas"),
        ("Broken.base", "Table"),
        ("Note.md", "Forhåndsvisning · Note.md"),
    ] {
        show(file, cx);
        told(name, cx);
    }
    // Tab goes on in the page that is told, not from the top of the window.
    cx.simulate_keystrokes(window, "tab tab tab");
    assert_eq!(reader.focus(cx).name, "Gi nytt navn til Note");
    // The page has its own name once the keyboard is in it.
    reader.one(Role::Group, "Redigeringsfelt", cx);
    open.update(cx, |ws, window, cx| ws.rest_keyboard(window, cx));
    told("Redigeringsfelt · Note.md", cx);

    for (id, name) in [
        ("open_local_graph", "Lokal graf"),
        ("open_graph", "Forhåndsvisning · Note.md"),
        ("open_graph", "Graf"),
        ("task_agenda", "Oppgaver"),
        ("open_link_health", "Vedlikehold"),
        ("toggle_agent_panel", "Agent"),
    ] {
        open.update(cx, |ws, window, cx| ws.run_palette_hotkey(id, window, cx));
        told(name, cx);
    }

    // In the list of files it is the row, and then the page of the folder.
    let list = open.update(cx, |ws, _, cx| ws.vault.read(cx).tree.clone());
    open.update(cx, |_, window, cx| {
        list.update(cx, |list, cx| list.focus(window, cx));
    });
    cx.simulate_keystrokes(window, "home down");
    // Windows reads whether it is folded by itself.
    let name = match cfg!(windows) {
        true => "Coast",
        false => "Utvid Coast",
    };
    assert_eq!(reader.focus(cx).name, name);
    cx.simulate_keystrokes(window, "enter");
    told("Coast", cx);
}
