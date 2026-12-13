//! Panel navigation never reconstructs an editor session or starts a tool.
use super::*;

impl Workspace {
    pub(super) fn sync_panel_disclosures(&mut self) {
        let panes = &self.settings.panes;
        self.starred_open = panes.starred;
        self.tags_open = panes.tags;
        self.tasks_open = panes.tasks;
        self.outline_open = panes.outline;
        self.backlinks_open = panes.backlinks;
        self.outgoing_open = panes.outgoing;
        self.cal_open = panes.calendar;
    }

    pub(super) fn restore_vault_panels(&mut self, root: &Path, cx: &App) {
        let catalog = &cx
            .global::<crate::windows::WindowManager>()
            .settings
            .vault_panels;
        if let Some(saved) = catalog.get(root) {
            saved.clone().apply(&mut self.settings);
        } else {
            let mut defaults = crate::panel_layout::VaultPanels::default();
            // An older profile's explicit global preference is its migration default.
            if catalog.is_empty() {
                defaults.properties = self.settings.properties_visibility;
            }
            defaults.apply(&mut self.settings);
        }
        self.sync_panel_disclosures();
        self.layout_epoch = self.layout_epoch.wrapping_add(1);
    }

    pub(crate) fn apply_panel_layout(&mut self, mut layout: PanelLayout, cx: &mut Context<Self>) {
        layout.normalize();
        self.settings.graph_dock_open = layout.shown(Panel::Graph);
        self.settings.agent_open = layout.shown(Panel::Agent);
        self.settings.panel_layout = layout;
        self.sync_panel_disclosures();
        if self.settings.properties_visibility != self.settings_baseline.properties_visibility {
            for doc in &self.docs {
                doc.entity.update(cx, |doc, cx| {
                    doc.callout_folds = preview::CalloutFolds::default();
                    doc.refresh_preview_style(cx);
                });
            }
        }
        self.persist_settings(cx);
        cx.notify();
    }

    pub(crate) fn show_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if !matches!(panel, Panel::Graph | Panel::Agent) {
            self.settings.inspector_open = true;
        }
        let mut layout = self.settings.panel_layout.clone();
        layout.select(panel);
        self.apply_panel_layout(layout, cx);
    }

    pub(super) fn hide_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        let mut layout = self.settings.panel_layout.clone();
        layout.hide(panel);
        self.apply_panel_layout(layout, cx);
    }

    pub(super) fn panel_active(&self, panel: Panel) -> bool {
        self.settings
            .panel_layout
            .displayed(self.settings.inspector_open)
            .iter()
            .any(|group| group.active == panel)
    }

    pub(super) fn toggle_panel(&mut self, panel: Panel, cx: &mut Context<Self>) -> bool {
        if self.panel_active(panel) {
            self.hide_panel(panel, cx);
            false
        } else {
            self.show_panel(panel, cx);
            true
        }
    }
}
