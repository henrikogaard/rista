//! Panel navigation never reconstructs an editor session or starts a tool.
use super::*;
use crate::accessibility::{KeyboardStopExt as _, SwitchExt as _};
use crate::panel_layout::{Group, Row, Step};
use crate::workspace_design::{beside, Density};
use gpui_kit::base::{resize_handle, HandleEdge};
use gpui_kit::component::switch::Switch;

// GPUI clamps scroll_to_top_of_item to the end of the content. Only an
// overflowing stack can leave a partial preceding row above the requested group.
fn reveal_padding(height: Pixels, group_top: Pixels, content_height: Pixels) -> Pixels {
    if content_height <= height {
        return px(0.);
    }
    (height - (content_height - group_top)).max(px(0.))
}

impl Workspace {
    pub(super) fn sync_panel_state(&mut self, cx: &mut Context<Self>) {
        let panes = &self.settings.panes;
        self.starred_open = panes.starred;
        self.tags_open = panes.tags;
        self.tasks_open = panes.tasks;
        self.outline_open = panes.outline;
        self.backlinks_open = panes.backlinks;
        self.outgoing_open = panes.outgoing;
        self.cal_open = panes.calendar;
        if self.settings.properties_visibility != self.settings_baseline.properties_visibility {
            for doc in &self.docs {
                doc.entity.update(cx, |doc, cx| {
                    if doc.is_canvas {
                        doc.refresh_canvas_settings(&self.settings, cx);
                    } else {
                        doc.callout_folds = preview::CalloutFolds::default();
                        doc.refresh_preview_style(cx);
                    }
                });
            }
        }
    }

    pub(super) fn restore_vault_panels(&mut self, root: &Path, cx: &mut Context<Self>) {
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
        self.sync_panel_state(cx);
        self.layout_epoch = self.layout_epoch.wrapping_add(1);
    }

    pub(crate) fn apply_panel_layout(&mut self, mut layout: PanelLayout, cx: &mut Context<Self>) {
        layout.normalize();
        self.settings.graph_dock_open = layout.shown(Panel::Graph);
        self.settings.agent_open = layout.shown(Panel::Agent);
        if self.settings.sidebar_width != self.settings_baseline.sidebar_width
            || self.settings.dock_width != self.settings_baseline.dock_width
        {
            self.layout_epoch = self.layout_epoch.wrapping_add(1);
        }
        self.settings.panel_layout = layout;
        self.sync_panel_state(cx);
        self.persist_settings(cx);
        cx.notify();
    }

    pub(crate) fn show_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if panel == Panel::Agent && !self.settings.toolbar_layout.show_developer_tools {
            return;
        }
        if !matches!(panel, Panel::Graph | Panel::Agent) {
            self.settings.inspector_open = true;
        }
        let mut layout = self.settings.panel_layout.clone();
        layout.select(panel);
        match panel {
            Panel::Outline => self.settings.panes.outline = true,
            Panel::Links => self.settings.panes.backlinks = true,
            Panel::Tasks => self.settings.panes.tasks = true,
            Panel::Tags => self.settings.panes.tags = true,
            _ => {}
        }
        self.reveal_panel = true;
        self.panel_focus = Some((panel, cx.focus_handle()));
        self.apply_panel_layout(layout, cx);
    }

    pub(super) fn hide_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.change_panels(cx, |layout| layout.hide(panel));
    }

    pub(super) fn panel_active(&self, panel: Panel) -> bool {
        self.settings
            .panel_layout
            .displayed(
                self.settings.inspector_open,
                self.settings.toolbar_layout.show_developer_tools,
            )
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

#[derive(Clone)]
struct ResizePanel(Panel);
impl Render for ResizePanel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Workspace {
    fn change_panels(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut PanelLayout)) {
        let mut layout = self.settings.panel_layout.clone();
        edit(&mut layout);
        self.apply_panel_layout(layout, cx);
    }

    fn render_panel_properties(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ui = Metrics::get(cx);
        let properties = self
            .active_doc()
            .map(|doc| properties::written(doc.read(cx).editor.read(cx).value().as_ref()))
            .unwrap_or_default();
        v_flex()
            .w_full()
            .child(
                ui.panel_heading(self.tr("Properties", "Egenskaper"), properties.len(), cx)
                    .when(self.active_doc().is_some(), |row| {
                        row.child(
                            ui.tool(
                                "inspector-properties",
                                assets::IconName::SquarePen,
                                self.tr("Edit properties", "Rediger egenskaper"),
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.show_properties(window, cx)),
                            ),
                        )
                    }),
            )
            .children(
                properties
                    .into_iter()
                    .enumerate()
                    .map(|(ix, (key, value))| {
                        let value = properties::display_value(value.shown());
                        let detail = format!("{key} · {value}");
                        h_flex()
                            .id(("inspector-property", ix))
                            .w_full()
                            .min_h(ui.target)
                            .px(ui.panel_padding())
                            .py((ui.target - ui.label - px(5.)) / 2.)
                            .items_start()
                            .gap_2()
                            .text_size(ui.label)
                            .line_height(ui.label + px(5.))
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(detail.clone())
                                    .build(window, cx)
                            })
                            .child(
                                div()
                                    .w(relative(0.28))
                                    .min_w(px(60.))
                                    .max_w(px(112.))
                                    .flex_shrink_0()
                                    .text_size(ui.caption)
                                    .truncate()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(key),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .line_clamp(3)
                                    .text_ellipsis()
                                    .child(value),
                            )
                    }),
            )
    }

    fn panel_height(&self, panel: Panel) -> Option<f32> {
        self.panel_resize
            .filter(|(p, _)| *p == panel)
            .map(|(_, h)| h)
            .or_else(|| self.saved_dock_height(panel.id()).map(f32::from))
            .or(match panel {
                Panel::Graph => Some(260.),
                Panel::Agent => Some(410.),
                _ => None,
            })
    }

    fn render_panel_group(
        &self,
        group: Group,
        stretch_chat: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let panel = group.active;
        let theme = cx.theme().colors;
        let height = self.panel_height(panel);
        let stretch = stretch_chat && panel == Panel::Agent;
        let content = match panel {
            Panel::Properties => self.render_panel_properties(cx).into_any_element(),
            Panel::Outline => self.render_outline(cx).into_any_element(),
            Panel::Links => v_flex()
                .child(self.render_backlinks_pane(cx))
                .child(self.render_outgoing_pane(cx))
                .into_any_element(),
            Panel::Tasks => self.render_tasks(cx).into_any_element(),
            Panel::Tags => self.render_tags(cx).into_any_element(),
            Panel::Graph => self.render_graph_dock_panel(window, cx).into_any_element(),
            Panel::Agent => gpui_kit::base::cached_unless_a11y(
                self.agent_panel.clone().into(),
                StyleRefinement::default().size_full(),
                window,
            ),
        };
        let ui = Metrics::get(cx);
        v_flex()
            .w_full()
            .flex_none()
            .when(stretch, |el| el.h_full())
            .id(("inspector-group", panel as usize))
            .role(Role::Group)
            .aria_label(panel.label(self.settings.language))
            .when_some(
                self.panel_focus.as_ref().filter(|(p, _)| *p == panel),
                |el, (_, focus)| {
                    el.track_focus(focus)
                        .focus_visible(move |s| s.border_1().border_color(theme.ring))
                },
            )
            .when(group.tabs.len() > 1, |row| {
                row.child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .gap_1()
                        .px_1()
                        .py_1()
                        .children(group.tabs.into_iter().map(|tab| {
                            let label = tab.label(self.settings.language);
                            ui.choice(
                                Button::new(SharedString::from(format!("panel-tab-{}", tab.id())))
                                    .ghost()
                                    .small()
                                    .label(label)
                                    .accessibility_label(label),
                                panel == tab,
                                cx,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| this.show_panel(tab, cx)))
                        })),
                )
            })
            .child(
                div()
                    .relative()
                    .w_full()
                    .pb_1()
                    .when(stretch, |el| el.flex_1().min_h_0().flex().flex_col())
                    .on_drag_move::<ResizePanel>(cx.listener(
                        move |this, event: &DragMoveEvent<ResizePanel>, _, cx| {
                            if event.drag(cx).0 == panel {
                                let h = f32::from(event.event.position.y - event.bounds.top());
                                this.panel_resize = Some((panel, panel.clamp_height(h)));
                                cx.notify();
                            }
                        },
                    ))
                    .child(
                        div()
                            .id(SharedString::from(format!("panel-scroll-{}", panel.id())))
                            .w_full()
                            .when(stretch, |el| el.flex_1().min_h_0())
                            .when_some(height.filter(|_| !stretch), |el, height| {
                                el.h(px(panel.clamp_height(height)))
                            })
                            // Links contains both Backlinks and Outgoing links. Give
                            // each list the normal allowance before nesting a scroller.
                            .when(height.is_none(), |el| {
                                el.max_h(match panel {
                                    Panel::Links => ui.row * 18.,
                                    // Allow the heading plus six tasks, including wrapped
                                    // two-line titles, their source and vertical padding.
                                    Panel::Tasks => {
                                        ui.row + (ui.label * 2. + ui.caption + px(22.)) * 6.
                                    }
                                    _ => ui.row * 9.,
                                })
                            })
                            .overflow_y_scroll()
                            .child(content),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .w_full()
                            .h(px(1.))
                            .bg(theme.border),
                    )
                    .child(
                        resize_handle(
                            SharedString::from(format!("panel-size-{}", panel.id())),
                            gpui_kit::Axis::Vertical,
                        )
                        .inside(HandleEdge::Trailing)
                        .on_drag(ResizePanel(panel), |drag, _, _, cx| {
                            cx.new(|_| drag.clone())
                        }),
                    ),
            )
    }

    fn finish_panel_resize(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((panel, height)) = self.panel_resize.take() {
            self.settings.dock_heights.insert(panel.id().into(), height);
            self.persist_settings(cx);
            cx.notify();
        }
    }

    pub(super) fn render_panel_dock(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ui = Metrics::get(cx);
        let groups = self.settings.panel_layout.displayed(
            self.settings.inspector_open,
            self.settings.toolbar_layout.show_developer_tools,
        );
        let solo = groups.len() == 1 && groups[0].active == Panel::Agent;
        let target = self.panel_focus.as_ref().and_then(|(panel, focus)| {
            let index = groups.iter().position(|group| group.active == *panel)?;
            Some((index, focus))
        });
        // Use the available height for an opened chat at the end of the stack.
        // A saved or dragged height always wins, including in a solo dock.
        let stretch_chat = (solo
            || target
                .is_some_and(|(i, _)| i + 1 == groups.len() && groups[i].active == Panel::Agent))
            && self.panel_resize.is_none()
            && self.saved_dock_height(Panel::Agent.id()).is_none();
        let mut padding = px(0.);
        if std::mem::take(&mut self.reveal_panel) {
            // Wait for the new groups to be measured before revealing just once.
            if let Some((index, focus)) = target {
                let focus = focus.clone();
                let scroll = self.sidebar_details_scroll.clone();
                window.on_next_frame(move |window, cx| {
                    // Keep the caret if opening the panel already focused a child.
                    if !focus.contains_focused(window, cx) {
                        focus.focus(window, cx);
                    }
                    scroll.scroll_to_top_of_item(index);
                    window.refresh();
                });
            }
        } else if let Some((index, _)) = target {
            // Keep enough scroll range for the header, without changing the
            // reader's offset on subsequent renders. Child bounds are unscrolled.
            let scroll = &self.sidebar_details_scroll;
            if let (Some(group), Some(last)) = (
                scroll.bounds_for_item(index),
                scroll.bounds_for_item(groups.len() - 1),
            ) {
                let dock = scroll.bounds();
                padding = reveal_padding(
                    dock.size.height,
                    group.top() - dock.top(),
                    last.bottom() - dock.top(),
                );
            }
        }
        v_flex()
            .size_full()
            .bg(cx.theme().group_box)
            .rounded(cx.theme().radius_lg)
            .overflow_hidden()
            .child(
                ui.header()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(ui.label + px(1.))
                            .font_semibold()
                            .child(if solo {
                                "Agent"
                            } else {
                                self.tr("Inspector", "Inspektør")
                            }),
                    )
                    .child(
                        ui.tool(
                            "inspector-arrange",
                            assets::IconName::SlidersHorizontal,
                            self.tr("Arrange inspector panels", "Ordne inspektørpaneler"),
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.arrange_panels(window, cx)),
                        ),
                    )
                    .when(self.settings.inspector_open, |row| {
                        row.child(
                            ui.tool(
                                "close-inspector",
                                assets::IconName::X,
                                self.tr("Hide inspector", "Skjul inspektør"),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings.inspector_open = false;
                                this.persist_settings(cx);
                                cx.notify();
                            })),
                        )
                    }),
            )
            .child(
                v_flex()
                    .id("inspector-details")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .px(ui.gap)
                    .when(!stretch_chat, |column| column.pb(padding))
                    .gap_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar_details_scroll)
                    // The resize handle occludes its parent. It counts as an
                    // outside release even if the pointer is still in the dock.
                    .capture_any_mouse_up(cx.listener(Self::finish_panel_resize))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_panel_resize))
                    .when(groups.is_empty(), |column| {
                        column.child(
                            Button::new("restore-inspector")
                                .ghost()
                                .small()
                                .label(self.tr("Show panels…", "Vis paneler…"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.arrange_panels(window, cx)
                                })),
                        )
                    })
                    .children(
                        groups
                            .into_iter()
                            .map(|g| self.render_panel_group(g, stretch_chat, window, cx)),
                    )
                    .vertical_scrollbar(&self.sidebar_details_scroll),
            )
    }
}

impl Workspace {
    /// Panels are arranged on their own page of the settings window.
    pub(super) fn arrange_panels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(Some(crate::settings_panel::Target::PANELS), window, cx);
    }

    /// Both columns of panels, one after the other, with a way back to the start.
    pub(crate) fn panels_page(&self, cx: &mut Context<Self>) -> Div {
        let ui = Metrics::get(cx);
        v_flex()
            .w_full()
            .gap_3()
            .text_size(ui.label)
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.tr(
                                "Drag a name to reorder, or point at a row for its arrows. Tab reaches them too.",
                                "Dra et navn for å endre rekkefølgen, eller pek på en rad for å få frem pilene. Tab går også til dem.",
                            )),
                    )
                    .child(
                        Button::new("panel-reset")
                            .ghost()
                            .small()
                            .flex_none()
                            .label(self.tr("Reset layout", "Tilbakestill oppsett"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings.sidebar_collapsed = false;
                                this.narrow_sidebar_requested = true;
                                this.settings.sidebar_width = None;
                                this.settings.dock_width = None;
                                this.settings.dock_heights.clear();
                                this.settings.panes = Default::default();
                                this.settings.inspector_open = true;
                                this.apply_panel_layout(PanelLayout::default(), cx);
                            })),
                    )
                    .keyboard_stop(),
            )
            .child(self.panel_section(false, cx))
            .child(
                self.panel_section(true, cx)
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_3(),
            )
    }

    fn panel_section(&self, inspector: bool, cx: &mut Context<Self>) -> Div {
        let ui = Metrics::get(cx);
        let layout = &self.settings.panel_layout;
        let width = if inspector {
            self.settings.dock_width.unwrap_or(320.)
        } else {
            self.effective_sidebar_width()
        };
        let (title, shown, show, width_name) = if inspector {
            (
                self.tr("Inspector", "Inspektør"),
                self.settings.inspector_open,
                self.tr("Show inspector", "Vis inspektør"),
                self.tr("Inspector width", "Inspektørbredde"),
            )
        } else {
            (
                self.tr("Sidebar", "Sidepanel"),
                !self.sidebar_hidden(),
                self.tr("Show sidebar", "Vis sidepanel"),
                self.tr("Sidebar width", "Sidepanelbredde"),
            )
        };
        let line = |name: &'static str, control: AnyElement| {
            let text = div().debug_selector(|| format!("row:{name}")).child(name);
            beside(text, control).min_h(ui.target)
        };
        let mut body = v_flex()
            .w_full()
            .gap_1()
            .child(
                ui.section(title, cx)
                    .id(if inspector {
                        "arrange-inspector"
                    } else {
                        "arrange-sidebar"
                    })
                    .role(Role::Heading)
                    .aria_label(title)
                    .font_semibold()
                    .text_color(cx.theme().foreground),
            )
            .child(line(
                show,
                Switch::new(if inspector {
                    "arrange-show-inspector"
                } else {
                    "arrange-show-sidebar"
                })
                .small()
                .checked(shown)
                .accessibility_label(show)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if inspector {
                        this.settings.inspector_open = !this.settings.inspector_open;
                        this.persist_settings(cx);
                        cx.notify();
                    } else {
                        this.on_toggle_sidebar(&ToggleSidebar, window, cx);
                    }
                }))
                .ring_outside()
                .into_any_element(),
            ))
            .child(line(
                width_name,
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{width:.0} px")),
                    )
                    .children([-20., 20.].into_iter().enumerate().map(|(ix, step)| {
                        let (icon, label) = if ix == 0 {
                            (assets::IconName::Minus, self.tr("Narrower", "Smalere"))
                        } else {
                            (assets::IconName::Plus, self.tr("Wider", "Bredere"))
                        };
                        ui.tool(
                            (
                                if inspector {
                                    "inspector-width"
                                } else {
                                    "sidebar-width"
                                },
                                ix,
                            ),
                            icon,
                            format!("{width_name} · {label}"),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if inspector {
                                this.settings.dock_width = Some((width + step).clamp(220., 520.));
                                this.settings.inspector_open = true;
                            } else {
                                this.settings.sidebar_width =
                                    Some((width + step).clamp(200., 420.));
                                this.settings.sidebar_collapsed = false;
                                this.narrow_sidebar_requested = true;
                            }
                            this.layout_epoch = this.layout_epoch.wrapping_add(1);
                            this.persist_settings(cx);
                            cx.notify();
                        }))
                    }))
                    .into_any_element(),
            ));
        if inspector {
            return body.child(self.inspector_sections(cx));
        }
        // The sidebar is one column: its parts only change places.
        let rows = layout.rows(false);
        let mut card = Self::panel_card(cx);
        for (index, &row) in rows.iter().enumerate() {
            let nudge = |to: Option<usize>| {
                to.and_then(|to| rows.get(to))
                    .map(|&to| (Nudge::To(to), Step::Swap))
            };
            card = card.child(self.panel_row(
                row,
                nudge(index.checked_sub(1)),
                nudge(Some(index + 1)),
                cx,
            ));
        }
        body = body.child(card);
        for (ix, (name, enabled)) in [
            (self.tr("Folder icons", "Mappeikoner"), layout.folder_icons),
            (
                self.tr("Folder colours", "Mappefarger"),
                layout.folder_colors,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            body = body.child(line(
                name,
                Switch::new(("tree-options", ix))
                    .small()
                    .checked(enabled)
                    .accessibility_label(name)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_panels(cx, |layout| {
                            if ix == 0 {
                                layout.folder_icons = !enabled;
                            } else {
                                layout.folder_colors = !enabled;
                            }
                        });
                    }))
                    .ring_outside()
                    .into_any_element(),
            ));
        }
        body.child(line(
            self.tr("File tree density", "Tetthet i filtreet"),
            h_flex()
                .gap_1()
                .flex_wrap()
                .children(
                    [
                        (self.tr("Follow workspace", "Følg arbeidsområdet"), None),
                        (self.tr("Compact", "Kompakt"), Some(Density::Compact)),
                        (
                            self.tr("Comfortable", "Behagelig"),
                            Some(Density::Comfortable),
                        ),
                        (self.tr("Spacious", "Romslig"), Some(Density::Spacious)),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(ix, (label, density))| {
                        ui.choice(
                            Button::new(("tree-density", ix))
                                .ghost()
                                .small()
                                .label(label),
                            layout.density == density,
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_panels(cx, |layout| layout.density = density);
                        }))
                    }),
                )
                .into_any_element(),
        ))
    }

    /// One flat box of rows that belong together.
    fn panel_card(cx: &App) -> Div {
        v_flex()
            .w_full()
            .px_2()
            .py_0p5()
            .rounded(cx.theme().radius)
            .bg(cx.theme().muted.opacity(0.35))
    }

    /// The inspector, section by section. Panels in one box share a section
    /// as tabs. A row dropped on a row joins its box. A row dropped between
    /// two boxes gets a section of its own there.
    fn inspector_sections(&self, cx: &mut Context<Self>) -> Div {
        let layout = &self.settings.panel_layout;
        let developer = self.settings.toolbar_layout.show_developer_tools;
        let listed = move |panel: Panel| developer || panel != Panel::Agent;
        let muted = cx.theme().muted_foreground;
        let gap = |at: usize, cx: &mut Context<Self>| {
            div()
                .id(("arrange-gap", at))
                .w_full()
                .h(px(8.))
                .rounded(px(4.))
                .drag_over::<Row>(|style, row, _, cx| {
                    if matches!(row, Row::Inspector(_)) {
                        style.bg(cx.theme().muted_foreground.opacity(0.35))
                    } else {
                        style
                    }
                })
                .on_drop::<Row>(cx.listener(move |this, from: &Row, _, cx| {
                    if let Row::Inspector(panel) = *from {
                        this.change_panels(cx, |layout| layout.own_section(panel, at));
                    }
                }))
        };
        let mut list = v_flex().w_full().child(
            div()
                .pb_1()
                .text_caption()
                .text_color(muted)
                .child(self.tr(
                    "Each box is a section of the inspector. Panels in the same box share it as tabs. Drop a panel in a box or between two.",
                    "Hver boks er en seksjon i inspektøren. Paneler i samme boks deler den som faner. Slipp et panel i en boks eller mellom to.",
                )),
        );
        let mut end = 0;
        for (at, group) in layout.groups.iter().enumerate() {
            let tabs: Vec<Panel> = group.tabs.iter().copied().filter(|p| listed(*p)).collect();
            if tabs.is_empty() {
                continue;
            }
            let mut card = Self::panel_card(cx);
            if tabs.len() > 1 {
                card = card.child(
                    div()
                        .pt_1()
                        .text_caption()
                        .text_color(muted)
                        .child(self.tr("Tabs in one section", "Faner i samme seksjon")),
                );
            }
            for panel in tabs {
                let nudge = |up: bool| {
                    layout
                        .step_kind(panel, up, listed)
                        .map(|step| (Nudge::Step, step))
                };
                card = card.child(self.panel_row(
                    Row::Inspector(panel),
                    nudge(true),
                    nudge(false),
                    cx,
                ));
            }
            list = list.child(gap(at, cx)).child(card);
            end = at + 1;
        }
        list.child(gap(end, cx))
    }

    fn panel_row(
        &self,
        row: Row,
        up: Option<(Nudge, Step)>,
        down: Option<(Nudge, Step)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let layout = &self.settings.panel_layout;
        let lang = self.settings.language;
        let ui = Metrics::get(cx);
        let muted = cx.theme().muted_foreground;
        let (id, name, visible) = match row {
            Row::Sidebar(s) => (s.id(), s.label(lang), layout.visible(s)),
            Row::Inspector(p) => (p.id(), p.label(lang), layout.shown(p)),
        };
        let key = |suffix: &str| SharedString::from(format!("arrange-{id}-{suffix}"));
        let state = if visible {
            self.tr("Shown", "Synlig")
        } else {
            self.tr("Hidden", "Skjult")
        };
        let mut line = h_flex()
            .id(key("row"))
            .group("panel-item")
            .w_full()
            .min_h(ui.target)
            .items_center()
            .gap_1()
            .rounded(cx.theme().radius)
            .drag_over::<Row>(move |style, from, _, cx| {
                // A sidebar part and an inspector panel never trade places.
                if std::mem::discriminant(from) == std::mem::discriminant(&row) {
                    style.bg(cx.theme().muted)
                } else {
                    style
                }
            })
            .on_drop::<Row>(cx.listener(move |this, from, _, cx| {
                this.change_panels(cx, |layout| layout.move_row(*from, row));
            }))
            .child(
                h_flex()
                    .id(key("drag"))
                    .flex_1()
                    .min_w_0()
                    .gap_1p5()
                    .items_center()
                    .cursor_grab()
                    .child(
                        Icon::new(assets::IconName::GripVertical)
                            .size_3p5()
                            .flex_none()
                            .text_color(muted.opacity(0.7)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(!visible, |name| name.text_color(muted))
                            .child(name),
                    )
                    .on_drag(row, move |_, _, _, cx| {
                        cx.new(|_| TreeDragPreview { label: name.into() })
                    }),
            );
        let visibility = Switch::new(key("visible"))
            .small()
            .checked(visible)
            .accessibility_label(format!("{name} · {state}"))
            .on_click(cx.listener(move |this, _, _, cx| match row {
                Row::Sidebar(s) => {
                    this.settings.sidebar_collapsed = false;
                    this.narrow_sidebar_requested = true;
                    this.change_panels(cx, |layout| layout.set_visible(s, !visible));
                }
                Row::Inspector(p) if visible => this.hide_panel(p, cx),
                Row::Inspector(p) => this.show_panel(p, cx),
            }))
            .ring_outside();
        if let Row::Inspector(panel) = row {
            // A section is as tall as its content until a height is set here
            // or its edge is dragged in the inspector.
            let height = self.panel_height(panel);
            let quiet = |el: Button| {
                el.opacity(0.)
                    .group_hover("panel-item", |s| s.opacity(1.))
                    .focus(|s| s.opacity(1.))
            };
            let tall = self.tr("Height", "Høyde");
            for (index, (icon, step, action)) in [
                (assets::IconName::Minus, -32., self.tr("Lower", "Lavere")),
                (assets::IconName::Plus, 32., self.tr("Taller", "Høyere")),
            ]
            .into_iter()
            .enumerate()
            {
                if index == 1 {
                    line = line.child(
                        h_flex()
                            .w(px(52.))
                            .flex_none()
                            .justify_center()
                            .text_caption()
                            .text_color(muted)
                            .when(height.is_none(), |value| {
                                value
                                    .opacity(0.)
                                    .group_hover("panel-item", |s| s.opacity(1.))
                            })
                            .child(match height {
                                Some(height) => format!("{height:.0} px"),
                                None => self.tr("Auto", "Auto").to_string(),
                            }),
                    );
                }
                line = line.child(
                    quiet(ui.tool(
                        key(if index == 0 { "lower" } else { "taller" }),
                        icon,
                        format!("{name} · {tall} · {action}"),
                    ))
                    .disabled(!visible)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let height = this
                            .panel_height(panel)
                            .or_else(|| {
                                let index = this
                                    .settings
                                    .panel_layout
                                    .displayed(
                                        this.settings.inspector_open,
                                        this.settings.toolbar_layout.show_developer_tools,
                                    )
                                    .iter()
                                    .position(|g| g.active == panel)?;
                                this.sidebar_details_scroll
                                    .bounds_for_item(index)
                                    .map(|b| f32::from(b.size.height))
                            })
                            .unwrap_or(160.);
                        this.settings
                            .dock_heights
                            .insert(panel.id().into(), panel.clamp_height(height + step));
                        this.show_panel(panel, cx);
                    })),
                );
            }
        }
        for (is_up, nudge) in [(true, up), (false, down)] {
            let Some((nudge, step)) = nudge else {
                line = line.child(div().size(ui.target).flex_none());
                continue;
            };
            let action = match (step, is_up) {
                (Step::Swap, true) => self.tr("Move up", "Flytt opp"),
                (Step::Swap, false) => self.tr("Move down", "Flytt ned"),
                (Step::Split, true) => self.tr(
                    "Move to a section of its own, above",
                    "Flytt til en egen seksjon over",
                ),
                (Step::Split, false) => self.tr(
                    "Move to a section of its own, below",
                    "Flytt til en egen seksjon under",
                ),
                (Step::Join, true) => self.tr(
                    "Add as a tab in the section above",
                    "Legg til som fane i seksjonen over",
                ),
                (Step::Join, false) => self.tr(
                    "Add as a tab in the section below",
                    "Legg til som fane i seksjonen under",
                ),
            };
            line = line.child(
                ui.tool(
                    key(if is_up { "up" } else { "down" }),
                    if is_up {
                        assets::IconName::ArrowUp
                    } else {
                        assets::IconName::ArrowDown
                    },
                    format!("{name} · {action}"),
                )
                .opacity(0.)
                .group_hover("panel-item", |s| s.opacity(1.))
                .focus(|s| s.opacity(1.))
                .on_click(cx.listener(move |this, event, window, cx| {
                    let mut layout = this.settings.panel_layout.clone();
                    let more = match (nudge, row) {
                        (Nudge::To(to), _) => {
                            layout.move_row(row, to);
                            let rows = layout.rows(false);
                            let at = rows.iter().position(|r| *r == row);
                            at.is_some_and(|at| if is_up { at > 0 } else { at + 1 < rows.len() })
                        }
                        (Nudge::Step, Row::Inspector(panel)) => {
                            let developer = this.settings.toolbar_layout.show_developer_tools;
                            let listed = move |p: Panel| developer || p != Panel::Agent;
                            layout.step(panel, is_up, listed);
                            layout.step_kind(panel, is_up, listed).is_some()
                        }
                        (Nudge::Step, Row::Sidebar(_)) => return,
                    };
                    // The arrow at the new edge will no longer be a tab stop.
                    if !more && matches!(event, ClickEvent::Keyboard(_)) {
                        if is_up {
                            window.focus_next(cx);
                        } else {
                            window.focus_prev(cx);
                        }
                    }
                    this.apply_panel_layout(layout, cx);
                })),
            );
        }
        line.child(visibility).keyboard_stop()
    }
}

/// What an arrow on a row of the Panels page does.
#[derive(Clone, Copy)]
enum Nudge {
    /// Trade places with a neighbouring part of the sidebar.
    To(Row),
    /// Step an inspector panel through the sections.
    Step,
}

#[cfg(test)]
mod tests {
    use super::reveal_padding;
    use gpui_kit::px;

    #[test]
    fn inspector_reveal_only_extends_a_short_tail_in_an_overflowing_stack() {
        // The stacked chat is 414 px tall in a 692 px dock. Scrolling to the
        // old end left 278 px of Tags and a partial task above the chat.
        assert_eq!(reveal_padding(px(692.), px(1000.), px(1414.)), px(278.));
        assert_eq!(reveal_padding(px(692.), px(300.), px(1414.)), px(0.));
        assert_eq!(reveal_padding(px(692.), px(200.), px(614.)), px(0.));
    }
}
