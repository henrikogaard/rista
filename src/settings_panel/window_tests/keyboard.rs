//! The keyboard and what assistive technology is told, from a note to a
//! control in Settings and back.
use super::*;
use crate::actions::OpenCommandPalette;
use crate::settings::{Language, ViewMode};
use crate::workspace_design::Density;
use crate::workspace_presets::{Kind, Preset};
use gpui_kit::accesskit::Node;
use gpui_kit::{
    Element as _, IntoElement as _, KeyDownEvent, KeyUpEvent, Keystroke, Render as _, Role,
};

const MODIFIER: &str = if cfg!(target_os = "macos") {
    "cmd"
} else {
    "ctrl"
};

pub(super) fn focused(
    window: AnyWindowHandle,
    cx: &mut TestAppContext,
) -> Option<gpui_kit::FocusHandle> {
    cx.update_window(window, |_, window, cx| window.focused(cx))
        .unwrap()
}

/// Press and let go of a key, as a control under the keyboard needs.
pub(super) fn press(window: AnyWindowHandle, key: &'static str, cx: &mut TestAppContext) {
    let keystroke = Keystroke::parse(key).unwrap();
    let mut cx = VisualTestContext::from_window(window, cx);
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
}

#[gpui_kit::test]
fn settings_have_a_name_of_their_own(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let shown = open.settings(None, cx);
    let named = |cx: &mut TestAppContext| {
        shown.update(cx, |view, window, cx| {
            let root = view.render(window, cx).into_element();
            let mut node = Node::new(root.a11y_role().unwrap());
            root.write_a11y_info(&mut node);
            (node.role(), node.label().map(str::to_owned))
        })
    };
    assert_eq!(named(cx), (Role::Group, Some("Settings – Work".into())));
    shown.set(cx, |s| s.language = Language::Norwegian);
    let title = "Innstillinger – Work";
    assert_eq!(named(cx), (Role::Group, Some(title.into())));
    assert_eq!(shown.title(cx), title);
}

#[gpui_kit::test]
fn tab_goes_around_settings_and_stays_there(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let shown = open.settings(None, cx);
    let window = shown.0.window;
    let note = focused(open.window, cx);
    for category in [Category::General, Category::Appearance, Category::Editor] {
        shown.update(cx, |view, window, cx| {
            view.show(Target::Category(category), window, cx)
        });
        frames(window, cx);
        let search = focused(window, cx).unwrap();
        assert!(shown.searching(cx));
        let mut stops = Vec::new();
        let mut languages = false;
        loop {
            cx.simulate_keystrokes(window, "tab");
            let stop = focused(window, cx).expect("Tab always lands somewhere");
            if stop == search {
                break;
            }
            assert!(!stops.contains(&stop), "Tab comes back to the search first");
            stops.push(stop);
            languages |= shown.update(cx, |view, window, cx| {
                view.spell_choice_focus.contains_focused(window, cx)
            });
        }
        // Every category and the controls of the page are on the way.
        let categories = shown.update(cx, |view, _, _| view.categories().len());
        assert!(stops.len() > categories);
        if category == Category::Editor {
            assert_eq!(languages, crate::spellcheck::is_supported());
        }
        for stop in stops.iter().rev() {
            cx.simulate_keystrokes(window, "shift-tab");
            assert_eq!(focused(window, cx).as_ref(), Some(stop));
        }
        cx.simulate_keystrokes(window, "shift-tab");
        assert!(shown.searching(cx));
    }
    assert!(is_active(window, cx));
    assert_eq!(focused(open.window, cx), note);
}

#[gpui_kit::test]
fn a_choice_in_settings_leaves_the_keyboard_in_the_command_palette(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    let settings = Settings {
        view_mode: ViewMode::Live,
        ..Default::default()
    };
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let shown = open.settings(None, cx);
    let text = |cx: &mut TestAppContext| {
        open.update(cx, |ws, _, cx| {
            let doc = ws.active_doc().unwrap().read(cx);
            doc.editor.read(cx).value().to_string()
        })
    };
    let palette = |cx: &mut TestAppContext| {
        cx.update_window(open.window, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    };
    for (word, mode, preset) in [
        ("one", ViewMode::Source, false),
        ("two", ViewMode::Live, false),
        ("three", ViewMode::Source, true),
        ("four", ViewMode::Live, true),
    ] {
        cx.dispatch_action(open.window, OpenCommandPalette);
        frames(open.window, cx);
        assert!(palette(cx));
        // The change is made while Settings are in front.
        shown.update(cx, |_, window, _| window.activate_window());
        assert!(!open.active(cx));
        if preset {
            open.update(cx, |ws, window, cx| {
                let mut preset = Preset::capture(Kind::Writer, ws.settings());
                preset.mode = mode;
                ws.project_preset(preset, window, cx);
            });
        } else {
            shown.set(cx, |s| s.view_mode = mode);
        }
        frames(open.window, cx);
        open.update(cx, |ws, window, _| {
            assert_eq!(ws.settings().view_mode, mode);
            window.activate_window();
        });

        cx.simulate_keystrokes(open.window, "escape");
        frames(open.window, cx);
        assert!(!palette(cx), "Escape reaches the palette ({word})");
        cx.simulate_input(open.window, word);
        assert!(text(cx).contains(word), "{word} is not in {:?}", text(cx));
    }
}

#[gpui_kit::test]
fn the_keyboard_is_never_lost_in_settings(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let shown = open.settings(Some(Target::Category(Category::Editor)), cx);
    frames(shown.0.window, cx);
    assert!(!shown.searching(cx), "the page has the keyboard");
    // The control under the keyboard goes away with its page.
    shown.update(cx, |view, _, cx| {
        view.nav.page = Some(Target::Category(Category::Files));
        cx.notify();
    });
    assert!(shown.searching(cx));
}

#[gpui_kit::test]
fn a_key_that_opens_settings_shows_where_the_keyboard_is(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let ring = |shown: &Shown, cx: &mut TestAppContext| {
        assert!(!shown.searching(cx), "the page has the keyboard");
        shown.update(cx, |_, window, _| window.last_input_was_keyboard())
    };
    let click = |window, cx: &mut TestAppContext| {
        let at = gpui_kit::point(px(1.), px(1.));
        VisualTestContext::from_window(window, cx).simulate_click(at, Default::default());
    };
    let by_key = |cx: &mut TestAppContext| {
        cx.simulate_keystrokes(open.window, "secondary-k");
        cx.simulate_input(open.window, "Writing typography");
        frames(open.window, cx);
        cx.simulate_keystrokes(open.window, "enter");
        frames(open.window, cx);
        let shown = open.shown(cx).expect("Settings have a window");
        frames(shown.0.window, cx);
        shown
    };
    let point_at = |x: f32, cx: &mut TestAppContext| {
        let at = gpui_kit::point(px(x), px(300.));
        let window = open.shown(cx).unwrap().0.window;
        VisualTestContext::from_window(window, cx).simulate_mouse_move(
            at,
            None,
            Default::default(),
        );
    };
    let shown = by_key(cx);
    assert!(ring(&shown, cx));
    // The window is told where the pointer rests, and then it moves.
    point_at(300., cx);
    assert!(ring(&shown, cx));
    point_at(301., cx);
    assert!(!ring(&shown, cx));
    // The same page again, after the pointer was used in Settings.
    click(shown.0.window, cx);
    assert!(!ring(&shown, cx));
    assert!(ring(&by_key(cx), cx));
    point_at(302., cx);
    assert!(ring(&shown, cx));
    // After a key or a click in it, the first move counts.
    by_key(cx);
    press(shown.0.window, "shift-f20", cx);
    point_at(303., cx);
    assert!(!ring(&shown, cx));
    by_key(cx);
    click(shown.0.window, cx);
    point_at(304., cx);
    assert!(!ring(&shown, cx));
    close(shown.0.window, cx);
    // A button in the workspace.
    click(open.window, cx);
    let shown = open.settings(Some(Target::Category(Category::Editor)), cx);
    frames(shown.0.window, cx);
    assert!(!ring(&shown, cx));
    point_at(305., cx);
    assert!(!ring(&shown, cx));
}

#[gpui_kit::test]
fn an_arrow_and_space_make_a_choice(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let shown = open.settings(None, cx);
    let window = shown.0.window;
    let density = |cx: &TestAppContext| open.workspace.read_with(cx, |ws, _| ws.settings().density);
    assert_eq!(density(cx), Density::Compact);
    cx.simulate_input(window, "density");
    cx.simulate_keystrokes(window, "enter");
    frames(window, cx);
    cx.simulate_keystrokes(window, "right");
    press(window, "space", cx);
    cx.run_until_parked();
    assert_eq!(density(cx), Density::Comfortable);
}

/// The list goes away with the last chosen language, and the button that
/// removed it too.
#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn the_keyboard_stays_at_the_languages_when_the_last_one_is_removed(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    let settings = Settings {
        spellcheck_languages: vec!["xx".into()],
        ..Default::default()
    };
    start(&settings, cx);
    let open = Open::new(&root, cx);
    let shown = open.settings(Some(Target::Category(Category::Editor)), cx);
    let window = shown.0.window;
    shown.update(cx, |view, window, cx| {
        (view.spell_language_search).update(cx, |input, cx| input.focus(window, cx));
    });
    frames(window, cx);
    cx.simulate_keystrokes(window, "tab");
    press(window, "space", cx);
    frames(window, cx);
    let (at_choice, left) = shown.update(cx, |view, window, _| {
        let left = view.settings_cache.spellcheck_languages.clone();
        (view.spell_choice_focus.is_focused(window), left)
    });
    assert!(at_choice && left.is_empty(), "{left:?}");
    // Tab goes on from there, to the choice itself.
    cx.simulate_keystrokes(window, "tab");
    assert!(shown.update(cx, |view, window, cx| {
        view.spell_choice_focus.contains_focused(window, cx)
            && !view.spell_choice_focus.is_focused(window)
    }));
}

#[gpui_kit::test]
fn the_keyboard_goes_from_a_note_to_a_setting_and_back(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let note = focused(open.window, cx);
    assert!(note.is_some());
    cx.simulate_keystrokes(open.window, &format!("{MODIFIER}-,"));
    let shown = open.shown(cx).expect("the key opens Settings");
    let window = shown.0.window;
    assert!(is_active(window, cx) && shown.searching(cx));

    cx.simulate_input(window, "line");
    cx.simulate_keystrokes(window, "down");
    let (selected, results) = shown.update(cx, |view, _, _| {
        assert!(view.nav.page.is_none());
        (view.nav.selected, view.nav.results.clone())
    });
    assert_eq!(selected, 1);
    let ix = results
        .iter()
        .position(|result| *result == Target::Setting(Setting::Lines))
        .unwrap();
    for _ in selected..ix {
        cx.simulate_keystrokes(window, "down");
    }
    for _ in ix..selected {
        cx.simulate_keystrokes(window, "up");
    }
    cx.simulate_keystrokes(window, "enter");
    frames(window, cx);
    shown.update(cx, |view, window, cx| {
        assert!(view.nav.page == Some(Target::Setting(Setting::Lines)));
        let pane = &view.nav.pane;
        assert!(pane.contains_focused(window, cx) && !pane.is_focused(window));
    });

    // The control under the keyboard is the switch, and works at once.
    let lines = |cx: &TestAppContext| {
        open.workspace
            .read_with(cx, |ws, _| ws.settings().show_line_numbers)
    };
    let before = lines(cx);
    press(window, "space", cx);
    cx.run_until_parked();
    assert_ne!(lines(cx), before);

    // Results are where they were left.
    shown.update(cx, |view, window, cx| view.navigate(None, window, cx));
    shown.update(cx, |view, _, _| {
        assert!(view.nav.page.is_none());
        assert_eq!(view.nav.selected, ix);
        assert!(view.nav.results == results);
    });
    assert!(shown.searching(cx));

    cx.simulate_keystrokes(window, "escape");
    assert!(open.shown(cx).is_none());
    assert!(open.active(cx));
    assert_eq!(focused(open.window, cx), note);
    assert_ne!(lines(cx), before, "closing keeps what was chosen");
}

#[gpui_kit::test]
fn a_shortcut_is_named_by_the_keys_it_shows(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let shown = Open::new(&root, cx).settings(None, cx);
    let window = shown.0.window;
    cx.simulate_window_resize(window, size(px(940.), px(6000.)));
    let page = Target::Category(Category::Shortcuts);
    shown.update(cx, |view, window, cx| view.navigate(Some(page), window, cx));
    frames(window, cx);
    let mut bound = 0;
    for spec in crate::hotkeys::commands() {
        if !Target::Shortcut(spec).available(&Settings::default()) {
            continue;
        }
        let keys = cx.read(|cx| crate::hotkeys::shortcut_for(cx, Some(&root), spec.id));
        let keys = keys.map(|keys| crate::settings_panel::key_label(&keys));
        bound += usize::from(keys.is_some());
        let keys = keys.unwrap_or("Unbound".into());
        assert!(!keys.contains("secondary"));
        let name = format!("binding:{} · {keys}", spec.label(Language::English));
        let mut drawn = VisualTestContext::from_window(window, cx);
        assert!(drawn.debug_bounds(name.clone().leak()).is_some(), "{name}");
    }
    assert!(bound > 20);
}

#[gpui_kit::test]
fn a_page_that_is_chosen_has_the_keyboard_on_its_first_control(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    for language in [Language::English, Language::Norwegian] {
        for developer_tools in [false, true] {
            let mut settings = Settings {
                language,
                ..Default::default()
            };
            settings.toolbar_layout.show_developer_tools = developer_tools;
            start(&settings, cx);
            let open = Open::new(&root, cx);
            let shown = open.settings(None, cx);
            let window = shown.0.window;
            let on_page = |cx: &mut TestAppContext| {
                shown.update(cx, |view, window, cx| {
                    let pane = &view.nav.pane;
                    pane.contains_focused(window, cx) && !pane.is_focused(window)
                })
            };
            for page in shown.update(cx, |view, _, _| view.categories()) {
                let name = format!("category:{}", page.label(language)).leak();
                let mut drawn = VisualTestContext::from_window(window, cx);
                let at = drawn.debug_bounds(name).unwrap().center();
                drawn.simulate_click(at, Default::default());
                frames(window, cx);
                if page == Category::Shortcuts {
                    // Its search is the first thing on it.
                    assert!(shown.searching(cx) && on_page(cx), "{name}");
                    continue;
                }
                assert!(on_page(cx), "{name}, developer tools {developer_tools}");
                let first = focused(window, cx);
                cx.simulate_keystrokes(window, "shift-tab");
                assert!(!on_page(cx), "{name}, developer tools {developer_tools}");
                cx.simulate_keystrokes(window, "tab");
                assert_eq!(focused(window, cx), first, "{name}");
            }
            close(open.window, cx);
        }
    }
}
