//! Versioned exchange format. Never serialize Settings, a session, a local
//! preset, its arbitrary dock keys, or a toolbar's developer switches here.
use super::{Catalog, Kind, Preset};
use crate::panel_layout::{fit_widths, Group, Panel, Section, VaultPanels};
use crate::settings::{Language, Settings, SidebarPanes, ViewMode};
use crate::toolbar_layout::{Bar, Tool, ToolbarLayout};
use crate::workspace_design::Density;
use gpui_kit::component::theme::{ThemeConfig, ThemeMode};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::Path;
use std::rc::Rc;

const MAX_BYTES: usize = 64 * 1024;
const PANELS: [Panel; 6] = [
    Panel::Properties,
    Panel::Outline,
    Panel::Links,
    Panel::Tasks,
    Panel::Tags,
    Panel::Graph,
];

fn portable(tool: Tool) -> bool {
    use Tool::*;
    match tool {
        Graph | Inspector | Palette | Layouts | Appearance | Live | Source | Split | Preview
        | Backlinks | Width | Properties | Path | Words | Characters | ReadingTime | Selection
        | DocumentGoal | SessionGoal | Cursor | Follow => true,
        Agent | Tools | Terminal => false,
    }
}

fn public_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.chars().count() <= 80
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " -_()".contains(c))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Themes {
    pub dark: String,
    pub light: String,
}

impl Themes {
    pub fn current(settings: &Settings) -> Self {
        Self {
            dark: settings.dark_theme.clone(),
            light: settings.light_theme.clone(),
        }
    }

    pub fn apply(self, settings: &mut Settings) {
        settings.dark_theme = self.dark;
        settings.light_theme = self.light;
    }

    // Both references must resolve in the right mode, including any font
    // dependencies of the local palette. Nothing is fetched or installed.
    pub fn missing(
        &self,
        catalog: &[Rc<ThemeConfig>],
        fonts: &[String],
        l: Language,
    ) -> Vec<String> {
        let mut missing = Vec::new();
        for (name, mode) in [
            (&self.dark, ThemeMode::Dark),
            (&self.light, ThemeMode::Light),
        ] {
            let Some(theme) = catalog
                .iter()
                .find(|t| t.name.as_ref() == name.as_str() && t.mode == mode)
            else {
                missing.push(format!(
                    "{} · {name}",
                    l.text("Missing theme", "Mangler tema")
                ));
                continue;
            };
            for font in [
                theme.font_family.as_deref(),
                theme.mono_font_family.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                if font != ".SystemUIFont" && !fonts.iter().any(|f| f == font) {
                    missing.push(format!(
                        "{} · {font}",
                        l.text("Missing font", "Mangler skrift")
                    ));
                }
            }
        }
        missing
    }
}

#[derive(Serialize, Deserialize)]
enum Format {
    #[serde(rename = "rista-workspace-1")]
    V1,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Setup {
    format: Format,
    pub name: String,
    kind: Kind,
    mode: ViewMode,
    sidebar_collapsed: bool,
    inspector_open: bool,
    sidebar_width: Option<f32>,
    dock_width: Option<f32>,
    sections: Vec<SidebarSection>,
    groups: Vec<TabGroup>,
    expanded: Expanded,
    folder_icons: bool,
    folder_colors: bool,
    #[serde(deserialize_with = "read_density")]
    density: Option<Density>,
    toolbar: Vec<Tool>,
    zen_figures: Vec<Tool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub themes: Option<Themes>,
}

// The local settings reader maps unfamiliar values to Compact. A shared
// setup must not silently substitute a different presentation.
fn read_density<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Density>, D::Error> {
    match Option::<String>::deserialize(d)?.as_deref() {
        None => Ok(None),
        Some("compact") => Ok(Some(Density::Compact)),
        Some("comfortable") => Ok(Some(Density::Comfortable)),
        Some("spacious") => Ok(Some(Density::Spacious)),
        _ => Err(serde::de::Error::custom("unsupported sidebar density")),
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SidebarSection {
    id: Section,
    visible: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TabGroup {
    active: String,
    tabs: Vec<Tab>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tab {
    id: String,
    visible: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<f32>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Expanded {
    starred: bool,
    outline: bool,
    backlinks: bool,
    outgoing: bool,
    tasks: bool,
    calendar: bool,
    tags: bool,
}

impl Setup {
    pub fn export(name: &str, draft: &Preset, themes: Option<Themes>) -> Option<Self> {
        let panels = &draft.panels;
        let layout = &panels.layout;
        let panes = &panels.panes;
        let groups = layout
            .groups
            .iter()
            .filter_map(|group| {
                let tabs: Vec<_> = group
                    .tabs
                    .iter()
                    .filter(|p| PANELS.contains(p))
                    .map(|&panel| Tab {
                        id: panel.id().into(),
                        visible: layout.shown(panel),
                        height: panels
                            .dock_heights
                            .get(panel.id())
                            .copied()
                            .filter(|h| h.is_finite()),
                    })
                    .collect();
                let active = tabs
                    .iter()
                    .find(|tab| tab.id == group.active.id())
                    .or_else(|| tabs.first())?
                    .id
                    .clone();
                Some(TabGroup { active, tabs })
            })
            .collect();
        let setup = Self {
            format: Format::V1,
            name: name.into(),
            kind: draft.kind,
            mode: draft.mode,
            sidebar_collapsed: panels.sidebar_collapsed,
            inspector_open: panels.inspector_open,
            sidebar_width: panels.sidebar_width,
            dock_width: panels.dock_width,
            sections: layout
                .sections
                .iter()
                .map(|&id| SidebarSection {
                    id,
                    visible: layout.visible(id),
                })
                .collect(),
            groups,
            expanded: Expanded {
                starred: panes.starred,
                outline: panes.outline,
                backlinks: panes.backlinks,
                outgoing: panes.outgoing,
                tasks: panes.tasks,
                calendar: panes.calendar,
                tags: panes.tags,
            },
            folder_icons: layout.folder_icons,
            folder_colors: layout.folder_colors,
            density: layout.density,
            toolbar: Bar::ALL
                .into_iter()
                .flat_map(|bar| draft.toolbar.visible(bar))
                .filter(|&tool| portable(tool))
                .collect(),
            zen_figures: draft
                .toolbar
                .zen_figures()
                .iter()
                .copied()
                .filter(|&tool| portable(tool) && tool.writing_figure())
                .collect(),
            themes,
        };
        setup.valid().then_some(setup)
    }

    pub fn json(&self) -> String {
        serde_json::to_string_pretty(self).expect("serializable workspace setup")
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let setup: Self = serde_json::from_slice(bytes).ok()?;
        setup.valid().then_some(setup)
    }

    fn valid(&self) -> bool {
        fn unique<T: PartialEq>(items: &[T]) -> bool {
            items
                .iter()
                .enumerate()
                .all(|(i, item)| !items[..i].contains(item))
        }
        let mut seen = Vec::new();
        public_name(&self.name)
            && self
                .themes
                .as_ref()
                .is_none_or(|t| public_name(&t.dark) && public_name(&t.light))
            && self.sidebar_width.is_none_or(f32::is_finite)
            && self.dock_width.is_none_or(f32::is_finite)
            && self.sections.len() == 4
            && unique(&self.sections.iter().map(|s| s.id).collect::<Vec<_>>())
            && self.groups.iter().all(|group| {
                group.tabs.iter().any(|t| t.id == group.active)
                    && group.tabs.iter().all(|tab| {
                        seen.push(&tab.id);
                        seen.len() <= 32
                            && (1..=64).contains(&tab.id.len())
                            && tab
                                .id
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
                            && tab.height.is_none_or(f32::is_finite)
                    })
            })
            && unique(&seen)
            && self.toolbar.iter().all(|&tool| portable(tool))
            && unique(&self.toolbar)
            && self
                .zen_figures
                .iter()
                .all(|&tool| portable(tool) && tool.writing_figure())
            && unique(&self.zen_figures)
    }

    pub fn copy_name(&self, catalog: &Catalog, settings: &Settings) -> String {
        if let Some(name) = catalog.copy_name(&self.name, settings) {
            return name;
        }
        for i in 2.. {
            let suffix = format!(" {i}");
            let base: String = self.name.chars().take(80 - suffix.len()).collect();
            if let Some(name) = catalog.copy_name(&format!("{}{suffix}", base.trim_end()), settings)
            {
                return name;
            }
        }
        unreachable!()
    }

    /// Resolve only known data panels. Unknown tabs have no representation
    /// in a saved preset, even if a plugin of that name is installed later.
    pub fn for_screen(&self, width: f32, height: f32, l: Language) -> (Preset, Vec<String>) {
        let mut warnings = Vec::new();
        let mut panels = VaultPanels {
            inspector_open: self.inspector_open,
            sidebar_collapsed: self.sidebar_collapsed,
            sidebar_width: self.sidebar_width,
            dock_width: self.dock_width,
            panes: SidebarPanes {
                starred: self.expanded.starred,
                outline: self.expanded.outline,
                backlinks: self.expanded.backlinks,
                outgoing: self.expanded.outgoing,
                tasks: self.expanded.tasks,
                calendar: self.expanded.calendar,
                tags: self.expanded.tags,
            },
            ..Default::default()
        };
        let layout = &mut panels.layout;
        layout.folder_icons = self.folder_icons;
        layout.folder_colors = self.folder_colors;
        layout.density = self.density;
        layout.sections = self.sections.iter().map(|s| s.id).collect();
        for section in &self.sections {
            layout.set_visible(section.id, section.visible);
        }
        layout.groups.clear();
        let mut resized = false;
        for group in &self.groups {
            let mut tabs = Vec::new();
            for tab in &group.tabs {
                let Some(panel) = PANELS.into_iter().find(|p| p.id() == tab.id) else {
                    warnings.push(format!(
                        "{} · {}",
                        l.text("Panel skipped", "Utelatt panel"),
                        tab.id
                    ));
                    continue;
                };
                tabs.push(panel);
                if tab.visible {
                    layout.select(panel);
                } else {
                    layout.hide(panel);
                }
                if let Some(requested) = tab.height {
                    let fitted = panel.clamp_height(requested.min(height - 150.));
                    resized |= fitted != requested;
                    panels.dock_heights.insert(panel.id().into(), fitted);
                }
            }
            if let Some(&first) = tabs.first() {
                let active = tabs
                    .iter()
                    .copied()
                    .find(|p| p.id() == group.active)
                    .unwrap_or(first);
                layout.groups.push(Group { tabs, active });
            }
        }
        layout.normalize();
        resized |= fit_panels(&mut panels, width);
        if resized {
            warnings.push(
                l.text(
                    "Panel sizes or visibility adjusted to fit the workspace window.",
                    "Panelstørrelser eller synlighet er tilpasset arbeidsvinduet.",
                )
                .into(),
            );
        }
        let mut toolbar = ToolbarLayout::writing();
        for &tool in Bar::ALL.into_iter().flat_map(Bar::tools) {
            toolbar.set_pinned(tool, false);
        }
        for &tool in &self.toolbar {
            toolbar.set_pinned(tool, true);
        }
        for &tool in &self.zen_figures {
            toolbar.set_zen(tool, true);
        }
        (
            Preset {
                kind: self.kind,
                mode: self.mode,
                panels,
                toolbar,
                themes: None,
            },
            warnings,
        )
    }
}

// Keep 300 px for the page. At less than the two panel minimums plus
// the page, keep the sidebar first. Closed panels can be reopened locally.
fn fit_panels(panels: &mut VaultPanels, width: f32) -> bool {
    let original = (panels.sidebar_width, panels.dock_width);
    let mut left = original.0.unwrap_or(260.).clamp(200., 420.);
    let mut right = original.1.unwrap_or(320.).clamp(220., 520.);
    let mut changed = false;
    if !panels.sidebar_collapsed && width < 500. {
        panels.sidebar_collapsed = true;
        changed = true;
    }
    let sidebar = !panels.sidebar_collapsed;
    let mut dock = !panels
        .layout
        .displayed(panels.inspector_open, false)
        .is_empty();
    if dock && width < if sidebar { 720. } else { 520. } {
        panels.inspector_open = false;
        panels.layout.hide(Panel::Graph);
        dock = false;
        changed = true;
    }
    match (sidebar, dock) {
        (true, true) => (left, right) = fit_widths(width, left, right),
        (true, false) => left = left.min(width - 300.),
        (false, true) => right = right.min(width - 300.),
        _ => {}
    }
    if left != original.0.unwrap_or(260.) {
        panels.sidebar_width = Some(left);
        changed = true;
    }
    if right != original.1.unwrap_or(320.) {
        panels.dock_width = Some(right);
        changed = true;
    }
    changed
}

pub(crate) fn read(path: &Path) -> Option<Setup> {
    if !path.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    Setup::parse(&bytes)
}

pub(crate) fn write_new(path: &Path, json: &str) -> std::io::Result<()> {
    if crate::file_preview::extension(path) != "json" {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let mut file = std::fs::File::create_new(path)?;
    file.write_all(json.as_bytes())?;
    file.sync_all()
}

#[cfg(test)]
mod tests;
