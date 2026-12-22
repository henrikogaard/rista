//! The document's GPUI editor owns the text, selection, and undo transactions.
//! A block editor is only a projection. For structural edits the range replaced
//! by GPUI can differ from the writer's selection (e.g. joining paragraphs).
use super::{ComposerHistoryDirection, Document};
use crate::line_ends::LineEnds;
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
    pending: Option<(ComposerHistoryDirection, u64)>,
}

impl SelectionHistory {
    pub(super) fn prepare(&mut self, direction: ComposerHistoryDirection, text: &str) {
        self.pending = Some((direction, fingerprint(text)));
    }

    pub(super) fn restored(&mut self, text: &str) -> Option<Range<usize>> {
        let (direction, from) = self.pending.take()?;
        let to = fingerprint(text);
        self.changes.iter().rev().find_map(|edit| {
            let (a, b) = match direction {
                ComposerHistoryDirection::Undo => (&edit.after, &edit.before),
                ComposerHistoryDirection::Redo => (&edit.before, &edit.after),
            };
            (a.0 == from && b.0 == to && text.get(b.1.clone()).is_some()).then(|| b.1.clone())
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
                // Preserve the native editor's typing coalescence.
                ed.replace_text_in_range(None, added, window, cx);
            } else {
                ed.set_selected_range(removed, cx);
                ed.replace(added.to_string(), window, cx);
            }
        });
        if !typing {
            let after = self.editor.read(cx).value();
            if self.selection_history.changes.len() == 200 {
                self.selection_history.changes.pop_front();
            }
            self.selection_history.changes.push_back(SelectionChange {
                before: (fingerprint(&value), before),
                after: (fingerprint(&after), self.editor.read(cx).selected_range()),
            });
        }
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
