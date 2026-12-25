//! Layout and control styles for the native workspace. Density is independent
//! of the reader's note size, interface size and palette choices.
use crate::accessibility::{ActionExt, IconButtonExt, KeyboardStopExt as _};
use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, ActiveTheme, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder;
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

/// Two sizes for interface text. GPUI's `text_xs` and `text_sm` come out below
/// 10 and 12 pixels at Rísta's interface size; these follow the same setting
/// and stay readable.
pub(crate) trait TypeScale: Styled + Sized {
    /// Supporting text: counts, paths, dates and hints.
    fn text_caption(self) -> Self {
        self.text_size(rems(11. / 13.))
    }

    /// Ordinary interface text.
    fn text_label(self) -> Self {
        self.text_size(rems(12. / 13.))
    }

    /// Text read at length inside a panel, such as an agent's answer.
    fn text_prose(self) -> Self {
        self.text_size(rems(14. / 13.))
    }
}

impl<T: Styled> TypeScale for T {}

/// Text and the control it is about, at the end of the same line. The control
/// moves below when there is no room for both. Text that is a name asks for
/// one whole line, so it never breaks inside a word to make room. A sentence
/// may use several, and has a `flex_basis` for the narrowest it gets.
pub(crate) fn beside(text: Div, control: impl IntoElement) -> Div {
    h_flex()
        .w_full()
        .flex_wrap()
        .gap_2()
        .items_center()
        .justify_between()
        .child(text.flex_grow(1.).min_w_0().max_w_full())
        .child(
            div()
                .flex_none()
                .max_w_full()
                .child(control.keyboard_stop()),
        )
}

/// The part of the window inside its frame. On Linux `viewport_size` also
/// counts the shadow and the border that the window draws around itself.
pub(crate) fn content_bounds(window: &Window) -> Bounds<Pixels> {
    let shadow = gpui_kit::component::window_paddings(window);
    inside_frame(window.viewport_size(), shadow)
}

fn inside_frame(window: Size<Pixels>, shadow: Edges<Pixels>) -> Bounds<Pixels> {
    // A side with a shadow also has a border, one pixel wide.
    let edge = |shadow: Pixels| {
        if shadow > px(0.) {
            shadow + px(1.)
        } else {
            shadow
        }
    };
    let (left, top) = (edge(shadow.left), edge(shadow.top));
    let (right, bottom) = (edge(shadow.right), edge(shadow.bottom));
    Bounds::new(
        point(left, top),
        size(window.width - left - right, window.height - top - bottom),
    )
}

/// The widest a page's column gets: a folder, the Inbox, Maintenance.
pub(crate) const PAGE_WIDTH: f32 = 1060.;

/// The widest a list of rows gets. A row is read across like a line of a
/// note, so it is as wide as a note's column.
pub(crate) const READING_WIDTH: f32 = 720.;

/// A day as a reader says it: today, yesterday, or `3 Dec` / `3. des`,
/// with the year when it is another one.
pub(crate) fn day_label(
    day: chrono::NaiveDate,
    today: chrono::NaiveDate,
    language: crate::settings::Language,
) -> String {
    use chrono::Datelike as _;
    if day == today {
        return language.text("Today", "I dag").into();
    }
    if Some(day) == today.pred_opt() {
        return language.text("Yesterday", "I går").into();
    }
    if Some(day) == today.succ_opt() {
        return language.text("Tomorrow", "I morgen").into();
    }
    let month: String = crate::date_phrase::calendar_month(day, language)
        .chars()
        .take(3)
        .collect();
    let short = match language {
        crate::settings::Language::English => format!("{} {month}", day.day()),
        crate::settings::Language::Norwegian => format!("{}. {month}", day.day()),
    };
    if day.year() == today.year() {
        short
    } else {
        format!("{short} {}", day.year())
    }
}

/// [`day_label`] for the middle of a phrase: "due today", but "due 3 Dec".
pub(crate) fn day_in_phrase(
    day: chrono::NaiveDate,
    today: chrono::NaiveDate,
    language: crate::settings::Language,
) -> String {
    let label = day_label(day, today, language);
    if (day - today).num_days().abs() <= 1 {
        label.to_lowercase()
    } else {
        label
    }
}

/// How strongly the accent tints a fill that carries ordinary text.
pub(crate) const TINT: f32 = 0.14;

/// The outer square reserves a full pointer and focus target. Only the
/// centred mark participates in the line of text, in both Live and Preview.
pub(crate) fn task_checkbox(
    id: impl Into<ElementId>,
    checked: bool,
    interactive: bool,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let mark = div()
        .size(px(16.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .rounded(px(3.))
        .border_color(theme.muted_foreground)
        .when(checked, |mark| {
            mark.border_color(theme.primary).bg(theme.primary).child(
                Icon::new(IconName::Check)
                    .size_3()
                    .text_color(theme.primary_foreground),
            )
        });
    div()
        .id(id)
        .role(Role::CheckBox)
        .aria_toggled(checked.into())
        .size(px(24.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme.radius)
        .when(interactive, |target| {
            target
                .tab_index(0)
                .cursor_pointer()
                .hover(|s| s.bg(theme.muted_foreground.opacity(0.12)))
                .active(|s| s.bg(theme.muted_foreground.opacity(0.22)))
                .focus_visible(|s| s.border_2().border_color(theme.ring))
        })
        .child(mark)
}

/// A filter that is on, with a button that takes it off.
pub(crate) fn removable_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    remove: impl Into<SharedString>,
    cx: &App,
    on_remove: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let theme = cx.theme();
    h_flex()
        .flex_none()
        .items_center()
        .pl_2()
        .rounded(px(4.))
        .bg(theme.primary.opacity(TINT))
        .text_caption()
        .text_color(theme.foreground)
        .child(label.into())
        .child(
            div()
                .id(id)
                .named_action(remove, theme.ring)
                .flex()
                .items_center()
                .justify_center()
                .w(px(24.))
                .rounded(px(4.))
                .cursor_pointer()
                .text_color(theme.muted_foreground)
                .hover(|s| s.text_color(theme.danger))
                .child(Icon::new(IconName::X).size(px(10.)))
                .on_click(move |_, window, cx| on_remove(window, cx)),
        )
}

impl Metrics {
    pub fn get(cx: &App) -> Self {
        // WindowTheme installs the resolved vault values before each render.
        if let Some(window) = cx.try_global::<crate::theme::Snapshot>() {
            return window.metrics;
        }
        let settings = &cx.global::<crate::windows::SharedPreferences>().settings;
        settings.density.metrics(settings.ui_font_size)
    }

    pub fn title_height(self) -> Pixels {
        self.header - px(2.)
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

    /// Navigation follows the pane edges, independent of the writing column.
    /// Let tools wrap as a group before they run into the path.
    pub fn page_header(self) -> Div {
        h_flex()
            .w_full()
            .min_h(self.header)
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .justify_between()
            .px(self.inset)
            .py((self.header - self.target) / 2.)
            .gap_x(self.gap)
            .gap_y(px(6.))
    }

    /// The column of a page that is one list, such as Tasks. Its rows end
    /// where a line of a note would.
    pub fn list_column(self) -> Div {
        self.page_column()
            .max_w(px(READING_WIDTH) + self.margin * 2.)
    }

    /// The column a page's content sits in. The page centres it.
    pub fn page_column(self) -> Div {
        gpui_kit::component::v_flex()
            .w_full()
            .max_w(px(PAGE_WIDTH))
            .gap(self.inset)
            .px(self.margin)
            .pt(self.inset)
            .pb(self.margin)
    }

    /// A page's name with its mark, and a quiet note at the far end.
    pub fn page_title(
        self,
        icon: IconName,
        title: impl Into<SharedString>,
        note: impl Into<SharedString>,
        cx: &App,
    ) -> Div {
        let muted = cx.theme().muted_foreground;
        h_flex()
            .gap_3()
            .items_center()
            .child(Icon::new(icon).size_5().text_color(muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_2xl()
                    .font_semibold()
                    .child(title.into()),
            )
            .child(div().text_caption().text_color(muted).child(note.into()))
    }

    pub fn section(self, label: impl Into<SharedString>, cx: &App) -> Div {
        div()
            .min_w_0()
            .truncate()
            .text_size(self.label)
            .font_medium()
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

    /// Words beside that icon. The button itself has the size of body text.
    pub fn figure(self, words: impl Into<SharedString>) -> Div {
        let words = words.into();
        div()
            .debug_selector(|| format!("figure-{words}"))
            .text_size(self.caption)
            .child(words)
    }

    pub fn choice(self, button: Button, active: bool, cx: &App) -> Button {
        use gpui_kit::base::Selectable;
        button
            .min_h(self.target)
            .selected(active)
            .toggled(active)
            .when(active, |button| {
                button
                    .bg(cx.theme().muted_foreground.opacity(0.20))
                    .text_color(cx.theme().foreground)
                    .font_medium()
            })
    }

    // The scrolling dock already has a gutter. Keep its text and trailing
    // controls on the same two edges as the Inspector header in every density.
    pub fn panel_padding(self) -> Pixels {
        self.inset - self.gap
    }

    pub fn panel_heading(self, title: &'static str, count: usize, cx: &App) -> Div {
        h_flex()
            .w_full()
            .min_h(self.row)
            .px(self.panel_padding())
            .gap_1p5()
            .items_center()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(self.label)
                    .font_semibold()
                    .text_color(cx.theme().foreground)
                    .child(title),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(self.caption)
                    .text_color(cx.theme().muted_foreground)
                    .child(count.to_string()),
            )
    }

    pub fn disclosure(
        self,
        id: &'static str,
        title: &'static str,
        count: usize,
        open: bool,
        action: Option<Button>,
        cx: &App,
    ) -> Stateful<Div> {
        let theme = cx.theme().colors;
        self.panel_heading(title, count, cx)
            .id(id)
            .named_fold(title, open, cx)
            .min_h(self.row)
            .rounded(cx.theme().radius)
            .cursor_pointer()
            .hover(move |style| style.bg(theme.muted))
            .active(move |style| style.bg(theme.muted_foreground.opacity(0.2)))
            .children(action)
            .child(
                h_flex().w(self.target).flex_none().justify_center().child(
                    Icon::new(if open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .with_size(self.icon)
                    .text_color(theme.muted_foreground),
                ),
            )
    }
}

/// Where the search stands, in words: nothing before a query, then
/// "No results" or "3 of 12".
pub fn find_count(
    current: Option<usize>,
    total: usize,
    blank: bool,
    language: crate::settings::Language,
) -> String {
    match (blank, current) {
        (true, _) => String::new(),
        (false, Some(ix)) if total > 0 => language.pick(
            format!("{} of {total}", ix + 1),
            format!("{} av {total}", ix + 1),
        ),
        _ => language.text("No results", "Ingen treff").to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{find_count, inside_frame, Density};
    use crate::settings::Language;
    use gpui_kit::{point, px, size, Bounds, Edges};

    #[test]
    fn the_shadow_and_border_of_a_window_are_not_room_for_content() {
        let window = size(px(1280.), px(800.));
        let whole = Bounds::new(point(px(0.), px(0.)), window);
        assert_eq!(inside_frame(window, Edges::all(px(0.))), whole);
        // The numbers of an ordinary window on Linux, and of one that is
        // snapped to the left half of the screen.
        let mut shadow = Edges::all(px(20.));
        assert_eq!(
            inside_frame(window, shadow),
            Bounds::new(point(px(21.), px(21.)), size(px(1238.), px(758.)))
        );
        (shadow.top, shadow.bottom, shadow.left) = (px(0.), px(0.), px(0.));
        assert_eq!(
            inside_frame(window, shadow),
            Bounds::new(point(px(0.), px(0.)), size(px(1259.), px(800.)))
        );
    }

    #[test]
    fn find_says_where_it_stands_in_words() {
        let en = Language::English;
        assert_eq!(find_count(None, 0, true, en), "");
        assert_eq!(find_count(Some(0), 3, true, en), "");
        assert_eq!(find_count(None, 0, false, en), "No results");
        assert_eq!(find_count(Some(2), 12, false, en), "3 of 12");
        assert_eq!(find_count(Some(0), 1, false, Language::Norwegian), "1 av 1");
        assert_eq!(
            find_count(None, 0, false, Language::Norwegian),
            "Ingen treff"
        );
    }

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
