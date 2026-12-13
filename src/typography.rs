//! Resolve app defaults, enabled snippets and note overrides without changing
//! any requested family name on disk.
mod panel;
pub(crate) mod spacing;

use crate::settings::{resolve_editor_font, Settings};
use crate::style_snippets::{self, merge_typography, ResolvedStyle, Typography};
use gpui_kit::component::{ActiveTheme, Theme};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
pub(crate) use panel::{entry, open};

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
}

impl Typography {
    pub fn spaced<E: Styled + FluentBuilder>(&self, el: E) -> E {
        el.when_some(self.letter_spacing.filter(|v| *v > 0.), |el, v| {
            el.font_features(spacing::features(v))
        })
    }
}

fn reset(target: &mut Settings, source: &Settings) {
    target.typography = source.typography.clone();
    target.column_width = source.column_width;
    target.readable_width = source.readable_width;
    target.editor_font_family = source.editor_font_family.clone();
    target.editor_font_size = source.editor_font_size;
    target.ui_font_size = source.ui_font_size;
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
    use super::{reset, save_snippet, style_snippets, Fonts, ResolvedStyle, Settings, Typography};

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
        reset(&mut saved, &Settings::default());
        assert!(!saved.soft_wrap);
        assert_eq!(saved.editor_font_size, 14.);
        assert_eq!(saved.typography, Typography::default());
        reset(&mut saved, &s);
        assert_eq!(saved.column_width, Some(680.));
        assert_eq!(saved.typography, s.typography);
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
