//! Convert between document bytes and the local editor's prefix-free text.
use super::LiveView;
use super::{block_editable_body, parse_live_document, BlockKind, LiveBlock};
use gpui_kit::{App, Context, EntityInputHandler, Pixels, Point, Window};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, PartialEq)]
pub(super) struct Projection {
    pub span: Range<usize>,
    pub kind: BlockKind,
    pub body: String,
    pub selection: Range<usize>,
}

fn prefix(kind: &BlockKind, source: &str, body: &str) -> usize {
    if kind.is_list_item() {
        return source.len().saturating_sub(body.len());
    }
    if matches!(kind, BlockKind::Heading(_)) && source.trim_start().starts_with('#') {
        let rest = source.trim_start().trim_start_matches('#');
        return source.len() - rest.strip_prefix(' ').unwrap_or(rest).len();
    }
    source.find(body).unwrap_or(0)
}

pub(super) fn body_start(block: &LiveBlock, body: &str) -> usize {
    block.range.start + prefix(&block.kind, &block.source, body)
}

pub(super) fn replace_body(kind: &BlockKind, source: &str, old: &str, new: &str) -> String {
    let start = prefix(kind, source, old);
    if source.get(start..start + old.len()) == Some(old) && !old.is_empty() {
        format!(
            "{}{}{}",
            &source[..start],
            new,
            &source[start + old.len()..]
        )
    } else {
        super::serialize_block_markdown(kind, new)
    }
}

/// Keep a single native editor for the selected interval. When the range spans
/// blocks its interior (including separators and Markdown markers) is verbatim.
pub(super) fn project(raw: &str, range: Range<usize>) -> Option<Projection> {
    raw.get(range.clone())?;
    let parsed = parse_live_document(raw);
    let first = parsed.blocks.iter().find(|b| b.range.end >= range.start);
    let last = parsed.blocks.iter().rfind(|b| b.range.start <= range.end);
    if let (Some(a), Some(b)) = (first, last) {
        if a.range == b.range {
            let body = block_editable_body(&a.kind, &a.source);
            let offset = body_start(a, &body);
            if range.start >= offset
                && range.end <= offset + body.len()
                && raw.get(offset..offset + body.len()) == Some(&body)
            {
                return Some(Projection {
                    span: a.range.clone(),
                    kind: a.kind.clone(),
                    body,
                    selection: range.start - offset..range.end - offset,
                });
            }
        }
    }
    if range.is_empty() && first.is_none_or(|b| b.range.start > range.start) {
        return Some(Projection {
            span: range,
            kind: BlockKind::Paragraph,
            body: String::new(),
            selection: 0..0,
        });
    }
    let start = first.map_or(range.start, |b| b.range.start.min(range.start));
    let end = last.map_or(range.end, |b| b.range.end.max(range.end));
    Some(Projection {
        span: start..end,
        kind: BlockKind::Other,
        body: raw[start..end].to_string(),
        selection: range.start - start..range.end - start,
    })
}

pub(super) fn adjacent(
    raw: &str,
    span: &Range<usize>,
    backward: bool,
    vertical_head: Option<usize>,
) -> Option<usize> {
    let parsed = parse_live_document(raw);
    let column = vertical_head.map(|head| {
        let start = parsed
            .blocks
            .iter()
            .find(|b| b.range.start <= head && head <= b.range.end)
            .map(|b| body_start(b, &block_editable_body(&b.kind, &b.source)))
            .unwrap_or(head);
        raw.get(start..head)
            .unwrap_or_default()
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .graphemes(true)
            .count()
    });
    let block = if backward {
        parsed.blocks.iter().rfind(|b| b.range.end <= span.start)
    } else {
        parsed.blocks.iter().find(|b| b.range.start >= span.end)
    }?;
    let body = block_editable_body(&block.kind, &block.source);
    let start = body_start(block, &body);
    let line = if backward {
        body.rsplit('\n').next()?
    } else {
        body.split('\n').next()?
    };
    let base = if backward { body.len() - line.len() } else { 0 };
    let col = column.unwrap_or(if backward { usize::MAX } else { 0 });
    Some(
        start
            + base
            + line
                .grapheme_indices(true)
                .nth(col)
                .map_or(line.len(), |(i, _)| i),
    )
}

/// Delimiters next to inner whitespace are literal Markdown.
pub(super) fn trim_selection(text: &str, range: Range<usize>) -> Option<Range<usize>> {
    let selected = text.get(range.clone())?;
    let trimmed = selected.trim();
    let start = range.start + selected.len() - selected.trim_start().len();
    (!trimmed.is_empty()).then_some(start..start + trimmed.len())
}

/// Wrap each selected block independently. A delimiter must never span the
/// blank line between paragraphs or swallow a list marker.
pub(super) fn wrap_blocks(
    text: &str,
    sel: Range<usize>,
    marker: &str,
) -> Option<(String, Range<usize>)> {
    let mut edits = Vec::new();
    for block in parse_live_document(text).blocks {
        if block.range.end <= sel.start
            || block.range.start >= sel.end
            || matches!(
                block.kind,
                BlockKind::Code | BlockKind::Table | BlockKind::ThematicBreak | BlockKind::Other
            )
        {
            continue;
        }
        let body = block_editable_body(&block.kind, &block.source);
        let start = body_start(&block, &body);
        let range = start.max(sel.start)..(start + body.len()).min(sel.end);
        if let Some(trimmed) = trim_selection(text, range) {
            edits.push((start..start + body.len(), trimmed));
        }
    }
    if edits.is_empty() {
        return None;
    }
    let m = marker.len();
    let mut updated = String::with_capacity(text.len() + 2 * m * edits.len());
    let mut cursor = 0;
    let mut selected = None;
    let mut end = 0;
    for (body, range) in edits {
        let start = range.start.saturating_sub(m).max(body.start);
        let stop = (range.end + m).min(body.end);
        let left = if text.get(start..range.start) == Some(marker) {
            start
        } else {
            range.start
        };
        let right = if text.get(range.end..stop) == Some(marker) {
            stop
        } else {
            range.end
        };
        let wrapped = right - left >= 2 * m
            && text[left..right].starts_with(marker)
            && text[left..right].ends_with(marker);
        let inner = if wrapped {
            left + m..right - m
        } else {
            range.clone()
        };
        let outer = if wrapped { left..right } else { range };
        updated.push_str(&text[cursor..outer.start]);
        if !wrapped {
            updated.push_str(marker);
        }
        selected.get_or_insert(updated.len());
        updated.push_str(&text[inner]);
        end = updated.len();
        if !wrapped {
            updated.push_str(marker);
        }
        cursor = outer.end;
    }
    updated.push_str(&text[cursor..]);
    Some((updated, selected?..end))
}

impl LiveView {
    fn body_offset(&self) -> Option<usize> {
        let span = self.active_range.as_ref()?;
        let source = self.last_doc_text.get(span.clone())?;
        Some(span.start + prefix(self.active_kind.as_ref()?, source, &self.last_block_text))
    }

    pub(super) fn document_selection(&self, cx: &App) -> Option<Range<usize>> {
        let origin = self.body_offset()?;
        let selection = self.block_editor.read(cx).selected_range();
        let range = origin + selection.start..origin + selection.end;
        self.last_doc_text.get(range.clone())?;
        Some(range)
    }

    pub(super) fn sync_selection(&mut self, cx: &mut Context<Self>) {
        let Some(range) = self.document_selection(cx) else {
            return;
        };
        if self.reverse_selection.as_ref() != Some(&range) {
            self.reverse_selection = None;
        }
        let doc = self.doc.read(cx);
        let editor = doc.editor.clone();
        if editor.read(cx).selected_range() != range {
            editor.update(cx, |ed, cx| ed.set_selected_range(range, cx));
        }
        cx.notify();
    }

    pub(super) fn select_document(
        &mut self,
        anchor: usize,
        head: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = anchor.min(head)..anchor.max(head);
        let Some(view) = project(&self.last_doc_text, range.clone()) else {
            return;
        };
        self.active_range = Some(view.span);
        self.active_kind = Some(view.kind);
        self.reverse_selection = (head < anchor).then_some(range);
        self.load_block_editor(view.body, view.selection.start, window, cx);
        self.block_editor
            .update(cx, |ed, cx| ed.set_selected_range(view.selection, cx));
        self.sync_selection(cx);
    }

    pub(super) fn end_editor_drag(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.drag.take() else { return };
        if drag.from_editor {
            return;
        }
        let index = self.block_editor.update(cx, |ed, cx| {
            ed.character_index_for_point(position, window, cx)
        });
        if let (Some(utf16), Some(origin)) = (index, self.body_offset()) {
            let offset = self
                .last_block_text
                .chars()
                .scan(0, |n, ch| {
                    *n += ch.len_utf16();
                    (*n <= utf16).then_some(ch.len_utf8())
                })
                .sum::<usize>();
            self.select_document(drag.anchor, origin + offset, window, cx);
            cx.stop_propagation();
        }
    }

    pub(super) fn extend(
        &mut self,
        backward: bool,
        vertical: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(span) = self.active_range.clone() else {
            return;
        };
        let Some(selection) = self.document_selection(cx) else {
            return;
        };
        let ed = self.block_editor.read(cx);
        let reverse = self.reverse_selection.as_ref() == Some(&selection);
        let (anchor, head) = if reverse || ed.cursor() == ed.selected_range().start {
            (selection.end, selection.start)
        } else {
            (selection.start, selection.end)
        };
        let Some(start) = self.body_offset() else {
            return;
        };
        let local = head - start;
        let body = &self.last_block_text;
        let Some(left) = body.get(..local) else {
            return;
        };
        let right = &body[local..];
        let side = if backward { left } else { right };
        let boundary = if vertical {
            !side.contains('\n')
        } else {
            side.is_empty()
        };
        if vertical && boundary {
            let edge = if backward { 0 } else { body.len() };
            if let (Some(current), Some(last)) = (
                ed.range_to_bounds(&(local..local)),
                ed.range_to_bounds(&(edge..edge)),
            ) {
                if current.top() != last.top() {
                    return;
                }
            }
        }
        let col = left
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .graphemes(true)
            .count();
        let next = if boundary {
            adjacent(
                &self.last_doc_text,
                &span,
                backward,
                vertical.then_some(head),
            )
        } else if !reverse {
            // Preserve native movement on soft-wrapped lines and within a block.
            return;
        } else if vertical {
            let line = if backward {
                left.rsplit_once('\n').map(|(part, _)| {
                    let line = part.rsplit('\n').next().unwrap_or_default();
                    (part.len() - line.len(), line)
                })
            } else {
                right.split_once('\n').map(|(_, part)| {
                    (
                        body.len() - part.len(),
                        part.split('\n').next().unwrap_or_default(),
                    )
                })
            };
            line.map(|(base, line)| {
                start
                    + base
                    + line
                        .grapheme_indices(true)
                        .nth(col)
                        .map_or(line.len(), |(i, _)| i)
            })
        } else if backward {
            left.graphemes(true).next_back().map(|g| head - g.len())
        } else {
            right.graphemes(true).next().map(|g| head + g.len())
        };
        if let Some(target) = next {
            self.select_document(anchor, target, window, cx);
            cx.stop_propagation();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{adjacent, parse_live_document, project, replace_body};

    #[test]
    fn a_body_edit_preserves_the_original_prefix_and_suffix() {
        for (raw, body, expected) in [
            ("- [X] X", "X", "- [X] Y"),
            ("## Title ##", "Title", "## Y ##"),
            ("Title\n=====", "Title", "Y\n====="),
        ] {
            let block = &parse_live_document(raw).blocks[0];
            assert_eq!(replace_body(&block.kind, raw, body, "Y"), expected);
        }
    }

    #[test]
    fn shift_down_keeps_the_body_column_after_a_heading() {
        let raw = "North wind\n\n## Tide table\n\n- First light";
        let head = raw.find("table").unwrap() + 1;
        let span = 0..raw.find("\n\n-").unwrap();
        assert_eq!(adjacent(raw, &span, false, Some(head)), raw.find("light"));
    }

    #[test]
    fn format_keeps_trailing_spaces_outside_the_delimiters() {
        let raw = "North wind\n\n## Tide table\n\n- First light";
        let range = raw.find("wind").unwrap()..raw.find("light").unwrap();
        let (marked, _) = super::wrap_blocks(raw, range, "*").unwrap();
        assert_eq!(marked, "North *wind*\n\n## *Tide table*\n\n- *First* light");
    }

    #[test]
    fn projection_round_trips_carets_gaps_and_multiblock_selection() {
        let raw = "## First\n\nÆgir 🐚\n\n- [x] Last\n\n[ref]: /url";
        let first = raw.find("irst").unwrap();
        let last = raw.find("ast").unwrap();
        let one = project(raw, first..first).unwrap();
        assert_eq!(one.body, "First");
        assert_eq!(one.selection, 1..1);
        let multi = project(raw, first..last).unwrap();
        assert_eq!(&multi.body[multi.selection.clone()], &raw[first..last]);
        let mut saved = raw.to_owned();
        saved.replace_range(multi.span, &multi.body.replace(&raw[first..last], "!"));
        assert_eq!(saved, "## F!ast\n\n[ref]: /url");
        assert_eq!(
            adjacent(raw, &one.span, false, Some(first)),
            Some(raw.find("gir").unwrap())
        );
        assert!(project(raw, first..raw.find('🐚').unwrap() + 1).is_none());
    }
}
