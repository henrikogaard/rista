//! The toolbar of a database in a narrow pane: the tabs that fit stay in the
//! strip and the rest go under a menu beside it. The search field and its
//! buttons get a line of their own when there is no room beside the tabs.

use super::*;

/// The room between two tabs, and before the buttons after them, in rem.
const GAP: f32 = 0.25;
/// The room around the search field and between its buttons, in rem.
const TOOL_GAP: f32 = 0.5;
/// The search field makes room for a tab this wide, in rem. A wider one is
/// cut beside it.
const WIDE_TAB: f32 = 12.;
/// The least of a tab that still tells which view it is, in rem.
const LEAST_TAB: f32 = 5.;
/// How wide the search field is, in rem, so its hint has room in larger text
/// and in a font with wide letters.
pub(super) const SEARCH: f32 = 12.25;

/// The words on the toolbar's buttons.
pub(super) struct Words {
    pub add: &'static str,
    pub filter: &'static str,
    pub note: &'static str,
}

impl Words {
    pub(super) fn new(lang: Language) -> Self {
        Self {
            add: lang.text("View", "Visning"),
            filter: lang.text("Filter", "Filtrer"),
            note: lang.text("New note", "Nytt notat"),
        }
    }
}

/// How wide the parts of the toolbar are drawn, in pixels. The text is
/// measured, since the same words are wider in another font.
pub(super) struct Widths {
    pub rem: f32,
    pub tabs: Vec<f32>,
    /// The menu of the views without a tab, with the gap before it.
    pub more: f32,
    /// The button that adds a view, with the gap before it. Nothing in an
    /// embedded view.
    pub add: f32,
    pub note: f32,
    /// The search field and its buttons, with the gap before them.
    pub tools: f32,
}

/// What a toolbar has room for.
#[derive(Debug, PartialEq)]
pub(super) struct Fit {
    /// The views with a tab.
    pub tabs: Vec<usize>,
    /// The search field and its buttons are on a line of their own.
    pub own_line: bool,
    /// The buttons show their icons only.
    pub icons: bool,
}

impl Widths {
    pub(super) fn measure(
        names: &[String],
        add: bool,
        filter: bool,
        lang: Language,
        window: &Window,
    ) -> Self {
        let rem = f32::from(window.rem_size());
        let style = window.text_style();
        // An icon, a gap and the text, with padding at both ends. The pixel
        // is for rounding, so a name that fits is never cut.
        let part = |text: &str, size: f32| {
            let text = SharedString::from(text.replace('\n', " "));
            let run = style.to_run(text.len());
            let line = window
                .text_system()
                .shape_line(text, px(size * rem), &[run], None);
            f32::from(line.width) + (0.5 + 0.875 + 0.25 + 0.5) * rem + 1.
        };
        let button = |text: &str| part(text, 0.875);
        let words = Words::new(lang);
        let note = button(words.note);
        let filter = if filter {
            button(words.filter) + TOOL_GAP * rem
        } else {
            0.
        };
        Self {
            rem,
            // `text_caption`.
            tabs: names.iter().map(|name| part(name, 11. / 13.)).collect(),
            more: button(&more_label(names.len(), lang)) + GAP * rem,
            add: if add {
                button(words.add) + GAP * rem
            } else {
                0.
            },
            note,
            tools: (SEARCH + 2. * TOOL_GAP) * rem + filter + note,
        }
    }

    /// What a toolbar `width` wide has room for. The tabs come first, so the
    /// search field moves before a name is cut.
    pub(super) fn fit(&self, width: f32, selected: usize) -> Fit {
        if width <= 0. {
            // Not measured yet: every tab shows.
            return Fit {
                tabs: (0..self.tabs.len()).collect(),
                own_line: false,
                icons: false,
            };
        }
        // `px_3` at both ends.
        let line = width - 1.5 * self.rem;
        let beside = line - self.add - self.tools;
        let more = if self.tabs.len() > 1 { self.more } else { 0. };
        let widest = self.tabs.iter().copied().fold(0., f32::max);
        // The same for every view, so choosing one does not move the search.
        let own_line = self.all_tabs() > beside && widest.min(WIDE_TAB * self.rem) + more > beside;
        let least = widest.min(LEAST_TAB * self.rem) + more + self.add;
        Fit {
            tabs: self.tabs_in(if own_line { line - self.add } else { beside }, selected),
            own_line,
            icons: line < least.max(self.note),
        }
    }

    /// All tabs side by side.
    fn all_tabs(&self) -> f32 {
        let gap = GAP * self.rem;
        self.tabs.iter().map(|tab| tab + gap).sum::<f32>() - gap
    }

    /// The tabs that stay in a strip with this room: all of them when they
    /// fit, otherwise the view on show and as many of the first ones as fit
    /// beside it.
    fn tabs_in(&self, room: f32, selected: usize) -> Vec<usize> {
        if self.all_tabs() <= room {
            return (0..self.tabs.len()).collect();
        }
        let gap = GAP * self.rem;
        let mut left = room - self.more - self.tabs.get(selected).copied().unwrap_or(0.);
        let mut shown = Vec::new();
        for (ix, width) in self.tabs.iter().enumerate() {
            if ix == selected {
                continue;
            }
            if left < width + gap {
                break;
            }
            left -= width + gap;
            shown.push(ix);
        }
        if selected < self.tabs.len() {
            shown.push(selected);
        }
        shown.sort_unstable();
        shown
    }
}

fn more_label(hidden: usize, lang: Language) -> String {
    lang.pick(format!("{hidden} more"), format!("{hidden} til"))
}

/// The menu of the views that did not fit in the strip.
pub(super) fn more_views(
    this: &Entity<BaseView>,
    hidden: Vec<(usize, String, Option<String>)>,
    icons: bool,
    lang: Language,
) -> impl IntoElement {
    let this = this.clone();
    let label = more_label(hidden.len(), lang);
    Button::new("base-more-views")
        .ghost()
        .small()
        .icon(assets::IconName::ChevronDown)
        .accessibility_label(label.clone())
        .when(!icons, |button| button.label(label))
        .debug_selector(|| "base-more-views".into())
        .tooltip(lang.text("More views", "Flere visninger"))
        .dropdown_menu(move |menu, _, _| {
            let menu = menu.accessibility_label(more_label(hidden.len(), lang));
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
    use super::{Fit, Widths};

    /// Four pixels between two tabs, and a menu that takes 64 with its gap.
    fn widths(tabs: &[f32]) -> Widths {
        Widths {
            rem: 16.,
            tabs: tabs.to_vec(),
            more: 64.,
            add: 66.,
            note: 80.,
            tools: 310.,
        }
    }

    #[test]
    fn every_tab_shows_when_there_is_room_or_no_measure_yet() {
        let bar = widths(&[60., 70., 80.]);
        assert_eq!(bar.tabs_in(218., 0), [0, 1, 2]);
        assert_eq!(bar.fit(0., 2).tabs, [0, 1, 2]);
        assert!(widths(&[]).tabs_in(10., 0).is_empty());
    }

    #[test]
    fn a_narrow_strip_keeps_the_first_tabs_and_the_view_on_show() {
        let bar = widths(&[60., 70., 80., 90., 100.]);
        // The menu takes its room first.
        assert_eq!(bar.tabs_in(230., 0), [0, 1]);
        // The view on show stays, in its place among the others.
        assert_eq!(bar.tabs_in(230., 3), [0, 3]);
        assert_eq!(bar.tabs_in(380., 4), [0, 1, 4]);
        // With no room for anything else it still shows.
        assert_eq!(bar.tabs_in(40., 2), [2]);
    }

    #[test]
    fn the_search_moves_before_a_name_is_cut_and_the_words_go_last() {
        let bar = widths(&[60., 70., 80.]);
        let fit = |width| bar.fit(width, 2);
        let wide = |tabs: &[usize], own_line, icons| Fit {
            tabs: tabs.to_vec(),
            own_line,
            icons,
        };
        // The edges take 24, the search and its buttons 310, the button 66.
        assert_eq!(fit(618.), wide(&[0, 1, 2], false, false));
        assert_eq!(fit(617.), wide(&[0, 2], false, false));
        assert_eq!(fit(544.), wide(&[2], false, false));
        assert_eq!(fit(543.), wide(&[0, 1, 2], true, false));
        assert_eq!(fit(234.), wide(&[2], true, false));
        assert_eq!(fit(233.), wide(&[2], true, true));
    }
}
