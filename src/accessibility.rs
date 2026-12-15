//! Shared semantics for compact controls that don't display their full name.
use crate::settings::Language;
use crate::workspace_design::Metrics;
use gpui_kit::assets;
use gpui_kit::base::StyledExt;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    dialog::{Dialog, DialogClose},
    h_flex, Sizable,
};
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
    let full = path.display().to_string();
    let visible = if editable {
        path.file_name().unwrap_or(path.as_os_str())
    } else {
        path.as_os_str()
    };
    row.child(
        div()
            .id(format!("folder-label-{label}"))
            .role(Role::Label)
            .aria_label(format!("{label} · {full}"))
            .min_w_0()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .truncate()
            .text_ellipsis_start()
            .child(visible.to_string_lossy().into_owned())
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
}

impl<T: StatefulInteractiveElement + Styled> ActionExt for T {}

/// Preserve the standard dialog cancel action while localizing its name.
pub trait DialogExt {
    fn named_dialog(self, title: impl Into<SharedString>, language: Language) -> Self;
}

impl DialogExt for Dialog {
    fn named_dialog(self, title: impl Into<SharedString>, language: Language) -> Self {
        self.close_button(false).title(DialogHeading {
            title: title.into(),
            language,
        })
    }
}

#[derive(IntoElement)]
struct DialogHeading {
    title: SharedString,
    language: Language,
}

impl RenderOnce for DialogHeading {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let ui = Metrics::get(cx);
        h_flex()
            .w_full()
            .min_h(ui.row)
            .gap(ui.gap)
            .items_center()
            .justify_between()
            .child(
                div()
                    .id("dialog-heading")
                    .role(Role::Heading)
                    .aria_label(self.title.clone())
                    .flex_1()
                    .min_w_0()
                    .text_size(ui.label + px(2.))
                    .font_semibold()
                    .child(self.title),
            )
            .child(
                div()
                    .size(ui.target)
                    .flex_shrink_0()
                    .child(DialogClose::new().trigger(|button| {
                        button
                            .ghost()
                            .small()
                            .icon(assets::IconName::Close)
                            .named_icon(self.language.text("Close", "Lukk"))
                            .size(ui.target)
                    })),
            )
    }
}
