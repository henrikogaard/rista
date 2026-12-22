//! A real workspace beside a second window that reads it as it draws.
use super::{TableCell, ToggleSidebar, ToggleTheme, Workspace};
use crate::document::{Document, DocumentEvent};
use crate::headless::{close, open_note, open_reader, start};
use crate::settings::Settings;
use crate::vault::VaultEvent;
use crate::windows::WindowRecord;
use gpui_kit::component::input::InputEvent;
use gpui_kit::{px, size, AnyWindowHandle, AppContext, Context, Entity, TestAppContext, Window};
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
