//! Preferences are local to this machine. Only an explicit note style edit
//! touches Markdown. The window manager always owns the unprojected defaults.
use crate::settings::{Language, Settings};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

mod classes;
mod panel;
pub(crate) use panel::button;

pub(crate) type Bindings = BTreeMap<String, Option<String>>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Overrides {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: Bindings,
    #[serde(flatten)]
    values: BTreeMap<String, Value>,
}

// Only fields on this list AND in the current Settings schema participate.
// Keep the keymap separate: a null binding means explicitly unbound.
const FIELDS: &[(&str, &str, &str)] = &[
    ("appearance", "Appearance", "Utseende"),
    ("dark_theme", "Dark palette", "Mørk palett"),
    ("light_theme", "Light palette", "Lys palett"),
    ("enabled_style_snippets", "Style snippets", "Stilutdrag"),
    ("editor_font_family", "Editor font", "Skrift i redigering"),
    ("editor_font_size", "Editor size", "Skriftstørrelse"),
    ("ui_font_size", "Interface size", "Grensesnittstørrelse"),
    ("density", "Workspace density", "Tetthet"),
    ("typography", "Typography", "Typografi"),
    ("column_width", "Column width", "Kolonnebredde"),
    ("focus_dimming", "Focus dimming", "Demping i fokusmodus"),
    ("readable_width", "Readable width", "Lesebredde"),
    ("soft_wrap", "Wrap lines", "Linjebryting"),
    ("show_line_numbers", "Line numbers", "Linjenumre"),
    ("tab_size", "Tab width", "Tabulatorbredde"),
    ("focus_mode", "Focus mode", "Fokusmodus"),
    ("typewriter_mode", "Typewriter mode", "Skrivemaskinmodus"),
    ("preview_follows_source", "Follow source", "Følg kilden"),
    ("properties_visibility", "Properties", "Egenskaper"),
    ("graph_colors", "Graph colors", "Graffarger"),
    ("local_graph_depth", "Graph depth", "Grafdybde"),
    ("tree_sort", "File order", "Filrekkefølge"),
    ("folder_file_list", "Folder file list", "Filliste i mappe"),
    ("show_other_files", "Show other files", "Vis andre filer"),
    ("link_format", "Link format", "Lenkeformat"),
    ("user_ignore_filters", "Ignored paths", "Ignorerte stier"),
    ("attachments_dir", "Attachments", "Vedlegg"),
    ("templates_dir", "Templates", "Maler"),
    ("folder_templates", "Folder templates", "Mappemaler"),
    ("period_templates", "Periodic templates", "Periodiske maler"),
    ("unique_note_dir", "Unique notes", "Unike notater"),
    ("unique_note_format", "Unique format", "Unikt format"),
    ("daily_dir", "Daily notes", "Dagsnotater"),
    ("daily_format", "Daily format", "Dagsformat"),
    ("weekly_dir", "Weekly notes", "Ukenotater"),
    ("weekly_format", "Weekly format", "Ukeformat"),
    ("monthly_dir", "Monthly notes", "Månedsnotater"),
    ("monthly_format", "Monthly format", "Månedsformat"),
    ("quarterly_dir", "Quarterly notes", "Kvartalsnotater"),
    ("quarterly_format", "Quarterly format", "Kvartalsformat"),
    ("yearly_dir", "Yearly notes", "Årsnotater"),
    ("yearly_format", "Yearly format", "Årsformat"),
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

fn reset(settings: &mut Settings, root: Option<&Path>, key: &str) {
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

// Use the same serialized snapshots as the shared three-way merge. Restore
// changed vault fields to their baseline in the input to that merge, so
// their effective values can never be written back over the app defaults.
pub(crate) fn capture(root: &Path, baseline: &Value, updated: &mut Value, app: &mut Value) -> bool {
    let mut changed = false;
    let path = root.to_string_lossy();
    for &(key, _, _) in FIELDS {
        let (Some(old), Some(new)) = (baseline.get(key), updated.get_mut(key)) else {
            continue;
        };
        if old != new {
            let target = &mut app["vault_preferences"][path.as_ref()][key];
            let next = std::mem::replace(new, old.clone());
            if let (Some(previous), Some(updated)) = (old.as_object(), next.as_object()) {
                // A folder rule or heading edit must not pin unrelated defaults.
                for (name, value) in updated {
                    if previous.get(name) != Some(value) {
                        target[name] = value.clone();
                    }
                }
                for name in previous.keys().filter(|name| !updated.contains_key(*name)) {
                    target[name] = Value::Null;
                }
            } else {
                *target = next;
            }
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests;
