//! What a screen reader is given in Settings.
use super::*;
use crate::headless::{press, ScreenReader};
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
fn what_a_search_finds_is_said_once(cx: &mut TestAppContext) {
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

    cx.simulate_keystrokes(window, "secondary-a");
    for letter in ["p", "a", "l", "e", "t", "t", "e"] {
        cx.simulate_input(window, letter);
        assert_eq!(reader.said(cx), Vec::<String>::new());
    }
    cx.executor().advance_clock(pause);
    let found = shown.update(cx, |view, _, _| view.nav.results.len());
    assert!(found > 1);
    assert_eq!(reader.said(cx), [format!("{found} results")]);

    // The field over the shortcuts looks for shortcuts alone.
    shown.update(cx, |view, window, cx| {
        view.navigate(Some(Target::Category(Category::Shortcuts)), window, cx);
        view.focus_search(window, cx);
    });
    cx.executor().advance_clock(pause);
    reader.said(cx);
    for letter in ["q", "x", "z"] {
        cx.simulate_input(window, letter);
        assert_eq!(reader.said(cx), Vec::<String>::new());
    }
    cx.executor().advance_clock(pause);
    assert_eq!(reader.said(cx), ["No matching shortcuts"]);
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
        let said = reader.said(cx);
        assert!(
            matches!(&said[..], [why] if why.starts_with("Shortcut conflict between ")),
            "{said:?}"
        );
        reader.redraw(cx);
        assert_eq!(reader.said(cx), Vec::<String>::new());
    }
}

/// Whatever comes of it, the next try is at hand.
#[gpui_kit::test]
fn the_keyboard_is_at_the_shortcut_that_was_changed(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let shortcuts = Some(Target::Category(Category::Shortcuts));
    let shown = Open::new(&root, cx).settings(shortcuts, cx);
    let window = shown.0.window;
    let reader = ScreenReader::start(window, cx);
    let to = |name: &str, cx: &mut TestAppContext| {
        for _ in 0..200 {
            if reader.focus(cx).name == name {
                return;
            }
            cx.simulate_keystrokes(window, "tab");
        }
        panic!("Tab does not reach {name}");
    };
    // The commands beside it are as they were, so only this one has buttons.
    shown.update(cx, |view, _, cx| {
        view.expanded_shortcut = Some("close_tab");
        cx.notify();
    });
    let record = "Record Close tab";
    // Refused, given up, and taken, the last time with the key that presses
    // the button.
    for keys in ["secondary-k", "escape", "secondary-alt-y", "ctrl-alt-enter"] {
        to(record, cx);
        press(window, "space", cx);
        assert_eq!(reader.focus(cx).name, "Press a shortcut…", "{keys}");
        match keys {
            "ctrl-alt-enter" => press(window, keys, cx),
            _ => cx.simulate_keystrokes(window, keys),
        }
        assert_eq!(reader.focus(cx).name, record, "{keys}");
    }
    let shortcut = |cx: &TestAppContext| {
        cx.read(|cx| crate::hotkeys::shortcut_for(cx, Some(&root), "close_tab"))
    };
    assert_eq!(shortcut(cx).as_deref(), Some("ctrl-alt-enter"));
    // A button that goes away with what it did.
    to("Reset Close tab", cx);
    press(window, "enter", cx);
    assert_ne!(shortcut(cx).as_deref(), Some("ctrl-alt-enter"));
    assert_eq!(reader.focus(cx).name, record);
    to("Unbind Close tab", cx);
    press(window, "enter", cx);
    assert_eq!(shortcut(cx), None);
    assert_eq!(reader.focus(cx).name, record);
}

/// The row that is marked as chosen is the place of the keyboard, though the
/// field keeps it.
fn at_chosen(role: Role, reader: &ScreenReader, cx: &mut TestAppContext) -> String {
    let place = reader.focus(cx);
    assert!(place.is(role), "{place:?}");
    assert_eq!(place.selected, Some(true));
    place.name
}

#[gpui_kit::test]
fn the_arrows_are_followed_in_the_search_of_settings(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let shown = Open::new(&root, cx).settings(None, cx);
    let window = shown.0.window;
    let reader = ScreenReader::start(window, cx);
    let at_field = |cx: &mut TestAppContext| {
        assert!(shown.searching(cx));
        let place = reader.focus(cx);
        assert!(place.is(Role::TextInput), "{place:?}");
    };
    at_field(cx);
    // With nothing typed they walk the pages.
    let pages = shown.update(cx, |view, _, _| view.categories());
    let label = |page: Category| page.label(Language::English);
    for &page in pages[1..].iter().chain(&pages[..1]) {
        cx.simulate_keystrokes(window, "down");
        assert_eq!(at_chosen(Role::Tab, &reader, cx), label(page));
    }
    cx.simulate_keystrokes(window, "up");
    let last = label(pages[pages.len() - 1]);
    assert_eq!(at_chosen(Role::Tab, &reader, cx), last);
    cx.simulate_input(window, "s");
    at_field(cx);
    let hits = shown.update(cx, |view, _, _| view.nav.results.clone());
    assert!(hits.len() > 20);
    let name = |hit: Target| hit.label(Language::English);
    let at_hit = |hit: Target, cx: &mut TestAppContext| {
        let place = at_chosen(Role::Button, &reader, cx);
        assert!(place.starts_with(name(hit)), "{place}");
    };
    for &hit in hits[1..].iter().chain(&hits[..1]) {
        cx.simulate_keystrokes(window, "down");
        at_hit(hit, cx);
    }
    cx.simulate_keystrokes(window, "up");
    at_hit(hits[hits.len() - 1], cx);
    for (key, typed) in [("home", ""), ("", "i"), ("", "qxz")] {
        cx.simulate_keystrokes(window, "down");
        at_chosen(Role::Button, &reader, cx);
        cx.simulate_keystrokes(window, key);
        cx.simulate_input(window, typed);
        at_field(cx);
    }
    // Nothing is found.
    cx.simulate_keystrokes(window, "down up");
    at_field(cx);
    // The pages are there again once the field is empty.
    cx.simulate_keystrokes(window, "secondary-a backspace");
    at_field(cx);
    cx.simulate_keystrokes(window, "down");
    at_chosen(Role::Tab, &reader, cx);
    // The results go before the page that is opened takes the keyboard.
    cx.simulate_input(window, "s");
    cx.simulate_keystrokes(window, "down enter");
    at_field(cx);
    frames(window, cx);
    assert!(!shown.searching(cx));
}

/// Another window may take away what the results are about.
#[gpui_kit::test]
fn fewer_results_leave_the_field_the_place_of_the_keyboard(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    let mut settings = Settings::default();
    settings.toolbar_layout.show_developer_tools = true;
    start(&settings, cx);
    let shown = Open::new(&root, cx).settings(None, cx);
    let window = shown.0.window;
    let reader = ScreenReader::start(window, cx);
    cx.simulate_input(window, "terminal");
    let hits = |cx: &mut TestAppContext| shown.update(cx, |view, _, _| view.nav.results.len());
    let before = hits(cx);
    cx.simulate_keystrokes(window, "up");
    at_chosen(Role::Button, &reader, cx);
    shown.set(cx, |s| s.toolbar_layout.show_developer_tools = false);
    assert!(hits(cx) < before);
    assert!(shown.searching(cx));
    let place = reader.focus(cx);
    assert!(place.is(Role::TextInput), "{place:?}");
}

#[gpui_kit::test]
fn the_arrows_are_followed_in_the_theme_gallery(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    // More themes than there is room for.
    let themes = crate::settings::config_dir().join("theme-gallery");
    std::fs::create_dir_all(&themes).unwrap();
    let theme = include_str!("../../../docs/fixtures/theme-gallery/tidepool-v2.json");
    for ix in 10..30 {
        let theme = theme
            .replace("tidepool", &format!("zebra-{ix}"))
            .replace("Tidepool", &format!("Zebra {ix}"));
        std::fs::write(themes.join(format!("{ix}.json")), theme).unwrap();
    }
    let gallery = Some(Target::Setting(Setting::Gallery));
    let shown = Open::new(&root, cx).settings(gallery, cx);
    let window = shown.0.window;
    frames(window, cx);
    let reader = ScreenReader::start(window, cx);
    let at_field = |cx: &mut TestAppContext| {
        let place = reader.focus(cx);
        assert!(place.is(Role::TextInput), "{place:?}");
        assert_eq!(place.name, "Search themes");
    };
    while reader.focus(cx).name != "Search themes" {
        cx.simulate_keystrokes(window, "tab");
    }
    let walk = |key: &str, steps: usize, cx: &mut TestAppContext| {
        let mut names = Vec::new();
        for _ in 0..steps {
            cx.simulate_keystrokes(window, key);
            names.push(at_chosen(Role::Button, &reader, cx));
        }
        names.dedup();
        names
    };
    // It stops at both ends.
    walk("up", 30, cx);
    let down = walk("down", 30, cx);
    assert!(down.last().unwrap().starts_with("Zebra 29"), "{down:?}");
    assert_eq!(down.len(), 22);
    let up = walk("up", 30, cx);
    assert!(up.iter().rev().skip(1).eq(&down[..21]), "{up:?}");
    // The palette is tried on, also the next one.
    press(window, "enter", cx);
    at_chosen(Role::Button, &reader, cx);
    walk("down", 2, cx);
    for (key, typed) in [("home", ""), ("", "zebra"), ("", "qxz")] {
        walk("down", 1, cx);
        cx.simulate_keystrokes(window, key);
        cx.simulate_input(window, typed);
        at_field(cx);
    }
    // Nothing is found.
    cx.simulate_keystrokes(window, "down up");
    at_field(cx);
    cx.simulate_keystrokes(window, "secondary-a backspace");
    at_field(cx);
    // A filter leaves other cards, and the arrows go on among them.
    walk("down", 5, cx);
    while reader.focus(cx).name != "Appearance · Night" {
        cx.simulate_keystrokes(window, "tab");
    }
    cx.simulate_keystrokes(window, "enter");
    while reader.focus(cx).name != "Search themes" {
        cx.simulate_keystrokes(window, "shift-tab");
    }
    at_field(cx);
    walk("down", 1, cx);
}

#[gpui_kit::test]
fn the_arrows_are_followed_in_a_list_of_values(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let shown = Open::new(&root, cx).settings(None, cx);
    let window = shown.0.window;
    let reader = ScreenReader::start(window, cx);
    // Two lists of the same sizes, with more of them than there is room for.
    // The first has the keyboard itself, the other a field that keeps it.
    for (page, name, field) in [
        (
            Target::Category(Category::Typography),
            "Note text size",
            false,
        ),
        (
            Target::Setting(Setting::WritingTypography),
            "Prose size (px)",
            true,
        ),
    ] {
        shown.update(cx, |view, window, cx| view.navigate(Some(page), window, cx));
        frames(window, cx);
        while reader.focus(cx).name != name {
            cx.simulate_keystrokes(window, "tab");
        }
        let closed = reader.focus(cx);
        assert!(closed.is(Role::ComboBox), "{closed:?}");
        let chosen: u32 = closed.value.as_ref().unwrap().parse().unwrap();
        let at = |size: u32, cx: &mut TestAppContext| {
            let place = at_chosen(Role::ListItem, &reader, cx);
            assert_eq!(place, size.to_string());
        };
        let at_field = |cx: &mut TestAppContext| {
            let place = reader.focus(cx);
            assert!(place.is(Role::TextInput), "{place:?}");
        };
        cx.simulate_keystrokes(window, "enter");
        if field {
            at_field(cx);
        } else {
            at(chosen, cx);
        }
        for size in (chosen + 1..=28).chain(10..=chosen) {
            cx.simulate_keystrokes(window, "down");
            at(size, cx);
        }
        for size in (10..chosen).rev().chain([28]) {
            cx.simulate_keystrokes(window, "up");
            at(size, cx);
        }
        if field {
            cx.simulate_input(window, "1");
            at_field(cx);
            cx.simulate_keystrokes(window, "down");
            at_chosen(Role::ListItem, &reader, cx);
            cx.simulate_input(window, "x");
            at_field(cx);
            // Nothing is found.
            cx.simulate_keystrokes(window, "down up");
            at_field(cx);
        }
        cx.simulate_keystrokes(window, "escape");
        assert_eq!(reader.focus(cx), closed);
    }
}
