//! Panel navigation never reconstructs an editor session or starts a tool.
use super::*;
use crate::panel_layout::{Group, Row};
use crate::workspace_design::Density;
use gpui_kit::base::{resize_handle, HandleEdge};
use std::cell::Cell;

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
            .map(|doc| properties::properties(doc.read(cx).editor.read(cx).value().as_ref()))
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
                        let value = properties::display_value(&value);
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
            Panel::Graph => self.render_graph_dock_panel(cx).into_any_element(),
            Panel::Agent => self
                .agent_panel
                .clone()
                .cached(StyleRefinement::default().size_full())
                .into_any_element(),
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
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_panel_dialog(true, window, cx)
                        })),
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
                                    this.open_panel_dialog(true, window, cx)
                                })),
                        )
                    })
                    .children(
                        groups
                            .into_iter()
                            .map(|g| self.render_panel_group(g, stretch_chat, cx)),
                    )
                    .vertical_scrollbar(&self.sidebar_details_scroll),
            )
    }
}

impl Workspace {
    pub(super) fn arrange_panels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_panel_dialog(false, window, cx);
    }

    fn open_panel_dialog(&mut self, inspector: bool, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity();
        let page = Rc::new(Cell::new(inspector));
        let lang = self.settings.language;
        window.open_dialog(cx, move |dialog, window, cx| {
            let body = view.update(cx, |this, cx| this.panel_controls(page.clone(), window, cx));
            dialog
                .named_dialog(
                    lang.text("Arrange panels", "Ordne paneler"),
                    DialogSize::Medium,
                    lang,
                    cx,
                )
                .child(body)
        });
    }

    fn panel_controls(&self, page: Rc<Cell<bool>>, window: &Window, cx: &mut Context<Self>) -> Div {
        let ui = Metrics::get(cx);
        let layout = &self.settings.panel_layout;
        let inspector = page.get();
        let mut rows = layout.rows(inspector);
        if !self.settings.toolbar_layout.show_developer_tools {
            rows.retain(|row| *row != Row::Inspector(Panel::Agent));
        }
        let tabs = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .children(
                [
                    self.tr("Sidebar", "Sidepanel"),
                    self.tr("Inspector", "Inspektør"),
                ]
                .into_iter()
                .enumerate()
                .map(|(ix, label)| {
                    let page = page.clone();
                    ui.choice(
                        Button::new(("arrange-page", ix))
                            .ghost()
                            .small()
                            .label(label),
                        inspector == (ix == 1),
                        cx,
                    )
                    .on_click(move |_, window, _| {
                        page.set(ix == 1);
                        window.refresh();
                    })
                }),
            )
            .child(div().flex_1())
            .child(
                Button::new("panel-reset")
                    .ghost()
                    .small()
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
            );
        let mut body = v_flex()
            .w_full()
            .gap_2()
            .text_size(ui.label)
            .child(tabs)
            .child(div().text_color(cx.theme().muted_foreground).child(self.tr(
                "Drag a name or hover over a row to reorder. Tab reaches the arrows.",
                "Dra et navn eller pek på en rad for å endre rekkefølgen. Tab går til pilene.",
            )));
        for (index, &row) in rows.iter().enumerate() {
            body = body.child(self.panel_row(row, &rows, index, cx));
        }
        if !inspector {
            body = body
                .child(
                    h_flex().gap_2().children(
                        [
                            (self.tr("Folder icons", "Mappeikoner"), layout.folder_icons),
                            (
                                self.tr("Folder colours", "Mappefarger"),
                                layout.folder_colors,
                            ),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(ix, (name, enabled))| {
                            let state = if enabled {
                                self.tr("On", "På")
                            } else {
                                self.tr("Off", "Av")
                            };
                            ui.choice(
                                Button::new(("tree-options", ix))
                                    .ghost()
                                    .small()
                                    .label(format!("{name} · {state}")),
                                enabled,
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.change_panels(cx, |layout| {
                                        if ix == 0 {
                                            layout.folder_icons = !enabled;
                                        } else {
                                            layout.folder_colors = !enabled;
                                        }
                                    });
                                },
                            ))
                        }),
                    ),
                )
                .child(ui.section(self.tr("File tree density", "Tetthet i filtreet"), cx))
                .child(
                    h_flex().gap_1().flex_wrap().children(
                        [
                            (self.tr("Follow workspace", "Følg arbeidsområdet"), None),
                            (self.tr("Compact", "Kompakt"), Some(Density::Compact)),
                            (
                                self.tr("Comfortable", "Komfortabel"),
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
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.change_panels(cx, |layout| layout.density = density);
                                },
                            ))
                        }),
                    ),
                );
        }
        let width = if inspector {
            self.settings.dock_width.unwrap_or(320.)
        } else {
            self.effective_sidebar_width()
        };
        let name = if inspector {
            self.tr("Inspector width", "Inspektørbredde")
        } else {
            self.tr("Sidebar width", "Sidepanelbredde")
        };
        body.child(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    Button::new("arrange-visibility")
                        .small()
                        .ghost()
                        .label(
                            match (
                                inspector,
                                self.settings.inspector_open,
                                self.sidebar_hidden(window),
                            ) {
                                (true, true, _) => self.tr("Hide inspector", "Skjul inspektør"),
                                (true, false, _) => self.tr("Show inspector", "Vis inspektør"),
                                (false, _, true) => self.tr("Show sidebar", "Vis sidepanel"),
                                _ => self.tr("Hide sidebar", "Skjul sidepanel"),
                            },
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if inspector {
                                this.settings.inspector_open = !this.settings.inspector_open;
                                this.persist_settings(cx);
                                cx.notify();
                            } else {
                                this.on_toggle_sidebar(&ToggleSidebar, window, cx);
                            }
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .text_right()
                        .child(format!("{name} · {width:.0} px")),
                )
                .children([-20., 20.].into_iter().enumerate().map(|(ix, step)| {
                    let (icon, label) = if ix == 0 {
                        (assets::IconName::Minus, self.tr("Narrower", "Smalere"))
                    } else {
                        (assets::IconName::Plus, self.tr("Wider", "Bredere"))
                    };
                    ui.tool(("panel-width", ix), icon, format!("{name} · {label}"))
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
                })),
        )
    }

    fn panel_row(
        &self,
        row: Row,
        rows: &[Row],
        index: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let layout = &self.settings.panel_layout;
        let lang = self.settings.language;
        let ui = Metrics::get(cx);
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
            .items_center()
            .gap_1()
            .drag_over::<Row>(|style, _, _, cx| style.bg(cx.theme().muted))
            .on_drop::<Row>(cx.listener(move |this, from, _, cx| {
                this.change_panels(cx, |layout| layout.move_row(*from, row));
            }))
            .child(
                div()
                    .id(key("drag"))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .cursor_grab()
                    .child(name)
                    .on_drag(row, move |_, _, _, cx| {
                        cx.new(|_| TreeDragPreview { label: name.into() })
                    }),
            )
            .child(
                ui.choice(
                    Button::new(key("visible"))
                        .ghost()
                        .small()
                        .label(state)
                        .accessibility_label(format!("{name} · {state}")),
                    visible,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| match row {
                    Row::Sidebar(s) => {
                        this.settings.sidebar_collapsed = false;
                        this.narrow_sidebar_requested = true;
                        this.change_panels(cx, |layout| layout.set_visible(s, !visible));
                    }
                    Row::Inspector(p) if visible => this.hide_panel(p, cx),
                    Row::Inspector(p) => this.show_panel(p, cx),
                })),
            );
        if let Row::Inspector(panel) = row {
            let peer = layout
                .groups
                .iter()
                .find(|g| g.tabs.contains(&panel))
                .and_then(|g| {
                    g.tabs
                        .iter()
                        .find(|&&p| p != panel && rows.contains(&Row::Inspector(p)))
                })
                .copied();
            let above = rows[..index].iter().rev().find_map(|row| match row {
                Row::Inspector(p) if layout.shown(*p) => Some(*p),
                _ => None,
            });
            let target = peer.or(above);
            let action = if peer.is_some() {
                self.tr("Stack", "Stable")
            } else {
                self.tr("Tab above", "Fane over")
            };
            let hint = target
                .map(|p| format!("{name} · {action} · {}", p.label(lang)))
                .unwrap_or_else(|| format!("{name} · {action}"));
            line = line.child(
                Button::new(key("group"))
                    .ghost()
                    .small()
                    .min_w(px(84.))
                    .label(action)
                    .accessibility_label(hint.clone())
                    .tooltip(hint)
                    .disabled(target.is_none() || !visible)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(target) = target {
                            this.settings.inspector_open = true;
                            this.change_panels(cx, |layout| {
                                if peer.is_some() {
                                    layout.stack(panel, target, true);
                                } else {
                                    layout.tab(panel, target)
                                }
                            });
                        }
                    })),
            );
            for (icon, step, action) in [
                (assets::IconName::Minus, -32., self.tr("Shorter", "Lavere")),
                (assets::IconName::Plus, 32., self.tr("Taller", "Høyere")),
            ] {
                line = line.child(
                    ui.tool(key(action), icon, format!("{name} · {action}"))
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
        for (icon, target, action) in [
            (
                assets::IconName::ArrowUp,
                index.checked_sub(1),
                self.tr("Move up", "Flytt opp"),
            ),
            (
                assets::IconName::ArrowDown,
                Some(index + 1),
                self.tr("Move down", "Flytt ned"),
            ),
        ] {
            let Some(ix) = target.filter(|&ix| ix < rows.len()) else {
                line = line.child(div().size(ui.target));
                continue;
            };
            let to = rows[ix];
            let last = rows.len() - 1;
            line = line.child(
                ui.tool(key(action), icon, format!("{name} · {action}"))
                    .opacity(0.)
                    .group_hover("panel-item", |s| s.opacity(1.))
                    .focus(|s| s.opacity(1.))
                    .on_click(cx.listener(move |this, event, window, cx| {
                        // The arrow at the new edge will no longer be a tab stop.
                        if matches!(event, ClickEvent::Keyboard(_)) {
                            if ix == 0 {
                                window.focus_next(cx);
                            } else if ix == last {
                                window.focus_prev(cx);
                            }
                        }
                        this.change_panels(cx, |layout| layout.move_row(row, to));
                    })),
            );
        }
        line
    }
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
