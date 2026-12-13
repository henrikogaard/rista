//! Map actual Live row geometry to source lines. The title, properties and
//! variable-height blocks make a percentage of scroll distance unreliable.
use super::*;
use std::cell::Cell;

#[derive(Default)]
pub(super) struct Position {
    pub(super) line: usize,
    pub(super) reveal: bool,
    scroll_y: Pixels,
    caret: Option<(usize, usize)>,
    reading: Rc<Cell<usize>>,
    active_top: Rc<Cell<Option<Pixels>>>,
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
            caret: self.section_caret(cx),
            ..Default::default()
        };
        cx.notify();
    }

    fn section_caret(&self, cx: &App) -> Option<(usize, usize)> {
        Some((
            self.active_range.as_ref()?.start,
            self.block_editor.read(cx).cursor(),
        ))
    }

    /// Observe each heading in paint order, including the editable row.
    /// No dependence on the number of rows above the note or on how its
    /// parent measures children for wrapping, zoom or typewriter scrolling.
    pub(super) fn measure_section(
        &self,
        line: Option<usize>,
        active: bool,
    ) -> impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static {
        let scroll = self.scroll.clone();
        let reading = self.section.reading.clone();
        let active_top = self.section.active_top.clone();
        move |bounds, _, _| {
            if active {
                active_top.set(Some(bounds.top()));
            }
            if let Some(line) = line {
                let y = scroll.offset().y;
                let end = y < px(0.) && -y >= scroll.max_offset().y - px(1.);
                if end || bounds.top() <= scroll.bounds().top() + px(24.) {
                    reading.set(line);
                }
            }
        }
    }

    /// Finish after the last row. GPUI ignores refreshes during prepaint, so
    /// request the new viewport and highlight on the following frame.
    pub(super) fn finish_sections(
        cx: &Context<Self>,
    ) -> impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static {
        let view = cx.entity();
        move |_, window, cx| {
            let this = view.read(cx);
            let reading = this.section.reading.take().max(1);
            let active_top = this.section.active_top.take();
            let y = this.scroll.offset().y;
            let caret = this.section_caret(cx);
            if !this.section.reveal
                && y == this.section.scroll_y
                && caret == this.section.caret
                && this.section.line != 0
            {
                return;
            }
            let workspace = this.workspace.clone();
            let prev = this.section_line();
            let changed = view.update(cx, |this, cx| {
                let position = &mut this.section;
                let mut moved = false;
                if std::mem::take(&mut position.reveal) {
                    if let Some(row_top) = active_top {
                        let scroll = &this.scroll;
                        let dest = (y + scroll.bounds().top() + px(12.) - row_top)
                            .clamp(-scroll.max_offset().y, px(0.));
                        if dest != y {
                            scroll.set_offset(point(px(0.), dest));
                            moved = true;
                        }
                    }
                } else if caret.is_some() && caret != position.caret {
                    position.line =
                        this.doc.read(cx).editor.read(cx).cursor_position().line as usize + 1;
                } else if y != position.scroll_y || position.line == 0 {
                    position.line = reading;
                }
                position.scroll_y = this.scroll.offset().y;
                position.caret = caret;
                moved || prev != this.section_line()
            });
            if changed {
                window.on_next_frame(move |window, cx| {
                    cx.notify(workspace.entity_id());
                    window.refresh();
                });
            }
        }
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
