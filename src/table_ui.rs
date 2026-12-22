//! A Markdown table edited where it is drawn: a field in the cell, keys
//! that move on to the next one, and a menu for its rows and columns.
//!
//! The table is drawn by a Markdown plugin that has no state of its own and
//! cannot read the workspace while it draws, so the cell being edited is
//! kept where it can: in a global the plugin looks up by window.

use super::*;
use crate::menus::menu_row;
use crate::table_edit::{self, Step, TableChange};
use gpui_kit::assets::IconName;

/// A cell of a table in a note. Lines are 1-based lines of the note.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TableCell {
    /// The note the table is in. `None` is the note on show.
    pub path: Option<PathBuf>,
    /// The line of the heading row.
    pub start: usize,
    /// The line of the last row; the heading's when it is the only row.
    pub end: usize,
    pub cols: usize,
    /// The row, counted from the heading row, and the column.
    pub row: usize,
    pub col: usize,
    /// Drawn in Live, not in Preview: the same note can be on show in both.
    pub live: bool,
}

impl TableCell {
    /// Rows with the heading row. The row of dashes is not one.
    pub(crate) fn rows(&self) -> usize {
        (self.end.saturating_sub(self.start)).max(1)
    }

    /// The last line of the table: under a lone heading, the row of dashes.
    fn last_line(&self) -> usize {
        self.end.max(self.start + 1)
    }
}

/// Whether a field's text goes to its cell: only text that changed, and only
/// into a cell that still holds what the field was opened on. A table that
/// moved under the field is left as it is, since the line and column would
/// name another cell by now.
fn writes(was: &str, now: Option<&str>, typed: &str) -> bool {
    typed != was && now == Some(was)
}

/// The cell being edited in a window, for the plugin that draws the table.
pub(crate) struct TableEditing {
    pub window: WindowId,
    pub cell: TableCell,
    pub field: Entity<InputState>,
    /// What the cell held when it became a field. The field is only
    /// written back to a cell that still holds it.
    was: String,
    doc: WeakEntity<Document>,
}

#[derive(Default)]
struct Editing(Vec<TableEditing>);

impl Global for Editing {}

impl TableEditing {
    /// The cell being edited in `window`, when it is in the note at `path`.
    pub(crate) fn in_window<'a>(
        window: &Window,
        path: Option<&Path>,
        cx: &'a App,
    ) -> Option<&'a TableEditing> {
        let id = window.window_handle().window_id();
        cx.try_global::<Editing>()?
            .0
            .iter()
            .find(|editing| editing.window == id)
            // A note that was closed has no cell to show a field in.
            .filter(|editing| editing.doc.upgrade().is_some())
            .filter(|editing| match (&editing.cell.path, path) {
                (Some(edited), Some(drawn)) => edited == drawn,
                _ => true,
            })
    }

    fn take(window: &Window, cx: &mut App) -> Option<TableEditing> {
        let id = window.window_handle().window_id();
        let editing = cx.try_global::<Editing>()?;
        let ix = editing.0.iter().position(|editing| editing.window == id)?;
        Some(cx.global_mut::<Editing>().0.remove(ix))
    }
}

impl Workspace {
    /// The field every table cell is edited in.
    pub(super) fn table_parts(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Subscription) {
        let field = cx.new(|cx| InputState::new(window, cx));
        let sub = subscribe_here(
            &field,
            window,
            cx,
            |this, field, event: &input::InputEvent, window, cx| {
                // Focus that went elsewhere keeps what was typed.
                if matches!(event, input::InputEvent::Blur)
                    && !field.read(cx).focus_handle(cx).is_focused(window)
                {
                    this.write_table_cell(window, cx);
                }
            },
        );
        (field, sub)
    }

    fn table_doc(&self, cell: &TableCell, cx: &App) -> Option<Entity<Document>> {
        match &cell.path {
            Some(path) => self
                .docs
                .iter()
                .find(|doc| doc.entity.read(cx).path == *path)
                .map(|doc| doc.entity.clone()),
            None => self.active_doc().cloned(),
        }
    }

    /// A click on a cell: the cell becomes a field. A cell left open is
    /// written first.
    pub(crate) fn begin_table_cell(
        &mut self,
        cell: TableCell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.write_table_cell(window, cx);
        let Some(doc) = self.table_doc(&cell, cx) else {
            return;
        };
        let line = table_edit::line_of(cell.start, cell.row);
        let Some(text) = doc.update(cx, |doc, cx| doc.table_cell_text(line, cell.col, cx)) else {
            return;
        };
        self.peek = None;
        // The note escapes a pipe in a cell; the field shows the pipe.
        let was = text.replace("\\|", "|");
        self.table_input.update(cx, |field, cx| {
            field.set_value(was.clone(), window, cx);
            field.focus(window, cx);
        });
        let editing = TableEditing {
            window: window.window_handle().window_id(),
            cell,
            field: self.table_input.clone(),
            was,
            doc: doc.downgrade(),
        };
        cx.default_global::<Editing>().0.push(editing);
        window.refresh();
        cx.notify();
    }

    /// Writes the open cell to its note if its text changed, and closes it.
    pub(crate) fn write_table_cell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = TableEditing::take(window, cx) else {
            return;
        };
        window.refresh();
        cx.notify();
        let Some(doc) = editing.doc.upgrade() else {
            return;
        };
        let line = table_edit::line_of(editing.cell.start, editing.cell.row);
        let text = self.table_input.read(cx).value().trim().to_string();
        doc.update(cx, |doc, cx| {
            let now = doc
                .table_cell_text(line, editing.cell.col, cx)
                .map(|now| now.replace("\\|", "|"));
            if writes(&editing.was, now.as_deref(), &text) {
                doc.set_table_cell(line, editing.cell.col, &text, window, cx);
            }
        });
    }

    /// Writes the open cell and moves on. Tab past the last cell starts a
    /// new row; at any other edge the keys go back to the note.
    pub(crate) fn leave_table_cell(
        &mut self,
        step: Step,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cell) = TableEditing::in_window(window, None, cx).map(|e| e.cell.clone()) else {
            return;
        };
        let doc = self.table_doc(&cell, cx);
        self.write_table_cell(window, cx);
        let rows = cell.rows();
        match table_edit::step((cell.row, cell.col), rows, cell.cols, step) {
            Some((row, col)) => {
                self.begin_table_cell(TableCell { row, col, ..cell }, window, cx);
            }
            None if step == Step::Right => {
                // The new row is written like the others: with the table's
                // indent and its columns lined up.
                let (start, last) = (cell.start, cell.last_line());
                let added = doc.is_some_and(|doc| {
                    doc.update(cx, |doc, cx| {
                        doc.change_table(start, last, TableChange::RowBelow(rows - 1), window, cx)
                    })
                });
                if !added {
                    self.refocus(window, cx);
                    return;
                }
                let next = TableCell {
                    row: rows,
                    col: 0,
                    end: last + 1,
                    ..cell
                };
                self.begin_table_cell(next, window, cx);
            }
            None => self.refocus(window, cx),
        }
    }

    /// Escape: the cell stays as it was.
    pub(crate) fn cancel_table_cell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if TableEditing::take(window, cx).is_some() {
            window.refresh();
            self.refocus(window, cx);
            cx.notify();
        }
    }

    /// Adds, moves or removes a row or column of the table `cell` is in.
    pub(crate) fn change_table(
        &mut self,
        cell: &TableCell,
        change: TableChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.write_table_cell(window, cx);
        let changed = self.table_doc(cell, cx).is_some_and(|doc| {
            let (start, end) = (cell.start, cell.last_line());
            doc.update(cx, |doc, cx| {
                doc.change_table(start, end, change, window, cx)
            })
        });
        if !changed {
            self.note_problem(
                self.tr(
                    "This table can only be changed as Markdown.",
                    "Denne tabellen kan bare endres som Markdown.",
                ),
                cx,
            );
        }
        window.refresh();
    }

    /// The menu of a cell's row and column: on the handles of a table and
    /// on a right-click in it.
    pub(crate) fn show_table_menu(
        &mut self,
        cell: TableCell,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.peek = None;
        let language = self.settings.language;
        let view = cx.entity();
        self.clear_file_menu();
        let menu = PopupMenu::build(window, cx, move |menu, _, _| {
            let row = |icon, en, nb, change: TableChange| {
                let cell = cell.clone();
                menu_row(
                    &view,
                    icon,
                    language.text(en, nb),
                    move |this, window, cx| this.change_table(&cell, change, window, cx),
                )
            };
            let (at, col, rows, cols) = (cell.row, cell.col, cell.rows(), cell.cols);
            // No headings: every row names what it changes, and a menu that
            // begins with a heading spends the first arrow key on it.
            menu.when(at >= 1, |menu| {
                menu.item(row(
                    IconName::ArrowUpToLine,
                    "Insert row above",
                    "Sett inn rad over",
                    TableChange::RowAbove(at),
                ))
            })
            .item(row(
                IconName::ArrowDownToLine,
                "Insert row below",
                "Sett inn rad under",
                TableChange::RowBelow(at),
            ))
            .when(at >= 2, |menu| {
                menu.item(row(
                    IconName::ArrowUp,
                    "Move row up",
                    "Flytt raden opp",
                    TableChange::RowUp(at),
                ))
            })
            .when(at >= 1 && at + 1 < rows, |menu| {
                menu.item(row(
                    IconName::ArrowDown,
                    "Move row down",
                    "Flytt raden ned",
                    TableChange::RowDown(at),
                ))
            })
            .when(at >= 1, |menu| {
                menu.item(row(
                    IconName::Trash,
                    "Delete row",
                    "Slett raden",
                    TableChange::DeleteRow(at),
                ))
            })
            .separator()
            .item(row(
                IconName::ArrowLeftToLine,
                "Insert column left",
                "Sett inn kolonne til venstre",
                TableChange::ColumnLeft(col),
            ))
            .item(row(
                IconName::ArrowRightToLine,
                "Insert column right",
                "Sett inn kolonne til høyre",
                TableChange::ColumnRight(col),
            ))
            .when(col >= 1, |menu| {
                menu.item(row(
                    IconName::ArrowLeft,
                    "Move column left",
                    "Flytt kolonnen til venstre",
                    TableChange::ColumnToLeft(col),
                ))
            })
            .when(col + 1 < cols, |menu| {
                menu.item(row(
                    IconName::ArrowRight,
                    "Move column right",
                    "Flytt kolonnen til høyre",
                    TableChange::ColumnToRight(col),
                ))
            })
            .when(cols > 1, |menu| {
                menu.item(row(
                    IconName::Trash,
                    "Delete column",
                    "Slett kolonnen",
                    TableChange::DeleteColumn(col),
                ))
            })
        });
        self.present_workspace_menu(menu, position, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{writes, PathBuf, TableCell};

    fn cell(start: usize, end: usize) -> TableCell {
        TableCell {
            path: Some(PathBuf::from("Plan.md")),
            start,
            end,
            cols: 2,
            row: 0,
            col: 0,
            live: true,
        }
    }

    #[test]
    fn a_field_is_written_only_to_the_cell_it_was_opened_on() {
        assert!(writes("mast", Some("mast"), "mast and boom"));
        // Nothing typed, nothing written.
        assert!(!writes("mast", Some("mast"), "mast"));
        // Lines moved under the field: another cell is on that line now.
        assert!(!writes("mast", Some("rocks"), "mast and boom"));
        // The line or the column is gone.
        assert!(!writes("mast", None, "mast and boom"));
        // An empty cell takes text, and a cell can be emptied.
        assert!(writes("", Some(""), "new"));
        assert!(writes("mast", Some("mast"), ""));
    }

    #[test]
    fn a_table_counts_its_rows_without_the_row_of_dashes() {
        // Heading on line 4, dashes on 5, rows on 6 and 7.
        assert_eq!(cell(4, 7).rows(), 3);
        assert_eq!(cell(4, 7).last_line(), 7);
        // A lone heading still ends on its row of dashes.
        assert_eq!(cell(4, 4).rows(), 1);
        assert_eq!(cell(4, 4).last_line(), 5);
    }
}
