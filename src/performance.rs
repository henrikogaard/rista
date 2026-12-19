//! Opt-in GPUI checks for scripts/dev/performance.py. All writes go to its fresh profile.
use super::Workspace;
use crate::search_service::SearchOptions;
use gpui_kit::*;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.
}

pub(super) fn metric(name: &str, start: Instant) {
    println!("PERF {name} {:.3}", ms(start.elapsed()));
}

/// How many keys are typed and how many times the wheel turns. Enough for
/// a 95th percentile that one slow frame does not decide.
const REPEATS: usize = 40;

pub(super) fn start(ws: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Ok(count) = std::env::var("RISTA_PERF_NOTES") else {
        return;
    };
    let count: usize = count.parse().unwrap();
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let root = home.join("Synthetic");
    assert_eq!(ws.vault.read(cx).root.as_ref(), Some(&root));
    assert!(crate::settings::config_path().starts_with(&home));
    assert_eq!(
        std::fs::read_to_string(home.join("fixture")).unwrap(),
        count.to_string()
    );
    let workspace = cx.entity();
    cx.spawn_in(window, async move |_, cx| {
        run(workspace, root, count, cx).await;
        println!("PERF done");
        cx.update(|_, cx| cx.defer(crate::windows::quit)).unwrap();
    })
    .detach();
}

// GPUI drains next-frame callbacks just before draw/present. A nested callback
// therefore includes a complete frame opportunity, even on a busy UI thread.
async fn frame(cx: &mut AsyncWindowContext) {
    let (tx, rx) = smol::channel::bounded(1);
    cx.on_next_frame(move |window, _| {
        window.on_next_frame(move |_, _| tx.try_send(()).unwrap());
    });
    rx.recv().await.unwrap();
}

/// Waits for the next frame and returns what its layout and paint took.
/// GPUI runs these callbacks where it is about to draw, and does not draw a
/// window again that is already clean, so the draw here is that frame's own
/// and has no wait for the display in it.
async fn drawn(cx: &mut AsyncWindowContext) -> Duration {
    let (tx, rx) = smol::channel::bounded(1);
    cx.on_next_frame(move |window, cx| {
        let start = Instant::now();
        window.draw(cx).clear(cx);
        tx.try_send(start.elapsed()).unwrap();
    });
    rx.recv().await.unwrap()
}

/// One interaction, timed three ways. `<label>_handle` is the dispatch and
/// all it runs before it returns. `<label>_frame` is the layout and paint of
/// the frame that follows. `<label>` runs until that frame has been shown:
/// it waits for the display twice, so it follows the refresh rate and says
/// little about the work.
async fn act<R>(
    label: &str,
    cx: &mut AsyncWindowContext,
    step: impl FnOnce(&mut Window, &mut App) -> R,
) -> R {
    let start = Instant::now();
    let result = cx.update(step).unwrap();
    let handled = start.elapsed();
    let painted = drawn(cx).await;
    let (tx, rx) = smol::channel::bounded(1);
    cx.on_next_frame(move |_, _| tx.try_send(()).unwrap());
    rx.recv().await.unwrap();
    metric(label, start);
    println!("PERF {label}_handle {:.3}", ms(handled));
    println!("PERF {label}_frame {:.3}", ms(painted));
    result
}

async fn open(ws: &Entity<Workspace>, path: &Path, label: &str, cx: &mut AsyncWindowContext) {
    act(label, cx, |window, cx| {
        ws.update(cx, |ws, cx| ws.open_document(path.to_owned(), window, cx));
    })
    .await;
    cx.update(|_, cx| assert_eq!(ws.read(cx).active_document_path(cx).as_deref(), Some(path)))
        .unwrap();
}

async fn key(key: &str, label: &str, cx: &mut AsyncWindowContext) {
    act(label, cx, |window, cx| {
        assert!(window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx))
    })
    .await;
}

fn note(root: &Path, i: usize) -> PathBuf {
    root.join(format!("Group{:02}/N{i:05}.md", i % 20))
}

async fn run(ws: Entity<Workspace>, root: PathBuf, count: usize, cx: &mut AsyncWindowContext) {
    frame(cx).await;
    crate::startup_phase("frame");
    println!("PERF ready");
    let hub = root.join("Hub.md");
    let long = root.join("Long.md");
    let original = std::fs::read_to_string(&long).unwrap();
    let (vault, service, paths) = cx
        .update(|_, cx| {
            let ws = ws.read(cx);
            let v = ws.vault.read(cx);
            assert_eq!(v.notes.len(), count + 3);
            assert_eq!(v.tasks.len(), count);
            assert_eq!(v.aliases.len(), count);
            assert_eq!(v.resolve_wikilink("Station 42"), Some(note(&root, 42)));
            assert!(v.tags.contains(&("field".into(), count)));
            (
                ws.vault.clone(),
                ws.search_service(),
                v.explorer_path_snapshot(),
            )
        })
        .unwrap();
    let backlinks = |cx: &mut AsyncWindowContext, changed: usize| {
        let start = Instant::now();
        let mut actual = cx
            .update(|_, cx| vault.read(cx).backlinks_to(&hub))
            .unwrap();
        metric("backlinks", start);
        actual.sort();
        let mut expected: Vec<_> = (changed..count)
            .step_by(10)
            .map(|i| note(&root, i))
            .collect();
        expected.sort();
        assert_eq!(actual, expected);
    };
    backlinks(cx, 0);
    let search = async |label: &str, first: usize| {
        let search_root = root.clone();
        let paths = paths.clone();
        let service = service.clone();
        let start = Instant::now();
        let response = smol::unblock(move || {
            service
                .search(
                    &search_root,
                    &paths,
                    "tag:field northernneedle",
                    SearchOptions {
                        limit: count,
                        ..Default::default()
                    },
                )
                .unwrap()
        })
        .await;
        metric(label, start);
        assert_eq!(response.total, (count - first) / 20);
        let mut hits: Vec<_> = response.results.into_iter().map(|r| r.path).collect();
        hits.sort();
        assert_eq!(
            hits,
            (first..count)
                .step_by(20)
                .map(|i| note(&root, i))
                .collect::<Vec<_>>()
        );
    };
    search("search_cold", 0).await;
    search("search_warm", 0).await;

    for _ in 0..3 {
        let start = Instant::now();
        let parsed = crate::live_editor::parse_live_document(&original);
        metric("live_parse", start);
        assert_eq!(parsed.blocks.len(), 257);
        assert_eq!(parsed.blocks.last().unwrap().start_line, 513);
    }

    open(&ws, &hub, "open_short", cx).await;
    open(&ws, &long, "open_long", cx).await;
    for _ in 0..3 {
        open(&ws, &hub, "switch_short", cx).await;
        open(&ws, &long, "switch_long", cx).await;
    }
    let (live, doc) = cx
        .update(|window, cx| {
            let ws = ws.read(cx);
            let tab = &ws.docs[ws.active.unwrap()];
            let live = tab.live.clone().unwrap();
            let doc = tab.entity.clone();
            live.update(cx, |editor, cx| editor.focus_block_for_line(0, window, cx));
            (live, doc)
        })
        .unwrap();
    frame(cx).await;
    for _ in 0..REPEATS {
        key("x", "typing", cx).await;
    }
    let edited = format!("{}{original}", "x".repeat(REPEATS));
    cx.update(|_, cx| {
        let doc = doc.read(cx);
        assert!(doc.dirty);
        assert_eq!(doc.editor.read(cx).value().to_string(), edited);
    })
    .unwrap();
    key("cmd-s", "save", cx).await;
    assert_eq!(std::fs::read_to_string(&long).unwrap(), edited);

    for _ in 0..REPEATS {
        let before = act("scroll", cx, |window, cx| {
            let before = live.read(cx).scroll_y();
            window.dispatch_event(
                PlatformInput::ScrollWheel(ScrollWheelEvent {
                    position: window.viewport_size().center(),
                    delta: ScrollDelta::Pixels(point(px(0.), px(-160.))),
                    ..Default::default()
                }),
                cx,
            );
            before
        })
        .await;
        cx.update(|_, cx| assert!(live.read(cx).scroll_y() < before))
            .unwrap();
    }

    // Let the save's own notifications drain before triggering real filesystem events.
    smol::Timer::after(Duration::from_secs(1)).await;
    let start = Instant::now();
    println!("PERF burst");
    open(&ws, &hub, "switch_during_burst", cx).await;
    loop {
        frame(cx).await;
        if cx
            .update(|_, cx| vault.read(cx).tags.contains(&("burst".into(), 20)))
            .unwrap()
        {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "missed watcher burst"
        );
    }
    metric("watcher", start);
    backlinks(cx, 20);
    search("search_after_burst", 20).await;
    let start = Instant::now();
    println!("PERF edit");
    loop {
        frame(cx).await;
        if cx
            .update(|_, cx| {
                let doc = ws.read(cx).active_doc().unwrap().read(cx);
                assert!(!doc.dirty && !doc.conflict);
                doc.editor.read(cx).value() == "External change\n"
            })
            .unwrap()
        {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "missed external edit"
        );
    }
    metric("external", start);

    open(&ws, &root.join("Stations.base"), "base_cold", cx).await;
    let base = cx
        .update(|_, cx| {
            let ws = ws.read(cx);
            ws.docs[ws.active.unwrap()].base.clone().unwrap()
        })
        .unwrap();
    for (name, first) in [("Latest", count - 1), ("First", 0)] {
        if name == "First" {
            act("base_warm", cx, |_, cx| {
                base.update(cx, |base, cx| base.select_view_by_name(name, cx))
            })
            .await;
        }
        cx.update(|_, cx| {
            let rows = base.read(cx).rendered_paths();
            assert_eq!(rows.len(), 10);
            for (ix, path) in rows.iter().enumerate() {
                let i = if first == 0 { ix * 2 } else { first - ix * 2 };
                assert_eq!(**path, note(&root, i));
            }
        })
        .unwrap();
    }
    smol::Timer::after(Duration::from_secs(1)).await;
    println!("PERF steady");
    smol::Timer::after(Duration::from_millis(300)).await;
}
