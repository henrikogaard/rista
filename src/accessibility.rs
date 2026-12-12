//! Shared semantics for compact controls that don't display their full name.
use crate::settings::Language;
use gpui_kit::assets;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    dialog::{Dialog, DialogClose},
    h_flex, Sizable,
};
use gpui_kit::*;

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
}

impl<T: StatefulInteractiveElement + Styled> ActionExt for T {}

/// Preserve the standard dialog cancel action while localizing its name.
pub trait DialogExt {
    fn named_dialog(self, title: impl Into<SharedString>, language: Language) -> Self;
}

impl DialogExt for Dialog {
    fn named_dialog(self, title: impl Into<SharedString>, language: Language) -> Self {
        let title = title.into();
        self.close_button(false).title(
            h_flex()
                .w_full()
                .justify_between()
                .child(
                    div()
                        .id("dialog-heading")
                        .role(Role::Heading)
                        .aria_label(title.clone())
                        .child(title),
                )
                .child(
                    div()
                        .size(px(26.))
                        .flex_shrink_0()
                        .child(DialogClose::new().trigger(|button| {
                            button
                                .ghost()
                                .small()
                                .icon(assets::IconName::Close)
                                .named_icon(language.text("Close", "Lukk"))
                        })),
                ),
        )
    }
}
