//! The Settings window of a workspace. It hangs on the workspace's record:
//! it is no session, never opens at launch and goes when its owner does.
use super::{free_part, in_turn, window_options, WindowManager};
use crate::app::Workspace;
use crate::settings_panel::{SettingsView, Target};
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;

const SIZE: Size<Pixels> = size(px(940.), px(700.));
const MIN_SIZE: Size<Pixels> = size(px(680.), px(440.));
/// How much of the display stays free for the note when Settings covers the
/// workspace.
const NOTE_WIDTH: f32 = 520.;
/// Far enough apart that the title bars of two Settings windows both show.
const STEP: f32 = 28.;

#[derive(Clone)]
pub(crate) struct SettingsWindow {
    pub(crate) window: AnyWindowHandle,
    pub(crate) view: WeakEntity<SettingsView>,
    /// It was in front when it closed, so its workspace comes forward.
    pub(crate) hand_back: bool,
}

/// Show the Settings of a workspace, on `target` when there is one. Asked for
/// twice in a row, they still open once.
pub(crate) fn open_settings(id: u64, target: Option<Target>, cx: &mut App) {
    in_turn(cx, async move |cx| {
        let by_key = cx.update(|cx| by_key(id, cx));
        let Some(opening) = cx.update(|cx| show_settings(id, target, by_key, cx)) else {
            return;
        };
        let opened = opening.await;
        cx.update(|cx| match opened {
            Ok((window, view)) => {
                // The workspace can have closed in the meantime.
                let owned = cx.global::<WindowManager>().settings_window(id).is_some();
                let _ = window.update(cx, |_, window, cx| {
                    if owned {
                        window.activate_window();
                        if by_key {
                            shown_by_key(&view.downgrade(), window, cx);
                        }
                    } else {
                        window.remove_window();
                    }
                });
            }
            Err(error) => {
                eprintln!("Rísta could not open the Settings window: {error:#}");
                let records = &cx.global::<WindowManager>().records;
                let Some(record) = records.iter().find(|record| record.id == id).cloned() else {
                    return;
                };
                let _ = record.workspace.update(cx, |workspace, cx| {
                    workspace.note_problem(
                        workspace.tr(
                            "Could not create a new window.",
                            "Kunne ikke opprette et nytt vindu.",
                        ),
                        cx,
                    );
                });
            }
        });
    })
    .detach();
}

/// Whether a key asked for the Settings of a workspace.
fn by_key(id: u64, cx: &mut App) -> bool {
    let records = &cx.global::<WindowManager>().records;
    let window = records.iter().find(|record| record.id == id);
    window.map(|record| record.window).is_some_and(|window| {
        let keyboard = window.update(cx, |_, window, _| window.last_input_was_keyboard());
        keyboard.unwrap_or_default()
    })
}

fn shown_by_key(view: &WeakEntity<SettingsView>, window: &mut Window, cx: &mut App) {
    show_ring(window, cx);
    let _ = view.update(cx, |view, cx| {
        view.by_key = true;
        cx.notify();
    });
}

/// A window goes by its own last input for whether to show the ring, and a new
/// one starts as if that was the pointer. A key that is none makes up for it.
pub(crate) fn show_ring(window: &mut Window, cx: &mut App) {
    if !window.last_input_was_keyboard() {
        let none = KeyDownEvent {
            keystroke: Keystroke::default(),
            is_held: false,
            prefer_character_input: false,
        };
        window.dispatch_event(PlatformInput::KeyDown(none), cx);
    }
}

type Opening = Task<Result<(AnyWindowHandle, Entity<SettingsView>)>>;

/// Bring the open Settings forward, or give the new window that is on its way.
/// Its pages read the workspace as they draw.
fn show_settings(id: u64, target: Option<Target>, by_key: bool, cx: &mut App) -> Option<Opening> {
    let record = cx
        .global::<WindowManager>()
        .records
        .iter()
        .find(|record| record.id == id)
        .cloned()?;
    let workspace = record.workspace.upgrade()?;
    if let Some(open) = record.settings {
        let _ = open.window.update(cx, |_, window, cx| {
            // A dialog keeps the page it belongs to. Whoever asks for another
            // page sees the question first and can ask again.
            if !window.has_active_dialog(cx) {
                let _ = open
                    .view
                    .update(cx, |view, cx| view.reopen(target, window, cx));
                if by_key {
                    shown_by_key(&open.view, window, cx);
                }
            }
            window.activate_window();
        });
        return None;
    }

    let (owner, display) = record
        .window
        .update(cx, |_, window, cx| (window.bounds(), window.display(cx)))
        .ok()?;
    let display = display.or_else(|| cx.primary_display());
    // Bounds count from a corner of their own display on macOS, so they mean
    // nothing without it.
    let last = cx
        .global::<WindowManager>()
        .settings_bounds
        .and_then(|(id, bounds)| Some((cx.find_display(id)?, bounds)))
        .filter(|(display, bounds)| fits(*bounds, display.visible_bounds()));
    let (display, last) = match last {
        Some((display, bounds)) => (Some(display), Some(bounds)),
        None => (display, None),
    };
    let bounds = match &display {
        Some(display) => {
            // A window the person has put somewhere may be behind the panel.
            // Wayland, where there is no first display, sees to that itself.
            let visible = if last.is_some() || cx.primary_display().is_none() {
                display.visible_bounds()
            } else {
                free_part(display.as_ref())
            };
            let taken = others(id, display.id(), cx);
            step_clear(
                place(owner, visible, last, SIZE, MIN_SIZE),
                &taken,
                visible,
                MIN_SIZE,
            )
        }
        None => Bounds::centered(None, SIZE, cx),
    };
    let mut options = window_options(WindowBounds::Windowed(bounds), MIN_SIZE, cx);
    options.display_id = display.map(|display| display.id());

    Some(gpui_kit::open_window(options, cx, move |window, cx| {
        let settings = workspace.read(cx).settings().clone();
        let view = cx.new(|cx| SettingsView::new(workspace.downgrade(), &settings, window, cx));
        // The first draw looks its palette up by this record.
        set_settings(
            id,
            Some(SettingsWindow {
                window: window.window_handle(),
                view: view.downgrade(),
                hand_back: false,
            }),
            cx,
        );
        view.update(cx, |view, cx| view.open(target, &settings, window, cx));
        let closing = view.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            if !cx.global::<WindowManager>().quitting {
                let _ = closing.update(cx, |view, cx| view.prepare_to_close(window, cx));
            }
            true
        });
        view
    }))
}

fn set_settings(id: u64, settings: Option<SettingsWindow>, cx: &mut App) {
    let records = &mut cx.global_mut::<WindowManager>().records;
    if let Some(record) = records.iter_mut().find(|record| record.id == id) {
        record.settings = settings;
    }
}

/// Settings are about to close through their own controls.
pub(crate) fn leave_settings(window: &Window, cx: &mut App) {
    let (id, active) = (window.window_handle(), window.is_window_active());
    for record in &mut cx.global_mut::<WindowManager>().records {
        if let Some(settings) = record.settings.as_mut().filter(|open| open.window == id) {
            settings.hand_back = active;
        }
    }
}

/// Where the Settings of the other workspaces are on a display.
fn others(id: u64, display: DisplayId, cx: &mut App) -> Vec<Bounds<Pixels>> {
    let windows = cx
        .global::<WindowManager>()
        .records
        .iter()
        .filter(|record| record.id != id)
        .filter_map(|record| record.settings.as_ref().map(|settings| settings.window))
        .collect::<Vec<_>>();
    windows
        .into_iter()
        .filter_map(|window| {
            window
                .update(cx, |_, window, cx| {
                    let on = window.display(cx).map(|display| display.id());
                    (on == Some(display)).then(|| window.bounds())
                })
                .ok()
                .flatten()
        })
        .collect()
}

/// The window a workspace is in.
pub(crate) fn workspace_window(
    workspace: &WeakEntity<Workspace>,
    cx: &App,
) -> Option<AnyWindowHandle> {
    cx.global::<WindowManager>()
        .records
        .iter()
        .find(|record| record.workspace == *workspace)
        .map(|record| record.window)
}

/// Run `f` on a workspace with the window it is in. A page of Settings holds
/// its own window, and an editor changed through that one loses its place.
/// `None` when the caller already holds the workspace's window.
pub(crate) fn in_workspace<R>(
    workspace: &WeakEntity<Workspace>,
    cx: &mut App,
    f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
) -> Option<R> {
    workspace_window(workspace, cx)?
        .update(cx, |_, window, cx| {
            workspace.update(cx, |workspace, cx| f(workspace, window, cx))
        })
        .ok()?
        .ok()
}

/// A window on a display with every edge in reach.
fn fits(bounds: Bounds<Pixels>, visible: Bounds<Pixels>) -> bool {
    // Scaled displays round the edges.
    let slack = px(1.);
    bounds.left() >= visible.left() - slack
        && bounds.top() >= visible.top() - slack
        && bounds.right() <= visible.right() + slack
        && bounds.bottom() <= visible.bottom() + slack
}

/// Where Settings opens: where it was, else beside its workspace, else over
/// the right of it with some of the note in view. The workspace never moves.
fn place(
    owner: Bounds<Pixels>,
    visible: Bounds<Pixels>,
    last: Option<Bounds<Pixels>>,
    size: Size<Pixels>,
    min: Size<Pixels>,
) -> Bounds<Pixels> {
    if let Some(last) = last.filter(|last| fits(*last, visible)) {
        return last;
    }
    let (right, left) = (
        visible.right() - owner.right(),
        owner.left() - visible.left(),
    );
    let (x, width) = if right >= min.width {
        (owner.right(), right.min(size.width))
    } else if left >= min.width {
        let width = left.min(size.width);
        (owner.left() - width, width)
    } else {
        let width = (visible.size.width - px(NOTE_WIDTH))
            .min(size.width)
            .max(min.width)
            .min(visible.size.width);
        (visible.right() - width, width)
    };
    let height = size.height.min(visible.size.height);
    let y = owner
        .top()
        .min(visible.bottom() - height)
        .max(visible.top());
    Bounds::new(point(x, y), gpui_kit::size(width, height))
}

/// Move away from windows already in this place, so each title bar shows.
fn step_clear(
    mut bounds: Bounds<Pixels>,
    taken: &[Bounds<Pixels>],
    visible: Bounds<Pixels>,
    min: Size<Pixels>,
) -> Bounds<Pixels> {
    let step = px(STEP);
    let covers = |bounds: &Bounds<Pixels>| {
        taken.iter().any(|other| {
            (other.left() - bounds.left()).abs() < step && (other.top() - bounds.top()).abs() < step
        })
    };
    let steps = taken.len() as f32;
    let (right, left) = (
        bounds.right() + step * steps <= visible.right(),
        bounds.left() - step * steps >= visible.left(),
    );
    let dx = if right || !left { step } else { -step };
    let dy = if bounds.top() + step * steps + min.height <= visible.bottom() {
        step
    } else {
        -step
    };
    for _ in taken {
        if !covers(&bounds) {
            break;
        }
        bounds.origin.x += dx;
        bounds.origin.y += dy;
    }
    // A window as large as the display gives way at its far edges.
    // It gets no smaller than its smallest size.
    let room = visible.bottom_right() - bounds.origin;
    bounds.size = bounds.size.min(&size(room.x, room.y)).max(&min);
    bounds
}

#[cfg(test)]
mod tests {
    use super::{fits, place, step_clear, MIN_SIZE, SIZE};
    use gpui_kit::{point, px, size, Bounds, Pixels};

    fn at(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    fn put(owner: Bounds<Pixels>, visible: Bounds<Pixels>) -> Bounds<Pixels> {
        place(owner, visible, None, SIZE, MIN_SIZE)
    }

    #[test]
    fn settings_open_beside_the_workspace_when_there_is_room() {
        let display = at(0., 25., 2560., 1400.);
        assert_eq!(
            put(at(100., 60., 1280., 800.), display),
            at(1380., 60., 940., 700.)
        );
        // Less than the full width is still beside the note.
        assert_eq!(
            put(at(500., 60., 1280., 800.), display),
            at(1780., 60., 780., 700.)
        );
        assert_eq!(
            put(at(1200., 60., 1280., 800.), display),
            at(260., 60., 940., 700.)
        );
        assert_eq!(
            put(at(700., 60., 1280., 800.), display),
            at(0., 60., 700., 700.)
        );
    }

    #[test]
    fn settings_cover_the_right_of_a_wide_workspace_and_leave_some_note() {
        // A maximised workspace on a laptop.
        let display = at(0., 25., 1440., 875.);
        assert_eq!(put(display, display), at(520., 25., 920., 700.));
        // A small display gets the smallest window, a large one the full size.
        let small = at(0., 25., 1100., 680.);
        assert_eq!(put(small, small), at(420., 25., 680., 680.));
        let large = at(0., 0., 1920., 1080.);
        assert_eq!(
            put(at(300., 200., 1280., 800.), large),
            at(980., 200., 940., 700.)
        );
    }

    /// 1280 × 800 at 150 and 200 %, under the panel of Linux.
    #[test]
    fn settings_are_never_smaller_than_their_smallest_size() {
        for (display, expected) in [
            (at(0., 48., 853., 485.), at(173., 48., 680., 485.)),
            (at(0., 48., 640., 352.), at(0., 48., 680., 440.)),
        ] {
            let open = put(at(0., 48., 720., 480.), display);
            assert_eq!(step_clear(open, &[], display, MIN_SIZE), expected);
        }
    }

    #[test]
    fn settings_stay_on_the_display_of_a_low_workspace() {
        let display = at(-1920., 0., 1920., 1080.);
        assert_eq!(
            put(at(-1900., 900., 900., 800.), display),
            at(-1000., 380., 940., 700.)
        );
        assert_eq!(
            put(at(-1900., -300., 900., 800.), display),
            at(-1000., 0., 940., 700.)
        );
    }

    #[test]
    fn settings_return_to_their_last_place_while_it_is_in_reach() {
        let display = at(0., 25., 2560., 1400.);
        let owner = at(100., 60., 1280., 800.);
        let last = at(900., 300., 800., 620.);
        let put = |last| place(owner, display, Some(last), SIZE, MIN_SIZE);
        assert_eq!(put(last), last);
        let edge = at(1760., 725., 800., 700.);
        assert!(fits(edge, display));
        assert_eq!(put(edge), edge);
        // The display got smaller, or the title bar went under the menu bar.
        let beside = at(1380., 60., 940., 700.);
        assert_eq!(put(at(1900., 300., 800., 620.)), beside);
        assert_eq!(put(at(900., 0., 800., 620.)), beside);
    }

    #[test]
    fn a_second_settings_window_leaves_both_title_bars_in_view() {
        let display = at(0., 25., 1440., 875.);
        let first = at(100., 25., 920., 700.);
        let clear = |bounds, taken: &[_]| step_clear(bounds, taken, display, MIN_SIZE);
        assert_eq!(clear(first, &[]), first);
        assert_eq!(clear(first, &[at(600., 25., 700., 700.)]), first);
        let second = clear(first, &[first]);
        assert_eq!(second, at(128., 53., 920., 700.));
        let third = clear(first, &[first, second]);
        assert_eq!(third, at(156., 81., 920., 700.));

        // Against the right edge it steps back over the note, and it gives
        // up height before it leaves the display.
        let edge = at(520., 200., 920., 700.);
        let second = clear(edge, &[edge]);
        assert_eq!(second, at(492., 228., 920., 672.));
        assert!(fits(second, display));
        let low = at(520., 440., 920., 440.);
        let second = clear(low, &[low]);
        assert_eq!(second, at(492., 412., 920., 440.));

        // As wide as the display, there is no room on either side.
        let full = at(0., 25., 1440., 700.);
        let second = clear(full, &[full]);
        assert_eq!(second, at(28., 53., 1412., 700.));
        let third = clear(full, &[full, second]);
        assert_eq!(third, at(56., 81., 1384., 700.));
        assert!(fits(third, display));
    }
}
