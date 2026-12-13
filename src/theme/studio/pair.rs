//! Edits work on the source JSON so extensions, styling and unedited roles survive.
use crate::theme;
use anyhow::{ensure, Context, Result};
use gpui_kit::{component::Colorize, Hsla};
use serde_json::{json, Value};
use std::path::Path;

pub const ROLES: &[(&str, &str, &str)] = &[
    ("group_box.background", "Page", "Side"),
    ("background", "Background", "Bakgrunn"),
    ("sidebar.background", "Sidebar", "Sidepanel"),
    ("foreground", "Text", "Tekst"),
    ("sidebar.foreground", "Sidebar text", "Sidepaneltekst"),
    ("primary.background", "Accent", "Aksent"),
    ("primary.foreground", "On accent", "På aksent"),
    ("border", "Borders", "Kantlinjer"),
    ("selection", "Selection", "Markering"),
    ("link", "Links", "Lenker"),
    ("rista.tag", "Tags", "Emneknagger"),
    ("warning.background", "Highlight", "Utheving"),
    ("rista.callout", "Note callout", "Infoboks"),
    ("rista.code", "Code blocks", "Kodeblokker"),
    ("syntax.keyword", "Keyword", "Nøkkelord"),
    ("syntax.string", "String", "Tekststreng"),
    ("syntax.function", "Function", "Funksjon"),
    ("syntax.number", "Number", "Tall"),
    ("syntax.comment", "Comment", "Kommentar"),
    ("syntax.type", "Type", "Type"),
    ("syntax.operator", "Operator", "Operator"),
];

fn value<'a>(variant: &'a Value, key: &str) -> &'a Value {
    if let Some(token) = key.strip_prefix("syntax.") {
        &variant["highlight"]["syntax"][token]["color"]
    } else {
        &variant["colors"][key]
    }
}

pub fn set(variant: &mut Value, key: &str, color: Hsla) {
    let raw = color.to_rgb();
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    let mut hex = format!("#{:02x}{:02x}{:02x}", byte(raw.r), byte(raw.g), byte(raw.b));
    if byte(raw.a) != 255 {
        hex.push_str(&format!("{:02x}", byte(raw.a)));
    }
    if let Some(token) = key.strip_prefix("syntax.") {
        variant["highlight"]["syntax"][token]["color"] = hex.into();
        return;
    }
    let related: &[&str] = match key {
        "background" => &["title_bar.background", "status_bar.background"],
        "sidebar.background" => &["tab_bar.background"],
        "border" => &["sidebar.border", "input.border", "popover.border"],
        "primary.background" => &[
            "ring",
            "caret",
            "primary.hover.background",
            "primary.active.background",
            "list.active.border",
        ],
        "selection" => &["list.active.background"],
        "link" => &["link.hover", "link.active"],
        _ => &[],
    };
    for token in std::iter::once(&key).chain(related) {
        variant["colors"][token] = hex.clone().into();
    }
    match key {
        "group_box.background" => variant["highlight"]["editor.background"] = hex.into(),
        "foreground" => variant["highlight"]["editor.foreground"] = hex.into(),
        _ => {}
    }
}

pub fn color(variant: &Value, key: &str, fallback: &Value) -> Hsla {
    let aliases: &[&str] = match key {
        "rista.tag" => &["link", "primary.background"],
        "rista.code" => &["muted.background"],
        "rista.callout" => &["info.background"],
        "group_box.background" => &["background"],
        "link" => &["primary.background"],
        _ => &[],
    };
    for source in [variant, fallback] {
        for &token in std::iter::once(&key).chain(aliases) {
            if let Some(hex) = value(source, token)
                .as_str()
                .filter(|s| theme::valid_hex(s))
            {
                let swatch = Hsla::parse_hex(hex).expect("checked hex");
                // Match the blue fallback for low-chroma note callouts in Preview.
                if key == "rista.callout"
                    && key != token
                    && (1. - (2. * swatch.l - 1.).abs()) * swatch.s < 0.08
                {
                    return color(variant, "base.blue", fallback);
                }
                return swatch;
            }
        }
    }
    // Missing optional syntax roles use the bundled foreground.
    Hsla::parse_hex(fallback["colors"]["foreground"].as_str().unwrap()).unwrap()
}

#[derive(Clone)]
pub struct Pair(pub [Value; 2]);

impl Pair {
    pub fn with_import(&self, raw: &str) -> Result<(Self, String)> {
        let (parsed, json) = theme::parse_with_source(raw)?;
        let mut result = self.clone();
        let mut replaced = [false; 2];
        for (config, variant) in parsed.themes.iter().zip(json["themes"].as_array().unwrap()) {
            let i = usize::from(config.mode == gpui_kit::component::theme::ThemeMode::Light);
            ensure!(!replaced[i], "Choose a pack with one theme per appearance.");
            replaced[i] = true;
            result.0[i] = variant.clone();
        }
        let name = json["name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&parsed.themes[0].name);
        Ok((result, name.to_owned()))
    }

    pub fn pack(&self, name: &str) -> Result<Value> {
        let name = name.trim();
        ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "Enter a theme name."
        );
        ensure!(name != "Rísta", "Rísta is a reserved palette name.");
        let mut variants = self.0.clone();
        for (variant, suffix) in variants.iter_mut().zip(["Night", "Day"]) {
            variant["name"] = format!("{name} {suffix}").into();
            variant["is_default"] = false.into();
        }
        let pack = json!({"name":name,"themes":variants});
        theme::parse_custom(&pack.to_string())?;
        Ok(pack)
    }
}

/// Reserve the target name without replacing an existing theme or export.
pub fn write_new(path: &Path, pack: &Value) -> Result<()> {
    use std::io::Write;
    let bytes = serde_json::to_vec_pretty(pack)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .context("Choose a new, writable file.")?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(())
}

pub fn install(dir: &Path, pack: &Value) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    for i in 1..10000 {
        let path = dir.join(format!("palette-{i}.json"));
        if !path.try_exists()? {
            return write_new(&path, pack);
        }
    }
    anyhow::bail!("No available theme filename.")
}

/// WCAG relative luminance, after compositing translucent ink onto the paper.
pub fn contrast(ink: Hsla, paper: Hsla) -> f32 {
    let mut ink = ink.to_rgb();
    let paper = paper.to_rgb();
    let blend = |i: f32, p: f32| i * ink.a + p * (1. - ink.a);
    ink.r = blend(ink.r, paper.r);
    ink.g = blend(ink.g, paper.g);
    ink.b = blend(ink.b, paper.b);
    let linear = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance =
        |c: gpui_kit::Rgba| linear(c.r) * 0.2126 + linear(c.g) * 0.7152 + linear(c.b) * 0.0722;
    let (a, b) = (luminance(ink), luminance(paper));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
