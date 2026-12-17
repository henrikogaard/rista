//! Rows for the app's own menus: a mark, a name, and the shortcut of the
//! command the row stands for, lined up on the right.
use crate::hotkeys;
use gpui_kit::assets::IconName;
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::*;
use std::rc::Rc;

/// A row that runs `run` on `view` once the menu has closed and given the
/// keyboard back, so a dialog it opens keeps the focus.
pub(crate) fn menu_row<V: 'static>(
    view: &Entity<V>,
    icon: IconName,
    label: impl Into<SharedString>,
    run: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> PopupMenuItem {
    let view = view.downgrade();
    let run = Rc::new(run);
    PopupMenuItem::new(label)
        .icon(icon)
        .on_click(move |_, window, _| {
            let view = view.clone();
            let run = run.clone();
            window.on_next_frame(move |window, cx| {
                let _ = view.update(cx, |view, cx| run(view, window, cx));
            });
        })
}

pub(crate) trait MenuRowExt {
    /// Show the keys bound to a command. The row still runs its own handler.
    fn shortcut(self, command: &str) -> Self;
}

impl MenuRowExt for PopupMenuItem {
    fn shortcut(self, command: &str) -> Self {
        match hotkeys::action(command) {
            Some(action) => self.action(action),
            None => self,
        }
    }
}
