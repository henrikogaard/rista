//! Project the draft without changing the open document or the saved layout.
use super::Preset;
use crate::panel_layout::{fit_widths, Group, Panel, Section, VaultPanels};
use crate::settings::{valid_dock_width, valid_sidebar_width, Language, ViewMode};
use crate::toolbar_layout::{Bar, Tool, ToolbarLayout};

pub(crate) struct Preview {
    pub sidebar: f32,
    pub sections: Vec<Section>,
    pub views: &'static [Tool],
    pub dock: f32,
    pub groups: Vec<Group>,
}

impl Preview {
    pub fn new(draft: &Preset, width: f32, has_pins: bool, minimum_page: Option<f32>) -> Self {
        let panels = &draft.panels;
        let layout = &panels.layout;
        let groups = layout.displayed(panels.inspector_open, draft.toolbar.show_developer_tools);
        // Graph and Agent can occupy the dock even with the inspector closed.
        let mut dock = if panels.inspector_open || !groups.is_empty() {
            panels
                .dock_width
                .filter(|&w| valid_dock_width(w))
                .unwrap_or(320.)
        } else {
            0.
        };
        let mut sidebar = panels
            .sidebar_width
            .filter(|&w| valid_sidebar_width(w))
            .unwrap_or(260.);
        // Match Workspace::should_fold_sidebar. A manual reveal overrides auto-folding.
        let folded = minimum_page.is_some_and(|page| {
            (dock > 0. && width < 900.) || (page > 0. && width - sidebar - dock < page)
        });
        if folded || panels.sidebar_collapsed {
            sidebar = 0.;
        } else if dock > 0. {
            (sidebar, dock) = fit_widths(width, sidebar, dock);
        }
        let sections = layout
            .sections
            .iter()
            .copied()
            .filter(|&s| {
                sidebar > 0.
                    && layout.visible(s)
                    && (s != Section::Pinned || has_pins || !layout.visible(Section::Notes))
            })
            .collect();
        let views: &[Tool] = match draft.mode {
            ViewMode::Live => &[Tool::Live],
            ViewMode::Source => &[Tool::Source],
            ViewMode::Preview => &[Tool::Preview],
            ViewMode::Split => &[Tool::Source, Tool::Preview],
        };
        Self {
            sidebar,
            sections,
            views,
            dock,
            groups,
        }
    }
}

pub(crate) fn collapsed(panels: &VaultPanels, active: Panel) -> bool {
    let panes = &panels.panes;
    match active {
        Panel::Outline => !panes.outline,
        Panel::Links => !panes.backlinks && !panes.outgoing,
        Panel::Tasks => !panes.tasks,
        Panel::Tags => !panes.tags,
        _ => false,
    }
}

// Auto-sized panels depend on note contents. Use the arrange dialog's
// nominal height for those, and the dock's own defaults for fixed panels.
pub(crate) fn group_height(panels: &VaultPanels, active: Panel) -> f32 {
    panels
        .dock_heights
        .get(active.id())
        .copied()
        .filter(|h| h.is_finite() && *h > 0.)
        .map(|h| active.clamp_height(h))
        .unwrap_or(match active {
            Panel::Graph => 260.,
            Panel::Agent => 410.,
            _ if collapsed(panels, active) => 48.,
            _ => 160.,
        })
}

pub(crate) fn changed_controls(
    current: &ToolbarLayout,
    next: &ToolbarLayout,
    l: Language,
) -> Vec<String> {
    let visible = |layout: &ToolbarLayout| {
        Bar::ALL
            .into_iter()
            .flat_map(|bar| layout.visible(bar))
            .collect::<Vec<_>>()
    };
    let (before, after) = (visible(current), visible(next));
    let mut changes = Vec::new();
    for (label, tools, other) in [
        (l.text("Shows", "Viser"), &after, &before),
        (l.text("Hides", "Skjuler"), &before, &after),
    ] {
        let names = tools
            .iter()
            .filter(|tool| !other.contains(tool))
            .map(|tool| tool.label(l))
            .collect::<Vec<_>>();
        if !names.is_empty() {
            changes.push(format!("{label} · {}", names.join(", ")));
        }
    }
    if changes.is_empty() && before != after {
        changes.push(
            l.text("Changes control order", "Endrer rekkefølgen på kontrollene")
                .into(),
        );
    }
    if current.zen_figures() != next.zen_figures() {
        let figures = next
            .zen_figures()
            .iter()
            .map(|tool| tool.label(l))
            .collect::<Vec<_>>();
        changes.push(if figures.is_empty() {
            l.text("Zen · No statistics", "Zen · Ingen statistikk")
                .into()
        } else {
            format!("Zen · {}", figures.join(", "))
        });
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_presets::Kind;
    use Panel::*;
    use Section::*;

    #[test]
    fn sidebar_matches_order_visibility_and_empty_pinned_section() {
        let mut draft = Preset::original(Kind::Journal);
        let preview = |p: &Preset, pinned| Preview::new(p, 1200., pinned, Some(0.));
        assert_eq!(
            preview(&draft, false).sections,
            [Navigation, Calendar, Notes]
        );
        assert_eq!(
            preview(&draft, true).sections,
            [Navigation, Calendar, Pinned, Notes]
        );
        draft.panels.layout.set_visible(Notes, false);
        assert_eq!(
            preview(&draft, false).sections,
            [Navigation, Calendar, Pinned]
        );
        draft.panels.sidebar_collapsed = true;
        assert!(preview(&draft, true).sections.is_empty());
    }

    #[test]
    fn dock_uses_visible_tabs_active_height_and_developer_filter() {
        let mut draft = Preset::original(Kind::Knowledge);
        draft.panels.layout.tab(Agent, Outline);
        draft.panels.dock_heights.insert("outline".into(), 240.);
        draft.panels.dock_heights.insert("properties".into(), 64.);
        let preview = Preview::new(&draft, 1200., false, Some(0.));
        assert_eq!(preview.groups.len(), 2);
        assert_eq!(preview.groups[0].tabs, [Outline, Properties]);
        assert_eq!(preview.groups[0].active, Outline);
        assert_eq!(group_height(&draft.panels, preview.groups[0].active), 240.);
        assert_eq!(preview.groups[1].active, Links);
        draft.panels.panes.backlinks = false;
        assert!(!collapsed(&draft.panels, Links));
        draft.panels.panes.outgoing = false;
        assert!(collapsed(&draft.panels, Links));
        assert!(group_height(&draft.panels, Links) < group_height(&draft.panels, Outline));
        draft.panels.inspector_open = false;
        assert_eq!(Preview::new(&draft, 1200., false, Some(0.)).dock, 0.);
        draft.toolbar.show_developer_tools = true;
        assert_eq!(
            Preview::new(&draft, 1200., false, Some(0.)).groups[0].tabs,
            [Agent]
        );
    }

    #[test]
    fn split_and_resizing_project_without_mutating_the_draft() {
        let mut draft = Preset::original(Kind::Projects);
        draft.mode = ViewMode::Split;
        draft.panels.sidebar_width = Some(400.);
        draft.panels.dock_width = Some(480.);
        let wide = Preview::new(&draft, 1600., false, Some(576.));
        assert_eq!(wide.views, [Tool::Source, Tool::Preview]);
        assert_eq!((wide.sidebar, wide.dock), (400., 480.));
        assert_eq!(wide.groups[0].active, Tasks);
        let narrow = Preview::new(&draft, 810., false, Some(576.));
        assert_eq!((narrow.sidebar, narrow.dock), (0., 480.));
        let revealed = Preview::new(&draft, 810., false, None);
        assert_eq!(
            (revealed.sidebar, revealed.dock),
            fit_widths(810., 400., 480.)
        );
        assert_eq!(draft.panels.sidebar_width, Some(400.));
    }

    #[test]
    fn tool_changes_name_only_controls_that_actually_change() {
        let current = ToolbarLayout::writing();
        let mut zen = current.clone();
        zen.set_zen(Tool::Characters, true);
        assert_eq!(
            changed_controls(&current, &zen, Language::Norwegian),
            ["Zen · Antall tegn"]
        );
        assert_eq!(
            changed_controls(&zen, &current, Language::English),
            ["Zen · No statistics"]
        );
        let mut next = current.clone();
        next.set_pinned(Tool::Agent, false);
        assert!(changed_controls(&current, &next, Language::English).is_empty());
        next.set_pinned(Tool::Words, false);
        next.set_pinned(Tool::Characters, true);
        assert_eq!(
            changed_controls(&current, &next, Language::Norwegian),
            ["Viser · Antall tegn", "Skjuler · Antall ord"]
        );
    }
}
