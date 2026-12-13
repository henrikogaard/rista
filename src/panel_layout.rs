//! Stable, window-independent identities. Hidden items keep their slot and tabs.
use crate::settings::{Language, PropertiesVisibility, Settings, SidebarPanes, WindowSession};
use crate::workspace_design::Density;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

macro_rules! items {
    ($kind:ident { $($item:ident => ($id:literal, $en:literal, $no:literal)),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $kind { $(#[serde(rename = $id)] $item),+ }

        impl $kind {
            const ALL: &'static [Self] = &[$(Self::$item),+];

            pub fn id(self) -> &'static str {
                match self { $(Self::$item => $id),+ }
            }

            pub fn label(self, language: Language) -> &'static str {
                match self { $(Self::$item => language.text($en, $no)),+ }
            }
        }
    }
}

items!(Section {
    Navigation => ("navigation", "Navigation", "Navigasjon"),
    Pinned => ("pinned", "Pinned", "Festet"),
    Notes => ("notes", "Notes", "Notater"),
    Calendar => ("calendar", "Calendar", "Kalender"),
});

items!(Panel {
    Properties => ("properties", "Properties", "Egenskaper"),
    Outline => ("outline", "Outline", "Disposisjon"),
    Links => ("links", "Links", "Lenker"),
    Tasks => ("tasks", "Tasks", "Oppgaver"),
    Tags => ("tags", "Tags", "Emneknagger"),
    Graph => ("graph", "Local graph", "Lokal graf"),
    Agent => ("agent", "Agent", "Agent"),
});

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub tabs: Vec<Panel>,
    pub active: Panel,
}

impl Group {
    fn single(panel: Panel) -> Self {
        Self {
            tabs: vec![panel],
            active: panel,
        }
    }

    fn retain(&mut self, keep: impl FnMut(&Panel) -> bool) {
        self.tabs.retain(keep);
        if let Some(first) = self.tabs.first() {
            if !self.tabs.contains(&self.active) {
                self.active = *first;
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelLayout {
    pub sections: Vec<Section>,
    hidden_sections: Vec<Section>,
    pub groups: Vec<Group>,
    hidden: Vec<Panel>,
    pub folder_icons: bool,
    pub folder_colors: bool,
    pub density: Option<Density>,
}

impl Default for PanelLayout {
    fn default() -> Self {
        Self {
            sections: Section::ALL.to_vec(),
            hidden_sections: vec![],
            groups: Panel::ALL.iter().copied().map(Group::single).collect(),
            hidden: vec![Panel::Graph, Panel::Agent],
            folder_icons: true,
            folder_colors: true,
            density: None,
        }
    }
}

impl PanelLayout {
    pub fn normalize(&mut self) {
        let mut sections = Vec::new();
        for &section in self.sections.iter().chain(Section::ALL) {
            if !sections.contains(&section) {
                sections.push(section);
            }
        }
        self.sections = sections;
        let mut seen = Vec::new();
        for group in &mut self.groups {
            group.retain(|panel| {
                if seen.contains(panel) {
                    return false;
                }
                seen.push(*panel);
                true
            });
        }
        self.groups.retain(|group| !group.tabs.is_empty());
        for &panel in Panel::ALL {
            if !seen.contains(&panel) {
                self.groups.push(Group::single(panel));
                self.hide(panel);
            }
        }
    }

    pub fn visible(&self, section: Section) -> bool {
        !self.hidden_sections.contains(&section)
    }

    pub fn set_visible(&mut self, section: Section, visible: bool) {
        self.hidden_sections.retain(|s| *s != section);
        if !visible {
            self.hidden_sections.push(section);
        }
    }

    pub fn shown(&self, panel: Panel) -> bool {
        !self.hidden.contains(&panel)
    }

    pub fn select(&mut self, panel: Panel) {
        self.hidden.retain(|p| *p != panel);
        if let Some(group) = self.groups.iter_mut().find(|g| g.tabs.contains(&panel)) {
            group.active = panel;
        }
    }

    pub fn hide(&mut self, panel: Panel) {
        if self.shown(panel) {
            self.hidden.push(panel);
        }
    }

    pub fn displayed(&self, inspector_open: bool) -> Vec<Group> {
        let mut groups = self.groups.clone();
        for group in &mut groups {
            group.retain(|&p| {
                self.shown(p) && (inspector_open || matches!(p, Panel::Graph | Panel::Agent))
            });
        }
        groups.retain(|g| !g.tabs.is_empty());
        groups
    }

    pub fn tab(&mut self, panel: Panel, target: Panel) {
        if panel == target {
            return;
        }
        self.detach(panel);
        if let Some(group) = self.groups.iter_mut().find(|g| g.tabs.contains(&target)) {
            group.tabs.push(panel);
            self.select(panel);
        }
    }

    fn detach(&mut self, panel: Panel) {
        for group in &mut self.groups {
            group.retain(|p| *p != panel);
        }
        self.groups.retain(|g| !g.tabs.is_empty());
    }

    pub fn stack(&mut self, panel: Panel, target: Panel, after: bool) {
        if panel == target {
            return;
        }
        self.detach(panel);
        if let Some(index) = self.groups.iter().position(|g| g.tabs.contains(&target)) {
            self.groups
                .insert(index + usize::from(after), Group::single(panel));
        }
    }
}

// A newer or damaged arrangement must never make the rest of settings unreadable.
pub fn read_layout<'de, D: serde::Deserializer<'de>>(d: D) -> Result<PanelLayout, D::Error> {
    let mut layout: PanelLayout =
        serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_default();
    layout.normalize();
    Ok(layout)
}

/// Only chrome follows a vault. Tabs, paths and editor splits stay in WindowSession.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VaultPanels {
    #[serde(deserialize_with = "read_layout")]
    pub(crate) layout: PanelLayout,
    pub(crate) properties: PropertiesVisibility,
    pub(crate) panes: SidebarPanes,
    pub(crate) inspector_open: bool,
    pub(crate) sidebar_collapsed: bool,
    pub(crate) sidebar_width: Option<f32>,
    pub(crate) dock_width: Option<f32>,
    pub(crate) dock_heights: BTreeMap<String, f32>,
}

impl VaultPanels {
    pub fn capture(session: &WindowSession) -> Self {
        Self {
            layout: session.panel_layout.clone(),
            properties: session.properties_visibility.unwrap_or_default(),
            panes: session.panes.clone(),
            inspector_open: session.inspector_open,
            sidebar_collapsed: session.sidebar_collapsed,
            sidebar_width: session.sidebar_width,
            dock_width: session.dock_width,
            dock_heights: session.dock_heights.clone(),
        }
    }

    pub fn apply(self, settings: &mut Settings) {
        settings.graph_dock_open = self.layout.shown(Panel::Graph);
        settings.agent_open = self.layout.shown(Panel::Agent);
        settings.panel_layout = self.layout;
        settings.properties_visibility = self.properties;
        settings.panes = self.panes;
        settings.inspector_open = self.inspector_open;
        settings.sidebar_collapsed = self.sidebar_collapsed;
        settings.sidebar_width = self.sidebar_width;
        settings.dock_width = self.dock_width;
        settings.dock_heights = self.dock_heights;
    }
}
