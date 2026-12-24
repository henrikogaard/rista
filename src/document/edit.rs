//! The document's GPUI editor owns the text, selection, and undo transactions.
//! A block editor is only a projection. For structural edits the range replaced
//! by GPUI can differ from the writer's selection (e.g. joining paragraphs).
use super::{moved_selection, ComposerHistoryDirection, Document};
use crate::line_ends::LineEnds;
use gpui_kit::component::input::EditorState;
use gpui_kit::{Context, EntityInputHandler, Window};
use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

fn fingerprint(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

struct SelectionChange {
    before: (u64, Range<usize>),
    after: (u64, Range<usize>),
}

/// Remember only selection adjustments, never a second copy of undo text.
/// A native Source edit, coalesced typing or reload that doesn't match the
/// exact transition keeps the native selection.
#[derive(Default)]
pub(super) struct SelectionHistory {
    changes: VecDeque<SelectionChange>,
    /// An undo or redo of a text, and the selection that waits from one before
    /// it. The note says that it changed after both.
    pending: Option<(ComposerHistoryDirection, u64, Option<Range<usize>>)>,
}

impl SelectionHistory {
    /// `before` and `after` are a text and what is selected in it.
    fn record(&mut self, before: (&str, Range<usize>), after: (&str, Range<usize>)) {
        if self.changes.len() == 200 {
            self.changes.pop_front();
        }
        self.changes.push_back(SelectionChange {
            before: (fingerprint(before.0), before.1),
            after: (fingerprint(after.0), after.1),
        });
    }

    pub(super) fn prepare(&mut self, direction: ComposerHistoryDirection, text: &str) {
        let from = fingerprint(text);
        let waits = self.waiting(from);
        self.pending = Some((direction, from, waits));
    }

    pub(super) fn restored(&mut self, text: &str) -> Option<Range<usize>> {
        (self.waiting(fingerprint(text))).filter(|range| text.get(range.clone()).is_some())
    }

    /// The selection of the text that is there now. An undo that had nothing
    /// to change leaves the one that waits.
    fn waiting(&mut self, to: u64) -> Option<Range<usize>> {
        let (direction, from, waits) = self.pending.take()?;
        if from == to {
            return waits;
        }
        self.changes.iter().rev().find_map(|edit| {
            let (a, b) = match direction {
                ComposerHistoryDirection::Undo => (&edit.after, &edit.before),
                ComposerHistoryDirection::Redo => (&edit.before, &edit.after),
            };
            (a.0 == from && b.0 == to).then(|| b.1.clone())
        })
    }
}

/// Limit a projected edit to the bytes that actually changed. A preferred
/// range disambiguates repeated characters on either side of the caret.
fn changed_range(old: &str, new: &str, selected: Range<usize>) -> (Range<usize>, Range<usize>) {
    if old.get(selected.clone()).is_some()
        && new.len() >= old.len() - selected.len()
        && new.starts_with(&old[..selected.start])
        && new.ends_with(&old[selected.end..])
    {
        return (
            selected.clone(),
            selected.start..new.len() - (old.len() - selected.end),
        );
    }
    let start = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let suffix = old[start..]
        .chars()
        .rev()
        .zip(new[start..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    (start..old.len() - suffix, start..new.len() - suffix)
}

impl Document {
    /// Write `replacement`, with the note's own line breaks, over `range`.
    pub(crate) fn replace_live_range(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        let value = self.editor.read(cx).value();
        let Some(old) = value.get(range.clone()) else {
            return;
        };
        let replacement = &*LineEnds::of(&value).write(replacement);
        if old == replacement {
            return;
        }
        let before = self.editor.read(cx).selected_range();
        let preferred =
            before.start.saturating_sub(range.start)..before.end.saturating_sub(range.start);
        let (removed, added) = changed_range(old, replacement, preferred);
        let removed = range.start + removed.start..range.start + removed.end;
        let added = &replacement[added];
        let typing = before == removed
            && before.is_empty()
            && added.chars().count() == 1
            && added.chars().all(|c| c.is_alphanumeric() || c == ' ');
        self.editor.update(cx, |ed, cx| {
            if typing {
                // Preserve the native editor's typing coalescence. Its list of
                // suggestions stays shut: the block has one, and the keys.
                let suggestions = ed.lsp_mut().completion_provider.take();
                ed.replace_text_in_range(None, added, window, cx);
                ed.lsp_mut().completion_provider = suggestions;
            } else {
                ed.set_selected_range(removed, cx);
                ed.replace(added.to_string(), window, cx);
            }
        });
        if !typing {
            let editor = self.editor.read(cx);
            self.selection_history
                .record((&value, before), (&editor.value(), editor.selected_range()));
        }
    }

    /// Puts `new` in the place of each of `ranges`, which are sorted and apart
    /// from each other, in one undo step. The caret and the selection stay
    /// with their words, also after undo.
    pub(crate) fn replace_ranges(
        &mut self,
        ranges: &[Range<usize>],
        new: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((first, rest)) = ranges.split_first().filter(|_| !self.is_canvas) else {
            return;
        };
        let editor = self.editor.read(cx);
        let (text, before) = (editor.value(), editor.selected_range());
        let after = super::moved_place(&text, ranges, new, before.start)
            ..super::moved_place(&text, ranges, new, before.end);
        let now = self.editor.update(cx, |editor, cx| {
            let scroll = editor.scroll_offset();
            editor.set_selected_range(first.clone(), cx);
            for range in rest {
                editor.add_selection(range.clone(), cx);
            }
            editor.replace(new.to_owned(), window, cx);
            editor.set_selected_range(after.clone(), cx);
            editor.set_scroll_offset(scroll, cx);
            editor.value()
        });
        self.selection_history
            .record((&text, before), (&now, after));
    }

    /// Change the note somewhere else than at the caret, as in a cell of a
    /// drawn table. The caret stays where the writer put it, and so does what
    /// is on the screen, also when the change is undone.
    pub(super) fn keep_selection<R>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut EditorState, &mut Context<EditorState>) -> R,
    ) -> R {
        let (before, selection) = {
            let editor = self.editor.read(cx);
            (editor.value(), editor.selected_range())
        };
        self.editor.update(cx, |editor, cx| {
            let scroll = editor.scroll_offset();
            let done = change(editor, cx);
            let now = editor.value();
            if now != before {
                let moved = moved_selection(&before, &now, &selection);
                editor.set_selected_range(moved.clone(), cx);
                editor.set_scroll_offset(scroll, cx);
                self.selection_history
                    .record((&before, selection), (&now, moved));
            }
            done
        })
    }

    pub(crate) fn finish_projected_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(last) = self.selection_history.changes.back_mut() {
            let editor = self.editor.read(cx);
            if last.after.0 == fingerprint(&editor.value()) {
                last.after.1 = editor.selected_range();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_boundaries_do_not_split_utf8_or_drift_over_repeated_text() {
        assert_eq!(changed_range("aaaa", "aaaaa", 1..1), (1..1, 1..2));
        assert_eq!(changed_range("Æ🌑b", "Æ🌒b", 0..0), (2..6, 2..6));
        assert_eq!(changed_range("a\n\nb", "ab", 3..3), (1..3, 1..1));
    }

    #[test]
    fn native_history_restores_the_selection_only_for_the_matching_edit() {
        let mut history = SelectionHistory::default();
        history.changes.push_back(SelectionChange {
            before: (fingerprint("a\n\nb"), 1..4),
            after: (fingerprint("aZ"), 2..2),
        });
        history.prepare(ComposerHistoryDirection::Undo, "aZ");
        assert_eq!(history.restored("a\n\nb"), Some(1..4));
        history.prepare(ComposerHistoryDirection::Redo, "a\n\nb");
        assert_eq!(history.restored("aZ"), Some(2..2));
        history.prepare(ComposerHistoryDirection::Undo, "aX");
        assert_eq!(history.restored("a\n\nb"), None);
    }
}
