//! What there is room for in the smallest window, with the largest text.
use super::*;
use crate::settings::Language;
use gpui_kit::{Quad, ScaledPixels, SharedString, TextRun};

const LANGUAGES: [Language; 2] = [Language::English, Language::Norwegian];
const SMALLEST: (Pixels, Pixels) = (px(680.), px(440.));
/// Where a page ends in a window that narrow.
const EDGE: Pixels = px(680. - 12.);
/// The largest interface size on the Typography page.
const LARGEST: f32 = 16.;
/// A folder this vault has chosen for itself.
const FOLDER: &str = "Et sted/langt/nede/i mappene";
/// Names of rows that are not the name of a setting in the catalog.
const ROWS: [(&str, &str); 22] = [
    ("File tree density", "Tetthet i filtreet"),
    ("Show sidebar", "Vis sidepanel"),
    ("Sidebar width", "Sidepanelbredde"),
    ("Show inspector", "Vis inspektør"),
    ("Inspector width", "Inspektørbredde"),
    ("Folder icons", "Mappeikoner"),
    ("Folder colours", "Mappefarger"),
    ("Show developer tools", "Vis utviklerverktøy"),
    ("Languages", "Språk"),
    ("Notes without links", "Notater uten lenker"),
    ("Notes not written yet", "Notater som ikke er skrevet"),
    ("Images", "Bilder"),
    ("Settings folder", "Innstillingsmappe"),
    ("Extensions folder", "Utvidelsesmappe"),
    ("Font", "Skrifttype"),
    ("Font size", "Skriftstørrelse"),
    ("Daily", "Dag"),
    ("Unique", "Unik"),
    ("Weekly", "Uke"),
    ("Monthly", "Måned"),
    ("Quarterly", "Kvartal"),
    ("Yearly", "År"),
];

fn open(
    language: Language,
    ui_font_size: f32,
    cx: &mut TestAppContext,
) -> (tempfile::TempDir, Shown) {
    let (folder, root) = vault("Et hvelv med et ganske langt navn på veien ned til notatene");
    let settings = Settings {
        language,
        ui_font_size,
        ..Default::default()
    };
    start(&settings, cx);
    let shown = Open::new(&root, cx).settings(None, cx);
    cx.simulate_window_resize(shown.0.window, size(SMALLEST.0, SMALLEST.1));
    (folder, shown)
}

impl Shown {
    fn page(&self, page: Target, cx: &mut TestAppContext) {
        self.update(cx, |view, window, cx| view.navigate(Some(page), window, cx));
        frames(self.0.window, cx);
        self.update(cx, |view, window, cx| view.focus_search(window, cx));
    }

    /// Where the element with this debug selector is, if it is drawn.
    fn find(&self, name: String, cx: &mut TestAppContext) -> Option<Bounds<Pixels>> {
        VisualTestContext::from_window(self.0.window, cx).debug_bounds(name.leak())
    }

    /// How wide `text` is on one line, as large as the name of a setting.
    fn width(&self, text: &str, cx: &mut TestAppContext) -> Pixels {
        cx.update_window(self.0.window, |_, window, _| {
            let style = window.text_style();
            let run = TextRun {
                len: text.len(),
                font: style.font(),
                color: style.color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let text: SharedString = text.to_owned().into();
            let size = window.rem_size() * (12. / 13.);
            let line = window.text_system().shape_line(text, size, &[run], None);
            line.width
        })
        .unwrap()
    }

    /// `text` is drawn in `bounds` without a break inside a word.
    fn holds_every_word(&self, text: &str, bounds: Bounds<Pixels>, cx: &mut TestAppContext) {
        for word in text.split(' ') {
            let width = self.width(word, cx);
            assert!(width <= bounds.size.width, "“{word}” in {text}: {bounds:?}");
        }
    }

    fn quads(&self, cx: &mut TestAppContext) -> (f32, Vec<Quad>) {
        cx.update_window(self.0.window, |_, window, _| {
            (window.scale_factor(), window.painted_quads())
        })
        .unwrap()
    }

    /// Every border that is drawn. A focus ring is one of them.
    fn borders(&self, cx: &mut TestAppContext) -> Vec<Border> {
        let (scale, quads) = self.quads(cx);
        let points = |bounds: Bounds<ScaledPixels>| bounds.map(|side| px(side.as_f32() / scale));
        let mut borders: Vec<Border> = Vec::new();
        for quad in quads {
            let sides = &quad.border_widths;
            let sides = [sides.top, sides.right, sides.bottom, sides.left];
            if sides == [ScaledPixels::from(0.); 4] {
                continue;
            }
            let mut border = Border {
                bounds: points(quad.bounds),
                visible: points(quad.content_mask.bounds),
                sides: sides.map(|side| px(side.as_f32() / scale)),
                color: quad.border_color,
            };
            // Each side is painted on its own.
            if let Some(ix) = borders.iter().position(|last| border.continues(last)) {
                border.visible = border.visible.union(&borders.remove(ix).visible);
            }
            borders.push(border);
        }
        borders
    }

    /// Tab, and the borders that came with it.
    fn tab(&self, cx: &mut TestAppContext) -> Vec<Border> {
        let before = self.borders(cx);
        cx.simulate_keystrokes(self.0.window, "tab");
        let mut borders = self.borders(cx);
        borders.retain(|border| !before.contains(border));
        borders
    }

    /// Tab around the window. Each control has its ring in sight and whole.
    fn reaches_everything(&self, title: &str, cx: &mut TestAppContext) {
        // A quiet button paints nothing until the keyboard reaches it, and
        // one outside the window not even then.
        self.tab(cx);
        while !self.searching(cx) {
            let drawn = self.tab(cx);
            assert!(!drawn.is_empty(), "{title}: the keyboard is out of sight");
            for ring in drawn {
                assert!(ring.bounds.right() <= EDGE, "{title}: {ring:?}");
                assert!(ring.is_whole(), "{title}: {ring:?}");
            }
        }
    }
}

#[derive(Debug, PartialEq)]
struct Border {
    bounds: Bounds<Pixels>,
    /// The part that no container clips away.
    visible: Bounds<Pixels>,
    sides: [Pixels; 4],
    color: Hsla,
}

impl Border {
    fn is_whole(&self) -> bool {
        self.visible == self.bounds
    }

    fn continues(&self, last: &Border) -> bool {
        (self.bounds, self.sides, self.color) == (last.bounds, last.sides, last.color)
    }
}

#[gpui_kit::test]
fn every_category_is_named_in_full(cx: &mut TestAppContext) {
    for language in LANGUAGES {
        for font in [13., 14., 15., LARGEST] {
            let (_folder, shown) = open(language, font, cx);
            let column = shown.find("settings-sidebar".into(), cx).unwrap();
            if font == 13. {
                assert_eq!(column.size.width, px(200.));
            }
            assert!(column.size.width <= SMALLEST.0 / 3., "{column:?}");
            let list = shown.find("settings-categories".into(), cx).unwrap();
            let saved = shown.find("settings-saved".into(), cx).unwrap();
            assert!(list.bottom() <= saved.top() && saved.bottom() <= SMALLEST.1);

            // Tall enough for the whole list.
            cx.simulate_window_resize(shown.0.window, size(SMALLEST.0, px(900.)));
            let named = |category: Category, cx: &mut TestAppContext| {
                let name = category.label(language);
                (name, shown.find(format!("category:{name}"), cx).unwrap())
            };
            let line = named(Category::General, cx).1.size.height;
            let all: Vec<_> = Category::ALL.iter().map(|&one| named(one, cx)).collect();
            shown.update(cx, |view, window, cx| view.focus_search(window, cx));
            for &(name, bounds) in &all {
                assert!(bounds.right() < column.right());
                shown.holds_every_word(name, bounds, cx);
                let lines = (shown.width(name, cx) / bounds.size.width).ceil();
                assert!(bounds.size.height >= line * lines, "{name} at {font}");

                // The keyboard does not make a name wrap differently.
                let ring = shown.tab(cx).pop().unwrap();
                assert!(ring.is_whole(), "{name}: {ring:?}");
                assert!(
                    ring.bounds.contains(&bounds.origin) && ring.bounds.right() < column.right()
                );
                assert_eq!(shown.find(format!("category:{name}"), cx), Some(bounds));
            }
        }
    }
}

#[gpui_kit::test]
fn everything_on_a_page_is_inside_the_window(cx: &mut TestAppContext) {
    let categories = Category::ALL.iter().copied().map(Target::Category);
    let settings = Setting::ALL.iter().copied().map(Target::Setting);
    let pages: Vec<_> = categories.chain(settings).collect();
    for language in LANGUAGES {
        let (_folder, shown) = open(language, LARGEST, cx);
        let window = shown.0.window;
        // Choices of the vault's own bring a way back each.
        shown.set(cx, |s| {
            s.density = Density::Spacious;
            s.soft_wrap = false;
            s.graph_hidden.orphans = true;
            s.typography.heading_sizes = Some(vec![Some(24.)]);
            s.weekly_dir = FOLDER.into();
            s.toolbar_layout.show_developer_tools = true;
        });
        // As wide as the smallest window, and tall enough to draw it all.
        cx.simulate_window_resize(window, size(SMALLEST.0, px(6000.)));
        let names = Setting::ALL.iter().map(|setting| setting.label(language));
        let kept = crate::scoped_preferences::FIELDS;
        let names: Vec<_> = names
            .chain(ROWS.iter().map(|&(en, nb)| language.text(en, nb)))
            .chain(kept.iter().map(|&(_, en, nb)| language.text(en, nb)))
            .collect();
        let mut rows = std::collections::HashSet::new();
        for &page in &pages {
            let title = page.label(language);
            shown.page(page, cx);
            let (scale, quads) = shown.quads(cx);
            for quad in quads {
                let right = px(quad.bounds.right().as_f32() / scale);
                assert!(right <= SMALLEST.0, "{title}: {:?}", quad.bounds);
            }
            for name in &names {
                if let Some(bounds) = shown.find(format!("row:{name}"), cx) {
                    assert!(bounds.right() <= EDGE, "{name}: {bounds:?}");
                    shown.holds_every_word(name, bounds, cx);
                    rows.insert(name);
                }
                // A sentence is not squeezed to single words by its buttons.
                if let Some(bounds) = shown.find(format!("text:{name}"), cx) {
                    assert!(bounds.right() <= EDGE, "{name}: {bounds:?}");
                    assert!(bounds.size.width >= px(12. * LARGEST), "{name}: {bounds:?}");
                    rows.insert(name);
                }
                if let Some(bounds) = shown.find(format!("example:{name}"), cx) {
                    assert!(bounds.right() <= EDGE, "{name}: {bounds:?}");
                    rows.insert(name);
                }
            }
            if page == Target::Setting(Setting::Vault) {
                // Room for a few words of a value beside its name.
                let folder = language.text("Weekly note folder", "Mappe for ukesnotater");
                let value = shown.find(format!("{folder} · {FOLDER}"), cx).unwrap();
                assert!(value.size.width >= px(6. * LARGEST), "{value:?}");
                let changes = shown.find("typography-changes".into(), cx).unwrap();
                VisualTestContext::from_window(window, cx)
                    .simulate_click(changes.center(), Default::default());
                let name = language.text("Heading sizes", "Overskriftstørrelser");
                let bounds = shown.find(format!("row:{name}"), cx).unwrap();
                shown.holds_every_word(name, bounds, cx);
                shown.update(cx, |view, window, cx| view.focus_search(window, cx));
            }
            shown.reaches_everything(title, cx);
        }
        let measured = |name| assert!(rows.contains(&name), "{name} was not measured");
        for (en, nb) in ROWS {
            // Only a Mac has spell checking, and so this row.
            if en != "Languages" || crate::spellcheck::is_supported() {
                measured(language.text(en, nb));
            }
        }
        // Transfer and Vault preferences use the name on the page.
        for key in Setting::ALL.iter().flat_map(|setting| setting.fields()) {
            if let Some((_, en, nb)) = kept.iter().find(|field| field.0 == *key) {
                measured(language.text(en, nb));
            }
        }
        measured(Setting::Themes.label(language));
    }
}

#[gpui_kit::test]
fn transfer_shows_the_whole_of_a_long_value(cx: &mut TestAppContext) {
    for (language, value) in [
        (
            Language::English,
            "Everything except notes without links, notes not written yet, images",
        ),
        (
            Language::Norwegian,
            "Alt unntatt notater uten lenker, notater som ikke er skrevet, bilder",
        ),
    ] {
        let (_folder, shown) = open(language, LARGEST, cx);
        shown.set(cx, |s| {
            s.graph_hidden = crate::settings::GraphHidden {
                orphans: true,
                unresolved: true,
                attachments: true,
            }
        });
        cx.simulate_window_resize(shown.0.window, size(SMALLEST.0, px(6000.)));
        shown.page(Target::Setting(Setting::Transfer), cx);
        let bounds = shown.find(format!("value:{value}"), cx).unwrap();
        assert!(bounds.right() <= EDGE, "{bounds:?}");
        // More than the one line that would cut it.
        assert!(bounds.size.height > px(2. * LARGEST), "{bounds:?}");
    }
}

#[gpui_kit::test]
fn preset_cards_are_whole_at_every_size(cx: &mut TestAppContext) {
    for font in [11., 12., 13., 14., 15., LARGEST] {
        let (_folder, shown) = open(Language::English, font, cx);
        cx.simulate_window_resize(shown.0.window, size(SMALLEST.0, px(900.)));
        shown.page(Target::Setting(Setting::Presets), cx);
        shown.reaches_everything(&format!("Presets at {font}"), cx);
    }
}

#[gpui_kit::test]
fn a_choice_stays_where_it_is_under_the_keyboard(cx: &mut TestAppContext) {
    let (_folder, shown) = open(Language::English, 13., cx);
    shown.page(Target::Category(Category::General), cx);
    let choices =
        ["This vault", "App defaults", "English", "Norsk"].map(|name| format!("choice:{name}"));
    let place = |cx: &mut TestAppContext| choices.clone().map(|name| shown.find(name, cx).unwrap());
    let before = place(cx);
    let mut reached = Vec::new();
    shown.tab(cx);
    while !shown.searching(cx) {
        let drawn = shown.tab(cx);
        assert_eq!(place(cx), before);
        for ring in drawn {
            if let Some(choice) = before.iter().position(|&bounds| bounds == ring.bounds) {
                assert_eq!(ring.sides, [px(2.); 4]);
                assert!(ring.is_whole(), "{ring:?}");
                reached.push(choice);
            }
        }
    }
    assert_eq!(reached, [0, 1, 2, 3]);
}
