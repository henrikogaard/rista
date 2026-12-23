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

/// Where a cell is when its note goes from `before` to `now`. `None` when
/// its row or the table's heading is not the same any more.
fn followed(cell: &TableCell, before: &str, now: &str) -> Option<TableCell> {
    use crate::document::same_line;
    if before == now {
        return Some(cell.clone());
    }
    let start = same_line(before, now, cell.start)?;
    let line = same_line(before, now, table_edit::line_of(cell.start, cell.row))?;
    let lines = now
        .lines()
        .skip(start - 1)
        .take_while(|line| line.contains('|'))
        .count();
    let row = match cell.row {
        0 => 0,
        _ => line.checked_sub(start + 1)?,
    };
    (line < start + lines).then(|| TableCell {
        start,
        end: if lines > 2 { start + lines - 1 } else { start },
        row,
        ..cell.clone()
    })
}

/// The cell being edited in a window, for the plugin that draws the table.
pub(crate) struct TableEditing {
    pub window: WindowId,
    pub cell: TableCell,
    pub field: Entity<InputState>,
    /// What the cell held when it became a field. The field is only
    /// written back to a cell that still holds it.
    was: String,
    /// The field's own text for that, which can have `\|` for a bar.
    shown: String,
    /// The note's text that the cell's lines are counted in.
    note: SharedString,
    doc: WeakEntity<Document>,
}

#[derive(Default)]
struct Editing(Vec<TableEditing>);

impl Global for Editing {}

impl TableEditing {
    /// What the cell gets for `field`. People who know that a bar is written
    /// `\|` in a table type it so. A cell can also hold `\|` itself, as in
    /// `$\|x\|$`, and there it stays.
    fn typed(&self, field: &str) -> String {
        if field == self.shown {
            self.was.clone()
        } else if self.was.contains("\\|") {
            field.to_owned()
        } else {
            field.replace("\\|", "|")
        }
    }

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
            Some(path) => self.doc_at(path, cx),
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
            shown: was.clone(),
            was,
            note: doc.read(cx).editor.read(cx).value(),
            doc: doc.downgrade(),
        };
        cx.default_global::<Editing>().0.push(editing);
        window.refresh();
        cx.notify();
    }

    /// The note changed while a cell is open. The field goes with its row.
    /// When the row is not the same any more, what was typed has no place to
    /// go, and that is said.
    pub(super) fn follow_table_cell(
        &mut self,
        doc: &Entity<Document>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = window.window_handle().window_id();
        let now = doc.read(cx).editor.read(cx).value();
        let Some(editing) = cx.try_global::<Editing>().and_then(|open| {
            open.0
                .iter()
                .find(|editing| editing.window == id && editing.doc == *doc)
        }) else {
            return;
        };
        if editing.note == now {
            return;
        }
        if let Some(cell) = followed(&editing.cell, &editing.note, &now) {
            for editing in &mut cx.global_mut::<Editing>().0 {
                if editing.window == id {
                    editing.cell = cell.clone();
                    editing.note = now.clone();
                }
            }
        } else {
            let typed = self.table_input.read(cx).value().trim().to_string();
            let lost = editing.typed(&typed) != editing.was;
            self.cancel_table_cell(window, cx);
            if lost {
                self.table_row_changed(doc, &typed, cx);
            }
        }
        window.refresh();
    }

    /// Says that `typed` has no place in `doc` any more. Another note can be
    /// in front by now, so this one is named.
    fn table_row_changed(&mut self, doc: &Entity<Document>, typed: &str, cx: &mut Context<Self>) {
        let doc = doc.read(cx);
        let note = match doc.is_untitled() {
            true => doc.title(),
            false => self.shown_path(&doc.path, cx),
        };
        self.note_problem(
            self.settings.language.pick(
                format!("The table row changed in {note}. “{typed}” was not saved."),
                format!("Raden i tabellen ble endret i {note}. «{typed}» ble ikke lagret."),
            ),
            cx,
        );
    }

    /// What to say of a note with a cell in it that can't be saved.
    pub(super) fn unsaved_cell(&self, doc: &Entity<Document>, cx: &App) -> Option<String> {
        use crate::external_file::State;
        let doc = doc.read(cx);
        let state = doc.file_state.filter(|_| doc.dirty)?;
        doc.unsaved_cell.as_ref()?;
        let note = self.shown_path(&doc.path, cx);
        let language = self.settings.language;
        let why = match state {
            State::Conflict => language.pick(
                format!("{note} changed on disk."),
                format!("{note} ble endret på disken."),
            ),
            State::Missing => language.pick(
                format!("{note} was moved or deleted."),
                format!("{note} er flyttet eller slettet."),
            ),
            State::Pending | State::Unavailable => language.pick(
                format!("Could not write to {note}."),
                format!("Kunne ikke skrive til {note}."),
            ),
        };
        let what = match doc.only_cell(cx) {
            Some(typed) => language.pick(
                format!("“{typed}” was not saved."),
                format!("«{typed}» ble ikke lagret."),
            ),
            None => language.pick(
                "Your changes were not saved.".into(),
                "Endringene dine ble ikke lagret.".into(),
            ),
        };
        Some(format!("{why} {what}"))
    }

    /// Says what is not saved in `notes` when it is in notes with a cell.
    /// `false` when there is nothing, or something else as well.
    pub(super) fn say_unsaved_cells(
        &mut self,
        notes: &[Entity<Document>],
        cx: &mut Context<Self>,
    ) -> bool {
        let unsaved: Vec<_> = notes.iter().filter(|doc| doc.read(cx).dirty).collect();
        let said: Option<Vec<_>> = unsaved
            .iter()
            .map(|doc| self.unsaved_cell(doc, cx))
            .collect();
        match (said, &unsaved[..]) {
            (None, _) | (_, []) => return false,
            (Some(said), [doc]) => self.note_paused(doc.entity_id(), said.concat(), cx),
            (Some(said), _) => self.note_problem(said.join(" "), cx),
        }
        true
    }

    /// Says that the open notes could not be saved: `message`, or the note
    /// and the text when it is a cell that was not saved.
    pub(crate) fn note_unsaved(
        &mut self,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let notes: Vec<_> = self.open_docs().cloned().collect();
        if !self.say_unsaved_cells(&notes, cx) {
            self.note_problem(message, cx);
        }
    }

    /// Saves the notes that cells of the database in this tab were written
    /// in, before it closes. They have tabs of their own. One that the app
    /// holds back is not written.
    pub(super) fn save_cells_of(&mut self, tab: usize, cx: &mut Context<Self>) {
        let of_tab = |doc: &&Entity<Document>| {
            let cell = doc.read(cx).unsaved_cell.as_ref();
            cell.and_then(|cell| cell.database)
                .is_some_and(|database| self.docs[tab].shows(database, cx))
        };
        let mut notes: Vec<_> = self.open_docs().filter(of_tab).cloned().collect();
        notes.retain(|note| {
            note.update(cx, |doc, cx| {
                if !doc.conflict && !doc.held {
                    let _ = doc.flush_and_save(cx);
                }
                doc.conflict
            })
        });
        self.say_unsaved_cells(&notes, cx);
    }

    /// Writes what stands in an open cell, of a table or a database, before
    /// notes are saved or put away. The cell stays open. `false` when it
    /// could not be written, which is said.
    pub(crate) fn write_open_cells(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let database = self.base_cell.as_ref().and_then(WeakEntity::upgrade);
        self.put_table_cell(window, cx)
            && database.is_none_or(|view| bases::BaseView::put_cell(&view, self, window, cx))
    }

    /// Writes the open cell to its note if its text changed, and leaves it
    /// open. `false` when it is another cell by now, which is said.
    fn put_table_cell(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(editing) = TableEditing::in_window(window, None, cx) else {
            return true;
        };
        let Some(doc) = editing.doc.upgrade() else {
            return true;
        };
        let line = table_edit::line_of(editing.cell.start, editing.cell.row);
        let (col, was) = (editing.cell.col, editing.was.clone());
        let shown = self.table_input.read(cx).value().trim().to_string();
        let text = editing.typed(&shown);
        if text == was {
            return true;
        }
        let written = doc.update(cx, |doc, cx| {
            let before = doc.composer_source(cx);
            let now = doc
                .table_cell_text(line, col, cx)
                .map(|now| now.replace("\\|", "|"));
            let written = writes(&was, now.as_deref(), &text)
                && doc.set_table_cell(line, col, &text, window, cx);
            if written {
                // The note can be saved before its editor says it changed.
                doc.on_edited(window, cx);
                doc.cell_written(&text, None, &before, cx);
            }
            written
        });
        window.refresh();
        if !written {
            TableEditing::take(window, cx);
            self.table_row_changed(&doc, &text, cx);
            return false;
        }
        let id = window.window_handle().window_id();
        let note = doc.read(cx).editor.read(cx).value();
        for editing in &mut cx.global_mut::<Editing>().0 {
            if editing.window == id {
                editing.was = text.clone();
                editing.shown = shown.clone();
                editing.note = note.clone();
            }
        }
        true
    }

    /// Writes the open cell to its note if its text changed, and closes it.
    pub(crate) fn write_table_cell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.put_table_cell(window, cx);
        if TableEditing::take(window, cx).is_some() {
            window.refresh();
            cx.notify();
        }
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
        before: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = self.table_doc(cell, cx).and_then(|doc| {
            doc.update(cx, |doc, cx| {
                let now = doc.editor.read(cx).value();
                // The change names its row by number, so the rows must be
                // the ones the menu was opened on.
                let at = followed(cell, before, &now)
                    .filter(|at| at.row == cell.row && at.rows() == cell.rows())?;
                Some(doc.change_table(at.start, at.last_line(), change, window, cx))
            })
        });
        let problem = match changed {
            Some(true) => None,
            Some(false) => Some(self.tr(
                "This table can only be changed as Markdown.",
                "Denne tabellen kan bare endres som Markdown.",
            )),
            None => Some(self.tr(
                "This table changed. Try again.",
                "Tabellen ble endret. Prøv igjen.",
            )),
        };
        if let Some(problem) = problem {
            self.note_problem(problem, cx);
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
        // An open cell is written first: that changes the text too.
        self.write_table_cell(window, cx);
        let before = self
            .table_doc(&cell, cx)
            .map(|doc| doc.read(cx).editor.read(cx).value())
            .unwrap_or_default();
        let language = self.settings.language;
        let view = cx.entity();
        self.clear_file_menu();
        let menu = PopupMenu::build(window, cx, move |menu, _, _| {
            let row = |icon, en, nb, change: TableChange| {
                let (cell, before) = (cell.clone(), before.clone());
                menu_row(
                    &view,
                    icon,
                    language.text(en, nb),
                    move |this, window, cx| this.change_table(&cell, change, &before, window, cx),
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

    #[test]
    fn a_cell_goes_with_its_row_or_says_it_cannot() {
        let before = "Intro.\n\n| A |\n| --- |\n| one |\n| two |\n\nEnd.\n";
        let two = TableCell {
            row: 2,
            ..cell(3, 6)
        };
        let at = |now: &str| {
            super::followed(&two, before, now).map(|cell| (cell.start, cell.end, cell.row))
        };
        assert_eq!(at(before), Some((3, 6, 2)));
        // Text above the table, and a row above the cell.
        let moved = before.replace("Intro.", "Intro.\n\nMore.");
        assert_eq!(at(&moved), Some((5, 8, 2)));
        let added = before.replace("| one |", "| new |\n| one |");
        assert_eq!(at(&added), Some((3, 7, 3)));
        // The row is another, or gone.
        assert_eq!(at(&before.replace("| two |", "| 2 |")), None);
        assert_eq!(at(&before.replace("| two |\n", "")), None);
        assert_eq!(at("Nothing here.\n"), None);
    }
}
