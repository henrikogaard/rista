//! Layout and control styles for the native workspace. Density is independent
//! of the reader's note size, interface size and palette choices.
use crate::accessibility::{ActionExt, IconButtonExt};
use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon, Sizable};
use gpui_kit::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    Comfortable,
    Spacious,
    #[default]
    #[serde(other)]
    Compact,
}

#[derive(Clone, Copy)]
pub struct Metrics {
    pub target: Pixels,
    pub row: Pixels,
    pub header: Pixels,
    pub gap: Pixels,
    pub inset: Pixels,
    pub margin: Pixels,
    pub caption: Pixels,
    pub label: Pixels,
    pub icon: Pixels,
}

impl Density {
    pub fn metrics(self, font: f32) -> Metrics {
        let step = match self {
            Self::Compact => 0.,
            Self::Comfortable => 4.,
            Self::Spacious => 8.,
        };
        Metrics {
            target: px(24. + step),
            row: px(28. + step),
            header: px(40. + step),
            gap: px(8. + step / 2.),
            inset: px(12. + step),
            margin: px(24. + step),
            caption: px((font - 2.).max(11.)),
            label: px((font - 1.).max(12.)),
            icon: px(14. + step / 2.),
        }
    }
}

impl Metrics {
    pub fn get(cx: &App) -> Self {
        let settings = &cx.global::<crate::windows::SharedPreferences>().settings;
        settings.density.metrics(settings.ui_font_size)
    }

    pub fn header(self) -> Div {
        h_flex()
            .w_full()
            .h(self.header)
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .px(self.inset)
            .gap(self.gap)
    }

    pub fn section(self, label: impl Into<SharedString>, cx: &App) -> Div {
        div()
            .min_w_0()
            .truncate()
            .text_size(self.label)
            .font_semibold()
            .text_color(cx.theme().muted_foreground)
            .child(label.into())
    }

    pub fn tool(
        self,
        id: impl Into<ElementId>,
        icon: IconName,
        label: impl Into<SharedString>,
    ) -> Button {
        Button::new(id)
            .ghost()
            // GPUI sizes a custom button's icon at three quarters of its side.
            .with_size(self.icon / 0.75)
            .icon(icon)
            .named_icon(label)
            .min_w(self.target)
            .min_h(self.target)
    }

    pub fn choice(self, button: Button, active: bool, cx: &App) -> Button {
        use gpui_kit::base::Selectable;
        use gpui_kit::prelude::FluentBuilder;
        button
            .min_h(self.target)
            .selected(active)
            .toggled(active)
            .when(active, |button| {
                button
                    .bg(cx.theme().muted)
                    .text_color(cx.theme().foreground)
                    .border_b_2()
                    .border_color(cx.theme().ring)
            })
    }

    /// Each navigation mark fits inside the page margin. Keep the same
    /// destination and accessible name in Live and Preview.
    pub fn outline_rail(
        self,
        headings: &[(usize, usize, String)],
        cx: &App,
        jump: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    ) -> Stateful<Div> {
        let theme = cx.theme().colors;
        v_flex()
            .id("outline-rail")
            .absolute()
            .right_0()
            .top(self.inset)
            .max_h(relative(0.85))
            .overflow_y_scroll()
            .children(headings.iter().take(24).map(|(line, level, label)| {
                let line = *line;
                let jump = jump.clone();
                let width = match level {
                    1 => px(10.),
                    2 => px(7.),
                    _ => px(4.),
                };
                h_flex()
                    .id(("heading", line))
                    .named_action(label.clone(), theme.ring)
                    .w(px(24.))
                    .h(self.target)
                    .flex_none()
                    .justify_end()
                    .pr(px(4.))
                    .items_center()
                    .cursor_pointer()
                    .rounded(cx.theme().radius)
                    .hover(move |style| style.bg(theme.muted))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        jump(line, window, cx)
                    })
                    .child(
                        div()
                            .w(width)
                            .h(px(2.))
                            .rounded_full()
                            .bg(theme.muted_foreground),
                    )
            }))
    }

    pub fn disclosure(
        self,
        id: &'static str,
        title: &'static str,
        count: usize,
        open: bool,
        cx: &App,
    ) -> Stateful<Div> {
        let theme = cx.theme().colors;
        h_flex()
            .id(id)
            .named_action(title, theme.ring)
            .aria_expanded(open)
            .w_full()
            .min_h(self.row)
            .px(self.gap)
            .gap(self.gap)
            .items_center()
            .rounded(cx.theme().radius)
            .cursor_pointer()
            .hover(move |style| style.bg(theme.muted))
            .child(
                Icon::new(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .with_size(self.icon)
                .text_color(theme.muted_foreground),
            )
            .child(self.section(title, cx).flex_1())
            .child(
                div()
                    .text_size(self.caption)
                    .text_color(theme.muted_foreground)
                    .child(count.to_string()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::Density;
    use gpui_kit::px;

    #[test]
    fn workspace_density_increases_space_without_resizing_type() {
        let metrics = [Density::default(), Density::Comfortable, Density::Spacious]
            .map(|density| density.metrics(13.));
        for pair in metrics.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            assert!(a.target >= px(24.) && a.target < b.target);
            assert!(a.row < b.row && a.header < b.header);
            assert!(a.margin < b.margin && a.inset < b.inset && a.gap < b.gap);
            assert_eq!(a.caption, b.caption);
            assert_eq!(a.label, b.label);
        }
        for ui in metrics {
            assert!(ui.icon < ui.target && ui.target < ui.row && ui.row < ui.header);
        }
    }
}
