//! A personal transfer describes choices, never a Settings file or a vault path.
//! The receiver supplies the vault. Missing fields preserve local inheritance.
use crate::scoped_preferences::Bindings;
use crate::settings::{Language, Settings};
use crate::{hotkeys, style_snippets, theme};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

mod files;
mod panel;
mod portable;
#[cfg(test)]
mod tests;

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ROWS: usize = 512;
const OS: &str = std::env::consts::OS;
const GROUPS: [&str; 6] = [
    "app",
    "vault",
    "themes",
    "snippets",
    "shortcuts",
    "vault_shortcuts",
];
static BUILTINS: LazyLock<Value> = LazyLock::new(theme::builtin_json);

fn envelope() -> Value {
    json!({"format":"rista-preferences","version":1,"platform":OS})
}

fn decode(bytes: &[u8]) -> Result<Value> {
    ensure!(bytes.len() <= MAX_BYTES, "size");
    let profile: Value = serde_json::from_slice(bytes)?;
    ensure!(
        profile["format"] == "rista-preferences" && profile["version"].as_u64() == Some(1),
        "format"
    );
    let mut count = 0;
    for (group, entries) in profile.as_object().unwrap() {
        if matches!(group.as_str(), "format" | "version" | "platform") {
            continue;
        }
        if GROUPS.contains(&group.as_str()) {
            ensure!(entries.is_object(), "section");
        }
        count += entries.as_object().map_or(1, |map| map.len().max(1));
    }
    ensure!(count <= MAX_ROWS, "items");
    Ok(profile)
}

// The same closed list controls reading, applying and undoing app values.
// Never serialize the surrounding Settings or flatten unknown vault fields.
macro_rules! preferences {
    ($($field:ident),*) => {
        fn app_values(s: &Settings) -> Value {
            let mut map = json!({});
            $(map[stringify!($field)] = json!(s.$field);)*
            map
        }
        fn set_app(s: &mut Settings, key: &str, value: Value) -> Result<()> {
            match key {
                $(stringify!($field) => s.$field = serde_json::from_value(value)?,)*
                _ => anyhow::bail!("unknown preference"),
            }
            Ok(())
        }
    };
}
preferences!(
    language,
    appearance,
    dark_theme,
    light_theme,
    enabled_style_snippets,
    editor_font_family,
    editor_font_size,
    ui_font_size,
    density,
    typography,
    column_width,
    readable_width,
    soft_wrap,
    show_line_numbers,
    tab_size,
    focus_mode,
    focus_dimming,
    typewriter_mode,
    preview_follows_source,
    graph_colors,
    local_graph_depth,
    graph_hidden,
    tree_sort,
    folder_file_list,
    show_other_files,
    link_format
);

fn current(
    settings: &Settings,
    root: Option<&Path>,
    keys: &Bindings,
    themes: &HashMap<String, Value>,
    snippets: &style_snippets::Catalog,
) -> Value {
    let mut profile = envelope();
    profile["app"] = app_values(settings);
    profile["shortcuts"] = json!(keys);
    if let Some(scope) = root.and_then(|r| settings.vault_preferences.get(r)) {
        for (key, value) in &scope.values {
            if key != "language" && profile["app"].get(key).is_some() {
                profile["vault"][key] = value.clone();
            }
        }
        profile["vault_shortcuts"] = json!(scope.bindings);
    }
    for (name, variant) in themes {
        if !portable::builtin(name) {
            profile["themes"][name] = portable::palette(name, variant).unwrap_or(Value::Null);
        }
    }
    for (name, snippet) in snippets.entries() {
        profile["snippets"][name] = json!(snippet.file);
    }
    profile
}

#[derive(Debug, PartialEq, Eq)]
enum Status {
    Export,
    Add,
    Conflict,
    Same,
    Skip,
}

struct Row {
    group: String,
    name: String,
    value: Value,
    status: Status,
    note: String,
    selected: bool,
}

impl Row {
    fn enabled(&self) -> bool {
        matches!(self.status, Status::Export | Status::Add | Status::Conflict)
    }
}

fn same(local: &Value, group: &str, name: &str, value: &Value) -> bool {
    local[group].get(name).is_some_and(|old| {
        old == value
            || (matches!(group, "app" | "vault")
                && portable::preference(name, old).as_ref() == Some(value))
    })
}

fn review(
    profile: &Value,
    local: &Value,
    vault: bool,
    fonts: &[String],
    l: Language,
    export: bool,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let platform = profile["platform"].as_str().unwrap_or_default();
    for (group, name, value) in entries(profile) {
        let old = local[group].get(name);
        let candidate = if !vault && group.starts_with("vault") {
            Err(l.text("Open the target vault first.", "Åpne målhvelvet først."))
        } else {
            portable::checked(group, name, value, platform, l)
        };
        let mut note = String::new();
        let (status, value) = match candidate {
            Err(reason) => {
                note = reason.into();
                (Status::Skip, Value::Null)
            }
            Ok(value) => {
                let mut status = if export {
                    Status::Export
                } else if same(local, group, name, &value) {
                    Status::Same
                } else if (group == "themes" && portable::builtin(name))
                    || (old.is_some() && matches!(group, "themes" | "snippets"))
                {
                    note = l
                        .text(
                            "Name conflict. Keeping the local file.",
                            "Navnekonflikt. Beholder den lokale filen.",
                        )
                        .into();
                    Status::Skip
                } else if old.is_some() {
                    Status::Conflict
                } else {
                    Status::Add
                };
                if status != Status::Skip {
                    if let Some(missing) = portable::missing_fonts(name, &value, fonts) {
                        note = if export
                            && name == "editor_font_family"
                            && matches!(group, "app" | "vault")
                        {
                            // Match the Source font resolution for this scope. The requested
                            // family is already shown in the export row.
                            let fallback = local[group]["typography"]["editor_fallback"]
                                .as_str()
                                .or_else(|| local["app"]["typography"]["editor_fallback"].as_str())
                                .filter(|name| fonts.iter().any(|font| font == name))
                                .unwrap_or_else(|| {
                                    crate::settings::resolve_editor_font("SF Mono", fonts)
                                });
                            if fonts.iter().any(|font| font == fallback) {
                                format!(
                                    "{} {fallback}",
                                    l.text(
                                        "Unavailable here. Using",
                                        "Ikke tilgjengelig her. Bruker"
                                    )
                                )
                            } else {
                                l.text("Unavailable here", "Ikke tilgjengelig her").into()
                            }
                        } else if !export
                            && matches!(group, "app" | "vault")
                            && name == "editor_font_family"
                        {
                            status = Status::Skip;
                            format!(
                                "{missing} · {}",
                                l.text(
                                    "Missing font. Keeping local font.",
                                    "Skrift mangler. Beholder lokal skrift.",
                                )
                            )
                        } else {
                            format!(
                                "{missing} · {}",
                                l.text(
                                    "Missing font. Uses local fallback",
                                    "Skrift mangler. Bruker lokal reserve",
                                )
                            )
                        };
                    }
                }
                (status, value)
            }
        };
        rows.push(Row {
            group: group.into(),
            name: name.to_owned(),
            value,
            selected: status == Status::Add,
            status,
            note,
        });
    }
    for group in profile.as_object().into_iter().flat_map(|obj| obj.keys()) {
        if !GROUPS.contains(&group.as_str())
            && !matches!(group.as_str(), "format" | "version" | "platform")
        {
            rows.push(Row {
                group: String::new(),
                name: group.clone(),
                value: Value::Null,
                status: Status::Skip,
                note: l.text("Unknown section", "Ukjent del").into(),
                selected: false,
            });
        }
    }
    rows
}

fn selection(rows: &[Row]) -> Value {
    let mut profile = envelope();
    for row in rows.iter().filter(|r| r.enabled() && r.selected) {
        profile[&row.group][&row.name] = row.value.clone();
    }
    profile
}

// Local-only undo remembers just changed fields. Absent keys are different
// from explicit nulls (unbound shortcuts, automatic column width).
#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Receipt {
    root: Option<PathBuf>,
    before: Value,
    after: Value,
}

fn entries(profile: &Value) -> impl Iterator<Item = (&str, &str, &Value)> {
    GROUPS.into_iter().flat_map(move |group| {
        profile[group]
            .as_object()
            .into_iter()
            .flatten()
            .map(move |(k, v)| (group, k.as_str(), v))
    })
}

impl Receipt {
    fn new(local: &Value, after: Value, root: Option<&Path>) -> Self {
        let mut before = envelope();
        let mut target = None;
        for (group, name, _) in entries(&after) {
            if group.starts_with("vault") {
                target = root.map(Path::to_owned);
            }
            if let Some(old) = local[group].get(name) {
                before[group][name] = old.clone();
            }
        }
        Self {
            root: target,
            before,
            after,
        }
    }

    fn matches(&self, current: &Value, root: Option<&Path>) -> bool {
        (self.root.is_none() || self.root.as_deref() == root)
            && entries(&self.after).all(|(group, name, value)| same(current, group, name, value))
    }

    fn patch(&self, settings: &mut Settings, keys: &mut Bindings, undo: bool) -> Result<()> {
        for (group, name, after) in entries(&self.after) {
            let next = if undo {
                self.before[group].get(name)
            } else {
                Some(after)
            };
            // Refuse a change we would not be able to restore.
            for value in [Some(after), self.before[group].get(name)]
                .into_iter()
                .flatten()
            {
                portable::checked(group, name, value, OS, Language::English)
                    .map_err(anyhow::Error::msg)?;
            }
            match group {
                "app" => set_app(
                    settings,
                    name,
                    next.cloned()
                        .ok_or_else(|| anyhow::anyhow!("missing value"))?,
                )?,
                "shortcuts" => patch_key(keys, name, next)?,
                "vault" | "vault_shortcuts" => {
                    let root = self
                        .root
                        .as_ref()
                        .ok_or_else(|| anyhow::anyhow!("no vault"))?;
                    let scope = settings.vault_preferences.entry(root.clone()).or_default();
                    if group == "vault_shortcuts" {
                        patch_key(&mut scope.bindings, name, next)?;
                    } else if let Some(v) = next {
                        scope.values.insert(name.to_owned(), v.clone());
                    } else {
                        scope.values.remove(name);
                    }
                    if *scope == Default::default() {
                        settings.vault_preferences.remove(root);
                    }
                }
                _ => ensure!(self.before[group].get(name).is_none(), "asset conflict"),
            }
        }
        Ok(())
    }
}

fn patch_key(keys: &mut Bindings, name: &str, value: Option<&Value>) -> Result<()> {
    if let Some(value) = value {
        keys.insert(name.to_owned(), serde_json::from_value(value.clone())?);
    } else {
        keys.remove(name);
    }
    Ok(())
}

fn missing_asset<'a>(selected: &'a Value, local: &Value) -> Option<&'a str> {
    for (group, key, value) in entries(selected) {
        if !matches!(group, "app" | "vault") {
            continue;
        }
        if let Some(mode) = key.strip_suffix("_theme") {
            let name = value.as_str()?;
            if !BUILTINS["themes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["name"] == name && v["mode"] == mode)
                && local["themes"][name]["mode"] != mode
                && selected["themes"][name]["mode"] != mode
            {
                return Some(name);
            }
        }
        if key == "enabled_style_snippets" {
            for name in value.as_array()?.iter().filter_map(Value::as_str) {
                if local["snippets"].get(name).is_none() && selected["snippets"].get(name).is_none()
                {
                    return Some(name);
                }
            }
        }
    }
    None
}
