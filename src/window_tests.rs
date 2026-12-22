//! A real workspace beside a second window that reads it as it draws.
use super::{ToggleTheme, Workspace};
use crate::document::Document;
use crate::headless::{close, open_note, open_reader, start};
use crate::settings::Settings;
use crate::windows::WindowRecord;
use gpui_kit::{AnyWindowHandle, AppContext, Context, Entity, TestAppContext, Window};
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
