//! The public contract is strict JSON. Only the host interprets actions.
use super::{
    validate_id, validate_text, Localized, MAX_COMMANDS, MAX_MANIFEST_BYTES, MAX_NAME_BYTES,
};
use crate::settings::Language;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

#[path = "access.rs"]
mod access;
pub use access::{forget, Access, Choices};

pub const API_VERSION: u32 = 2;

pub fn safe_mode() -> bool {
    std::env::var_os("RISTA_SAFE_MODE").is_some_and(|value| value == "1")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
    pub path: PathBuf,
    pub plugin: Plugin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plugin {
    pub api_version: u32,
    pub id: String,
    pub version: String,
    pub name: Localized,
    pub permissions: Vec<Capability>,
    pub commands: Vec<Command>,
    #[serde(default)]
    pub settings: Vec<Setting>,
    #[serde(default)]
    pub views: Vec<View>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Message,
    Insert,
    Panel,
    Settings,
}

impl Capability {
    pub fn description(self, language: Language) -> &'static str {
        match self {
            Self::Message => language.text("Show a status message", "Vis en statusmelding"),
            Self::Insert => language.text(
                "Insert text in the active note",
                "Sett inn tekst i aktivt notat",
            ),
            Self::Panel => language.text("Show a custom panel", "Vis et egendefinert panel"),
            Self::Settings => language.text(
                "Save plugin options for this vault",
                "Lagre valg for utvidelsen i dette hvelvet",
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub id: String,
    pub name: Localized,
    pub when: Option<String>,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Message(Localized),
    Insert(Localized),
    Panel(String),
}

impl Action {
    pub fn capability(&self) -> Capability {
        match self {
            Self::Message(_) => Capability::Message,
            Self::Insert(_) => Capability::Insert,
            Self::Panel(_) => Capability::Panel,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub id: String,
    pub name: Localized,
    pub default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub id: String,
    pub name: Localized,
    pub body: Localized,
    #[serde(default)]
    pub settings: Vec<String>,
}

/// Directory previews and local discovery must accept exactly the same packages.
pub fn parse(bytes: &[u8]) -> Result<Plugin, String> {
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("manifest exceeds the 64 KiB limit".into());
    }
    let plugin: Plugin = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if plugin.api_version != API_VERSION {
        return Err(format!("unsupported api_version {}", plugin.api_version));
    }
    validate_id("plugin id", &plugin.id)?;
    localized(&plugin.name, MAX_NAME_BYTES)?;
    validate_text("version", &plugin.version, 64, false)?;
    if !plugin
        .version
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b".+-".contains(&c))
    {
        return Err("invalid version".into());
    }
    if plugin.commands.is_empty()
        || plugin.commands.len() > MAX_COMMANDS
        || plugin.views.len() > 16
        || plugin.settings.len() > 16
    {
        return Err("expected 1–64 commands, up to 16 views and 16 settings".into());
    }
    let mut required = HashSet::new();
    let settings = entries(plugin.settings.iter().map(|s| (&s.id, &s.name)))?;
    if !settings.is_empty() {
        required.insert(Capability::Settings);
    }
    let views = entries(plugin.views.iter().map(|v| (&v.id, &v.name)))?;
    for view in &plugin.views {
        localized(&view.body, 4096)?;
        let mut used = HashSet::new();
        if view
            .settings
            .iter()
            .any(|id| !settings.contains(id.as_str()) || !used.insert(id))
        {
            return Err("unknown or duplicate view setting".into());
        }
    }
    entries(plugin.commands.iter().map(|c| (&c.id, &c.name)))?;
    let mut referenced = HashSet::new();
    for command in &plugin.commands {
        if command
            .when
            .as_ref()
            .is_some_and(|id| !settings.contains(id.as_str()))
        {
            return Err("unknown command setting".into());
        }
        required.insert(command.action.capability());
        match &command.action {
            Action::Panel(id) => {
                referenced.insert(id.as_str());
            }
            Action::Message(message) => localized(message, MAX_NAME_BYTES)?,
            Action::Insert(text) => localized(text, 4096)?,
        }
    }
    if views != referenced {
        return Err("panel commands must reference exactly the declared views".into());
    }
    if required.len() != plugin.permissions.len()
        || required != plugin.permissions.iter().copied().collect()
    {
        return Err("permissions must match the actions and settings exactly".into());
    }
    Ok(plugin)
}

fn entries<'a>(
    items: impl Iterator<Item = (&'a String, &'a Localized)>,
) -> Result<HashSet<&'a str>, String> {
    let mut ids = HashSet::new();
    for (id, name) in items {
        validate_id("id", id)?;
        localized(name, MAX_NAME_BYTES)?;
        if !ids.insert(id.as_str()) {
            return Err(format!("duplicate id {id}"));
        }
    }
    Ok(ids)
}

fn localized(value: &Localized, max: usize) -> Result<(), String> {
    for text in [&value.en, &value.nb] {
        validate_text("text", text, max, false)?;
        if text.trim().is_empty()
            || text
                .chars()
                .any(|c| c.is_control() && !(max > MAX_NAME_BYTES && matches!(c, '\n' | '\t')))
        {
            return Err("expected visible localized text".into());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests_v2.rs"]
mod tests;
