//! What a person types is what the note gets.
use super::{draw, frames, in_view, live, start, undo, vault, Board, Open, Workspace};
use crate::completion_menu::{key, Key};
use crate::settings::{Settings, ViewMode};
use gpui_kit::component::input::{EditorState, Redo};
use gpui_kit::{
    px, App, AppContext, Entity, EntityInputHandler, MouseDownEvent, MouseUpEvent, PlatformInput,
    TestAppContext,
};

/// Every way to type in a note, and whether Vim is on.
const VIEWS: [(ViewMode, bool); 4] = [
    (ViewMode::Source, false),
    (ViewMode::Source, true),
    (ViewMode::Split, false),
    (ViewMode::Live, false),
];

/// Lines a person writes, in English, Norwegian and code.
const ORDINARY: [&str; 37] = [
    "Om lag 50 % av dem, x = 1 og $5 her.",
    "let b = 2;",
    "Don't stop: rock 'n' roll and the dogs' day.",
    "'Tis from the '90s.",
    "It is 5\" wide and 6' tall, or 5 ' and 6'.",
    "2 * 3 * 4 = 24, snake_case and _under.",
    "Ca. ~5 km, ~/notes, a ~ b og ~ til slutt",
    "She said \"hi.\" (Then \"she\" left [1].) \"But I-\"",
    "Bad news :( and good news ;) and :'(",
    "Use `code`, (`more`) and a`b.",
    "a == b, x != y, 7 %% 3, $$ x $$, ==so== and ~~gone~~",
    "«Hjemme» og 'borte': [[Oslo]]'s 100 %",
    "if (a[0] == \"x\") { b = {1: 'y'}; } // 'tis = $a % 2",
    "Pris: $5 = 50 kr = 5 $",
    "```rust",
    "\"\"\"Doc.\"\"\"",
    "``a`b``, \"`c`\" (\"d\")",
    r#"\(x\) og (\[y\]), "\"a\"" og `\``"#,
    r#"{"a":"f(x)"}, 'b':"[y]" -"(z)" and say:"(x)""#,
    "- [ ] «Oslo» (se [kart](https://a.no/?b=1&c=2))",
    "(``x``) Se (``a`b``) her",
    "Bruk (`a` eller ``b``), [`c.`], (html`` og it`s)",
    "(5\" bred) og (\"se 15\") på 27\" (13,3\"), (½\")",
    "Hun sa \"ja\" (og \"nei, takk!\") til 1/2\" (\"halv\").",
    // Python.
    r#"print(f"{x}")"#,
    r#"re.match(r"\d+", x) or re.sub(r"(\w+)-(\w+)", r"\2", s)"#,
    r#"logger.info(f"Done in {t:.2f} s. ({n!r}, {f(x)})")"#,
    r#"a = x.replace('"', "'").split(', ')[0] + d["a."]"#,
    // Rust.
    r##"#[serde(rename = "a-b")] let v: Vec<&str> = s.split(", ").collect();"##,
    r#"println!("{a}-{:?} \"{b}\".", x[0].trim_matches('('));"#,
    // TypeScript.
    "(tag`a b.`)",
    "console.log(html`<a>`)",
    r#"it(`gir ${n} "(treff)"`, () => { q(sql`count(*) > ${f([1])}`); });"#,
    // Shell.
    r#"for f in "$@"; do echo "$(basename "$f")"; done"#,
    r#"echo `date +%F` > "$HOME/a b.txt" && awk '{print $1}' a"#,
    // JSON.
    r#"{"name": "Ås", "size": 5.5, "tags": ["a.", "b"], "in": {"x": null}}"#,
    r#"["C:\\Temp\\", {"a": "say \"x\"."}]"#,
];

const SIGNS: [(&str, &str); 10] = [
    ("(", ")"),
    ("[", "]"),
    ("{", "}"),
    ("\"", "\""),
    ("`", "`"),
    ("=", "="),
    ("%", "%"),
    ("$", "$"),
    ("~", "~"),
    ("'", "'"),
];

/// The key that adds an insertion point on the line below.
const ADD_BELOW: &str = if cfg!(target_os = "macos") {
    "cmd-alt-down"
} else if cfg!(windows) {
    "ctrl-alt-down"
} else {
    "shift-alt-down"
};

/// A note in each of [`VIEWS`].
fn in_views(cx: &mut TestAppContext, test: impl Fn(&Open, &str, &mut TestAppContext)) {
    for (view_mode, vim_mode) in VIEWS {
        let (_folder, root) = vault("");
        let settings = Settings {
            view_mode,
            vim_mode,
            ..Default::default()
        };
        start(&settings, cx);
        let open = Open::new(&root, cx);
        test(&open, &format!("{view_mode:?}, Vim: {vim_mode}"), cx);
    }
}

/// The note holds `text`, with the caret in front of it and ready to type.
fn put(open: &Open, text: &str, cx: &mut TestAppContext) -> Entity<EditorState> {
    let (view, vim) = open
        .workspace
        .read_with(cx, |ws, _| (ws.settings.view_mode, ws.settings.vim_mode));
    open.update(cx, |_, window, cx| {
        open.doc
            .update(cx, |doc, cx| doc.restore_text(text.into(), window, cx))
    });
    let editor = if view == ViewMode::Live {
        let live = live(open, cx);
        open.update(cx, |_, window, cx| {
            live.update(cx, |live, cx| {
                live.focus_block_for_line(1, window, cx);
                live.block_editor().clone()
            })
        })
    } else {
        open.update(cx, |_, window, cx| {
            open.doc.update(cx, |doc, cx| {
                doc.jump_to_line(1, window, cx);
                doc.editor.clone()
            })
        })
    };
    if vim {
        cx.simulate_keystrokes(open.record.window, "escape i");
    }
    editor
}

#[gpui_kit::test]
fn ordinary_writing_leaves_no_stray_signs(cx: &mut TestAppContext) {
    in_views(cx, |open, view, cx| {
        let window = open.record.window;
        for text in ORDINARY {
            put(open, "", cx);
            cx.simulate_input(window, text);
            assert_eq!(open.text(cx), text, "{view}");
        }
        // Signs put around text that is there.
        for (sign, end) in SIGNS {
            for word in ["Word!", "Word (x)", "Word, "] {
                put(open, word, cx);
                cx.simulate_input(window, sign);
                assert_eq!(open.text(cx), format!("{sign}{word}"), "{view}");
                cx.simulate_keystrokes(window, "end");
                cx.simulate_input(window, end);
                assert_eq!(open.text(cx), format!("{sign}{word}{end}"), "{view}");
            }
        }
    });
}

/// Unclosed code above another kind of list, and a list under a `---` at the
/// top, are what the Markdown parser has stopped at.
#[gpui_kit::test]
fn a_list_being_written_does_not_stop_the_app(cx: &mut TestAppContext) {
    in_views(cx, |open, view, cx| {
        for (typed, below) in [
            ("- ```", "\n1. x\n"),
            ("1. ```diff", "\n- old\n+ new\n"),
            ("---\n\n- item", ""),
            ("> ---\n>\n> - item", ""),
        ] {
            for end in 1..=typed.len() {
                let note = format!("{}{below}", &typed[..end]);
                put(open, &note, cx);
                draw(open, cx);
                assert_eq!(open.text(cx), note, "{view}");
            }
        }
        put(open, "", cx);
        for keys in ["- - -", "enter", "enter", "- space i t"] {
            cx.simulate_keystrokes(open.record.window, keys);
            draw(open, cx);
        }
        assert!(open.text(cx).ends_with("\n- it"), "{view}");
    });
}

/// The preview reads what is added at the end of a note by itself, and a
/// `---` that comes first there begins no properties.
#[gpui_kit::test]
fn a_list_under_a_line_does_not_stop_the_preview(cx: &mut TestAppContext) {
    for note in ["Intro", "---\nstatus: draft\n---\n\nIntro"] {
        let (_folder, root) = vault(note);
        start(&in_view(ViewMode::Split), cx);
        let open = Open::new(&root, cx);
        open.update(cx, |_, window, cx| {
            open.doc.update(cx, |doc, cx| {
                doc.jump_to_line(note.lines().count(), window, cx)
            })
        });
        let last = "\n\n---\n\n- one\n\n---\n\n> two";
        for keys in [
            "end enter enter - - -",
            "enter enter - space",
            "o n e",
            "enter enter enter - - -",
            "enter enter >",
            "space t w o",
        ] {
            cx.simulate_keystrokes(open.record.window, keys);
            open.doc.update(cx, |doc, cx| doc.sync_preview(cx));
            draw(&open, cx);
        }
        assert_eq!(open.text(cx), format!("{note}{last}"));
    }
}

/// A line at the top begins no properties, and a footnote is shown where it is
/// written, also one that nothing points to.
#[gpui_kit::test]
fn the_preview_leaves_nothing_of_a_note_out(cx: &mut TestAppContext) {
    let note = "---\n\n- One\n- Two\n\nText[^a].\n\n[^a]: Used.\n\n[^b]: Unused.\n\nLast.\n";
    let (_folder, root) = vault(note);
    start(&in_view(ViewMode::Preview), cx);
    let open = Open::new(&root, cx);
    let mut drawn = draw(&open, cx);
    let shown = (open.doc).read_with(cx, |doc, cx| doc.preview.read(cx).rendered_text());
    let lines = shown.as_str().lines().filter(|line| !line.is_empty());
    assert!(lines.eq(["One", "Two", "Text[^a].", "Last."]), "{shown:?}");
    let [used, unused] = ["footnote-a", "footnote-b"].map(|note| drawn.debug_bounds(note).unwrap());
    assert!(used.bottom() <= unused.top(), "{used:?}, {unused:?}");
}

/// The parser panics on this one. The note opens and can be changed.
#[gpui_kit::test]
fn a_note_the_parser_cannot_read_opens(cx: &mut TestAppContext) {
    let note = "[a]: /b\n---\nText\n---";
    for view in [ViewMode::Live, ViewMode::Preview, ViewMode::Split] {
        let (_folder, root) = vault(note);
        start(&in_view(view), cx);
        let open = Open::new(&root, cx);
        let mut drawn = draw(&open, cx);
        assert_eq!(open.text(cx), note);
        if view == ViewMode::Live {
            // All four lines are there, and not a word about an error.
            let block = drawn.debug_bounds("live-block-0").unwrap();
            assert!(block.size.height > px(70.), "{block:?}");
            drawn.simulate_click(block.center(), Default::default());
            cx.simulate_input(open.record.window, "Q");
            let text = open.text(cx);
            assert!(text.contains('Q'), "{text:?}");
            assert_eq!(text.replace('Q', ""), note);
        } else {
            let shown = (open.doc).read_with(cx, |doc, cx| doc.preview.read(cx).rendered_text());
            assert_eq!(shown.as_str().trim_end(), note);
        }
    }
}

/// Some programs on Windows begin a file with a byte order mark.
#[gpui_kit::test]
fn properties_after_a_byte_order_mark_are_shown_as_such(cx: &mut TestAppContext) {
    for view in [ViewMode::Preview, ViewMode::Split] {
        let (_folder, root) = vault("\u{feff}---\nstatus: draft\n---\n\nText.\n");
        start(&in_view(view), cx);
        let open = Open::new(&root, cx);
        let mut drawn = draw(&open, cx);
        assert!(drawn.debug_bounds("properties-header").is_some());
        let headings = (open.workspace).read_with(cx, |ws, cx| ws.doc_headings(cx).len());
        assert_eq!(headings, 0);
    }
}

#[gpui_kit::test]
fn a_bracket_or_quote_that_opens_gets_its_end(cx: &mut TestAppContext) {
    in_views(cx, |open, view, cx| {
        let window = open.record.window;
        for (sign, end) in &SIGNS[..5] {
            put(open, "", cx);
            cx.simulate_input(window, sign);
            assert_eq!(open.text(cx), format!("{sign}{end}"), "{view}");
            cx.simulate_input(window, "x");
            assert_eq!(open.text(cx), format!("{sign}x{end}"), "{view}");
            // Typing the end steps over the one that is there.
            cx.simulate_input(window, end);
            cx.simulate_input(window, "y");
            assert_eq!(open.text(cx), format!("{sign}x{end}y"), "{view}");
        }
    });
}

#[gpui_kit::test]
fn a_sign_goes_around_a_selection_and_steps_over_the_same_sign(cx: &mut TestAppContext) {
    for view_mode in [ViewMode::Source, ViewMode::Split] {
        let (_folder, root) = vault("");
        start(&in_view(view_mode), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        for (sign, end) in SIGNS {
            let wrapped = format!("A {sign}{sign}word{end}{end}");
            // The first half and the second do the same.
            for typed in [sign, end] {
                put(&open, "A word", cx);
                cx.simulate_keystrokes(window, "right right shift-end");
                cx.simulate_input(window, typed);
                cx.simulate_input(window, typed);
                assert_eq!(open.text(cx), wrapped, "{view_mode:?}");
            }
            // From the end of the word over both.
            cx.simulate_keystrokes(window, "right");
            cx.simulate_input(window, &end.repeat(2));
            assert_eq!(open.text(cx), wrapped, "{view_mode:?}");
            cx.simulate_input(window, "!");
            assert_eq!(open.text(cx), format!("{wrapped}!"), "{view_mode:?}");
        }
        // So it does when the word is a part of another one.
        for sign in ["=", "~"] {
            put(&open, "unbelievable", cx);
            cx.simulate_keystrokes(window, "right right");
            cx.simulate_keystrokes(window, &["shift-right"; 6].join(" "));
            cx.simulate_input(window, &sign.repeat(2));
            cx.simulate_keystrokes(window, "right");
            cx.simulate_input(window, &format!("{sign}{sign}x"));
            let now = format!("un{sign}{sign}believ{sign}{sign}xable");
            assert_eq!(open.text(cx), now, "{view_mode:?}");
        }
        // The other selected words are not written over.
        put(&open, "one\ntwo", cx);
        cx.simulate_keystrokes(window, &format!("{ADD_BELOW} shift-end"));
        cx.simulate_input(window, "(");
        let text = open.text(cx);
        assert!(["(one)\ntwo", "one\n(two)"].contains(&&*text), "{text}");
        // The word, and then the signs around it, taken away again.
        for (sign, word) in [("=", "A ==word=="), ("(", "A ((word))")] {
            put(&open, "A word", cx);
            cx.simulate_keystrokes(window, "right right shift-end");
            cx.simulate_input(window, &sign.repeat(2));
            assert_eq!(open.text(cx), word, "{view_mode:?}");
            cx.simulate_keystrokes(window, "backspace backspace backspace");
            assert_eq!(open.text(cx), "A ", "{view_mode:?}");
        }
    }
}

#[gpui_kit::test]
fn a_card_on_a_canvas_gets_what_is_typed(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    start(&Settings::default(), cx);
    let board = Board::new(&root, "Board.canvas", &["Old"], cx);
    let window = board.record.window;
    let at = board.word(0, cx);
    cx.update_window(window, |_, window, cx| {
        for click_count in 1..=2 {
            let press = MouseDownEvent {
                position: at,
                click_count,
                ..Default::default()
            };
            window.dispatch_event(PlatformInput::MouseDown(press), cx);
            let release = MouseUpEvent {
                position: at,
                click_count,
                ..Default::default()
            };
            window.dispatch_event(PlatformInput::MouseUp(release), cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    let write = |text: &str, cx: &mut TestAppContext| {
        cx.simulate_keystrokes(window, "secondary-a backspace");
        cx.simulate_input(window, text);
        board.saved(cx)["nodes"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    for text in ORDINARY {
        assert_eq!(write(text, cx), text);
    }
    for (sign, end) in &SIGNS[..5] {
        assert_eq!(write(sign, cx), format!("{sign}{end}"));
        cx.simulate_keystrokes(window, "backspace");
        assert_eq!(board.saved(cx)["nodes"][0]["text"], "");
    }
    write("one\ntwo", cx);
    cx.simulate_keystrokes(window, &format!("up end {ADD_BELOW}"));
    cx.simulate_input(window, " (x)");
    assert_eq!(board.saved(cx)["nodes"][0]["text"], "one (x)\ntwo (x)");
}

/// On Linux the key that ends a dead key comes as a key of its own, while the
/// dead key's sign is still marked in the text.
#[gpui_kit::test]
fn a_sign_from_a_dead_key_on_linux_is_written_once(cx: &mut TestAppContext) {
    for (view_mode, vim_mode) in VIEWS {
        let (_folder, root) = vault("");
        let settings = Settings {
            view_mode,
            vim_mode,
            ..Default::default()
        };
        start(&settings, cx);
        let open = Open::new(&root, cx);
        for (marked, key, sign) in [
            ("¨", "quotedbl->\"", "\""),
            ("´", "apostrophe->'", "'"),
            ("`", "grave->`", "`"),
            ("~", "asciitilde->~", "~"),
            ("^", "asciicircum->^", "^"),
        ] {
            // Alone, in front of the same sign, and between two of them.
            for (before, behind) in [("", ""), ("", sign), (&*format!("{sign}Ja"), sign)] {
                let editor = put(&open, &format!("{before}{behind}"), cx);
                for _ in before.chars() {
                    cx.simulate_keystrokes(open.record.window, "right");
                }
                open.update(cx, |_, window, cx| {
                    editor.update(cx, |editor, cx| {
                        editor.replace_and_mark_text_in_range(None, marked, None, window, cx)
                    })
                });
                cx.simulate_keystrokes(open.record.window, key);
                cx.simulate_input(open.record.window, "Hei");
                assert_eq!(
                    open.text(cx),
                    format!("{before}{sign}Hei{behind}"),
                    "{view_mode:?}, Vim: {vim_mode}"
                );
            }
        }
    }
}

#[gpui_kit::test]
fn backspace_after_a_sign_takes_its_end_as_well(cx: &mut TestAppContext) {
    in_views(cx, |open, view, cx| {
        let window = open.record.window;
        for signs in ["(", "[", "{", "\"", "`", "[[", "(\"", "![["] {
            put(open, "", cx);
            cx.simulate_input(window, "Word ");
            cx.simulate_input(window, signs);
            for _ in signs.chars() {
                cx.simulate_keystrokes(window, "backspace");
            }
            cx.simulate_input(window, "x");
            assert_eq!(open.text(cx), "Word x", "{signs}, {view}");
        }
    });
}

#[gpui_kit::test]
fn every_insertion_point_gets_what_is_typed(cx: &mut TestAppContext) {
    in_views(cx, |open, view, cx| {
        let window = open.record.window;
        for text in [
            " (x)",
            " [[N]]",
            " {a: \"b\"} `c` :(",
            " = 50 % $5 'n' ~5",
            " ``` \"Hi!\"",
        ] {
            put(open, "one\ntwo\nsix\n", cx);
            cx.simulate_keystrokes(window, "right right right");
            cx.simulate_keystrokes(window, &format!("{ADD_BELOW} {ADD_BELOW}"));
            cx.simulate_input(window, text);
            let now = format!("one{text}\ntwo{text}\nsix{text}\n");
            assert_eq!(open.text(cx), now, "{view}");
            cx.simulate_keystrokes(window, "backspace");
            assert_eq!(open.text(cx).len(), now.len() - 3, "{view}");
        }
    });
}

#[gpui_kit::test]
fn two_brackets_list_the_notes_at_once(cx: &mut TestAppContext) {
    in_views(cx, |open, view, cx| {
        let window = open.record.window;
        for (typed, now) in [
            ("[[", "[[Note]] x"),
            ("see [[", "see [[Note]] x"),
            ("![[", "![[Note]] x"),
            ("**[[", "**[[Note]] x"),
            ("the note:[[", "the note:[[Note]] x"),
        ] {
            put(open, "", cx);
            cx.simulate_input(window, typed);
            let list = open.update(cx, |_, window, cx| key(Key::Down, window, cx));
            assert!(list, "{typed}, {view}");
            open.update(cx, |_, window, cx| key(Key::Up, window, cx));
            cx.simulate_keystrokes(window, "enter");
            cx.simulate_input(window, " x");
            assert_eq!(open.text(cx), now, "{view}");
        }
    });
}

/// Also in Live, where the note's own editor gets every letter as well.
#[gpui_kit::test]
fn a_list_has_its_keys_after_the_first_letters(cx: &mut TestAppContext) {
    for (view_mode, vim_mode) in VIEWS {
        let (_folder, root) = vault("");
        for note in ["Nora.md", "Norge.md"] {
            std::fs::write(root.join(note), "#home\n").unwrap();
        }
        let settings = Settings {
            view_mode,
            vim_mode,
            ..Default::default()
        };
        start(&settings, cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        for (typed, keys, now) in [
            ("[[Not", "enter", "[[Note]]x"),
            ("see ![[no", "tab", "see ![[Nora]]x"),
            ("[[No", "down enter", "[[Norge]]x"),
            ("[[No", "down down up enter", "[[Norge]]x"),
            ("[[No", "escape", "[[Nox]]"),
            ("/head", "enter", "# x"),
            ("/head", "down enter", "## x"),
            ("/head", "escape", "/headx"),
            ("on #h", "tab", "on #homex"),
            (":smil", "enter", "😻x"),
        ] {
            put(&open, "", cx);
            cx.simulate_input(window, typed);
            cx.simulate_keystrokes(window, keys);
            cx.simulate_input(window, "x");
            let view = format!("{typed}, {keys}, {view_mode:?}, Vim: {vim_mode}");
            assert_eq!(open.text(cx), now, "{view}");
        }
    }
}

/// In Vim's Normal mode nothing is written, and the kit has Control-H and
/// Control-K delete on a Mac.
#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn control_with_a_letter_leaves_the_note_alone(cx: &mut TestAppContext) {
    in_views(cx, |open, view, cx| {
        let editor = put(open, "One two", cx);
        cx.simulate_keystrokes(open.record.window, "right right escape");
        let caret = |cx: &TestAppContext| editor.read_with(cx, |editor, _| editor.cursor());
        let before = caret(cx);
        cx.simulate_keystrokes(open.record.window, "ctrl-h ctrl-k ctrl-f ctrl-b ctrl-b");
        assert_eq!(
            (open.text(cx).as_str(), caret(cx)),
            ("One two", before),
            "{view}"
        );
    });
}

#[gpui_kit::test]
fn undo_takes_a_run_of_letters_in_one_step(cx: &mut TestAppContext) {
    in_views(cx, |open, view, cx| {
        put(open, "One.", cx);
        cx.simulate_keystrokes(open.record.window, "end");
        cx.simulate_input(open.record.window, " Two words");
        assert_eq!(open.text(cx), "One. Two words", "{view}");
        undo(open, cx);
        assert_eq!(open.text(cx), "One.", "{view}");
    });
}

/// The field has nothing to undo, and the note beside it has.
#[gpui_kit::test]
fn undo_in_another_field_leaves_the_note_alone(cx: &mut TestAppContext) {
    for view in [ViewMode::Live, ViewMode::Preview, ViewMode::Source] {
        let (_folder, root) = vault("One.");
        start(&in_view(view), cx);
        let open = Open::new(&root, cx);
        open.update(cx, |_, window, cx| {
            open.doc.update(cx, |doc, cx| {
                doc.restore_text("One. Two.".into(), window, cx)
            })
        });
        open.update(cx, |ws, window, cx| {
            ws.begin_tree_rename(root.join("Note.md"), window, cx)
        });
        draw(&open, cx);
        let name = (open.workspace).read_with(cx, |ws, _| ws.tree_rename_input.clone());
        let focused = open.update(cx, |_, window, cx| {
            gpui_kit::Focusable::focus_handle(name.read(cx), cx).is_focused(window)
        });
        assert!(focused, "{view:?}");
        undo(&open, cx);
        assert_eq!(open.text(cx), "One. Two.", "{view:?}");
        if view == ViewMode::Live {
            let mut drawn = draw(&open, cx);
            let title = drawn.debug_bounds("live-inline-title").unwrap();
            drawn.simulate_click(title.center(), Default::default());
            undo(&open, cx);
            assert_eq!(open.text(cx), "One. Two.", "the title");
        }
    }
}

/// The note has nothing to undo. What is changed after that stays.
#[gpui_kit::test]
fn undo_with_nothing_left_does_not_wait_for_the_next_change(cx: &mut TestAppContext) {
    for view in [ViewMode::Live, ViewMode::Preview] {
        let (_folder, root) = vault("- [ ] One\n");
        start(&in_view(view), cx);
        let open = Open::new(&root, cx);
        draw(&open, cx);
        undo(&open, cx);
        cx.dispatch_action(open.record.window, Redo);
        frames(&open, cx);
        let waiting = |ws: &Workspace, _: &App| ws.pending_preview_history.len();
        assert_eq!(open.workspace.read_with(cx, waiting), 0, "{view:?}");
        open.update(cx, |ws, window, cx| ws.toggle_task_pub(1, window, cx));
        for _ in 0..4 {
            draw(&open, cx);
            frames(&open, cx);
        }
        assert_eq!(open.text(cx), "- [x] One\n", "{view:?}");
        // And Undo still takes it back.
        undo(&open, cx);
        assert_eq!(open.text(cx), "- [ ] One\n", "{view:?}");
    }
}

/// The line below is indented deeper. In Markdown that says what the line is,
/// so Enter does not take it over.
#[gpui_kit::test]
fn enter_does_not_indent_the_text_behind_it(cx: &mut TestAppContext) {
    in_views(cx, |open, view, cx| {
        for (note, behind) in [
            ("```\nfn a() {\n    b\n}\n```\n", "fn a"),
            ("```\nfn a() {\n    b\n}\n```\n", "a()"),
            ("---\ntags:\n  - a\n---\n", "tags"),
        ] {
            let editor = put(open, note, cx);
            let caret = editor.read_with(cx, |editor, _| editor.value().find(behind));
            let Some(caret) = caret else {
                // Live has fields for the properties.
                assert!(view.starts_with("Live"), "{view}");
                continue;
            };
            editor.update(cx, |editor, cx| editor.set_selected_range(caret..caret, cx));
            cx.simulate_keystrokes(open.record.window, "enter");
            let after = note.replacen(behind, &format!("\n{behind}"), 1);
            assert_eq!(open.text(cx), after, "{view}");
        }
    });
}

#[gpui_kit::test]
fn a_sign_in_front_of_the_same_sign_is_written(cx: &mut TestAppContext) {
    in_views(cx, |open, view, cx| {
        for (note, right, typed, now) in [
            ("a = b", 2, "=", "a == b"),
            ("a == b", 3, "=", "a === b"),
            ("a = b = c", 6, "=", "a = b == c"),
            ("100 % b", 4, "%", "100 %% b"),
            ("100% b", 4, "%x", "100%%x b"),
            ("from $5", 5, "$", "from $$5"),
            ("the ~5 km", 4, "~", "the ~~5 km"),
            ("the '90s", 4, "'", "the ''90s"),
            ("`code`", 0, "`", "``code`"),
            ("see ``a`` and `b`", 4, "`", "see ```a`` and `b`"),
            ("`a` and `b`", 8, "`", "`a` and ``b`"),
        ] {
            put(open, note, cx);
            let window = open.record.window;
            cx.simulate_keystrokes(window, vec!["right"; right].join(" ").as_str());
            cx.simulate_input(window, typed);
            assert_eq!(open.text(cx), now, "{view}");
        }
    });
}

#[gpui_kit::test]
fn undo_takes_a_sign_and_its_end_in_one_step(cx: &mut TestAppContext) {
    in_views(cx, |open, view, cx| {
        let window = open.record.window;
        for (sign, end) in &SIGNS[..5] {
            put(open, "Word.", cx);
            cx.simulate_keystrokes(window, "end");
            cx.simulate_input(window, " ");
            cx.simulate_input(window, sign);
            assert_eq!(open.text(cx), format!("Word. {sign}{end}"), "{view}");
            undo(open, cx);
            let text = open.text(cx);
            assert!(
                ["Word.", "Word. "].contains(&text.as_str()),
                "{text}, {view}"
            );
            cx.simulate_input(window, "x");
            assert_eq!(open.text(cx), format!("{text}x"), "{view}");
        }
    });
}
