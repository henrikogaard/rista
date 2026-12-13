//! Sentence focus changes only the paint of the editor's existing text.
use gpui_kit::component::input::{
    EditorState, Rope, RopeExt, TextDecoration, TextDecorationCollection,
};
use gpui_kit::{point, px, App, Entity, HighlightStyle, Pixels, ScrollHandle};
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Dimming {
    Gentle,
    Strong,
    #[default]
    #[serde(other)]
    Balanced,
}

impl Dimming {
    pub(crate) fn fade(self) -> f32 {
        match self {
            Self::Gentle => 0.18,
            Self::Balanced => 0.30,
            // Keep Graphite Day prose above 4.5:1 even at the strongest setting.
            Self::Strong => 0.38,
        }
    }
}

// Logical lines (including individual headings and list items) are hard
// boundaries. Soft wrapping has no effect on the underlying byte offsets.
fn sentence(text: &Rope, at: usize) -> Range<usize> {
    let row = text.offset_to_point(at).row;
    let base = text.line_start_offset(row);
    let line = text.slice_line(row).to_string();
    let mut start = 0;
    let mut chars = line.char_indices().peekable();
    while let Some((i, mark)) = chars.next() {
        if !matches!(mark, '.' | '?' | '!' | '…' | '。' | '！' | '？' | '؟' | '।') {
            continue;
        }
        while chars
            .next_if(|(_, c)| "!?…。.？！’”'\")]}»*_~`".contains(*c))
            .is_some()
        {}
        let Some(&(mut end, next)) = chars.peek() else {
            break;
        };
        if !next.is_whitespace() && !matches!(mark, '。' | '！' | '？') {
            continue; // Decimal, domain name or other internal punctuation.
        }
        if mark == '.' {
            let prefix = line[start..i].trim();
            let word = prefix.split_whitespace().next_back().unwrap_or_default();
            if (!prefix.is_empty() && prefix.bytes().all(|b| b.is_ascii_digit()))
                || matches!(
                    word,
                    "Mr" | "Mrs" | "Ms" | "Dr" | "Prof" | "e.g" | "i.e" | "f.eks" | "bl.a"
                )
            {
                continue;
            }
        }
        while let Some((pos, space)) = chars.next_if(|(_, c)| c.is_whitespace()) {
            end = pos + space.len_utf8();
        }
        // A trailing space belongs to the preceding sentence until the
        // writer starts the next one. EOF must not become an empty sentence.
        if at < base + end || end == line.len() {
            return base + start..base + end;
        }
        start = end;
    }
    base + start..base + line.len()
}

fn lit(text: &Rope, selection: Range<usize>) -> Range<usize> {
    let first = sentence(text, selection.start);
    if selection.end <= first.end {
        return first;
    }
    // offset_to_point clips a byte inside the last scalar to its start.
    let last = sentence(text, selection.end - 1);
    first.start..last.end.max(selection.end)
}

/// Separate from the Markdown pass so navigation never parses the note.
/// Even a cross-block selection needs at most two ranges and two lines.
#[derive(Default)]
pub(crate) struct FocusLayer {
    decorations: Option<TextDecorationCollection>,
    selection: Option<Range<usize>>,
    painted: Option<(Range<usize>, Dimming)>,
}

impl FocusLayer {
    pub(crate) fn invalidate(&mut self) {
        self.selection = None;
    }

    pub(crate) fn update(
        &mut self,
        editor: &Entity<EditorState>,
        dimming: Option<Dimming>,
        cx: &mut App,
    ) {
        let Some(level) = dimming else {
            self.selection = None;
            if self.painted.take().is_some() {
                if let Some(collection) = &self.decorations {
                    collection.clear(cx);
                }
            }
            return;
        };
        let state = editor.read(cx);
        let selection = state.selected_range();
        let unchanged_level = self.painted.as_ref().is_some_and(|(_, d)| *d == level);
        if unchanged_level && self.selection.as_ref() == Some(&selection) {
            return;
        }
        let text = state.text();
        let range = lit(text, selection.clone());
        // set() notifies even for identical decorations. Repaint on edits,
        // strength changes and boundary crossings only.
        let edited = self.selection.replace(selection).is_none();
        if !edited && self.painted.as_ref() == Some(&(range.clone(), level)) {
            return;
        }
        self.painted = Some((range.clone(), level));
        let style = HighlightStyle {
            fade_out: Some(level.fade()),
            ..Default::default()
        };
        let items = [0..range.start, range.end..text.len()]
            .into_iter()
            .filter(|span| !span.is_empty())
            .map(|span| TextDecoration::new(span, style))
            .collect();
        if let Some(collection) = &self.decorations {
            collection.set(items, cx);
        } else {
            self.decorations = Some(editor.update(cx, |state, cx| {
                state.create_decorations_collection(items, cx)
            }));
        }
    }
}

/// Compare the caret in content coordinates. Scrolling the viewport changes
/// the screen position, but must not issue a competing scroll request.
#[derive(Default)]
pub(crate) struct Typewriter {
    target: Option<(usize, Pixels)>,
}

impl Typewriter {
    pub(crate) fn reset(&mut self) {
        self.target = None;
    }

    fn needs_scroll(&mut self, cursor: usize, target: Pixels, offset: Pixels) -> bool {
        if self.target.is_some_and(|(previous_cursor, previous_y)| {
            previous_cursor == cursor && (previous_y - target).abs() < px(1.)
        }) {
            return false;
        }
        self.target = Some((cursor, target));
        (offset - target).abs() >= px(1.)
    }

    pub(crate) fn follow(
        &mut self,
        editor: &Entity<EditorState>,
        outer: Option<&ScrollHandle>,
        cx: &mut App,
    ) -> bool {
        let state = editor.read(cx);
        let Some((caret, _)) = state.cursor_layout() else {
            return false;
        };
        let (viewport, offset, y) = match outer {
            Some(scroll) => (
                scroll.bounds(),
                scroll.offset(),
                caret.center().y + state.scroll_offset().y - scroll.offset().y,
            ),
            None => (
                state.input_bounds(),
                state.scroll_offset(),
                caret.center().y,
            ),
        };
        if viewport.size.height <= px(0.) || !state.selected_range().is_empty() {
            return false;
        }
        let mut target = (viewport.center().y - y).min(px(0.));
        if let Some(scroll) = outer {
            target = target.max(-scroll.max_offset().y);
        }
        if !self.needs_scroll(state.cursor(), target, offset.y) {
            return false;
        }
        if let Some(scroll) = outer {
            scroll.set_offset(point(offset.x, target));
        } else {
            editor.update(cx, |state, cx| {
                state.set_scroll_offset(point(offset.x, target), cx)
            });
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentence_focus_follows_caret_in_utf8_prose() {
        for (before, current, after) in [
            ("First. ", "Second sentence! ", "Third?"),
            ("# Heading\n\n", "1. Dr. Li paid 3.50. ", "Done."),
            ("- **One.** ", "“Two?!” ", "Three."),
            ("En setning. ", "Blå e\u{301} 🐚. ", "Neste."),
            ("最初。", "次です！", "終わり。"),
            ("a\n\n", "without punctuation", "\n- next"),
        ] {
            let text = Rope::from(format!("{before}{current}{after}").as_str());
            let start = before.len();
            let end = start + current.len();
            for (offset, _) in current.char_indices() {
                let caret = start + offset;
                assert_eq!(
                    lit(&text, caret..caret),
                    start..end,
                    "{current} at {offset}"
                );
            }
        }
    }

    #[test]
    fn sentence_focus_selection_is_half_open_and_spans_blocks() {
        let raw = "Past. First.\n\n- Second. Next.";
        let text = Rope::from(raw);
        let end = raw.find("Next").unwrap();
        assert_eq!(lit(&text, 8..end), 6..end);
        assert_eq!(lit(&text, end..end), end..raw.len());
        assert_eq!(lit(&text, raw.len()..raw.len()), end..raw.len());
        assert_eq!(lit(&text, 13..13), 13..13);
        assert_eq!(lit(&Rope::from(""), 0..0), 0..0);
    }

    #[test]
    fn sentence_focus_preserves_old_settings_and_independent_choices() {
        use crate::settings::Settings;
        let mut settings: Settings =
            serde_json::from_str(r#"{"focus_mode":true,"typewriter_mode":false,"tab_size":2}"#)
                .unwrap();
        assert!(settings.focus_mode);
        assert_eq!(settings.focus_dimming, Dimming::Balanced);
        assert!(!settings.typewriter_mode);
        for level in [Dimming::Gentle, Dimming::Balanced, Dimming::Strong] {
            for focus in [true, false] {
                for typewriter in [true, false] {
                    settings.focus_mode = focus;
                    settings.focus_dimming = level;
                    settings.typewriter_mode = typewriter;
                    let saved = serde_json::to_string(&settings).unwrap();
                    let loaded: Settings = serde_json::from_str(&saved).unwrap();
                    assert_eq!(loaded.focus_mode, focus);
                    assert_eq!(loaded.focus_dimming, level);
                    assert_eq!(loaded.typewriter_mode, typewriter);
                    assert_eq!(loaded.tab_size, 2);
                }
            }
        }
        let future: Settings =
            serde_json::from_str(r#"{"focus_dimming":"custom","tab_size":8}"#).unwrap();
        assert_eq!(future.focus_dimming, Dimming::Balanced);
        assert_eq!(future.tab_size, 8);
    }

    #[test]
    fn typewriter_respects_manual_scroll_and_resumes_on_input() {
        let mut follow = Typewriter::default();
        assert!(follow.needs_scroll(20, px(-120.), px(0.)));
        assert!(!follow.needs_scroll(20, px(-120.), px(-120.)));
        assert!(!follow.needs_scroll(20, px(-120.25), px(-200.)));
        assert!(follow.needs_scroll(21, px(-120.), px(-200.)));
        assert!(follow.needs_scroll(21, px(-142.), px(-120.)));
        assert!(!follow.needs_scroll(21, px(-142.), px(-130.)));
        follow.reset();
        assert!(follow.needs_scroll(21, px(-142.), px(-130.)));
    }

    #[test]
    fn sentence_focus_large_note_only_needs_endpoint_lines() {
        let paragraph = "Early tide. Late sun! No wind.\n\n";
        for count in [1, 50_000] {
            let raw = paragraph.repeat(count);
            let text = Rope::from(raw.as_str());
            let start = raw.len() - paragraph.len() + "Early tide. ".len();
            let end = start + "Late sun! ".len();
            let now = std::time::Instant::now();
            for ix in 0..1_000 {
                let caret = start + ix % 9;
                assert_eq!(lit(&text, caret..caret), start..end);
            }
            eprintln!(
                "1,000 lookups in {} bytes took {:?}",
                raw.len(),
                now.elapsed()
            );
            assert_eq!(lit(&text, 1..end), 0..end);
        }
    }
}
