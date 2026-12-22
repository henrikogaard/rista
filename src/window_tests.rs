//! A real workspace beside a second window that reads it as it draws.
use super::{TableCell, ToggleSidebar, ToggleTheme, Workspace};
use crate::document::{Document, DocumentEvent};
use crate::headless::{close, open_note, open_reader, start};
use crate::settings::Settings;
use crate::vault::VaultEvent;
use crate::windows::WindowRecord;
use gpui_kit::component::input::InputEvent;
use gpui_kit::{
    div, point, px, size, AnyWindowHandle, AppContext, Context, Entity, IntoElement, KeyDownEvent,
    Keystroke, MouseButton, MouseDownEvent, ParentElement, PlatformInput, Render, Styled,
    TestAppContext, VisualTestContext, Window,
};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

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
        let record = open_note(root, "Note.md", cx);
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
    cx.simulate_keystrokes(window, "[ ' x");
    assert_eq!(open.text(cx), "æåÆÅ¨ø['x']");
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
    assert_eq!(open.text(cx), "æåÆÅ¨ø['x']");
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
fn an_untouched_note_in_live_waits_for_a_click_after_an_outside_change(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&in_view(crate::settings::ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    save_outside(&open, &root, "New.\nText.\n", cx);
    cx.simulate_input(open.record.window, "x");
    assert_eq!(open.text(cx), "New.\nText.\n");
    let live = live(&open, cx);
    assert!(live.read_with(cx, |live, cx| live.is_untouched(cx)));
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

#[gpui_kit::test]
fn a_card_is_moved_by_the_link_in_it(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let board = r#"{"nodes":[{"id":"a","type":"text","text":"See [[Other]] here","x":0,"y":0,"width":300,"height":120}],"edges":[]}"#;
    std::fs::write(root.join("Board.canvas"), board).unwrap();
    start(&Settings::default(), cx);
    let record = open_note(&root, "Board.canvas", cx);
    let workspace = record.workspace.upgrade().unwrap();
    let doc = workspace.read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
    let mut drawn = VisualTestContext::from_window(record.window, cx);
    let mut at = drawn.debug_bounds("wiki-link").unwrap().center();
    drawn.simulate_mouse_down(at, MouseButton::Left, Default::default());
    for _ in 0..5 {
        at += point(px(8.), px(8.));
        drawn.simulate_mouse_move(at, MouseButton::Left, Default::default());
        drawn.run_until_parked();
    }
    drawn.simulate_mouse_up(at, MouseButton::Left, Default::default());
    drawn.run_until_parked();
    let text = doc.read_with(&drawn, |doc, cx| doc.editor.read(cx).value().to_string());
    let board: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_ne!(board["nodes"][0]["x"], 0);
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
    let mut goes_on = |position| {
        cx.update_window(open.record.window, |_, window, cx| {
            let click = PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Right,
                position,
                click_count: 1,
                ..Default::default()
            });
            window.dispatch_event(click, cx).propagate
        })
        .unwrap()
    };
    let tab = tabs.bounds_for_item(0).unwrap().center();
    assert!(!goes_on(tab));
    assert!(goes_on(point(tabs.bounds().right() + px(80.), tab.y)));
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
                (ws.status_note.is_some(), ws.status_held.is_some())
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
