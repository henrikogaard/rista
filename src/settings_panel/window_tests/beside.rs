//! What a workspace keeps while Settings are beside it, and how far each
//! choice there reaches.
use super::*;
use crate::actions::{NewFile, SplitPaneRight};
use crate::settings::{Language, PropertiesVisibility, ViewMode};
use gpui_kit::{Point, ScaledPixels};

/// The workspace as the writer left it: what is saved, where every note
/// stands and where everything is drawn.
#[derive(Debug, PartialEq)]
struct Desk {
    saved: serde_json::Value,
    notes: Vec<(String, bool, std::ops::Range<usize>, Point<Pixels>)>,
    drawn: Vec<Bounds<ScaledPixels>>,
}

fn desk(open: &Open, cx: &mut TestAppContext) -> Desk {
    let saved = open.saved(cx);
    let notes = open.workspace.read_with(cx, |ws, cx| {
        ws.open_docs()
            .map(|doc| {
                let doc = doc.read(cx);
                let editor = doc.editor.read(cx);
                (
                    editor.value().to_string(),
                    doc.dirty,
                    editor.selected_range(),
                    editor.scroll_offset(),
                )
            })
            .collect()
    });
    let drawn = cx
        .update_window(open.window, |_, window, _| {
            let quads = window.painted_quads();
            quads.iter().map(|quad| quad.bounds).collect()
        })
        .unwrap();
    Desk {
        saved,
        notes,
        drawn,
    }
}

#[gpui_kit::test]
fn a_workspace_stays_as_it_was_beside_settings(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    let long = "A line of its own.\n".repeat(400);
    std::fs::write(root.join("Note.md"), &long).unwrap();
    std::fs::write(root.join("Other.md"), &long).unwrap();
    start(
        &Settings {
            view_mode: ViewMode::Source,
            sidebar_width: Some(251.),
            inspector_open: true,
            ..Default::default()
        },
        cx,
    );
    let open = Open::new(&root, cx);
    let write = |at: usize, cx: &mut TestAppContext| {
        open.update(cx, |ws, window, cx| {
            let editor = ws.active_doc().unwrap().read(cx).editor.clone();
            editor.update(cx, |editor, cx| {
                editor.set_selected_range(at..at, cx);
                editor.insert("Not saved yet. ", window, cx);
                editor.set_selected_range(at + 4..at + 9, cx);
            });
        });
        open.update(cx, |ws, _, cx| {
            ws.active_doc()
                .unwrap()
                .update(cx, |doc, _| doc.hold_autosave())
        });
    };
    write(long.len() / 2, cx);
    cx.dispatch_action(open.window, SplitPaneRight);
    open.update(cx, |ws, window, cx| {
        ws.open_document_pub(root.join("Other.md"), window, cx)
    });
    write(long.len() - 19, cx);

    for width in [810., 1280.] {
        cx.simulate_window_resize(open.window, size(px(width), px(700.)));
        cx.run_until_parked();
        frames(open.window, cx);
        let before = desk(&open, cx);
        assert_eq!(before.notes.len(), 2);
        assert!(before.drawn.len() > 20, "{}", before.drawn.len());
        for (text, dirty, selection, scroll) in &before.notes {
            assert!(*dirty && scroll.y < px(0.), "scrolled to unsaved text");
            assert_eq!(&text[selection.clone()], "saved");
        }
        let shown = open.settings(Some(Target::PANELS), cx);
        frames(open.window, cx);
        let beside = desk(&open, cx);
        assert_eq!(beside, before);

        for (width, height) in [(680., 440.), (1100., 800.)] {
            cx.simulate_window_resize(shown.0.window, size(px(width), px(height)));
            cx.run_until_parked();
        }
        assert_eq!(desk(&open, cx), beside);
        cx.simulate_keystrokes(shown.0.window, "escape");
        frames(open.window, cx);
        assert_eq!(desk(&open, cx), before);
    }
}

#[gpui_kit::test]
fn an_untitled_note_goes_on_beside_settings(cx: &mut TestAppContext) {
    start(&Settings::default(), cx);
    let record = cx
        .update(|cx| windows::open_new_window(Vec::new(), cx))
        .unwrap();
    let open = Open {
        id: record.id,
        window: record.window,
        workspace: record.workspace.upgrade().unwrap(),
    };
    open.update(cx, |_, window, _| window.activate_window());
    cx.dispatch_action(open.window, NewFile);
    let write = |cx: &mut TestAppContext| {
        open.update(cx, |ws, window, cx| {
            let editor = ws.active_doc().unwrap().read(cx).editor.clone();
            editor.update(cx, |editor, cx| editor.insert("A thought. ", window, cx));
        });
    };
    write(cx);
    let shown = open.settings(Some(Target::Setting(Setting::Vault)), cx);
    assert_eq!(shown.title(cx), "Settings");
    shown.set(cx, |s| s.appearance = Appearance::Light);
    shown.set(cx, |s| s.density = Density::Comfortable);
    write(cx);
    cx.simulate_keystrokes(shown.0.window, "escape");
    write(cx);
    open.workspace.read_with(cx, |ws, cx| {
        let doc = ws.active_doc().unwrap().read(cx);
        assert!(doc.is_untitled() && doc.dirty);
        assert_eq!(
            doc.editor.read(cx).value().as_ref(),
            "A thought. ".repeat(3)
        );
    });
}

#[gpui_kit::test]
fn each_choice_reaches_what_its_scope_names(cx: &mut TestAppContext) {
    let (_first, first) = vault("Work");
    let (_second, second) = vault("Home");
    start(&Settings::default(), cx);
    let (work, home) = (Open::new(&first, cx), Open::new(&second, cx));
    let (of_work, of_home) = (work.settings(None, cx), home.settings(None, cx));
    let read = |open: &Open, cx: &TestAppContext| {
        open.workspace.read_with(cx, |ws, _| ws.settings().clone())
    };
    let default = Settings::default();

    // This vault, from either window.
    of_work.set(cx, |s| s.tab_size = 8);
    assert_eq!(read(&work, cx).tab_size, 8);
    assert_eq!(read(&home, cx).tab_size, default.tab_size);

    // App defaults reach the vaults that have no value of their own.
    of_home.update(cx, |view, window, cx| view.choose_scope(true, window, cx));
    of_home.set(cx, |s| s.tab_size = 3);
    assert_eq!(read(&work, cx).tab_size, 8);
    assert_eq!(read(&home, cx).tab_size, 3);
    assert_eq!(Settings::load().tab_size, 3);

    // All vaults.
    of_work.set(cx, |s| s.vim_mode = true);
    assert!(read(&work, cx).vim_mode && read(&home, cx).vim_mode);
    of_work.set(cx, |s| s.language = Language::Norwegian);
    assert_eq!(of_work.title(cx), "Innstillinger – Work");
    assert_eq!(of_home.title(cx), "Innstillinger – Home");

    // The workspace window, whichever values the page edits.
    let toolbar = read(&home, cx).toolbar_layout;
    of_work.set(cx, |s| {
        s.properties_visibility = PropertiesVisibility::Hidden
    });
    of_work.set(cx, |s| s.toolbar_layout.show_developer_tools ^= true);
    assert_eq!(
        read(&work, cx).properties_visibility,
        PropertiesVisibility::Hidden
    );
    assert_ne!(read(&work, cx).toolbar_layout, toolbar);
    assert_eq!(
        read(&home, cx).properties_visibility,
        default.properties_visibility
    );
    assert_eq!(read(&home, cx).toolbar_layout, toolbar);

    // The active pane alone.
    cx.dispatch_action(work.window, SplitPaneRight);
    let modes = |open: &Open, cx: &TestAppContext| {
        let session = open.saved(cx)["editor_session"].to_string();
        ["Live", "Source"].map(|mode| session.matches(&format!(r#""mode":"{mode}""#)).count())
    };
    assert_eq!(modes(&work, cx), [2, 0]);
    of_work.set(cx, |s| s.view_mode = ViewMode::Source);
    assert_eq!(modes(&work, cx), [1, 1]);
    assert_eq!(modes(&home, cx), [1, 0]);
}

#[gpui_kit::test]
fn cancel_preview_takes_back_what_can_be_seen(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(
        &Settings {
            appearance: Appearance::Dark,
            ..Default::default()
        },
        cx,
    );
    let open = Open::new(&root, cx);
    let shown = open.settings(Some(Target::Category(Category::Appearance)), cx);
    let before = open.saved(cx);
    let palette = cx.read(|cx| cx.theme().sidebar);
    shown.set(cx, |s| {
        s.appearance = Appearance::Light;
        s.density = Density::Spacious;
    });
    assert_ne!(cx.read(|cx| cx.theme().sidebar), palette);
    shown.type_folder("Pictures", cx);
    cx.simulate_keystrokes(shown.0.window, "enter");
    shown.update(cx, |view, window, cx| {
        assert!(view.preview.active());
        view.cancel_preview(window, cx);
        assert!(!view.preview.active());
    });
    assert!(shown.searching(cx));
    assert_eq!(cx.read(|cx| cx.theme().sidebar), palette);
    let after = open.saved(cx);
    for key in ["appearance", "density"] {
        assert_eq!(after[key], before[key]);
        let kept = Settings::load().vault_preferences.remove(&root).unwrap();
        assert!(!kept.values.contains_key(key), "{key} is inherited again");
    }
    assert_eq!(own_folder(&root).as_deref(), Some("Pictures"));

    // Closing keeps the choices instead.
    shown.set(cx, |s| s.density = Density::Spacious);
    cx.simulate_keystrokes(shown.0.window, "escape");
    assert_eq!(open.saved(cx)["density"], "spacious");
}

#[gpui_kit::test]
fn every_page_opens_small_large_and_in_norwegian(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Et hvelv med et ganske langt navn på veien ned til notatene");
    start(
        &Settings {
            language: Language::Norwegian,
            ui_font_size: 16.,
            density: Density::Spacious,
            ..Default::default()
        },
        cx,
    );
    let open = Open::new(&root, cx);
    let shown = open.settings(None, cx);
    let window = shown.0.window;
    cx.simulate_window_resize(window, size(px(680.), px(440.)));
    let categories = Category::ALL.iter().copied().map(Target::Category);
    let settings = Setting::ALL.iter().copied().map(Target::Setting);
    let pages = categories.chain(settings).collect::<Vec<_>>();
    for (appearance, app_defaults) in [(Appearance::Dark, false), (Appearance::Light, true)] {
        shown.set(cx, |s| {
            s.appearance = appearance;
            s.toolbar_layout.show_developer_tools = true;
        });
        shown.update(cx, |view, window, cx| {
            view.choose_scope(app_defaults, window, cx)
        });
        for &page in &pages {
            shown.update(cx, |view, window, cx| view.navigate(Some(page), window, cx));
            frames(window, cx);
            shown.update(cx, |view, window, cx| {
                let name = page.label(Language::Norwegian);
                assert!(view.nav.page == Some(page), "{name}");
                assert!(view.focus.contains_focused(window, cx), "{name}");
            });
        }
    }
}

#[gpui_kit::test]
fn a_page_keeps_its_name_in_a_small_window(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Et hvelv med et ganske langt navn på veien ned til notatene");
    start(
        &Settings {
            language: Language::Norwegian,
            ui_font_size: 16.,
            ..Default::default()
        },
        cx,
    );
    let open = Open::new(&root, cx);
    let shown = open.settings(None, cx);
    let window = shown.0.window;
    let width = |page, wide, cx: &mut TestAppContext| {
        cx.simulate_window_resize(window, size(px(wide), px(440.)));
        shown.update(cx, |view, window, cx| view.navigate(Some(page), window, cx));
        frames(window, cx);
        let mut drawn = gpui_kit::VisualTestContext::from_window(window, cx);
        let bounds = drawn.debug_bounds("settings-page").unwrap();
        assert!(
            bounds.right() <= px(wide),
            "{}",
            page.label(Language::Norwegian)
        );
        bounds.size.width
    };
    for page in [
        Target::Category(Category::General),
        Target::Setting(Setting::Lines),
    ] {
        let (small, large) = (width(page, 680., cx), width(page, 1600., cx));
        assert_eq!(small, large, "{}", page.label(Language::Norwegian));
        assert!(small > px(0.));
    }
}

#[gpui_kit::test]
fn open_pages_follow_a_language_chosen_for_all_vaults(cx: &mut TestAppContext) {
    let (_first, first) = vault("Work");
    let (_second, second) = vault("Home");
    start(&Settings::default(), cx);
    let (work, home) = (Open::new(&first, cx), Open::new(&second, cx));
    let page = |shown: &Shown, cx: &mut TestAppContext| {
        frames(shown.0.window, cx);
        shown.update(cx, |view, _, _| {
            let (id, page) = view.hosted.last().unwrap();
            let page = page.as_ref().unwrap().as_ref().unwrap();
            (*id == Setting::Vault, page.entity_id())
        })
    };
    let of_home = home.settings(None, cx);
    for (target, language) in [
        (Target::GALLERY, Language::Norwegian),
        (Target::Setting(Setting::Vault), Language::English),
    ] {
        let of_work = work.settings(Some(target), cx);
        let before = page(&of_work, cx);
        of_home.set(cx, |s| s.language = language);
        let after = page(&of_work, cx);
        // Classes chosen for a note stay on its page.
        assert_eq!(before == after, before.0);
    }
}

#[gpui_kit::test]
fn no_heading_names_a_vault_when_none_is_open(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    let mut settings = Settings::default();
    settings.toolbar_layout.show_developer_tools = true;
    let headings = |shown: &Shown, page: Category, cx: &mut TestAppContext| {
        let window = shown.0.window;
        cx.simulate_window_resize(window, size(px(940.), px(2000.)));
        shown.update(cx, |view, window, cx| {
            view.navigate(Some(Target::Category(page)), window, cx)
        });
        frames(window, cx);
        ["App defaults", "This vault", "All vaults"].map(|name| {
            let mut drawn = VisualTestContext::from_window(window, cx);
            drawn
                .debug_bounds(format!("heading:{name}").leak())
                .is_some()
        })
    };
    start(&settings, cx);
    let record = cx
        .update(|cx| windows::open_new_window(Vec::new(), cx))
        .unwrap();
    let empty = Open {
        id: record.id,
        window: record.window,
        workspace: record.workspace.upgrade().unwrap(),
    };
    let shown = empty.settings(None, cx);
    let workspace = headings(&shown, Category::Workspace, cx);
    assert_eq!(workspace, [true, false, true]);
    for &page in Category::ALL {
        assert!(!headings(&shown, page, cx)[1]);
    }

    // The presets are kept for the open vault, under App defaults too.
    let shown = Open::new(&root, cx).settings(None, cx);
    let workspace = headings(&shown, Category::Workspace, cx);
    assert_eq!(workspace, [false, true, true]);
    shown.update(cx, |view, window, cx| view.choose_scope(true, window, cx));
    let workspace = headings(&shown, Category::Workspace, cx);
    assert_eq!(workspace, [true, true, true]);
}

#[gpui_kit::test]
fn a_vault_says_only_what_it_has_chosen_for_itself(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let shown = Open::new(&root, cx).settings(None, cx);
    let says = |page, text: &str, cx: &mut TestAppContext| {
        shown.update(cx, |view, window, cx| {
            view.navigate(Some(Target::Setting(page)), window, cx)
        });
        frames(shown.0.window, cx);
        let mut drawn = VisualTestContext::from_window(shown.0.window, cx);
        let found = drawn.debug_bounds(text.to_owned().leak()).is_some();
        assert!(found, "{text}");
    };
    // The app hides images and has a font. This vault hides notes without
    // links as well, and takes the font away.
    shown.update(cx, |view, window, cx| view.choose_scope(true, window, cx));
    shown.set(cx, |s| {
        s.graph_hidden.attachments = true;
        s.typography.body_font = Some("Georgia".into());
    });
    shown.update(cx, |view, window, cx| view.choose_scope(false, window, cx));
    shown.set(cx, |s| {
        s.graph_hidden.orphans = true;
        s.typography.body_font = None;
    });
    says(
        Setting::Transfer,
        "App · Graph shows · Everything except images",
        cx,
    );
    let chosen = "Graph shows · Notes without links Off";
    says(Setting::Vault, chosen, cx);
    says(Setting::Transfer, &format!("This vault · {chosen}"), cx);
    let chosen = "This vault · Typography · Prose Automatic";
    says(Setting::Transfer, chosen, cx);

    shown.set(cx, |s| s.graph_hidden.attachments = false);
    shown.set(cx, |s| s.language = Language::Norwegian);
    let chosen = "Grafen viser · Notater uten lenker Av, Bilder På";
    says(Setting::Vault, chosen, cx);
    says(Setting::Transfer, &format!("Dette hvelvet · {chosen}"), cx);
}

#[gpui_kit::test]
fn an_empty_folder_field_names_the_vault_root_in_one_way(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    let settings = Settings {
        language: Language::Norwegian,
        ..Default::default()
    };
    start(&settings, cx);
    let shown = Open::new(&root, cx).settings(None, cx);
    let empty = serde_json::json!("");
    for language in [Language::Norwegian, Language::English, Language::Norwegian] {
        shown.set(cx, |s| s.language = language);
        let name = crate::scoped_preferences::preference_label("daily_dir", &empty, language);
        let default = Setting::DailyFolder.default_label(&settings, language);
        assert_eq!(default.as_ref(), Some(&name));
        shown.update(cx, |view, _, cx| {
            let folders = view.periodic_inputs.iter().map(|(_, folder, _)| folder);
            for folder in folders.chain([&view.daily_dir_input, &view.unique_dir_input]) {
                assert_eq!(folder.read(cx).presentation().placeholder(), &name);
            }
        });
    }
}
