//! Local gallery. Only an explicit install adds a listing to the theme catalog.
mod store;
#[cfg(test)]
mod tests;
mod view;

use crate::settings::Language;
use crate::theme::{self, studio::pair};
use anyhow::{ensure, Context, Result};
use gpui_kit::{component::Colorize, Hsla};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
pub(super) use store::register;
use store::{browse, change, Change, Item};
pub(crate) use view::open;

const EXAMPLES: [&str; 3] = [
    include_str!("../../docs/fixtures/theme-gallery/tidepool.json"),
    include_str!("../../docs/fixtures/theme-gallery/hearth.json"),
    include_str!("../../docs/fixtures/theme-gallery/linen.json"),
];
const LIMIT: usize = 64 * 1024;
const MODES: [&str; 2] = ["dark", "light"];

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Style {
    Cool,
    Warm,
    Quiet,
}

impl Style {
    fn label(self, l: Language) -> &'static str {
        match self {
            Self::Cool => l.text("Cool", "Kjølig"),
            Self::Warm => l.text("Warm", "Varm"),
            Self::Quiet => l.text("Quiet", "Dempet"),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Entry {
    format: u32,
    id: String,
    revision: u32,
    name: String,
    creator: String,
    licence: String,
    style: Style,
    themes: Vec<Value>,
}

impl Entry {
    fn variant(&self, mode: &str) -> Option<&Value> {
        self.themes.iter().find(|v| v["mode"] == mode)
    }

    fn matches(&self, query: &str, mode: Option<&str>, style: Option<Style>) -> bool {
        mode.is_none_or(|m| self.variant(m).is_some())
            && style.is_none_or(|s| s == self.style)
            && [&self.name, &self.creator, &self.licence, &self.id]
                .iter()
                .any(|field| field.to_lowercase().contains(&query.trim().to_lowercase()))
    }

    fn same_palette(&self, other: &Self) -> bool {
        self.id == other.id
            && self.creator == other.creator
            && self.name == other.name
            && MODES.iter().all(|m| {
                self.variant(m).map(|v| &v["name"]) == other.variant(m).map(|v| &v["name"])
            })
    }

    fn pack(&self) -> Value {
        json!({"name": self.name, "themes": self.themes})
    }
}

fn valid_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 80
        && text == text.trim()
        && !text.chars().any(char::is_control)
}

fn valid_id(id: &str) -> bool {
    (1..=48).contains(&id.len())
        && id.as_bytes()[0].is_ascii_lowercase()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

// Sparse exports inherit the matching Graphite variant. The same expanded JSON
// drives the sample, the real note and the portable file written on install.
static BASES: LazyLock<[Value; 2]> = LazyLock::new(|| {
    let builtins = theme::builtin_json();
    [theme::NIGHT_THEME_NAME, theme::DAY_THEME_NAME].map(|name| {
        builtins["themes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == name)
            .unwrap()
            .clone()
    })
});

fn overlay(target: &mut Value, patch: &Value) -> Result<()> {
    for (key, value) in patch.as_object().context("Expected colour roles")? {
        let role = target.get_mut(key).context("Unknown role")?;
        if role.is_object() {
            overlay(role, value)?;
        } else {
            ensure!(
                value.as_str().is_some_and(theme::valid_hex),
                "Invalid colour"
            );
            *role = value.clone();
        }
    }
    Ok(())
}

fn expand(variant: &Value) -> Result<Value> {
    let name = variant["name"].as_str().context("Missing variant name")?;
    ensure!(
        valid_text(name) && !matches!(name, "Rísta Night" | "Rísta Day"),
        "Invalid name"
    );
    let side = MODES
        .iter()
        .position(|&m| variant["mode"] == m)
        .context("Unknown appearance")?;
    let mut base = BASES[side].clone();
    let colors = variant["colors"].as_object().context("Expected colours")?;
    ensure!(!colors.is_empty(), "No colours");
    // Link related roles as in the editor, then honour every explicit override.
    for &(role, _, _) in pair::ROLES {
        if let Some(value) = colors.get(role) {
            ensure!(!role.starts_with("syntax."), "Expected syntax in highlight");
            let hex = value
                .as_str()
                .filter(|v| theme::valid_hex(v))
                .context("Invalid colour")?;
            pair::set(&mut base, role, Hsla::parse_hex(hex)?);
        }
    }
    for (key, value) in variant.as_object().context("Expected variant")? {
        match key.as_str() {
            "colors" | "highlight" => overlay(&mut base[key], value)?,
            "name" => base["name"] = value.clone(),
            "mode" => {}
            "is_default" if value == false => {}
            "radius" | "radius.lg" if value.as_u64().is_some_and(|n| n <= 32) => {
                base[key] = value.clone()
            }
            _ => anyhow::bail!("Unsupported palette field"),
        }
    }
    Ok(base)
}

fn parse(raw: &str) -> Result<Entry> {
    ensure!(raw.len() <= LIMIT, "Oversized entry");
    let mut entry: Entry = serde_json::from_str(raw)?;
    ensure!(
        entry.format == 1
            && entry.revision > 0
            && valid_id(&entry.id)
            && [&entry.name, &entry.creator, &entry.licence]
                .iter()
                .all(|s| valid_text(s)),
        "Invalid metadata"
    );
    ensure!(
        (1..=2).contains(&entry.themes.len()),
        "Expected one or two variants"
    );
    entry.themes = entry.themes.iter().map(expand).collect::<Result<_>>()?;
    ensure!(
        entry.themes.len() == 1 || entry.themes[0]["mode"] != entry.themes[1]["mode"],
        "Duplicate appearance"
    );
    theme::parse_custom(&entry.pack().to_string())?;
    Ok(entry)
}
