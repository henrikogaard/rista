//! A note from Windows does what the same note with "\n" does, and both keep
//! their own line breaks.
use super::{ask_to_append, live, open_note, save_outside, start, vault, Open};
use crate::document::Document;
use crate::settings::{Settings, ViewMode};
use gpui_kit::component::input::{Redo, Undo};
use gpui_kit::{AppContext, ClipboardItem, Context, TestAppContext, VisualTestContext, Window};
use std::path::PathBuf;

#[derive(Clone, Copy)]
enum Step {
    Keys(&'static str),
    Type(&'static str),
    Paste(&'static str),
    VimPaste(&'static str),
    Command(
        &'static str,
        fn(&mut Document, &mut Window, &mut Context<Document>),
    ),
}
use Step::{Command, Keys, Paste, Type, VimPaste};

/// The note with "\n" and the same note with "\r\n", in a window each.
struct Twins {
    live: bool,
    open: [(Open, PathBuf, tempfile::TempDir); 2],
}

fn crlf(text: &str) -> String {
    text.replace('\n', "\r\n")
}

fn unix(text: &str) -> String {
    text.replace("\r\n", "\n")
}

impl Twins {
    fn new(view_mode: ViewMode, cx: &mut TestAppContext) -> Self {
        Self::with(
            Settings {
                view_mode,
                ..Default::default()
            },
            cx,
        )
    }

    fn with(settings: Settings, cx: &mut TestAppContext) -> Self {
        start(&settings, cx);
        let open = [(); 2].map(|_| {
            let (folder, root) = vault("Text.\n");
            let open = Open::new(&root, cx);
            // Drawing the sidebar takes most of the time.
            open.update(cx, |ws, _, _| ws.settings.sidebar_collapsed = true);
            (open, root, folder)
        });
        Self {
            live: settings.view_mode == ViewMode::Live,
            open,
        }
    }

    /// Both notes hold `note`, with the caret at the start of `line`.
    fn load(&self, note: &str, line: usize, cx: &mut TestAppContext) {
        self.put(0, note.into(), line, cx);
        self.put(1, crlf(note), line, cx);
    }

    fn put(&self, at: usize, text: String, line: usize, cx: &mut TestAppContext) {
        let open = &self.open[at].0;
        open.update(cx, |_, window, cx| {
            open.doc
                .update(cx, |doc, cx| doc.restore_text(text, window, cx))
        });
        let live = self.live.then(|| live(open, cx));
        open.update(cx, |_, window, cx| match live {
            Some(live) => live.update(cx, |live, cx| live.focus_block_for_line(line, window, cx)),
            None => open
                .doc
                .update(cx, |doc, cx| doc.jump_to_line(line, window, cx)),
        });
    }

    fn step(&self, step: Step, cx: &mut TestAppContext) {
        for (open, ..) in &self.open {
            let window = open.record.window;
            match step {
                Keys(keys) => cx.simulate_keystrokes(window, keys),
                Type(text) => cx.simulate_input(window, text),
                Paste(text) | VimPaste(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
                    let keys = match step {
                        Paste(_) => "secondary-v",
                        _ => "\" + p",
                    };
                    cx.simulate_keystrokes(window, keys);
                }
                Command(_, run) => open.update(cx, |_, window, cx| {
                    open.doc.update(cx, |doc, cx| run(doc, window, cx))
                }),
            }
            cx.run_until_parked();
        }
    }

    fn history(&self, redo: bool, cx: &mut TestAppContext) {
        for (open, ..) in &self.open {
            let window = open.record.window;
            if redo {
                cx.dispatch_action(window, Redo);
            } else {
                cx.dispatch_action(window, Undo);
            }
            // Live passes it on to the note in the next frame.
            for _ in 0..if self.live { 2 } else { 0 } {
                cx.update_window(window, |_, window, cx| window.simulate_next_frame(cx))
                    .unwrap();
                cx.run_until_parked();
            }
        }
    }

    /// The text, what is selected, and the block that is open in Live.
    fn compare(&self, case: &str, cx: &mut TestAppContext) -> String {
        let [one, two] = [0, 1].map(|at| {
            let open = &self.open[at].0;
            let editor = open.doc.read_with(cx, |doc, _| doc.editor.clone());
            let (text, selection) =
                editor.read_with(cx, |editor, _| (editor.value(), editor.selected_range()));
            let selected = [selection.start, selection.end].map(|at| unix(&text[..at]));
            let block = self.live.then(|| {
                let block = live(open, cx).read_with(cx, |live, _| live.block_editor().clone());
                block.read_with(cx, |block, _| (block.value(), block.selected_range()))
            });
            (text.to_string(), selected, block)
        });
        assert!(
            !two.0.replace("\r\n", "").contains(['\r', '\n']),
            "{case}: both kinds of line break in {:?}",
            two.0
        );
        assert_eq!(unix(&two.0), one.0, "{case}: the text");
        assert_eq!(two.1, one.1, "{case}: the selection");
        assert_eq!(two.2, one.2, "{case}: the block");
        one.0
    }

    /// `steps` in both notes, and then back to the first text and forth again.
    fn run(&self, note: &str, line: usize, steps: &[Step], cx: &mut TestAppContext) {
        self.load(note, line, cx);
        let mut case = format!("{note:?}, line {line}");
        self.compare(&case, cx);
        for step in steps {
            let name = match step {
                Keys(text) | Type(text) | Paste(text) | VimPaste(text) | Command(text, _) => *text,
            };
            case = format!("{case}, {name:?}");
            self.step(*step, cx);
            self.compare(&case, cx);
        }
        let mut undone = 0;
        let mut text = self.compare(&case, cx);
        while text != note {
            undone += 1;
            assert!(undone < 12, "{case}: undo does not reach the first text");
            self.history(false, cx);
            text = self.compare(&format!("{case}, undo {undone}"), cx);
        }
        for step in 0..undone {
            self.history(true, cx);
            self.compare(&format!("{case}, redo {step}"), cx);
        }
    }

    /// What the editors hold is what the files get.
    fn save(&self, cx: &mut TestAppContext) {
        for (open, root, _) in &self.open {
            open.update(cx, |_, _, cx| {
                open.doc.update(cx, |doc, cx| doc.save(cx)).unwrap()
            });
            let bytes = std::fs::read(root.join("Note.md")).unwrap();
            assert_eq!(bytes, open.text(cx).as_bytes());
        }
    }
}

/// A block, and the line in it where the caret starts.
const BLOCKS: [(&str, usize); 13] = [
    ("# Heading here", 0),
    ("Some words\non two lines.", 0),
    ("- one item\n- two item", 0),
    ("- one item\n- two item", 1),
    ("- [x] a task\n- [ ] more", 0),
    ("  8. first\n  9. next", 0),
    ("> quote one\n> quote two", 0),
    ("> [!note] Title\n> callout text", 0),
    ("```rust\nfn main() {}\n    let a;\n```", 0),
    ("| a | b |\n| --- | --- |\n| 1 | 2 |", 0),
    ("$$\nx\n$$", 0),
    ("Words.", 2),
    ("\n\nWords.", 2),
];

#[gpui_kit::test]
fn writing_in_live_keeps_the_line_breaks_of_a_note_from_windows(cx: &mut TestAppContext) {
    let twins = Twins::new(ViewMode::Live, cx);
    for (block, line) in BLOCKS {
        for (after, steps) in [
            (
                "\n\nAfter.",
                &[Keys("end enter"), Type("New"), Keys("enter enter")][..],
            ),
            ("", &[Keys("end enter"), Keys("enter"), Type("New")]),
            (
                "\n",
                &[
                    Keys("right right right enter"),
                    Keys("backspace"),
                    Type("x"),
                ],
            ),
            (
                "\n\nAfter.",
                &[Keys("backspace"), Keys("backspace"), Type("x")],
            ),
            (
                "\n\nAfter.",
                &[Paste("p1\r\np2\n\np3"), Type("x"), Keys("enter")],
            ),
            (
                "\n\nAfter.",
                &[
                    Keys("up up"),
                    Type("x"),
                    Keys("shift-down shift-down"),
                    Type("y"),
                ],
            ),
        ] {
            twins.run(&format!("Before.\n\n{block}{after}"), line + 3, steps, cx);
        }
    }
    for command in [
        Command("bold", |doc, w, cx| doc.toggle_wrap("**", w, cx)),
        Command("callout", |doc, w, cx| doc.toggle_callout("tip", w, cx)),
        Command("rule", |doc, w, cx| doc.insert_hr(w, cx)),
    ] {
        let select = Keys("shift-down shift-down shift-down");
        twins.run(
            "One.\n\nTwo.\nThree.\n\nFour.",
            1,
            &[select, command, Type("x")],
            cx,
        );
    }
    // A line for a rule, and the menu that opens with "/".
    let empty = Keys("end enter");
    twins.run("One.\n\nTwo.", 1, &[empty, Type("--- "), Type("x")], cx);
    twins.run(
        "One.\n\nTwo.",
        1,
        &[empty, Type("/table"), Keys("enter")],
        cx,
    );
    twins.save(cx);
}

#[gpui_kit::test]
fn writing_in_source_keeps_the_line_breaks_of_a_note_from_windows(cx: &mut TestAppContext) {
    let twins = Twins::new(ViewMode::Source, cx);
    for (block, line) in BLOCKS {
        for (after, steps) in [
            (
                "\n\nAfter.",
                &[Keys("end enter"), Type("New"), Keys("enter enter")][..],
            ),
            ("", &[Keys("end enter"), Type("New")]),
            ("\n", &[Keys("right right right enter"), Keys("backspace")]),
            (
                "\n\nAfter.",
                &[Paste("p1\r\np2\n\np3"), Type("x"), Keys("enter tab")],
            ),
            (
                "\n\nAfter.",
                &[Keys("shift-down enter"), Keys("backspace backspace")],
            ),
        ] {
            twins.run(&format!("Before.\n\n{block}{after}"), line + 3, steps, cx);
        }
    }
    // What the editor does with brackets and indentation.
    for note in ["f()\n", "[]\n", "  f {}\n", "  indented\n", "\n    \n"] {
        twins.run(note, 1, &[Keys("end enter"), Type("x")], cx);
        twins.run(note, 1, &[Keys("end left enter"), Type("x")], cx);
    }
    twins.run("One {\n\n", 1, &[Keys("end enter"), Type("x")], cx);
    let long = format!("  {}\n", "word ".repeat(80));
    twins.run(&long, 1, &[Keys("end enter"), Type("x")], cx);
    twins.run(&long, 1, &[Keys("end end end enter"), Type("x")], cx);
    twins.run("One.\n\n", 2, &[Type("/table"), Keys("enter")], cx);
    twins.save(cx);
}

/// Several insertion points get the note's line breaks too, each with its own
/// indentation, and lines that are pasted go to one insertion point each.
#[gpui_kit::test]
fn writing_at_several_places_keeps_the_line_breaks_of_a_note_from_windows(cx: &mut TestAppContext) {
    let below = if cfg!(target_os = "macos") {
        "cmd-alt-down cmd-alt-down"
    } else if cfg!(windows) {
        "ctrl-alt-down ctrl-alt-down"
    } else {
        "shift-alt-down shift-alt-down"
    };
    let add = Keys(below);
    let words = Keys("shift-right shift-right shift-right");
    let cut = Keys("secondary-x");
    let back = Keys("secondary-v");
    let mark = Type("!");
    let written_at = |places: usize, twins: &Twins, cx: &mut TestAppContext| {
        for (open, ..) in &twins.open {
            assert_eq!(open.text(cx).matches('!').count(), places);
        }
    };

    let twins = Twins::new(ViewMode::Source, cx);
    for (note, first) in [
        ("a1\n  b\n    c\n", "right right"),
        ("f()\ngh\nij\n", "right right"),
        // The lines below are shorter, and one is empty.
        ("a long line\nab\n\n", "end"),
    ] {
        twins.run(note, 1, &[Keys(first), add, Keys("enter"), mark], cx);
        written_at(3, &twins, cx);
    }
    let words_note = "one\ntwo\nsix\n";
    for steps in [
        &[add, words, cut, back, mark][..],
        &[add, Paste("1\r\n2\r\n3"), mark, Keys("enter")],
        &[add, Paste("1\r\n2"), mark, Keys("enter")],
        &[add, words, Paste("1\r\n2\r\n3\r\n4"), mark],
    ] {
        twins.run(words_note, 1, steps, cx);
        written_at(3, &twins, cx);
    }
    twins.save(cx);

    let twins = Twins::new(ViewMode::Live, cx);
    for steps in [
        &[add, Paste("1\r\n2\r\n3"), mark][..],
        &[add, Paste("1\r\n2"), mark],
        &[add, words, cut, back, mark],
    ] {
        twins.run(&format!("{words_note}\nEnd.\n"), 1, steps, cx);
        written_at(3, &twins, cx);
    }
    twins.save(cx);
}

#[gpui_kit::test]
fn commands_keep_the_line_breaks_of_a_note_from_windows(cx: &mut TestAppContext) {
    let twins = Twins::new(ViewMode::Source, cx);
    let text = "# One\n\nWords here.\nMore words.\n\n- item\n- other\n\n## Two\n\nLast.";
    let table = "Text.\n\n| a | b |\n|---|---|\n| 1 | 22 |\n| 3 | 4 |";
    let quote = "Text.\n\n> [!note]\n> One.\n> Two.\n\nAfter.";
    let fence = "Text.\n\n```\none\ntwo\n```\n\nAfter.";
    let properties = "---\ntags: a\nb: 1\n---\nText.\n\nMore.";
    let base = "views:\n  - type: table\n    name: One\n    order:\n      - file.name\n  - type: table\n    name: Two\n";
    for (note, line, command) in [
        (text, 3, Command("rule", |doc, w, cx| doc.insert_hr(w, cx))),
        (
            text,
            3,
            Command("table", |doc, w, cx| doc.insert_table(w, cx)),
        ),
        (
            text,
            3,
            Command("footnote", |doc, w, cx| doc.insert_footnote(w, cx)),
        ),
        (
            text,
            3,
            Command("callout", |doc, w, cx| doc.toggle_callout("tip", w, cx)),
        ),
        (
            quote,
            4,
            Command("no callout", |doc, w, cx| doc.toggle_callout("tip", w, cx)),
        ),
        (
            text,
            3,
            Command("code", |doc, w, cx| doc.toggle_fence(w, cx)),
        ),
        (
            fence,
            4,
            Command("no code", |doc, w, cx| doc.toggle_fence(w, cx)),
        ),
        (
            text,
            3,
            Command("quote", |doc, w, cx| doc.toggle_line_prefix("> ", w, cx)),
        ),
        (
            text,
            3,
            Command("list", |doc, w, cx| doc.toggle_list("- ", w, cx)),
        ),
        (
            text,
            3,
            Command("numbers", |doc, w, cx| doc.toggle_list("1. ", w, cx)),
        ),
        (
            text,
            3,
            Command("heading", |doc, w, cx| doc.toggle_heading(2, w, cx)),
        ),
        (
            text,
            3,
            Command("comment", |doc, w, cx| doc.toggle_comment(w, cx)),
        ),
        (
            text,
            3,
            Command("bold", |doc, w, cx| doc.toggle_wrap("**", w, cx)),
        ),
        (
            text,
            6,
            Command("down", |doc, w, cx| doc.move_block(true, w, cx)),
        ),
        (
            text,
            10,
            Command("last up", |doc, w, cx| doc.move_block(false, w, cx)),
        ),
        (
            text,
            3,
            Command("twice", |doc, w, cx| doc.duplicate_block(w, cx)),
        ),
        (
            text,
            11,
            Command("last twice", |doc, w, cx| doc.duplicate_block(w, cx)),
        ),
        (
            text,
            3,
            Command("delete", |doc, w, cx| doc.delete_lines(w, cx)),
        ),
        (
            text,
            11,
            Command("delete last", |doc, w, cx| doc.delete_lines(w, cx)),
        ),
        (
            text,
            6,
            Command("indent", |doc, w, cx| {
                doc.indent_selection(false, w, cx);
            }),
        ),
        (
            text,
            3,
            Command("append", |doc, w, cx| doc.append_line("- new", w, cx)),
        ),
        (
            text,
            3,
            Command("insert", |doc, w, cx| doc.insert_at_caret("a\nb", w, cx)),
        ),
        (
            text,
            11,
            Command("section", |doc, w, cx| {
                doc.move_heading_section_in_editor(9, false, w, cx);
            }),
        ),
        (
            text,
            3,
            Command("template", |doc, w, cx| {
                // The template is from Windows, also for the note with "\n".
                doc.insert_template("---\r\nb: 1\r\n---\r\nx\r\ny\r\n", Some(17), w, cx);
            }),
        ),
        (
            properties,
            5,
            Command("template", |doc, w, cx| {
                doc.insert_template("---\nc: 1\n---\nx\ny\n", Some(15), w, cx);
            }),
        ),
        (
            properties,
            5,
            Command("properties", |doc, w, cx| {
                doc.set_properties(Some("a: 1\nb: 2".into()), w, cx)
            }),
        ),
        (
            text,
            3,
            Command("properties", |doc, w, cx| {
                doc.set_properties(Some("a: 1".into()), w, cx)
            }),
        ),
        (
            table,
            5,
            Command("format", |doc, w, cx| {
                assert!(doc.format_table(w, cx));
            }),
        ),
        (
            table,
            5,
            Command("row", |doc, w, cx| doc.add_table_row(5, 2, w, cx)),
        ),
        (
            table,
            5,
            Command("column", |doc, w, cx| doc.add_table_col(3, 6, w, cx)),
        ),
        (
            base,
            1,
            Command("view", |doc, w, cx| {
                assert!(doc.add_base_view("Three", "cards", w, cx));
            }),
        ),
        (
            base,
            1,
            Command("base column", |doc, w, cx| {
                assert!(doc.add_base_column(0, "status", w, cx));
            }),
        ),
    ] {
        twins.run(note, line, &[command], cx);
        // The same on two lines.
        twins.run(note, line, &[Keys("shift-down"), command], cx);
    }
    twins.run(
        table,
        5,
        &[Keys("end enter"), Keys("tab tab tab"), Keys("shift-tab")],
        cx,
    );
    twins.save(cx);

    // A new name every time, so the two differ in more than their breaks.
    twins.load("Text.\n\n> Quote.\n\nLast.\n", 3, cx);
    let open = &twins.open[1].0;
    let name = open.update(cx, |_, window, cx| {
        open.doc
            .update(cx, |doc, cx| doc.ensure_block_id(window, cx))
            .unwrap()
    });
    let named = format!("Text.\n\n> Quote.\n\n^{name}\n\nLast.\n");
    assert_eq!(open.text(cx), crlf(&named));
}

#[gpui_kit::test]
fn vim_keeps_the_line_breaks_of_a_note_from_windows(cx: &mut TestAppContext) {
    let settings = Settings {
        view_mode: ViewMode::Source,
        vim_mode: true,
        ..Default::default()
    };
    let twins = Twins::with(settings, cx);
    let note = "One.\nTwo two.\n\n  Three.\nFour.";
    for line in [1, 2, 3, 5] {
        for steps in [
            &[Keys("o"), Type("New"), Keys("escape")][..],
            &[Keys("shift-o"), Type("New"), Keys("escape")],
            &[Keys("y y"), Keys("p"), Keys("shift-p")],
            &[Keys("d d"), Keys("p"), Keys("j")],
            &[Keys("d d"), Keys("."), Keys("k")],
            &[VimPaste("p1\r\np2\r\n"), Keys("j"), Keys("shift-p")],
            &[Keys("shift-v j"), Keys("y"), Keys("p")],
            &[
                Keys("shift-j"),
                Keys("shift-a"),
                Keys("enter"),
                Keys("escape"),
            ],
            &[Keys("$"), Keys("x"), Keys("w"), Keys("d w")],
        ] {
            twins.run(note, line, steps, cx);
        }
    }
    twins.save(cx);
}

/// A note with "\n" gets "\n", and one with both kinds is changed only where
/// the writer writes.
#[gpui_kit::test]
fn other_notes_get_the_line_breaks_they_got_before(cx: &mut TestAppContext) {
    for view in [ViewMode::Source, ViewMode::Live] {
        let twins = Twins::new(view, cx);
        let open = &twins.open[0].0;
        let window = open.record.window;
        for (note, line, now) in [
            ("One.\nTwo.\n\nLast.", 4, "One.\nTwo.\n\nLast.{}New"),
            ("One.\r\nTwo.\n\nLast.", 4, "One.\r\nTwo.\n\nLast.{}New"),
            ("One.\nTwo.\r\n\r\nLast.", 4, "One.\nTwo.\r\n\r\nLast.{}New"),
            ("Alone.", 1, "Alone.{}New"),
        ] {
            twins.load("", 1, cx);
            twins.put(0, note.into(), line, cx);
            cx.simulate_keystrokes(window, "end enter");
            cx.simulate_input(window, "New");
            let between = if twins.live { "\n\n" } else { "\n" };
            assert_eq!(open.text(cx), now.replace("{}", between), "{view:?}");
        }
    }
}

/// Text from Windows gets the line breaks of a note that has one kind, and
/// goes as it is into any other.
#[gpui_kit::test]
fn pasted_text_gets_the_line_breaks_of_the_note(cx: &mut TestAppContext) {
    for (view_mode, vim_mode) in [
        (ViewMode::Source, false),
        (ViewMode::Split, false),
        (ViewMode::Live, false),
        (ViewMode::Source, true),
    ] {
        let settings = Settings {
            view_mode,
            vim_mode,
            ..Default::default()
        };
        let twins = Twins::with(settings, cx);
        let paste = if vim_mode { VimPaste } else { Paste };
        for (note, own) in [
            ("One.\nTwo.\n\nLast.", "\n"),
            ("One.\r\nTwo.\r\n\r\nLast.", "\r\n"),
            ("One.\r\nTwo.\n\nLast.", "\r\n"),
            ("One.\nTwo.\r\n\r\nLast.", "\r\n"),
            ("Last.", "\r\n"),
        ] {
            twins.put(0, note.into(), note.lines().count(), cx);
            twins.step(Keys(if vim_mode { "$" } else { "end" }), cx);
            twins.step(paste("p1\r\np2"), cx);
            let written = twins.open[0].0.text(cx);
            let pasted = format!("{note}p1{own}p2");
            assert_eq!(written, pasted, "{view_mode:?}, Vim: {vim_mode}");
        }
    }
}

#[gpui_kit::test]
fn text_from_a_link_gets_the_line_breaks_of_the_note(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Open.\n");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    for (name, note, own) in [
        ("Note.md", "Open.\n", "\n"),
        ("Unix.md", "One.\n", "\n"),
        ("Windows.md", "One.\r\n", "\r\n"),
        ("Both.md", "One.\r\nTwo.\n", "\r\n"),
    ] {
        let path = root.join(name);
        if name != "Note.md" {
            std::fs::write(&path, note).unwrap();
        }
        ask_to_append(&open, &path, "p1\r\np2", cx);
        let mut drawn = VisualTestContext::from_window(open.record.window, cx);
        let confirm = drawn.debug_bounds("confirm-cli-write").unwrap();
        drawn.simulate_click(confirm.center(), Default::default());
        drawn.run_until_parked();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!("{note}p1{own}p2"),
            "{name}"
        );
    }
}

/// Places come from the note to Live and go back to it.
#[gpui_kit::test]
fn live_finds_the_same_places_in_a_note_from_windows(cx: &mut TestAppContext) {
    let settings = Settings {
        view_mode: ViewMode::Live,
        prose: crate::prose::Options {
            quotes: true,
            dashes: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let twins = Twins::with(settings, cx);
    let note = "# One\n\nTwo.\n\n> Three.\n> Four words here.\n\nFive.";

    // To a heading and back, before there is a caret in Live.
    for (at, (open, ..)) in twins.open.iter().enumerate() {
        let text = if at == 0 { note.into() } else { crlf(note) };
        let live = live(open, cx);
        open.update(cx, |_, window, cx| {
            open.doc
                .update(cx, |doc, cx| doc.restore_text(text, window, cx))
        });
        open.update(cx, |_, window, cx| {
            let editor = open.doc.read(cx).editor.clone();
            editor.update(cx, |editor, cx| {
                let words = editor.value().find("words").unwrap();
                editor.set_selected_range(words..words + 5, cx)
            });
            live.update(cx, |live, cx| {
                let place = live.reading_position(cx);
                live.focus_block_for_line(1, window, cx);
                live.return_to_position(1, place, window, cx);
            });
            let editor = editor.read(cx);
            assert_eq!(&editor.value()[editor.selected_range()], "words");
        });
    }
    twins.run(note, 5, &[Keys("end"), Type(" \"a\" and b--c")], cx);
    assert!(twins.open[1].0.text(cx).contains('\u{2014}'));

    // Find, which reads the note itself.
    twins.load(note, 1, cx);
    for (open, ..) in &twins.open {
        let at = open.text(cx).find("words").unwrap();
        let live = live(open, cx);
        open.update(cx, |_, _, cx| {
            live.update(cx, |live, cx| {
                let focus = cx.focus_handle();
                live.request_find(Some(at..at + 5), focus, cx)
            })
        });
        let found = live.read_with(cx, |live, cx| live.find_selection(cx));
        assert_eq!(found, "words");
    }
    twins.compare("find", cx);

    // To another heading and back, and to Source and back.
    twins.load(note, 8, cx);
    twins.step(Keys("right right"), cx);
    for (open, ..) in &twins.open {
        let live = live(open, cx);
        open.update(cx, |_, window, cx| {
            live.update(cx, |live, cx| {
                let place = live.reading_position(cx);
                live.focus_block_for_line(1, window, cx);
                live.return_to_position(1, place, window, cx);
            })
        });
    }
    twins.compare("back", cx);
    for view in [ViewMode::Source, ViewMode::Live] {
        for (open, ..) in &twins.open {
            open.update(cx, |ws, window, cx| ws.set_view_mode(view, window, cx));
        }
        twins.step(Keys("right"), cx);
        twins.step(Type("x"), cx);
        twins.compare("the other view", cx);
    }
    let text = twins.open[0].0.text(cx);
    assert!(text.ends_with("\n\nFivxex."), "{text:?}");
}

#[gpui_kit::test]
fn live_follows_the_line_breaks_another_program_writes(cx: &mut TestAppContext) {
    let twins = Twins::new(ViewMode::Live, cx);
    let note = "One.\n\nTwo.\nThree.\n\nFour.";
    for (from, now) in [(note.to_owned(), crlf(note)), (crlf(note), note.to_owned())] {
        let (open, root, _) = &twins.open[0];
        twins.load("", 1, cx);
        open.update(cx, |_, window, cx| {
            open.doc
                .update(cx, |doc, cx| doc.restore_text(from, window, cx))
        });
        let live = live(open, cx);
        open.update(cx, |_, window, cx| {
            live.update(cx, |live, cx| live.focus_block_for_line(3, window, cx));
            open.doc.update(cx, |doc, cx| doc.save(cx)).unwrap()
        });
        save_outside(open, root, &now, cx);
        open.update(cx, |_, window, cx| {
            live.update(cx, |live, cx| live.focus_block_for_line(3, window, cx))
        });
        cx.simulate_keystrokes(open.record.window, "end enter");
        cx.simulate_input(open.record.window, "New");
        let own = if now.contains('\r') { "\r\n" } else { "\n" };
        assert_eq!(
            open.text(cx),
            now.replace("Two.", &format!("Two.{own}{own}New"))
        );
    }
}

/// The caret is still where it was when the next thing is put there.
#[gpui_kit::test]
fn new_line_breaks_from_another_program_do_not_move_the_caret(cx: &mut TestAppContext) {
    let note: String = (1..40).map(|n| format!("Paragraph {n}.\n\n")).collect();
    for view in [ViewMode::Source, ViewMode::Live] {
        let twins = Twins::new(view, cx);
        let (open, root, _) = &twins.open[0];
        // The other program can also leave both kinds, or make them one.
        let added = format!("{}- Added.\n", crlf(&note));
        for (from, to) in [
            (note.clone(), crlf(&note)),
            (crlf(&note), note.clone()),
            (crlf(&note), added.clone()),
            (added.clone(), crlf(&unix(&added))),
            (added.clone(), unix(&added)),
        ] {
            twins.load("", 1, cx);
            open.update(cx, |_, window, cx| {
                open.doc.update(cx, |doc, cx| {
                    doc.restore_text(from, window, cx);
                    doc.save(cx).unwrap();
                    doc.jump_to_line(41, window, cx);
                })
            });
            if twins.live {
                let live = live(open, cx);
                open.update(cx, |_, window, cx| {
                    live.update(cx, |live, cx| live.focus_block_for_line(41, window, cx))
                });
            }
            cx.simulate_keystrokes(open.record.window, "end");
            let selected = |cx: &mut TestAppContext| {
                let editor = open.doc.read_with(cx, |doc, _| doc.editor.clone());
                editor.read_with(cx, |editor, _| {
                    let range = editor.selected_range();
                    (unix(&editor.value()[..range.start]), range.len())
                })
            };
            let before = selected(cx);
            save_outside(open, root, &to, cx);
            assert_eq!(selected(cx), before, "{view:?}");
            open.update(cx, |ws, window, cx| ws.insert_at_caret(" New", window, cx));
            assert_eq!(
                open.text(cx),
                to.replace("Paragraph 21.", "Paragraph 21. New"),
                "{view:?}"
            );
        }
    }
}

#[gpui_kit::test]
fn a_note_from_windows_keeps_its_line_breaks_when_a_part_becomes_a_note(cx: &mut TestAppContext) {
    let note = "One.\r\n\r\nTwo [x][ref].\r\n\r\nThree.\r\n\r\n[ref]: https://example.invalid\r\n";
    let (_folder, root) = vault(note);
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    let range = note.find("Two").unwrap()..note.find("Three").unwrap();
    let done = open.update(cx, |ws, window, cx| {
        let name = ws.rename_input.clone();
        name.update(cx, |name, cx| name.set_value("New", window, cx));
        let body = note[range.clone()].to_owned();
        ws.commit_extract(open.doc.clone(), note.into(), range, body, window, cx)
    });
    assert!(done);
    let left = std::fs::read_to_string(root.join("Note.md")).unwrap();
    assert!(left.contains("[[New]]"), "{left:?}");
    assert_eq!(crlf(&unix(&left)), left);
    assert_eq!(
        std::fs::read_to_string(root.join("New.md")).unwrap(),
        "Two [x][ref].\r\n\r\n[ref]: https://example.invalid\r\n"
    );
}

/// The first line breaks of a note decide what the next ones are.
#[gpui_kit::test]
fn an_empty_note_takes_the_line_breaks_that_are_pasted(cx: &mut TestAppContext) {
    for view in [ViewMode::Source, ViewMode::Live] {
        let twins = Twins::new(view, cx);
        let open = &twins.open[1].0;
        twins.load("", 1, cx);
        if twins.live {
            let live = live(open, cx);
            open.update(cx, |_, window, cx| {
                live.update(cx, |live, cx| live.focus_active_or_first(window, cx))
            });
        }
        twins.step(Paste("p1\r\np2\r\n\r\np3"), cx);
        cx.simulate_input(open.record.window, "x");
        cx.simulate_keystrokes(open.record.window, "enter");
        cx.simulate_input(open.record.window, "y");
        let own = if twins.live { "\r\n\r\n" } else { "\r\n" };
        assert_eq!(open.text(cx), format!("p1\r\np2\r\n\r\np3x{own}y"));

        // A note without line breaks is as a new one, whatever it had before.
        twins.load("One.\n\nTwo.", 3, cx);
        let (join, joined, own) = if twins.live {
            ("backspace", "One. Two.", "\n\n")
        } else {
            ("backspace backspace", "One.Two.", "\n")
        };
        cx.simulate_keystrokes(open.record.window, join);
        assert_eq!(open.text(cx), joined);
        cx.simulate_keystrokes(open.record.window, "end enter");
        cx.simulate_input(open.record.window, "x");
        cx.simulate_keystrokes(open.record.window, "enter");
        cx.simulate_input(open.record.window, "y");
        assert_eq!(open.text(cx), format!("{joined}{own}x{own}y"));
    }
}

#[gpui_kit::test]
fn lines_added_to_a_note_that_is_not_open_are_like_the_others(cx: &mut TestAppContext) {
    let text = "> Quote.\n\nLast.";
    let name = crate::document::block_candidates(text)[0].hash_id.clone();
    let (_folder, root) = vault(&crlf(&format!("{text}\n[[Other#^{name}]] [[#^{name}]]\n")));
    std::fs::write(root.join("Other.md"), crlf(text)).unwrap();
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    open.update(cx, |ws, window, cx| {
        ws.add_linked_block_ids(&open.doc, window, cx);
        ws.append_daily(&root.join("Other.md"), "new", window, cx);
    });
    let named = crlf(&format!("> Quote.\n\n^{name}\n\nLast."));
    assert!(open.text(cx).starts_with(&named));
    assert_eq!(
        std::fs::read_to_string(root.join("Other.md")).unwrap(),
        format!("{named}\r\n- new\r\n")
    );
}

/// The search field of a .base file is inside its editor.
#[gpui_kit::test]
fn enter_and_paste_in_the_search_field_leave_the_text_alone(cx: &mut TestAppContext) {
    let text = crlf("views:\n  - type: table\n    name: One\n  - type: cards\n    name: Two\n");
    let (_folder, root) = vault("Text.\n");
    std::fs::write(root.join("Plan.base"), &text).unwrap();
    let settings = Settings {
        view_mode: ViewMode::Source,
        ..Default::default()
    };
    start(&settings, cx);
    let record = open_note(&root, "Plan.base", cx);
    let workspace = record.workspace.upgrade().unwrap();
    let doc = workspace.read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
    let window = record.window;
    let open = Open {
        record,
        workspace,
        doc,
    };
    open.update(cx, |_, window, cx| {
        open.doc
            .update(cx, |doc, cx| doc.jump_to_line(1, window, cx))
    });
    cx.simulate_keystrokes(window, "secondary-f");
    cx.simulate_input(window, "name");
    let search = |cx: &mut TestAppContext| {
        open.doc.read_with(cx, |doc, cx| {
            let search = doc.editor.read(cx).search_session();
            (search.query.clone(), search.matcher.label())
        })
    };
    assert_eq!(search(cx), ("name".into(), "1/2".into()));
    cx.simulate_keystrokes(window, "enter");
    assert_eq!(open.text(cx), text);
    assert_eq!(search(cx), ("name".into(), "2/2".into()));
    cx.write_to_clipboard(ClipboardItem::new_string("One\nTwo".into()));
    cx.simulate_keystrokes(window, "secondary-v");
    assert_eq!(open.text(cx), text);
    assert_ne!(search(cx).0, "name");
}
