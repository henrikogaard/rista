//! The caret is where the person left it, in text that is on the screen.
use super::{close, drag, draw, in_view, live, start, undo, vault, Open};
use crate::actions::NewFile;
use crate::settings::{Settings, ViewMode};
use crate::vault::VaultEvent;
use gpui_kit::component::input::Redo;
use gpui_kit::{
    point, px, size, Bounds, ClipboardItem, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext,
};
use std::path::Path;
use std::time::Duration;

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

/// With the box in the inspector's list.
fn tick_in_the_inspector(open: &Open, _: &Path, cx: &mut TestAppContext) {
    open.update(cx, |ws, window, cx| {
        let task = ws.vault.read(cx).tasks[0].clone();
        ws.complete_task(&task, window, cx)
    });
    draw(open, cx);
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
            (tick_in_the_inspector, "[ ]", "[x]"),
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
        Self::with(&in_view(ViewMode::Live), block, cx)
    }

    fn with(settings: &Settings, block: &str, cx: &mut TestAppContext) -> Self {
        let (folder, root) = vault(&Self::note(block));
        std::fs::write(root.join("Other.md"), "Other.\n").unwrap();
        start(settings, cx);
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
fn a_note_that_gets_properties_in_preview_is_at_rest_in_live(cx: &mut TestAppContext) {
    for (note, first, written) in [
        ("| a | b |\n| - | - |\n| c | d |\n", "| a", "| Qa"),
        ("", "\n\nText", "\nQ\n\nText"),
    ] {
        let (_folder, root) = vault(note);
        start(&in_view(ViewMode::Preview), cx);
        let open = Open::new(&root, cx);
        draw(&open, cx);
        let now = format!("---\nstatus: done\n---\n\n{note}\nText.\n");
        super::save_outside(&open, &root, &now, cx);
        cx.simulate_keystrokes(open.record.window, "secondary-1");
        draw(&open, cx);
        let live = super::live(&open, cx);
        assert!(live.read_with(cx, |live, cx| live.is_untouched(cx)));
        cx.simulate_input(open.record.window, "Q");
        assert_eq!(open.text(cx), now.replacen(first, written, 1));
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

#[gpui_kit::test]
fn a_task_ticked_in_the_inspector_puts_no_caret_in_an_untouched_note(cx: &mut TestAppContext) {
    let (_folder, root) = vault(NOTE);
    start(&in_view(ViewMode::Live), cx);
    let open = Open::new(&root, cx);
    draw(&open, cx);
    tick_in_the_inspector(&open, &root, cx);
    assert_eq!(open.text(cx), NOTE.replace("[ ]", "[x]"));
    assert!(live(&open, cx).read_with(cx, |live, cx| live.is_untouched(cx)));
}

#[gpui_kit::test]
fn a_new_date_for_a_task_still_goes_to_the_task(cx: &mut TestAppContext) {
    for view in [ViewMode::Source, ViewMode::Live] {
        let (_folder, root) = vault("- [ ] Task\n\nText.\n");
        start(&in_view(view), cx);
        let open = Open::new(&root, cx);
        place(&open, 1, "end", cx);
        open.update(cx, |ws, window, cx| ws.edit_task_date(window, cx));
        draw(&open, cx);
        cx.simulate_keystrokes(open.record.window, "enter");
        draw(&open, cx);
        cx.simulate_input(open.record.window, "Q");
        let start = ["Q- [ ] Task @due(", "- [ ] QTask @due("][usize::from(view == ViewMode::Live)];
        let now = open.text(cx);
        assert!(now.starts_with(start), "{now:?}");
    }
}

/// With the caret in the first line, on the empty last line and, in a note
/// nobody has clicked in, nowhere.
#[gpui_kit::test]
fn one_writes_on_after_return_in_a_prompt(cx: &mut TestAppContext) {
    type Ask = fn(&Open, &mut TestAppContext);
    let asks: [(Ask, &str); 2] = [
        (
            |open, cx| {
                open.update(cx, |ws, window, cx| ws.show_append_daily_dialog(window, cx));
                draw(open, cx);
                cx.simulate_input(open.record.window, "Bought new rope");
            },
            "- Bought new rope\n",
        ),
        (
            |open, cx| open.update(cx, |ws, window, cx| ws.show_carryover_dialog(window, cx)),
            "]])\n",
        ),
    ];
    for view in [ViewMode::Source, ViewMode::Split, ViewMode::Live] {
        for (ask, added) in asks {
            for line in [Some(1), Some(2), None] {
                let (_folder, root) = vault("Other.\n");
                start(&in_view(view), cx);
                let name = days(&root, Some("First.\n"), cx);
                let open = Open::with(&root, &name, cx);
                let window = open.record.window;
                draw(&open, cx);
                if let Some(line) = line {
                    let show = |view, cx: &mut TestAppContext| {
                        open.update(cx, |ws, window, cx| ws.set_view_mode(view, window, cx));
                    };
                    show(ViewMode::Source, cx);
                    place(&open, line, "end", cx);
                    show(view, cx);
                }
                ask(&open, cx);
                draw(&open, cx);
                cx.simulate_keystrokes(window, "enter");
                // The kit hands the keyboard back a moment after Return.
                draw(&open, cx);
                cx.executor().advance_clock(Duration::from_secs(1));
                draw(&open, cx);
                cx.simulate_input(window, "Q");
                let now = open.text(cx);
                let says = format!("{view:?}, {line:?}: {now:?}");
                match line {
                    Some(1) => assert!(now.starts_with("First.Q\n"), "{says}"),
                    _ => assert!(now.starts_with("First.\n"), "{says}"),
                }
                let below = if line == Some(1) { "" } else { "Q" };
                assert!(now.ends_with(&format!("{added}{below}")), "{says}");
                close(window, cx);
            }
        }
    }
}

fn drawn(open: &Open, name: &'static str, cx: &mut TestAppContext) -> Option<Bounds<Pixels>> {
    draw(open, cx).debug_bounds(name)
}

/// Markdown reads text right below a list item, and below a paragraph, as more
/// of it.
#[gpui_kit::test]
fn a_line_stays_in_sight_while_one_writes_right_below_it(cx: &mut TestAppContext) {
    for (above, blocks) in [
        ("- Rope", 1),
        ("- Oil\n  - Rope", 2),
        ("- [ ] Rope", 1),
        ("Rope", 1),
        ("> Rope", 1),
        ("| a |\n| - |\n| Rope |", 1),
    ] {
        let (_folder, root) = vault(&format!("First.\n\n{above}\n"));
        start(&in_view(ViewMode::Source), cx);
        let open = Open::new(&root, cx);
        let window = open.record.window;
        place(&open, 3 + above.lines().count(), "", cx);
        open.update(cx, |ws, window, cx| {
            ws.set_view_mode(ViewMode::Live, window, cx)
        });
        let last = ["live-block-1", "live-block-2"][blocks - 1];
        let before = drawn(&open, last, cx).unwrap();
        for typed in ["n", "ne", "next"] {
            let now = open.text(cx);
            let more = &typed[now.rsplit('\n').next().unwrap().len()..];
            cx.simulate_input(window, more);
            assert_eq!(open.text(cx), format!("First.\n\n{above}\n{typed}"));
            assert_eq!(drawn(&open, last, cx), Some(before), "{above:?}, {typed}");
        }
        // It opens with both lines.
        place(&open, 2 + above.lines().count(), "", cx);
        let text = live(&open, cx).read_with(cx, |live, cx| {
            live.block_editor().read(cx).value().to_string()
        });
        assert!(text.contains("Rope") && text.contains("next"), "{text:?}");
        close(window, cx);
    }
}

/// Between two blocks and on both sides of them.
fn beside_the_text(open: &Open, cx: &mut TestAppContext) -> [Point<Pixels>; 3] {
    let mut drawn = draw(open, cx);
    let above = drawn.debug_bounds("live-block-1").unwrap();
    let below = drawn.debug_bounds("live-block-2").unwrap();
    assert!(below.top() - above.bottom() > px(2.));
    let left = point(above.left() - px(40.), above.center().y);
    let right = point(above.right() + px(40.), above.center().y);
    let gap = (above.bottom() + below.top()) / 2.;
    [left, right, point(above.left() + px(40.), gap)]
}

/// A window with room on both sides of the text.
fn wide(settings: &Settings, text: &str, cx: &mut TestAppContext) -> (tempfile::TempDir, Open) {
    let (folder, root) = vault(text);
    start(settings, cx);
    let open = Open::new(&root, cx);
    let drawn = VisualTestContext::from_window(open.record.window, cx);
    drawn.simulate_resize(size(px(1600.), px(900.)));
    open.update(cx, |ws, window, _| {
        window.activate_window();
        ws.settings.sidebar_collapsed = true;
    });
    (folder, open)
}

#[gpui_kit::test]
fn a_click_beside_the_text_leaves_the_keyboard_in_it(cx: &mut TestAppContext) {
    const TEXT: &str = "One.\n\nTwo.\n\n| a | b |\n| - | - |\n| c | d |\n\nFour.\n";
    let wide = |cx: &mut TestAppContext| wide(&in_view(ViewMode::Live), TEXT, cx);
    for place_ix in 0..3 {
        let click = |open: &Open, cx: &mut TestAppContext| {
            let at = beside_the_text(open, cx)[place_ix];
            draw(open, cx).simulate_click(at, Default::default());
        };
        // Nobody has clicked in the note.
        let (_folder, open) = wide(cx);
        click(&open, cx);
        let live = super::live(&open, cx);
        let untouched = live.read_with(cx, |live, cx| live.is_untouched(cx));
        assert!(untouched, "{place_ix}");
        // A drag over two blocks still selects them, also after such a click.
        let [from, to] = ["live-block-0", "live-block-1"].map(|block| {
            let block = drawn(&open, block, cx).unwrap();
            point(block.left() + px(1.), block.center().y)
        });
        let (left, none) = (MouseButton::Left, Modifiers::default());
        let mut pointer = draw(&open, cx);
        pointer.simulate_mouse_down(from, left, none);
        pointer.simulate_mouse_move(to, left, none);
        pointer.simulate_mouse_up(to, left, none);
        cx.simulate_input(open.record.window, "Q");
        assert_eq!(open.text(cx), TEXT.replace("One.\n\n", "Q"), "{place_ix}");
        close(open.record.window, cx);

        // In a word, behind a letter that was chosen, and in the table's cell.
        for (keys, typed) in [("end left left", "OnQe."), ("home shift-right", "OQne.")] {
            let (_folder, open) = wide(cx);
            place(&open, 1, keys, cx);
            click(&open, cx);
            cx.simulate_input(open.record.window, "Q");
            let now = TEXT.replace("One.", typed);
            assert_eq!(open.text(cx), now, "{place_ix}, {keys}");
            let cell = drawn(&open, "note-table-cell-1-0", cx).unwrap();
            draw(&open, cx).simulate_click(cell.center(), Default::default());
            cx.simulate_input(open.record.window, "x");
            click(&open, cx);
            assert_eq!(
                drawn(&open, "table-cell-field", cx),
                None,
                "{place_ix}, {keys}"
            );
            cx.simulate_input(open.record.window, "R");
            let now = now.replace('Q', "QR");
            assert_eq!(open.text(cx).replace("cx", "c"), now, "{place_ix}, {keys}");
            // Below the last block one still writes at the end.
            let below = drawn(&open, "live-column", cx).unwrap();
            draw(&open, cx).simulate_click(below.center(), Default::default());
            cx.simulate_input(open.record.window, "End");
            assert!(open.text(cx).ends_with("Four.\n\nEnd"));
            close(open.record.window, cx);
        }
    }
}

#[gpui_kit::test]
fn a_click_beside_what_was_opened_draws_it_again(cx: &mut TestAppContext) {
    for (block, drawn_again) in [
        ("![](p.png)", true),
        ("Words ![](p.png)", true),
        ("- ![[Other]]", true),
        ("$$ x^2 $$", true),
        ("$$\nx^2\n$$", true),
        ("| a |\n| - |\n| b |", true),
        ("```mermaid\ngraph TD\nA-->B\n```", true),
        ("> [!tip] T\n> body", true),
        ("> body", false),
        ("<div>\nx\n</div>", true),
        ("```\nmermaid\n```", false),
        ("    mermaid", false),
        ("# Words", false),
        ("[^1]: Words.", false),
    ] {
        let text = format!("One.\n\n{block}\n\nThree.\n");
        for place_ix in 0..3 {
            let (_folder, open) = wide(&in_view(ViewMode::Live), &text, cx);
            let [above, block_at] =
                ["live-block-0", "live-block-1"].map(|block| drawn(&open, block, cx).unwrap());
            let at = [
                point(above.left() - px(40.), block_at.top() + px(8.)),
                point(above.right() + px(40.), block_at.top() + px(8.)),
                point(
                    above.left() + px(40.),
                    (above.bottom() + block_at.top()) / 2.,
                ),
            ][place_ix];
            place(&open, 3, "", cx);
            draw(&open, cx);
            assert_eq!(drawn(&open, "live-block-1", cx), None, "{block}");
            draw(&open, cx).simulate_click(at, Default::default());
            let again = drawn(&open, "live-block-1", cx).is_some();
            assert_eq!(again, drawn_again, "{place_ix}, {block}");
            assert_eq!(open.text(cx), text);
            close(open.record.window, cx);
        }
    }
}

/// The parser reads all of the note below as code.
#[gpui_kit::test]
fn a_click_below_an_open_fence_writes_in_no_hidden_text(cx: &mut TestAppContext) {
    const TEXT: &str = "First.\n\nMore.\n\nLast.\n\nEnd.\n";
    for y in [150., 200., 250., 300.] {
        let (_folder, open) = wide(&in_view(ViewMode::Live), TEXT, cx);
        place(&open, 1, "end enter", cx);
        cx.simulate_input(open.record.window, "```");
        cx.simulate_keystrokes(open.record.window, "enter");
        cx.simulate_input(open.record.window, "x");
        let written = open.text(cx);
        assert!(written.ends_with("More.\n\nLast.\n\nEnd.\n"), "{written:?}");
        let first = drawn(&open, "live-block-0", cx).unwrap();
        let at = point(first.left() + px(100.), first.bottom() + px(y));
        draw(&open, cx).simulate_click(at, Default::default());
        cx.simulate_input(open.record.window, "Z");
        assert_eq!(open.text(cx), format!("{written}\nZ"), "{y}");
        close(open.record.window, cx);
    }
}

#[gpui_kit::test]
fn backspace_in_the_first_heading_adds_no_line_above_it(cx: &mut TestAppContext) {
    for above in ["", "\n", "---\na: b\n---\n", "---\na: b\n---\n\n"] {
        for mark in ["# ", "> ", "- "] {
            let text = format!("{above}{mark}Words\n\nText.\n");
            let (_folder, open) = wide(&in_view(ViewMode::Live), &text, cx);
            place(&open, above.matches('\n').count() + 1, "home backspace", cx);
            assert_eq!(open.text(cx), text.replacen(mark, "", 1), "{text:?}");
            close(open.record.window, cx);
        }
    }
}

#[gpui_kit::test]
fn a_click_beside_the_text_ends_a_selection(cx: &mut TestAppContext) {
    const TEXT: &str = "One one.\n\nTwo two.\n\nThree three.\n\nFour.\n";
    let selected = |open: &Open, cx: &mut TestAppContext| {
        live(open, cx).read_with(cx, |live, cx| live.selected_block_text(cx))
    };
    let click_and_press = |open: &Open, at, key, cx: &mut TestAppContext| {
        draw(open, cx).simulate_click(at, Default::default());
        draw(open, cx);
        assert_eq!(selected(open, cx), None);
        cx.simulate_keystrokes(open.record.window, key);
        let now = open.text(cx);
        close(open.record.window, cx);
        now
    };
    for (key, typed) in [("Q", "Q"), ("backspace", "")] {
        for place_ix in 0..3 {
            // The word that was just found.
            let (_folder, open) = wide(&in_view(ViewMode::Live), TEXT, cx);
            place(&open, 1, "", cx);
            cx.simulate_keystrokes(open.record.window, "secondary-f");
            draw(&open, cx);
            cx.simulate_input(open.record.window, "Four");
            cx.executor().advance_clock(Duration::from_secs(1));
            draw(&open, cx);
            cx.simulate_keystrokes(open.record.window, "enter");
            super::frames(&open, cx);
            assert_eq!(selected(&open, cx).as_deref(), Some("Four"));
            let at = beside_the_text(&open, cx)[place_ix];
            let now = click_and_press(&open, at, key, cx);
            let word = if typed.is_empty() { "Fou." } else { "FourQ." };
            assert_eq!(now, TEXT.replace("Four.", word), "{place_ix}");
        }
        for place_ix in 0..2 {
            // From the first paragraph into the third.
            let (_folder, open) = wide(&in_view(ViewMode::Live), TEXT, cx);
            let at = beside_the_text(&open, cx)[place_ix];
            let [from, to] = [("live-block-0", 1.), ("live-block-2", 40.)].map(|(block, x)| {
                let block = drawn(&open, block, cx).unwrap();
                point(block.left() + px(x), block.center().y)
            });
            drag(open.record.window, from, to, cx);
            let words = selected(&open, cx).unwrap();
            assert!(words.starts_with("One one.\n\nTwo two.\n\nT"), "{words:?}");
            let now = click_and_press(&open, at, key, cx);
            let kept = words.len() - usize::from(typed.is_empty());
            let left = format!("{}{typed}{}", &TEXT[..kept], &TEXT[words.len()..]);
            assert_eq!(now, left, "{place_ix}");
        }
    }
}

#[gpui_kit::test]
fn a_click_beside_the_text_leaves_the_page_where_it_is(cx: &mut TestAppContext) {
    let text = "Some words.\n\n".repeat(80);
    for typewriter_mode in [true, false] {
        // Right after a click, and with the full stop selected.
        for (keys, typed) in [("", "words.Q"), ("shift-left", "wordsQ.")] {
            let settings = Settings {
                typewriter_mode,
                ..in_view(ViewMode::Live)
            };
            let (_folder, open) = wide(&settings, &text, cx);
            let window = open.record.window;
            let first = drawn(&open, "live-block-0", cx).unwrap();
            draw(&open, cx).simulate_click(first.center(), Default::default());
            if !keys.is_empty() {
                cx.simulate_keystrokes(window, keys);
            }
            draw(&open, cx);
            let page = live(&open, cx).read_with(cx, |live, _| live.scroll_handle());
            page.set_offset(point(px(0.), page.max_offset().y * -0.5));
            draw(&open, cx);
            let read = page.offset();
            assert!(read.y < px(-500.), "{read:?}");
            let beside = point(first.left() - px(40.), px(400.));
            for _ in 0..2 {
                draw(&open, cx).simulate_click(beside, Default::default());
                super::frames(&open, cx);
                draw(&open, cx);
                assert_eq!(page.offset(), read, "{typewriter_mode}, {keys}");
            }
            cx.simulate_input(window, "Q");
            draw(&open, cx);
            assert_eq!(open.text(cx), text.replacen("words.", typed, 1));
            // Typewriter mode brings the letter into sight.
            if typewriter_mode {
                assert_eq!(page.offset().y, px(0.), "{keys}");
            }
            close(window, cx);
        }
    }
}

/// Below what Append to daily note adds. The list above has other items.
#[gpui_kit::test]
fn backspace_joins_a_line_to_the_item_right_above_it(cx: &mut TestAppContext) {
    for (above, item) in [
        ("# Day\n- Buy rope\n- Call Kari", "Call Kari"),
        ("- [ ] Rope\n- [ ] Tar", "Tar"),
        ("First.\n\n- Rope", "Rope"),
    ] {
        for end in ["\n", "\r\n"] {
            let written = |text: &str| text.replace('\n', end);
            let (_folder, root) = vault(&written(&format!("{above}\n")));
            start(&in_view(ViewMode::Source), cx);
            let open = Open::new(&root, cx);
            let window = open.record.window;
            place(&open, 1 + above.lines().count(), "", cx);
            open.update(cx, |ws, window, cx| {
                ws.set_view_mode(ViewMode::Live, window, cx)
            });
            draw(&open, cx);
            cx.simulate_input(window, "next");
            let before = written(&format!("{above}\nnext"));
            assert_eq!(open.text(cx), before);
            cx.simulate_keystrokes(window, "home backspace");
            draw(&open, cx);
            assert_eq!(open.text(cx), written(&format!("{above}next")));
            // What is on the screen is the whole item.
            let text = live(&open, cx).read_with(cx, |live, cx| {
                live.block_editor().read(cx).value().to_string()
            });
            assert_eq!(text, format!("{item}next"));
            cx.simulate_input(window, "Q");
            assert_eq!(open.text(cx), written(&format!("{above}Qnext")));
            undo(&open, cx);
            undo(&open, cx);
            assert_eq!(open.text(cx), before);
            close(window, cx);
        }
    }
}

/// Without an empty line between, Markdown reads both as one.
#[gpui_kit::test]
fn what_is_right_under_a_heading_stays_in_sight_when_it_becomes_text(cx: &mut TestAppContext) {
    for (block, under, body) in [
        ("## Heading", "Text right under it.", "Heading"),
        ("Heading\n---", "Text right under it.", "Heading"),
        ("> Said.", "---", "Said."),
    ] {
        for end in ["\n", "\r\n"] {
            let note = |text: &str| format!("First.\n\n{text}\n\nLast.\n").replace('\n', end);
            let before = note(&format!("{block}\n{under}"));
            let (_folder, open) = wide(&in_view(ViewMode::Live), &before, cx);
            let window = open.record.window;
            place(&open, 3, "home", cx);
            let height = drawn(&open, "live-block-2", cx).unwrap().size.height;
            cx.simulate_keystrokes(window, "backspace");
            // The first, the open one, what is under it, and the last.
            let now = drawn(&open, "live-block-2", cx).unwrap();
            assert_eq!(now.size.height, height, "{block:?}");
            assert!(drawn(&open, "live-block-3", cx).is_some(), "{block:?}");
            assert_eq!(open.text(cx), note(&format!("{body}\n\n{under}")));
            undo(&open, cx);
            assert_eq!(open.text(cx), before);
            close(window, cx);
        }
    }
}

#[gpui_kit::test]
fn a_click_in_a_footnote_puts_the_caret_there(cx: &mut TestAppContext) {
    let click = |sizes: (f32, f32), words: &str, x: f32, y: f32, cx: &mut TestAppContext| {
        let note = format!("[^1]: {words}");
        let settings = Settings {
            ui_font_size: sizes.0,
            editor_font_size: sizes.1,
            ..in_view(ViewMode::Live)
        };
        let block = Block::with(&settings, &note, cx);
        let size = block.bounds.size;
        let at = block.bounds.origin + point(size.width * x, size.height * y);
        let window = block.open.record.window;
        VisualTestContext::from_window(window, cx).simulate_click(at, Default::default());
        cx.simulate_input(window, "Q");
        let text = block.open.text(cx);
        assert_eq!(text.replace('Q', ""), Block::note(&note));
        let after = text.find('Q').unwrap() - "Before.\n\n[^1]: ".len();
        close(window, cx);
        after
    };
    let long = vec!["word"; 80].join(" ");
    for (words, x, y, places) in [
        ("The first footnote.", 0.045, 0.5, 0..1),
        ("The first footnote.", 0.13, 0.5, 5..12),
        ("The first footnote.", 0.9, 0.5, 19..20),
        ("The first footnote.\n\n[^2]: More.", 0.13, 0.5, 5..12),
        // The first and the last row of one that wraps.
        (&long, 0.5, 0.1, 20..70),
        (&long, 0.1, 0.9, 200..399),
        // Signs are not drawn as they are written.
        ("The **first** footnote.", 0.13, 0.5, 23..24),
    ] {
        let normal = (13., crate::settings::DEFAULT_NOTE_SIZE);
        let place = click(normal, words, x, y, cx);
        assert!(places.contains(&place), "{words}: {place}");
    }
    // The number is higher than the words when these are small.
    for sizes in [(13., 11.), (16., 14.), (16., 11.)] {
        let [first, next] = [0.08, 0.13].map(|x| click(sizes, "The first footnote.", x, 0.5, cx));
        assert!(
            0 < first && first < next && next < 19,
            "{sizes:?}: {first}, {next}"
        );
    }
}
