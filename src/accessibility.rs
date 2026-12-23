//! Shared semantics for compact controls that don't display their full name.
use crate::workspace_design::TypeScale as _;
use gpui_kit::component::{button::Button, h_flex};
use gpui_kit::*;
use std::path::Path;

/// Pair editable paths with their basename. Read-only summaries also keep
/// the parent directories, so two folders with the same name remain distinct.
pub(crate) fn folder_label(label: &'static str, path: &Path, editable: bool, cx: &App) -> Div {
    use gpui_kit::component::{tooltip::Tooltip, ActiveTheme};

    let row = h_flex()
        .w_full()
        .gap_2()
        .child(div().flex_none().child(label));
    if path.as_os_str().is_empty() {
        return row;
    }
    let full = crate::native_path::desktop(path).display().to_string();
    let visible = if editable {
        crate::native_path::name(path)
    } else {
        crate::dialogs::shown_path(path, None)
    };
    row.child(
        div()
            .id(format!("folder-label-{label}"))
            .role(Role::Label)
            .aria_label(format!("{label} · {full}"))
            .min_w_0()
            .text_caption()
            .text_color(cx.theme().muted_foreground)
            .truncate()
            .text_ellipsis_start()
            .child(visible)
            .tooltip(move |window, cx| {
                // Constrain the text itself so even an unbroken path wraps.
                let full = full.clone();
                Tooltip::element(move |_, _| {
                    div()
                        .max_w(px(448.))
                        .whitespace_normal()
                        .child(full.clone())
                })
                .build(window, cx)
            }),
    )
}

pub trait IconButtonExt {
    fn named_icon(self, name: impl Into<SharedString>) -> Self;
}

impl IconButtonExt for Button {
    fn named_icon(self, name: impl Into<SharedString>) -> Self {
        let name = name.into();
        self.accessibility_label(name.clone())
            .tooltip(name)
            .min_w(px(24.))
            .min_h(px(24.))
    }
}

/// Keep custom click targets on the same Enter/Space and AXPress path as
/// their pointer action. Tab stops need a stable element id across frames.
pub trait ActionExt: StatefulInteractiveElement + Styled + Sized {
    fn named_action(self, label: impl Into<SharedString>, ring: Hsla) -> Self {
        self.role(Role::Button)
            .aria_label(label)
            .tab_index(0)
            .min_h(px(24.))
            .focus_visible(move |s| s.border_2().border_color(ring))
    }

    /// The ring of [`Self::named_action`] where it must not move anything. A
    /// border takes its width from what is inside it and the rows below.
    fn ring_inside(self, ring: Hsla) -> Self {
        self.focus_visible(move |s| {
            let line = BoxShadow::new(px(0.), px(0.), ring).spread_radius(px(2.));
            s.border_color(ring).shadow(vec![line.inset()])
        })
    }
}

impl<T: StatefulInteractiveElement + Styled> ActionExt for T {}

/// The ring of the choice that has the keyboard, in a segmented control. A
/// border takes room of its own, and the choices beside it would move. The
/// padding, none otherwise, gives the same room back.
pub(crate) fn segment_ring(ring: Hsla) -> impl Fn(StyleRefinement) -> StyleRefinement {
    move |style| style.border_2().border_color(ring).p(px(-2.))
}
