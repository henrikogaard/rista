//! Resolve a document search hit in the Live block layout, without moving focus.

use super::*;

pub(super) enum FindReveal {
    Pending(Range<usize>, FocusHandle),
    Selected,
    Source(String),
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
    ) -> bool {
        let Some(FindReveal::Pending(hit, focus)) = &self.find_reveal else {
            return false;
        };
        let focus = focus.clone();
        let Some((block, body, selection)) = live_match(parsed, hit) else {
            let hint = self.doc.read(cx).find_source_hint(hit, cx);
            self.request_find(None, focus, cx);
            self.find_reveal = Some(FindReveal::Source(hint));
            return false;
        };
        self.find_reveal = Some(FindReveal::Selected);
        self.active_kind = Some(block.kind.clone());
        self.active_range = Some(block.range.clone());
        self.block_editor.update(cx, |editor, cx| {
            if self.last_block_text != body {
                self.last_block_text = body.clone();
                editor.set_value(body, window, cx);
            }
            editor.set_selection_focus(Some(focus), cx);
            editor.set_selected_range(selection, cx);
        });
        self.refresh_block_decorations(cx);
        true
    }

    pub(super) fn scroll_to_find(
        &self,
    ) -> impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static {
        let scroll = self.scroll.clone();
        move |bounds, window, _| {
            let viewport = scroll.bounds();
            if bounds.top() < viewport.top() || bounds.bottom() > viewport.bottom() {
                let margin = ((viewport.size.height - bounds.size.height) / 2.).max(px(0.));
                let mut offset = scroll.offset();
                offset.y += viewport.top() + margin - bounds.top();
                scroll.set_offset(offset);
                window.refresh();
            }
        }
    }
}
