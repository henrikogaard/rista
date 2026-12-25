//! What the keyboard reaches, what a screen reader hears there, and what has
//! room in a low window or in larger text.
use super::*;
use crate::app::explorer_panel::PathPicker;
use crate::headless::press;
use crate::settings::{Language, ViewMode};
use chrono::Datelike as _;
use gpui_kit::Focusable as _;

#[gpui_kit::test]
fn the_foot_of_a_list_to_choose_from_shows_in_a_low_window(cx: &mut TestAppContext) {
    let (_folder, root) = vault("# Plan\n");
    for name in 0..40 {
        std::fs::write(root.join(format!("Note {name}.md")), "").unwrap();
    }
    // The foot takes two lines in larger text where a shortcut is written out,
    // as in `Ctrl+Shift+F`, and in any text when somebody chose a long one.
    let long = "ctrl-alt-shift-f8 ctrl-alt-shift-f9 ctrl-alt-shift-f10 ctrl-alt-shift-f11";
    let mut lines = Vec::new();
    for (ui_font_size, search) in [
        (13., None),
        (16., None),
        (20., None),
        (13., Some(long)),
        (20., Some(long)),
    ] {
        let mut settings = Settings {
            ui_font_size,
            language: Language::Norwegian,
            ..Default::default()
        };
        if let Some(keys) = search {
            let own = settings.vault_preferences.entry(root.clone()).or_default();
            own.bindings
                .insert("open_project_search".into(), Some(keys.into()));
        }
        start(&settings, cx);
        let open = Open::new(&root, cx);
        for (what, keys) in [("notes", "secondary-p"), ("commands", "secondary-k")] {
            for height in [900., 560., 480., 360.] {
                let drawn = draw(&open, cx);
                drawn.simulate_resize(size(px(720.), px(height)));
                cx.simulate_keystrokes(open.record.window, keys);
                let mut drawn = draw(&open, cx);
                let at = format!("{what} at {ui_font_size} in {height}");
                let foot = drawn.debug_bounds("picker-foot").expect(&at);
                let dialog = drawn.debug_bounds("dialog-0").expect(&at);
                // All of the dialog shows, with its margin, and all of its foot.
                assert!(dialog.top() >= px(15.), "{at}: {dialog:?}");
                assert!(dialog.bottom() <= px(height - 15.), "{at}: {dialog:?}");
                assert!(
                    foot.bottom() <= dialog.bottom(),
                    "{at}: {foot:?} {dialog:?}"
                );
                lines.push(foot.size.height > px(ui_font_size * 3.));
                // The list gets the room that is left.
                if height <= 480. {
                    let room = px(height - 32.) - dialog.size.height;
                    assert!(room < px(6.), "{at}: {dialog:?}");
                }
                cx.simulate_keystrokes(open.record.window, "escape");
            }
        }
        close(open.record.window, cx);
    }
    // Both were seen.
    assert!(!lines[0] && lines.ends_with(&[true]), "{lines:?}");
}

#[gpui_kit::test]
fn the_commands_open_at_the_top_each_time(cx: &mut TestAppContext) {
    let (_folder, root) = vault("# Plan\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    let shown = |cx: &mut TestAppContext| {
        frames(&open, cx);
        let mut rows = reader.nodes(cx);
        rows.retain(|row| row.is(Role::ListBoxOption));
        let chosen = rows.iter().find(|row| row.selected == Some(true));
        let chosen = chosen.unwrap().name.clone();
        let mut rows: Vec<_> = rows.into_iter().map(|row| row.name).collect();
        rows.sort();
        (chosen, rows)
    };
    keys(&open, "secondary-k", cx);
    let first = shown(cx);
    for _ in 0..30 {
        keys(&open, "down", cx);
    }
    assert_ne!(shown(cx), first);
    keys(&open, "escape", cx);
    keys(&open, "secondary-k", cx);
    assert_eq!(shown(cx), first);
    // What was written goes along from the other list.
    keys(&open, "escape", cx);
    keys(&open, "secondary-p", cx);
    cx.simulate_input(window, "typewriter");
    keys(&open, "secondary-k", cx);
    let (chosen, rows) = shown(cx);
    assert!(rows.len() < first.1.len(), "{chosen}: {rows:?}");
    assert!(rows.iter().any(|row| row == "Toggle typewriter mode"));
}

type Opens = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

/// Every list to choose from, with its name in both languages.
const LISTS: [(Opens, &str, &str); 5] = [
    (
        |ws, window, cx| ws.open_quick_for(String::new(), window, cx),
        "Files and folders",
        "Filer og mapper",
    ),
    (
        |ws, window, cx| ws.open_palette(window, cx),
        "Command palette",
        "Kommandopalett",
    ),
    (
        |ws, window, cx| ws.open_tools_for(None, window, cx),
        "Tools",
        "Verktøy",
    ),
    (
        |ws, window, cx| {
            let folder = ws.vault.read(cx).root.clone().unwrap();
            ws.open_siblings(folder, window, cx)
        },
        "Folder contents",
        "Innhold i mappen",
    ),
    (
        |ws, window, cx| {
            let root = ws.vault.read(cx).root.clone().unwrap();
            let to = PathPicker::InboxDestination(root.join("Note.md"));
            ws.open_path_switcher(vec![root.clone()], root, to, window, cx)
        },
        "Move from Inbox",
        "Flytt fra innboksen",
    ),
];

#[gpui_kit::test]
fn a_list_to_choose_from_has_a_name(cx: &mut TestAppContext) {
    for language in [Language::English, Language::Norwegian] {
        let (_folder, root) = vault("# Plan\n");
        let settings = Settings {
            language,
            ..Default::default()
        };
        start(&settings, cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        for (choose, english, norwegian) in LISTS {
            open.update(cx, choose);
            frames(&open, cx);
            let reader = ScreenReader::start(window, cx);
            reader.one(Role::Dialog, language.text(english, norwegian), cx);
            assert!(reader.focus(cx).is(Role::TextInput));
            keys(&open, "escape", cx);
        }
        close(window, cx);
    }
}

#[gpui_kit::test]
fn the_start_page_has_a_name_where_the_keyboard_is(cx: &mut TestAppContext) {
    for language in LANGUAGES {
        let settings = Settings {
            language,
            ..Default::default()
        };
        start(&settings, cx);
        let name = language.text("Start page", "Startside");
        let window = crate::headless::open_window(Vec::new(), cx).window;
        let reader = ScreenReader::start(window, cx);
        let place = reader.focus(cx);
        assert!(place.is(Role::Group) && place.name == name, "{place:?}");
        close(window, cx);

        // It is the same page when the vault is closed.
        let (_folder, root) = vault("Text.\n");
        let open = Open::new(&root, cx);
        let reader = ScreenReader::start(open.record.window, cx);
        assert!(reader.focus(cx).name != name);
        assert!(open.update(cx, |ws, window, cx| ws.close_vault(window, cx)));
        frames(&open, cx);
        assert_eq!(reader.focus(cx).name, name);
        close(open.record.window, cx);
    }
}

/// As from the file manager, with a note to open.
fn open_from_outside(open: &Open, note: &Path, cx: &mut TestAppContext) {
    let notes = vec![note.to_path_buf()];
    in_turn(cx, async |cx| {
        crate::windows::open_paths_checked(notes, cx).await
    })
    .unwrap();
    frames(open, cx);
}

/// Whether a dialog is up, and the note in front.
fn in_front(open: &Open, cx: &mut TestAppContext) -> (bool, String) {
    open.update(cx, |ws, window, cx| {
        let note = ws.active_doc().unwrap().read(cx);
        let text = note.editor.read(cx).value().to_string();
        (window.has_active_dialog(cx), text)
    })
}

#[gpui_kit::test]
fn a_note_from_outside_takes_the_place_of_a_list_to_choose_from(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One.\n");
    std::fs::write(root.join("Next.md"), "Two.\n").unwrap();
    start(&in_view(ViewMode::Live), cx);
    for (choose, name, _) in LISTS {
        let open = Open::new(&root, cx);
        frames(&open, cx);
        open.update(cx, choose);
        frames(&open, cx);
        // One that is not there is no choice.
        let missing = vec![root.join("Missing.md")];
        let opened = in_turn(cx, async |cx| {
            crate::windows::open_paths_checked(missing, cx).await
        });
        assert!(opened.is_err());
        assert_eq!(in_front(&open, cx), (true, "One.\n".into()), "{name}");
        open_from_outside(&open, &root.join("Next.md"), cx);
        assert_eq!(in_front(&open, cx), (false, "Two.\n".into()), "{name}");
        let reader = ScreenReader::start(open.record.window, cx);
        assert_eq!(reader.names(Role::Dialog, cx), [""; 0], "{name}");
        keys(&open, "x", cx);
        assert_eq!(in_front(&open, cx), (false, "xTwo.\n".into()), "{name}");
        keys(&open, "secondary-z", cx);
        close(open.record.window, cx);
    }
}

#[gpui_kit::test]
fn a_note_from_outside_leaves_a_dialog_the_keyboard(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One.\n");
    std::fs::write(root.join("Next.md"), "Two.\n").unwrap();
    start(&in_view(ViewMode::Live), cx);
    let next = root.join("Next.md");
    for (ends, unsaved) in [("enter", false), ("enter", true), ("escape", false)] {
        let mut open = Open::new(&root, cx);
        if unsaved {
            open.update(cx, |ws, window, cx| {
                ws.attach_document(Default::default(), false, window, cx)
            });
            open = Open::of(open.record, cx);
            open.type_text("One.\n", cx);
        }
        frames(&open, cx);
        open.update(cx, |ws, window, cx| ws.show_add_property_dialog(window, cx));
        frames(&open, cx);
        cx.simulate_input(open.record.window, "sta");
        open_from_outside(&open, &next, cx);
        assert_eq!(in_front(&open, cx), (true, "Two.\n".into()));
        cx.simulate_input(open.record.window, "tus");
        keys(&open, "tab", cx);
        cx.simulate_input(open.record.window, "done");
        keys(&open, ends, cx);
        // It goes where it was asked for.
        let now = match ends {
            "enter" => "---\nstatus: done\n---\n\nOne.\n",
            _ => "One.\n",
        };
        assert_eq!(open.text(cx), now, "{ends}, {unsaved}");
        let front = if unsaved { now } else { "Two.\n" };
        assert_eq!(in_front(&open, cx), (false, front.into()));
        if !unsaved {
            keys(&open, "x", cx);
            assert_eq!(in_front(&open, cx), (false, "xTwo.\n".into()));
            keys(&open, "secondary-z", cx);
        }
        open.update(cx, |ws, _, cx| ws.save_all(cx).err());
        close(open.record.window, cx);
        std::fs::write(root.join("Note.md"), "One.\n").unwrap();
        std::fs::write(&next, "Two.\n").unwrap();
    }
}

/// The question a link raises comes in front of a list, and the list is still
/// there when it has been answered.
#[gpui_kit::test]
fn a_link_that_writes_leaves_a_list_the_keyboard(cx: &mut TestAppContext) {
    let (_folder, root) = vault("One.\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |ws, window, cx| ws.open_palette(window, cx));
    frames(&open, cx);
    ask_to_append(&open, &root.join("Note.md"), "More.", cx);
    let button = draw(&open, cx).debug_bounds("confirm-cli-write").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(60));
    draw(&open, cx).simulate_click(button.center(), Default::default());
    frames(&open, cx);
    assert_eq!(in_front(&open, cx), (true, "One.\nMore.".into()));
    let reader = ScreenReader::start(open.record.window, cx);
    assert!(reader.focus(cx).is(Role::TextInput));
    keys(&open, "escape", cx);
    assert!(!in_front(&open, cx).0);
}

#[gpui_kit::test]
fn the_hint_in_the_search_of_a_database_shows_whole_in_larger_text(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    std::fs::write(root.join("Fleet.base"), "views:\n  - type: table\n").unwrap();
    for ui_font_size in [13., 16., 20.] {
        for (language, hint) in [
            (Language::English, "Search or prop=value"),
            (Language::Norwegian, "Søk eller felt=verdi"),
        ] {
            let settings = Settings {
                language,
                ui_font_size,
                ..Default::default()
            };
            start(&settings, cx);
            let open = Open::with(&root, "Fleet.base", cx);
            let mut drawn = draw(&open, cx);
            let field = drawn.debug_bounds("base-search").unwrap().size.width;
            let hint = drawn.update(|window, _| {
                let run = window.text_style().to_run(hint.len());
                let size = window.rem_size() * 0.875;
                let line = window
                    .text_system()
                    .shape_line(hint.into(), size, &[run], None);
                // The field has a border and 10 px at both ends.
                line.width + px(22.)
            });
            assert!(field >= hint, "{field} for {hint} at {ui_font_size}");
            close(open.record.window, cx);
        }
    }
}

const LANGUAGES: [Language; 2] = [Language::English, Language::Norwegian];

/// The app with this language and size of text, in a window `width` wide.
fn sized(
    root: &Path,
    language: Language,
    ui_font_size: f32,
    width: f32,
    cx: &mut TestAppContext,
) -> Open {
    let settings = Settings {
        language,
        ui_font_size,
        ..Default::default()
    };
    start(&settings, cx);
    let open = Open::new(root, cx);
    draw(&open, cx).simulate_resize(size(px(width), px(900.)));
    draw(&open, cx);
    open
}

#[gpui_kit::test]
fn the_month_leaves_room_for_the_buttons_beside_it(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let buttons = [
        "cal-nav-0",
        "cal-nav-2",
        "cal-reset-month",
        "cal-open-today",
    ];
    // The last number is how short the name may be: whole, `nov 2020` or `nov`.
    // The sidebar is as narrow as it gets in a window of 900.
    for (text, width, short) in [
        (13., 1200., 0),
        (13., 900., 1),
        (16., 1200., 1),
        (16., 900., 2),
    ] {
        for language in LANGUAGES {
            let open = sized(&root, language, text, width, cx);
            for month in 1..=12 {
                open.update(cx, |ws, _, cx| {
                    ws.cal_month = (2020, month);
                    cx.notify();
                });
                let first = chrono::NaiveDate::from_ymd_opt(2020, month, 1).unwrap();
                let names = crate::date_phrase::calendar_months(first, language);
                let at = format!("{} at {text} in {width}", names[0]);
                let mut drawn = draw(&open, cx);
                let pane = drawn.debug_bounds("calendar").unwrap();
                let mut left = drawn.debug_bounds("cal-toggle").unwrap().right();
                for button in buttons {
                    let bounds = drawn.debug_bounds(button).unwrap();
                    assert!(bounds.left() >= left, "{button}, {at}: {bounds:?}");
                    assert!(bounds.right() < pane.right(), "{button}, {at}: {bounds:?}");
                    left = bounds.right();
                }
                let (name, bounds) = (names[..=short].iter())
                    .find_map(|name| {
                        let bounds = drawn.debug_bounds(format!("month-{name}").leak())?;
                        Some((name, bounds))
                    })
                    .expect(&at);
                let whole = drawn.update(|window, _| {
                    let run = window.text_style().to_run(name.len());
                    let line = window.text_system().shape_line(
                        name.into(),
                        window.rem_size() - px(1.),
                        &[run],
                        None,
                    );
                    line.width
                });
                assert!(bounds.size.width >= whole, "{at}: {bounds:?}, {whole}");
            }
            close(open.record.window, cx);
        }
    }
}

#[gpui_kit::test]
fn the_button_for_the_note_of_today_works_from_another_month(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let open = sized(&root, Language::Norwegian, 13., 900., cx);
    let window = open.record.window;
    let click = |name: &'static str, cx: &mut TestAppContext| {
        let mut drawn = draw(&open, cx);
        let button = drawn.debug_bounds(name).expect(name).center();
        drawn.simulate_click(button, Default::default());
        draw(&open, cx);
    };
    click("cal-nav-0", cx);
    // The ring of the keyboard takes no room from the name.
    let toggle = draw(&open, cx).debug_bounds("cal-toggle");
    let reader = ScreenReader::start(window, cx);
    for _ in 0..80 {
        press(window, "tab", cx);
        if reader.focus(cx).name.starts_with("Kalender") {
            break;
        }
    }
    // Windows reads whether it is folded by itself.
    let name = match cfg!(windows) {
        true => "Kalender",
        false => "Kalender · utvidet",
    };
    assert_eq!(reader.focus(cx).name, name);
    assert_eq!(draw(&open, cx).debug_bounds("cal-toggle"), toggle);
    click("cal-open-today", cx);
    open.workspace.read_with(cx, |ws, cx| {
        let today = chrono::Local::now().date_naive();
        let note = ws.period_path(crate::settings::Period::Day, today, cx);
        assert!(note.is_some());
        assert_eq!(ws.active_document_path(cx), note);
    });
}

#[gpui_kit::test]
fn the_choices_of_the_graph_stay_in_their_panel(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    for text in [13., 16., 20.] {
        for language in LANGUAGES {
            let open = sized(&root, language, text, 1100., cx);
            open.update(cx, |_, window, cx| {
                window.dispatch_action(Box::new(crate::actions::OpenGraph), cx)
            });
            let mut drawn = draw(&open, cx);
            let button = drawn.debug_bounds("graph-options-button").unwrap();
            drawn.simulate_click(button.center(), Default::default());
            let mut drawn = draw(&open, cx);
            let panel = drawn.debug_bounds("graph-options").unwrap();
            for (en, nb) in [
                ("Colour by", "Farge etter"),
                ("Notes without links", "Notater uten lenker"),
                ("Notes not written yet", "Notater som ikke er skrevet"),
                ("Images", "Bilder"),
            ] {
                let label = language.text(en, nb);
                let at = format!("{label} at {text}");
                let mut bounds = |part| drawn.debug_bounds(format!("{part}:{label}").leak());
                let (name, control) = (bounds("text").unwrap(), bounds("control").unwrap());
                assert!(name.right() <= control.left(), "{at}: {name:?} {control:?}");
                // The letters of a test are wider than those of the app.
                let end = panel.right() + px(2.);
                assert!(control.right() <= end, "{at}: {control:?} {panel:?}");
            }
            close(open.record.window, cx);
        }
    }
}

#[gpui_kit::test]
fn the_filter_of_the_tasks_has_room_for_its_hint_in_larger_text(cx: &mut TestAppContext) {
    let (_folder, root) = vault("- [ ] Rope\n");
    for (language, hint) in [
        (Language::English, "Filter by task, note or priority…"),
        (
            Language::Norwegian,
            "Filtrer etter oppgave, notat eller prioritet…",
        ),
    ] {
        for text in [13., 16.] {
            let open = sized(&root, language, text, 1200., cx);
            open.update(cx, |ws, window, cx| ws.show_agenda(window, cx));
            let mut drawn = draw(&open, cx);
            let field = drawn.debug_bounds("agenda-search").unwrap().size.width;
            let hint = drawn.update(|window, _| {
                let run = window.text_style().to_run(hint.len());
                let size = window.rem_size() * 0.875;
                let line = (window.text_system()).shape_line(hint.into(), size, &[run], None);
                line.width
            });
            // A border and 10 px at both ends, the icon and a gap.
            let needs = hint + px(22. + 1.375 * text);
            assert!(field > needs - px(1.), "{field} for {needs} at {text}");
            // It keeps its place beside the choices when it has the room.
            if needs <= px(280.) {
                assert_eq!(field, px(280.), "{language:?} at {text}");
            }
            close(open.record.window, cx);
        }
    }
}

/// Another program gives the vault a card that stays.
fn problem(open: &Open, cx: &mut TestAppContext) {
    open.update(cx, |ws, _, cx| ws.note_problem("Could not open it.", cx));
}

#[gpui_kit::test]
fn escape_closes_a_problem_when_nothing_else_wants_the_key(cx: &mut TestAppContext) {
    for view_mode in [ViewMode::Live, ViewMode::Source, ViewMode::Preview] {
        let (_folder, root) = vault("Text.\n");
        start(&in_view(view_mode), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        problem(&open, cx);
        // A list to choose from comes first.
        cx.simulate_keystrokes(window, "secondary-k escape");
        assert!(message(&open, cx).is_some(), "{view_mode:?}");
        // So does the search in the note.
        if view_mode == ViewMode::Source {
            cx.simulate_keystrokes(window, "secondary-f escape");
            assert!(message(&open, cx).is_some());
        }
        cx.simulate_keystrokes(window, "escape");
        assert_eq!(message(&open, cx), None, "{view_mode:?}");

        // A note leaves by itself, and an offer is made once.
        open.update(cx, |ws, _, cx| ws.note_status("Copied.", cx));
        cx.simulate_keystrokes(window, "escape");
        assert!(message(&open, cx).is_some(), "{view_mode:?}");
        open.update(cx, |ws, _, cx| {
            ws.note_offer(None, "Found settings.", "Open", |_, _, _| {}, cx)
        });
        cx.simulate_keystrokes(window, "escape");
        assert!(message(&open, cx).is_some(), "{view_mode:?}");
        assert_eq!(open.text(cx), "Text.\n");
    }
}

#[gpui_kit::test]
fn an_open_block_and_vim_have_escape_before_a_problem(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let live = live(&open, cx);
    open.update(cx, |_, window, cx| {
        live.update(cx, |live, cx| live.focus_block_for_line(1, window, cx))
    });
    problem(&open, cx);
    cx.simulate_keystrokes(window, "escape");
    assert!(message(&open, cx).is_some());
    cx.simulate_keystrokes(window, "escape");
    assert_eq!(message(&open, cx), None);
    close(window, cx);

    let settings = Settings {
        vim_mode: true,
        ..in_view(ViewMode::Source)
    };
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    open.update(cx, |ws, window, cx| ws.refocus(window, cx));
    problem(&open, cx);
    // Insert, a count, an operator and a selection each take one.
    for keys in ["i escape", "2 escape", "d escape", "v escape"] {
        cx.simulate_keystrokes(window, keys);
        assert!(message(&open, cx).is_some(), "{keys}");
    }
    cx.simulate_keystrokes(window, "escape");
    assert_eq!(message(&open, cx), None);
    assert_eq!(open.text(cx), "Text.\n");
}

#[gpui_kit::test]
fn escape_leaves_the_only_copy_of_what_was_not_saved(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |ws, _, cx| ws.note_lost_words("Not saved: “one”.", cx));
    cx.simulate_keystrokes(open.record.window, "escape escape");
    assert_eq!(message(&open, cx).as_deref(), Some("Not saved: “one”."));
}

#[gpui_kit::test]
fn the_arrows_home_and_end_move_between_the_open_notes(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    for name in ["Bow.md", "Mast.md", "Stern.md"] {
        std::fs::write(root.join(name), "Text.\n").unwrap();
        open.update(cx, |ws, window, cx| {
            ws.open_document_new_tab(root.join(name), window, cx)
        });
    }
    draw(&open, cx);
    let at = |cx: &mut TestAppContext| {
        let focus = ScreenReader::start(window, cx).focus(cx);
        assert_eq!(focus.role, "Tab");
        focus.name
    };
    open.update(cx, |ws, window, cx| {
        ws.docs[0].tab.clone().focus(window, cx)
    });
    assert_eq!(at(cx), "Note");
    for (keys, name) in [
        ("right", "Bow"),
        ("right right", "Stern"),
        ("right", "Note"),
        ("left", "Stern"),
        ("home", "Note"),
        ("end", "Stern"),
        ("left", "Mast"),
        // These are for other things.
        ("up", "Mast"),
        ("shift-left", "Mast"),
        // From the button that closes it to the next note.
        ("tab right", "Stern"),
        ("left", "Mast"),
    ] {
        press(window, keys, cx);
        assert_eq!(at(cx), name, "{keys}");
    }
    // Nothing opens on the way.
    let shown = |cx: &mut TestAppContext| {
        let path = open
            .workspace
            .read_with(cx, |ws, cx| ws.active_document_path(cx));
        path.unwrap().file_name().unwrap().to_owned()
    };
    assert_eq!(shown(cx), "Stern.md");
    press(window, "enter", cx);
    assert_eq!(shown(cx), "Mast.md");
}

/// A note in Live as the file list opens it, in a window with room for 60
/// letters in a row and 12 rows or so.
fn at_rest(note: &str, cx: &mut TestAppContext) -> (tempfile::TempDir, Open) {
    let (folder, root) = vault(note);
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |ws, window, cx| ws.refocus(window, cx));
    draw(&open, cx);
    let reader = ScreenReader::start(open.record.window, cx);
    assert_eq!(reader.focus(cx).name, "Note");
    (folder, open)
}

/// Each key, and what it leads to, until it has been drawn.
fn keys(open: &Open, keys: &'static str, cx: &mut TestAppContext) {
    for key in keys.split(' ') {
        cx.simulate_keystrokes(open.record.window, key);
        frames(open, cx);
    }
}

#[gpui_kit::test]
fn the_keyboard_gets_into_a_note_that_was_just_opened(cx: &mut TestAppContext) {
    const PROPERTIES: &str = "---\ntags: [a]\n---\n";
    const NOTE: &str = "# Plan\n\nFirst.\n\n- Bread\n- Milk\n";
    for above in ["", PROPERTIES] {
        for (typed, now) in [
            ("x", "# xPlan\n\nFirst.\n\n- Bread\n- Milk\n"),
            ("enter x", "# xPlan\n\nFirst.\n\n- Bread\n- Milk\n"),
            ("down x", "# xPlan\n\nFirst.\n\n- Bread\n- Milk\n"),
            ("up x", "# Plan\n\nFirst.\n\n- Bread\n- Milkx\n"),
            // A letter that needs more than one key, and the next one.
            ("e->é n->n", "# énPlan\n\nFirst.\n\n- Bread\n- Milk\n"),
            // Neither is a letter, and nothing shows where it would go.
            ("space tab", NOTE),
        ] {
            let (_folder, open) = at_rest(&format!("{above}{NOTE}"), cx);
            assert_eq!(open.text(cx), format!("{above}{NOTE}"));
            keys(&open, typed, cx);
            assert_eq!(open.text(cx), format!("{above}{now}"), "{typed}");
            // As many times as there are letters, at most.
            for _ in 0..2 {
                if open.text(cx) != format!("{above}{NOTE}") {
                    undo(&open, cx);
                }
            }
            assert_eq!(open.text(cx), format!("{above}{NOTE}"), "{typed}");
            close(open.record.window, cx);
        }
    }
    // Only properties, and nothing at all.
    for (note, now) in [(PROPERTIES, "---\ntags: [a]\n---\nx"), ("\n", "\nx")] {
        let (_folder, open) = at_rest(note, cx);
        keys(&open, "x", cx);
        assert_eq!(open.text(cx), now, "{note:?}");
        close(open.record.window, cx);
    }
}

#[gpui_kit::test]
fn the_keyboard_goes_on_where_it_was_after_escape(cx: &mut TestAppContext) {
    let note = "One.\n\nTwo.\n\nThree.\n";
    for back in ["x", "enter x", "down x", "up x"] {
        let (_folder, open) = at_rest(note, cx);
        keys(&open, "down down end escape", cx);
        keys(&open, back, cx);
        assert_eq!(open.text(cx), "One.\n\nTwo.x\n\nThree.\n", "{back}");
        close(open.record.window, cx);
    }
    // What was selected is not shown, so a letter does not take its place.
    let (_folder, open) = at_rest(note, cx);
    keys(&open, "down shift-right shift-right escape x", cx);
    assert_eq!(open.text(cx), "Onxe.\n\nTwo.\n\nThree.\n");
}

#[gpui_kit::test]
fn shortcuts_and_a_picture_keep_a_note_at_rest(cx: &mut TestAppContext) {
    let (folder, open) = at_rest("Text.\n", cx);
    keys(&open, "secondary-down alt-up shift-down secondary-s", cx);
    let reader = ScreenReader::start(open.record.window, cx);
    assert_eq!(reader.focus(cx).name, "Note");
    assert_eq!(open.text(cx), "Text.\n");
    let root = folder.path().canonicalize().unwrap();
    image::RgbImage::new(4, 4).save(root.join("a.png")).unwrap();
    close(open.record.window, cx);
    let open = Open::with(&root, "a.png", cx);
    let before = open.text(cx);
    keys(&open, "x enter x down x up x", cx);
    assert_eq!(open.text(cx), before);
}

#[gpui_kit::test]
fn an_accent_that_waits_for_its_letter_opens_the_note(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler as _;
    let (_folder, open) = at_rest("Text.\n", cx);
    let live = live(&open, cx);
    open.update(cx, |_, window, cx| {
        live.update(cx, |live, cx| {
            live.replace_and_mark_text_in_range(None, "´", None, window, cx);
            assert_eq!(live.marked_text_range(window, cx), Some(0..1));
            live.replace_text_in_range(None, "é", window, cx);
        })
    });
    keys(&open, "n", cx);
    assert_eq!(open.text(cx), "énText.\n");
}

/// Where the caret of Live is drawn, and on which row of how many.
fn caret(open: &Open, cx: &mut TestAppContext) -> (Pixels, usize, usize) {
    draw(open, cx);
    let live = live(open, cx);
    let editor = live.read_with(cx, |live, _| live.block_editor().clone());
    editor.read_with(cx, |editor, _| {
        let row = |at: usize| editor.range_to_bounds(&(at..at)).unwrap();
        let (first, last) = (row(0), row(editor.value().len()));
        let (caret, height) = editor.cursor_layout().unwrap();
        let rows = |y: Pixels| ((y - first.center().y) / height).round() as usize;
        (
            caret.left(),
            rows(caret.center().y),
            rows(last.center().y) + 1,
        )
    })
}

#[gpui_kit::test]
fn up_and_down_go_from_block_to_block_in_the_same_column(cx: &mut TestAppContext) {
    let note = "abcdefghij\n\nab\n\n\nklmnopqrst\n\n- uvwxyz\n";
    let (_folder, open) = at_rest(note, cx);
    // Down from the middle, past a short line and an empty one.
    keys(
        &open,
        "down right right right right right down down down X",
        cx,
    );
    let one = note.replace("klmno", "klmnoX");
    assert_eq!(open.text(cx), one);
    // To the text of an item, which begins further in.
    keys(&open, "down", cx);
    let (x, ..) = caret(&open, cx);
    keys(&open, "up", cx);
    assert!((caret(&open, cx).0 - x).abs() < px(8.));
    // Up from there to the first line, and nowhere above it.
    keys(&open, "up up up Y", cx);
    assert_eq!(open.text(cx), one.replace("abcdef", "abcdefY"));
    let last = open.text(cx);
    keys(&open, "down down down down down down down end Z", cx);
    assert_eq!(open.text(cx), last.replace("xyz", "xyzZ"));
}

#[gpui_kit::test]
fn keys_faster_than_the_frames_keep_the_column(cx: &mut TestAppContext) {
    let note = "abcdefghij\n\nklmnopqrst\n\nab\n\nuvwxyzabcd\n";
    for (typed, from, to) in [
        ("down X", "klmno", "klmnoX"),
        ("down down down X", "uvwxy", "uvwxyX"),
        ("down down down up up X", "klmno", "klmnoX"),
        ("down right X", "klmnop", "klmnopX"),
    ] {
        let (_folder, open) = at_rest(note, cx);
        keys(&open, "down right right right right right", cx);
        cx.simulate_keystrokes(open.record.window, typed);
        assert_eq!(open.text(cx), note.replace(from, to), "{typed}");
        frames(&open, cx);
        keys(&open, "Y", cx);
        let on = format!("{to}Y");
        assert_eq!(open.text(cx), note.replace(from, &on), "{typed}");
    }
}

#[gpui_kit::test]
fn up_and_down_go_row_by_row_through_a_long_paragraph(cx: &mut TestAppContext) {
    let long = "word ".repeat(120);
    let note = format!("Above it.\n\n{}\n\nBelow it.\n", long.trim());
    let (_folder, open) = at_rest(&note, cx);
    keys(&open, "down right right right", cx);
    let (x, ..) = caret(&open, cx);
    keys(&open, "down", cx);
    let (at, row, rows) = caret(&open, cx);
    assert!(rows > 3, "{rows}");
    assert_eq!((at, row), (x, 0));
    for next in 1..rows {
        keys(&open, "down", cx);
        assert_eq!(caret(&open, cx).1, next);
    }
    keys(&open, "down", cx);
    assert_eq!(caret(&open, cx), (x, 0, 1));
    // Back up into its last row, not its first.
    keys(&open, "up", cx);
    assert_eq!(caret(&open, cx), (x, rows - 1, rows));
    for next in (0..rows - 1).rev() {
        keys(&open, "up", cx);
        assert_eq!(caret(&open, cx).1, next);
    }
    keys(&open, "up X", cx);
    assert!(open.text(cx).starts_with("AboXve it."), "{}", open.text(cx));
    // From the end of a row that goes on below, the next row comes first.
    keys(&open, "down end down", cx);
    assert_eq!(caret(&open, cx).1, 1);
}

#[gpui_kit::test]
fn the_caret_stays_in_sight_from_block_to_block(cx: &mut TestAppContext) {
    let note: String = (0..60).map(|line| format!("Line {line}.\n\n")).collect();
    let (_folder, open) = at_rest(&note, cx);
    let in_sight = |cx: &mut TestAppContext| {
        draw(&open, cx);
        let live = live(&open, cx);
        live.read_with(cx, |live, cx| {
            let page = live.scroll_handle().bounds();
            let (caret, _) = live.block_editor().read(cx).cursor_layout().unwrap();
            let inside = page.dilate(px(1.));
            assert!(caret.is_contained_within(&inside), "{caret:?} in {page:?}");
        })
    };
    keys(&open, "up", cx);
    in_sight(cx);
    keys(&open, "escape", cx);
    // The first one goes on where the caret was.
    for _ in 0..60 {
        keys(&open, "up", cx);
        in_sight(cx);
    }
    keys(&open, "x", cx);
    assert!(open.text(cx).starts_with("Line 0.x"), "{}", open.text(cx));
    for _ in 0..59 {
        keys(&open, "down", cx);
        in_sight(cx);
    }
    keys(&open, "x", cx);
    assert!(open.text(cx).ends_with("Line 59.x\n\n"));
}

#[gpui_kit::test]
fn a_menu_of_suggestions_has_the_arrows_before_the_next_block(cx: &mut TestAppContext) {
    let (_folder, open) = at_rest("One.\n\nTwo.\n", cx);
    keys(&open, "down end enter", cx);
    let before = open.text(cx);
    cx.simulate_input(open.record.window, "/head");
    frames(&open, cx);
    keys(&open, "down down", cx);
    cx.simulate_input(open.record.window, "x");
    assert!(
        open.text(cx).contains("/headx"),
        "{before:?} {:?}",
        open.text(cx)
    );
}

#[gpui_kit::test]
fn the_keyboard_is_back_on_what_asked_once_it_is_answered(cx: &mut TestAppContext) {
    for mode in [ViewMode::Live, ViewMode::Preview] {
        let (_folder, root) = vault("---\nstatus: a\n---\nText.\n");
        start(&in_view(mode), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        open.update(cx, |ws, window, cx| ws.show_properties(window, cx));
        let has_it = |cx: &mut TestAppContext| ScreenReader::start(window, cx).focus(cx).name;
        for (name, answers) in [("status", &["b"][..]), ("Add property", &["size", "4"])] {
            for _ in 0..90 {
                if has_it(cx) == name {
                    break;
                }
                keys(&open, "tab", cx);
            }
            press(window, "enter", cx);
            frames(&open, cx);
            for (ix, answer) in answers.iter().enumerate() {
                if ix > 0 {
                    keys(&open, "tab", cx);
                }
                cx.simulate_keystrokes(window, "secondary-a");
                cx.simulate_input(window, answer);
            }
            press(window, "enter", cx);
            draw(&open, cx);
            frames(&open, cx);
            assert_eq!(has_it(cx), name, "{mode:?}");
        }
        // The same from where one was as a thought came.
        cx.dispatch_action(window, crate::actions::QuickCapture);
        frames(&open, cx);
        cx.simulate_input(window, "A thought");
        press(window, "enter", cx);
        draw(&open, cx);
        frames(&open, cx);
        assert_eq!(std::fs::read_dir(root.join("Inbox")).unwrap().count(), 1);
        assert_eq!(has_it(cx), "Add property", "{mode:?}");
        let written = "---\nstatus: b\nsize: 4\n---\nText.\n";
        assert_eq!(open.text(cx), written, "{mode:?}");
        close(window, cx);
    }
}

#[gpui_kit::test]
fn the_list_of_files_has_the_keyboard_at_the_open_note(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    std::fs::create_dir(root.join("Trips")).unwrap();
    for name in (0..80).map(|ix| format!("Boat {ix:02}.md")) {
        std::fs::write(root.join(name), "").unwrap();
    }
    for name in ["Trips/North.md", "Trips/South.md"] {
        std::fs::write(root.join(name), "").unwrap();
    }
    start(&in_view(ViewMode::Live), cx);
    let open = Open::with(&root, "Boat 70.md", cx);
    let window = open.record.window;
    let tree = (open.workspace).read_with(cx, |ws, cx| ws.vault.read(cx).tree.clone());
    let at = |cx: &mut TestAppContext| {
        cx.simulate_keystrokes(window, "f6");
        frames(&open, cx);
        cx.update_window(window, |_, window, cx| {
            assert!(tree.focus_handle(cx).is_focused(window));
        })
        .unwrap();
        tree.read_with(cx, |tree, _| {
            tree.selected_item().unwrap().label.to_string()
        })
    };
    let shown = |cx: &mut TestAppContext| {
        let shown = |ws: &mut Workspace, cx: &mut Context<Workspace>| {
            (ws.docs.len(), ws.active_document_path(cx).unwrap())
        };
        open.update(cx, |ws, _, cx| shown(ws, cx))
    };
    let before = shown(cx);
    assert_eq!(at(cx), "Boat 70.md");
    let mut drawn = draw(&open, cx);
    let row = drawn.debug_bounds("tree-Boat 70").expect("it is in sight");
    assert!(row.bottom() < drawn.update(|window, _| window.viewport_size().height));
    // Another F6 stays at the row the arrows went to.
    cx.simulate_keystrokes(window, "down");
    assert_eq!(at(cx), "Boat 71.md");
    // Back from the note, it is at that one again.
    cx.simulate_keystrokes(window, "escape");
    assert_eq!(at(cx), "Boat 70.md");
    assert_eq!(shown(cx), before);
    // A folder that is folded stays that way.
    open.update(cx, |ws, window, cx| {
        ws.open_document(root.join("Trips/South.md"), window, cx)
    });
    cx.simulate_keystrokes(window, "escape");
    assert_eq!(at(cx), "South.md");
    cx.simulate_keystrokes(window, "up up left escape");
    assert_eq!(at(cx), "Trips");
    assert!(draw(&open, cx).debug_bounds("tree-South").is_none());
}

#[gpui_kit::test]
fn a_date_of_a_note_has_the_keyboard_and_a_week_from_monday(cx: &mut TestAppContext) {
    let (_folder, root) = vault("---\ndue: 2026-12-24\n---\nText.\n");
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let mut reader = ScreenReader::start(window, cx);
    open.update(cx, |ws, window, cx| {
        window.activate_window();
        ws.edit_active_property("due".into(), "2026-12-24".into(), window, cx)
    });
    draw(&open, cx);
    let field = reader.focus(cx);
    assert!(field.is(Role::ComboBox), "{field:?}");
    assert_eq!(field.name, "due");
    // The title is said, as the field has the keyboard.
    assert_eq!(reader.said(cx), ["Edit due"]);
    press(window, "enter", cx);
    let mut drawn = draw(&open, cx);
    // A day in the first column of the calendar under it.
    let field = drawn.debug_bounds("date-field").unwrap();
    let day = field.bottom_left() + point(px(44.), px(150.));
    drawn.simulate_click(day, Default::default());
    let text = open.text(cx);
    let due = text.lines().nth(1).unwrap().trim_start_matches("due: ");
    let due: chrono::NaiveDate = due.trim_matches('"').parse().expect(&text);
    assert_eq!(due.weekday(), chrono::Weekday::Mon, "{due}");
}

#[gpui_kit::test]
fn nothing_moves_when_the_keyboard_or_a_click_reaches_the_title(cx: &mut TestAppContext) {
    let title = ("Edit title", "live-inline-title", "live-title-text");
    let notes = [
        (
            "First.\n\nLast.\n",
            "live-block-0",
            ("Add property", "add-property", "add-property-text"),
        ),
        (
            "\n",
            "live-starter-text",
            ("Start writing", "live-empty-starter", "live-starter-text"),
        ),
    ];
    for (margin, (note, first, row)) in [None, Some(0.), Some(60.)]
        .map(|margin| notes.map(|note| (margin, note)))
        .concat()
    {
        let (_folder, root) = vault(note);
        let mut settings = in_view(ViewMode::Live);
        settings.typography.page_margin = margin;
        start(&settings, cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        open.update(cx, |_, window, _| window.activate_window());
        // The page is no wider than its column.
        cx.simulate_window_resize(window, size(px(800.), px(700.)));
        let below = |cx: &mut TestAppContext| draw(&open, cx).debug_bounds(first).unwrap();
        let first = below(cx);
        for (name, ring, text) in [row, title] {
            let before = draw(&open, cx).debug_bounds(text).unwrap();
            for _ in 0..90 {
                if ScreenReader::start(window, cx).focus(cx).name == name {
                    break;
                }
                keys(&open, "tab", cx);
            }
            assert_eq!(ScreenReader::start(window, cx).focus(cx).name, name);
            assert_eq!(below(cx), first, "{margin:?} {name}");
            let mut drawn = draw(&open, cx);
            let text = drawn.debug_bounds(text).unwrap();
            assert_eq!(text, before, "{margin:?} {name}");
            // The ring is whole, and beside the text when the page has room.
            let ring = drawn.debug_bounds(ring).unwrap();
            let page = live(&open, cx).read_with(cx, |live, _| live.scroll_handle().bounds());
            let whole = ring.is_contained_within(&page.dilate(px(0.5)));
            assert!(whole, "{ring:?} in {page:?}");
            let room = if margin == Some(0.) { 0. } else { 4. };
            assert!(text.left() - ring.left() >= px(room), "{margin:?} {name}");
            assert!(ring.right() - text.right() >= px(room), "{margin:?} {name}");
        }
        let mut drawn = draw(&open, cx);
        let title = drawn.debug_bounds("live-title-text").unwrap();
        drawn.simulate_click(title.center(), Default::default());
        assert_eq!(below(cx), first, "{margin:?} a click");
        let live = live(&open, cx);
        let field = live.read_with(cx, |live, _| live.title_input().clone());
        assert!(open.update(cx, |_, window, cx| field
            .focus_handle(cx)
            .is_focused(window)));
        let typed = field.read_with(cx, |field, _| field.range_to_bounds(&(0..1)).unwrap());
        assert_eq!(typed.left(), title.left(), "{margin:?}");
        assert_eq!(typed.center().y, title.center().y, "{margin:?}");
    }
}

#[gpui_kit::test]
fn the_keyboard_stays_on_what_folds(cx: &mut TestAppContext) {
    let note = "# One\n\nText.\n\n- Item\n  - Inner\n\n# Two\n";
    let (_folder, open) = at_rest(note, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    let click = |place: &'static str, cx: &mut TestAppContext| {
        let mut drawn = draw(&open, cx);
        let at = drawn.debug_bounds(place).unwrap().center();
        drawn.simulate_click(at, Default::default());
        draw(&open, cx);
    };
    let folds = [
        ("Heading on line 1", "fold-1", "folded-1", "live-block-1"),
        ("List item on line 5", "fold-5", "folded-5", "live-block-3"),
    ];
    for (name, button, folded, inside) in folds {
        for _ in 0..90 {
            if reader.focus(cx).name.starts_with(name) {
                break;
            }
            keys(&open, "tab", cx);
        }
        // With a key, and the click a screen reader sends to the button.
        for clicks in [false, true] {
            for shows in [false, true] {
                match clicks {
                    true => click(button, cx),
                    false => press(window, "space", cx),
                }
                let block = draw(&open, cx).debug_bounds(inside);
                assert_eq!(block.is_some(), shows, "{name} {clicks}");
                let focus = reader.focus(cx).name;
                assert!(focus.starts_with(name), "{shows} {clicks}: {focus}");
            }
        }
        // The number beside what is folded shows it again, and goes away.
        for (on_number, clicks) in [(true, false), (true, true), (false, true)] {
            press(window, "space", cx);
            let number = draw(&open, cx).debug_bounds(folded);
            if on_number {
                keys(&open, "tab", cx);
                assert_eq!(reader.focus(cx).name, "Show folded blocks");
                assert_eq!(draw(&open, cx).debug_bounds(folded), number);
            }
            match clicks {
                true => click(folded, cx),
                false => press(window, "space", cx),
            }
            assert!(draw(&open, cx).debug_bounds(inside).is_some());
            let focus = reader.focus(cx).name;
            assert!(focus.starts_with(name), "{on_number} {clicks}: {focus}");
        }
    }
    // A click on the number leaves someone who writes in the text.
    for (_, button, folded, inside) in folds {
        click(button, cx);
        click("live-block-4", cx);
        keys(&open, "end a", cx);
        click(folded, cx);
        assert!(draw(&open, cx).debug_bounds(inside).is_some());
        keys(&open, "b", cx);
    }
    assert_eq!(open.text(cx), format!("{}abab\n", note.trim_end()));
    // An open block closes, and the page has the keyboard.
    click("live-block-1", cx);
    assert!(!reader.focus(cx).is(Role::Group));
    click("fold-1", cx);
    assert!(reader.focus(cx).is(Role::Group));
}

#[gpui_kit::test]
fn a_new_name_from_the_title_leaves_the_keyboard_there(cx: &mut TestAppContext) {
    for mode in [ViewMode::Live, ViewMode::Source, ViewMode::Preview] {
        let (_folder, root) = vault("Text.\n");
        start(&in_view(mode), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        for (old, new) in [("Note", "Boat"), ("Boat", "Trip/Ship")] {
            let mut drawn = draw(&open, cx);
            let title = drawn.debug_bounds("crumb-name").unwrap().center();
            drawn.simulate_click(title, Default::default());
            frames(&open, cx);
            cx.simulate_keystrokes(window, "secondary-a");
            cx.simulate_input(window, new);
            press(window, "enter", cx);
            draw(&open, cx);
            frames(&open, cx);
            assert!(!root.join(format!("{old}.md")).exists());
            let focus = ScreenReader::start(window, cx).focus(cx);
            let name = new.rsplit('/').next().unwrap();
            assert_eq!(focus.name, format!("Rename {name}"), "{mode:?}");
            press(window, "tab", cx);
            assert_eq!(open.text(cx), "Text.\n", "{mode:?}");
        }
        close(window, cx);
    }
}

#[gpui_kit::test]
fn a_form_begins_with_its_first_field_or_choice(cx: &mut TestAppContext) {
    let (_folder, root) = vault("---\nstatus: open\n---\nText.\n");
    std::fs::write(root.join("Plain.md"), "Text.\n").unwrap();
    std::fs::create_dir(root.join("Templates")).unwrap();
    std::fs::write(root.join("Templates/Boat.md"), "# Hull\n").unwrap();
    start(&in_view(ViewMode::Source), cx);
    for (note, id, title, name) in [
        (
            "Note.md",
            "edit_properties",
            "Properties",
            "Property name 1",
        ),
        ("Plain.md", "edit_properties", "Properties", "Add property"),
        (
            "Note.md",
            "insert_template",
            "Insert template",
            "Boat · Hull",
        ),
        ("Note.md", "export_html", "Export", "HTML"),
        ("Note.md", "export_docx", "Export", "Word"),
        ("Note.md", "export_site", "Export", "Website"),
        ("Plain.md", "open_page_history", "Page history", "Today "),
        // Nothing to choose from yet.
        (
            "Note.md",
            "open_page_history",
            "Page history",
            "Page history",
        ),
    ] {
        let open = Open::with(&root, note, cx);
        let window = open.record.window;
        open.update(cx, |ws, window, cx| {
            window.activate_window();
            ws.refocus(window, cx);
        });
        if name == "Today " {
            cx.simulate_input(window, "New. ");
            cx.simulate_keystrokes(window, "secondary-s");
        }
        let mut reader = ScreenReader::start(window, cx);
        let id = id.into();
        cx.dispatch_action(window, crate::actions::RunPaletteCommand { id });
        frames(&open, cx);
        let focus = reader.focus(cx);
        assert!(focus.name.starts_with(name), "{name}: {focus:?}");
        // The title is said, unless it has the keyboard and is read for that.
        let said = reader.said(cx).iter().any(|said| said == title);
        assert_eq!(said, name != title, "{name}");
        close(window, cx);
    }
    let card = serde_json::json!({
        "id": "0", "type": "link", "url": "https://example.com",
        "x": 0, "y": 0, "width": 300, "height": 120,
    });
    let board = serde_json::json!({ "nodes": [card], "edges": [] });
    let board = Board::open(&root, "Board.canvas", &board, cx);
    let window = board.record.window;
    let card = board.card(0, cx).center();
    let mut drawn = VisualTestContext::from_window(window, cx);
    drawn.simulate_mouse_down(card, MouseButton::Right, Default::default());
    drawn.simulate_mouse_up(card, MouseButton::Right, Default::default());
    drawn.simulate_keystrokes("down enter");
    // The menu has to go first.
    drawn.update(|window, cx| window.simulate_next_frame(cx));
    drawn.run_until_parked();
    assert_eq!(ScreenReader::start(window, cx).focus(cx).name, "URL");
}

#[gpui_kit::test]
fn return_takes_the_row_or_the_format_that_has_the_keyboard(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let (_other_folder, other) = vault("Other.\n");
    let settings = Settings {
        recent_vaults: vec![other.clone()],
        ..in_view(ViewMode::Source)
    };
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let reader = ScreenReader::start(window, cx);
    let dialog =
        |cx: &mut TestAppContext| open.update(cx, |_, window, cx| window.has_active_dialog(cx));
    open.update(cx, |ws, window, cx| {
        window.activate_window();
        ws.export_note(crate::export::Format::Html, window, cx);
    });
    frames(&open, cx);
    // Space on what is chosen chooses it again.
    press(window, "space tab space", cx);
    assert_eq!(reader.focus(cx).name, "Word");
    assert!(dialog(cx) && !cx.did_prompt_for_new_path());
    press(window, "enter", cx);
    assert!(!dialog(cx) && cx.did_prompt_for_new_path());

    open.update(cx, |ws, window, cx| ws.show_recent_vaults(window, cx));
    frames(&open, cx);
    // This one comes first.
    press(window, "tab enter", cx);
    assert!(!dialog(cx));
    let vault = open
        .workspace
        .read_with(cx, |ws, cx| ws.vault.read(cx).root.clone());
    assert_eq!(vault, Some(other));
}
