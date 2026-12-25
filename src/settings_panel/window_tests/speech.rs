//! What a screen reader is given in Settings.
use super::*;
use crate::headless::ScreenReader;
use crate::settings::Language;
use gpui_kit::Role;

#[gpui_kit::test]
fn every_page_says_which_it_is_and_what_is_on_it(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    let settings = Settings {
        language: Language::Norwegian,
        ..Default::default()
    };
    start(&settings, cx);
    let shown = Open::new(&root, cx).settings(None, cx);
    let window = shown.0.window;
    let reader = ScreenReader::start(window, cx);
    for &category in Category::ALL {
        let page = Target::Category(category);
        shown.update(cx, |view, window, cx| view.navigate(Some(page), window, cx));
        frames(window, cx);
        reader.one(Role::TabList, "Innstillingssider", cx);
        let label = category.label(Language::Norwegian);
        let open = reader.one(Role::Tab, label, cx);
        assert_eq!(open.selected, Some(true), "{label}");
        // A choice comes after the name of its setting. The pages and the two
        // places a value can be kept have names of their own.
        for tab in reader.nodes(cx).iter().filter(|node| node.is(Role::Tab)) {
            let mut pages = Category::ALL.iter().map(|c| c.label(Language::Norwegian));
            let page = pages.any(|page| page == tab.name);
            let alone = page || tab.name == "Standardvalg";
            assert!(alone || tab.name.contains(" · "), "{label}: {tab:?}");
            assert!(!page || tab.selected == Some(tab.name == label), "{tab:?}");
        }
        assert_eq!(reader.ill_named(cx), [], "{label}");
        let sample = reader.text(cx).contains("Nordkysten");
        assert_eq!(sample, category == Category::Typography, "{label}");
    }
    shown.update(cx, |view, window, cx| {
        view.navigate(Some(Target::Category(Category::General)), window, cx)
    });
    frames(window, cx);
    let choice = reader.one(Role::Tab, "Navigasjonsspråk · Norsk", cx);
    assert_eq!(choice.selected, Some(true));
}

/// The window in front says a message, and the one behind it does not say it
/// again when it comes in front.
#[gpui_kit::test]
fn a_message_is_said_in_one_window(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let shown = open.settings(None, cx);
    let mut settings = ScreenReader::start(shown.0.window, cx);
    let mut workspace = ScreenReader::start(open.window, cx);
    let nothing = Vec::<String>::new();
    type Say = fn(&mut Workspace, &mut Context<Workspace>);
    let messages: [(Say, &str); 2] = [
        (|ws, cx| ws.note_status("Copied", cx), "Copied"),
        (
            |ws, cx| ws.note_problem("Could not save.", cx),
            "Could not save.",
        ),
    ];
    for (say, text) in messages {
        shown.update(cx, |_, window, _| window.activate_window());
        open.update(cx, |ws, _, cx| say(ws, cx));
        assert_eq!(settings.said(cx), [text]);
        assert_eq!(workspace.said(cx), nothing);
        for reader in [&mut settings, &mut workspace] {
            reader.redraw(cx);
            assert_eq!(reader.said(cx), nothing);
        }
        open.update(cx, |_, window, _| window.activate_window());
        assert_eq!(workspace.said(cx), nothing, "{text}");
        assert_eq!(settings.said(cx), nothing, "{text}");
        // It is still there to be read.
        workspace.one(Role::Label, text, cx);
    }
}

#[gpui_kit::test]
fn a_search_without_an_answer_is_said_once(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let shown = Open::new(&root, cx).settings(None, cx);
    let window = shown.0.window;
    let mut reader = ScreenReader::start(window, cx);
    assert!(shown.searching(cx));
    for letter in ["q", "x", "z"] {
        cx.simulate_input(window, letter);
        assert_eq!(reader.said(cx), Vec::<String>::new());
    }
    let pause = std::time::Duration::from_secs(1);
    cx.executor().advance_clock(pause);
    assert_eq!(
        reader.said(cx),
        ["No matching settings or shortcuts. Try a different search."]
    );
    reader.redraw(cx);
    cx.executor().advance_clock(pause);
    assert_eq!(reader.said(cx), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_shortcut_that_is_taken_is_said_each_time(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let shortcuts = Some(Target::Category(Category::Shortcuts));
    let shown = Open::new(&root, cx).settings(shortcuts, cx);
    let window = shown.0.window;
    let mut reader = ScreenReader::start(window, cx);
    for _ in 0..2 {
        shown.update(cx, |view, window, cx| {
            view.start_hotkey_recording("close_tab".into(), window, cx)
        });
        assert_eq!(reader.focus(cx).name, "Press a shortcut…");
        cx.simulate_keystrokes(window, "secondary-k");
        assert!(shown.searching(cx));
        let said = reader.said(cx);
        assert!(
            matches!(&said[..], [why] if why.starts_with("Shortcut conflict between ")),
            "{said:?}"
        );
        reader.redraw(cx);
        assert_eq!(reader.said(cx), Vec::<String>::new());
    }
}
