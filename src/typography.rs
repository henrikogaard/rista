//! Resolve app defaults, enabled snippets and note overrides without changing
//! any requested family name on disk.
mod panel;
pub(crate) mod spacing;

use crate::settings::{resolve_editor_font, Settings};
use crate::style_snippets::{self, merge_typography, ResolvedStyle, Typography};
use gpui_kit::component::{ActiveTheme, Theme};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
pub(crate) use panel::panel;

struct Fonts {
    installed: Vec<String>,
    defaults: Typography,
    theme: String,
}
impl Global for Fonts {}

impl Fonts {
    fn choose(
        &self,
        requested: &Option<String>,
        fallback: &Option<String>,
        default: &str,
    ) -> String {
        requested
            .iter()
            .chain(fallback)
            .find_map(|name| {
                self.installed
                    .binary_search(name)
                    .ok()
                    .map(|i| self.installed[i].clone())
            })
            .unwrap_or_else(|| default.to_owned())
    }

    fn resolve(&self, overrides: &Typography) -> Typography {
        let mut t = self.defaults.clone();
        merge_typography(&mut t, overrides);
        self.resolve_families(t)
    }

    fn resolve_families(&self, mut t: Typography) -> Typography {
        let body = self.choose(&t.body_font, &t.body_fallback, &self.theme);
        let mono = resolve_editor_font("SF Mono", &self.installed);
        t.heading_font = Some(self.choose(&t.heading_font, &t.heading_fallback, &body));
        t.body_font = Some(body);
        t.editor_font = Some(self.choose(&t.editor_font, &t.editor_fallback, mono));
        t.code_font = Some(self.choose(&t.code_font, &t.code_fallback, mono));
        t.ui_font = Some(self.choose(&t.ui_font, &t.ui_fallback, &self.theme));
        t
    }
}

pub(crate) fn apply(settings: &Settings, cx: &mut App) {
    let theme = cx.theme();
    let config = if theme.is_dark() {
        &theme.dark_theme
    } else {
        &theme.light_theme
    };
    let theme = config
        .font_family
        .as_deref()
        .unwrap_or(".SystemUIFont")
        .to_owned();
    let mut installed = cx.text_system().all_font_names();
    installed.sort();
    installed.dedup();
    let mut defaults = settings.typography.clone();
    defaults.editor_font = Some(settings.editor_font_family.clone());
    let fonts = Fonts {
        installed,
        defaults,
        theme,
    };
    let global = cx
        .try_global::<style_snippets::StyleSnippetCatalog>()
        .map(|c| {
            style_snippets::resolve(
                &c.snapshot,
                &settings.enabled_style_snippets,
                &[],
                cx.theme().is_dark(),
            )
        })
        .unwrap_or_default();
    let ui = fonts.resolve(&global.typography);
    let mono = fonts.resolve(&Typography::default()).editor_font.unwrap();
    cx.set_global(fonts);
    Theme::update(cx, move |theme| {
        theme.font_family = ui.ui_font.unwrap().into();
        theme.mono_font_family = mono.into();
        theme.font_size = px(ui.ui_size.unwrap_or(settings.ui_font_size));
    });
}

pub(crate) fn note(mut style: ResolvedStyle, cx: &App) -> ResolvedStyle {
    if let Some(fonts) = cx.try_global::<Fonts>() {
        style.typography = fonts.resolve(&style.typography);
    }
    style
}

pub(crate) fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Typography, D::Error> {
    use serde::Deserialize;
    let raw = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value::<Typography>(raw)
        .ok()
        .filter(Typography::valid)
        .unwrap_or_default())
}

#[derive(Clone, Copy)]
pub(crate) struct Page {
    pub width: Option<f32>,
    pub margin: Option<f32>,
    pub left: bool,
}

impl Settings {
    pub fn for_render(
        &self,
        style: &std::sync::Arc<ResolvedStyle>,
    ) -> std::sync::Arc<ResolvedStyle> {
        if style.typography.body_size.is_some() {
            return style.clone();
        }
        let mut styled = style.as_ref().clone();
        styled.typography.body_size = Some(self.editor_font_size);
        std::sync::Arc::new(styled)
    }

    pub(crate) fn page(&self, style: &ResolvedStyle, classes: &[String]) -> Page {
        let capped = !classes.iter().any(|c| c == "wide")
            && (self.readable_width
                || style.readable_width.is_some()
                || classes.iter().any(|c| c == "narrow" || c == "readable"));
        Page {
            width: capped.then(|| {
                style
                    .readable_width
                    .or(self.column_width)
                    .unwrap_or(720.)
                    .clamp(240., 2000.)
            }),
            margin: style.typography.page_margin,
            left: style.typography.align_left.unwrap_or(false),
        }
    }
}

impl Page {
    pub fn column<E: Styled + FluentBuilder>(self, el: E) -> E {
        el.when_some(self.width, |el, width| {
            el.max_w(px(width)).when(!self.left, |el| el.mx_auto())
        })
        .px_6()
        .when_some(self.margin, |el, m| el.px(px(m)))
    }

    /// How far outside the column a ring can go and be whole.
    pub fn ring_room(self) -> Pixels {
        px(self.margin.unwrap_or(6.).min(6.))
    }
}

/// What a row of the page holds, for the space between two rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flow {
    Heading(u8),
    Rule,
    Item,
    Text,
}

impl Typography {
    // GPUI's text view lays out Preview from these ratios (`heading_metrics`
    // and `rule_space` in gpui-base). Live draws one row per block, so it
    // needs the same figures to keep a note still when the view changes.
    const HEADING_SCALE: [f32; 6] = [1.8, 4. / 3., 17. / 15., 1., 14. / 15., 13. / 15.];
    const SECTION_GAP: [f32; 6] = [1.1, 1.6, 1.4, 1.4, 1.4, 1.4];

    fn heading_index(level: u8) -> usize {
        usize::from(level.clamp(1, 6) - 1)
    }

    pub fn heading_size(&self, level: u8, body: f32) -> f32 {
        let i = Self::heading_index(level);
        self.heading_sizes
            .as_ref()
            .and_then(|sizes| sizes.get(i))
            .copied()
            .flatten()
            .unwrap_or(body * Self::HEADING_SCALE[i])
    }

    pub fn paragraph_gap(&self, body: f32) -> f32 {
        self.paragraph_spacing.unwrap_or(body * 0.75)
    }

    pub fn item_gap(&self, body: f32) -> f32 {
        self.list_spacing.unwrap_or(body * 0.25)
    }

    /// The column that list markers and check marks hang in.
    pub fn item_indent(body: f32) -> f32 {
        (body * 1.4).max(22.)
    }

    /// The space between two rows. Adjacent gaps collapse, like CSS margins.
    pub fn flow_gap(&self, body: f32, above: Flow, below: Flow) -> f32 {
        let rule = body * 1.6;
        let after = match above {
            Flow::Heading(level) => self.heading_size(level, body) * 0.35,
            Flow::Rule => rule,
            Flow::Item if below == Flow::Item => self.item_gap(body),
            Flow::Item | Flow::Text => self.paragraph_gap(body),
        };
        match (above, below) {
            (Flow::Heading(_), Flow::Heading(level)) => {
                after + self.heading_size(level, body) * 0.25
            }
            (_, Flow::Heading(level)) => after.max(
                self.heading_size(level, body) * Self::SECTION_GAP[Self::heading_index(level)],
            ),
            (_, Flow::Rule) => after.max(rule),
            _ => after,
        }
    }

    /// Hang a 24 px check target in the marker column, with its 16 px mark on
    /// the text edge and centred on the first line.
    pub fn item_check(metrics: crate::settings::NoteMetrics, check: impl IntoElement) -> Div {
        div()
            .flex_none()
            .w(px(Self::item_indent(metrics.size)))
            .h(px(metrics.size * metrics.line_height))
            .flex()
            .items_center()
            .child(div().flex_none().ml(px(-4.)).child(check))
    }

    /// The marker GPUI's text view gives a list item at this level.
    pub fn list_marker(number: Option<u64>, level: usize) -> String {
        const BULLETS: [&str; 5] = ["•", "◦", "▪", "‣", "⁃"];
        let Some(number) = number else {
            return BULLETS[level.min(BULLETS.len() - 1)].into();
        };
        if level == 0 || number == 0 {
            return format!("{number}.");
        }
        let first = if level == 1 { b'A' } else { b'a' };
        format!("{}.", char::from(first + ((number - 1) % 26) as u8))
    }

    /// The bullet or number beside a list item, in both Live and Preview.
    pub fn item_marker(body: f32, text: impl Into<SharedString>, color: Hsla) -> Div {
        let indent = Self::item_indent(body);
        div()
            .flex_none()
            .min_w(px(indent))
            .pr(px(body * 0.42))
            .text_right()
            .text_size(px(body))
            .text_color(color)
            .child(text.into())
    }

    pub fn spaced<E: Styled + FluentBuilder>(&self, el: E) -> E {
        el.when_some(self.letter_spacing.filter(|v| *v > 0.), |el, v| {
            el.font_features(spacing::features(v))
        })
    }
}

// The four tabs share one undo point. Keep unrelated preferences out of
// both the snapshot and the write, even when another window changes them.
#[derive(Clone, PartialEq)]
struct Choices {
    typography: Typography,
    column_width: Option<f32>,
    readable_width: bool,
    editor_font_family: String,
    editor_font_size: f32,
    ui_font_size: f32,
}

impl From<&Settings> for Choices {
    fn from(s: &Settings) -> Self {
        Self {
            typography: s.typography.clone(),
            column_width: s.column_width,
            readable_width: s.readable_width,
            editor_font_family: s.editor_font_family.clone(),
            editor_font_size: s.editor_font_size,
            ui_font_size: s.ui_font_size,
        }
    }
}

impl Choices {
    fn apply(&self, s: &mut Settings) {
        s.typography = self.typography.clone();
        s.column_width = self.column_width;
        s.readable_width = self.readable_width;
        s.editor_font_family = self.editor_font_family.clone();
        s.editor_font_size = self.editor_font_size;
        s.ui_font_size = self.ui_font_size;
    }
}

#[derive(Default)]
struct Session(Option<(Choices, Choices)>);

impl Session {
    fn record(&mut self, before: Choices, next: Choices) {
        let original = self
            .0
            .take()
            .filter(|(_, last)| *last == before)
            .map_or(before, |(original, _)| original);
        self.0 = (next != original).then_some((original, next));
    }

    fn undo(&mut self, current: &Choices) -> Option<Choices> {
        // Never overwrite a newer typography change from a second window.
        if self.0.as_ref().is_some_and(|(_, last)| last != current) {
            self.0 = None;
        }
        self.0.as_ref().map(|(original, _)| original.clone())
    }
}

fn snippet(settings: &Settings) -> style_snippets::SnippetFile {
    let mut t = settings.typography.clone();
    t.body_size = Some(settings.editor_font_size);
    t.editor_font = Some(settings.editor_font_family.clone());
    t.ui_size = Some(settings.ui_font_size);
    style_snippets::SnippetFile {
        typography: Some(t),
        readable_width: settings
            .readable_width
            .then_some(settings.column_width.unwrap_or(720.)),
        ..Default::default()
    }
}

fn save_snippet(settings: &Settings, dir: &std::path::Path) -> anyhow::Result<String> {
    use std::io::Write;
    let data = serde_json::to_vec_pretty(&snippet(settings))?;
    std::fs::create_dir_all(dir)?;
    for index in 1..=style_snippets::MAX_ENTRIES {
        let name = format!("typography-{index}.json");
        match std::fs::File::create_new(dir.join(&name)) {
            Ok(mut file) => {
                file.write_all(&data)?;
                return Ok(name);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    anyhow::bail!("No free snippet name")
}

#[cfg(test)]
mod tests {
    use super::{
        save_snippet, style_snippets, Choices, Fonts, ResolvedStyle, Session, Settings, Typography,
    };

    fn profile() -> Settings {
        serde_json::from_str(
            r#"{
          "editor_font_size":17, "column_width":680, "ui_font_size":13,
          "editor_font_family":"Monaco", "soft_wrap":false,
          "typography":{
            "body_font":"Georgia", "body_fallback":"Times",
            "heading_font":"Avenir Next", "line_height":1.6,
            "heading_sizes":[36,28,null,null,null,null],
            "heading_weights":[700,null,null,null,null,null],
            "editor_size":15, "code_size":16, "ui_font":"Helvetica",
            "letter_spacing":0.5, "paragraph_spacing":12, "list_spacing":7,
            "align_left":true, "page_margin":20
          }
        }"#,
        )
        .unwrap()
    }

    #[test]
    fn rows_share_the_text_views_rhythm() {
        use super::Flow::*;
        let auto = Typography::default();
        let gap = |above, below| auto.flow_gap(16., above, below);
        assert_eq!(gap(Text, Text), 12.);
        assert_eq!(gap(Item, Item), 4.);
        assert_eq!(gap(Item, Text), 12.);
        // A new section stands clear of the one before and close to its own
        // text. Gaps collapse instead of adding up.
        let section = gap(Text, Heading(2));
        assert!((section - 16. * 4. / 3. * 1.6).abs() < 0.01);
        assert_eq!(section, gap(Item, Heading(2)));
        assert!(gap(Heading(2), Text) < gap(Text, Text));
        assert!(gap(Heading(1), Heading(2)) < section);
        assert_eq!(gap(Text, Rule), gap(Rule, Text));
        let chosen = Typography {
            paragraph_spacing: Some(30.),
            list_spacing: Some(0.),
            heading_sizes: Some(vec![None, Some(10.)]),
            ..Default::default()
        };
        assert_eq!(chosen.flow_gap(16., Text, Text), 30.);
        assert_eq!(chosen.flow_gap(16., Item, Item), 0.);
        assert_eq!(chosen.flow_gap(16., Text, Heading(2)), 30.);
        assert_eq!(chosen.flow_gap(16., Heading(2), Text), 3.5);
    }

    #[test]
    fn writing_typography_keeps_old_profiles_and_ignores_bad_preferences() {
        let old: Settings = serde_json::from_str(
            r#"{"editor_font_size":22,"editor_font_family":"Menlo","ui_font_size":11}"#,
        )
        .unwrap();
        assert_eq!(old.note_metrics(&old.typography).size, 22.);
        assert_eq!(old.page(&Default::default(), &[]).width, Some(720.));
        assert_eq!(old.typography.editor_size, None);
        let bad: Settings =
            serde_json::from_str(r#"{"editor_font_size":21,"typography":{"heading_sizes":[5]}}"#)
                .unwrap();
        assert_eq!(bad.editor_font_size, 21.);
        assert_eq!(bad.typography, Typography::default());
    }

    #[test]
    fn writing_typography_resolves_each_family_without_replacing_the_choice() {
        let mut fonts = Fonts {
            installed: vec!["Menlo".into(), "Times".into()],
            theme: "System".into(),
            defaults: profile().typography,
        };
        // The app preview must not inherit the active vault's explicit fonts.
        let app_preview = fonts.resolve_families(Typography::default());
        assert_eq!(app_preview.body_font.as_deref(), Some("System"));
        assert_eq!(app_preview.heading_sizes, None);
        let fallback = fonts.resolve(&Typography::default());
        assert_eq!(fallback.body_font.as_deref(), Some("Times"));
        assert_eq!(fallback.heading_font, fallback.body_font);
        assert_eq!(fallback.code_font.as_deref(), Some("Menlo"));
        assert_eq!(fallback.editor_font, fallback.code_font);
        assert_eq!(fallback.ui_font.as_deref(), Some("System"));
        fonts
            .installed
            .extend(["Avenir Next".into(), "Georgia".into(), "Helvetica".into()]);
        fonts.installed.sort();
        let mut sizes = vec![None; 6];
        sizes[1] = Some(24.);
        let restored = fonts.resolve(&Typography {
            heading_sizes: Some(sizes),
            ..Default::default()
        });
        assert_eq!(restored.body_font.as_deref(), Some("Georgia"));
        assert_eq!(restored.heading_font.as_deref(), Some("Avenir Next"));
        assert_eq!(
            &restored.heading_sizes.unwrap()[..2],
            &[Some(36.), Some(24.)]
        );
        assert_eq!(restored.ui_font.as_deref(), Some("Helvetica"));
    }

    #[test]
    fn writing_typography_obeys_page_classes_and_preserves_unrelated_settings() {
        let s = profile();
        let mut saved: Settings = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(saved.typography, s.typography);
        let mut style = ResolvedStyle {
            typography: s.typography.clone(),
            ..Default::default()
        };
        let page = saved.page(&style, &[]);
        assert_eq!(page.width, Some(680.));
        assert_eq!(page.margin, Some(20.));
        assert!(page.left);
        saved.readable_width = false;
        assert_eq!(saved.page(&style, &[]).width, None);
        for name in ["readable", "narrow"] {
            assert_eq!(saved.page(&style, &[name.into()]).width, Some(680.));
        }
        style.readable_width = Some(900.);
        assert_eq!(saved.page(&style, &[]).width, Some(900.));
        assert_eq!(
            saved.page(&style, &["narrow".into(), "wide".into()]).width,
            None
        );
        Choices::from(&Settings::default()).apply(&mut saved);
        assert!(!saved.soft_wrap);
        assert_eq!(saved.editor_font_size, crate::settings::DEFAULT_NOTE_SIZE);
        assert_eq!(saved.typography, Typography::default());
        Choices::from(&s).apply(&mut saved);
        assert_eq!(saved.column_width, Some(680.));
        assert_eq!(saved.typography, s.typography);
    }

    #[test]
    fn session_undo_spans_tabs_including_reset_and_expires_on_other_window_edits() {
        let mut session = Session::default();
        let mut s = profile();
        let original = Choices::from(&s);
        assert!(session.undo(&original).is_none());

        s.typography.code_size = Some(18.);
        let edited = Choices::from(&s);
        session.record(original.clone(), edited.clone());
        s.soft_wrap = true;
        let defaults = Choices::from(&Settings::default());
        defaults.apply(&mut s);
        session.record(edited.clone(), Choices::from(&s));
        session.undo(&defaults).unwrap().apply(&mut s);
        assert!(s.soft_wrap);
        assert!(Choices::from(&s) == original);
        session.record(defaults.clone(), Choices::from(&s));
        assert!(session.undo(&original).is_none());

        session.record(original, edited.clone());
        assert!(session.undo(&defaults).is_none());
        assert!(session.undo(&edited).is_none());
    }

    #[test]
    fn writing_typography_saves_new_files_for_global_or_local_reuse() {
        let dir = std::env::temp_dir().join(format!("rista-typography-{}", std::process::id()));
        let settings = profile();
        assert_eq!(save_snippet(&settings, &dir).unwrap(), "typography-1.json");
        assert_eq!(
            save_snippet(&Settings::default(), &dir).unwrap(),
            "typography-2.json"
        );
        let catalog = style_snippets::scan(&dir);
        assert!(catalog.warnings().is_empty());
        for dark in [true, false] {
            let style = style_snippets::resolve(
                &catalog,
                &["typography-2".into()],
                &["typography-1".into()],
                dark,
            );
            assert_eq!(style.readable_width, Some(680.));
            let t = style.typography;
            assert_eq!(t.body_size, Some(17.));
            assert_eq!(t.editor_font.as_deref(), Some("Monaco"));
            assert_eq!(t.ui_size, Some(13.));
            assert_eq!(t.line_height, Some(1.6));
            assert_eq!(t.editor_size, Some(15.));
            assert_eq!(t.code_size, Some(16.));
            assert_eq!(t.letter_spacing, Some(0.5));
            assert_eq!(t.list_spacing, Some(7.));
            assert_eq!(t.paragraph_spacing, Some(12.));
        }
    }
}
