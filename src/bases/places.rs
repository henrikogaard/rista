//! The keyboard in a table, a board, cards and a list. All of it is one stop
//! for Tab, and the arrows go from one thing to the next, as in the file list
//! and in a table of the kit: a board of a thousand cards would be a thousand
//! stops otherwise. Return does what a click does there.

use super::*;
use gpui_kit::base::ScrollBounce;
use gpui_kit::component::scroll::{ScrollableElement as _, ScrollbarAxis};
use gpui_kit::component::InteractiveElementExt as _;
use std::cell::RefCell;
use std::rc::Rc;

/// How many lines Page Up and Page Down go.
const PAGE: isize = 10;

/// Something on show that a click does something to.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Place {
    /// A column's heading, which sorts.
    Heading(usize),
    /// The band over a group of rows, which folds them, and which one it is of
    /// those that read the same: a text and a list can.
    Band(String, usize),
    Cell(PathBuf, usize),
    /// A card, or a line of the list.
    Note(PathBuf),
    /// New, under the cards of a column.
    New(usize),
}

pub(super) struct Places {
    pub focus: FocusHandle,
    /// How far the rows or the cards are scrolled.
    pub scroll: ScrollHandle,
    /// A table with its headings, which only scroll sideways.
    table: ScrollHandle,
    /// The database itself, when it stands in a note.
    note: Option<(WeakEntity<Workspace>, EntityId)>,
    /// What the pointer was pressed on, for the page around it.
    pressed: Rc<RefCell<Option<Place>>>,
    /// The view these are for.
    view: usize,
    at: Option<Place>,
    /// Where in a line Up and Down keep to, past a shorter one.
    along: usize,
    /// What is on show: line by line, or a board's columns.
    lines: Vec<Vec<Place>>,
    upright: bool,
    /// What had the keyboard when it was drawn last.
    drawn: Rc<RefCell<Option<Place>>>,
}

impl Places {
    pub(super) fn new(
        note: Option<(WeakEntity<Workspace>, EntityId)>,
        table: ScrollHandle,
        cx: &App,
    ) -> Self {
        Self {
            focus: cx.focus_handle().tab_index(0),
            scroll: ScrollHandle::new(),
            table,
            note,
            pressed: Rc::default(),
            view: 0,
            at: None,
            along: 0,
            lines: Vec::new(),
            upright: false,
            drawn: Rc::default(),
        }
    }

    /// Takes what a view shows now. When the thing the arrows were at is gone,
    /// they are at what has its place. A table starts below its headings.
    pub(super) fn show(&mut self, view: usize, lines: Vec<Vec<Place>>, upright: bool) {
        if self.view != view {
            (self.view, self.at, self.lines) = (view, None, Vec::new());
            self.scroll = ScrollHandle::new();
        }
        let gone = |at: &Place| find(&lines, at).is_none();
        if self.at.as_ref().is_none_or(gone) {
            let was = self.at.as_ref().and_then(|at| find(&self.lines, at));
            let (line, ix) = was.unwrap_or_else(|| {
                let headed = matches!(
                    lines.first().and_then(|l| l.first()),
                    Some(Place::Heading(_))
                );
                (usize::from(headed), 0)
            });
            let line = lines.get(line).or(lines.last());
            self.at = line.and_then(|line| line.get(ix).or(line.last())).cloned();
            self.along = ix;
        }
        (self.lines, self.upright) = (lines, upright);
    }

    /// Whether there is anything to go to.
    pub(super) fn any(&self) -> bool {
        self.at.is_some()
    }

    pub(super) fn go_to(&mut self, place: Place) {
        if let Some((_, ix)) = find(&self.lines, &place) {
            self.along = ix;
        }
        self.at = Some(place);
        self.drawn.take();
    }

    /// Goes where a key leads. `false` for a key that leads nowhere.
    pub(super) fn step(&mut self, key: &Keystroke) -> bool {
        let Some((line, ix)) = self.at.as_ref().and_then(|at| find(&self.lines, at)) else {
            return false;
        };
        if key.modifiers.modified() {
            return false;
        }
        // Lines of one thing each, such as a list: Home is the first of them.
        let single = !self.upright && self.lines.iter().all(|line| line.len() == 1);
        let (across, down) = match key.key.as_str() {
            "left" => (-1, 0),
            "right" => (1, 0),
            "up" => (0, -1),
            "down" => (0, 1),
            "pageup" => (0, -PAGE),
            "pagedown" => (0, PAGE),
            "home" if single => (0, -(line as isize)),
            "end" if single => (0, self.lines.len() as isize),
            "home" if self.upright => (0, -(ix as isize)),
            "end" if self.upright => (0, self.lines[line].len() as isize),
            "home" => (-(ix as isize), 0),
            "end" => (self.lines[line].len() as isize, 0),
            _ => return false,
        };
        // A board's columns stand where a table's lines lie.
        let (along, over) = match self.upright {
            true => (down, across),
            false => (across, down),
        };
        let line = line
            .saturating_add_signed(over)
            .min(self.lines.len().saturating_sub(1));
        let last = self.lines[line].len().saturating_sub(1);
        if along != 0 {
            self.along = ix.saturating_add_signed(along).min(last);
        }
        self.at = self.lines[line].get(self.along.min(last)).cloned();
        true
    }

    /// Gives `thing` its role and its name, and the keyboard when the arrows
    /// are at it. It scrolls into sight as a key leads there.
    pub(super) fn stand<E>(
        &self,
        thing: E,
        place: Place,
        name: impl Into<SharedString>,
        sideways: Option<&ScrollHandle>,
        cx: &App,
    ) -> E
    where
        E: StatefulInteractiveElement + ParentElement + Styled,
    {
        let mut thing = thing
            .role(Role::Button)
            .aria_label(name)
            .ring_inside(cx.theme().ring);
        let at = self.is_at(&place);
        if let Some((workspace, _)) = &self.note {
            thing = takes_press(thing, workspace);
            if at {
                // In a note a click leaves the keyboard to the text.
                thing =
                    thing.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
            }
        } else {
            let pressed = self.pressed.clone();
            thing = thing.on_mouse_down(MouseButton::Left, move |_, _, _| {
                pressed.replace(Some(place.clone()));
            });
        }
        if !at {
            return thing;
        }
        thing
            .track_focus(&self.focus.clone().tab_stop(true))
            .on_prepaint(self.follow(sideways))
    }

    /// A press on a database with a page to itself brings the keyboard, and the
    /// arrows go on from what is under the pointer. Fields and buttons there
    /// have taken the press already.
    pub(super) fn press(&mut self, window: &mut Window, cx: &mut App) {
        match self.pressed.take() {
            Some(place) => self.go_to(place),
            None if window.default_prevented() => return,
            None => {}
        }
        self.focus.focus(window, cx);
        window.prevent_default();
    }

    pub(super) fn is_at(&self, place: &Place) -> bool {
        self.at.as_ref() == Some(place)
    }

    /// Whether only names are above what the arrows are at, of columns and of
    /// groups.
    fn is_first(&self) -> bool {
        let Some((line, ix)) = self.at.as_ref().and_then(|at| find(&self.lines, at)) else {
            return false;
        };
        let name = |place: &Place| matches!(place, Place::Heading(_) | Place::Band(..));
        match self.upright {
            true => ix == 0,
            false => self.lines[..line].iter().flatten().all(name),
        }
    }

    /// Scrolls what the arrows are at into sight as a key leads there, with
    /// the names above it when it is the first. After that it can be scrolled
    /// away by hand.
    pub(super) fn follow(
        &self,
        sideways: Option<&ScrollHandle>,
    ) -> impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static {
        let (focus, drawn, at) = (self.focus.clone(), self.drawn.clone(), self.at.clone());
        let (note, rows, first) = (self.note.clone(), self.scroll.clone(), self.is_first());
        let heading = |place: Option<&Place>| matches!(place, Some(Place::Heading(_)));
        let table = heading(self.lines.first().and_then(|line| line.first()));
        let table = table.then(|| self.table.clone());
        let heading = heading(at.as_ref());
        let sideways = sideways.cloned();
        move |bounds, window, cx| {
            let here = focus.is_focused(window) && window.last_input_was_keyboard();
            let at = at.filter(|_| here);
            if drawn.replace(at.clone()) == at || at.is_none() {
                return;
            }
            // With its border, and some of the room around it.
            let (bounds, mut by) = (bounds.dilate(px(4.)), Point::default());
            let (page, was) = (rows.bounds(), rows.offset());
            let above = |of: Pixels| if first { of } else { px(0.) };
            let down = match heading {
                // It stays put as the rows go back to the first one.
                true => -was.y,
                false => {
                    by.y = nearest(
                        page.top() - bounds.top(),
                        page.bottom() - bounds.bottom(),
                        above(bounds.top() - page.top() - was.y),
                    );
                    by.y
                }
            };
            rows.set_offset(was + point(px(0.), down));
            if let Some(sideways) = sideways {
                let page = sideways.bounds();
                let (left, right) = (page.left() - bounds.left(), page.right() - bounds.right());
                by.x = nearest(left, right, px(0.));
                sideways.set_offset(sideways.offset() + point(by.x, px(0.)));
            }
            if down != px(0.) || by.x != px(0.) {
                window.defer(cx, |window, _| window.refresh());
            }
            // The database can reach past the edge of the note's page.
            if let Some((workspace, database)) = note {
                let top = table.map_or(page, |table| table.bounds()).top();
                let (at, above) = (bounds + by, above(bounds.top() + by.y - top));
                window.defer(cx, move |window, cx| {
                    let _ = workspace.update(cx, |ws, cx| {
                        ws.scroll_note_to(database, at, above, window, cx)
                    });
                });
            }
        }
    }

    /// Whether `place` shows that it has the keyboard, for what would cover
    /// the ring inside it.
    pub(super) fn ringed(&self, place: &Place, window: &Window) -> bool {
        self.is_at(place) && self.focus.is_focused(window) && window.last_input_was_keyboard()
    }

    /// The kit's scroll area, with a handle the arrows can scroll it by.
    pub(super) fn scrolling(&self, rows: Div, axis: ScrollbarAxis) -> Div {
        let both = axis == ScrollbarAxis::Both;
        let area = div()
            .id("base-rows")
            .debug_selector(|| "base-rows".into())
            .size_full()
            .flex()
            .track_scroll(&self.scroll)
            .map(|area| match both {
                true => area.items_start().overflow_scroll(),
                false => area.flex_col().overflow_y_scroll(),
            })
            .lock_scroll_axis()
            .child(rows.flex_none().map(|rows| match both {
                true => rows.size_auto().min_size_full(),
                false => rows.h_auto().min_h_full(),
            }));
        v_flex()
            .relative()
            .flex_1()
            .w_full()
            .min_h_0()
            .overflow_hidden()
            .child(ScrollBounce::new("base-bounce", &self.scroll, area))
            .scrollbar(&self.scroll, axis)
    }
}

/// Numbers the bands of a table from the top.
#[derive(Default)]
pub(super) struct Bands(std::collections::HashMap<String, usize>);

impl Bands {
    pub(super) fn next(&mut self, text: &str) -> Place {
        let earlier = self.0.entry(text.to_owned()).or_default();
        *earlier += 1;
        Place::Band(text.to_owned(), *earlier)
    }
}

/// Which line a place is in, and where in it.
fn find(lines: &[Vec<Place>], place: &Place) -> Option<(usize, usize)> {
    let in_line = |line: &Vec<Place>| line.iter().position(|other| other == place);
    lines
        .iter()
        .enumerate()
        .find_map(|(at, line)| Some((at, in_line(line)?)))
}

/// The least to scroll by, from how far each end is from its edge: nothing
/// when it is all in sight or fills the page. As much of what is `above` it
/// comes along as there is room for.
pub(crate) fn nearest(start: Pixels, end: Pixels, above: Pixels) -> Pixels {
    let least = px(0.).clamp(start.min(end), start.max(end));
    least.max(end.min(start + above))
}

impl Focusable for BaseView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.places.focus.clone()
    }
}

/// The name of something that opens a note.
pub(super) fn opens(title: &str, lang: Language) -> String {
    format!("{} {title}", lang.text("Open", "Åpne"))
}

/// What a cell holds, in words.
fn in_words(cell: &Cell, lang: Language) -> String {
    match &cell.lit {
        Lit::Bool(true) => lang.text("Yes", "Ja").into(),
        Lit::Bool(false) => lang.text("No", "Nei").into(),
        _ => cell.shown(),
    }
}

/// The name of a cell. The first one opens the note. The others say their
/// column and what they hold, and then whose row it is.
pub(super) fn cell_name(computed: &Computed, row: &Row, col: usize, lang: Language) -> String {
    let title = row_title(computed, row);
    let Some(cell) = row.cells.get(col).filter(|_| col > 0) else {
        return opens(&title, lang);
    };
    let value = match in_words(cell, lang) {
        empty if empty.trim().is_empty() => lang.text("empty", "tom").into(),
        value => value,
    };
    format!("{}: {value} · {title}", computed.header(col, lang))
}

/// The name of a card or a line of the list: its note, the group it is in and
/// what it shows.
pub(super) fn card_name(
    computed: &Computed,
    row: &Row,
    group: Option<usize>,
    shown: &[usize],
    lang: Language,
) -> String {
    // The first column is the note, or what it is called here.
    let group = group.filter(|col| *col > 0 && !shown.contains(col));
    let values: Vec<String> = group
        .iter()
        .chain(shown)
        .filter_map(|col| Some((*col, row.cells.get(*col)?)))
        .filter(|(_, cell)| !cell.text.trim().is_empty())
        .map(|(col, cell)| format!("{}: {}", computed.header(col, lang), in_words(cell, lang)))
        .collect();
    let name = opens(&row_title(computed, row), lang);
    match values.is_empty() {
        true => name,
        false => format!("{name} · {}", values.join(", ")),
    }
}
