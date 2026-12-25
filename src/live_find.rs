//! Resolve a document search hit in the Live block layout, without moving focus.

use super::*;
use std::cell::Cell;

pub(super) enum FindReveal {
    Pending(Range<usize>, FocusHandle),
    Selected,
    Source(String),
}

pub(super) struct FindLayout {
    selection: Range<usize>,
    pub(super) heading: Cell<Option<Bounds<Pixels>>>,
}

impl FindLayout {
    pub(super) fn scroll_delta(
        &self,
        editor: &EditorState,
        viewport: Bounds<Pixels>,
        line: Pixels,
        caret_delta: Pixels,
    ) -> Pixels {
        if editor.selected_range() != self.selection {
            return px(0.);
        }
        let block = editor.input_bounds();
        let hit = editor.range_to_bounds(&self.selection).unwrap_or(block);
        find_delta(viewport, block, hit, line, self.heading.get(), caret_delta)
    }
}

fn find_delta(
    viewport: Bounds<Pixels>,
    block: Bounds<Pixels>,
    hit: Bounds<Pixels>,
    line: Pixels,
    heading: Option<Bounds<Pixels>>,
    caret_delta: Pixels,
) -> Pixels {
    let height = viewport.size.height;
    let bottom = if hit.size.height <= height {
        hit.bottom()
    } else {
        hit.top() + line.min(height)
    };
    // The match sets the limits. Keep the preceding heading entirely in or
    // entirely out, even if only the first line of a long hit fits.
    let mut min = viewport.top() - hit.top();
    let mut max = (viewport.bottom() - bottom).max(min);
    if let Some(heading) = heading {
        let show = viewport.top() - heading.top();
        if show <= max {
            min = min.max(show);
        } else {
            max = max.min(viewport.top() - heading.bottom()).max(min);
        }
    }
    // Keep visible matches still. Center a new result on its paragraph when
    // possible, or on the matched lines in a paragraph taller than the pane.
    let delta = if hit.top() >= viewport.top() && bottom <= viewport.bottom() {
        caret_delta
    } else if block.size.height <= height {
        viewport.center().y - block.center().y
    } else {
        viewport.center().y - (hit.top() + bottom) / 2.
    };
    delta.clamp(min, max)
}

/// Map through the same Markdown prefixes the editor strips. Each quote
/// line has its own prefix. Counting occurrences alone confuses repeated text.
fn live_body_match(block: &LiveBlock, hit: &Range<usize>) -> Option<(String, Range<usize>)> {
    let local =
        hit.start.checked_sub(block.range.start)?..hit.end.checked_sub(block.range.start)?;
    let source = &block.source;
    let body = block_editable_body(&block.kind, source);
    let matched = source.get(local.clone())?;
    // A marker may itself be repeated in the body, as in `> >`.
    if let Some(prefix) = source.rfind(&body) {
        let start = local.start.checked_sub(prefix)?;
        let range = start..start + matched.len();
        return (body.get(range.clone()) == Some(matched)).then_some((body, range));
    }
    let mut offset = 0;
    let mut body_offset = 0;
    for (raw, shown) in source.split_inclusive('\n').zip(body.split_inclusive('\n')) {
        if local.start < offset + raw.len() {
            let prefix = raw.rfind(shown.trim_end_matches('\n'))?;
            let start = body_offset + local.start.checked_sub(offset + prefix)?;
            let range = start..start + matched.len();
            return (body.get(range.clone()) == Some(matched)).then_some((body, range));
        }
        offset += raw.len();
        body_offset += shown.len();
    }
    None
}

pub(crate) fn live_match<'a>(
    parsed: &'a LiveDocument,
    hit: &Range<usize>,
) -> Option<(&'a LiveBlock, String, Range<usize>)> {
    let block = parsed
        .blocks
        .iter()
        .find(|block| block.range.contains(&hit.start))?;
    let (body, selection) = live_body_match(block, hit)?;
    Some((block, body, selection))
}

impl LiveView {
    pub(crate) fn find_selection(&self, cx: &App) -> String {
        if self.active_range.is_some() {
            self.block_editor.read(cx).selected_text().to_string()
        } else {
            String::new()
        }
    }

    pub(crate) fn request_find(
        &mut self,
        hit: Option<Range<usize>>,
        focus: FocusHandle,
        cx: &mut Context<Self>,
    ) {
        if hit.is_none() && self.find_reveal.is_some() {
            self.block_editor.update(cx, |editor, cx| {
                editor.set_selection_focus(None, cx);
                let cursor = editor.cursor();
                editor.set_selected_range(cursor..cursor, cx);
            });
            // Escape refocuses Live before the selection observer runs. Publish
            // the collapsed caret now so refocus cannot restore a stale offset.
            if matches!(self.find_reveal, Some(FindReveal::Selected)) {
                self.sync_selection(cx);
            }
        }
        self.find_reveal = hit.map(|range| FindReveal::Pending(range, focus));
        cx.notify();
    }

    // Reuse the render pass's parse. An external edit (including Replace)
    // has already reset the old active block by the time the frame is drawn.
    pub(super) fn apply_find(
        &mut self,
        parsed: &LiveDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Rc<FindLayout>> {
        let Some(FindReveal::Pending(hit, focus)) = &self.find_reveal else {
            return None;
        };
        let focus = focus.clone();
        let note = self.doc.read(cx).editor.read(cx).value();
        let place = self.ends.range_read(&note, hit);
        let Some((block, body, selection)) = live_match(parsed, &place) else {
            let hint = self.doc.read(cx).find_source_hint(hit, cx);
            self.request_find(None, focus, cx);
            self.find_reveal = Some(FindReveal::Source(hint));
            return None;
        };
        self.find_reveal = Some(FindReveal::Selected);
        self.caret_given_up = false;
        self.cell_left = false;
        self.active_kind = Some(block.kind.clone());
        self.active_range = Some(block.range.clone());
        self.block_editor.update(cx, |editor, cx| {
            if self.last_block_text != body {
                self.last_block_text = body.clone();
                editor.set_value(body, window, cx);
            }
            editor.set_selection_focus(Some(focus), cx);
            editor.set_selected_range(selection.clone(), cx);
        });
        self.refresh_block_decorations(cx);
        Some(Rc::new(FindLayout {
            selection,
            heading: Cell::new(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::find_delta;
    use gpui_kit::{point, px, size, Bounds, Pixels};

    fn row(top: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(top)), size(px(360.), px(height)))
    }

    #[test]
    fn short_split_keeps_the_heading_with_the_first_matching_line() {
        // The four-line paragraph fits the Find pane alone. Centering it
        // would cut through the heading immediately above it.
        for viewport in [row(406., 123.), row(429., 100.)] {
            let heading = row(600., 32.);
            let hit = row(632., 24.);
            let dy = find_delta(
                viewport,
                row(632., 96.),
                hit,
                px(24.),
                Some(heading),
                px(0.),
            );
            assert_eq!(heading.top() + dy, viewport.top());
            assert!(hit.bottom() + dy <= viewport.bottom());
        }
    }

    #[test]
    fn replace_only_corrects_the_clipped_part_of_a_visible_result() {
        let heading = row(448., 32.);
        let block = row(480., 72.);
        let hit = row(480., 24.);
        let delta =
            |viewport, shift| find_delta(viewport, block, hit, px(24.), Some(heading), px(shift));
        assert_eq!(delta(row(438., 155.), 0.), px(0.));
        assert_eq!(delta(row(461., 132.), -23.), px(13.));
        assert_eq!(delta(row(400., 220.), -23.), px(-23.));
        // With too little room for both, clear the heading above the line.
        assert_eq!(delta(row(468., 40.), 0.), px(-12.));
    }

    #[test]
    fn long_wrapped_matches_reveal_the_first_complete_line() {
        let viewport = row(100., 40.);
        let block = row(20., 600.);
        let hit = row(500., 72.);
        let dy = find_delta(viewport, block, hit, px(24.), Some(row(0., 20.)), px(0.));
        assert!(hit.top() + dy >= viewport.top());
        assert!(hit.top() + dy + px(24.) <= viewport.bottom());
        assert_eq!(
            find_delta(viewport, block, row(110., 24.), px(24.), None, px(0.)),
            px(0.)
        );
    }
}
