//! One heading index and navigation path for the rail, palette and outline.
use super::*;
use gpui_kit::component::tooltip::Tooltip;
use std::cell::{Cell, OnceCell};

type Heading = (usize, usize, String);
type Headings = Rc<Vec<Heading>>;

fn current(headings: &[Heading], line: usize) -> Option<usize> {
    headings
        .partition_point(|(start, _, _)| *start <= line)
        .checked_sub(1)
}

struct HeadingIndex {
    revision: u64,
    headings: Headings,
    moves: OnceCell<Rc<Vec<[bool; 2]>>>,
}

pub(super) struct Sections {
    index: RefCell<Option<Rc<HeadingIndex>>>,
    source_line: Option<usize>,
    preview_line: usize,
    rail: ScrollHandle,
    pub(super) outline: ScrollHandle,
    last_rail: Cell<Option<usize>>,
    last_outline: Cell<Option<usize>>,
    focus: FocusHandle,
    keyboard: Option<usize>,
    pointing: Pointing,
    _subscriptions: [Subscription; 2],
}

/// Width of the rail's column, and of the list of headings it opens.
const RAIL_WIDTH: f32 = 36.;
const LIST_WIDTH: f32 = 240.;
/// How long the pointer stays on the rail before the list opens, so one
/// that only crosses on its way to the next pane opens nothing.
const LIST_DELAY: std::time::Duration = std::time::Duration::from_millis(150);

/// Where the pointer is around the rail, and whether its list is open.
#[derive(Default)]
struct Pointing {
    /// It is on the rail, and came there with no button held.
    rail: Cell<bool>,
    /// It is over the open list.
    list: Cell<bool>,
    listed: Cell<bool>,
    /// Numbers each arrival on the rail, so an old wait opens nothing.
    arrival: Cell<u32>,
}

impl Pointing {
    fn arrive(&self) -> u32 {
        let arrival = self.arrival.get().wrapping_add(1);
        self.arrival.set(arrival);
        arrival
    }

    /// Open the list for the arrival that waited, if the pointer stayed.
    fn open(&self, arrival: u32) -> bool {
        let stayed = self.rail.get() && self.arrival.get() == arrival;
        if stayed {
            self.listed.set(true);
        }
        stayed
    }

    /// The list stays while the pointer is on the rail or the list. Once
    /// it has left both, the next visit waits again.
    fn shows(&self) -> bool {
        if !self.rail.get() && !self.list.get() {
            self.listed.set(false);
        }
        self.listed.get()
    }

    fn clear(&self) {
        self.rail.set(false);
        self.list.set(false);
        self.listed.set(false);
        self.arrive();
    }
}

fn pointing(ws: &Workspace, doc: EntityId) -> Option<&Pointing> {
    ws.docs
        .iter()
        .find(|tab| tab.entity.entity_id() == doc)
        .map(|tab| &tab.sections.pointing)
}

impl Sections {
    pub(super) fn new(
        doc: &Entity<Document>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let focus = cx.focus_handle().tab_index(0).tab_stop(true);
        let id = doc.entity_id();
        let on_focus = cx.on_focus(&focus, window, move |ws, _, cx| {
            let Some(ix) = ws.docs.iter().position(|d| d.entity.entity_id() == id) else {
                return;
            };
            if let Some(group) = ws.layout.group_for(ws.doc_tokens[ix]) {
                ws.focus_pane(group, cx);
            }
            let tab = &ws.docs[ix];
            let current = tab.current_heading(ws.settings.view_mode, cx).unwrap_or(0);
            ws.docs[ix].sections.keyboard = Some(current);
            cx.notify();
        });
        let on_blur = cx.on_blur(&focus, window, move |ws, _, cx| {
            if let Some(tab) = ws.docs.iter_mut().find(|d| d.entity.entity_id() == id) {
                tab.sections.keyboard = None;
                cx.notify();
            }
        });
        let view = cx.weak_entity();
        doc.read(cx)
            .preview
            .read(cx)
            .list_state()
            .set_scroll_handler(move |_, window, cx| {
                let view = view.clone();
                // The list still holds its mutable layout borrow in the handler.
                window.defer(cx, move |_, cx| {
                    let _ = view.update(cx, |ws, cx| {
                        let Some(tab) = ws.docs.iter_mut().find(|d| d.entity.entity_id() == id)
                        else {
                            return;
                        };
                        let d = tab.entity.read(cx);
                        let list = d.preview.read(cx).list_state();
                        let first = list.logical_scroll_top().item_ix;
                        let rows = &d.preview_blocks.rows;
                        let line = if list.is_scrolled_to_end() == Some(true) && first > 0 {
                            rows.last()
                        } else {
                            rows.get(first)
                        }
                        .copied()
                        .unwrap_or(1);
                        if line != tab.sections.preview_line {
                            tab.sections.preview_line = line;
                            cx.notify();
                        }
                    });
                });
            });
        Self {
            index: Default::default(),
            source_line: None,
            preview_line: 1,
            rail: ScrollHandle::new(),
            outline: ScrollHandle::new(),
            last_rail: Cell::new(None),
            last_outline: Cell::new(None),
            focus,
            keyboard: None,
            pointing: Pointing::default(),
            _subscriptions: [on_focus, on_blur],
        }
    }

    pub(super) fn follow_outline(&self, current: Option<usize>) {
        if self.last_outline.replace(current) != current {
            if let Some(ix) = current {
                self.outline.scroll_to_item(ix);
            }
        }
    }

    /// The list reports only the scrolling a person does. A command that
    /// sends Preview to the top says so here, and the rail follows.
    pub(super) fn preview_at_top(&mut self) {
        self.preview_line = 1;
    }
}

impl OpenDoc {
    fn heading_index(&self, cx: &App) -> Rc<HeadingIndex> {
        let doc = self.entity.read(cx);
        let mut cache = self.sections.index.borrow_mut();
        if let Some(index) = &*cache {
            if index.revision == doc.content_revision {
                return index.clone();
            }
        }
        let index = Rc::new(HeadingIndex {
            revision: doc.content_revision,
            headings: Rc::new(preview::headings(&doc.editor.read(cx).value())),
            moves: OnceCell::new(),
        });
        *cache = Some(index.clone());
        index
    }

    fn headings(&self, cx: &App) -> Headings {
        self.heading_index(cx).headings.clone()
    }

    pub(super) fn outline_moves(&self, cx: &App) -> Rc<Vec<[bool; 2]>> {
        let doc = self.entity.read(cx);
        let index = self.heading_index(cx);
        if doc.is_read_only() || doc.is_canvas || index.headings.len() < 2 {
            return Rc::default();
        }
        index
            .moves
            .get_or_init(|| {
                Rc::new(crate::document::outline_moves(
                    &doc.editor.read(cx).value(),
                    &index.headings,
                ))
            })
            .clone()
    }

    fn line(&self, mode: ViewMode, cx: &App) -> usize {
        match mode {
            ViewMode::Live => self.live.as_ref().map_or(1, |v| v.read(cx).section_line()),
            ViewMode::Preview => self.sections.preview_line,
            ViewMode::Source | ViewMode::Split => self.sections.source_line.unwrap_or_else(|| {
                self.entity.read(cx).editor.read(cx).cursor_position().line as usize + 1
            }),
        }
    }

    pub(super) fn current_heading(&self, mode: ViewMode, cx: &App) -> Option<usize> {
        current(&self.headings(cx), self.line(mode, cx))
    }
}

#[derive(Clone)]
pub(super) struct Location {
    doc: EntityId,
    line: usize,
    revision: u64,
    heading: Option<usize>,
    origin: Option<Origin>,
}

#[derive(Clone)]
enum Origin {
    Live(crate::live_editor::ReadingPosition),
    Source(Range<usize>, Point<Pixels>),
    Preview(ListOffset),
}

impl Location {
    fn new(tab: &OpenDoc, line: usize, cx: &App) -> Self {
        Self {
            doc: tab.entity.entity_id(),
            line,
            revision: tab.entity.read(cx).content_revision,
            heading: current(&tab.headings(cx), line),
            origin: None,
        }
    }

    fn capture(tab: &OpenDoc, mode: ViewMode, cx: &App) -> Self {
        let mut place = Self::new(tab, tab.line(mode, cx), cx);
        let doc = tab.entity.read(cx);
        let editor = doc.editor.read(cx);
        place.origin = match mode {
            ViewMode::Live => tab
                .live
                .as_ref()
                .map(|v| Origin::Live(v.read(cx).reading_position(cx))),
            ViewMode::Preview => Some(Origin::Preview(
                doc.preview.read(cx).list_state().logical_scroll_top(),
            )),
            _ => Some(Origin::Source(
                editor.selected_range(),
                editor.scroll_offset(),
            )),
        };
        place
    }
}

/// The existing path stack remains the authority for normal file history,
/// including path changes on rename. A section jump adds one visit even
/// when the path is identical. Keep different panes' origins distinct.
fn record_jump(
    paths: &mut Vec<PathBuf>,
    positions: &mut HashMap<usize, Location>,
    path: PathBuf,
    from: Location,
    target: Location,
) -> usize {
    let origin = paths.len() - 1;
    if positions
        .get(&origin)
        .is_some_and(|entry| entry.doc != from.doc)
    {
        paths.push(path.clone());
    }
    positions.insert(paths.len() - 1, from);
    paths.push(path);
    positions.insert(paths.len() - 1, target);
    paths.len() - 1
}

impl Workspace {
    pub(super) fn doc_headings(&self, cx: &App) -> Headings {
        self.active
            .and_then(|i| self.docs.get(i))
            .map(|tab| tab.headings(cx))
            .unwrap_or_default()
    }

    pub(super) fn source_position(
        &mut self,
        doc: &Entity<Document>,
        scrolled: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.docs.iter_mut().find(|tab| tab.entity == *doc) {
            tab.sections.source_line = if scrolled {
                doc.read(cx)
                    .editor
                    .read(cx)
                    .visible_row_range()
                    .map(|rows| rows.start + 1)
            } else {
                None
            };
            cx.notify();
        }
    }

    pub(super) fn outline_move_button(
        &self,
        ix: usize,
        heading: &Heading,
        down: bool,
        selected: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme().colors;
        let (id, icon, tip) = if down {
            (
                "outline-move-down",
                assets::IconName::ArrowDown,
                self.tr("Move section down", "Flytt seksjon ned"),
            )
        } else {
            (
                "outline-move-up",
                assets::IconName::ArrowUp,
                self.tr("Move section up", "Flytt seksjon opp"),
            )
        };
        let line = heading.0;
        div()
            .id((id, ix))
            .named_action(format!("{tip} · {}", heading.2), theme.ring)
            .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
            .size(Metrics::get(cx).target)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(cx.theme().radius)
            .text_color(theme.muted_foreground)
            .when(!selected, |button| {
                button
                    .opacity(0.)
                    .group_hover("outline-row", |s| s.opacity(1.))
                    .focus(|s| s.opacity(1.))
            })
            .hover(|s| s.bg(theme.border).text_color(theme.foreground))
            .child(Icon::new(icon).size_3())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    cx.stop_propagation();
                    // A first tap reveals actions on devices without hover.
                    if !selected && matches!(event, gpui::ClickEvent::Touch(_)) {
                        this.jump_section(line, window, cx);
                        return;
                    }
                    let Some(active) = this.active else { return };
                    let doc = this.docs[active].entity.clone();
                    let Some(next) = doc.update(cx, |doc, cx| {
                        doc.move_heading_section_in_editor(line, down, window, cx)
                    }) else {
                        return;
                    };
                    // Focus the visible editor. Focusing the hidden Source buffer
                    // in Live or Preview leaves Undo without a key context.
                    let target = Location::new(&this.docs[active], next, cx);
                    this.show_section(active, target, window, cx);
                    doc.update(cx, |doc, cx| doc.finish_projected_edit(cx));
                }),
            )
    }

    pub(super) fn jump_section(
        &mut self,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.active else { return };
        let tab = &self.docs[ix];
        let path = tab.entity.read(cx).path.clone();
        let from = Location::capture(tab, self.settings.view_mode, cx);
        let target = Location::new(tab, line, cx);
        self.record_nav(&path);
        self.nav_pos = record_jump(
            &mut self.nav_stack,
            &mut self.nav_sections,
            path,
            from,
            target.clone(),
        );
        self.show_section(ix, target, window, cx);
    }

    pub(super) fn visit_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.nav_stack[self.nav_pos].clone();
        let location = self.nav_sections.get(&self.nav_pos).cloned();
        if let Some(place) = &location {
            if let Some(ix) = self
                .docs
                .iter()
                .position(|d| d.entity.entity_id() == place.doc && d.entity.read(cx).path == path)
            {
                if self.active != Some(ix) || self.folder.is_some() || self.graph.is_some() {
                    self.layout.activate(self.doc_tokens[ix]);
                    self.folder = None;
                    self.graph = None;
                    self.persist_tabs(cx);
                    self.reveal_active_file(cx);
                }
                self.show_section(ix, place.clone(), window, cx);
                return;
            }
        }
        self.nav_suppress = true;
        self.open_document(path.clone(), window, cx);
        self.nav_suppress = false;
        if let (Some(ix), Some(place)) = (self.active, location) {
            if self.docs[ix].entity.read(cx).path == path {
                self.show_section(ix, place, window, cx);
            }
        }
    }

    fn show_section(
        &mut self,
        ix: usize,
        place: Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_editor_focus = None;
        let tab = &mut self.docs[ix];
        let doc = tab.entity.clone();
        let same_revision =
            doc.entity_id() == place.doc && doc.read(cx).content_revision == place.revision;
        // After an earlier edit, heading order survives line insertions and
        // renames. Never apply old byte selections to a different revision.
        let line = if same_revision {
            place.line
        } else {
            place
                .heading
                .and_then(|i| tab.headings(cx).get(i).map(|h| h.0))
                .unwrap_or(place.line)
        };
        let origin = place.origin.filter(|_| same_revision);
        match self.settings.view_mode {
            ViewMode::Live => {
                if let Some(live) = &tab.live {
                    live.update(cx, |live, cx| match origin {
                        Some(Origin::Live(original)) => {
                            live.return_to_position(line, original, window, cx)
                        }
                        _ => live.focus_block_for_line(line, window, cx),
                    });
                }
            }
            ViewMode::Preview => {
                tab.sections.preview_line = line;
                if let Some(Origin::Preview(top)) = origin {
                    doc.read(cx).preview.read(cx).list_state().scroll_to(top);
                } else {
                    doc.update(cx, |doc, cx| {
                        doc.reveal_preview_line(line.saturating_sub(1), cx)
                    });
                }
                doc.read(cx).preview_focus.clone().focus(window, cx);
            }
            ViewMode::Source | ViewMode::Split => {
                tab.sections.source_line = Some(line);
                doc.update(cx, |doc, cx| {
                    if let Some(Origin::Source(selection, offset)) = origin {
                        doc.editor.update(cx, |ed, cx| {
                            ed.set_selected_range(selection, cx);
                            ed.set_scroll_offset(offset, cx);
                            ed.focus(window, cx);
                        });
                        doc.reveal_preview_line(line.saturating_sub(1), cx);
                    } else {
                        doc.jump_to_line(line, window, cx);
                    }
                });
            }
        }
        cx.notify();
    }

    pub(super) fn toggle_rail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.show_heading_rail = !self.settings.show_heading_rail;
        self.persist_settings(cx);
        self.refocus(window, cx);
    }

    pub(super) fn focus_rail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.zen
            || !matches!(self.settings.view_mode, ViewMode::Live | ViewMode::Preview)
            || self.doc_headings(cx).len() < 2
        {
            self.defer_dialog(Self::show_outline, window, cx);
            return;
        }
        if !self.settings.show_heading_rail {
            self.toggle_rail(window, cx);
        }
        if let Some(ix) = self.active {
            self.docs[ix].sections.focus.focus(window, cx);
        }
    }

    /// Typing or changing notes from the keyboard leaves the pointer where
    /// it was, so no hover event arrives to close the list of headings.
    pub(super) fn close_heading_lists(&self) {
        for tab in &self.docs {
            tab.sections.pointing.clear();
        }
    }

    pub(super) fn with_heading_rail(
        &self,
        doc: &Entity<Document>,
        mode: ViewMode,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(tab) = self
            .docs
            .iter()
            .find(|tab| tab.entity == *doc && tab.live.is_some())
        else {
            return content;
        };
        let railed = !self.zen
            && self.settings.show_heading_rail
            && matches!(mode, ViewMode::Live | ViewMode::Preview);
        let headings = railed
            .then(|| tab.headings(cx))
            .filter(|headings| headings.len() >= 2);
        let Some(headings) = headings else {
            // A rail that is gone sends no word that the pointer left it.
            tab.sections.pointing.clear();
            return content;
        };
        let sections = &tab.sections;
        let current = tab.current_heading(mode, cx);
        let keyboard = sections.keyboard.map(|ix| ix.min(headings.len() - 1));
        let shown = keyboard.or(current);
        if sections.last_rail.replace(shown) != shown {
            if let Some(ix) = shown {
                sections.rail.scroll_to_item(ix);
            }
        }
        let id = doc.entity_id();
        let theme = cx.theme();
        let language = self.settings.language;
        // The marks say little on their own. Under a pointer that stays they
        // open the headings they stand for, as a list beside the rail.
        let listed = sections.pointing.shows();
        let jump = |line: usize| {
            cx.listener(move |ws, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                let Some(i) = ws.docs.iter().position(|d| d.entity.entity_id() == id) else {
                    return;
                };
                if let Some(group) = ws.layout.group_for(ws.doc_tokens[i]) {
                    ws.focus_pane(group, cx);
                    ws.jump_section(line, window, cx);
                }
            })
        };
        let list = listed.then(|| {
            v_flex()
                .id(("heading-list", id.as_non_zero_u64().get()))
                .absolute()
                .top(px(8.))
                // It meets the rail, so the pointer crosses without leaving both.
                .right(px(RAIL_WIDTH - 2.))
                .w(px(LIST_WIDTH))
                .max_w(relative(0.8))
                .max_h(relative(0.9))
                .overflow_y_scroll()
                .occlude()
                .p(px(4.))
                .gap(px(1.))
                .bg(theme.popover)
                .border_1()
                .border_color(theme.border)
                .rounded(theme.radius_lg)
                .shadow_md()
                .on_hover(cx.listener(move |ws, over: &bool, _, cx| {
                    if let Some(at) = pointing(ws, id) {
                        at.list.set(*over);
                        cx.notify();
                    }
                }))
                // A press on a mark is outside the list too, and keeps it:
                // the pointer is still on the rail.
                .on_mouse_down_out(cx.listener(move |ws, _, _, cx| {
                    if let Some(at) = pointing(ws, id).filter(|at| !at.rail.get()) {
                        at.clear();
                        cx.notify();
                    }
                }))
                .children(headings.iter().enumerate().map(|(ix, heading)| {
                    let (line, level, title) = heading;
                    let active = current == Some(ix);
                    div()
                        .id(("heading-list-row", ix))
                        .w_full()
                        .flex_none()
                        .pl(px(8. + 10. * level.saturating_sub(1).min(4) as f32))
                        .pr(px(8.))
                        .py(px(4.))
                        .rounded(theme.radius)
                        .text_label()
                        .truncate()
                        .cursor_pointer()
                        .text_color(if active {
                            theme.popover_foreground
                        } else {
                            theme.muted_foreground
                        })
                        .when(active, |row| row.bg(theme.muted).font_semibold())
                        .hover(|row| row.bg(theme.muted).text_color(theme.popover_foreground))
                        .child(title.clone())
                        .on_click(jump(*line))
                }))
        });
        let rail = v_flex()
            .id(("heading-rail", id.as_non_zero_u64().get()))
            .role(Role::ListBox)
            .aria_label(self.tr("Heading rail", "Overskriftsliste"))
            .track_focus(&sections.focus)
            .key_context("HeadingRail")
            .h_full()
            .w(px(RAIL_WIDTH))
            .flex_shrink_0()
            .overflow_y_scroll()
            .track_scroll(&sections.rail)
            .on_mouse_move(cx.listener(move |ws, event: &MouseMoveEvent, _, cx| {
                // A selection dragged this far does not ask for the list.
                if event.pressed_button.is_some() {
                    return;
                }
                let Some(at) = pointing(ws, id) else { return };
                if at.rail.replace(true) {
                    return;
                }
                let arrival = at.arrive();
                cx.spawn(async move |view: WeakEntity<Self>, cx| {
                    smol::Timer::after(LIST_DELAY).await;
                    let _ = view.update(&mut *cx, |ws, cx| {
                        if pointing(ws, id).is_some_and(|at| at.open(arrival)) {
                            cx.notify();
                        }
                    });
                })
                .detach();
            }))
            .on_hover(cx.listener(move |ws, over: &bool, _, cx| {
                if let Some(at) = pointing(ws, id).filter(|_| !*over) {
                    at.rail.set(false);
                    cx.notify();
                }
            }))
            // Mouse focus would insert the keyboard caption between mouse
            // down and up, moving the target out from under the pointer.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_key_down(cx.listener(move |ws, event: &KeyDownEvent, window, cx| {
                let Some(tab) = ws.docs.iter_mut().find(|d| d.entity.entity_id() == id) else {
                    return;
                };
                let Some(ix) = tab.sections.keyboard else {
                    return;
                };
                let headings = tab.headings(cx);
                let Some(last) = headings.len().checked_sub(1) else {
                    return;
                };
                let ix = ix.min(last);
                let key = event.keystroke.key.as_str();
                match key {
                    "escape" => ws.refocus(window, cx),
                    "enter" | "return" | "space" => ws.jump_section(headings[ix].0, window, cx),
                    _ => {
                        let Some(next) = rail_step(key, ix, last) else {
                            return;
                        };
                        tab.sections.keyboard = Some(next);
                    }
                }
                cx.notify();
                cx.stop_propagation();
            }))
            .children(headings.iter().enumerate().map(|(ix, heading)| {
                let (line, level, _) = *heading;
                let active = current == Some(ix);
                let name = heading_name(language, heading, active);
                let focused = keyboard == Some(ix);
                h_flex()
                    .id(("heading-tick", ix))
                    .group("heading-tick")
                    .role(Role::ListBoxOption)
                    .aria_label(name)
                    .aria_selected(active)
                    .when(focused, |row| {
                        row.aria_active_descendant()
                            .border_2()
                            .border_color(theme.ring)
                    })
                    .w_full()
                    .h(px(26.))
                    .flex_shrink_0()
                    .rounded(px(4.))
                    .justify_end()
                    // Keep right edges aligned inside the keyboard ring.
                    .pr(px(if focused { 5. } else { 7. }))
                    .cursor_pointer()
                    .hover(|row| row.bg(theme.muted))
                    .child(
                        div()
                            .rounded_full()
                            .w(px(20. - 2. * level as f32))
                            .h(px(if active { 3. } else { 1. }))
                            .bg(if active {
                                theme.primary
                            } else if focused {
                                theme.foreground
                            } else {
                                theme.muted_foreground.opacity(0.8)
                            })
                            .group_hover("heading-tick", |tick| {
                                tick.bg(if active {
                                    theme.primary
                                } else {
                                    theme.foreground
                                })
                                .h(px(if active {
                                    3.
                                } else {
                                    2.
                                }))
                            }),
                    )
                    .on_click(jump(line))
            }));
        // Allocate a real column. Neither the controls nor the keyboard
        // caption cover the note or share its scrollable region.
        v_flex()
            .size_full()
            .min_w_0()
            .when_some(keyboard, |panel, ix| {
                panel.child(
                    div()
                        .w_full()
                        .flex_shrink_0()
                        .px_3()
                        .py_1()
                        .bg(theme.muted)
                        .text_label()
                        .truncate()
                        .child(heading_name(language, &headings[ix], current == Some(ix))),
                )
            })
            .child(
                h_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child(content),
                    )
                    .child(rail)
                    .children(list),
            )
            .into_any_element()
    }

    /// The outline is a panel in the inspector.
    pub(super) fn show_outline(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.active_doc().is_none() {
            self.note_status(self.tr("Open a note first", "Åpne et notat først"), cx);
            return;
        }
        self.outline_open = true;
        self.settings.panes.outline = true;
        self.show_panel(Panel::Outline, cx);
    }
}

fn rail_step(key: &str, ix: usize, last: usize) -> Option<usize> {
    Some(match key {
        "up" => ix.saturating_sub(1),
        "down" => (ix + 1).min(last),
        "home" => 0,
        "end" => last,
        _ => return None,
    })
}

pub(super) fn heading_name(language: Language, heading: &Heading, active: bool) -> String {
    let (line, level, title) = heading;
    let prefix = if active {
        language.text("Current section · ", "Gjeldende seksjon · ")
    } else {
        ""
    };
    format!(
        "{prefix}H{level} · {title} · {} {line}",
        language.text("Line", "Linje")
    )
}

#[cfg(test)]
mod tests {
    use super::{current, heading_name, rail_step, Language, Pointing};
    use crate::preview::headings;
    use crate::settings::Settings;

    fn long_note() -> String {
        (0..48)
            .map(|i| format!("{} Same\n\nBody {i}\n\n", "#".repeat(i % 6 + 1)))
            .collect()
    }

    #[test]
    fn the_heading_list_opens_for_a_pointer_that_stays_and_closes_behind_it() {
        let at = Pointing::default();
        // It crosses the rail and is gone before the wait ends.
        at.rail.set(true);
        let crossed = at.arrive();
        at.rail.set(false);
        assert!(!at.open(crossed));
        // It comes back: the first wait is void, the second opens the list.
        at.rail.set(true);
        let stayed = at.arrive();
        assert!(!at.open(crossed));
        assert!(!at.shows());
        assert!(at.open(stayed));
        assert!(at.shows());
        // From the rail onto the list, and off it.
        at.rail.set(false);
        at.list.set(true);
        assert!(at.shows());
        at.list.set(false);
        assert!(!at.shows());
        // Back on the rail it waits again.
        at.rail.set(true);
        assert!(!at.shows());
    }

    #[test]
    fn typing_closes_the_heading_list_and_voids_a_wait() {
        let at = Pointing::default();
        at.rail.set(true);
        let first = at.arrive();
        assert!(at.open(first));
        at.clear();
        assert!(!at.shows());
        at.rail.set(true);
        assert!(!at.open(first));
    }

    #[test]
    fn keyboard_and_pointer_reach_the_same_last_duplicate_after_edits() {
        let mut raw = long_note();
        for _ in 0..2 {
            let index = headings(&raw);
            let last = index.len() - 1;
            let pointer = index[last].0;
            let keyboard = rail_step("end", 0, last).unwrap();
            assert_eq!(keyboard, 47);
            assert_eq!(current(&index, pointer + 1), Some(keyboard));
            assert_eq!(current(&index, pointer - 1), Some(keyboard - 1));
            assert_eq!(rail_step("down", keyboard, last), Some(keyboard));
            assert_eq!(rail_step("up", keyboard, last), Some(46));
            assert_eq!(rail_step("home", keyboard, last), Some(0));
            assert_eq!(rail_step("up", 0, last), Some(0));
            assert_eq!(
                heading_name(Language::Norwegian, &index[last], true),
                format!("Gjeldende seksjon · H6 · Same · Linje {pointer}")
            );
            raw = raw.replacen("# Same", "Intro\n\n# Edited", 1);
        }
        assert_eq!(current(&headings(&raw), 1), None);
    }

    #[test]
    fn history_preserves_both_panes_of_the_same_path() {
        use super::{record_jump, HashMap, Location, PathBuf};
        let path = PathBuf::from("Fjord.md");
        let mut paths = vec![path.clone()];
        let mut positions = HashMap::new();
        let place = |id: u64, line| Location {
            doc: id.into(),
            line,
            revision: 1,
            heading: None,
            origin: None,
        };
        let a = record_jump(
            &mut paths,
            &mut positions,
            path.clone(),
            place(1, 5),
            place(1, 193),
        );
        let b = record_jump(
            &mut paths,
            &mut positions,
            path.clone(),
            place(2, 21),
            place(2, 25),
        );
        assert_eq!((a, b), (1, 3));
        assert_eq!(paths, vec![path; 4]);
        assert_eq!(positions[&(b - 1)].line, 21);
        assert_eq!(positions[&(b - 2)].line, 193);
        assert_ne!(positions[&(b - 1)].doc, positions[&(b - 2)].doc);
        assert_eq!(positions[&(a - 1)].line, 5);
        assert_eq!(positions[&b].line, 25);
    }

    #[test]
    fn rail_visibility_survives_existing_and_saved_preferences() {
        let mut settings: Settings = serde_json::from_str(r#"{"view_mode":"preview"}"#).unwrap();
        assert!(settings.show_heading_rail);
        settings.show_heading_rail = false;
        let saved: Settings =
            serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
        assert!(!saved.show_heading_rail);
        assert_eq!(saved.view_mode, settings.view_mode);
    }

    #[test]
    fn lookup_cost_in_long_notes() {
        use std::{hint::black_box, time::Instant};
        for repeats in [1, 100] {
            let index = headings(&long_note().repeat(repeats));
            let now = Instant::now();
            for n in 0..10_000 {
                let ix = n % index.len();
                assert_eq!(current(black_box(&index), index[ix].0 + 1), Some(ix));
            }
            eprintln!(
                "10,000 section lookups, {} headings: {:?}",
                index.len(),
                now.elapsed()
            );
        }
    }
}
