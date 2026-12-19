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
            folder_colors: false,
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

    pub fn displayed(&self, inspector_open: bool, developer_tools: bool) -> Vec<Group> {
        let mut groups = self.groups.clone();
        for group in &mut groups {
            group.retain(|&p| {
                self.shown(p)
                    && (developer_tools || p != Panel::Agent)
                    && (inspector_open || matches!(p, Panel::Graph | Panel::Agent))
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

impl Panel {
    pub fn clamp_height(self, height: f32) -> f32 {
        let min = match self {
            Self::Graph => 150.,
            Self::Agent => 220.,
            _ => 48.,
        };
        height.clamp(min, 900.)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Row {
    Sidebar(Section),
    Inspector(Panel),
}

impl PanelLayout {
    pub fn rows(&self, inspector: bool) -> Vec<Row> {
        if inspector {
            self.groups
                .iter()
                .flat_map(|g| g.tabs.iter().copied().map(Row::Inspector))
                .collect()
        } else {
            self.sections.iter().copied().map(Row::Sidebar).collect()
        }
    }

    pub fn move_row(&mut self, from: Row, to: Row) {
        if from == to {
            return;
        }
        match (from, to) {
            (Row::Sidebar(a), Row::Sidebar(b)) => {
                let Some(i) = self.sections.iter().position(|s| *s == a) else {
                    return;
                };
                let Some(j) = self.sections.iter().position(|s| *s == b) else {
                    return;
                };
                self.sections.remove(i);
                self.sections.insert(j, a);
            }
            (Row::Inspector(a), Row::Inspector(b)) => self.join(a, b),
            _ => {}
        }
    }
}

/// What one press of an arrow does to an inspector panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Trade places with the tab beside it.
    Swap,
    /// Leave the shared section for one of its own.
    Split,
    /// Join the section beside it as a tab.
    Join,
}

// A section of the inspector is a group. Its panels are tabs. A panel that is
// switched off keeps its place, so moving one never switches it on.
impl PanelLayout {
    /// The section a panel is in, and where among its tabs.
    fn place(&self, panel: Panel) -> Option<(usize, usize)> {
        self.groups.iter().enumerate().find_map(|(at, group)| {
            let tab = group.tabs.iter().position(|p| *p == panel)?;
            Some((at, tab))
        })
    }

    /// Put `panel` in `target`'s section, on the side of it the panel came from.
    pub fn join(&mut self, panel: Panel, target: Panel) {
        if panel == target {
            return;
        }
        let (Some(from), Some(to)) = (self.place(panel), self.place(target)) else {
            return;
        };
        let shown = self.shown(panel);
        self.detach(panel);
        let Some((at, tab)) = self.place(target) else {
            return;
        };
        let group = &mut self.groups[at];
        group.tabs.insert(tab + usize::from(from < to), panel);
        if shown {
            group.active = panel;
        }
    }

    /// Give `panel` a section of its own, as the section at `at`. `at` counts
    /// the sections as they are before the move.
    pub fn own_section(&mut self, panel: Panel, at: usize) {
        let Some((from, _)) = self.place(panel) else {
            return;
        };
        let alone = self.groups[from].tabs.len() == 1;
        self.detach(panel);
        // Its old section is gone, so every later one has moved up by one.
        let at = if alone && from < at { at - 1 } else { at };
        self.groups
            .insert(at.min(self.groups.len()), Group::single(panel));
    }

    /// What a step up or down would do to `panel`. Panels that are not
    /// `listed` are passed over, as if they were not there.
    pub fn step_kind(
        &self,
        panel: Panel,
        up: bool,
        listed: impl Fn(Panel) -> bool,
    ) -> Option<Step> {
        let (at, tab) = self.place(panel)?;
        let tabs = &self.groups[at].tabs;
        let beside = if up { &tabs[..tab] } else { &tabs[tab + 1..] };
        if beside.iter().any(|p| listed(*p)) {
            return Some(Step::Swap);
        }
        if tabs.iter().any(|p| *p != panel && listed(*p)) {
            return Some(Step::Split);
        }
        let sections = if up {
            &self.groups[..at]
        } else {
            &self.groups[at + 1..]
        };
        sections
            .iter()
            .any(|group| group.tabs.iter().any(|p| listed(*p)))
            .then_some(Step::Join)
    }

    /// Step `panel` up or down. Repeated steps visit every arrangement: past
    /// the tab beside it, out to a section of its own, into the next section.
    pub fn step(&mut self, panel: Panel, up: bool, listed: impl Fn(Panel) -> bool) -> Option<Step> {
        let kind = self.step_kind(panel, up, &listed)?;
        let (at, tab) = self.place(panel)?;
        match kind {
            Step::Swap => {
                let tabs = &mut self.groups[at].tabs;
                let to = if up {
                    tabs[..tab].iter().rposition(|p| listed(*p))?
                } else {
                    tab + 1 + tabs[tab + 1..].iter().position(|p| listed(*p))?
                };
                tabs.remove(tab);
                tabs.insert(to, panel);
            }
            Step::Split => {
                self.groups[at].retain(|p| *p != panel);
                self.groups
                    .insert(at + usize::from(!up), Group::single(panel));
            }
            Step::Join => {
                let has = |group: &Group| group.tabs.iter().any(|p| listed(*p));
                let to = if up {
                    self.groups[..at].iter().rposition(has)?
                } else {
                    at + 1 + self.groups[at + 1..].iter().position(has)?
                };
                let shown = self.shown(panel);
                let section = &mut self.groups[to];
                if up {
                    section.tabs.push(panel);
                } else {
                    section.tabs.insert(0, panel);
                }
                if shown {
                    section.active = panel;
                }
                self.groups[at].retain(|p| *p != panel);
                self.groups.retain(|group| !group.tabs.is_empty());
            }
        }
        Some(kind)
    }
}

/// Leave room for the page when both sides are open. Reduce only the
/// surplus over each panel's minimum and retain the requested widths on disk.
pub fn fit_widths(window: f32, sidebar: f32, dock: f32) -> (f32, f32) {
    let surplus = sidebar + dock - 420.;
    let available = (window - 720.).max(0.);
    if surplus <= available {
        return (sidebar, dock);
    }
    let ratio = available / surplus;
    (
        200. + (sidebar - 200.) * ratio,
        220. + (dock - 220.) * ratio,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor_layout::{Axis, EditorLayout, Node};
    use crate::windows::{apply_session, update_session, with_local_settings};
    use Panel::*;

    #[test]
    fn hiding_developer_tools_filters_restored_tabs_without_mutating_the_saved_group() {
        let mut layout = PanelLayout::default();
        layout.tab(Agent, Outline);
        assert!(layout.displayed(false, false).is_empty());
        let writing = layout.displayed(true, false);
        assert_eq!(writing[1].tabs, [Outline]);
        assert_eq!(writing[1].active, Outline);
        assert_eq!(layout.displayed(true, true)[1].active, Agent);
    }

    #[test]
    fn narrow_layout_shares_the_available_space_above_both_minimums() {
        assert_eq!(fit_widths(720., 420., 520.), (200., 220.));
        assert_eq!(fit_widths(720., 200., 220.), (200., 220.));
        assert_eq!(fit_widths(800., 260., 320.), (230., 270.));
        assert_eq!(fit_widths(1280., 420., 520.), (420., 520.));
    }

    #[test]
    fn hiding_a_tab_keeps_its_slot_and_selection_survives_reopening() {
        let mut layout = PanelLayout::default();
        layout.tab(Links, Outline);
        layout.tab(Agent, Links);
        layout.move_row(Row::Inspector(Links), Row::Inspector(Outline));
        layout.hide(Agent);
        assert_eq!(layout.displayed(true, true)[1].tabs, [Links, Outline]);
        assert_eq!(layout.displayed(true, true)[1].active, Links);
        assert!(layout.displayed(false, true).is_empty());
        layout.select(Outline);
        let saved = serde_json::to_string(&layout).unwrap();
        assert!(saved.contains(r#""active":"outline""#));
        let mut restored: PanelLayout = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored, layout);
        restored.select(Agent);
        assert_eq!(restored.displayed(false, true)[0].tabs, [Agent]);
        restored.stack(Links, Outline, true);
        assert_eq!(restored.displayed(true, true)[2].tabs, [Links]);
        restored.move_row(Row::Inspector(Links), Row::Inspector(Properties));
        assert_eq!(restored.displayed(true, true)[0].active, Links);
    }

    fn sections(layout: &PanelLayout) -> Vec<Vec<Panel>> {
        layout.groups.iter().map(|g| g.tabs.clone()).collect()
    }

    #[test]
    fn the_arrows_walk_a_panel_through_every_arrangement() {
        let mut layout = PanelLayout {
            groups: vec![
                Group::single(Properties),
                Group {
                    tabs: vec![Outline, Links],
                    active: Outline,
                },
            ],
            hidden: vec![],
            ..PanelLayout::default()
        };
        let all = |_: Panel| true;
        let mut seen = vec![sections(&layout)];
        let mut kinds = Vec::new();
        while let Some(kind) = layout.step(Links, true, all) {
            kinds.push(kind);
            seen.push(sections(&layout));
        }
        assert_eq!(
            kinds,
            [Step::Swap, Step::Split, Step::Join, Step::Swap, Step::Split]
        );
        assert_eq!(
            seen,
            [
                vec![vec![Properties], vec![Outline, Links]],
                vec![vec![Properties], vec![Links, Outline]],
                vec![vec![Properties], vec![Links], vec![Outline]],
                vec![vec![Properties, Links], vec![Outline]],
                vec![vec![Links, Properties], vec![Outline]],
                vec![vec![Links], vec![Properties], vec![Outline]],
            ]
        );
        // The same steps down lead back, one arrangement at a time, and then
        // one further: out of the shared section, below it.
        let mut back = Vec::new();
        while layout.step(Links, false, all).is_some() {
            back.push(sections(&layout));
        }
        seen.pop();
        seen.reverse();
        seen.push(vec![vec![Properties], vec![Outline], vec![Links]]);
        assert_eq!(back, seen);
        assert_eq!(layout.step_kind(Links, false, all), None);
    }

    #[test]
    fn a_step_passes_what_is_not_listed_and_never_switches_a_panel_on() {
        let mut layout = PanelLayout::default();
        layout.tab(Agent, Tags);
        layout.hide(Agent);
        layout.hide(Tasks);
        let writing = |panel: Panel| panel != Agent && panel != Graph;
        // Tags shares its section with the agent, which this profile lacks:
        // to the reader it stands alone, so a step joins the section above.
        assert_eq!(layout.step_kind(Tags, false, writing), None);
        assert_eq!(layout.step(Tags, true, writing), Some(Step::Join));
        assert_eq!(
            layout.place(Tags),
            layout.place(Tasks).map(|(at, _)| (at, 1))
        );
        assert!(layout.groups.iter().any(|g| g.tabs == [Agent]));
        // A hidden panel moves like any other and stays hidden.
        assert_eq!(layout.step(Tasks, false, writing), Some(Step::Swap));
        assert!(!layout.shown(Tasks));
        assert!(layout.shown(Tags));
    }

    #[test]
    fn dropping_a_panel_joins_a_section_or_makes_one_between_two() {
        let mut layout = PanelLayout::default();
        // Onto a row: it becomes a tab there, on the side it came from.
        layout.join(Tags, Outline);
        assert_eq!(sections(&layout)[1], [Tags, Outline]);
        layout.join(Properties, Outline);
        assert_eq!(sections(&layout)[0], [Tags, Outline, Properties]);
        assert_eq!(layout.groups[0].active, Properties);
        // Between two sections: a section of its own. The count is of the
        // sections before the move, whichever way the panel travels.
        layout.own_section(Outline, 0);
        assert_eq!(
            sections(&layout)[..2],
            [vec![Outline], vec![Tags, Properties]]
        );
        layout.own_section(Outline, 2);
        assert_eq!(
            sections(&layout)[..2],
            [vec![Tags, Properties], vec![Outline]]
        );
        layout.own_section(Outline, 2);
        assert_eq!(sections(&layout)[1], [Outline]);
        // A hidden panel can be dropped without coming into view.
        layout.hide(Links);
        layout.join(Links, Tags);
        assert_eq!(sections(&layout)[0], [Links, Tags, Properties]);
        assert!(!layout.shown(Links));
        assert_eq!(layout.groups[0].active, Properties);
    }

    #[test]
    fn two_vaults_and_named_layout_restore_without_replacing_editor_state() {
        let mut settings = Settings::default();
        let mut a = Settings {
            last_vault: Some("/a".into()),
            inspector_open: true,
            dock_width: Some(340.),
            sidebar_width: Some(235.),
            properties_visibility: PropertiesVisibility::Hidden,
            ..Default::default()
        };
        a.panel_layout.tab(Links, Outline);
        a.panel_layout.set_visible(Section::Calendar, false);
        a.panel_layout
            .move_row(Row::Sidebar(Section::Notes), Row::Sidebar(Section::Pinned));
        a.panel_layout.density = Some(Density::Spacious);
        a.panel_layout.folder_icons = false;
        a.dock_heights.insert(Links.id().into(), 160.);
        let first = WindowSession::from_settings(1, &a);
        settings
            .workspace_layouts
            .insert("Read".into(), first.clone());
        update_session(&mut settings, first);
        let b = Settings {
            last_vault: Some("/b".into()),
            properties_visibility: PropertiesVisibility::Expanded,
            ..Default::default()
        };
        update_session(&mut settings, WindowSession::from_settings(1, &b));
        let restored: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        let mut target = with_local_settings(restored.clone(), &b);
        assert_eq!(target.properties_visibility, PropertiesVisibility::Expanded);
        assert_eq!(target.panel_layout, PanelLayout::default());

        let mut editor = EditorLayout::empty();
        let root = editor.focused();
        let left = editor.new_token("/a/note.md".into());
        let right = editor.new_token("/a/task.md".into());
        editor.add_tab(root, left);
        editor.add_tab(root, right);
        editor.split(root, right, Axis::Horizontal).unwrap();
        let Node::Split { id, .. } = editor.root() else {
            panic!()
        };
        editor.set_split_sizes(*id, [410., 590.]);
        target.editor_session = Some(editor.snapshot());
        let before = serde_json::to_value(&target.editor_session).unwrap();
        restored.vault_panels[std::path::Path::new("/a")]
            .clone()
            .apply(&mut target);
        assert_eq!(
            before,
            serde_json::to_value(&target.editor_session).unwrap()
        );
        assert_eq!(target.panel_layout, a.panel_layout);
        assert_eq!(target.properties_visibility, PropertiesVisibility::Hidden);
        assert_eq!(target.dock_heights, a.dock_heights);
        assert_eq!(target.sidebar_width, a.sidebar_width);
        assert_eq!(target.dock_width, a.dock_width);
        restored.vault_panels[std::path::Path::new("/b")]
            .clone()
            .apply(&mut target);
        assert_eq!(target.panel_layout, b.panel_layout);
        assert_eq!(target.properties_visibility, PropertiesVisibility::Expanded);
        apply_session(&mut target, &restored.workspace_layouts["Read"]);
        assert_eq!(target.panel_layout, a.panel_layout);
        assert!(target.inspector_open);
    }

    #[test]
    fn malformed_layout_recovers_without_discarding_preferences_or_legacy_panels() {
        let mut settings: Settings = serde_json::from_str(
            r#"{
            "properties_visibility":"expanded", "panel_layout":{"sections":["future"]}
        }"#,
        )
        .unwrap();
        assert_eq!(settings.panel_layout, PanelLayout::default());
        let old: WindowSession = serde_json::from_str(r#"{"graph_dock_open":true}"#).unwrap();
        apply_session(&mut settings, &old);
        assert_eq!(
            settings.properties_visibility,
            PropertiesVisibility::Expanded
        );
        assert_eq!(
            settings.panel_layout.displayed(false, true)[0].active,
            Graph
        );
        let damaged: WindowSession = serde_json::from_str(
            r#"{"panel_layout":{
            "sections":["calendar","calendar"],
            "groups":[{"active":"links","tabs":["outline","outline"]},{"active":"tasks","tabs":[]}]
        }}"#,
        )
        .unwrap();
        assert_eq!(damaged.panel_layout.sections.len(), Section::ALL.len());
        assert_eq!(damaged.panel_layout.rows(true).len(), Panel::ALL.len());
        assert_eq!(
            damaged.panel_layout.displayed(true, true),
            [Group::single(Outline)]
        );
        assert_eq!(Outline.clamp_height(-10.), 48.);
        assert_eq!(Graph.clamp_height(2000.), 900.);
    }
}
