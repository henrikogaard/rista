//! Getting to the text with the keyboard: into a note at rest, and from one
//! block to the next over the first or the last row.
use super::{
    block_editable_body, build_render_slots, caret, parse_live_document, LiveView, RenderSlot,
};
use gpui_kit::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// The caret came to a block with a key. Its rows are known when it has been
/// drawn, and only then can the caret go to its column.
#[derive(Clone, Copy)]
pub(super) struct Arrival {
    caret: usize,
    column: Option<Pixels>,
}

/// The column the caret came from, for as long as it stays where it was put:
/// it is not lost on the way through a short line.
#[derive(Clone, Copy)]
pub(super) struct Column {
    block: usize,
    caret: usize,
    x: Pixels,
}

impl LiveView {
    /// Return and the arrows in a note at rest, where no block is open.
    pub(super) fn key_at_rest(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focus_handle.is_focused(window) || event.keystroke.modifiers.modified() {
            return;
        }
        let last = match event.keystroke.key.as_str() {
            // The last cell of a table closes with Return.
            "enter" if self.cell_left => return,
            "enter" | "down" => false,
            "up" => true,
            _ => return,
        };
        if self.open_at_rest(last, window, cx) {
            cx.stop_propagation();
        }
    }

    /// Goes on where the caret was. In a note nobody has written in, that is
    /// the start of its first line, or the end of its last one.
    fn open_at_rest(&mut self, last: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.doc.read(cx).is_read_only() {
            return false;
        }
        if !self.is_untouched(cx) {
            let caret = self.note_selection(cx).end;
            self.select_document(caret, caret, window, cx);
        }
        if self.active_range.is_none() {
            let raw = self.note(cx);
            let parsed = parse_live_document(&raw);
            let slots = build_render_slots(&raw, &parsed, None, None, &self.folded_headings);
            match if last { slots.last() } else { slots.first() } {
                Some(slot) => self.open_slot(slot, !last, window, cx),
                None => self.append_and_focus_block(window, cx),
            }
        }
        self.arrive_at(None, cx);
        true
    }

    fn open_slot(
        &mut self,
        slot: &RenderSlot,
        at_start: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match slot {
            RenderSlot::Block { index, .. } => {
                self.activate_block_index(*index, at_start, window, cx)
            }
            RenderSlot::EmptyLine { offset } => self.activate_empty_line(*offset, window, cx),
            RenderSlot::Active { .. } => {}
        }
    }

    fn arrive_at(&mut self, column: Option<Pixels>, cx: &App) {
        let caret = self.block_editor.read(cx).cursor();
        self.arrival = Some(Arrival { caret, column });
    }

    /// Up on the first row of the block and Down on the last go to the block
    /// beside it, to the same column. `false` leaves the key to the field.
    pub(super) fn handle_arrow_boundary(
        &mut self,
        up: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(active_range) = self.active_range.clone() else {
            return false;
        };
        let ed = self.block_editor.read(cx);
        if ed.selections().len() > 1 || ed.is_composing() {
            return false;
        }
        let body = ed.value();
        let selected = ed.selected_range();
        let (at, edge) = if up {
            (selected.start, 0)
        } else {
            (selected.end, body.len())
        };
        let row = |at: usize| ed.range_to_bounds(&(at..at));
        // Where a long line is wrapped, the caret can be drawn at the end of
        // the row above the one its place is on.
        let here = (ed.cursor_layout().map(|(caret, _)| caret))
            .filter(|_| selected.is_empty())
            .or_else(|| row(at));
        let on_edge = match (here, row(edge)) {
            (Some(here), Some(edge)) => {
                (here.center().y - edge.center().y).abs() < edge.size.height / 2.
            }
            _ => !body[at.min(edge)..at.max(edge)].contains('\n'),
        };
        if !on_edge {
            return false;
        }
        let kept = self
            .column
            .filter(|kept| (kept.block, kept.caret) == (active_range.start, at));
        let column = kept.map(|kept| kept.x).or(here.map(|here| here.left()));

        let raw = self.note(cx);
        let parsed = parse_live_document(&raw);
        let slots = build_render_slots(
            &raw,
            &parsed,
            Some(&active_range),
            self.active_kind.as_ref(),
            &self.folded_headings,
        );
        let active = slots
            .iter()
            .position(|slot| matches!(slot, RenderSlot::Active { .. }));
        let next = active.and_then(|ix| if up { ix.checked_sub(1) } else { Some(ix + 1) });
        let Some(slot) = next.and_then(|ix| slots.get(ix)) else {
            return false;
        };
        self.open_slot(slot, !up, window, cx);
        self.arrive_at(column, cx);
        true
    }

    /// The block the caret came to has been drawn.
    fn arrived(&mut self, cx: &mut Context<Self>) {
        let (Some(arrival), Some(open)) = (self.arrival.take(), self.active_range.clone()) else {
            return;
        };
        let Some(x) = arrival.column else {
            return;
        };
        let ed = self.block_editor.read(cx);
        // A letter that was typed in the meantime is where it belongs.
        if ed.selected_range() != (arrival.caret..arrival.caret) {
            return;
        }
        let Some(row) = ed.range_to_bounds(&ed.selected_range()) else {
            return;
        };
        let (mut at, wraps) = ed.index_for_mouse_position(point(x, row.center().y));
        let body = ed.value();
        if wraps {
            // The end of this row is also the start of the next one.
            let before = body[..at].graphemes(true).next_back();
            at -= before.map_or(0, str::len);
        }
        let parsed = parse_live_document(&self.last_doc_text);
        if let Some(block) = parsed.blocks.iter().find(|block| block.range == open) {
            at = caret::safe(block, &block_editable_body(&block.kind, &block.source), at);
        }
        self.block_editor
            .update(cx, |ed, cx| ed.set_selected_range(at..at, cx));
        self.column = Some(Column {
            block: open.start,
            caret: at,
            x,
        });
    }

    /// Hears what is typed in a note at rest. It is drawn after the text, so
    /// the rows of a block the caret came to are known, and the next key finds
    /// the caret where it belongs also when no frame was shown in between.
    pub(super) fn hear_the_keyboard(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let live = cx.entity();
        let arriving = self.arrival.is_some();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let rest = live.read(cx).focus_handle.clone();
                window.handle_input(&rest, ElementInputHandler::new(bounds, live.clone()), cx);
                if arriving {
                    live.update(cx, |live, cx| live.arrived(cx));
                    window.on_next_frame(move |_, cx| {
                        live.update(cx, |live, cx| {
                            live.block_editor.update(cx, |_, cx| cx.notify());
                            cx.notify();
                        });
                    });
                }
            },
        )
        .absolute()
        .size_full()
    }

    /// Opens the text for what is typed in a note at rest. After a cell the
    /// letters wait for a click or an arrow: whoever writes on means the cell.
    fn opens_for(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let writes = |c: char| !c.is_whitespace() && !c.is_control();
        self.active_range.is_some()
            || !self.cell_left && text.contains(writes) && self.open_at_rest(false, window, cx)
    }
}

/// The first letter, or the first sign of a letter with an accent, opens the
/// text. The field there takes it, and what follows of it.
impl EntityInputHandler for LiveView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        self.active_range.as_ref()?;
        self.block_editor
            .update(cx, |ed, cx| ed.text_for_range(range, actual, window, cx))
    }

    fn selected_text_range(
        &mut self,
        ignore_disabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        if self.active_range.is_none() {
            return Some(UTF16Selection {
                range: 0..0,
                reversed: false,
            });
        }
        self.block_editor.update(cx, |ed, cx| {
            ed.selected_text_range(ignore_disabled, window, cx)
        })
    }

    fn marked_text_range(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.active_range.as_ref()?;
        self.block_editor
            .update(cx, |ed, cx| ed.marked_text_range(window, cx))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_range.is_some() {
            self.block_editor
                .update(cx, |ed, cx| ed.unmark_text(window, cx));
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.opens_for(text, window, cx) {
            self.block_editor.update(cx, |ed, cx| {
                ed.replace_text_in_range(range, text, window, cx)
            });
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.opens_for(text, window, cx) {
            self.block_editor.update(cx, |ed, cx| {
                ed.replace_and_mark_text_in_range(range, text, selected, window, cx)
            });
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.active_range.as_ref()?;
        self.block_editor
            .update(cx, |ed, cx| ed.bounds_for_range(range, bounds, window, cx))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
