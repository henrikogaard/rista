//! The file dialogs of the system: the ones that never come, and the name
//! that is typed in Save as.
use super::*;
use gpui_kit::KeyUpEvent;

/// The dialog goes away without an answer, as when the desktop cannot show it.
fn never_shown(answer: impl FnOnce()) {
    let gone = std::panic::AssertUnwindSafe(answer);
    assert!(std::panic::catch_unwind(gone).is_err());
}

fn go_away<T>() -> T {
    std::panic::resume_unwind(Box::new(()))
}

#[gpui_kit::test]
fn a_file_dialog_that_does_not_come_says_so(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let window = open.record.window;
    let said = |never: bool, new: bool, cx: &mut TestAppContext| {
        open.update(cx, |ws, _, _| ws.clear_notes());
        if new {
            cx.simulate_keystrokes(window, "secondary-shift-s");
            assert!(cx.did_prompt_for_new_path());
            match never {
                true => never_shown(|| cx.simulate_new_path_selection(|_| go_away())),
                false => cx.simulate_new_path_selection(|_| None),
            }
        } else {
            cx.simulate_keystrokes(window, "secondary-shift-o");
            assert!(cx.did_prompt_for_paths());
            match never {
                true => never_shown(|| cx.simulate_path_prompt_response(|_| go_away())),
                false => cx.simulate_path_prompt_response(|_| None),
            }
        }
        cx.run_until_parked();
        message(&open, cx)
    };
    for new in [false, true] {
        assert_eq!(said(false, new, cx), None, "cancelled");
        let words = said(true, new, cx).unwrap();
        assert!(
            words.starts_with("Rísta could not show the file dialog."),
            "{words}"
        );
    }
}

/// The workspace says things behind a dialog, where nobody sees them.
#[gpui_kit::test]
fn a_form_that_cannot_ask_for_a_file_says_so_in_front(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |_, window, cx| {
        crate::collection_import::open(Default::default(), Some(&root), window, cx)
    });
    let window = open.record.window;
    // Past the field to its button, which acts when the key comes up.
    cx.simulate_keystrokes(window, "tab space");
    let keystroke = Keystroke::parse("space").unwrap();
    VisualTestContext::from_window(window, cx).simulate_event(KeyUpEvent { keystroke });
    assert!(cx.did_prompt_for_paths());
    never_shown(|| cx.simulate_path_prompt_response(|_| go_away()));
    cx.run_until_parked();
    let shown = |cx: &mut TestAppContext| {
        let mut drawn = VisualTestContext::from_window(window, cx);
        let words = drawn.debug_bounds("no-file-dialog").is_some();
        (
            words,
            drawn.update(|window, cx| window.has_active_dialog(cx)),
        )
    };
    assert_eq!(shown(cx), (true, true));
    // Closing it leaves the form as it was.
    cx.simulate_keystrokes(window, "escape");
    cx.run_until_parked();
    assert_eq!(shown(cx), (false, true));
}

/// The fields are away while the folder is read.
#[gpui_kit::test]
fn an_import_that_fails_leaves_the_keyboard_in_the_field(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |_, window, cx| {
        crate::collection_import::open(Default::default(), Some(&root), window, cx)
    });
    draw(&open, cx);
    let in_field =
        |cx: &mut TestAppContext| open.update(cx, |_, window, _| crate::app::in_text_field(window));
    assert!(in_field(cx));
    cx.simulate_keystrokes(open.record.window, "x enter");
    // The folder is read on another thread.
    let said = (0..200).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        draw(&open, cx).debug_bounds("import-problem").is_some()
    });
    assert!(said);
    assert!(in_field(cx));
}

/// Save as, with `name` typed in the dialog. What went wrong, if anything.
fn save_as(open: &Open, folder: &Path, name: &str, cx: &mut TestAppContext) -> Option<String> {
    cx.simulate_keystrokes(open.record.window, "secondary-shift-s");
    cx.simulate_new_path_selection(|_| Some(folder.join(name)));
    cx.run_until_parked();
    let said = message(open, cx);
    open.update(cx, |ws, _, _| ws.clear_notes());
    said
}

#[gpui_kit::test]
fn save_as_without_an_ending_adds_the_one_of_the_note(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let written = |name: &str| std::fs::read_to_string(root.join(name));
    std::fs::write(root.join("Taken.md"), "Another note.\n").unwrap();
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.type_text("New. ", cx);
    assert_eq!(save_as(&open, &root, "Copy", cx), None);
    assert_eq!(written("Copy.md").unwrap(), "New. Text.\n");
    assert!(written("Copy").is_err());
    let listed = open.workspace.read_with(cx, |ws, cx| {
        ws.vault.read(cx).notes.contains(&root.join("Copy.md"))
    });
    assert!(listed);

    // The dialog asked about "Taken", so nobody said yes to "Taken.md".
    let said = save_as(&open, &root, "Taken", cx).unwrap();
    assert!(said.starts_with("Taken.md already exists"), "{said}");
    assert_eq!(written("Taken.md").unwrap(), "Another note.\n");
    // It asks about a name with its ending itself.
    assert_eq!(save_as(&open, &root, "Taken.md", cx), None);
    assert_eq!(written("Taken.md").unwrap(), "New. Text.\n");
    // Its own name, too, is there already.
    open.type_text("More. ", cx);
    assert_eq!(save_as(&open, &root, "Taken", cx), None);
    assert!(written("Taken.md").unwrap().contains("More. "));
}

#[gpui_kit::test]
fn save_as_adds_the_ending_of_a_canvas(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let empty = r#"{"nodes":[],"edges":[]}"#;
    std::fs::write(root.join("Board.canvas"), empty).unwrap();
    start(&Settings::default(), cx);
    let open = Open::with(&root, "Board.canvas", cx);
    assert_eq!(save_as(&open, &root, "Plan", cx), None);
    assert!(root.join("Plan.canvas").is_file());
}
