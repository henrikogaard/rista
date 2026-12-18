//! The view tabs of a database in a narrow pane: the tabs that fit stay in
//! the strip, the rest go under a menu beside it.

use super::*;

/// The room between two tabs.
const GAP: f32 = 4.;
/// The room the menu of the remaining views takes.
const MORE: f32 = 64.;

/// How wide a tab is drawn: its icon, its name and the padding around them.
/// A little generous, so a tab is never cut off by a narrow letter count.
pub(super) fn tab_width(name: &str) -> f32 {
    28. + 5.6 * name.chars().count() as f32
}

/// The room the strip has in a toolbar `width` wide, beside the search
/// field, the buttons right of it and the button that adds a view.
pub(super) fn strip_room(width: f32, filter: bool, add_view: bool) -> f32 {
    if width <= 0. {
        // Not measured yet: every tab shows.
        return f32::INFINITY;
    }
    // The longer of the two languages' labels.
    let tools = 150. + 8. + 84. + if filter { 66. } else { 0. };
    let add = if add_view { 66. } else { 0. };
    width - 24. - 8. - tools - add
}

/// The tabs that stay in the strip: all of them when they fit, otherwise
/// the view on show and as many of the first ones as fit beside it.
pub(super) fn tabs_in_strip(widths: &[f32], selected: usize, room: f32) -> Vec<usize> {
    let all = widths.iter().sum::<f32>() + GAP * widths.len().saturating_sub(1) as f32;
    if all <= room {
        return (0..widths.len()).collect();
    }
    let mut left = room - MORE - widths.get(selected).copied().unwrap_or(0.);
    let mut shown = Vec::new();
    for (ix, width) in widths.iter().enumerate() {
        if ix == selected {
            continue;
        }
        if left < width + GAP {
            break;
        }
        left -= width + GAP;
        shown.push(ix);
    }
    if selected < widths.len() {
        shown.push(selected);
    }
    shown.sort_unstable();
    shown
}

/// The menu of the views that did not fit in the strip.
pub(super) fn more_views(
    this: &Entity<BaseView>,
    hidden: Vec<(usize, String, Option<String>)>,
    lang: Language,
) -> impl IntoElement {
    let this = this.clone();
    Button::new("base-more-views")
        .ghost()
        .small()
        .icon(assets::IconName::ChevronDown)
        .label(lang.pick(
            format!("{} more", hidden.len()),
            format!("{} til", hidden.len()),
        ))
        .tooltip(lang.text("More views", "Flere visninger"))
        .dropdown_menu(move |menu, _, _| {
            hidden.iter().fold(menu, |menu, (ix, name, kind)| {
                let (this, ix) = (this.clone(), *ix);
                menu.item(
                    PopupMenuItem::new(name.clone())
                        .icon(menus::view_icon(kind.as_deref()))
                        .on_click(move |_, _, cx| {
                            this.update(cx, |view, cx| view.select_view(ix, cx));
                        }),
                )
            })
        })
}

#[cfg(test)]
mod tests {
    // Not `super::*`: the GPUI glob import there shadows `#[test]`.
    use super::{strip_room, tab_width, tabs_in_strip};

    #[test]
    fn every_tab_shows_when_there_is_room_or_no_measure_yet() {
        let widths = [60., 70., 80.];
        assert_eq!(tabs_in_strip(&widths, 0, 218.), [0, 1, 2]);
        assert_eq!(
            tabs_in_strip(&widths, 2, strip_room(0., true, true)),
            [0, 1, 2]
        );
        assert!(tabs_in_strip(&[], 0, 10.).is_empty());
    }

    #[test]
    fn a_narrow_strip_keeps_the_first_tabs_and_the_view_on_show() {
        let widths = [60., 70., 80., 90., 100.];
        // The menu takes its room first.
        assert_eq!(tabs_in_strip(&widths, 0, 230.), [0, 1]);
        // The view on show stays, in its place among the others.
        assert_eq!(tabs_in_strip(&widths, 3, 230.), [0, 3]);
        assert_eq!(tabs_in_strip(&widths, 4, 380.), [0, 1, 4]);
        // With no room for anything else it still shows.
        assert_eq!(tabs_in_strip(&widths, 2, 40.), [2]);
    }

    #[test]
    fn the_strip_gets_what_the_tools_leave() {
        assert_eq!(strip_room(1000., true, true), 1000. - 24. - 8. - 308. - 66.);
        assert_eq!(strip_room(1000., false, false), 1000. - 24. - 8. - 242.);
        assert!(tab_width("Calendar") > tab_width("All"));
    }
}
