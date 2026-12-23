//! Convert between document bytes and the local editor's prefix-free text.
use super::{block_editable_body, parse_live_document, BlockKind, LiveBlock};
use super::{caret, LiveView};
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

/// Quotes can mix indented markers, bare `>` and lazy continuation lines.
/// Keep the exact byte offset while stripping each line for the editor.
pub(super) fn quote_lines(source: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut offset = 0;
    source.split_inclusive('\n').map(move |raw| {
        let line = raw.lines().next().unwrap_or_default();
        let trimmed = line.trim_start();
        let shown = trimmed
            .strip_prefix("> ")
            .or_else(|| trimmed.strip_prefix('>'))
            .unwrap_or(line);
        let start = offset + line.len() - shown.len();
        offset += raw.len();
        (start, shown)
    })
}

/// Local editor bytes and their matching source bytes. Both endpoints
/// are valid caret positions, including the lone position on a blank line.
fn body_runs<'a>(
    kind: &BlockKind,
    source: &'a str,
    body: &str,
) -> impl Iterator<Item = (Range<usize>, Range<usize>)> + 'a {
    let quoted = matches!(kind, BlockKind::Blockquote { callout: None });
    let contiguous = (!quoted)
        .then(|| {
            let start = prefix(kind, source, body);
            (0..body.len(), start..start + body.len())
        })
        .filter(|(_, range)| source.get(range.clone()) == Some(body));
    let mut local = 0;
    contiguous
        .into_iter()
        .chain(
            quote_lines(if quoted { source } else { "" }).map(move |(start, line)| {
                let range = local..local + line.len();
                local = range.end + 1;
                (range, start..start + line.len())
            }),
        )
}

pub(super) fn source_byte(
    kind: &BlockKind,
    source: &str,
    body: &str,
    local: usize,
) -> Option<usize> {
    let (shown, raw) =
        body_runs(kind, source, body).find(|(r, _)| r.start <= local && local <= r.end)?;
    Some(raw.start + (local - shown.start))
}

pub(super) fn body_byte(block: &LiveBlock, body: &str, offset: usize) -> Option<usize> {
    let byte = offset.checked_sub(block.range.start)?;
    let (shown, raw) = body_runs(&block.kind, &block.source, body)
        .find(|(_, r)| r.start <= byte && byte <= r.end)?;
    Some(shown.start + (byte - raw.start))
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
            if let (Some(start), Some(end)) = (
                body_byte(a, &body, range.start),
                body_byte(a, &body, range.end),
            ) {
                return Some(Projection {
                    span: a.range.clone(),
                    kind: a.kind.clone(),
                    body,
                    selection: start..end,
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
        let Some(block) = parsed
            .blocks
            .iter()
            .find(|b| b.range.start <= head && head <= b.range.end)
        else {
            return 0;
        };
        let body = block_editable_body(&block.kind, &block.source);
        body_byte(block, &body, head)
            .and_then(|end| body.get(..end))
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
    let line = if backward {
        body.rsplit('\n').next()?
    } else {
        body.split('\n').next()?
    };
    let base = if backward { body.len() - line.len() } else { 0 };
    let col = column.unwrap_or(if backward { usize::MAX } else { 0 });
    let local = base
        + line
            .grapheme_indices(true)
            .nth(col)
            .map_or(line.len(), |(i, _)| i);
    Some(block.range.start + source_byte(&block.kind, &block.source, &body, local)?)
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
        for (_, run) in body_runs(&block.kind, &block.source, &body) {
            let start = block.range.start + run.start;
            let end = block.range.start + run.end;
            if let Some(trimmed) = trim_selection(text, start.max(sel.start)..end.min(sel.end)) {
                edits.push((start..end, trimmed));
            }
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
    fn document_byte(&self, local: usize) -> Option<usize> {
        let span = self.active_range.as_ref()?;
        let source = self.last_doc_text.get(span.clone())?;
        Some(
            span.start
                + source_byte(
                    self.active_kind.as_ref()?,
                    source,
                    &self.last_block_text,
                    local,
                )?,
        )
    }

    pub(super) fn document_selection(&self, cx: &App) -> Option<Range<usize>> {
        let selection = self.block_editor.read(cx).selected_range();
        let range = self.document_byte(selection.start)?..self.document_byte(selection.end)?;
        self.last_doc_text.get(range.clone())?;
        Some(range)
    }

    pub(super) fn sync_selection(&mut self, cx: &mut Context<Self>) {
        let Some(range) = self.document_selection(cx) else {
            return;
        };
        // The note was changed and not read again yet, so the block's places
        // are in the text before that.
        let read = self.last_doc_text.len();
        let read = self.ends.place_in_note(&self.last_doc_text, read);
        if read != self.doc.read(cx).editor.read(cx).text().len() {
            return;
        }
        if self.reverse_selection.as_ref() != Some(&range) {
            self.reverse_selection = None;
        }
        let doc = self.doc.read(cx);
        let editor = doc.editor.clone();
        let range = self.ends.range_in_note(&self.last_doc_text, &range);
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
        // The properties are not shown as text, and text above them would stop
        // them from being properties.
        let range = crate::properties::below_frontmatter(
            &self.last_doc_text,
            &(anchor.min(head)..anchor.max(head)),
        );
        let range = caret::below_properties(&self.last_doc_text, &range).map_or(range, |at| at..at);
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
        if let Some(utf16) = index {
            let offset = self
                .last_block_text
                .chars()
                .scan(0, |n, ch| {
                    *n += ch.len_utf16();
                    (*n <= utf16).then_some(ch.len_utf8())
                })
                .sum::<usize>();
            let Some(head) = self.document_byte(offset) else {
                return;
            };
            self.select_document(drag.anchor, head, window, cx);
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
        let (anchor, head, local) = if reverse || ed.cursor() == ed.selected_range().start {
            (selection.end, selection.start, ed.selected_range().start)
        } else {
            (selection.start, selection.end, ed.selected_range().end)
        };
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
            line.and_then(|(base, line)| {
                self.document_byte(
                    base + line
                        .grapheme_indices(true)
                        .nth(col)
                        .map_or(line.len(), |(i, _)| i),
                )
            })
        } else if backward {
            left.graphemes(true)
                .next_back()
                .and_then(|g| self.document_byte(local - g.len()))
        } else {
            right
                .graphemes(true)
                .next()
                .and_then(|g| self.document_byte(local + g.len()))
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
    fn multiline_quote_maps_the_second_line_and_preserves_every_prefix() {
        let raw = "> first\n> second";
        let start = raw.find("second").unwrap();
        let view = project(raw, start..raw.len()).unwrap();
        assert_eq!(view.body, "first\nsecond");
        assert_eq!(view.selection, 6..12);
        let first = super::source_byte(&view.kind, raw, &view.body, view.selection.start).unwrap();
        let last = super::source_byte(&view.kind, raw, &view.body, view.selection.end).unwrap();
        assert_eq!(first..last, start..raw.len());
        let (marked, selected) = super::super::toggle_wrap_selection(raw, first..last, "**");
        assert_eq!(marked, "> first\n> **second**");
        let view = project(&marked, selected).unwrap();
        assert_eq!(&view.body[view.selection], "second");
        let (both, selected) = super::wrap_blocks(raw, 2..raw.len(), "**").unwrap();
        assert_eq!(both, "> **first**\n> **second**");
        assert_eq!(super::wrap_blocks(&both, selected, "**").unwrap().0, raw);
    }

    #[test]
    fn quote_carets_round_trip_unicode_blank_lines_and_lazy_continuations() {
        let raw = "> Å\r\n>\r\n  > 🐚\r\nlazy";
        let block = &parse_live_document(raw).blocks[0];
        let body = super::block_editable_body(&block.kind, &block.source);
        assert_eq!(body, "Å\n\n🐚\nlazy");
        for local in body.char_indices().map(|(i, _)| i).chain([body.len()]) {
            let source = super::source_byte(&block.kind, raw, &body, local).unwrap();
            assert_eq!(super::body_byte(block, &body, source), Some(local));
        }
        assert_eq!(
            super::body_byte(block, &body, raw.find('🐚').unwrap()),
            body.find('🐚')
        );
        assert_eq!(
            super::body_byte(block, &body, raw.find("> 🐚").unwrap()),
            None
        );
    }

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
