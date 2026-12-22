//! Map actual Live row geometry to source lines. The title, properties and
//! variable-height blocks make a percentage of scroll distance unreliable.
use super::*;
use std::cell::Cell;

/// Captured only for explicit heading jumps. Fold state affects the meaning
/// of every scroll offset below it.
#[derive(Clone)]
pub(crate) struct ReadingPosition {
    selection: Range<usize>,
    editing: bool,
    offset: Point<Pixels>,
    folded: BTreeSet<usize>,
}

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
    // The items the destination is nested in lie right above it.
    let mut indent = blocks[target]
        .kind
        .is_list_item()
        .then(|| blocks[target].kind.indent());
    for block in blocks[..target].iter().rev() {
        if let Some(inner) = indent {
            match block.kind.content_column() {
                Some(content) if content <= inner => {
                    folded.remove(&block.start_line);
                    indent = Some(block.kind.indent());
                }
                Some(_) => {}
                None => indent = None,
            }
        }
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

/// Keep the folds on unchanged lines on both sides of an edit. A removed
/// heading must never transfer its fold to the next section.
fn remap_folds(folds: &mut BTreeSet<usize>, before: &str, after: &str) {
    if folds.is_empty() {
        return;
    }
    let prefix = before
        .lines()
        .zip(after.lines())
        .take_while(|(a, b)| a == b)
        .count();
    let old = before.lines().count();
    let new = after.lines().count();
    let suffix = before
        .lines()
        .rev()
        .zip(after.lines().rev())
        .take(old.min(new) - prefix)
        .take_while(|(a, b)| a == b)
        .count();
    *folds = folds
        .iter()
        .filter_map(|&line| {
            if line > old {
                None
            } else if line <= prefix {
                Some(line)
            } else if line > old - suffix {
                Some(new - (old - line))
            } else if new == old {
                Some(line)
            } else {
                None
            }
        })
        .collect();
}

impl LiveView {
    pub(super) fn update_document_text(&mut self, text: String) {
        remap_folds(&mut self.folded_headings, &self.last_doc_text, &text);
        self.last_doc_text = text;
    }

    pub(crate) fn section_line(&self) -> usize {
        self.section.line.max(1)
    }

    pub(crate) fn reading_position(&self, cx: &App) -> ReadingPosition {
        let selection = self.document_selection(cx);
        ReadingPosition {
            editing: selection.is_some(),
            selection: selection.unwrap_or_else(|| self.note_selection(cx)),
            offset: self.scroll.offset(),
            folded: self.folded_headings.clone(),
        }
    }

    pub(crate) fn return_to_position(
        &mut self,
        line: usize,
        original: ReadingPosition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.folded_headings = original.folded;
        let selection = original.selection;
        if original.editing {
            self.select_document(selection.start, selection.end, window, cx);
        } else {
            self.deactivate_block(window, cx);
            let selection = self.ends.range_in_note(&self.note(cx), &selection);
            self.doc
                .read(cx)
                .editor
                .clone()
                .update(cx, |ed, cx| ed.set_selected_range(selection, cx));
        }
        self.scroll.set_offset(original.offset);
        self.section = Position {
            line,
            scroll_y: original.offset.y,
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
        move |bounds, window, cx| {
            // Inline images are measured without the column, so they need its width.
            let images = view.read(cx).images.clone();
            if images.constrain_width(bounds.size.width, cx) {
                let live = view.entity_id();
                window.on_next_frame(move |_, cx| cx.notify(live));
            }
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
    fn folded_duplicate_follows_edits_earlier_in_the_note() {
        let before = "# Parent\n## Tide\nBody\n## Tide\nMore";
        let after = before.replacen("Body", "Edited\n\nBody", 1);
        let mut folds = BTreeSet::from([4]);
        super::remap_folds(&mut folds, before, &after);
        assert_eq!(folds, BTreeSet::from([6]));
        super::remap_folds(&mut folds, &after, before);
        assert_eq!(folds, BTreeSet::from([4]));
        super::remap_folds(&mut folds, before, "# Parent\n## Tide\nBody\nMore");
        assert!(folds.is_empty());
    }

    #[test]
    fn a_jump_into_a_folded_list_opens_only_the_items_it_is_nested_in() {
        let raw = "- Boats\n  - Skiff\n    - Oars\n  - Ketch\n    - Mast\n";
        let doc = parse_live_document(raw);
        let mut folded = BTreeSet::from([1, 2, 4]);
        unfold_path(&doc.blocks, 4, &mut folded);
        assert_eq!(folded, BTreeSet::from([2]));
        assert!(visible_blocks(&doc.blocks, &folded, None)
            .iter()
            .any(|row| row.index == 4));
    }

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
