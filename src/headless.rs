//! Windows for tests: what `main` installs, on GPUI's headless platform.
//! Nothing opens on screen, and settings go to the test's own folder.
use crate::settings::Settings;
use crate::windows::{self, WindowManager, WindowRecord};
use gpui_kit::{
    div, AnyWindowHandle, App, AppContext, Context, IntoElement, Render, TestAppContext, Window,
    WindowOptions,
};
use std::path::Path;

/// The app before its first window, with `settings` as the saved ones.
pub(crate) fn start(settings: &Settings, cx: &mut TestAppContext) {
    // Timers and scans wake the app from their own threads.
    cx.executor().allow_parking();
    settings.save();
    cx.update(crate::install);
    // A dialog that slides in moves away from a click on a slow machine.
    cx.update(|cx| cx.set_reduce_motion(true));
}

/// A workspace window on `vault` with `note` in front.
pub(crate) fn open_note(vault: &Path, note: &str, cx: &mut TestAppContext) -> WindowRecord {
    let paths = vec![vault.to_path_buf(), vault.join(note)];
    let record = cx
        .update(|cx| windows::open_new_window(paths, cx))
        .expect("the workspace opens headlessly");
    cx.run_until_parked();
    record
}

/// The Settings window of a workspace, in front of it.
pub(crate) fn open_settings(id: u64, cx: &mut TestAppContext) -> AnyWindowHandle {
    cx.update(|cx| windows::open_settings(id, None, cx));
    cx.run_until_parked();
    cx.read(|cx| {
        let manager = cx.global::<WindowManager>();
        manager.settings_window(id).map(|settings| settings.window)
    })
    .expect("Settings open headlessly")
}

struct Reader(Box<dyn Fn(&App)>);

impl Render for Reader {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.0)(cx);
        div()
    }
}

/// A second window whose content reads other entities as it draws, as a page
/// of preferences reads its workspace.
pub(crate) fn open_reader(
    read: impl Fn(&App) + 'static,
    cx: &mut TestAppContext,
) -> AnyWindowHandle {
    let (window, _) = cx
        .update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                cx.new(|_| Reader(Box::new(read)))
            })
        })
        .expect("the second window opens headlessly");
    cx.run_until_parked();
    window
}

/// Close a window the way its own close routine does.
pub(crate) fn close(window: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, _| window.remove_window())
        .expect("the window was open");
    cx.run_until_parked();
}
