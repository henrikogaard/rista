use super::*;
use crate::toolbar_layout::{Bar, ToolbarLayout};
use crate::workspace_design::Metrics;
use gpui_kit::assets::IconName;

impl SettingsView {
    pub(super) fn toolbars(&self, settings: &Settings, cx: &mut Context<Self>) -> Div {
        let layout = &settings.toolbar_layout;
        let language = settings.language;
        let ui = Metrics::get(cx);
        let label = language.text("Show developer tools", "Vis utviklerverktøy");
        let mut rows = v_flex().gap_1()
            .child(Self::row(cx, label, Switch::new("show-developer-tools")
                .accessibility_label(label)
                .checked(layout.show_developer_tools)
                .on_click(cx.listener(|this, checked, window, cx| {
                    this.update_setting(cx, |s| s.toolbar_layout.show_developer_tools = *checked, window);
                }))))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(language.text(
                "This window only. Hiding Agent, Terminal and Tools also disables their shortcuts. Running sessions stay open.",
                "Bare dette vinduet. Når du skjuler Agent, Terminal og Verktøy, slås også snarveiene av. Aktive økter fortsetter.",
            )))
            .child(Button::new("reset-toolbars").small().self_start()
                .label(language.text("Reset toolbars and status bar", "Tilbakestill verktøylinjer og statuslinje"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.update_setting(cx, |s| {
                        let show = s.toolbar_layout.show_developer_tools;
                        s.toolbar_layout = ToolbarLayout::default();
                        s.toolbar_layout.show_developer_tools = show;
                    }, window);
                })));
        for bar in Bar::ALL {
            rows = rows.child(
                ui.section(bar.label(language), cx)
                    .mt_3()
                    .font_semibold()
                    .text_color(cx.theme().foreground),
            );
            if bar == Bar::Status {
                rows = rows.child(div().text_xs().text_color(cx.theme().muted_foreground).child(language.text(
                    "Switches control the status bar. Choose Zen separately to show figures in Zen mode. Set writing goals in the command palette.",
                    "Bryterne styrer statuslinjen. Velg Zen separat for å vise tall i Zen-modus. Angi skrivemål i kommandopaletten.",
                )));
            }
            let pinned = layout.visible(bar);
            let count = pinned.clone().count();
            let hidden = bar
                .tools()
                .iter()
                .copied()
                .filter(|&t| layout.available(t) && !layout.pinned(t));
            for (index, tool) in pinned.chain(hidden).enumerate() {
                let name = tool.label(language);
                let visible = index < count;
                let mut controls = h_flex().items_center().gap_1();
                if visible {
                    for (delta, icon, verb, disabled) in [
                        (
                            -1,
                            IconName::ArrowUp,
                            language.text("Move up", "Flytt opp"),
                            index == 0,
                        ),
                        (
                            1,
                            IconName::ArrowDown,
                            language.text("Move down", "Flytt ned"),
                            index + 1 == count,
                        ),
                    ] {
                        if disabled {
                            controls = controls.child(div().size(ui.target));
                            continue;
                        }
                        controls = controls.child(
                            ui.tool(
                                format!("move-{tool:?}-{delta}"),
                                icon,
                                format!("{verb} · {name}"),
                            )
                            .opacity(0.)
                            .group_hover("toolbar-item", |s| s.opacity(1.))
                            .focus(|s| s.opacity(1.))
                            .on_click(cx.listener(
                                move |this, event, window, cx| {
                                    // At the edge this arrow disappears. Keep a tab stop in this row.
                                    if matches!(event, ClickEvent::Keyboard(_)) {
                                        if count == 2 || (delta == -1 && index == 1) {
                                            window.focus_next(cx);
                                        } else if delta == 1 && index + 2 == count {
                                            window.focus_prev(cx);
                                        }
                                    }
                                    this.update_setting(
                                        cx,
                                        |s| s.toolbar_layout.move_by(bar, tool, delta),
                                        window,
                                    );
                                },
                            )),
                        );
                    }
                }
                if tool.writing_figure() {
                    let zen = layout.zen_figures().contains(&tool);
                    let verb = if zen {
                        language.text("Hide in Zen", "Skjul i Zen")
                    } else {
                        language.text("Show in Zen", "Vis i Zen")
                    };
                    controls = controls.child(
                        Button::new(("zen-figure", tool as usize))
                            .small()
                            .when(zen, |b| b.primary())
                            .when(!zen, |b| b.ghost())
                            .label("Zen")
                            .accessibility_label(format!("{verb} · {name}"))
                            .tooltip(verb)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.update_setting(
                                    cx,
                                    |s| s.toolbar_layout.set_zen(tool, !zen),
                                    window,
                                );
                            })),
                    );
                }
                rows = rows.child(
                    Self::row(
                        cx,
                        name,
                        controls.child(
                            Switch::new(("pin-tool", tool as usize))
                                .small()
                                .color(cx.theme().muted_foreground)
                                .checked(visible)
                                .accessibility_label(format!("{} · {name}", bar.label(language)))
                                .on_click(cx.listener(move |this, checked, window, cx| {
                                    this.update_setting(
                                        cx,
                                        |s| s.toolbar_layout.set_pinned(tool, *checked),
                                        window,
                                    );
                                })),
                        ),
                    )
                    .min_h(ui.target)
                    .group("toolbar-item"),
                );
            }
        }
        rows
    }
}
