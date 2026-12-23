//! Preferences are local to this machine. Only an explicit note style edit
//! touches Markdown. The window manager always owns the unprojected defaults.
use crate::settings::{Language, Settings};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

mod classes;
mod panel;
pub(crate) use panel::{panel, preference_label};

pub(crate) type Bindings = BTreeMap<String, Option<String>>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Overrides {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: Bindings,
    #[serde(flatten)]
    pub(crate) values: BTreeMap<String, Value>,
}

// Only fields on this list AND in the current Settings schema participate.
// Keep the keymap separate: a null binding means explicitly unbound.
// A name is the one on the settings page that changes the value.
pub(crate) const FIELDS: &[(&str, &str, &str)] = &[
    ("appearance", "Appearance", "Utseende"),
    ("dark_theme", "Dark palette", "Mørk palett"),
    ("light_theme", "Light palette", "Lys palett"),
    ("enabled_style_snippets", "Style snippets", "Stilutdrag"),
    (
        "editor_font_family",
        "Source font",
        "Skrifttype i kildevisning",
    ),
    (
        "editor_font_size",
        "Note text size",
        "Tekststørrelse i notater",
    ),
    ("ui_font_size", "Interface size", "Størrelse på grensesnitt"),
    ("density", "Workspace density", "Tetthet i arbeidsområdet"),
    ("typography", "Typography", "Typografi"),
    ("column_width", "Column width", "Spaltebredde"),
    ("focus_dimming", "Focus dimming", "Demping i fokusmodus"),
    ("readable_width", "Readable width", "Lesebredde"),
    ("soft_wrap", "Soft wrap", "Tekstbryting"),
    ("show_line_numbers", "Line numbers", "Linjenumre"),
    ("tab_size", "Tab size", "Tabulatorbredde"),
    ("focus_mode", "Focus mode", "Fokusmodus"),
    ("typewriter_mode", "Typewriter mode", "Skrivemaskinmodus"),
    ("preview_follows_source", "Follow source", "Følg kilden"),
    ("properties_visibility", "Properties", "Egenskaper"),
    ("graph_colors", "Graph colours", "Graffarger"),
    (
        "local_graph_depth",
        "Local graph depth",
        "Dybde i lokal graf",
    ),
    ("graph_hidden", "Graph shows", "Grafen viser"),
    ("tree_sort", "File order", "Filrekkefølge"),
    ("folder_file_list", "Folder file list", "Filliste i mappe"),
    (
        "show_other_files",
        "Show non-Markdown files",
        "Vis andre filer enn Markdown",
    ),
    ("link_format", "Link format", "Lenkeformat"),
    ("user_ignore_filters", "Ignored paths", "Ignorerte stier"),
    ("attachments_dir", "Attachment folder", "Vedleggsmappe"),
    ("templates_dir", "Template folder", "Malmappe"),
    ("folder_templates", "Folder templates", "Mappemaler"),
    ("period_templates", "Periodic templates", "Periodiske maler"),
    (
        "unique_note_dir",
        "Unique note folder",
        "Mappe for unike notater",
    ),
    (
        "unique_note_format",
        "Unique note format",
        "Format for unike notater",
    ),
    ("daily_dir", "Daily note folder", "Mappe for dagsnotater"),
    (
        "daily_format",
        "Daily note format",
        "Format for dagsnotater",
    ),
    ("weekly_dir", "Weekly note folder", "Mappe for ukesnotater"),
    (
        "weekly_format",
        "Weekly note format",
        "Format for ukesnotater",
    ),
    (
        "monthly_dir",
        "Monthly note folder",
        "Mappe for månedsnotater",
    ),
    (
        "monthly_format",
        "Monthly note format",
        "Format for månedsnotater",
    ),
    (
        "quarterly_dir",
        "Quarterly note folder",
        "Mappe for kvartalsnotater",
    ),
    (
        "quarterly_format",
        "Quarterly note format",
        "Format for kvartalsnotater",
    ),
    ("yearly_dir", "Yearly note folder", "Mappe for årsnotater"),
    (
        "yearly_format",
        "Yearly note format",
        "Format for årsnotater",
    ),
];

impl Overrides {
    fn project(&self, settings: &mut Value) {
        for &(key, _, _) in FIELDS {
            if let (Some(target), Some(value)) = (settings.get_mut(key), self.values.get(key)) {
                if let (Some(current), Some(patch)) = (target.as_object_mut(), value.as_object()) {
                    for (name, item) in patch {
                        if item.is_null() && matches!(key, "period_templates" | "folder_templates")
                        {
                            current.remove(name);
                        } else {
                            current.insert(name.clone(), item.clone());
                        }
                    }
                } else {
                    target.clone_from(value);
                }
            }
        }
    }

    fn rows(&self, settings: &Settings, language: Language) -> Vec<panel::Row> {
        let mut values = serde_json::to_value(settings).unwrap_or_default();
        FIELDS
            .iter()
            .filter_map(|&(key, en, no)| {
                Some(panel::Row {
                    key,
                    label: language.text(en, no),
                    value: values.get_mut(key)?.take(),
                    overridden: self.values.contains_key(key),
                })
            })
            .collect()
    }
}

pub(crate) fn reset(settings: &mut Settings, root: Option<&Path>, key: &str) {
    if !FIELDS.iter().any(|field| field.0 == key) {
        return;
    }
    if let Some(root) = root {
        if let Some(overrides) = settings.vault_preferences.get_mut(root) {
            overrides.values.remove(key);
            if *overrides == Overrides::default() {
                settings.vault_preferences.remove(root);
            }
        }
    } else if let (Ok(mut values), Ok(defaults)) = (
        serde_json::to_value(&*settings),
        serde_json::to_value(Settings::default()),
    ) {
        if let Some(value) = defaults.get(key) {
            values[key] = value.clone();
            if let Ok(restored) = serde_json::from_value(values) {
                *settings = restored;
            }
        }
    }
}

impl Settings {
    /// Do not carry the vault map into document or workspace snapshots.
    pub(crate) fn for_vault(mut self, root: Option<&Path>) -> Self {
        let vaults = std::mem::take(&mut self.vault_preferences);
        let Some(overrides) = root.and_then(|path| vaults.get(path)) else {
            return self;
        };
        let Ok(mut settings) = serde_json::to_value(&self) else {
            return self;
        };
        overrides.project(&mut settings);
        serde_json::from_value(settings).unwrap_or(self)
    }
}

pub(crate) enum Change<'a> {
    Edit(&'a Path),
    Import(&'a Path),
}

fn write_override(
    patch: &mut serde_json::Map<String, Value>,
    key: &str,
    next: Option<&Value>,
    inherited: Option<&Value>,
    explicit: bool,
) {
    if !explicit && next == inherited {
        patch.remove(key);
    } else {
        patch.insert(key.to_owned(), next.cloned().unwrap_or(Value::Null));
    }
}

// Use the same serialized snapshots as the shared three-way merge. Restore
// changed vault fields to their baseline in the input to that merge, so
// their effective values can never be written back over the app defaults.
pub(crate) fn capture(
    change: Change<'_>,
    baseline: &Value,
    updated: &mut Value,
    app: &mut Value,
) -> bool {
    let (root, explicit) = match change {
        Change::Edit(path) => (path, false),
        Change::Import(path) => (path, true),
    };
    let path = root.to_string_lossy();
    let mut changed = false;
    for &(key, _, _) in FIELDS {
        let (Some(old), Some(new)) = (baseline.get(key), updated.get_mut(key)) else {
            continue;
        };
        if old == new {
            continue;
        }
        let inherited = app.get(key).cloned();
        let vault = &mut app["vault_preferences"][path.as_ref()];
        if !vault.is_object() {
            *vault = serde_json::json!({});
        }
        let patch = vault.as_object_mut().expect("vault overrides are a map");
        let next = std::mem::replace(new, old.clone());
        if let (Some(previous), Some(updated)) = (old.as_object(), next.as_object()) {
            // A folder rule or heading edit must not pin unrelated defaults.
            let mut entries = patch
                .remove(key)
                .and_then(|value| match value {
                    Value::Object(map) => Some(map),
                    _ => None,
                })
                .unwrap_or_default();
            for name in previous
                .keys()
                .chain(updated.keys().filter(|k| !previous.contains_key(*k)))
            {
                if previous.get(name) != updated.get(name) {
                    let default = inherited.as_ref().and_then(|v| v.get(name));
                    write_override(&mut entries, name, updated.get(name), default, explicit);
                }
            }
            if !entries.is_empty() {
                patch.insert(key.to_owned(), Value::Object(entries));
            }
        } else {
            write_override(patch, key, Some(&next), inherited.as_ref(), explicit);
        }
        if patch.is_empty() {
            if let Some(vaults) = app["vault_preferences"].as_object_mut() {
                vaults.remove(path.as_ref());
            }
        }
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests;
