//! The caret is where the person left it, in text that is on the screen.
use super::{close, draw, in_view, live, start, undo, vault, Open};
use crate::actions::NewFile;
use crate::settings::ViewMode;
use crate::vault::VaultEvent;
use gpui_kit::component::input::Redo;
use gpui_kit::{
    point, px, Bounds, ClipboardItem, Pixels, Point, TestAppContext, VisualTestContext,
};
use std::path::Path;

/// Puts the caret on `line`, and on from there with `keys`.
fn place(open: &Open, line: usize, keys: &str, cx: &mut TestAppContext) {
    let view = open.workspace.read_with(cx, |ws, _| ws.settings.view_mode);
    if view == ViewMode::Live {
        let live = live(open, cx);
        open.update(cx, |_, window, cx| {
            live.update(cx, |live, cx| live.focus_block_for_line(line, window, cx))
        });
    } else {
        open.update(cx, |_, window, cx| {
            open.doc
                .update(cx, |doc, cx| doc.jump_to_line(line, window, cx))
        });
    }
    if !keys.is_empty() {
        cx.simulate_keystrokes(open.record.window, keys);
    }
}

const NOTE: &str = "---\ntags: [arbeid, home]\n---\n# Plan\n\n\
                    See [[Old]], #arbeid and [[Old]] before noon.\n\n\
                    - [[Old]] one\n- [ ] #arbeid two\n\nLast words.\n";

fn rename_tag(open: &Open, _: &Path, cx: &mut TestAppContext) {
    rename_arbeid(open, "work", cx);
}

/// In its dialog, with Enter.
fn rename_arbeid(open: &Open, to: &str, cx: &mut TestAppContext) {
    open.update(cx, |ws, window, cx| {
        ws.show_rename_tag("arbeid".into(), window, cx);
        let name = ws.tag_input.clone();
        name.update(cx, |name, cx| name.set_value(to, window, cx));
    });
    draw(open, cx);
    cx.simulate_keystrokes(open.record.window, "enter");
}

/// Undoes what was typed and changed until the note is `text` again.
fn undo_to(open: &Open, text: &str, cx: &mut TestAppContext) {
    for _ in 0..8 {
        if open.text(cx) == text {
            return;
        }
        undo(open, cx);
    }
    assert_eq!(open.text(cx), text);
}

/// Changes the links in the notes on the disk.
fn rename_note(open: &Open, root: &Path, cx: &mut TestAppContext) {
    open.update(cx, |ws, window, cx| {
        ws.commit_rename(root.join("Old.md"), "New name", window, cx)
            .unwrap();
    });
}

fn replace_in_vault(open: &Open, _: &Path, cx: &mut TestAppContext) {
    open.update(cx, |ws, window, cx| {
        let plan = ws
            .plan_replace_in_project("Old", "Older", true, cx)
            .unwrap();
        ws.apply_replace_in_project(&plan, window, cx).unwrap();
    });
}

/// With the box in the text, in another block than the caret's.
fn toggle_task(open: &Open, _: &Path, cx: &mut TestAppContext) {
    open.update(cx, |ws, window, cx| ws.toggle_task_pub(9, window, cx));
}

/// Another program writes the note, and the vault hears of it.
fn save_outside(open: &Open, root: &Path, cx: &mut TestAppContext) {
    let text = NOTE.replace("Plan\n", "Plan\n\nNew line.\n");
    std::fs::write(root.join("Note.md"), text).unwrap();
    open.update(cx, |ws, _, cx| {
        let changed = VaultEvent::Files { changed: None };
        ws.vault.update(cx, |_, cx| cx.emit(changed));
    });
}

type Change = fn(&Open, &Path, &mut TestAppContext);

#[gpui_kit::test]
fn what_the_app_changes_elsewhere_leaves_the_caret_in_its_words(cx: &mut TestAppContext) {
    for view in [ViewMode::Source, ViewMode::Live] {
        for (change, from, to) in [
            (rename_tag as Change, "arbeid", "work"),
            (rename_note, "Old", "New name"),
            (replace_in_vault, "Old", "Older"),
            (toggle_task, "[ ]", "[x]"),
            (save_outside, "Plan\n", "Plan\n\nNew line.\n"),
        ] {
            for (line, keys, words, typed) in [
                (6, "end left left left", " before no", " before noQ"),
                (8, "end left", "one\n", "onQe\n"),
                (11, "end", "Last words.", "Last words.Q"),
                (11, "end left shift-left shift-left", "words", "worQ"),
            ] {
                let (_folder, root) = vault(NOTE);
                std::fs::write(root.join("Old.md"), "Old.\n").unwrap();
                start(&in_view(view), cx);
                let open = Open::new(&root, cx);
                // Drawing the sidebar takes most of the time.
                open.update(cx, |ws, _, _| ws.settings.sidebar_collapsed = true);
                place(&open, line, keys, cx);
                change(&open, &root, cx);
                assert_eq!(open.text(cx), NOTE.replace(from, to), "{view:?}");
                cx.simulate_input(open.record.window, "Q");
                assert_eq!(
                    open.text(cx),
                    NOTE.replace(from, to).replace(words, typed),
                    "{view:?}, {from} on line {line}"
                );
            }
        }
    }
}

#[gpui_kit::test]
fn what_is_typed_after_a_tag_stays_after_its_new_name(cx: &mut TestAppContext) {
    for view in [ViewMode::Source, ViewMode::Split, ViewMode::Live] {
        for (note, line, keys, typed) in [
            ("Call about #arbeid\n", 1, "end", "Call about #NEW today\n"),
            (
                "---\ntags: [arbeid]\n---\n#arbeid, #arbeid/x og #arbeid\n\n#arbeid\n",
                4,
                "end",
                "---\ntags: [NEW]\n---\n#NEW, #NEW/x og #NEW today\n\n#NEW\n",
            ),
            (
                "#arbeid/x og #arbeid\n",
                1,
                "home right right right right right right right",
                "#NEW today/x og #NEW\n",
            ),
            ("#arbeid\n\nTil #arbeid", 3, "end", "#NEW\n\nTil #NEW today"),
            (
                "Om #arbeid, #arbeid\n",
                1,
                "home right right right right",
                "Om # todayNEW, #NEW\n",
            ),
        ] {
            let (_folder, root) = vault(note);
            start(&in_view(view), cx);
            let open = Open::new(&root, cx);
            for new in ["arbeidsliv", "arb", "arbeidsår-2", "å"] {
                place(&open, line, keys, cx);
                rename_arbeid(&open, new, cx);
                cx.simulate_input(open.record.window, " today");
                assert_eq!(open.text(cx), typed.replace("NEW", new), "{view:?}");
                undo_to(&open, note, cx);
                cx.simulate_input(open.record.window, " today");
                assert_eq!(open.text(cx), typed.replace("NEW", "arbeid"), "{view:?}");
                undo_to(&open, note, cx);
            }
        }
    }
}

fn replace_in_another_window(_: &Open, root: &Path, cx: &mut TestAppContext) {
    let other = Open::new(root, cx);
    replace_in_vault(&other, root, cx);
    close(other.record.window, cx);
}

fn replace_in_another_program(open: &Open, root: &Path, cx: &mut TestAppContext) {
    let text = open.text(cx).replace("Old", "Older");
    super::save_outside(open, root, &text, cx);
}

#[gpui_kit::test]
fn what_is_typed_after_a_word_stays_after_a_longer_one(cx: &mut TestAppContext) {
    for view in [ViewMode::Source, ViewMode::Live] {
        for (note, line, keys, typed) in [
            ("Call Old", 1, "end", "Call Older now"),
            (
                "Call Old.\n\nMore Old.\n",
                1,
                "end left",
                "Call Older now.\n\nMore Older.\n",
            ),
            (
                "Old, Old, Old\n",
                1,
                "end left left left left left",
                "Older, Older now, Older\n",
            ),
        ] {
            for change in [
                replace_in_vault as Change,
                replace_in_another_window,
                replace_in_another_program,
            ] {
                let (_folder, root) = vault(note);
                start(&in_view(view), cx);
                let open = Open::new(&root, cx);
                place(&open, line, keys, cx);
                change(&open, &root, cx);
                cx.simulate_input(open.record.window, " now");
                assert_eq!(open.text(cx), typed, "{view:?}");
            }
        }
    }
}

/// The properties of `NOTE`.
const PROPERTIES: &str = "---\ntags: [arbeid, home]\n---\n";

#[gpui_kit::test]
fn undo_leaves_the_caret_in_its_words(cx: &mut TestAppContext) {
    for view in [ViewMode::Source, ViewMode::Live] {
        let (_folder, root) = vault(NOTE);
        start(&in_view(view), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        place(&open, 11, "end", cx);
        for change in [rename_tag as Change, toggle_task] {
            change(&open, &root, cx);
            assert_ne!(open.text(cx), NOTE, "{view:?}");
            undo(&open, cx);
            assert_eq!(open.text(cx), NOTE, "{view:?}");
            cx.simulate_input(window, "Q");
            assert_eq!(open.text(cx), NOTE.replace("words.", "words.Q"), "{view:?}");
            undo(&open, cx);
        }
    }
}

#[gpui_kit::test]
fn nothing_is_typed_in_properties_that_are_not_shown(cx: &mut TestAppContext) {
    let (_folder, root) = vault(NOTE);
    // In the properties, and from there into the text.
    for (keys, left, first) in [
        ("end left", "# Plan", "# QPlan"),
        ("end shift-down shift-down shift-end", "\n\nSee", "Q\n\nSee"),
    ] {
        start(&in_view(ViewMode::Source), cx);
        let open = Open::new(&root, cx);
        place(&open, 2, keys, cx);
        open.update(cx, |ws, window, cx| {
            ws.set_view_mode(ViewMode::Live, window, cx)
        });
        cx.simulate_input(open.record.window, "Q");
        let text = open.text(cx);
        assert!(text.starts_with(PROPERTIES), "{keys}: {text}");
        assert!(text[PROPERTIES.len()..].starts_with(first), "{text}");

        start(&in_view(ViewMode::Source), cx);
        let open = Open::new(&root, cx);
        place(&open, 2, keys, cx);
        open.update(cx, |ws, window, cx| {
            ws.set_view_mode(ViewMode::Preview, window, cx)
        });
        open.update(cx, |ws, window, cx| ws.insert_at_caret("Q", window, cx));
        let text = open.text(cx);
        assert!(text.starts_with(PROPERTIES), "{keys}: {text}");
        assert!(text.contains('Q') && text.contains(left), "{keys}: {text}");
    }
}

/// A note with `block` in Live, and where the block is drawn.
struct Block {
    _folder: tempfile::TempDir,
    open: Open,
    bounds: Bounds<Pixels>,
}

impl Block {
    fn new(block: &str, cx: &mut TestAppContext) -> Self {
        let (folder, root) = vault(&Self::note(block));
        std::fs::write(root.join("Other.md"), "Other.\n").unwrap();
        start(&in_view(ViewMode::Live), cx);
        let open = Open::new(&root, cx);
        draw(&open, cx);
        let mut drawn = VisualTestContext::from_window(open.record.window, cx);
        let bounds = drawn.debug_bounds("live-block-1").unwrap();
        Self {
            _folder: folder,
            open,
            bounds,
        }
    }

    fn note(block: &str) -> String {
        format!("Before.\n\n{block}\n\nLast words.\n")
    }

    /// Clicks, types a letter and compares the block with `typed`.
    fn click(&self, at: Point<Pixels>, typed: &str, cx: &mut TestAppContext) {
        let window = self.open.record.window;
        VisualTestContext::from_window(window, cx).simulate_click(at, Default::default());
        cx.simulate_input(window, "Q");
        assert_eq!(self.open.text(cx), Self::note(typed), "at {at:?}");
    }
}

#[gpui_kit::test]
fn a_letter_after_a_click_leaves_the_block_whole(cx: &mut TestAppContext) {
    for (block, typed) in [
        ("```\nlet a;\n```", "```\nlet a;Q\n```"),
        ("~~~~ rust\nlet a;\n~~~~", "~~~~ rust\nlet a;Q\n~~~~"),
        ("    let a;", "    let a;Q"),
        ("```mermaid\ngraph TD\n```", "```mermaid\ngraph TDQ\n```"),
        (
            "> Said.\n>\n> ```\n> let a;\n> ```",
            "> Said.\n>\n> ```\n> let a;Q\n> ```",
        ),
        (
            "> [!note] Title\n> ```\n> let a;\n> ```",
            "> [!note] Title\n> ```\n> let a;Q\n> ```",
        ),
        (
            "- Point\n\n  ```\n  let a;\n  ```",
            "- Point\n\n  ```\n  let a;Q\n  ```",
        ),
        ("$$ x + y $$", "$$ x + yQ $$"),
        (
            "> [!note] T\n> $$\n> x\n> $$",
            "> [!note] T\n> $$\n> xQ\n> $$",
        ),
        ("> $$\n> x\n> $$", "> $$\n> xQ\n> $$"),
        ("- $$\n  x\n  $$", "- $$\n  xQ\n  $$"),
        (
            "> [!note] T\n> | a | b |\n> | - | - |\n> | 1 | 2 |",
            "> [!note] T\n> | a | b |\n> | - | - |\n> | 1 | 2Q |",
        ),
        (
            "> | a | b |\n> | - | - |\n> | 1 | 2 |",
            "> | a | b |\n> | - | - |\n> | 1 | 2Q |",
        ),
        (
            "- One\n\n  | a | b |\n  | - | - |\n  | 1 | 2 |",
            "- One\n\n  | a | b |\n  | - | - |\n  | 1 | 2Q |",
        ),
        ("> Said.", "> Said.Q"),
        ("> [!note] Title\n> Text.", "> [!note] Title\n> Text.Q"),
        ("<div>\nText\n</div>", "<div>\nText\n</div>Q"),
        ("[^1]: Text.", "[^1]: Text.Q"),
        ("[^1]: Text.\n\n[^2]: More.", "[^1]: Text.Q\n\n[^2]: More."),
        ("[^1]:\n\n[^2]: More.", "[^1]:Q\n\n[^2]: More."),
        ("![[Other]]", "![[Other]]Q"),
    ] {
        let block = Block::new(block, cx);
        block.click(block.bounds.center(), typed, cx);
    }
    // The button beside a table opens it as text.
    for (table, typed) in [
        (
            "| a | b |\n| - | - |\n| 1 | 2 |",
            "| a | b |\n| - | - |\n| 1 | 2Q |",
        ),
        ("| a | b |\n| - | - |", "| a | bQ |\n| - | - |"),
    ] {
        let block = Block::new(table, cx);
        let button = block.bounds.origin + point(block.bounds.size.width + px(12.), px(48.));
        block.click(button, typed, cx);
    }
}

#[gpui_kit::test]
fn a_click_in_a_code_block_opens_it_on_that_line(cx: &mut TestAppContext) {
    let height = |fence: &str, code: &str, cx: &mut TestAppContext| {
        let block = Block::new(&format!("{fence}\n{code}\n```"), cx);
        block.bounds.size.height
    };
    let one = height("```", "a", cx);
    let row = height("```", "a\nb", cx) - one;
    let frame = (one - row) / 2.;
    let long = vec!["word"; 80].join(" ");
    let lines = ["one", "", "  let a;", &long, "last"];
    for fence in ["```", "```rust"] {
        let code = |lines: &[&str]| format!("{fence}\n{}\n```", lines.join("\n"));
        let all = height(fence, &lines.join("\n"), cx);
        // The name of the language stands above the code.
        let top = height(fence, "a", cx) - one + frame;
        for (line, y) in [
            (0, top + row * 0.5),
            (1, top + row * 1.5),
            (2, top + row * 2.5),
            (4, all - frame - row * 0.5),
        ] {
            for end in [false, true] {
                let block = Block::new(&code(&lines), cx);
                let x = if end {
                    block.bounds.size.width - px(20.)
                } else {
                    px(8.)
                };
                let mut typed = lines;
                let with = if end {
                    format!("{}Q", lines[line])
                } else {
                    format!("Q{}", lines[line])
                };
                typed[line] = &with;
                block.click(block.bounds.origin + point(x, y), &code(&typed), cx);
            }
        }
        // Two letters of the last row of the long line, which wraps.
        let [first, next] = [px(8.), px(60.)].map(|x| {
            let block = Block::new(&code(&lines), cx);
            let window = block.open.record.window;
            let at = block.bounds.origin + point(x, all - frame - row * 1.5);
            VisualTestContext::from_window(window, cx).simulate_click(at, Default::default());
            cx.simulate_input(window, "Q");
            let text = block.open.text(cx);
            assert_eq!(text.replace('Q', ""), Block::note(&code(&lines)));
            text.find('Q').unwrap()
        });
        let text = Block::note(&code(&lines));
        assert!(text[..first].ends_with(" word ") && text[first..].starts_with("word"));
        assert!(first < next && next < first + 20, "{first}, {next}");
    }
}

#[gpui_kit::test]
fn a_jump_or_backspace_into_a_block_stays_off_its_signs(cx: &mut TestAppContext) {
    for (block, jump, backspace) in [
        (
            "```rust\nlet a;\n```",
            "```rust\nQlet a;\n```",
            "```rust\nlet a;Q\n```",
        ),
        (
            "> [!note]- Title\n> ```\n> let a;\n> ```",
            "> [!note]- QTitle\n> ```\n> let a;\n> ```",
            "> [!note]- Title\n> ```\n> let a;Q\n> ```",
        ),
        (
            "> ```\n> let a;\n> ```",
            "> ```\n> Qlet a;\n> ```",
            "> ```\n> let a;Q\n> ```",
        ),
        (
            "- ```\n  let a;\n  ```",
            "- ```\n  Qlet a;\n  ```",
            "- ```\n  let a;Q\n  ```",
        ),
        (
            "| a | b |\n| - | - |\n| 1 | 2 |",
            "| Qa | b |\n| - | - |\n| 1 | 2 |",
            "| a | b |\n| - | - |\n| 1 | 2Q |",
        ),
        ("$$ x + y $$", "$$ Qx + y $$", "$$ x + yQ $$"),
        ("[^1]: Text.", "[^1]: QText.", "[^1]: Text.Q"),
    ] {
        // As from the outline, the tasks or a search.
        let at = Block::new(block, cx);
        place(&at.open, 3, "", cx);
        cx.simulate_input(at.open.record.window, "Q");
        assert_eq!(at.open.text(cx), Block::note(jump));

        // From the empty line below it.
        let (_folder, root) = vault(&format!("{block}\n"));
        start(&in_view(ViewMode::Live), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        draw(&open, cx);
        let mut drawn = VisualTestContext::from_window(window, cx);
        let below = drawn.debug_bounds("live-column").unwrap().center();
        drawn.simulate_click(below, Default::default());
        cx.simulate_keystrokes(window, "backspace");
        cx.simulate_input(window, "Q");
        assert_eq!(open.text(cx).trim_end(), backspace);
    }
}

/// Yesterday's note has a task, and today's note is `today`, or is not there.
/// Gives today's note, from the vault's folder.
fn days(root: &Path, today: Option<&str>, cx: &mut TestAppContext) -> String {
    let first = Open::new(root, cx);
    let day = chrono::Local::now().date_naive();
    let [path, before] = [day, day - chrono::Duration::days(1)].map(|day| {
        (first.workspace)
            .read_with(cx, |ws, cx| ws.daily_path_for(day, cx))
            .unwrap()
    });
    close(first.record.window, cx);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    if let Some(text) = today {
        std::fs::write(&path, text).unwrap();
    }
    std::fs::write(before, "- [ ] Call the bank\n").unwrap();
    path.strip_prefix(root).unwrap().to_str().unwrap().into()
}

fn carry_over(open: &Open, cx: &mut TestAppContext) {
    open.update(cx, |ws, window, cx| ws.show_carryover_dialog(window, cx));
    draw(open, cx);
    cx.simulate_keystrokes(open.record.window, "enter");
    draw(open, cx);
}

/// One line is written, Return, and then a command adds text to the note.
#[gpui_kit::test]
fn the_empty_last_line_stays_below_what_a_command_adds(cx: &mut TestAppContext) {
    type Add = fn(&Open, &Path, &mut TestAppContext);
    let commands: [(Add, &str); 3] = [
        (
            |open, note, cx| {
                open.update(cx, |ws, window, cx| {
                    ws.append_daily(note, "buy milk", window, cx)
                })
            },
            "- buy milk\n",
        ),
        (|open, _, cx| carry_over(open, cx), "]])\n"),
        (
            |open, note, cx| {
                let root = note.parent().unwrap().to_owned();
                let added = open.update(cx, |ws, window, cx| {
                    ws.cli_append_open_document(&root, note, "New.\n", window, cx)
                });
                assert_eq!(added.ok(), Some(true));
            },
            "New.\n",
        ),
    ];
    for view in [ViewMode::Source, ViewMode::Live] {
        for (add, added) in commands {
            for (note, typed) in [("", ""), ("", "Met Kari."), ("# Day\n\nMet", " Kari.")] {
                let (_folder, root) = vault("Other.\n");
                start(&in_view(view), cx);
                let name = days(&root, Some(note), cx);
                let open = Open::with(&root, &name, cx);
                place(&open, note.lines().count().max(1), "end", cx);
                if !typed.is_empty() {
                    cx.simulate_input(open.record.window, typed);
                    cx.simulate_keystrokes(open.record.window, "enter");
                }
                let before = open.text(cx);
                add(&open, &root.join(&name), cx);
                cx.simulate_input(open.record.window, "Lunch");
                let now = open.text(cx);
                let says = format!("{view:?}: {now:?}");
                assert!(now.starts_with(&before), "{says}");
                assert!(now.ends_with(&format!("{added}Lunch")), "{says}");
            }
        }
    }
}

/// The caret has no place in a note that a command opens. One writes on below
/// what it added.
#[gpui_kit::test]
fn a_note_that_a_command_opens_is_written_on_at_its_end(cx: &mut TestAppContext) {
    use crate::note_composer::MergeOrder;
    for view in [ViewMode::Source, ViewMode::Live] {
        for today in [None, Some(""), Some("# Day\n\nText.\n")] {
            let (_folder, root) = vault("Other.\n");
            start(&in_view(view), cx);
            days(&root, today, cx);
            let mut open = Open::new(&root, cx);
            place(&open, 1, "", cx);
            carry_over(&open, cx);
            cx.simulate_input(open.record.window, "Lunch");
            open.doc = (open.workspace).read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
            let now = open.text(cx);
            assert!(now.ends_with("]])\nLunch"), "{view:?} {today:?}: {now:?}");
        }
        let (_folder, root) = vault("Source.\n");
        std::fs::write(root.join("Goal.md"), "# Goal\n\nText.\n").unwrap();
        start(&in_view(view), cx);
        let mut open = Open::new(&root, cx);
        place(&open, 1, "", cx);
        open.update(cx, |ws, window, cx| {
            ws.commit_merge(
                open.doc.clone(),
                "Goal".into(),
                MergeOrder::Append,
                window,
                cx,
            )
        });
        draw(&open, cx);
        cx.simulate_input(open.record.window, "Lunch");
        open.doc = (open.workspace).read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
        let now = open.text(cx);
        assert_eq!(now, "# Goal\n\nText.\n\nSource.\nLunch", "{view:?}");
    }
}

/// A letter in front of the properties would end them.
#[gpui_kit::test]
fn the_first_property_stays_above_what_is_typed(cx: &mut TestAppContext) {
    let views = [
        (ViewMode::Source, "secondary-2"),
        (ViewMode::Split, "secondary-3"),
    ];
    for (view, to_the_text) in views {
        for note in ["", "Text.\n"] {
            let (_folder, root) = vault(note);
            start(&in_view(view), cx);
            let mut open = Open::new(&root, cx);
            if note.is_empty() {
                cx.dispatch_action(open.record.window, NewFile);
                open.doc = (open.workspace).read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
            }
            // The keyboard is somewhere else, as in a dialog or a database.
            open.update(cx, |ws, window, cx| {
                ws.focus_handle.clone().focus(window, cx);
                let path = ws.active_doc().unwrap().read(cx).path.clone();
                assert!(ws.write_note_property(path, "status", "done".into(), window, cx));
            });
            let now = open.text(cx);
            cx.simulate_keystrokes(open.record.window, to_the_text);
            cx.simulate_input(open.record.window, "Q");
            let text = open.text(cx);
            let says = format!("{view:?}, {note:?}: {text:?}");
            assert_eq!(text.replace('Q', ""), now, "{says}");
            let below = crate::properties::frontmatter_span(&text)
                .is_some_and(|properties| text.find('Q') >= Some(properties.end));
            assert!(below, "{says}");
            close(open.record.window, cx);
        }
    }
}

/// Nobody has put a caret in the note while Preview was on show.
#[gpui_kit::test]
fn a_note_that_gets_properties_in_preview_waits_for_a_click_in_live(cx: &mut TestAppContext) {
    for note in ["| a | b |\n| - | - |\n| c | d |\n", ""] {
        let (_folder, root) = vault(note);
        start(&in_view(ViewMode::Preview), cx);
        let open = Open::new(&root, cx);
        draw(&open, cx);
        let now = format!("---\nstatus: done\n---\n\n{note}\nText.\n");
        super::save_outside(&open, &root, &now, cx);
        cx.simulate_keystrokes(open.record.window, "secondary-1");
        draw(&open, cx);
        cx.simulate_input(open.record.window, "Q");
        assert_eq!(open.text(cx), now);
        let live = super::live(&open, cx);
        assert!(live.read_with(cx, |live, cx| live.is_untouched(cx)));
        close(open.record.window, cx);
    }
}

/// The caret has no place in today's note, also when it is open.
#[gpui_kit::test]
fn one_writes_on_below_a_line_added_to_the_daily_note(cx: &mut TestAppContext) {
    for view in [ViewMode::Source, ViewMode::Split, ViewMode::Live] {
        for today in ["---\nstatus: draft\n---\n# Day\n", "# Day\n\nText.\n"] {
            for (undone, again) in [(false, false), (true, false), (true, true)] {
                let (_folder, root) = vault("Other.\n");
                start(&in_view(view), cx);
                let name = days(&root, Some(today), cx);
                let open = Open::with(&root, &name, cx);
                let path = root.join(&name);
                open.update(cx, |ws, window, cx| {
                    ws.append_daily(&path, "buy milk", window, cx)
                });
                draw(&open, cx);
                if undone {
                    undo(&open, cx);
                    super::frames(&open, cx);
                    assert_eq!(open.text(cx), today);
                }
                if again {
                    cx.dispatch_action(open.record.window, Redo);
                    super::frames(&open, cx);
                }
                cx.simulate_input(open.record.window, "Q");
                let added = if undone && !again { "" } else { "- buy milk\n" };
                let says = format!("{view:?}, {undone}, {again}");
                assert_eq!(open.text(cx), format!("{today}{added}Q"), "{says}");
                close(open.record.window, cx);
            }
        }
    }
}

/// The place an earlier edit left the caret at is not the added line's to
/// change.
#[gpui_kit::test]
fn redo_of_the_edit_before_an_added_line_leaves_the_caret_at_that_edit(cx: &mut TestAppContext) {
    const DAY: &str = "Top para.\n\nFirst para.\n\nSecond para.\n";
    let (_folder, root) = vault("Other.\n");
    start(&in_view(ViewMode::Live), cx);
    let name = days(&root, Some(DAY), cx);
    let open = Open::with(&root, &name, cx);
    let window = open.record.window;
    place(&open, 3, "home", cx);
    cx.write_to_clipboard(ClipboardItem::new_string("pasted ".into()));
    cx.simulate_keystrokes(window, "secondary-v");
    let pasted = open.text(cx);
    place(&open, 1, "home", cx);
    let path = root.join(&name);
    open.update(cx, |ws, window, cx| {
        ws.append_daily(&path, "buy milk", window, cx)
    });
    super::frames(&open, cx);
    for _ in 0..2 {
        undo(&open, cx);
        super::frames(&open, cx);
    }
    assert_eq!(open.text(cx), DAY);
    cx.dispatch_action(window, Redo);
    super::frames(&open, cx);
    assert_eq!(open.text(cx), pasted);
    cx.simulate_input(window, "Q");
    assert_eq!(open.text(cx), pasted.replace("pasted ", "pasted Q"));
}

/// The caret on the empty last line stays in sight below what is added.
#[gpui_kit::test]
fn a_long_daily_note_follows_the_lines_that_are_added(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Other.\n");
    start(&in_view(ViewMode::Source), cx);
    let name = days(&root, Some(&"A line.\n".repeat(120)), cx);
    let open = Open::with(&root, &name, cx);
    draw(&open, cx);
    place(&open, 121, "", cx);
    super::frames(&open, cx);
    let path = root.join(&name);
    for added in 1..=6 {
        open.update(cx, |ws, window, cx| {
            ws.append_daily(&path, "buy milk", window, cx)
        });
        super::frames(&open, cx);
        let rows = (open.doc).read_with(cx, |doc, cx| doc.editor.read(cx).visible_row_range());
        let rows = rows.unwrap();
        assert!(rows.contains(&(120 + added)), "{added}: {rows:?}");
    }
}

#[gpui_kit::test]
fn redo_of_what_was_carried_over_leaves_the_caret_below_it(cx: &mut TestAppContext) {
    for view in [ViewMode::Source, ViewMode::Live] {
        let (_folder, root) = vault("Other.\n");
        start(&in_view(view), cx);
        let name = days(&root, Some("---\nstatus: draft\n---\n# Day\n"), cx);
        let open = Open::with(&root, &name, cx);
        carry_over(&open, cx);
        let now = open.text(cx);
        assert!(now.ends_with("]])\n"), "{now:?}");
        undo(&open, cx);
        super::frames(&open, cx);
        assert_ne!(open.text(cx), now);
        cx.dispatch_action(open.record.window, Redo);
        super::frames(&open, cx);
        cx.simulate_input(open.record.window, "Q");
        assert_eq!(open.text(cx), format!("{now}Q"), "{view:?}");
        close(open.record.window, cx);
    }
}

#[gpui_kit::test]
fn undo_and_redo_of_an_added_line_leave_the_caret_in_its_word(cx: &mut TestAppContext) {
    const DAY: &str = "# Day\n\nBelow the line.\n\nLast.\n";
    for view in [ViewMode::Source, ViewMode::Live] {
        for from_a_terminal in [false, true] {
            for again in [false, true] {
                let (_folder, root) = vault("Other.\n");
                start(&in_view(view), cx);
                let name = days(&root, Some(DAY), cx);
                let open = Open::with(&root, &name, cx);
                place(&open, 3, "home right right right", cx);
                let path = root.join(&name);
                open.update(cx, |ws, window, cx| match from_a_terminal {
                    true => {
                        let added = ws.cli_append_open_document(&root, &path, "New.\n", window, cx);
                        assert_eq!(added.ok(), Some(true));
                    }
                    false => ws.append_daily(&path, "buy milk", window, cx),
                });
                draw(&open, cx);
                let mut now = open.text(cx);
                undo(&open, cx);
                draw(&open, cx);
                assert_eq!(open.text(cx), DAY);
                if again {
                    cx.dispatch_action(open.record.window, Redo);
                    super::frames(&open, cx);
                    assert_eq!(open.text(cx), now);
                } else {
                    now = DAY.into();
                }
                cx.simulate_input(open.record.window, "Q");
                let says = format!("{view:?}, {from_a_terminal}, {again}");
                assert_eq!(open.text(cx), now.replace("Below", "BelQow"), "{says}");
                close(open.record.window, cx);
            }
        }
    }
}

/// One stands on the empty last line, and another program adds text.
#[gpui_kit::test]
fn what_another_program_adds_last_is_above_the_caret(cx: &mut TestAppContext) {
    for (note, now) in [
        ("One\n\nTwo\n", "One\n\nTwo\nTheirs.\n"),
        ("", "---\nowner: Kari\n---\n\n"),
    ] {
        let (_folder, root) = vault(note);
        start(&in_view(ViewMode::Source), cx);
        let open = Open::new(&root, cx);
        place(&open, note.lines().count() + 1, "", cx);
        super::save_outside(&open, &root, now, cx);
        cx.simulate_input(open.record.window, "Q");
        assert_eq!(open.text(cx), format!("{now}Q"));
    }
}
