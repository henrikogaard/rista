//! A preset changes the workspace around a note. WindowSession, tabs, paths,
//! editor buffers and running tools are deliberately outside its persisted shape.
use crate::panel_layout::{Panel, Section, VaultPanels};
use crate::settings::{Language, Settings, ViewMode, WindowSession};
use crate::toolbar_layout::{Tool, ToolbarLayout};
use crate::workspace_design::Density;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(crate) mod preview;
pub(crate) mod setup;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Writer,
    Knowledge,
    Journal,
    Projects,
    Developer,
}

impl Kind {
    pub const ALL: [Self; 5] = [
        Self::Writer,
        Self::Knowledge,
        Self::Journal,
        Self::Projects,
        Self::Developer,
    ];

    pub fn label(self, language: Language) -> &'static str {
        match self {
            Self::Writer => language.text("Writer", "Skriving"),
            Self::Knowledge => language.text("Knowledge", "Kunnskap"),
            Self::Journal => language.text("Journal", "Dagbok"),
            Self::Projects => language.text("Projects", "Prosjekter"),
            Self::Developer => language.text("Developer", "Utvikling"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Preset {
    pub kind: Kind,
    pub panels: VaultPanels,
    pub toolbar: ToolbarLayout,
    pub mode: ViewMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub themes: Option<setup::Themes>,
}

impl Preset {
    pub fn before_apply(&self, settings: &Settings) -> Self {
        let mut previous = Self::capture(self.kind, settings);
        previous.themes = self
            .themes
            .as_ref()
            .map(|_| setup::Themes::current(settings));
        previous
    }

    pub fn capture(kind: Kind, settings: &Settings) -> Self {
        Self {
            kind,
            panels: VaultPanels::capture(&WindowSession::from_settings(0, settings)),
            toolbar: settings.toolbar_layout.clone(),
            mode: settings.view_mode,
            themes: None,
        }
    }

    pub fn original(kind: Kind) -> Self {
        let mut panels = VaultPanels {
            sidebar_collapsed: kind == Kind::Writer,
            inspector_open: matches!(kind, Kind::Knowledge | Kind::Projects),
            ..VaultPanels::default()
        };
        let layout = &mut panels.layout;
        let mut toolbar = ToolbarLayout::writing();
        let mut mode = ViewMode::Live;
        layout.set_visible(Section::Calendar, kind == Kind::Journal);
        match kind {
            Kind::Writer => {
                for tool in [
                    Tool::Agent,
                    Tool::Graph,
                    Tool::Path,
                    Tool::Cursor,
                    Tool::Follow,
                    Tool::Properties,
                    Tool::Split,
                ] {
                    toolbar.set_pinned(tool, false);
                }
            }
            Kind::Knowledge => {
                toolbar.set_pinned(Tool::Graph, true);
                layout.hide(Panel::Tags);
                layout.hide(Panel::Tasks);
                layout.tab(Panel::Properties, Panel::Outline);
                layout.select(Panel::Outline);
                layout.select(Panel::Links);
            }
            Kind::Journal => {
                layout.sections = vec![
                    Section::Navigation,
                    Section::Calendar,
                    Section::Pinned,
                    Section::Notes,
                ];
                layout.density = Some(Density::Comfortable);
                layout.folder_colors = false;
            }
            Kind::Projects => {
                layout.stack(Panel::Tasks, Panel::Properties, false);
                layout.hide(Panel::Tags);
                layout.tab(Panel::Links, Panel::Outline);
                layout.select(Panel::Outline);
            }
            Kind::Developer => {
                toolbar = ToolbarLayout::default();
                for tool in [Tool::Path, Tool::Terminal, Tool::Tools] {
                    toolbar.set_pinned(tool, true);
                }
                layout.density = Some(Density::Compact);
                mode = ViewMode::Source;
            }
        }
        Self {
            kind,
            panels,
            toolbar,
            mode,
            themes: None,
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Catalog {
    #[serde(deserialize_with = "read_saved")]
    pub saved: BTreeMap<String, Preset>,
    #[serde(deserialize_with = "read_previous")]
    previous: Option<Previous>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Previous {
    name: String,
    saved: Option<Preset>,
    workspace: Preset,
}

pub(crate) fn apply_preset_panels(mut panels: VaultPanels, settings: &mut Settings) {
    // The Properties panel and inline metadata have separate visibility controls.
    panels.properties = settings.properties_visibility;
    panels.apply(settings);
}

fn read_saved<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, Preset>, D::Error> {
    // One newer preset must not prevent the entire settings file loading.
    let value = serde_json::Value::deserialize(d)?;
    Ok(value
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| {
            Some((name.clone(), serde_json::from_value(value.clone()).ok()?))
        })
        .collect())
}

fn read_previous<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Previous>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

impl Catalog {
    pub fn entries(&self, language: Language) -> Vec<(String, String)> {
        let mut entries = Kind::ALL
            .map(|kind| {
                (
                    kind.label(Language::English).to_owned(),
                    kind.label(language).to_owned(),
                )
            })
            .to_vec();
        for name in self.saved.keys() {
            if !entries.iter().any(|(key, _)| key == name) {
                entries.push((name.clone(), name.clone()));
            }
        }
        entries
    }

    pub fn get(&self, name: &str) -> Option<Preset> {
        self.saved.get(name).cloned().or_else(|| {
            Kind::ALL
                .into_iter()
                .find(|kind| kind.label(Language::English) == name)
                .map(Preset::original)
        })
    }

    pub fn copy_name(&self, raw: &str, settings: &Settings) -> Option<String> {
        let name = raw.trim();
        let lower = name.to_lowercase();
        let reserved = Kind::ALL.iter().any(|kind| {
            [Language::English, Language::Norwegian]
                .iter()
                .any(|&language| kind.label(language).to_lowercase() == lower)
        });
        (!name.is_empty()
            && name.chars().count() <= 80
            && !name.chars().any(char::is_control)
            && !reserved
            && !self
                .saved
                .keys()
                .chain(settings.workspace_layouts.keys())
                .any(|key| key.to_lowercase() == lower))
        .then(|| name.to_owned())
    }

    pub fn apply(&mut self, name: String, draft: Preset, current: Preset) {
        // Built-ins follow future improvements until explicitly customized.
        let saved = if name == draft.kind.label(Language::English)
            && draft == Preset::original(draft.kind)
        {
            self.saved.remove(&name)
        } else {
            self.saved.insert(name.clone(), draft)
        };
        self.previous = Some(Previous {
            name,
            saved,
            workspace: current,
        });
    }

    pub fn can_restore(&self) -> bool {
        self.previous.is_some()
    }

    pub fn restore(&mut self) -> Option<Preset> {
        let previous = self.previous.take()?;
        if let Some(saved) = previous.saved {
            self.saved.insert(previous.name, saved);
        } else {
            self.saved.remove(&previous.name);
        }
        Some(previous.workspace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_preset_does_not_discard_other_vaults_or_preferences() {
        let mut settings = Settings::default();
        settings
            .workspace_presets
            .entry("/Work".into())
            .or_default()
            .saved
            .insert("Research".into(), Preset::original(Kind::Knowledge));
        let mut json = serde_json::to_value(settings).unwrap();
        json["workspace_presets"]["/Elsewhere"] =
            serde_json::json!({"saved":{"Novel":{"kind":"future"}}});
        let loaded: Settings = serde_json::from_value(json).unwrap();
        assert!(loaded.workspace_presets[std::path::Path::new("/Work")]
            .saved
            .contains_key("Research"));
    }

    #[test]
    fn switching_presets_keeps_explicit_note_properties_visibility() {
        use crate::settings::PropertiesVisibility::{Collapsed, Expanded, Hidden};
        for visibility in [Hidden, Expanded, Collapsed] {
            let mut settings = Settings {
                properties_visibility: visibility,
                ..Default::default()
            };
            for kind in Kind::ALL {
                apply_preset_panels(Preset::original(kind).panels, &mut settings);
                assert_eq!(settings.properties_visibility, visibility);
            }
        }
    }

    #[test]
    fn factory_arrangements_keep_tools_idle() {
        for kind in Kind::ALL {
            let preset = Preset::original(kind);
            let layout = &preset.panels.layout;
            assert!(!layout.shown(Panel::Agent));
            assert!(!layout.shown(Panel::Graph));
            assert_eq!(preset.toolbar.show_developer_tools, kind == Kind::Developer);
            let shown: Vec<_> = layout
                .displayed(
                    preset.panels.inspector_open,
                    preset.toolbar.show_developer_tools,
                )
                .iter()
                .map(|group| group.active)
                .collect();
            match kind {
                Kind::Writer => assert!(preset.panels.sidebar_collapsed && shown.is_empty()),
                Kind::Knowledge => assert_eq!(shown, [Panel::Outline, Panel::Links]),
                Kind::Journal => assert!(
                    layout.visible(Section::Navigation)
                        && layout.visible(Section::Calendar)
                        && preset.panels.panes.calendar
                ),
                Kind::Projects => assert!(
                    layout.visible(Section::Navigation) && shown.first() == Some(&Panel::Tasks)
                ),
                Kind::Developer => assert_eq!(preset.mode, ViewMode::Source),
            }
        }
    }

    #[test]
    fn customize_duplicate_reset_and_restore_survive_relaunch_per_vault() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.workspace_presets.is_empty());
        let current = Preset::capture(Kind::Writer, &settings);
        let mut catalog = Catalog::default();
        for kind in Kind::ALL {
            let original = Preset::original(kind);
            let key = kind.label(Language::English);
            let mut custom = original.clone();
            custom.panels.layout.folder_icons = false;
            custom.toolbar.set_pinned(Tool::Preview, false);
            custom.mode = ViewMode::Split;
            catalog.apply(key.into(), custom.clone(), current.clone());
            let copy = format!("My {key}");
            catalog.apply(copy.clone(), custom.clone(), current.clone());
            catalog.apply(key.into(), original.clone(), custom.clone());
            assert_eq!(catalog.get(key), Some(original));
            catalog = serde_json::from_str(&serde_json::to_string(&catalog).unwrap()).unwrap();
            assert!(catalog.can_restore());
            assert_eq!(catalog.restore(), Some(custom.clone()));
            assert_eq!(catalog.get(key), Some(custom.clone()));
            assert_eq!(catalog.get(&copy), Some(custom));
            assert!(catalog.restore().is_none());
        }
        settings
            .workspace_presets
            .insert("/A".into(), catalog.clone());
        settings
            .workspace_presets
            .insert("/B".into(), Catalog::default());
        let restored: Settings =
            serde_json::from_value(serde_json::to_value(settings).unwrap()).unwrap();
        assert_eq!(
            restored.workspace_presets[std::path::Path::new("/A")],
            catalog
        );
        assert!(restored.workspace_presets[std::path::Path::new("/B")]
            .saved
            .is_empty());
        assert_eq!(catalog.entries(Language::Norwegian).len(), 10);
    }

    #[test]
    fn copy_names_cannot_overwrite_a_preset_or_existing_workspace() {
        let mut settings = Settings::default();
        settings
            .workspace_layouts
            .insert("Reading".into(), WindowSession::default());
        let mut catalog = Catalog::default();
        catalog
            .saved
            .insert("Fjord".into(), Preset::original(Kind::Writer));
        for name in [
            " \t",
            "a\nb",
            " Writer",
            "Dagbok",
            "FJORD",
            "reading",
            &"a".repeat(81),
        ] {
            assert_eq!(catalog.copy_name(name, &settings), None);
        }
        assert_eq!(
            catalog.copy_name("  Øya  ", &settings).as_deref(),
            Some("Øya")
        );
    }

    #[test]
    fn capturing_and_projecting_panels_leaves_session_and_note_data_alone() {
        let mut settings = Settings::default();
        settings.open_tabs.push("/private/draft.md".into());
        settings.pinned_tabs = settings.open_tabs.clone();
        settings.active_tab = settings.open_tabs.first().cloned();
        settings
            .workspace_layouts
            .insert("Desk".into(), WindowSession::from_settings(10, &settings));
        let before = serde_json::to_value(&settings).unwrap();
        let preset = Preset::capture(Kind::Developer, &settings);
        assert!(!serde_json::to_string(&preset).unwrap().contains("draft.md"));
        apply_preset_panels(Preset::original(Kind::Projects).panels, &mut settings);
        let after = serde_json::to_value(&settings).unwrap();
        for key in [
            "workspace_layouts",
            "editor_session",
            "open_tabs",
            "pinned_tabs",
            "active_tab",
        ] {
            assert_eq!(before[key], after[key]);
        }
    }
}
