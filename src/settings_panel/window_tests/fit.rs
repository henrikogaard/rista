//! What there is room for in the smallest window, with the largest text.
use super::keyboard::{focused, press};
use super::*;
use crate::settings::Language;
use gpui_kit::component::ThemeMode;
use gpui_kit::{point, Quad, ScaledPixels, ScrollDelta, ScrollEvent, SharedString, Size, TextRun};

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
    VisualTestContext::from_window(shown.0.window, cx).simulate_accessibility_activation();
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

    /// The choice that has the keyboard, in a segmented control. The kit draws
    /// its ring inside it as a shadow, which a test cannot see. This says where
    /// the ring belongs and that nothing cuts it, not that it is drawn.
    fn choice(&self, cx: &mut TestAppContext) -> Option<Border> {
        let mut window = VisualTestContext::from_window(self.0.window, cx);
        let tree = window.update(|window, _| window.debug_a11y_tree_json())?;
        let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
        let node = &tree["nodes"][tree["gpui_focus"].as_str()?]["aria"];
        if node["role"] != "Tab" {
            return None;
        }
        let label = node["label"].as_str()?;
        // The categories are tabs too, with a ring that a test can see.
        if self.find(format!("category:{label}"), cx).is_some() {
            return None;
        }
        let name = format!("choice:{label}");
        let bounds = self.find(name.clone(), cx).expect(&name);
        // What clips the control around it clips the choice. A quad is painted
        // in parts.
        let (scale, quads) = self.quads(cx);
        let points = |bounds: Bounds<ScaledPixels>| bounds.map(|side| px(side.as_f32() / scale));
        let around = quads
            .iter()
            .map(|quad| (points(quad.bounds), points(quad.content_mask.bounds)))
            .filter(|(control, _)| bounds.is_contained_within(control));
        let (_, clip) = around.reduce(|last, next| match next.0 == last.0 {
            true => (last.0, last.1.union(&next.1)),
            false if next.0.is_contained_within(&last.0) => next,
            false => last,
        })?;
        Some(Border {
            bounds,
            visible: bounds.intersect(&clip),
            sides: [px(2.); 4],
            color: cx.read(|cx| cx.theme().ring),
        })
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
        borders.extend(self.choice(cx));
        borders
    }

    /// The ring of the one control that has the keyboard, whole.
    fn ring(&self, title: &str, cx: &mut TestAppContext) -> Border {
        let (ring, filled) = cx.read(|cx| (cx.theme().ring, cx.theme().primary_foreground));
        let mut borders = self.borders(cx);
        borders.retain(|border| {
            // The chosen card of the gallery has a thin line of its own, and
            // a filled button draws its ring in the colour of its label.
            let card = border.sides == [px(1.); 4] && border.bounds.size.height > px(90.);
            border.color == ring && !card || border.color.alpha(1.) == filled
        });
        if borders.is_empty() {
            borders.extend(self.choice(cx));
        }
        assert_eq!(borders.len(), 1, "{title}: {borders:?}");
        assert!(borders[0].is_whole(), "{title}: {borders:?}");
        borders.remove(0)
    }

    fn scrolled(&self, cx: &mut TestAppContext) -> Pixels {
        self.update(cx, |view, _, _| view.nav.scroll.offset().y)
    }

    /// Tab around the window and back. Says whether the page was scrolled.
    fn follows_the_keyboard(&self, title: &str, cx: &mut TestAppContext) -> bool {
        let mut scrolled = false;
        for key in ["tab", "shift-tab"] {
            cx.simulate_keystrokes(self.0.window, key);
            while !self.searching(cx) {
                self.ring(title, cx);
                scrolled |= self.scrolled(cx) != px(0.);
                cx.simulate_keystrokes(self.0.window, key);
            }
        }
        scrolled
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
    let vault = "This vault · Et hvelv med et ganske langt navn på veien ned til notatene";
    let languages = [
        "Navigation language · English",
        "Navigation language · Norsk",
    ];
    let choices =
        [vault, "App defaults", languages[0], languages[1]].map(|name| format!("choice:{name}"));
    let place = |cx: &mut TestAppContext| choices.clone().map(|name| shown.find(name, cx).unwrap());
    let before = place(cx);
    let mut reached = Vec::new();
    cx.simulate_keystrokes(shown.0.window, "tab");
    while !shown.searching(cx) {
        // Tab goes to the choice that is made, and an arrow to the next one.
        for _ in 0..2 {
            let Some(ring) = shown.choice(cx) else {
                break;
            };
            assert_eq!(place(cx), before);
            assert!(ring.is_whole(), "{ring:?}");
            reached.extend(before.iter().position(|&bounds| bounds == ring.bounds));
            cx.simulate_keystrokes(shown.0.window, "right");
        }
        cx.simulate_keystrokes(shown.0.window, "tab");
    }
    assert_eq!(reached, [0, 1, 2, 3]);
}

#[gpui_kit::test]
fn the_keyboard_brings_every_control_into_sight(cx: &mut TestAppContext) {
    let categories = Category::ALL.iter().copied().map(Target::Category);
    let hosted = [
        Setting::Transfer,
        Setting::Vault,
        Setting::Gallery,
        Setting::WritingTypography,
        Setting::Presets,
    ];
    let pages = categories.chain(hosted.map(Target::Setting));
    let (folder, shown) = open(Language::English, LARGEST, cx);
    // More layouts and plugins than there is room for.
    let vault = folder.path().read_dir().unwrap().next().unwrap().unwrap();
    let plugins = vault.path().join(".rista/plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    let plugin = include_str!("../../../docs/fixtures/writing-kit.json");
    for id in 0..9 {
        let plugin = plugin.replacen("writing-kit", &format!("kit-{id}"), 1);
        std::fs::write(plugins.join(format!("{id}.json")), plugin).unwrap();
    }
    cx.update(|cx| {
        let layouts = &mut cx.global_mut::<WindowManager>().settings.workspace_layouts;
        layouts.extend((0..9).map(|id| (format!("Layout {id}"), WindowSession::default())));
    });
    shown.set(cx, |s| {
        s.weekly_dir = FOLDER.into();
        s.toolbar_layout.show_developer_tools = true;
    });
    for page in pages {
        let title = page.label(Language::English);
        shown.page(page, cx);
        let scrolled = shown.follows_the_keyboard(title, cx);
        let room = shown.update(cx, |view, _, _| view.nav.scroll.max_offset().y);
        assert!(scrolled || room < px(40.), "{title}: {room:?}");
    }
}

/// The palettes, and the snippets, are taller than the page they are on.
#[gpui_kit::test]
fn the_keyboard_brings_a_part_of_a_setting_into_sight(cx: &mut TestAppContext) {
    // Rísta reads the folder when it starts.
    let snippets = crate::style_snippets::snippets_dir();
    std::fs::create_dir_all(&snippets).unwrap();
    for id in 0..12 {
        let snippet = r#"{"typography":{"line_height":1.6}}"#;
        std::fs::write(snippets.join(format!("style-{id}.json")), snippet).unwrap();
    }
    let (_folder, shown) = open(Language::English, LARGEST, cx);
    cx.update(|cx| {
        // Twice as many palettes.
        let catalog = cx.global_mut::<crate::theme::ThemeCatalog>();
        for theme in catalog.themes.clone() {
            let name = format!("{} 2", theme.name);
            let source = catalog.sources[theme.name.as_ref()].clone();
            catalog.sources.insert(name.clone(), source);
            let mut theme = (*theme).clone();
            theme.name = name.into();
            catalog.themes.push(theme.into());
        }
    });
    // A change brings up a bar below the page, and a way back below the
    // palettes.
    shown.set(cx, |s| {
        s.dark_theme = "Nord Night".into();
        s.light_theme = "Nord Day".into();
    });
    assert!(shown.update(cx, |view, _, _| view.preview.active()));
    for page in [
        Target::Category(Category::Appearance),
        Target::Setting(Setting::Gallery),
        Target::Setting(Setting::Snippets),
    ] {
        shown.page(page, cx);
        let title = page.label(Language::English);
        assert!(shown.follows_the_keyboard(title, cx), "{title}");
    }
}

#[gpui_kit::test]
fn a_list_on_a_page_follows_the_keyboard_too(cx: &mut TestAppContext) {
    if !crate::spellcheck::is_supported() {
        return;
    }
    let (_folder, shown) = open(Language::English, LARGEST, cx);
    shown.page(Target::Setting(Setting::Spelling), cx);
    shown.update(cx, |view, _, cx| {
        view.choosing_spell_languages = true;
        view.installed_spell_languages = (0..20).map(|id| format!("x-{id:02}")).collect();
        cx.notify();
    });
    let list = |cx: &mut TestAppContext| {
        shown.update(cx, |view, _, _| {
            (view.spell_scroll.bounds(), view.spell_scroll.max_offset().y)
        })
    };
    assert!(list(cx).1 > px(0.));
    let mut switches = 0;
    cx.simulate_keystrokes(shown.0.window, "tab");
    while !shown.searching(cx) {
        let ring = shown.ring("Spell checking", cx);
        switches += usize::from(ring.bounds.is_contained_within(&list(cx).0));
        cx.simulate_keystrokes(shown.0.window, "tab");
    }
    assert_eq!(switches, 20);
}

#[gpui_kit::test]
fn a_catalog_of_plugins_follows_the_keyboard_too(cx: &mut TestAppContext) {
    let (folder, shown) = open(Language::English, LARGEST, cx);
    let window = shown.0.window;
    let title = "Plugin directory";
    let source = include_str!("../../../docs/fixtures/plugin-directory.json");
    let listed: serde_json::Value = serde_json::from_str(source).unwrap();
    let catalog: Vec<_> = (0..8)
        .map(|id| {
            let mut plugin = listed[0].clone();
            plugin["plugin"]["id"] = format!("harbour-{id}").into();
            plugin["source"] = format!("Coast Journal · harbour-{id}/1.0.0").into();
            plugin
        })
        .collect();
    let file = folder.path().join("catalog.json");
    std::fs::write(&file, serde_json::to_string(&catalog).unwrap()).unwrap();
    shown.page(Target::Setting(Setting::Directory), cx);
    let search = shown.ring(title, cx).bounds.size.height;
    shown.update(cx, |view, _, cx| {
        let page = view.hosted[0].1.clone().flatten().unwrap();
        Workspace::open_catalog(page, &file, cx);
    });
    // From the last plugin up past the search field to two buttons, and back.
    let mut heights = |key: &str, stops: usize| -> Vec<_> {
        let stop = |_| {
            cx.simulate_keystrokes(window, key);
            assert!(!shown.searching(cx));
            shown.ring(title, cx).bounds.size.height
        };
        (0..stops).map(stop).collect()
    };
    assert_eq!(heights("shift-tab", 11)[8], search);
    assert_eq!(heights("tab", 10)[1], search);
    cx.simulate_keystrokes(window, "tab");
    assert!(shown.searching(cx));
}

#[gpui_kit::test]
fn a_control_that_is_pressed_stays_in_sight(cx: &mut TestAppContext) {
    let (_folder, shown) = open(Language::English, LARGEST, cx);
    let window = shown.0.window;
    // A switch and a palette, by the size of their rings.
    let pressed = |ring: &Border| {
        let size = ring.bounds.size;
        [size.height, size.width] == [px(26.), px(42.)]
            || [size.height, size.width] == [px(22.), px(34.)]
            || size.width == px(134.)
    };
    for page in [
        Category::Appearance,
        Category::Workspace,
        Category::Toolbars,
    ] {
        shown.page(Target::Category(page), cx);
        let title = page.label(Language::English);
        let mut changes = 0;
        cx.simulate_keystrokes(window, "tab");
        while !shown.searching(cx) {
            if pressed(&shown.ring(title, cx)) {
                // A change brings up a bar below the page. In Toolbars it
                // also moves the row. A second press takes a switch back.
                for _ in 0..2 {
                    press(window, "space", cx);
                    frames(window, cx);
                    changes += usize::from(shown.update(cx, |view, _, _| view.preview.active()));
                    shown.ring(title, cx);
                }
                shown.update(cx, |view, _, cx| {
                    view.preview = Default::default();
                    cx.notify();
                });
            }
            cx.simulate_keystrokes(window, "tab");
        }
        assert!(changes > 2, "{title}: {changes}");
    }
}

#[gpui_kit::test]
fn the_arrows_keep_a_category_in_sight(cx: &mut TestAppContext) {
    let (_folder, shown) = open(Language::English, LARGEST, cx);
    let list = shown.find("settings-categories".into(), cx).unwrap();
    for key in ["down", "up"] {
        for _ in Category::ALL {
            cx.simulate_keystrokes(shown.0.window, key);
            let page = shown.update(cx, |view, _, _| view.nav.page.unwrap());
            let name = page.label(Language::English);
            let at = shown.find(format!("category:{name}"), cx).unwrap();
            assert!(at.is_contained_within(&list), "{name}: {at:?} in {list:?}");
        }
    }
}

#[gpui_kit::test]
fn only_the_keyboard_scrolls_a_page(cx: &mut TestAppContext) {
    let (_folder, shown) = open(Language::English, LARGEST, cx);
    let window = shown.0.window;
    shown.page(Target::Category(Category::Editor), cx);
    let row = |name: &str, cx: &mut TestAppContext| {
        shown.find(format!("row:{name}"), cx).unwrap().center()
    };
    let mut keys = 0;
    while shown.scrolled(cx) == px(0.) {
        cx.simulate_keystrokes(window, "tab");
        keys += 1;
        assert!(keys < 40, "the page stays at its top");
    }
    let wheel = |by: f32, cx: &mut TestAppContext| {
        VisualTestContext::from_window(window, cx).simulate_event(ScrollEvent {
            position: point(px(500.), px(300.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(by))),
            ..Default::default()
        });
    };
    // Scrolled away from the control by hand, and left there.
    wheel(1000., cx);
    assert_eq!(shown.scrolled(cx), px(0.));
    shown.set(cx, |s| s.vim_mode = true);
    frames(window, cx);
    assert_eq!(shown.scrolled(cx), px(0.));

    // A switch at the edge of the page is pressed where it is.
    let page = shown.update(cx, |view, _, _| view.nav.scroll.bounds());
    let edge = row("Line numbers", cx).y;
    wheel(f32::from(page.top() - edge), cx);
    let (at, before) = (shown.scrolled(cx), focused(window, cx));
    assert!(at < px(0.));
    let switch = point(page.right() - px(30.), page.top() + px(4.));
    VisualTestContext::from_window(window, cx).simulate_click(switch, Default::default());
    frames(window, cx);
    assert_ne!(focused(window, cx), before);
    assert_eq!(shown.scrolled(cx), at);
    // The next key goes on from there.
    cx.simulate_keystrokes(window, "shift-tab");
    shown.ring("Editor", cx);
    assert!(shown.scrolled(cx) > at);
}

#[gpui_kit::test]
fn a_switch_has_its_ring_on_or_off(cx: &mut TestAppContext) {
    let (_folder, shown) = open(Language::English, LARGEST, cx);
    cx.simulate_window_resize(shown.0.window, size(SMALLEST.0, px(6000.)));
    let sizes = [size(px(36.), px(20.)), size(px(28.), px(16.))];
    // Where each switch is, and whether it is on.
    let switches = |cx: &mut TestAppContext| {
        let on = cx.read(|cx| cx.theme().ring.into());
        let (scale, quads) = shown.quads(cx);
        let mut switches: Vec<_> = quads
            .iter()
            .map(|quad| {
                let bounds = quad.bounds.map(|side| px(side.as_f32() / scale));
                (bounds, quad.background == on)
            })
            .filter(|(bounds, _)| sizes.contains(&bounds.size))
            .collect();
        switches.dedup_by_key(|(bounds, _)| *bounds);
        switches
    };
    for page in [
        Category::Editor,
        Category::Workspace,
        Category::Panels,
        Category::Toolbars,
        Category::Files,
    ] {
        shown.page(Target::Category(page), cx);
        let title = page.label(Language::English);
        for state in [false, true] {
            shown.set(cx, |s| {
                s.soft_wrap = state;
                s.vim_mode = state;
                s.graph_hidden.orphans = !state;
                s.show_other_files = state;
                s.inspector_open = state;
            });
            let before = switches(cx);
            assert!(before.iter().any(|switch| switch.1 == state), "{title}");
            let mut reached = 0;
            cx.simulate_keystrokes(shown.0.window, "tab");
            while !shown.searching(cx) {
                let ring = shown.ring(title, cx);
                assert_eq!(switches(cx), before, "{title}");
                // A ring beside a switch that is on is not seen without a gap.
                reached += before
                    .iter()
                    .filter(|(bounds, _)| ring.bounds == bounds.dilate(px(3.)))
                    .count();
                cx.simulate_keystrokes(shown.0.window, "tab");
            }
            // Without spell checking its switch is dimmed, and Tab goes past.
            let dimmed = page == Category::Editor && !crate::spellcheck::is_supported();
            let stops = before.len() - usize::from(dimmed);
            assert_eq!(reached, stops, "{title}: {before:?}");
        }
    }
}

#[gpui_kit::test]
fn a_switch_in_a_dialog_has_its_ring_whole(cx: &mut TestAppContext) {
    let (_folder, root) = vault("Work");
    start(&Settings::default(), cx);
    let open = Open::new(&root, cx);
    // Settings only lend their way to look at a window.
    let mut shown = open.settings(None, cx);
    shown.0.window = open.window;
    open.update(cx, |_, window, _| window.activate_window());
    cx.dispatch_action(open.window, crate::actions::ProseAssistance);
    frames(open.window, cx);
    let mut switches = Vec::new();
    for _ in 0..7 {
        cx.simulate_keystrokes(open.window, "tab");
        let ring = shown.ring("Prose assistance", cx);
        if ring.bounds.size == size(px(34.), px(22.)) && ring.sides == [px(2.); 4] {
            switches.push(ring.bounds.origin.y);
        }
    }
    assert_eq!(switches.len(), 5, "{switches:?}");
}

#[gpui_kit::test]
fn a_ring_moves_no_palette_and_no_shortcut(cx: &mut TestAppContext) {
    for font in [13., LARGEST] {
        let (_folder, shown) = open(Language::English, font, cx);
        cx.simulate_window_resize(shown.0.window, size(SMALLEST.0, px(6000.)));
        let palettes = cx.read(|cx| crate::theme::theme_names(ThemeMode::Dark, cx));
        let palettes: Vec<_> = palettes
            .iter()
            .map(|name| format!("palette:{name}"))
            .collect();
        let shortcuts: Vec<_> = crate::hotkeys::commands()
            .into_iter()
            .filter_map(|spec| {
                let keys = cx.read(|cx| crate::hotkeys::shortcut_for(cx, None, spec.id))?;
                let keys = crate::settings_panel::key_label(&keys);
                Some(format!(
                    "binding:{} · {keys}",
                    spec.label(Language::English)
                ))
            })
            .collect();
        for (page, names) in [
            (Target::Setting(Setting::Dark), palettes),
            (Target::Category(Category::Shortcuts), shortcuts),
        ] {
            shown.page(page, cx);
            let title = page.label(Language::English);
            let place = |cx: &mut TestAppContext| -> Vec<_> {
                names
                    .iter()
                    .filter_map(|name| shown.find(name.clone(), cx))
                    .collect()
            };
            let before = place(cx);
            assert!(before.len() > 5, "{title}: {names:?}");
            cx.simulate_keystrokes(shown.0.window, "tab");
            while !shown.searching(cx) {
                let card = shown.ring(title, cx).bounds;
                assert_eq!(place(cx), before, "{title}");
                // The line around a card takes its room from the padding.
                let mut names = before.iter().filter(|name| **name != card);
                if let Some(name) = names.find(|name| card.contains(&name.origin)) {
                    let inside = name.left() - card.left() - px(font * 0.375);
                    assert!(inside.abs() <= px(0.25), "{inside:?} at {font}");
                }
                cx.simulate_keystrokes(shown.0.window, "tab");
            }
        }
    }
}

#[gpui_kit::test]
fn the_pattern_of_a_file_name_is_read_whole(cx: &mut TestAppContext) {
    let (_folder, shown) = open(Language::English, LARGEST, cx);
    for (font, width) in [(LARGEST, 680.), (13., 680.), (LARGEST, 940.)] {
        shown.set(cx, |s| s.ui_font_size = font);
        cx.simulate_window_resize(shown.0.window, size(px(width), px(6000.)));
        shown.page(Target::Category(Category::Notes), cx);
        let drawn = |name: &str, cx: &mut TestAppContext| {
            ["format", "example"].map(|part| shown.find(format!("{part}:{name}"), cx).unwrap())
        };
        // The longest one, YYYYMMDDHHmm, is this wide in the system font.
        let longest = px(font * (125. / 16.));
        let padding = px(2. * 11.);
        for name in [
            "Daily",
            "Unique",
            "Weekly",
            "Monthly",
            "Quarterly",
            "Yearly",
        ] {
            let [format, example] = drawn(name, cx);
            assert!(format.size.width >= longest + padding, "{name}: {format:?}");
            assert!(example.right() <= px(width - 12.), "{name}: {example:?}");
            // Beside it, or below what it is an example of.
            if example.top() < format.bottom() {
                assert!(example.left() >= format.right(), "{name}: {example:?}");
            } else {
                assert!(example.left() >= format.left(), "{name}: {example:?}");
                assert_eq!((font, width), (LARGEST, 680.));
            }
        }
    }
}

#[gpui_kit::test]
fn a_theme_is_searched_in_a_field_as_high_as_the_others(cx: &mut TestAppContext) {
    let (_folder, shown) = open(Language::English, LARGEST, cx);
    shown.page(Target::Setting(Setting::Gallery), cx);
    let height = |ring: Border| ring.bounds.size.height;
    let search = height(shown.ring("Search", cx));
    let mut fields = Vec::new();
    cx.simulate_keystrokes(shown.0.window, "tab");
    while !shown.searching(cx) {
        let ring = shown.ring("Theme gallery", cx);
        if ring.bounds.size.width > px(200.) && ring.sides == [px(1.); 4] {
            fields.push(height(ring));
        }
        cx.simulate_keystrokes(shown.0.window, "tab");
    }
    assert_eq!(fields, [search]);
}

#[gpui_kit::test]
fn the_theme_editor_shows_its_colours_and_its_hint(cx: &mut TestAppContext) {
    for language in LANGUAGES {
        for font in [13., LARGEST] {
            let (_folder, shown) = open(language, font, cx);
            let window = shown.0.window;
            let page = Target::Setting(Setting::Themes);
            shown.update(cx, |view, window, cx| view.navigate(Some(page), window, cx));
            frames(window, cx);
            press(window, "space", cx);
            // On Linux the shadow and the frame take 42 points of the height.
            for height in [SMALLEST.1, SMALLEST.1 - px(42.)] {
                cx.simulate_window_resize(window, size(SMALLEST.0, height));
                frames(window, cx);
                // One line, above the buttons and the edge of the dialog.
                let hint = shown.find("theme-hint".into(), cx).unwrap();
                let rem = px(font);
                let edge = height - px(16. + 17.);
                assert!(hint.size.height < rem * 1.5, "{hint:?}");
                assert!(hint.bottom() + rem * 2. <= edge, "{hint:?}");
                // #DDDDDD is 69 points wide at 16, beside a sample and an arrow.
                let field = |border: &Border| {
                    let bounds = border.bounds;
                    bounds.left() > hint.left() + px(20.)
                        && bounds.right() < hint.center().x
                        && bounds.size.height == rem * 1.5
                        && bounds.top() > px(9. * font)
                };
                let mut fields = shown.borders(cx);
                fields.retain(field);
                assert!(fields.len() > 4, "{fields:?}");
                // The name of a colour only gives way to it in the test's font.
                let widest = fields.iter().map(|field| field.bounds.size.width).max();
                assert!(widest >= Some(rem * (69. + 64.) / 16.), "{fields:?}");

                // Eight fields and buttons, three segmented controls and 21
                // colours, each in sight when the keyboard is on it.
                cx.simulate_keystrokes(window, "tab");
                let first = focused(window, cx);
                for stop in 1..=32 {
                    let ring = shown.ring("Theme editor", cx);
                    assert!(ring.bounds.bottom() <= edge, "{ring:?} at {height:?}");
                    cx.simulate_keystrokes(window, "tab");
                    assert_eq!(focused(window, cx) == first, stop == 32, "{stop}");
                }
            }
        }
    }
}

#[gpui_kit::test]
fn the_colours_to_choose_from_stand_in_whole_lines(cx: &mut TestAppContext) {
    for font in [13., LARGEST] {
        let (_folder, shown) = open(Language::English, font, cx);
        let window = shown.0.window;
        cx.simulate_window_resize(window, size(px(1200.), px(1000.)));
        let page = Target::Setting(Setting::Themes);
        shown.update(cx, |view, window, cx| view.navigate(Some(page), window, cx));
        frames(window, cx);
        press(window, "space", cx);
        frames(window, cx);
        // The colours are squares of one size. The one the pointer is at shows
        // again below them, with a line around it.
        let samples = |cx: &mut TestAppContext| {
            let (scale, quads) = shown.quads(cx);
            let side = font * 1.25 * scale;
            let lined = |quad: &Quad| quad.border_widths.top.as_f32() > 0.;
            let last = |at: &Quad| {
                let same = |quad: &Quad| lined(quad) && quad.bounds == at.bounds;
                quads.iter().any(same)
            };
            let mut lines = std::collections::BTreeMap::new();
            for quad in &quads {
                let Size { width, height } = quad.bounds.size;
                let square = width == height && (width.as_f32() - side).abs() <= 1.;
                if square && !last(quad) {
                    let top = quad.bounds.origin.y.as_f32() as u32;
                    let line: &mut std::collections::BTreeSet<_> = lines.entry(top).or_default();
                    line.insert(quad.bounds.origin.x.as_f32() as u32);
                }
            }
            lines
                .into_values()
                .map(|line| line.len())
                .collect::<Vec<_>>()
        };
        assert!(samples(cx).is_empty());
        let field = (shown.borders(cx).into_iter())
            .map(|border| border.bounds)
            .find(|field| (field.size.width - px(font * 8.7)).abs() < px(1.))
            .expect("a colour has a field");
        VisualTestContext::from_window(window, cx)
            .simulate_click(field.center(), Default::default());
        frames(window, cx);
        let lines = samples(cx);
        assert!(lines.len() > 9, "{lines:?}");
        assert!(lines.iter().all(|&line| line == lines[1]), "{lines:?}");
    }
}
