//! Line endings of a note, and of the text that goes into it.
//!
//! Commands, Vim and Live count one byte for a line break and write "\n". In
//! a note where every break is "\r\n" that leaves both kinds in the file. They
//! work on such a note as if it had "\n", and here is what turns the text and
//! the places they read and write into the note's own. A note with "\n" is read
//! as it is, and text from Windows gets "\n" on its way in. A note with both
//! kinds, or without a line break, takes text as it comes.
use gpui_kit::component::input::EditorState;
use gpui_kit::{Context, SharedString, Window};
use std::borrow::Cow;
use std::ops::Range;

const CRLF: &str = "\r\n";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineEnds {
    crlf: bool,
    /// Every break is "\n". Neither of them is a note with both kinds, or
    /// without a line break.
    lf: bool,
}

impl LineEnds {
    /// Reads any note as if it had "\n", also one with both kinds, to compare
    /// it with another version. [`place_with_any`] is the way back from there.
    pub(crate) const ANY: Self = Self {
        crlf: true,
        lf: false,
    };

    pub(crate) fn of(note: &str) -> Self {
        let mut breaks = note.match_indices('\n').peekable();
        if breaks.peek().is_none() {
            return Self::default();
        }
        Self {
            crlf: breaks.all(|(at, _)| {
                let line = &note[..at];
                line.ends_with('\r') && !line.ends_with("\r\r")
            }),
            lf: !note.contains(CRLF),
        }
    }

    /// The one line break of the note, for Enter and paste to write.
    pub(crate) fn own(self) -> Option<&'static str> {
        match (self.crlf, self.lf) {
            (true, _) => Some(CRLF),
            (_, true) => Some("\n"),
            _ => None,
        }
    }

    /// How to read text on its way into the note, which has line breaks of
    /// its own. [`Self::write`] counts it the same way.
    pub(crate) fn of_other(self) -> Self {
        if self.lf {
            Self::ANY
        } else {
            self
        }
    }

    /// The note as the code that changes it reads it.
    pub(crate) fn read(self, note: &str) -> Cow<'_, str> {
        if self.crlf {
            note.replace(CRLF, "\n").into()
        } else {
            note.into()
        }
    }

    /// `text` as it goes into the note.
    pub(crate) fn write(self, text: &str) -> Cow<'_, str> {
        if self.crlf && text.contains('\n') {
            text.replace(CRLF, "\n").replace('\n', CRLF).into()
        } else if self.lf && text.contains(CRLF) {
            text.replace(CRLF, "\n").into()
        } else {
            text.into()
        }
    }

    /// The place in the text from `read` that is `place` in the note.
    pub(crate) fn place_read(self, note: &str, place: usize) -> usize {
        if !self.crlf {
            return place;
        }
        let place = place.min(note.len());
        let before = &note.as_bytes()[..place];
        let breaks = before.windows(2).filter(|two| two == b"\r\n").count();
        // Inside a break is before it.
        let inside = before.ends_with(b"\r") && note.as_bytes().get(place) == Some(&b'\n');
        place - breaks - usize::from(inside)
    }

    /// The place in the note that is `place` in `text`, which is from `read`.
    pub(crate) fn place_in_note(self, text: &str, place: usize) -> usize {
        if !self.crlf {
            return place;
        }
        let before = &text.as_bytes()[..place.min(text.len())];
        place + before.iter().filter(|byte| **byte == b'\n').count()
    }

    pub(crate) fn range_read(self, note: &str, range: &Range<usize>) -> Range<usize> {
        self.place_read(note, range.start)..self.place_read(note, range.end)
    }

    pub(crate) fn range_in_note(self, text: &str, range: &Range<usize>) -> Range<usize> {
        self.place_in_note(text, range.start)..self.place_in_note(text, range.end)
    }
}

/// The place in `note` that is `place` in the text [`LineEnds::ANY`] reads.
pub(crate) fn place_with_any(note: &str, place: usize) -> usize {
    let breaks = note.match_indices(CRLF);
    breaks.fold(place, |place, (at, _)| place + usize::from(at < place))
}

/// A note's editor for a command that reads or writes line breaks. It is used
/// like the editor itself.
pub(crate) struct LineEditor<'a> {
    editor: &'a mut EditorState,
    pub(crate) ends: LineEnds,
}

impl<'a> LineEditor<'a> {
    pub(crate) fn new(editor: &'a mut EditorState, ends: LineEnds) -> Self {
        Self { editor, ends }
    }

    /// The note, where a place in it has to be looked up.
    fn note(&self) -> SharedString {
        if self.ends.crlf {
            self.editor.value()
        } else {
            SharedString::default()
        }
    }

    pub(crate) fn value(&self) -> SharedString {
        let note = self.editor.value();
        if self.ends.crlf {
            self.ends.read(&note).into_owned().into()
        } else {
            note
        }
    }

    pub(crate) fn cursor(&self) -> usize {
        self.ends.place_read(&self.note(), self.editor.cursor())
    }

    pub(crate) fn selected_range(&self) -> Range<usize> {
        self.ends
            .range_read(&self.note(), &self.editor.selected_range())
    }

    pub(crate) fn set_selected_range(
        &mut self,
        range: Range<usize>,
        cx: &mut Context<EditorState>,
    ) {
        let text = self.ends.read(&self.note()).into_owned();
        let range = self.ends.range_in_note(&text, &range);
        self.editor.set_selected_range(range, cx);
    }

    pub(crate) fn replace(
        &mut self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        let text = self.ends.write(&text.into()).into_owned();
        self.editor.replace(text, window, cx);
    }

    pub(crate) fn insert(
        &mut self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        let text = self.ends.write(&text.into()).into_owned();
        self.editor.insert(text, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::LineEnds;

    #[test]
    fn only_a_note_where_every_break_is_crlf_counts_as_one() {
        for crlf in ["a\r\nb", "\r\n", "\r\n\r\n", "a\rb\r\n"] {
            assert_eq!(LineEnds::of(crlf).own(), Some("\r\n"), "{crlf:?}");
        }
        let mixed = ["", "a", "a\r\nb\nc", "a\nb\r\n", "a\r", "a\r\r\nb"];
        let unix = ["a\nb", "\n", "a\rb\n"];
        for other in mixed.into_iter().chain(unix) {
            let ends = LineEnds::of(other);
            assert_eq!(ends.read(other), other);
            // Text from Windows gets the breaks of a note that has one kind.
            let (own, written) = if unix.contains(&other) {
                (Some("\n"), "x\ny\nz")
            } else {
                (None, "x\r\ny\nz")
            };
            assert_eq!(ends.own(), own, "{other:?}");
            assert_eq!(ends.write("x\r\ny\nz"), written, "{other:?}");
            assert_eq!(ends.of_other().read("x\r\ny\nz"), written, "{other:?}");
            assert_eq!(ends.place_in_note(other, 1), 1);
            assert_eq!(ends.place_read(other, 1), 1);
        }
    }

    #[test]
    fn every_place_in_a_note_with_both_kinds_comes_back() {
        for note in ["\r\næ\n\r\nb\rc\n", "a\nb\r\n", "a\r\r\nb\n", "a\nb", ""] {
            let read = LineEnds::ANY.read(note);
            assert_eq!(read, note.replace("\r\n", "\n"));
            for place in (0..=read.len()).filter(|at| read.is_char_boundary(*at)) {
                let at = super::place_with_any(note, place);
                assert_eq!(LineEnds::ANY.read(&note[..at]), read[..place], "{place}");
                assert_eq!(LineEnds::ANY.place_read(note, at), place);
            }
        }
    }

    #[test]
    fn every_place_in_a_crlf_note_comes_back() {
        let note = "\r\næ\r\n\r\nb\rc\r\n";
        let ends = LineEnds::of(note);
        let read = ends.read(note);
        assert_eq!(read, "\næ\n\nb\rc\n");
        assert_eq!(ends.write(&read), note);
        assert_eq!(ends.write(note), note);
        for place in (0..=read.len()).filter(|at| read.is_char_boundary(*at)) {
            let at = ends.place_in_note(&read, place);
            assert_eq!(ends.read(&note[..at]), read[..place], "{place}");
            assert_eq!(ends.place_read(note, at), place);
        }
        // Between the two bytes of a break is before it.
        assert_eq!(ends.place_read(note, 1), 0);
        assert_eq!(ends.place_read(note, note.len() + 9), read.len());
    }
}
