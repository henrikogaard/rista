//! Map actual Live row geometry to source lines. The title, properties and
//! variable-height blocks make a percentage of scroll distance unreliable.
use super::*;

#[derive(Default)]
pub(super) struct Position {
    pub(super) line: usize,
    pub(super) reveal: Option<usize>,
    scroll_y: Pixels,
    caret: Option<usize>,
}

/// Open only the parents that hide the destination. A folded sibling or a
/// folded destination heading itself can stay collapsed.
pub(super) fn unfold_path(blocks: &[LiveBlock], target: usize, folded: &mut BTreeSet<usize>) {
    let mut depth = match blocks[target].kind {
        BlockKind::Heading(level) => level,
        _ => 7,
    };
    for block in blocks[..target].iter().rev() {
        if let BlockKind::Heading(level) = block.kind {
            if level < depth {
                folded.remove(&block.start_line);
                depth = level;
                if depth == 1 {
                    break;
                }
            }
        }
    }
}

impl LiveView {
    pub(crate) fn section_line(&self) -> usize {
        self.section.line.max(1)
    }

    pub(crate) fn return_to_position(
        &mut self,
        line: usize,
        selection: Option<Range<usize>>,
        offset: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(selection) = selection {
            self.select_document(selection.start, selection.end, window, cx);
        } else {
            self.deactivate_block(window, cx);
        }
        self.scroll.set_offset(offset);
        self.section = Position {
            line,
            scroll_y: offset.y,
            caret: self.active_range.as_ref().map(|r| r.start),
            reveal: None,
        };
        cx.notify();
    }

    pub(super) fn track_sections(
        &self,
        column: Div,
        parsed: &LiveDocument,
        slots: &[RenderSlot],
        cx: &Context<Self>,
    ) -> Div {
        let mut headings = Vec::new();
        let mut active = None;
        for (ix, slot) in slots.iter().enumerate() {
            let block = match slot {
                RenderSlot::Block { index, .. } => &parsed.blocks[*index],
                RenderSlot::Active { range, .. } => {
                    active = Some(ix);
                    let i = parsed
                        .blocks
                        .partition_point(|b| b.range.start < range.start);
                    let Some(b) = parsed
                        .blocks
                        .get(i)
                        .filter(|b| b.range.start == range.start)
                    else {
                        continue;
                    };
                    b
                }
                RenderSlot::EmptyLine { .. } => continue,
            };
            if matches!(block.kind, BlockKind::Heading(_)) {
                headings.push((ix, block.start_line));
            }
        }
        let count = slots.len();
        let view = cx.entity();
        column.on_children_prepainted(move |bounds, _, cx| {
            // Each slot contributes one child immediately before the tail canvas.
            let Some(first) = bounds.len().checked_sub(count + 1) else {
                return;
            };
            let rows = &bounds[first..first + count];
            view.update(cx, |this, cx| {
                let scroll = &this.scroll;
                let top = scroll.bounds().top();
                let y = scroll.offset().y;
                let previous = this.section_line();
                let position = &mut this.section;
                let caret = this.active_range.as_ref().map(|r| r.start);
                if let Some(line) = position.reveal.take() {
                    position.line = line;
                    if let Some(row) = active.and_then(|ix| rows.get(ix)) {
                        let dest =
                            (y + top + px(12.) - row.top()).clamp(-scroll.max_offset().y, px(0.));
                        if dest != y {
                            scroll.set_offset(point(px(0.), dest));
                            cx.notify();
                        }
                    }
                } else if caret.is_some() && caret != position.caret {
                    position.line =
                        this.doc.read(cx).editor.read(cx).cursor_position().line as usize + 1;
                } else if y != position.scroll_y || position.line == 0 {
                    let end = y < px(0.) && -y >= scroll.max_offset().y - px(1.);
                    let count =
                        headings.partition_point(|(ix, _)| end || rows[*ix].top() <= top + px(24.));
                    position.line = count.checked_sub(1).map_or(1, |ix| headings[ix].1);
                }
                position.scroll_y = scroll.offset().y;
                position.caret = caret;
                if previous != this.section_line() {
                    App::notify(cx, this.workspace.entity_id());
                }
            });
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_live_document, unfold_path, visible_blocks, BTreeSet};

    #[test]
    fn jumps_unfold_only_ancestors_of_the_exact_duplicate() {
        let raw = "# Earlier\n\n## Same\n\n# Parent\n\n## Child\n\n### Same\n\nBody\n\n# Other";
        let doc = parse_live_document(raw);
        let mut folded = BTreeSet::from([1, 5, 7, 13]);
        unfold_path(&doc.blocks, 4, &mut folded);
        assert_eq!(folded, BTreeSet::from([1, 13]));
        assert!(visible_blocks(&doc.blocks, &folded, None)
            .iter()
            .any(|row| row.index == 4));
    }
}
