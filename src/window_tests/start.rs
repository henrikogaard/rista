//! What a start brings back, and what it keeps for the next one.
use super::*;
use crate::headless::press;
use crate::windows::{open_paths_checked, quit};

/// The tabs, the one in front, the folder page and the panes of a window.
type Saved = (
    Vec<String>,
    Option<String>,
    Option<PathBuf>,
    serde_json::Value,
);

type Act<'a> = &'a dyn Fn(&WindowRecord, &mut TestAppContext);

/// Rísta starts as the last run left it, is used, and quits. The notes that
/// came back, with the one in front last, and what is kept for the next start.
fn a_run(
    used: impl FnOnce(&WindowRecord, &mut TestAppContext),
    cx: &mut TestAppContext,
) -> (Vec<String>, Saved) {
    start(&Settings::load(), cx);
    in_turn(cx, async |cx| open_paths_checked(Vec::new(), cx).await).unwrap();
    cx.run_until_parked();
    let record = cx.read(records)[0].clone();
    let notes = notes(&record, cx);
    used(&record, cx);
    cx.run_until_parked();
    cx.update(quit);
    let saved = written();
    for record in cx.read(records) {
        close(record.window, cx);
    }
    (notes, saved)
}

fn records(cx: &App) -> Vec<WindowRecord> {
    let manager = cx.global::<crate::windows::WindowManager>();
    manager.records.clone()
}

/// What the settings file says about the first window.
fn written() -> Saved {
    let session = Settings::load().window_sessions.remove(0);
    let mut layout = serde_json::to_value(session.editor_session).unwrap();
    // How long a tab has waited is another matter.
    layout.as_object_mut().unwrap().remove("waited");
    (
        session.open_tabs,
        session.active_tab,
        session.active_folder,
        layout,
    )
}

fn untouched(cx: &mut TestAppContext) -> (Vec<String>, Saved) {
    a_run(|_, _| (), cx)
}

/// As from the file manager.
fn open(path: &Path) -> impl FnOnce(&WindowRecord, &mut TestAppContext) + '_ {
    move |_, cx| {
        let paths = vec![path.to_path_buf()];
        in_turn(cx, async |cx| open_paths_checked(paths, cx).await).unwrap()
    }
}

/// What a window says in its card.
fn card(record: &WindowRecord, cx: &mut TestAppContext) -> Option<String> {
    let workspace = record.workspace.upgrade().unwrap();
    workspace.read_with(cx, |ws, _| {
        let card = ws.status_note.as_ref();
        card.map(|toast| toast.message().to_string())
    })
}

const MISSING: &str = "A saved editor tab could not be restored because its file is missing.";

/// What a start says, the tabs it shows and the tabs that are kept.
fn told(cx: &mut TestAppContext) -> (Option<String>, Vec<String>, Vec<String>) {
    let mut said = None;
    let (notes, saved) = a_run(|record, cx| said = card(record, cx), cx);
    (said, notes, panes(&saved).concat())
}

/// The names in each pane, from left to right.
fn panes(saved: &Saved) -> Vec<Vec<String>> {
    use crate::editor_layout::{Node, Snapshot};
    fn walk(node: &Node, all: &Snapshot, panes: &mut Vec<Vec<String>>) {
        match node {
            Node::Group(group) => {
                let paths = group.tabs.iter().map(|tab| &all.paths[tab]);
                panes.push(paths.map(|path| name(path)).collect());
            }
            Node::Split { first, second, .. } => {
                walk(first, all, panes);
                walk(second, all, panes);
            }
        }
    }
    let mut panes = Vec::new();
    let all: Snapshot = serde_json::from_value(saved.3.clone()).unwrap();
    walk(&all.root, &all, &mut panes);
    let mut listed: Vec<_> = saved.0.iter().map(|tab| name(Path::new(tab))).collect();
    listed.sort();
    let mut shown = panes.concat();
    shown.sort();
    assert_eq!(listed, shown);
    panes
}

fn front(saved: &Saved) -> String {
    name(Path::new(saved.1.as_deref().unwrap_or_default()))
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn names(names: Vec<&str>) -> Vec<String> {
    names.into_iter().map(String::from).collect()
}

/// A folder picked in the system's dialog.
fn pick(folder: &Path, record: &WindowRecord, cx: &mut TestAppContext) {
    cx.simulate_keystrokes(record.window, "secondary-shift-o");
    cx.simulate_path_prompt_response(|_| Some(vec![folder.to_path_buf()]));
    cx.run_until_parked();
}

/// A note outside every vault.
fn note_elsewhere() -> (tempfile::TempDir, PathBuf) {
    let (folder, root) = vault("Other.\n");
    std::fs::rename(root.join("Note.md"), root.join("Far.md")).unwrap();
    (folder, root.join("Far.md"))
}

/// The file or folder is somewhere else, also where an empty folder was.
/// Windows waits with that while a file is read.
fn moved(from: &Path, to: &Path) {
    for _ in 0..100 {
        let _ = std::fs::remove_dir(to);
        if std::fs::rename(from, to).is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("{from:?} cannot be moved to {to:?}");
}

/// Three notes in two panes, with the second in front.
fn three_tabs(root: &Path, cx: &mut TestAppContext) -> Saved {
    for note in ["Second.md", "Third.md"] {
        std::fs::write(root.join(note), "Text.\n").unwrap();
    }
    let mut settings = Settings {
        last_vault: Some(root.to_path_buf()),
        ..Default::default()
    };
    settings.window_sessions = vec![WindowSession::from_settings(1, &settings)];
    settings.save();
    let used = |record: &WindowRecord, cx: &mut TestAppContext| {
        for note in ["Note.md", "Third.md", "Second.md"] {
            open(&root.join(note))(record, cx);
            cx.run_until_parked();
        }
        cx.dispatch_action(record.window, super::super::SplitPaneRight);
    };
    let (_, saved) = a_run(used, cx);
    assert_eq!(
        panes(&saved),
        [vec!["Note.md", "Third.md"], vec!["Second.md"]]
    );
    assert_eq!(front(&saved), "Second.md");
    saved
}

#[gpui_kit::test]
fn tabs_wait_for_a_vault_that_is_away(cx: &mut TestAppContext) {
    let (_disk, disk) = vault("");
    let away = disk.join("Away");
    let (_elsewhere, far) = note_elsewhere();
    // The disk is not connected, or a sync service has not filled the folder.
    for empty in [false, true] {
        let root = disk.join(format!("Vault {empty}"));
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("Note.md"), "Text.\n").unwrap();
        let saved = three_tabs(&root, cx);
        let (all, _) = untouched(cx);
        assert_eq!(all, ["Note.md", "Third.md", "Second.md"]);
        moved(&root, &away);
        if empty {
            std::fs::create_dir(&root).unwrap();
        }
        for _ in 0..2 {
            assert_eq!(untouched(cx), (vec![], saved.clone()), "empty: {empty}");
        }
        moved(&away, &root);
        assert_eq!(untouched(cx), (all.clone(), saved.clone()));

        // A note from elsewhere is opened meanwhile, and joins them.
        moved(&root, &away);
        if empty {
            std::fs::create_dir(&root).unwrap();
        }
        let (_, joined) = a_run(open(&far), cx);
        let expected = [vec!["Note.md", "Third.md"], vec!["Second.md", "Far.md"]];
        assert_eq!(panes(&joined), expected);
        assert_eq!(untouched(cx), (vec!["Far.md".into()], joined.clone()));
        moved(&away, &root);
        let (notes, after) = untouched(cx);
        assert_eq!(notes, ["Note.md", "Third.md", "Second.md", "Far.md"]);
        assert_eq!(after, joined);
    }
}

/// Not a word about the tabs: it is the folder that is gone.
#[gpui_kit::test]
fn a_vault_that_is_away_is_named_when_rista_starts(cx: &mut TestAppContext) {
    use crate::settings::Language;
    let (_disk, disk) = vault("");
    let (root, away) = (disk.join("Vault"), disk.join("Away"));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Note.md"), "Text.\n").unwrap();
    let folder = crate::dialogs::shown_path(&root, None);
    assert!(folder.ends_with("Vault"), "{folder}");
    three_tabs(&root, cx);
    let tabs = names(vec!["Note.md", "Third.md", "Second.md"]);
    moved(&root, &away);
    for (language, said) in [
        (
            Language::English,
            format!("Folder missing: {folder}. Choose Open vault to locate it."),
        ),
        (
            Language::Norwegian,
            format!("Finner ikke mappen {folder}. Velg Åpne hvelv for å finne den."),
        ),
    ] {
        let mut settings = Settings::load();
        settings.language = language;
        settings.save();
        assert_eq!(told(cx), (Some(said), vec![], tabs.clone()));
    }
    moved(&away, &root);
    assert_eq!(told(cx), (None, tabs.clone(), tabs));
}

/// What is missing beside the folder is told at once, and what is missing in
/// it when it is back, however long that takes.
#[gpui_kit::test]
fn a_missing_tab_is_told_also_when_the_vault_was_away(cx: &mut TestAppContext) {
    let (_disk, disk) = vault("");
    let (root, away) = (disk.join("Vault"), disk.join("Away"));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Note.md"), "Text.\n").unwrap();
    let (_elsewhere, far) = note_elsewhere();
    three_tabs(&root, cx);
    a_run(open(&far), cx);
    std::fs::remove_file(root.join("Third.md")).unwrap();
    std::fs::remove_file(&far).unwrap();
    moved(&root, &away);
    let folder = crate::dialogs::shown_path(&root, None);
    let folder = format!("Folder missing: {folder}. Choose Open vault to locate it.");
    for start in 1..=11 {
        // On one card: a second one could be gone before it was seen.
        let said = match start {
            1 => format!("{folder} {MISSING}"),
            _ => folder.clone(),
        };
        assert_eq!(told(cx).0, Some(said), "{start}");
    }
    moved(&away, &root);
    for said in [Some(MISSING.to_owned()), None] {
        let shown = names(vec!["Note.md", "Second.md"]);
        let kept = names(vec!["Note.md", "Third.md", "Second.md"]);
        assert_eq!(told(cx), (said, shown, kept));
    }
}

/// A sync service has brought one new note, and the person works in it. What
/// they open and close leaves the tabs that wait alone.
#[gpui_kit::test]
fn tabs_wait_while_their_vault_is_filled(cx: &mut TestAppContext) {
    let (_disk, disk) = vault("");
    let (root, away) = (disk.join("Vault"), disk.join("Away"));
    std::fs::create_dir_all(root.join("Projects")).unwrap();
    std::fs::write(root.join("Note.md"), "Text.\n").unwrap();
    std::fs::write(root.join("Projects/Plan.md"), "Text.\n").unwrap();
    three_tabs(&root, cx);
    a_run(open(&root.join("Projects/Plan.md")), cx);
    moved(&root, &away);
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Inbox.md"), "Text.\n").unwrap();

    let inbox = root.join("Inbox.md");
    let (shown, saved) = a_run(open(&inbox), cx);
    assert_eq!(shown, [""; 0]);
    let left = vec!["Note.md", "Third.md"];
    let right = |last: &[&'static str]| [&["Second.md", "Plan.md"], last].concat();
    assert_eq!(panes(&saved), [left.clone(), right(&["Inbox.md"])]);
    assert_eq!(front(&saved), "Inbox.md");

    // Third arrives, and is opened by hand.
    moved(&away.join("Third.md"), &root.join("Third.md"));
    let used = |record: &WindowRecord, cx: &mut TestAppContext| {
        assert_eq!(notes(record, cx), ["Third.md", "Inbox.md"]);
        cx.simulate_keystrokes(record.window, "secondary-w");
        assert_eq!(notes(record, cx), ["Third.md"]);
        cx.simulate_keystrokes(record.window, "secondary-w");
        assert_eq!(notes(record, cx), [""; 0]);
        open(&root.join("Third.md"))(record, cx);
    };
    let (_, saved) = a_run(used, cx);
    let mut kept = panes(&saved).concat();
    kept.sort();
    assert_eq!(kept, ["Note.md", "Plan.md", "Second.md", "Third.md"]);
    assert_eq!(front(&saved), "Third.md");

    for note in ["Note.md", "Second.md", "Projects"] {
        moved(&away.join(note), &root.join(note));
    }
    let (mut shown, _) = untouched(cx);
    assert_eq!(shown.last().map(String::as_str), Some("Third.md"));
    shown.sort();
    assert_eq!(shown, kept);
}

/// Without a vault, so that the many starts have no folder to watch.
#[gpui_kit::test]
fn a_tab_that_stays_away_is_told_once_and_let_go_after_ten_starts(cx: &mut TestAppContext) {
    let (_elsewhere, far) = note_elsewhere();
    let near = far.with_file_name("Near.md");
    std::fs::write(&near, "Text.\n").unwrap();
    a_run(open(&far), cx);
    a_run(open(&near), cx);
    let shown = |far: bool| match far {
        true => vec!["Far.md", "Near.md"],
        false => vec!["Near.md"],
    };
    // It comes back in time, and goes away once more.
    for starts in [9, 10] {
        moved(&far, &far.with_extension("gone"));
        for start in 1..=starts {
            let (said, notes, kept) = told(cx);
            assert_eq!(said.as_deref(), (start == 1).then_some(MISSING), "{start}");
            assert_eq!(notes, shown(false), "{start}");
            assert_eq!(kept, shown(start < 10), "{start}");
        }
        moved(&far.with_extension("gone"), &far);
        let back = starts < 10;
        assert_eq!(told(cx), (None, names(shown(back)), names(shown(back))));
    }
}

/// On a Mac Rísta goes on when its last window is closed, and the Dock opens it
/// again. That is no start, but a file can be missing for the first time.
#[gpui_kit::test]
fn a_window_that_is_opened_again_is_no_start(cx: &mut TestAppContext) {
    let (_elsewhere, far) = note_elsewhere();
    a_run(open(&far), cx);
    let used = |record: &WindowRecord, cx: &mut TestAppContext| {
        let mut window = record.window;
        for again in 0..=10 {
            assert!(VisualTestContext::from_window(window, cx).simulate_close());
            close(window, cx);
            if again == 0 {
                moved(&far, &far.with_extension("gone"));
            }
            in_turn(cx, async |cx| open_paths_checked(Vec::new(), cx).await).unwrap();
            cx.run_until_parked();
            let record = cx.read(records)[0].clone();
            window = record.window;
            let said = card(&record, cx);
            assert_eq!(said.as_deref(), (again == 0).then_some(MISSING), "{again}");
            assert_eq!(panes(&written()).concat(), ["Far.md"], "{again}");
        }
    };
    a_run(used, cx);
    for start in 1..=10 {
        let kept = if start < 10 { vec!["Far.md"] } else { vec![] };
        assert_eq!(told(cx), (None, vec![], names(kept)), "{start}");
    }
}

#[gpui_kit::test]
fn a_start_counts_in_every_window(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let mut settings = Settings::default();
    let gone = root.join("Gone.md").to_string_lossy().into_owned();
    let window = |id| WindowSession {
        open_tabs: vec![gone.clone()],
        ..WindowSession::from_settings(id, &settings)
    };
    settings.window_sessions = vec![window(1), window(2)];
    settings.save();
    for starts in 1..=2 {
        untouched(cx);
        let sessions = Settings::load().window_sessions;
        let waited = sessions.iter().flat_map(|session| {
            let layout = session.editor_session.as_ref().unwrap();
            layout.waited.values().copied()
        });
        assert_eq!(waited.collect::<Vec<_>>(), [starts, starts]);
    }
}

#[gpui_kit::test]
fn a_tab_that_cannot_be_opened_is_told_once_and_dropped(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    three_tabs(&root, cx);
    std::fs::write(root.join("Third.md"), [0xff, 0xfe, 0xfd]).unwrap();
    let kept = names(vec!["Note.md", "Second.md"]);
    let said = "Could not open this file or folder: Third.md".to_string();
    assert_eq!(told(cx), (Some(said), kept.clone(), kept.clone()));
    assert_eq!(told(cx), (None, kept.clone(), kept));
}

/// A tab that waits stays in front, and in its pane, until the person chooses
/// another. Another way to look at a note is no such choice.
#[gpui_kit::test]
fn a_view_mode_leaves_the_front_tab_and_the_panes(cx: &mut TestAppContext) {
    let (_disk, disk) = vault("");
    let (root, away) = (disk.join("Vault"), disk.join("Away"));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Note.md"), "Text.\n").unwrap();
    let (_elsewhere, far) = note_elsewhere();
    let near = far.with_file_name("Near.md");
    std::fs::write(&near, "Text.\n").unwrap();
    let but_the_mode = |saved: &Saved| format!("{saved:?}").replace("Source", "Live");
    for others in [vec![&far, &near], vec![]] {
        let mut saved = three_tabs(&root, cx);
        for note in &others {
            a_run(open(note), cx);
            saved = a_run(open(&root.join("Second.md")), cx).1;
        }
        moved(&root, &away);
        let source = |record: &WindowRecord, cx: &mut TestAppContext| {
            cx.simulate_keystrokes(record.window, "secondary-2");
        };
        let (notes, after) = a_run(source, cx);
        assert_eq!(notes.len(), others.len());
        assert_eq!(but_the_mode(&after), but_the_mode(&saved));
        assert!(after.3.to_string().contains("Source"), "{after:?}");
        if let [_, near] = others[..] {
            // The person goes to another tab and back to the one shown first.
            let (shown, _) = untouched(cx);
            assert_eq!(shown, ["Near.md", "Far.md"]);
            let used = |record: &WindowRecord, cx: &mut TestAppContext| {
                for note in [near, &far] {
                    open(note)(record, cx);
                    cx.run_until_parked();
                }
            };
            assert_eq!(front(&a_run(used, cx).1), "Far.md");
        }
        moved(&away, &root);
        let (notes, _) = untouched(cx);
        let front = if others.is_empty() {
            "Second.md"
        } else {
            "Far.md"
        };
        assert_eq!(notes.len(), 3 + others.len());
        assert_eq!(notes.last().map(String::as_str), Some(front));
    }
}

/// With no vault to put it in, a new note has no file until it is saved. It is
/// all there is in its pane, and that stays the pane of the tab that waits.
#[gpui_kit::test]
fn a_new_note_leaves_the_panes_to_the_tabs_that_wait(cx: &mut TestAppContext) {
    let (_disk, disk) = vault("");
    let (root, away) = (disk.join("Vault"), disk.join("Away"));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Note.md"), "Text.\n").unwrap();
    let saved = three_tabs(&root, cx);
    moved(&root, &away);
    let used = |record: &WindowRecord, cx: &mut TestAppContext| {
        cx.simulate_keystrokes(record.window, "secondary-n");
        cx.simulate_input(record.window, "New.");
        cx.run_until_parked();
        let workspace = record.workspace.upgrade().unwrap();
        let doc = workspace.read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
        assert!(doc.read_with(cx, |doc, _| doc.is_untitled()));
        assert_eq!(written(), saved);
        cx.simulate_keystrokes(record.window, "secondary-s");
        cx.simulate_new_path_selection(|_| Some(disk.join("New.md")));
    };
    let (_, after) = a_run(used, cx);
    let expected = [vec!["Note.md", "Third.md"], vec!["Second.md", "New.md"]];
    assert_eq!(panes(&after), expected);
    assert_eq!(front(&after), "New.md");
    moved(&away, &root);
    let (shown, back) = untouched(cx);
    assert_eq!(shown, ["Note.md", "Third.md", "Second.md", "New.md"]);
    assert_eq!(back, after);
}

/// The display got a larger scale since, or another took its place.
#[gpui_kit::test]
fn a_window_that_no_longer_fits_opens_inside_its_display(cx: &mut TestAppContext) {
    let geometry = |x, y, width, height| crate::settings::WindowGeometry {
        x,
        y,
        width,
        height,
        maximized: false,
    };
    let opened = |geometry: crate::settings::WindowGeometry, cx: &mut TestAppContext| {
        let mut settings = Settings::default();
        let mut session = WindowSession::from_settings(1, &settings);
        session.geometry = Some(geometry);
        settings.window_sessions = vec![session];
        settings.save();
        let mut bounds = Bounds::default();
        let used = |record: &WindowRecord, cx: &mut TestAppContext| {
            bounds = cx
                .update_window(record.window, |_, window, _| window.bounds())
                .unwrap();
        };
        a_run(used, cx);
        bounds
    };
    let display = cx.update(|cx| cx.primary_display().unwrap().bounds());
    let (width, height) = (display.size.width.as_f32(), display.size.height.as_f32());
    for left in [
        geometry(0., 27., 2400., 1350.),
        // Its display is gone.
        geometry(width + 80., 60., 1000., 700.),
        geometry(-1900., -1000., width * 0.9, height * 0.9),
    ] {
        let open = opened(left.clone(), cx);
        assert!(open.left() >= display.left(), "{left:?}: {open:?}");
        assert!(open.top() >= display.top(), "{left:?}: {open:?}");
        assert!(open.right() <= display.right(), "{left:?}: {open:?}");
        // Windows shows a window half its frame above the place it is given.
        let frame = px(if cfg!(windows) { 4. } else { 0. });
        assert!(open.bottom() <= display.bottom() + frame, "{open:?}");
    }
}

/// The disk is connected while Rísta runs, and the person opens the vault.
#[gpui_kit::test]
fn a_vault_that_is_opened_again_brings_its_tabs(cx: &mut TestAppContext) {
    let (_disk, disk) = vault("");
    let (root, away) = (disk.join("Vault"), disk.join("Away"));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Note.md"), "Text.\n").unwrap();
    let (_elsewhere, far) = note_elsewhere();
    let saved = three_tabs(&root, cx);
    let all = ["Note.md", "Third.md", "Second.md"];
    for empty in [false, true] {
        moved(&root, &away);
        if empty {
            std::fs::create_dir(&root).unwrap();
        }
        let connect = |record: &WindowRecord, cx: &mut TestAppContext| {
            if empty {
                for note in all {
                    moved(&away.join(note), &root.join(note));
                }
            } else {
                moved(&away, &root);
            }
            pick(&root, record, cx);
            assert_eq!(notes(record, cx), all);
        };
        assert_eq!(a_run(connect, cx), (vec![], saved.clone()));
    }

    // Only a part of it is there, and another note has been opened meanwhile.
    moved(&root, &away);
    let connect = |record: &WindowRecord, cx: &mut TestAppContext| {
        open(&far)(record, cx);
        std::fs::create_dir(&root).unwrap();
        moved(&away.join("Third.md"), &root.join("Third.md"));
        pick(&root, record, cx);
        assert_eq!(notes(record, cx), ["Third.md", "Far.md"]);
    };
    let (_, saved) = a_run(connect, cx);
    let expected = [vec!["Note.md", "Third.md"], vec!["Second.md", "Far.md"]];
    assert_eq!(panes(&saved), expected);
}

/// Its folder got a new name or place, and the person opens it there.
#[gpui_kit::test]
fn a_vault_that_was_moved_brings_its_tabs_along(cx: &mut TestAppContext) {
    let (_disk, disk) = vault("");
    let (root, new) = (disk.join("Vault"), disk.join("New"));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Note.md"), "Text.\n").unwrap();
    let (_other, other) = vault("Text.\n");
    let before = three_tabs(&root, cx);
    let all = names(vec!["Note.md", "Third.md", "Second.md"]);
    moved(&root, &new);
    let find = |record: &WindowRecord, cx: &mut TestAppContext| {
        assert!(card(record, cx).unwrap().starts_with("Folder missing: "));
        pick(&new, record, cx);
        assert_eq!((card(record, cx), notes(record, cx)), (None, all.clone()));
    };
    let (_, saved) = a_run(find, cx);
    assert_eq!(
        (panes(&saved), front(&saved)),
        (panes(&before), front(&before))
    );
    assert!(saved.0.iter().all(|tab| Path::new(tab).starts_with(&new)));
    assert_eq!(untouched(cx), (all, saved));

    // Another vault has a note with the same name, and is not that one.
    moved(&new, &root);
    let switch = |record: &WindowRecord, cx: &mut TestAppContext| {
        pick(&other, record, cx);
        let folder = crate::dialogs::shown_path(&new, None);
        let said = format!(
            "The saved tabs from {folder} are closed. Some of their files are not in this folder."
        );
        assert_eq!((card(record, cx), notes(record, cx)), (Some(said), vec![]));
    };
    assert_eq!(a_run(switch, cx).1 .0, [""; 0]);
}

/// The vault was there all the time, so nothing waited for it.
#[gpui_kit::test]
fn a_vault_that_is_open_already_brings_no_closed_tabs_back(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    three_tabs(&root, cx);
    std::fs::remove_file(root.join("Third.md")).unwrap();
    let used = |record: &WindowRecord, cx: &mut TestAppContext| {
        assert_eq!(notes(record, cx), ["Note.md", "Second.md"]);
        cx.simulate_keystrokes(record.window, "secondary-w");
        cx.simulate_keystrokes(record.window, "secondary-w");
        assert_eq!(notes(record, cx), [""; 0]);
        for note in ["Fourth.md", "Fifth.md"] {
            std::fs::write(root.join(note), "Text.\n").unwrap();
            open(&root.join(note))(record, cx);
            cx.run_until_parked();
        }
        pick(&root, record, cx);
        assert_eq!(notes(record, cx), ["Fourth.md", "Fifth.md"]);
    };
    a_run(used, cx);
    assert_eq!(untouched(cx).0, ["Fourth.md", "Fifth.md"]);
}

/// Chosen once more, by hand or from outside.
#[gpui_kit::test]
fn a_vault_that_is_open_stays_as_it_is(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    std::fs::write(root.join("Second.md"), "Text.\n").unwrap();
    start(&Settings::default(), cx);
    let open_vault = Open::new(&root, cx);
    let record = &open_vault.record;
    open_vault.update(cx, |ws, window, cx| {
        ws.open_document_new_tab(root.join("Second.md"), window, cx);
        #[cfg(unix)]
        {
            let args = ["-c".to_owned(), "sleep 60".to_owned()];
            let session = crate::terminal_session::Session::spawn("/bin/sh", &args, &root).unwrap();
            let settings = ws.settings.clone();
            let terminal = cx.new(|cx| crate::terminal::Terminal::new(session, &settings, cx));
            ws.terminals.push(crate::app::tools_panel::TerminalTab {
                id: 1,
                terminal,
                name: "sh".into(),
                cwd: root.clone(),
            });
        }
        ws.terminal_visible = true;
    });
    let state = |cx: &mut TestAppContext| {
        let tabs = notes(record, cx);
        let terminals = open_vault.workspace.read_with(cx, |ws, _| {
            (ws.terminals.len(), ws.terminal_visible, ws.folder.is_some())
        });
        (tabs, terminals)
    };
    let before = state(cx);
    assert_eq!(before.0, ["Note.md", "Second.md"]);
    let recent = |record: &WindowRecord, cx: &mut TestAppContext| {
        open_vault.update(cx, |ws, window, cx| ws.show_recent_vaults(window, cx));
        frames(&open_vault, cx);
        press(record.window, "enter", cx);
        assert!(!open_vault.update(cx, |_, window, cx| window.has_active_dialog(cx)));
    };
    let picked = |record: &WindowRecord, cx: &mut TestAppContext| pick(&root, record, cx);
    let outside = |record: &WindowRecord, cx: &mut TestAppContext| open(&root)(record, cx);
    #[cfg(unix)]
    let (_links, link) = {
        let links = tempfile::tempdir().unwrap();
        let link = links.path().join("Vault");
        std::os::unix::fs::symlink(&root, &link).unwrap();
        (links, link)
    };
    #[cfg(unix)]
    let linked = |record: &WindowRecord, cx: &mut TestAppContext| open(&link)(record, cx);
    let ways: &[Act] = &[
        &recent,
        &picked,
        &outside,
        #[cfg(unix)]
        &linked,
    ];
    for (way, choose) in ways.iter().enumerate() {
        // Nobody told of this one while the folder was away.
        let new = root.join(format!("New {way}.md"));
        std::fs::write(&new, "Text.\n").unwrap();
        choose(record, cx);
        assert_eq!(state(cx), before, "{way}");
        assert_eq!(card(record, cx), None, "{way}");
        let listed = open_vault
            .workspace
            .read_with(cx, |ws, cx| ws.vault.read(cx).contains_file(&new));
        assert!(listed, "{way}");
    }
    // Quick open is not in the way of the vault it is for.
    open_vault.update(cx, |ws, window, cx| {
        ws.open_quick_for(String::new(), window, cx)
    });
    open(&root)(record, cx);
    assert!(open_vault.update(cx, |_, window, cx| window.has_active_dialog(cx)));
}

/// Its folder got a new place, or a name in other letters, while it was open.
/// The old path can still lead there, and the vault is opened at the new one.
#[gpui_kit::test]
fn a_vault_that_moved_while_it_was_open_opens_at_its_new_place(cx: &mut TestAppContext) {
    start(&Settings::default(), cx);
    let picked = |path: &Path, record: &WindowRecord, cx: &mut TestAppContext| {
        pick(path, record, cx);
    };
    let outside = |path: &Path, record: &WindowRecord, cx: &mut TestAppContext| {
        open(path)(record, cx);
    };
    let ways: [&dyn Fn(&Path, &WindowRecord, &mut TestAppContext); 2] = [&picked, &outside];
    for choose in ways {
        for new in ["VAULT", "Moved"] {
            let (_disk, disk) = vault("");
            let (root, new) = (disk.join("Vault"), disk.join(new));
            std::fs::create_dir(&root).unwrap();
            std::fs::write(root.join("Note.md"), "Text.\n").unwrap();
            let record = &Open::new(&root, cx).record;
            moved(&root, &new);
            #[cfg(unix)]
            if new.ends_with("Moved") {
                std::os::unix::fs::symlink(&new, &root).unwrap();
            }
            choose(&new, record, cx);
            open(&new.join("Note.md"))(record, cx);
            assert_eq!((card(record, cx), notes(record, cx).len()), (None, 1));
            let workspace = record.workspace.upgrade().unwrap();
            workspace.read_with(cx, |ws, cx| {
                assert_eq!(ws.vault.read(cx).root.as_ref(), Some(&new));
                let doc = ws.active_doc().unwrap().read(cx);
                assert_eq!(doc.vault_root.as_ref(), Some(&new));
            });
            close(record.window, cx);
        }
    }
}

/// The page of a folder was in front of the tabs.
#[gpui_kit::test]
fn a_folder_page_waits_with_the_tabs(cx: &mut TestAppContext) {
    let (_disk, disk) = vault("");
    let (root, away) = (disk.join("Vault"), disk.join("Away"));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Note.md"), "Text.\n").unwrap();
    let (_elsewhere, far) = note_elsewhere();
    three_tabs(&root, cx);
    let page = |record: &WindowRecord, cx: &mut TestAppContext| {
        let workspace = record.workspace.upgrade().unwrap();
        cx.update_window(record.window, |_, window, cx| {
            workspace.update(cx, |ws, cx| ws.open_folder_page(root.clone(), window, cx))
        })
        .unwrap();
    };
    let (_, saved) = a_run(page, cx);
    assert_eq!(saved.2.as_ref(), Some(&root));
    moved(&root, &away);
    assert_eq!(untouched(cx).1, saved);
    assert_eq!(untouched(cx).1, saved);
    // A note that is opened takes its place.
    let (_, saved) = a_run(open(&far), cx);
    assert_eq!((saved.2.as_ref(), front(&saved)), (None, "Far.md".into()));
}

/// Settings and presets change the pane without a tab being opened or closed.
#[gpui_kit::test]
fn a_choice_in_settings_keeps_the_tabs_that_wait(cx: &mut TestAppContext) {
    use crate::workspace_presets::{Kind, Preset};
    type Choice<'a> = &'a dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>);
    let choices: [Choice; 2] = [
        &|ws, window, cx| {
            let mut settings = ws.settings().clone();
            settings.view_mode = crate::settings::ViewMode::Source;
            ws.apply_settings(settings, window, cx);
        },
        &|ws, window, cx| ws.project_preset(Preset::original(Kind::Developer), window, cx),
    ];
    for choose in choices {
        let (_folder, root) = vault("Text.\n");
        let saved = three_tabs(&root, cx);
        for note in ["Note.md", "Second.md", "Third.md"] {
            std::fs::remove_file(root.join(note)).unwrap();
        }
        let used = |record: &WindowRecord, cx: &mut TestAppContext| {
            let workspace = record.workspace.upgrade().unwrap();
            cx.update_window(record.window, |_, window, cx| {
                workspace.update(cx, |ws, cx| choose(ws, window, cx))
            })
            .unwrap();
            let now = written();
            assert!(now.3.to_string().contains("Source"));
            assert_eq!((panes(&now), front(&now)), (panes(&saved), front(&saved)));
        };
        a_run(used, cx);
    }
}

#[gpui_kit::test]
fn a_tab_that_waits_is_let_go_with_its_vault(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let (_other, other) = vault("Text.\n");
    let acts: [Act; 3] = [
        &|record, cx| pick(&other, record, cx),
        &|record, cx| cx.dispatch_action(record.window, super::super::CloseFolder),
        // A layout holds what is open, and not what waits.
        &|record, cx| {
            let workspace = record.workspace.upgrade().unwrap();
            cx.update_window(record.window, |_, window, cx| {
                workspace.update(cx, |ws, cx| ws.show_workspace_name(None, window, cx))
            })
            .unwrap();
            cx.run_until_parked();
            cx.simulate_input(record.window, "Writing");
            cx.simulate_keystrokes(record.window, "enter");
            cx.run_until_parked();
            // Saving it did not let the tab go.
            assert!(panes(&written()).concat().contains(&"Third.md".to_string()));
            let said = cx.update_window(record.window, |_, window, cx| {
                workspace.update(cx, |ws, cx| {
                    ws.load_workspace("Writing", window, cx);
                    ws.status_note.as_ref().unwrap().message().to_string()
                })
            });
            assert_eq!(said.unwrap(), "Workspace layout loaded");
        },
    ];
    for act in acts {
        three_tabs(&root, cx);
        std::fs::remove_file(root.join("Third.md")).unwrap();
        assert_eq!(told(cx).2, ["Note.md", "Third.md", "Second.md"]);
        let (_, saved) = a_run(act, cx);
        assert!(!panes(&saved).concat().contains(&"Third.md".to_string()));
    }
}

/// What a vault brings is offered once, also when a start brings the vault back.
#[gpui_kit::test]
fn a_start_remembers_what_it_has_offered(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    std::fs::create_dir(root.join(".obsidian")).unwrap();
    std::fs::write(root.join(".obsidian/app.json"), "{\"tabSize\":7}").unwrap();
    let settings = Settings {
        last_vault: Some(root.clone()),
        ..Default::default()
    };
    settings.save();
    let mut offered = || {
        let mut said = None;
        a_run(|record, cx| said = card(record, cx), cx);
        said
    };
    let said = offered().expect("the first start offers it");
    assert!(said.starts_with("This vault"), "{said}");
    let dismissed = Settings::load().vault_settings_import_dismissed;
    assert_eq!(dismissed, [root.to_string_lossy()]);
    assert_eq!(offered(), None);
}

/// A window opens a moment after it is asked for. What is asked for meanwhile
/// waits until then.
#[gpui_kit::test]
fn two_requests_in_a_row_open_nothing_twice(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Text.\n");
    let (_elsewhere, other) = vault("Other.\n");
    let mut settings = Settings::default();
    settings.window_sessions = [(1, &root), (2, &other)]
        .map(|(id, vault)| {
            let mut session = WindowSession::from_settings(id, &settings);
            session.last_vault = Some(vault.clone());
            session
        })
        .into();
    start(&settings, cx);
    cx.update(|cx| {
        for _ in 0..2 {
            let again = async |cx: &mut AsyncApp| open_paths_checked(Vec::new(), cx).await;
            crate::windows::in_turn(cx, again).detach();
        }
        crate::windows::in_turn(cx, async |cx| cx.update(quit)).detach();
    });
    cx.run_until_parked();
    assert_eq!(cx.read(records).len(), 2);
    let kept = Settings::load().window_sessions.into_iter();
    let kept: Vec<_> = kept.filter_map(|session| session.last_vault).collect();
    assert_eq!(kept, [root, other]);

    let windows = cx.read(|cx| cx.windows().len());
    cx.update(|cx| {
        for _ in 0..2 {
            crate::windows::open_settings(1, None, cx);
        }
    });
    cx.run_until_parked();
    assert_eq!(cx.read(|cx| cx.windows().len()), windows + 1);
    // Settings that come after their window has closed go with it.
    cx.update(|cx| crate::windows::open_settings(2, None, cx));
    let second = cx.read(records)[1].window;
    close(second, cx);
    assert_eq!(cx.read(|cx| cx.windows().len()), windows);
}
