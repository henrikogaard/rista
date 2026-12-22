//! A real workspace beside a second window that reads it as it draws.
use super::Workspace;
use crate::document::Document;
use crate::headless::{close, open_note, open_reader, start};
use crate::settings::Settings;
use crate::windows::WindowRecord;
use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext};
use std::path::{Path, PathBuf};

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
