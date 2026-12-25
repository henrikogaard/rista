//! Editing a table cell where it stands: a field over the cell, the values
//! the column already holds under it, and the date field for a day.
//!
//! The field reads the note itself for the value, since a cell shows a link
//! by its name and a list as labels. Enter writes and goes one row down, Tab
//! one column on, Escape leaves the note as it was.

use super::*;
use crate::accessibility::{arrows_came_to, back_to_field};
use crate::date_field::{DateField, DayPicked};
use crate::properties::{PropertyControl, Written};
use crate::workspace_design::Metrics;
use gpui_kit::component::input;

/// The most values offered under a field.
const OFFERED: usize = 8;
/// A text column with more values than this is free text, not a choice.
const SELECT_VALUES: usize = 12;
/// A value longer than this is prose, not a choice.
const CHOICE_CHARS: usize = 40;

/// How a cell is edited and what its text is written back as.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum CellKind {
    /// Text that stays text, whatever it looks like.
    Text,
    /// A cell with no value yet: what is typed decides the type.
    Open,
    Number,
    /// Values with commas between them.
    List,
    /// A day, picked from the calendar or typed.
    Date,
}

/// A cell of the table: the note, the column and the property it shows.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct CellAt {
    pub path: PathBuf,
    pub col: usize,
    pub prop: String,
}

impl CellAt {
    /// What the note says the cell holds now.
    fn value(&self, ws: &Workspace, cx: &App) -> Written {
        ws.note_text(&self.path, cx)
            .and_then(|text| {
                properties::written(&text)
                    .into_iter()
                    .find(|(key, _)| *key == self.prop)
            })
            .map_or(Value::Null.into(), |(_, value)| value)
    }

    /// Sets the property. `false` when it could not be, which is said, with
    /// what was `typed`.
    fn write(
        &self,
        value: Written,
        typed: &str,
        ws: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let (path, prop) = (&self.path, &self.prop);
        let written = ws.write_note_property(path.clone(), prop, value, window, cx);
        if !written {
            let note = ws.shown_path(path, cx);
            let problem = match ws.no_properties(path, cx) {
                Some(problem) => problem.to_owned(),
                None => ws.language().pick(
                    format!("Could not change {prop} in {note}"),
                    format!("Kunne ikke endre {prop} i {note}"),
                ),
            };
            if typed.is_empty() {
                ws.note_problem(problem, cx);
            } else {
                let problem = problem.trim_end_matches('.');
                let lost = ws.language().pick(
                    format!("{problem}. “{typed}” was not saved."),
                    format!("{problem}. «{typed}» ble ikke lagret."),
                );
                ws.note_lost_words(lost, cx);
            }
        }
        written
    }
}

pub(super) struct CellEdit {
    at: CellAt,
    /// What a screen reader calls the field: the property, and whose it is.
    name: SharedString,
    kind: CellKind,
    /// The value the note had when the field opened, and as text.
    was: Written,
    raw: String,
    /// Values the column already holds, most used first.
    choices: Vec<String>,
    /// The offered value the arrow keys are on.
    chosen: Option<usize>,
    /// A day is typed or picked under the cell, the way every dialog asks
    /// for one.
    day: Option<Entity<DateField>>,
    _day: Vec<Subscription>,
}

impl CellEdit {
    /// Whether the field stands in this cell. `prop` is the property the
    /// column shows now: another view can have another one in its place.
    pub(super) fn is_at(&self, path: &Path, col: usize, prop: Option<&str>) -> bool {
        self.at.col == col && self.at.path == path && prop == Some(self.at.prop.as_str())
    }
}

/// The rows and columns on show while a cell is edited, for the keys that
/// move on from it.
#[derive(Default)]
pub(super) struct Grid {
    pub rows: Vec<PathBuf>,
    /// Columns that show a property of the note: `(column, property)`.
    pub cols: Vec<(usize, String)>,
}

/// What the open cell holds and its note does not.
struct Unwritten {
    at: CellAt,
    /// The value the note had when the field opened.
    was: Written,
    text: String,
    value: Written,
}

impl Unwritten {
    /// Writes it to the note. `false` when it could not be, which is said.
    fn write(
        &self,
        database: EntityId,
        ws: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        if ws.note_text(&self.at.path, cx).is_none() {
            let (note, text) = (ws.shown_path(&self.at.path, cx), &self.text);
            ws.note_lost_words(
                ws.language().pick(
                    format!("{note} was moved or deleted. “{text}” was not saved."),
                    format!("{note} er flyttet eller slettet. «{text}» ble ikke lagret."),
                ),
                cx,
            );
            return false;
        }
        // Another program can have written the property meanwhile.
        if self.at.value(ws, cx) != self.was {
            let (prop, text) = (&self.at.prop, &self.text);
            let note = ws.shown_path(&self.at.path, cx);
            ws.note_lost_words(
                ws.language().pick(
                    format!("{prop} changed in {note}. “{text}” was not saved."),
                    format!("{prop} ble endret i {note}. «{text}» ble ikke lagret."),
                ),
                cx,
            );
            return false;
        }
        self.write_in_note(database, ws, window, cx)
    }

    /// In an open note it is in the editor, and not saved yet.
    fn write_in_note(
        &self,
        database: EntityId,
        ws: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let open = ws.doc_at(&self.at.path, cx);
        let before = open.as_ref().map(|doc| doc.read(cx).composer_source(cx));
        let written = self
            .at
            .write(self.value.clone(), &self.text, ws, window, cx);
        if let (true, Some(doc), Some(before)) = (written, open, before) {
            doc.update(cx, |doc, cx| {
                doc.cell_written(&self.text, Some(database), &before, cx)
            });
        }
        written
    }
}

/// Where a key takes the editing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Step {
    Stay,
    Up,
    Down,
    Left,
    Right,
}

/// What a click on a cell does.
#[derive(PartialEq, Debug)]
enum Start {
    /// A yes-or-no value flips without a field.
    Flip(Value),
    Edit(CellKind),
    /// A value one line of text cannot hold: it is changed in the note.
    Leave,
}

/// Whether a value can be shown as one line of text and written back the
/// same. Line breaks, a mapping, a list in a list, and a list value that
/// would come back split in two or as another type are left to the note.
pub(crate) fn fits_a_field(value: &Value) -> bool {
    let one_line = |text: &str| !text.contains(['\n', '\r']);
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => true,
        Value::String(text) => one_line(text),
        Value::Sequence(values) => values.iter().all(|value| match value {
            Value::Bool(_) | Value::Number(_) => true,
            Value::String(text) => {
                one_line(text)
                    && items(text) == [text.as_str()]
                    && matches!(scalar(text), Value::String(_))
            }
            _ => false,
        }),
        Value::Mapping(_) | Value::Tagged(_) => false,
    }
}

/// What the text in a dialog is written back as, where `was` was the value.
/// A list stays one, and text that looks like a number stays text.
pub(crate) fn typed_over(was: Option<&Value>, text: &str) -> Value {
    if let Some(list) = bracketed(text.trim()) {
        return list;
    }
    if let Some(number) = yaml_number(text.trim()).filter(|_| was.is_some_and(Value::is_number)) {
        return number;
    }
    let kind = match was {
        Some(Value::Sequence(_)) => CellKind::List,
        Some(Value::String(was)) if !matches!(scalar(was), Value::String(_)) => CellKind::Text,
        _ => CellKind::Open,
    };
    typed(kind, text)
}

fn start(control: PropertyControl, value: &Value) -> Start {
    if !fits_a_field(value) {
        return Start::Leave;
    }
    match value {
        Value::Bool(on) => Start::Flip(Value::Bool(!on)),
        Value::Number(_) => Start::Edit(CellKind::Number),
        Value::Sequence(_) => Start::Edit(CellKind::List),
        Value::String(text) if day_of(text).is_some() => Start::Edit(CellKind::Date),
        Value::String(text) if text.trim().is_empty() && control == PropertyControl::Date => {
            Start::Edit(CellKind::Date)
        }
        Value::String(_) => Start::Edit(CellKind::Text),
        Value::Null => match control {
            PropertyControl::Bool => Start::Flip(Value::Bool(true)),
            PropertyControl::Date => Start::Edit(CellKind::Date),
            PropertyControl::Select | PropertyControl::Plain => Start::Edit(CellKind::Open),
        },
        Value::Mapping(_) | Value::Tagged(_) => Start::Leave,
    }
}

/// The day a value starts with: `2026-12-18`, `2026-12-18T09:30` or
/// `2026-12-18 09:30`.
fn day_of(text: &str) -> Option<chrono::NaiveDate> {
    let text = text.trim();
    let day = text.get(..10)?;
    let mut rest = text[10..].chars();
    let timed = match rest.next() {
        None => true,
        Some('T') => true,
        Some(' ') => rest.next().is_some_and(|ch| ch.is_ascii_digit()),
        Some(_) => false,
    };
    if !timed {
        return None;
    }
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
}

/// A picked day as the cell writes it. A time the value had stays.
fn day_text(day: chrono::NaiveDate, was: &str) -> String {
    let time = match day_of(was) {
        Some(_) => &was.trim()[10..],
        None => "",
    };
    format!("{}{time}", day.format("%Y-%m-%d"))
}

/// One typed value with the type it reads as: a number, yes or no, or text.
/// A link keeps its brackets.
fn scalar(text: &str) -> Value {
    match text {
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        _ => {}
    }
    if plain_number(text) {
        if let Ok(number @ Value::Number(_)) = serde_yaml::from_str::<Value>(text) {
            return number;
        }
    }
    Value::String(text.to_string())
}

/// Digits as a number is written by hand: `7`, `-3`, `1.5`. A code such as
/// `007`, and what only YAML reads as a number (`1e3`, `0x10`, `1_000`),
/// stays the text that was typed.
fn plain_number(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
    let all_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    all_digits(whole) && all_digits(fraction) && (whole == "0" || !whole.starts_with('0'))
}

/// The number YAML reads in a text that is nothing else.
fn yaml_number(text: &str) -> Option<Value> {
    let alone = !text.contains(char::is_whitespace);
    let value = alone.then(|| serde_yaml::from_str::<Value>(text).ok())?;
    value.filter(Value::is_number)
}

/// The value read from `text`, with its numbers as they were typed: `1.20` is
/// the number 1.2. In a list, what `was` a number stays one, also where only
/// YAML reads it so, such as `1e3`.
pub(crate) fn as_typed(value: Value, text: &str, was: Option<&Written>) -> Written {
    let text = text.trim();
    let number = |value: &Value, text: &str| {
        let number = yaml_number(text)?;
        let same = value.is_number() && value.as_f64() == number.as_f64();
        let held = || {
            let was = was.and_then(|was| was.value.as_sequence().zip(was.shown().as_sequence()));
            was.into_iter()
                .flat_map(|(values, texts)| values.iter().zip(texts))
                .find(|(_, shown)| shown.as_str() == Some(text))
                .is_some_and(|(value, _)| value.is_number())
        };
        (same || held()).then(|| (number, Value::from(text)))
    };
    match &value {
        Value::Number(_) => {
            if let Some((value, text)) = number(&value, text) {
                return Written::new(value, text);
            }
        }
        Value::Sequence(values) => {
            if bracketed(text).as_ref() == Some(&value) {
                return properties::written_list(text, value);
            }
            let items = items(text);
            if items.len() == values.len() {
                let (values, texts) = values
                    .iter()
                    .zip(items)
                    .map(|(value, item)| {
                        number(value, item).unwrap_or_else(|| (value.clone(), value.clone()))
                    })
                    .unzip();
                return Written::new(Value::Sequence(values), Value::Sequence(texts));
            }
        }
        _ => {}
    }
    value.into()
}

/// The value a field's text is written as. An empty field clears the
/// property.
pub(crate) fn typed(kind: CellKind, text: &str) -> Value {
    let text = text.trim();
    if text.is_empty() {
        return Value::Null;
    }
    match kind {
        CellKind::Text | CellKind::Date => Value::String(text.to_string()),
        CellKind::Open => bracketed(text).unwrap_or_else(|| scalar(text)),
        CellKind::Number => yaml_number(text).unwrap_or_else(|| Value::String(text.to_string())),
        CellKind::List => {
            let items: Vec<Value> = items(text).into_iter().map(scalar).collect();
            if items.is_empty() {
                Value::Null
            } else {
                Value::Sequence(items)
            }
        }
    }
}

/// A list typed in brackets. `[a, b]` is one, and `[[a]]` is a link.
fn bracketed(text: &str) -> Option<Value> {
    if !text.starts_with('[') || text.starts_with("[[") {
        return None;
    }
    let list = serde_yaml::from_str::<Value>(text).ok()?;
    list.is_sequence().then_some(list)
}

/// The values of a list as typed, without the commas. A comma inside a
/// link's brackets belongs to the link.
fn items(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let (mut depth, mut from) = (0usize, 0usize);
    for (at, ch) in text.char_indices() {
        match ch {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                found.push(&text[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    found.push(&text[from..]);
    found
        .into_iter()
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect()
}

/// The values a column holds as text, most used first. A column of links
/// or numbers offers nothing: its cells do not show what the notes say.
fn column_choices(rows: &[Row], col: usize) -> Vec<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut count = |value: &str| {
        let value = value.trim();
        if !value.is_empty() && value.chars().count() <= CHOICE_CHARS {
            *counts.entry(value.to_string()).or_default() += 1;
        }
    };
    for cell in rows.iter().filter_map(|row| row.cells.get(col)) {
        if cell.link.is_some() || cell.text != cell.lit.display() {
            continue;
        }
        match &cell.lit {
            Lit::Str(text) if day_of(text).is_none() => count(text),
            Lit::List(values) => {
                for value in values {
                    if let Lit::Str(text) = value {
                        count(text);
                    }
                }
            }
            _ => {}
        }
    }
    let mut ranked: Vec<(String, usize)> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked.into_iter().map(|(value, _)| value).collect()
}

/// What of a list's text is still being typed: the part after the last
/// comma. A list as the note has it is whole, with nothing being typed.
fn typing<'a>(text: &'a str, raw: &str) -> (&'a str, &'a str) {
    if text.trim() == raw.trim() {
        return (text, "");
    }
    match text.rfind(',') {
        Some(comma) => (&text[..comma], text[comma + 1..].trim()),
        None => ("", text.trim()),
    }
}

/// Whether choosing `choice` in a field of this kind writes that one value
/// back. Another note's `"coast, harbour"` would split into two in a list,
/// and its `"true"` would turn into a tick in an empty cell.
fn round_trips(kind: CellKind, choice: &str) -> bool {
    if choice.contains(['\n', '\r']) {
        return false;
    }
    let whole = Value::String(choice.to_string());
    match typed(kind, choice) {
        Value::Sequence(values) => values == [whole],
        value => value == whole,
    }
}

/// The values to offer under the field for what it holds now.
fn offered(kind: CellKind, choices: &[String], text: &str, raw: &str) -> Vec<String> {
    let matches = |choice: &&String, typed: &str| {
        typed.is_empty() || choice.to_lowercase().contains(&typed.to_lowercase())
    };
    match kind {
        CellKind::List => {
            let (kept, typed) = typing(text, raw);
            let kept = items(kept);
            choices
                .iter()
                .filter(|choice| !kept.contains(&choice.as_str()) && choice.as_str() != typed)
                .filter(|choice| matches(choice, typed))
                .filter(|choice| round_trips(kind, choice))
                .take(OFFERED)
                .cloned()
                .collect()
        }
        CellKind::Text | CellKind::Open if choices.len() <= SELECT_VALUES => {
            // The value as it stands narrows nothing: every choice shows.
            let typed = if text.trim() == raw.trim() {
                ""
            } else {
                text.trim()
            };
            choices
                .iter()
                .filter(|choice| matches(choice, typed))
                .filter(|choice| choice.as_str() != text.trim())
                .filter(|choice| round_trips(kind, choice))
                .take(OFFERED)
                .cloned()
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The field's text once a value is taken from the list under it.
fn with_choice(kind: CellKind, text: &str, raw: &str, choice: &str) -> String {
    if kind != CellKind::List {
        return choice.to_string();
    }
    let (kept, _) = typing(text, raw);
    let mut values: Vec<&str> = items(kept);
    values.push(choice);
    values.join(", ")
}

/// The cell a key moves to: a row up or down in the same column, or the
/// next column that shows a property, on into the row after the last.
fn step_from(grid: &Grid, at: &CellAt, step: Step) -> Option<CellAt> {
    let row = grid.rows.iter().position(|path| *path == at.path)?;
    let col = grid.cols.iter().position(|(col, _)| *col == at.col)?;
    let (row, col) = match step {
        Step::Stay => return None,
        Step::Up => (row.checked_sub(1)?, col),
        Step::Down => (row + 1, col),
        Step::Right if col + 1 < grid.cols.len() => (row, col + 1),
        Step::Right => (row + 1, 0),
        Step::Left if col > 0 => (row, col - 1),
        Step::Left => (row.checked_sub(1)?, grid.cols.len() - 1),
    };
    let (col, prop) = grid.cols.get(col)?;
    Some(CellAt {
        path: grid.rows.get(row)?.clone(),
        col: *col,
        prop: prop.clone(),
    })
}

impl BaseView {
    /// The field every cell is edited in.
    pub(super) fn cell_parts(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Subscription) {
        let field = cx.new(|cx| InputState::new(window, cx));
        let field_sub = cx.subscribe_in(
            &field,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                // Focus that went elsewhere keeps what was typed.
                InputEvent::Blur => this.cell_blurred(window, cx),
                InputEvent::Change => {
                    if let Some(edit) = &mut this.cell_edit {
                        edit.chosen = None;
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } | InputEvent::Focus => {}
            },
        );
        (field, field_sub)
    }

    /// A click on a cell: a yes-or-no value flips, anything else gets the
    /// field. A cell left open is written first.
    pub(super) fn begin_cell(&mut self, at: CellAt, window: &mut Window, cx: &mut Context<Self>) {
        self.cell_by_keys = self.places.focus.is_focused(window);
        self.places.go_to(Place::Cell(at.path.clone(), at.col));
        if !self.open_cell(at, true, window, cx) && !self.caret_beside(cx) {
            self.places.focus.focus(window, cx);
        }
    }

    /// Gives a cell the field. `false` when it gets none: a yes-or-no value,
    /// which only a click changes, and a value that is changed in the note.
    fn open_cell(
        &mut self,
        at: CellAt,
        clicked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.write_cell(window, cx);
        let Some(workspace) = self.workspace.upgrade() else {
            return false;
        };
        let before = workspace.update(cx, |ws, cx| {
            // The note's preview would lie over the field and what it offers.
            ws.hide_peek(&crate::app::PeekKind::Note(at.path.clone()), cx);
            ws.base_cell.take()
        });
        // A cell in another database can be open still, out of sight.
        let before = before.and_then(|(view, _)| view.upgrade());
        if let Some(before) = before.filter(|view| *view != cx.entity()) {
            before.update(cx, |view, cx| view.write_cell(window, cx));
        }
        if !crate::folder::home::is_note(&at.path) {
            if clicked {
                workspace.update(cx, |ws, cx| {
                    ws.note_status(
                        ws.language()
                            .text("Only notes have properties", "Bare notater har egenskaper"),
                        cx,
                    )
                });
            }
            return false;
        }
        let ws = workspace.read(cx);
        if let Some(problem) = ws.no_properties(&at.path, cx) {
            if clicked {
                self.leave_to_the_note(&at, problem.to_owned(), cx);
            }
            return false;
        }
        let value = at.value(ws, cx);
        let control = self
            .vault
            .read(cx)
            .property_schema
            .control_for(&at.prop, &value.value);
        let kind = match start(control, &value.value) {
            Start::Flip(value) => {
                if clicked {
                    workspace.update(cx, |ws, cx| at.write(value.into(), "", ws, window, cx));
                    self.row_changed(&at.path, cx);
                }
                return false;
            }
            Start::Leave => {
                if clicked {
                    let problem = workspace.read(cx).language().pick(
                        format!(
                            "{} has several lines or parts. Change it in the note.",
                            at.prop
                        ),
                        format!(
                            "{} har flere linjer eller deler. Endre det i notatet.",
                            at.prop
                        ),
                    );
                    self.leave_to_the_note(&at, problem, cx);
                }
                return false;
            }
            Start::Edit(kind) => kind,
        };
        let mut raw = properties::display_value(value.shown());
        let choices = match kind {
            CellKind::Text | CellKind::Open | CellKind::List => {
                column_choices(&self.computed(cx).rows, at.col)
            }
            _ => Vec::new(),
        };
        let language = workspace.read(cx).language();
        let name = self.field_name(&at, language, cx);
        let (mut day, mut day_subs) = (None, Vec::new());
        if kind == CellKind::Date {
            let today = chrono::Local::now().date_naive();
            let field =
                cx.new(|cx| DateField::new(today, language, window, cx).named(name.clone()));
            if let Some(was) = day_of(&raw) {
                field.update(cx, |field, cx| field.set_date(was, window, cx));
            }
            day_subs.push(cx.subscribe_in(
                &field,
                window,
                |this, _, picked: &DayPicked, window, cx| this.pick_day(picked.0, window, cx),
            ));
            let focus = field.read(cx).focus_handle(cx);
            day_subs.push(cx.on_blur(&focus, window, Self::cell_blurred));
            DateField::focus(&field, window, cx);
            day = Some(field);
        } else {
            self.cell_input.update(cx, |field, cx| {
                field.set_value(raw.clone(), window, cx);
                field.focus(window, cx);
            });
            // What the field holds is what "unchanged" is measured against.
            raw = self.cell_input.read(cx).value().to_string();
        }
        // The arrows go on from here when the field closes.
        self.places.go_to(Place::Cell(at.path.clone(), at.col));
        self.cell_edit = Some(CellEdit {
            at,
            name,
            kind,
            was: value,
            raw,
            choices,
            chosen: None,
            day,
            _day: day_subs,
        });
        let cell = (cx.weak_entity(), self.cell_focus(cx));
        workspace.update(cx, |ws, _| ws.base_cell = Some(cell));
        cx.notify();
        true
    }

    /// Return goes on to the field of the next row, so the name says whose
    /// value it is, as that of the closed cell does.
    fn field_name(&mut self, at: &CellAt, lang: Language, cx: &mut Context<Self>) -> SharedString {
        let computed = self.computed(cx);
        let row = computed.rows.iter().find(|row| row.path == at.path);
        let title = row.map_or_else(
            || stem_of(&at.path.to_string_lossy()),
            |row| row_title(&computed, row),
        );
        format!("{} {} · {title}", lang.text("Edit", "Rediger"), at.prop).into()
    }

    /// A click on a value that is changed in the note says why, and opens it.
    fn leave_to_the_note(&mut self, at: &CellAt, problem: String, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let path = at.path.clone();
        workspace.update(cx, |ws, cx| {
            ws.note_action(
                problem,
                ws.language().text("Open", "Åpne"),
                move |ws, window, cx| ws.open_document_pub(path.clone(), window, cx),
                cx,
            );
        });
    }

    /// What the open cell would be written as: the field's text, or the day
    /// the date field reads. `None` when it reads no day from what is typed.
    fn cell_text(&self, cx: &App) -> Option<String> {
        let edit = self.cell_edit.as_ref()?;
        let Some(day) = &edit.day else {
            return Some(self.cell_input.read(cx).value().to_string());
        };
        let day = day.read(cx);
        if day.text(cx).trim().is_empty() {
            return Some(String::new());
        }
        day.resolve(cx).map(|picked| day_text(picked, &edit.raw))
    }

    /// Focus left the field: what was typed is kept, unless a newer cell
    /// has the field by now.
    pub(crate) fn cell_blurred(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pressed = (self.workspace.upgrade()).is_some_and(|ws| ws.read(cx).pressed);
        if !pressed && !self.cell_focused(window, cx) {
            self.write_cell(window, cx);
        }
    }

    fn cell_focus(&self, cx: &App) -> FocusHandle {
        let day = self.cell_edit.as_ref().and_then(|edit| edit.day.as_ref());
        match day {
            Some(day) => day.read(cx).focus_handle(cx),
            None => self.cell_input.read(cx).focus_handle(cx),
        }
    }

    fn cell_focused(&self, window: &Window, cx: &App) -> bool {
        self.cell_focus(cx).is_focused(window)
    }

    /// The open cell's text, when it changed. Text that names no day changes
    /// nothing.
    fn unwritten(&self, cx: &App) -> Option<Unwritten> {
        let edit = self.cell_edit.as_ref()?;
        let text = self.cell_text(cx)?.trim().to_owned();
        (text != edit.raw.trim()).then(|| Unwritten {
            at: edit.at.clone(),
            was: edit.was.clone(),
            value: as_typed(typed(edit.kind, &text), &text, Some(&edit.was)),
            text,
        })
    }

    /// Writes the open cell if its text changed, and closes it. `false` when
    /// it could not be written, which is said.
    fn write_cell(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let unwritten = self.unwritten(cx);
        if self.cell_edit.take().is_none() {
            return true;
        }
        self.cell_grid = None;
        cx.notify();
        let Some(workspace) = self.workspace.upgrade() else {
            return true;
        };
        workspace.update(cx, |ws, _| ws.base_cell = None);
        let Some(cell) = unwritten else {
            return true;
        };
        let id = cx.entity_id();
        let written = workspace.update(cx, |ws, cx| cell.write(id, ws, window, cx));
        self.row_changed(&cell.at.path, cx);
        written
    }

    /// Writes the open cell for `ws`, which is about to save or close notes,
    /// and leaves it open. `false` when it could not be, which is said.
    pub(crate) fn put_cell(
        this: &Entity<Self>,
        ws: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let Some(cell) = this.read(cx).unwritten(cx) else {
            return true;
        };
        if !cell.write(this.entity_id(), ws, window, cx) {
            this.update(cx, |view, cx| {
                // A cell out of sight has no Escape to let go of it, and the
                // window could never close.
                if !view.cell_focused(window, cx) {
                    view.cell_edit = None;
                    cx.notify();
                }
            });
            return false;
        }
        // The note can be saved before its editor says it changed.
        if let Some(doc) = ws.doc_at(&cell.at.path, cx) {
            doc.update(cx, |doc, cx| doc.on_edited(window, cx));
        }
        let was = cell.at.value(ws, cx);
        this.update(cx, |view, cx| {
            if let Some(edit) = &mut view.cell_edit {
                (edit.was, edit.raw) = (was, cell.text);
            }
            view.row_changed(&cell.at.path, cx);
        });
        true
    }

    /// The row shows the new value now, not when the watcher reports it.
    fn row_changed(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.row_cache.remove(path);
        self.notes_epoch += 1;
        cx.notify();
    }

    /// Writes the open cell and moves on, or gives the keys back when there is
    /// nowhere to go.
    pub(super) fn leave_cell(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.cell_edit.as_ref().map(|edit| edit.at.clone());
        let grid = self.cell_grid.take();
        let written = self.write_cell(window, cx);
        let next = |at: &CellAt| grid.as_ref().and_then(|grid| step_from(grid, at, step));
        let mut to = from.as_ref().and_then(next);
        // Arriving is not a click: the keys pass a tick box by.
        while let Some(at) = to {
            if self.open_cell(at.clone(), false, window, cx) {
                return;
            }
            to = next(&at);
        }
        if written {
            self.give_back_keys(window, cx);
        } else if let Some(workspace) = self.workspace.upgrade() {
            // Not in the note: the next keys can still be meant for the cell.
            workspace.update(cx, |ws, cx| ws.rest_keyboard(window, cx));
        }
    }

    /// Escape: the note stays as it was.
    pub(super) fn cancel_cell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cell_edit.take().is_some() {
            self.cell_grid = None;
            self.give_back_keys(window, cx);
            cx.notify();
        }
    }

    /// To the arrows in the table when the cell was opened there, else to the
    /// caret in the note around it. A note without one would take the next
    /// letter on its first line, so the arrows have it then too.
    fn give_back_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cell_by_keys || !self.caret_beside(cx) {
            self.places.focus.focus(window, cx);
        } else if let Some(workspace) = self.workspace.upgrade() {
            workspace.update(cx, |ws, cx| ws.refocus(window, cx));
        }
    }

    fn caret_beside(&self, cx: &App) -> bool {
        (self.workspace.upgrade()).is_some_and(|ws| ws.read(cx).has_caret(cx))
    }

    fn offered(&self, cx: &App) -> Vec<String> {
        let Some(edit) = &self.cell_edit else {
            return Vec::new();
        };
        let text = self.cell_input.read(cx).value().to_string();
        offered(edit.kind, &edit.choices, &text, &edit.raw)
    }

    /// Enter takes the offered value the arrow keys are on, or writes and
    /// goes a row down. Text that names no day keeps the date field open.
    fn cell_enter(&mut self, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.cell_text(cx).is_none() {
            if let Some(day) = self.cell_edit.as_ref().and_then(|edit| edit.day.clone()) {
                day.update(cx, |day, cx| day.refuse(cx));
            }
            return;
        }
        let chosen = self
            .cell_edit
            .as_ref()
            .and_then(|edit| edit.chosen)
            .and_then(|ix| self.offered(cx).into_iter().nth(ix));
        match chosen {
            Some(choice) => self.take_choice(&choice, window, cx),
            None => self.leave_cell(if shift { Step::Up } else { Step::Down }, window, cx),
        }
    }

    /// A value taken from the list: a list goes on being typed, anything
    /// else is written.
    fn take_choice(&mut self, choice: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &mut self.cell_edit else {
            return;
        };
        edit.chosen = None;
        let (kind, raw) = (edit.kind, edit.raw.clone());
        let text = self.cell_input.read(cx).value().to_string();
        let text = with_choice(kind, &text, &raw, choice);
        self.cell_input
            .update(cx, |field, cx| field.set_value(text, window, cx));
        if kind == CellKind::List {
            cx.notify();
        } else {
            self.leave_cell(Step::Stay, window, cx);
        }
    }

    /// Moves along the offered values. `false` when there are none, so the
    /// key does what it does in a field.
    fn move_choice(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let count = self.offered(cx).len();
        let Some(edit) = &mut self.cell_edit else {
            return false;
        };
        if count == 0 {
            return false;
        }
        edit.chosen = match (edit.chosen, down) {
            (None, true) => Some(0),
            (None, false) => Some(count - 1),
            (Some(ix), true) if ix + 1 < count => Some(ix + 1),
            (Some(ix), false) if ix > 0 => Some(ix - 1),
            // Past either end the field has the keys again.
            _ => None,
        };
        match edit.chosen {
            Some(ix) => {
                let row = ["base-cell-popup".into(), ("base-cell-choice", ix).into()];
                arrows_came_to("base-cell-field", row, window, cx);
            }
            None => back_to_field(window, cx),
        }
        cx.notify();
        true
    }

    /// A day clicked in the month: written at once. The date field already
    /// reads that day.
    fn pick_day(&mut self, _day: chrono::NaiveDate, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_cell(Step::Stay, window, cx);
    }

    /// The cell that is being edited: a field over it, and under the field
    /// the column's values or a calendar.
    pub(super) fn cell_field(
        &self,
        sizes: &[Option<f32>],
        col: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let ui = Metrics::get(cx);
        let Some(edit) = &self.cell_edit else {
            return div().into_any_element();
        };
        let offered = self.offered(cx);
        let chosen = edit.chosen;
        let popup = if let Some(day) = &edit.day {
            Some(
                div()
                    .w(px(248.))
                    .p_1()
                    .child(day.clone())
                    .into_any_element(),
            )
        } else if offered.is_empty() {
            None
        } else {
            Some(
                v_flex()
                    .min_w(px(160.))
                    .max_w(px(280.))
                    .children(offered.into_iter().enumerate().map(|(ix, choice)| {
                        let selected = chosen == Some(ix);
                        div()
                            .id(("base-cell-choice", ix))
                            .role(Role::ListBoxOption)
                            .aria_label(choice.clone())
                            .aria_selected(selected)
                            .h(ui.row)
                            .px_2()
                            .flex()
                            .items_center()
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_label()
                            .truncate()
                            .when(selected, |row| {
                                row.bg(theme.accent)
                                    .text_color(theme.accent_foreground)
                                    .font_medium()
                            })
                            .when(!selected, |row| {
                                row.hover(|row| row.bg(theme.accent.opacity(0.5)))
                            })
                            .on_click(cx.listener({
                                let choice = choice.clone();
                                move |this, _, window, cx| this.take_choice(&choice, window, cx)
                            }))
                            .child(choice)
                    }))
                    .into_any_element(),
            )
        };
        sized_cell(div().id("base-cell-field"), sizes, col)
            .map(|cell| crate::app::away_from_caret(cell, &self.workspace))
            .relative()
            .text_label()
            .capture_action::<input::Enter>(cx.listener(
                |this, enter: &input::Enter, window, cx| {
                    cx.stop_propagation();
                    this.cell_enter(enter.shift, window, cx);
                },
            ))
            .capture_action::<input::IndentInline>(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.leave_cell(Step::Right, window, cx);
            }))
            .capture_action::<input::OutdentInline>(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.leave_cell(Step::Left, window, cx);
            }))
            .capture_action::<input::Escape>(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.cancel_cell(window, cx);
            }))
            .capture_action::<input::MoveUp>(cx.listener(|this, _, window, cx| {
                if this.move_choice(false, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action::<input::MoveDown>(cx.listener(|this, _, window, cx| {
                if this.move_choice(true, window, cx) {
                    cx.stop_propagation();
                }
            }))
            // A click in the field is not a click on the row, nor is one that
            // began in it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            // Holds the row's height while the field lies over the cell.
            .child(div().invisible().child("\u{a0}"))
            .child(
                h_flex()
                    .absolute()
                    .top(px(-4.))
                    .bottom(px(-4.))
                    .left(px(-5.))
                    .right(px(-1.))
                    .items_center()
                    .px_1()
                    .rounded(px(4.))
                    .bg(theme.background)
                    .border_1()
                    .border_color(theme.ring)
                    .map(|field| match &edit.day {
                        // The day is typed under the cell; the cell shows
                        // what the note has.
                        Some(_) => field.child(
                            div()
                                .px_1()
                                .truncate()
                                .text_color(theme.foreground)
                                .child(edit.raw.clone()),
                        ),
                        None => field.child(
                            Input::new(&self.cell_input)
                                .aria_label(edit.name.clone())
                                .xsmall()
                                .text_size(ui.label)
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .flex_1()
                                .min_w_0(),
                        ),
                    }),
            )
            .when_some(popup, |cell, popup| {
                cell.child(
                    div().absolute().top_full().left(px(-9.)).child(
                        deferred(
                            anchored().snap_to_window_with_margin(px(8.)).child(
                                div()
                                    .id("base-cell-popup")
                                    .occlude()
                                    .mt(px(6.))
                                    .p_1()
                                    .bg(theme.popover)
                                    .text_color(theme.popover_foreground)
                                    .border_1()
                                    .border_color(theme.border)
                                    .rounded(theme.radius)
                                    .shadow_md()
                                    // The field keeps the keys while the
                                    // pointer works under it.
                                    .capture_any_mouse_down(|_, window, _| window.prevent_default())
                                    .child(popup),
                            ),
                        )
                        .with_priority(1),
                    ),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: the GPUI glob import there shadows `#[test]`.
    use super::{
        column_choices, day_text, offered, scalar, start, step_from, typed, typed_over,
        with_choice, Cell, CellAt, CellKind, Grid, Lit, PathBuf, PropertyControl, Row, Start, Step,
        Value, CHOICE_CHARS, OFFERED, SELECT_VALUES,
    };

    fn cell(lit: Lit) -> Cell {
        Cell {
            text: lit.display(),
            link: None,
            lit,
            written: None,
        }
    }

    fn row(name: &str, cells: Vec<Cell>) -> Row {
        Row {
            line: None,
            path: PathBuf::from(name),
            cells,
            cover: None,
        }
    }

    fn text(value: &str) -> Value {
        Value::String(value.into())
    }

    #[test]
    fn a_click_flips_yes_or_no_and_gives_everything_else_a_field() {
        let plain = PropertyControl::Plain;
        assert_eq!(
            start(plain, &Value::Bool(true)),
            Start::Flip(Value::Bool(false))
        );
        assert_eq!(
            start(PropertyControl::Bool, &Value::Null),
            Start::Flip(Value::Bool(true))
        );
        assert_eq!(start(plain, &text("draft")), Start::Edit(CellKind::Text));
        assert_eq!(start(plain, &Value::Null), Start::Edit(CellKind::Open));
        assert_eq!(
            start(plain, &Value::Number(3.into())),
            Start::Edit(CellKind::Number)
        );
        assert_eq!(
            start(plain, &Value::Sequence(vec![text("a")])),
            Start::Edit(CellKind::List)
        );
        assert_eq!(
            start(plain, &text("2026-12-18")),
            Start::Edit(CellKind::Date)
        );
        assert_eq!(
            start(plain, &text("2026-12-18T09:30")),
            Start::Edit(CellKind::Date)
        );
        // A column of days gives an empty cell the calendar too.
        assert_eq!(
            start(PropertyControl::Date, &Value::Null),
            Start::Edit(CellKind::Date)
        );
        assert_eq!(
            start(plain, &text("2026-12-18 09:30")),
            Start::Edit(CellKind::Date)
        );
        assert_eq!(
            start(plain, &text("2026-12-18 was cold")),
            Start::Edit(CellKind::Text)
        );
        assert_eq!(
            start(plain, &text("2026-12-180")),
            Start::Edit(CellKind::Text)
        );
    }

    #[test]
    fn a_value_one_line_cannot_hold_is_left_to_the_note() {
        let plain = PropertyControl::Plain;
        let list = |values: &[Value]| Value::Sequence(values.to_vec());
        // Line breaks would be lost in a field.
        assert_eq!(start(plain, &text("first\nsecond")), Start::Leave);
        assert_eq!(start(plain, &list(&[text("a\nb")])), Start::Leave);
        let mapping: Value = serde_yaml::from_str("a: 1\nb: 2").unwrap();
        assert_eq!(start(plain, &mapping), Start::Leave);
        assert_eq!(start(plain, &list(&[mapping])), Start::Leave);
        assert_eq!(start(plain, &list(&[list(&[text("a")])])), Start::Leave);
        // A comma in a value would split it in two on the way back.
        assert_eq!(start(plain, &list(&[text("Oslo, Norway")])), Start::Leave);
        // Text that reads as a number or yes-or-no would change its type.
        assert_eq!(start(plain, &list(&[text("2024")])), Start::Leave);
        assert_eq!(start(plain, &list(&[text("true")])), Start::Leave);
        assert_eq!(start(plain, &list(&[text("")])), Start::Leave);
        // What comes back the same gets the field.
        assert_eq!(
            start(
                plain,
                &list(&[
                    text("sea"),
                    Value::Number(3.into()),
                    text("[[Ferry, the last]]"),
                    text("007"),
                ])
            ),
            Start::Edit(CellKind::List)
        );
    }

    #[test]
    fn only_a_number_written_by_hand_is_a_number() {
        assert_eq!(scalar("7"), Value::Number(7.into()));
        assert_eq!(scalar("-3"), Value::Number((-3).into()));
        assert_eq!(scalar("1.50"), Value::Number(1.5.into()));
        assert_eq!(scalar("0"), Value::Number(0.into()));
        for kept in [
            "007", "1e3", "0x10", "1_000", "+4", ".5", "5.", "-", "1.2.3", "True", "~",
        ] {
            assert_eq!(scalar(kept), text(kept), "{kept}");
        }
        assert_eq!(scalar("true"), Value::Bool(true));
        assert_eq!(scalar("false"), Value::Bool(false));
    }

    #[test]
    fn typed_text_keeps_the_type_the_value_had() {
        assert_eq!(typed(CellKind::Text, " 12 "), text("12"));
        assert_eq!(typed(CellKind::Text, "true"), text("true"));
        assert_eq!(typed(CellKind::Number, "12"), Value::Number(12.into()));
        assert_eq!(typed(CellKind::Number, "1.5"), Value::Number(1.5.into()));
        assert_eq!(typed(CellKind::Number, "soon"), text("soon"));
        assert_eq!(typed(CellKind::Date, "2026-12-18"), text("2026-12-18"));
        for kind in [
            CellKind::Text,
            CellKind::Open,
            CellKind::Number,
            CellKind::List,
            CellKind::Date,
        ] {
            assert_eq!(typed(kind, "  "), Value::Null, "{kind:?}");
        }
    }

    #[test]
    fn an_empty_cell_takes_the_type_of_what_is_typed() {
        assert_eq!(typed(CellKind::Open, "7"), Value::Number(7.into()));
        assert_eq!(typed(CellKind::Open, "false"), Value::Bool(false));
        assert_eq!(typed(CellKind::Open, "draft"), text("draft"));
        assert_eq!(typed(CellKind::Open, "key: value"), text("key: value"));
        // A link is text with its brackets, not a list in a list.
        assert_eq!(typed(CellKind::Open, "[[Ferry]]"), text("[[Ferry]]"));
        assert_eq!(typed(CellKind::Open, "- a"), text("- a"));
        assert_eq!(
            typed(CellKind::Open, "[sea, 2]"),
            Value::Sequence(vec![text("sea"), Value::Number(2.into())])
        );
    }

    #[test]
    fn a_list_is_split_at_commas_outside_links() {
        assert_eq!(
            typed(CellKind::List, "sea, 3, [[Ferry, the last]] ,"),
            Value::Sequence(vec![
                text("sea"),
                Value::Number(3.into()),
                text("[[Ferry, the last]]"),
            ])
        );
        assert_eq!(typed(CellKind::List, " , "), Value::Null);
        assert_eq!(
            typed(CellKind::List, "[x] rope, sail"),
            Value::Sequence(vec![text("[x] rope"), text("sail")])
        );
        let list = Value::Sequence(vec![text("a")]);
        for (typed, items) in [
            ("['Smith, John', '7']", vec![text("Smith, John"), text("7")]),
            ("[]", vec![]),
            ("[x] rope, sail", vec![text("[x] rope"), text("sail")]),
            ("[[A]], [[B]]", vec![text("[[A]]"), text("[[B]]")]),
        ] {
            assert_eq!(typed_over(Some(&list), typed), Value::Sequence(items));
        }
        assert_eq!(typed_over(Some(&text("12")), "13"), text("13"));
        assert_eq!(typed_over(Some(&text("a")), "13"), Value::Number(13.into()));
    }

    #[test]
    fn a_picked_day_keeps_the_time_the_value_had() {
        let day = chrono::NaiveDate::from_ymd_opt(2027, 1, 4).unwrap();
        assert_eq!(day_text(day, "2026-12-18"), "2027-01-04");
        assert_eq!(day_text(day, "2026-12-18T09:30"), "2027-01-04T09:30");
        assert_eq!(day_text(day, ""), "2027-01-04");
        assert_eq!(day_text(day, "soon"), "2027-01-04");
    }

    #[test]
    fn a_column_offers_the_values_it_holds_most_used_first() {
        let rows = vec![
            row("a", vec![cell(Lit::Str("draft".into()))]),
            row("b", vec![cell(Lit::Str("done".into()))]),
            row("c", vec![cell(Lit::Str("done".into()))]),
            row("d", vec![cell(Lit::Null)]),
            row(
                "e",
                vec![cell(Lit::List(vec![
                    Lit::Str("sea".into()),
                    Lit::Str("done".into()),
                ]))],
            ),
            row("f", vec![cell(Lit::Num(4.0))]),
            row("g", vec![cell(Lit::Str("2026-12-18".into()))]),
            row("h", vec![cell(Lit::Str("x".repeat(CHOICE_CHARS + 1)))]),
        ];
        assert_eq!(column_choices(&rows, 0), ["done", "draft", "sea"]);
        assert!(column_choices(&rows, 1).is_empty());
    }

    #[test]
    fn a_choice_is_offered_only_where_it_comes_back_as_itself() {
        let choices: Vec<String> = ["sea", "coast, harbour", "true", "42", "[draft]"]
            .map(String::from)
            .into();
        // In a list a comma splits, and `true` and `42` stop being text.
        assert_eq!(
            offered(CellKind::List, &choices, "", ""),
            ["sea", "[draft]"]
        );
        // A text cell keeps whatever it is given as text.
        assert_eq!(offered(CellKind::Text, &choices, "", "").len(), 5);
        // An empty cell reads what is typed, so only plain text is safe.
        assert_eq!(
            offered(CellKind::Open, &choices, "", ""),
            ["sea", "coast, harbour"]
        );
        for choice in offered(CellKind::List, &choices, "", "") {
            let text = with_choice(CellKind::List, "sea", "sea", &choice);
            if let Value::Sequence(values) = typed(CellKind::List, &text) {
                assert_eq!(values.last(), Some(&Value::String(choice)));
            }
        }
    }

    #[test]
    fn a_column_of_links_offers_nothing() {
        let linked = Cell {
            text: "Ferry".into(),
            link: Some(PathBuf::from("/vault/Ferry.md")),
            lit: Lit::Str("/vault/Ferry.md".into()),
            written: None,
        };
        let named = Cell {
            text: "Ferry, Pier".into(),
            link: None,
            lit: Lit::List(vec![
                Lit::Str("/vault/Ferry.md".into()),
                Lit::Str("/vault/Pier.md".into()),
            ]),
            written: None,
        };
        let rows = vec![row("a", vec![linked]), row("b", vec![named])];
        assert!(column_choices(&rows, 0).is_empty());
    }

    #[test]
    fn the_field_offers_what_matches_and_is_not_there_yet() {
        let choices: Vec<String> = ["done", "draft", "sea"].map(String::from).into();
        // As the note has it, the value narrows nothing and is not offered.
        assert_eq!(
            offered(CellKind::Text, &choices, "draft", "draft"),
            ["done", "sea"]
        );
        assert_eq!(
            offered(CellKind::Text, &choices, "D", "draft"),
            ["done", "draft"]
        );
        assert!(offered(CellKind::Text, &choices, "zzz", "draft").is_empty());
        assert!(offered(CellKind::Number, &choices, "", "").is_empty());
        assert_eq!(
            offered(CellKind::List, &choices, "sea", "sea"),
            ["done", "draft"]
        );
        assert_eq!(
            offered(CellKind::List, &choices, "sea, d", "sea"),
            ["done", "draft"]
        );
        assert_eq!(
            offered(CellKind::List, &choices, "sea, done, dr", "sea"),
            ["draft"]
        );
        // A value typed in full is there already.
        assert!(offered(CellKind::List, &choices, "sea, done", "sea").is_empty());
    }

    #[test]
    fn free_text_is_not_a_choice() {
        let choices: Vec<String> = (0..=SELECT_VALUES).map(|n| format!("value {n}")).collect();
        assert!(offered(CellKind::Text, &choices, "", "").is_empty());
        // A list offers its values however many there are.
        assert_eq!(offered(CellKind::List, &choices, "", "").len(), OFFERED);
    }

    #[test]
    fn a_taken_value_replaces_what_was_being_typed() {
        assert_eq!(with_choice(CellKind::Text, "dr", "", "draft"), "draft");
        assert_eq!(
            with_choice(CellKind::List, "sea", "sea", "done"),
            "sea, done"
        );
        assert_eq!(
            with_choice(CellKind::List, "sea, d", "sea", "done"),
            "sea, done"
        );
        assert_eq!(with_choice(CellKind::List, "d", "", "done"), "done");
        assert_eq!(with_choice(CellKind::List, "", "", "done"), "done");
    }

    #[test]
    fn keys_move_through_the_cells_that_show_a_property() {
        let grid = Grid {
            rows: vec![PathBuf::from("a"), PathBuf::from("b")],
            cols: vec![(1, "status".into()), (3, "due".into())],
        };
        let at = |path: &str, col: usize, prop: &str| CellAt {
            path: PathBuf::from(path),
            col,
            prop: prop.into(),
        };
        let from = at("a", 1, "status");
        assert_eq!(step_from(&grid, &from, Step::Stay), None);
        assert_eq!(step_from(&grid, &from, Step::Up), None);
        assert_eq!(step_from(&grid, &from, Step::Left), None);
        assert_eq!(
            step_from(&grid, &from, Step::Down),
            Some(at("b", 1, "status"))
        );
        assert_eq!(
            step_from(&grid, &from, Step::Right),
            Some(at("a", 3, "due"))
        );
        // Past the last column the next row begins.
        assert_eq!(
            step_from(&grid, &at("a", 3, "due"), Step::Right),
            Some(at("b", 1, "status"))
        );
        assert_eq!(
            step_from(&grid, &at("b", 1, "status"), Step::Left),
            Some(at("a", 3, "due"))
        );
        assert_eq!(step_from(&grid, &at("b", 3, "due"), Step::Right), None);
        assert_eq!(step_from(&grid, &at("b", 3, "due"), Step::Down), None);
        // A row that is no longer on show has no neighbours.
        assert_eq!(step_from(&grid, &at("z", 1, "status"), Step::Down), None);
    }

    #[gpui_kit::test]
    fn a_value_another_program_wrote_is_not_overwritten(cx: &mut gpui_kit::TestAppContext) {
        use super::super::{BaseView, SpecSrc};
        use gpui_kit::AppContext as _;
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::write(root.join("Note.md"), "One.\n").unwrap();
        let boat = root.join("Boat.md");
        std::fs::write(&boat, "---\ntags: [a, b]\n---\n").unwrap();
        crate::headless::start(&crate::settings::Settings::default(), cx);
        let record = crate::headless::open_note(&root, "Note.md", cx);
        let workspace = record.workspace.clone();
        let at = CellAt {
            path: boat.clone(),
            col: 1,
            prop: "tags".into(),
        };
        let view = cx
            .update_window(record.window, |_, window, cx| {
                let vault = cx.new(|cx| crate::vault::Vault::new(cx));
                let spec = SpecSrc::Inline("views:\n  - type: table\n".into());
                let view =
                    cx.new(|cx| BaseView::for_inline(spec, vault, workspace, None, window, cx));
                view.update(cx, |view, cx| {
                    view.begin_cell(at, window, cx);
                    view.cell_input
                        .update(cx, |field, cx| field.set_value("a, b, d", window, cx));
                });
                view
            })
            .unwrap();
        std::fs::write(&boat, "---\ntags: [a, b, c]\n---\n").unwrap();
        cx.update_window(record.window, |_, window, cx| {
            view.update(cx, |view, cx| view.write_cell(window, cx))
        })
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(&boat).unwrap(),
            "---\ntags: [a, b, c]\n---\n"
        );

        // A number has the text it has in the note, and gets the one typed.
        for (note, prop, shown, typed, after) in [
            ("version: 1.10", "version", "1.10", "1.20", "version: 1.20"),
            ("version: 1.1", "version", "1.1", "1.10", "version: 1.10"),
            ("version: 1e3", "version", "1e3", "2e3", "version: 2e3"),
            (
                "tags: [1.10, a]",
                "tags",
                "1.10, a",
                "1.10, b",
                "tags:\n- 1.10\n- b",
            ),
        ] {
            let note = format!("---\n{note}\n---\n");
            std::fs::write(&boat, &note).unwrap();
            for text in [None, Some(typed)] {
                cx.update_window(record.window, |_, window, cx| {
                    view.update(cx, |view, cx| {
                        let at = CellAt {
                            path: boat.clone(),
                            col: 1,
                            prop: prop.into(),
                        };
                        view.begin_cell(at, window, cx);
                        assert_eq!(view.cell_input.read(cx).value().as_ref(), shown);
                        if let Some(text) = text {
                            view.cell_input
                                .update(cx, |field, cx| field.set_value(text, window, cx));
                        }
                        view.write_cell(window, cx);
                    })
                })
                .unwrap();
                let expected = match text {
                    Some(_) => format!("---\n{after}\n---\n"),
                    None => note.clone(),
                };
                assert_eq!(std::fs::read_to_string(&boat).unwrap(), expected);
            }
        }
    }
}
