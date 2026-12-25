//! Workspace, document and status controls share actions between their pinned
//! buttons and compact menus. File state and warnings stay outside the pins.
use super::*;
use crate::menus::MenuRowExt;
use crate::toolbar_layout::{Bar, Tool, ToolbarLayout};
use gpui_kit::component::{status_bar::StatusBar, Side};

pub(super) fn shortcut_tip(label: &str, command: &str, cx: &App) -> String {
    crate::hotkeys::shortcut(cx, command).map_or_else(
        || label.to_owned(),
        |key| format!("{label} ({})", crate::settings_panel::key_label(&key)),
    )
}

impl Tool {
    /// The command behind the tool, for its shortcut.
    fn command(self) -> Option<&'static str> {
        Some(match self {
            Self::Graph => "toggle_local_graph_panel",
            Self::Agent => "toggle_agent_panel",
            Self::Palette => "open_command_palette",
            Self::Layouts => "load_workspace",
            Self::Appearance => "toggle_theme",
            Self::Live => "view_live",
            Self::Source => "view_source",
            Self::Split => "view_split",
            Self::Preview => "view_preview",
            Self::Properties => "edit_properties",
            Self::Width => "toggle_readable_width",
            Self::Tools => "open_tools",
            Self::Terminal => "toggle_terminal",
            _ => return None,
        })
    }

    fn tip(self, language: Language, cx: &App) -> String {
        let label = self.label(language);
        match self.command() {
            Some(id) => shortcut_tip(label, id, cx),
            None => label.to_owned(),
        }
    }
}

fn word_count(words: usize, language: Language) -> String {
    let unit = language.text(if words == 1 { "word" } else { "words" }, "ord");
    format!("{words} {unit}")
}

fn character_count(chars: usize, language: Language) -> String {
    let unit = language.text(if chars == 1 { "char" } else { "chars" }, "tegn");
    format!("{chars} {unit}")
}

fn selection_label((words, chars): (usize, usize), compact: bool, language: Language) -> String {
    let prefix = if compact {
        language.text("Sel.", "Valgt")
    } else {
        language.text("Selected", "Markert")
    };
    format!(
        "{prefix} {} · {}",
        word_count(words, language),
        character_count(chars, language)
    )
}

fn status_path(path: &Path, root: Option<&Path>, language: Language) -> String {
    if path.as_os_str().is_empty() {
        return language.text("Not saved", "Ikke lagret").to_owned();
    }
    root.and_then(|root| path.strip_prefix(root).ok())
        .unwrap_or_else(|| crate::native_path::desktop(path))
        .to_string_lossy()
        .into_owned()
}

impl Workspace {
    pub(crate) fn apply_toolbar_layout(&mut self, layout: ToolbarLayout, cx: &mut Context<Self>) {
        self.settings.toolbar_layout = layout;
        self.persist_settings(cx);
        cx.notify();
    }

    fn tool_state(&self, tool: Tool) -> (assets::IconName, Option<bool>) {
        use assets::IconName;
        match tool {
            Tool::Graph => (IconName::Waypoints, Some(self.panel_active(Panel::Graph))),
            Tool::Agent => (
                IconName::MessageSquareQuote,
                Some(self.panel_active(Panel::Agent)),
            ),
            Tool::Inspector => (
                IconName::TableProperties,
                Some(self.settings.inspector_open),
            ),
            Tool::Palette => (IconName::Command, None),
            Tool::Layouts => (IconName::LayoutDashboard, None),
            Tool::Appearance => (
                if self.settings.appearance == Appearance::Dark {
                    IconName::Sun
                } else {
                    IconName::Moon
                },
                None,
            ),
            Tool::Follow => (IconName::Link, Some(self.settings.preview_follows_source)),
            Tool::Tools => (IconName::Blocks, None),
            Tool::Terminal => (IconName::Terminal, Some(self.terminal_visible)),
            _ => unreachable!("not a workspace action"),
        }
    }

    fn activate_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.toolbar_layout.available(tool) {
            return;
        }
        match tool {
            Tool::Graph => self.on_toggle_local_graph_panel(&ToggleLocalGraphPanel, window, cx),
            Tool::Agent => self.on_toggle_agent_panel(&ToggleAgentPanel, window, cx),
            Tool::Inspector | Tool::Follow => {
                let setting = if tool == Tool::Inspector {
                    &mut self.settings.inspector_open
                } else {
                    &mut self.settings.preview_follows_source
                };
                *setting = !*setting;
                self.persist_settings(cx);
                cx.notify();
            }
            Tool::Palette => self.open_palette(window, cx),
            Tool::Layouts => {
                self.open_settings_at(Some(crate::settings_panel::Target::LAYOUTS), window, cx)
            }
            Tool::Appearance => self.on_toggle_theme(&ToggleTheme, window, cx),
            Tool::Tools => self.on_open_tools(&OpenTools, window, cx),
            Tool::Terminal => self.on_toggle_terminal(&ToggleTerminal, window, cx),
            _ => unreachable!("not a workspace action"),
        }
    }

    fn tool_button(&self, tool: Tool, cx: &Context<Self>) -> Button {
        let ui = Metrics::get(cx);
        let (icon, active) = self.tool_state(tool);
        ui.tool(
            ("workspace-tool", tool as usize),
            icon,
            tool.tip(self.settings.language, cx),
        )
        .text_color(cx.theme().muted_foreground)
        .when_some(active, |button, on| ui.choice(button, on, cx))
        .on_click(cx.listener(move |this, _, window, cx| this.activate_tool(tool, window, cx)))
    }

    fn more_tools(
        &self,
        bar: Bar,
        tools: Vec<Tool>,
        pane: Option<(GroupId, ViewMode)>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let view = cx.entity();
        let label = if bar == Bar::Document {
            self.tr("More document actions", "Flere dokumenthandlinger")
        } else if bar == Bar::Status {
            self.tr(
                "More status bar actions",
                "Flere handlinger på statuslinjen",
            )
        } else {
            self.tr(
                "More workspace actions",
                "Flere handlinger for arbeidsområdet",
            )
        };
        Metrics::get(cx)
            .tool(
                pane.map_or(("more-tools", bar as u64), |(group, _)| {
                    ("more-document-tools", group.value())
                }),
                assets::IconName::Ellipsis,
                label,
            )
            .text_color(cx.theme().muted_foreground)
            .when(
                pane.is_some_and(|(group, _)| self.tools_rest(group)),
                |more| {
                    more.icon(resting_icon(
                        assets::IconName::Ellipsis,
                        cx.theme().muted_foreground,
                    ))
                },
            )
            .dropdown_menu_with_anchor(
                if bar == Bar::Status {
                    gpui_kit::Anchor::BottomRight
                } else {
                    gpui_kit::Anchor::TopRight
                },
                move |menu, _, cx| {
                    let workspace = view.read(cx);
                    let language = workspace.settings.language;
                    let menu = menu.accessibility_label(label);
                    let menu = tools
                        .iter()
                        .fold(menu.check_side(Side::Right), |menu, &tool| {
                            let (icon, active) = if let Some((_, mode)) = pane {
                                let (_, icon, active) = workspace.document_tool_state(tool, mode);
                                (icon, active)
                            } else {
                                workspace.tool_state(tool)
                            };
                            let row = menu_row(
                                &view,
                                icon,
                                tool.label(language),
                                move |this, window, cx| match pane {
                                    Some((group, _)) => {
                                        this.activate_document_tool(group, tool, window, cx)
                                    }
                                    None => this.activate_tool(tool, window, cx),
                                },
                            )
                            .checked(active.unwrap_or_default());
                            menu.item(match tool.command() {
                                Some(id) => row.shortcut(id),
                                None => row,
                            })
                        });
                    match pane {
                        Some((group, _)) => {
                            workspace.note_actions(menu, group, &view, !tools.is_empty(), cx)
                        }
                        None => menu,
                    }
                },
            )
    }

    /// Whether the pane's document is a note, and whether it keeps a history.
    /// A picture or a PDF is neither, and has no actions of its own.
    fn note_action_kinds(&self, group: GroupId, cx: &App) -> (bool, bool) {
        let Some(doc) = self
            .layout
            .selected(group)
            .and_then(|token| self.doc_tokens.iter().position(|item| *item == token))
            .and_then(|index| self.docs.get(index))
        else {
            return (false, false);
        };
        let doc = doc.entity.read(cx);
        (
            crate::folder::home::is_note(&doc.path),
            !doc.is_read_only() && !doc.is_untitled(),
        )
    }

    /// What can be done with the note as a whole. These were only in the
    /// command palette; the header's menu is where a reader looks first.
    fn note_actions(
        &self,
        menu: PopupMenu,
        group: GroupId,
        view: &Entity<Self>,
        separate: bool,
        cx: &App,
    ) -> PopupMenu {
        let (note, history) = self.note_action_kinds(group, cx);
        if !note && !history {
            return menu;
        }
        let language = self.settings.language;
        let row = |icon,
                   label: &'static str,
                   command: Option<&str>,
                   run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let row = menu_row(view, icon, label, move |this, window, cx| {
                if this.layout.selected(group).is_none() {
                    return;
                }
                this.focus_pane(group, cx);
                run(this, window, cx);
            });
            match command {
                Some(id) => row.shortcut(id),
                None => row,
            }
        };
        let mut menu = if separate { menu.separator() } else { menu };
        if note {
            menu = menu.item(row(
                assets::IconName::Share,
                language.text("Export…", "Eksporter…"),
                None,
                Self::export_from_menu,
            ));
        }
        if history {
            menu = menu.item(row(
                assets::IconName::FileClock,
                language.text("Page history", "Sidehistorikk"),
                Some("open_page_history"),
                Self::show_history,
            ));
        }
        if note {
            menu = menu
                .item(row(
                    assets::IconName::LayoutTemplate,
                    language.text("Insert template…", "Sett inn mal…"),
                    Some("insert_template"),
                    Self::show_templates,
                ))
                .item(row(
                    assets::IconName::Scissors,
                    language.text("Merge into another note…", "Slå sammen med et annet notat…"),
                    Some("merge_note"),
                    Self::show_merge_dialog,
                ));
        }
        menu
    }

    pub(super) fn workspace_tools(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let mut tools: Vec<_> = self
            .settings
            .toolbar_layout
            .visible(Bar::Workspace)
            .collect();
        let unpinned = self.settings.toolbar_layout.unpinned(Bar::Workspace);
        // Tools without a pin already put the menu in the bar, so it takes a slot.
        let slots = tools.len() + usize::from(!unpinned.is_empty());
        let keep = workspace_tool_count(width, slots).min(tools.len());
        let mut overflow = tools.split_off(keep);
        overflow.extend(unpinned);
        let ui = Metrics::get(cx);
        let mut previous = None;
        h_flex()
            .items_center()
            .gap_0p5()
            .children(tools.into_iter().map(|tool| {
                let panel = matches!(tool, Tool::Graph | Tool::Agent | Tool::Inspector);
                let boundary = previous.replace(panel).is_some_and(|last| last != panel);
                self.tool_button(tool, cx)
                    .when(boundary, |button| button.ml(ui.gap - px(2.)))
            }))
            .when(!overflow.is_empty(), |row| {
                row.child(self.more_tools(Bar::Workspace, overflow, None, cx))
            })
    }

    fn document_tool_state(
        &self,
        tool: Tool,
        mode: ViewMode,
    ) -> (&'static str, assets::IconName, Option<bool>) {
        use assets::IconName;
        match tool {
            Tool::Live => (
                "doc-mode-live",
                IconName::SquarePen,
                Some(mode == ViewMode::Live),
            ),
            Tool::Source => (
                "doc-mode-source",
                IconName::Code,
                Some(mode == ViewMode::Source),
            ),
            Tool::Split => (
                "doc-mode-split",
                IconName::SquareSplitHorizontal,
                Some(mode == ViewMode::Split),
            ),
            Tool::Preview => (
                "doc-mode-preview",
                IconName::Eye,
                Some(mode == ViewMode::Preview),
            ),
            Tool::Backlinks => ("doc-backlinks", IconName::Link2, None),
            Tool::Width => (
                "doc-width",
                if self.settings.readable_width {
                    IconName::Maximize2
                } else {
                    IconName::Minimize2
                },
                Some(self.settings.readable_width),
            ),
            Tool::Properties => ("doc-properties", IconName::SlidersHorizontal, None),
            _ => unreachable!("not a document action"),
        }
    }
    fn activate_document_tool(
        &mut self,
        group: GroupId,
        tool: Tool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.layout.selected(group).is_none() {
            return;
        }
        self.focus_pane(group, cx);
        match tool {
            Tool::Backlinks => {
                self.show_panel(Panel::Links, cx);
            }
            Tool::Properties => self.show_properties(window, cx),
            Tool::Width => self.run_command(PaletteCmd::ToggleReadable, window, cx),
            Tool::Live => self.set_view_mode(ViewMode::Live, window, cx),
            Tool::Source => self.set_view_mode(ViewMode::Source, window, cx),
            Tool::Split => self.set_view_mode(ViewMode::Split, window, cx),
            Tool::Preview => self.set_view_mode(ViewMode::Preview, window, cx),
            _ => unreachable!("not a document action"),
        }
    }

    /// With notes side by side, every pane has the same tools. Those of
    /// the pane in use lead, and the others wait for the pointer.
    fn tools_rest(&self, group: GroupId) -> bool {
        group != self.layout.focused() && self.tools_under_pointer != Some(group)
    }

    pub(super) fn document_tools(
        &self,
        group: GroupId,
        mode: ViewMode,
        mentions: usize,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let ui = Metrics::get(cx);
        let mut tools = self
            .settings
            .toolbar_layout
            .visible(Bar::Document)
            .collect::<Vec<_>>();
        if tools.is_empty() {
            return None;
        }
        let unpinned = self.settings.toolbar_layout.unpinned(Bar::Document);
        // The "…" menu also holds the note's own actions, so a note always has it.
        let (note, history) = self.note_action_kinds(group, cx);
        let menu = note || history || !unpinned.is_empty();
        let mut overflow = self
            .document_headers
            .get(&group)
            .map(|header| {
                let keep = visible_tools(tools.as_slice(), ui, header.size.width, mentions, menu);
                tools.split_off(keep)
            })
            .unwrap_or_default();
        overflow.extend(unpinned);
        let resting = self.tools_rest(group);
        let mut row = h_flex()
            .id(("document-tools", group.value()))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over {
                    this.tools_under_pointer = Some(group);
                } else if this.tools_under_pointer == Some(group) {
                    this.tools_under_pointer = None;
                }
                cx.notify();
            }))
            .flex_shrink_0()
            .max_w_full()
            .gap_x(px(2.))
            .gap_y(px(6.))
            .items_center();
        let mut previous_mode = None;
        for tool in tools {
            // Keep custom order and group adjacent view modes together.
            let is_mode = matches!(
                tool,
                Tool::Live | Tool::Source | Tool::Split | Tool::Preview
            );
            let new_group = previous_mode
                .replace(is_mode)
                .is_some_and(|prev| prev != is_mode);
            let (id, icon, active) = self.document_tool_state(tool, mode);
            let mut label = tool.tip(self.settings.language, cx);
            if tool == Tool::Backlinks {
                label = format!("{label} ({mentions})");
            }
            row = row.child(
                ui.tool((id, group.value()), icon, label)
                    .text_color(cx.theme().muted_foreground)
                    .when_some(active, |button, on| ui.choice(button, on, cx))
                    .when(resting, |button| {
                        let ink = if active == Some(true) {
                            cx.theme().foreground
                        } else {
                            cx.theme().muted_foreground
                        };
                        button.icon(resting_icon(icon, ink))
                    })
                    .when(new_group, |button| button.ml(ui.gap - px(2.)))
                    .when(tool == Tool::Backlinks && mentions > 0, |button| {
                        button.child(ui.figure(mentions.to_string()))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.activate_document_tool(group, tool, window, cx);
                    })),
            );
        }
        if note || history || !overflow.is_empty() {
            row = row.child(self.more_tools(Bar::Document, overflow, Some((group, mode)), cx));
        }
        Some(row)
    }

    fn writing_figure(&self, tool: Tool, compact: bool, cx: &App) -> Option<AnyElement> {
        let doc = self.writing_document(cx)?.read(cx);
        let language = self.settings.language;
        let (words, chars) = doc.stats;
        let label = match tool {
            Tool::Words => word_count(words, language),
            Tool::Characters => character_count(chars, language),
            Tool::ReadingTime => format!("{} min", words.div_ceil(200)),
            Tool::Selection => selection_label(self.writing_selection(cx)?, compact, language),
            Tool::DocumentGoal => {
                let target = self.settings.writing_goals.get(&doc.path)?;
                format!("{} {words}/{target}", language.text("Note", "Notat"))
            }
            Tool::SessionGoal => {
                let goal = doc.session_goal?;
                format!(
                    "{} {}/{}",
                    language.text("Session", "Økt"),
                    goal.progress(words),
                    goal.target
                )
            }
            _ => return None,
        };
        Some(
            div()
                .id(("status-count", tool as usize))
                .role(Role::Label)
                .aria_value(format!("{} · {label}", tool.label(language)))
                .flex_shrink_0()
                .child(label)
                .into_any_element(),
        )
    }

    pub(super) fn render_zen_figures(&self, width: Pixels, cx: &App) -> Option<Div> {
        let figures = self.settings.toolbar_layout.zen_figures();
        let mut labels = figures
            .iter()
            .filter_map(|&t| self.writing_figure(t, width < px(740.), cx))
            .peekable();
        labels.peek()?;
        let ui = Metrics::get(cx);
        Some(
            h_flex()
                .w_full()
                .flex_shrink_0()
                .flex_wrap()
                .justify_center()
                .gap_x(ui.inset)
                .py(px(4.))
                .text_size(ui.caption)
                .text_color(cx.theme().muted_foreground)
                .children(labels),
        )
    }

    pub(super) fn render_status_bar(
        &self,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ui = Metrics::get(cx);
        let doc = self
            .active_doc()
            .filter(|_| self.folder.is_none())
            .map(|doc| doc.read(cx));
        let text = doc.filter(|doc| !doc.is_read_only() && doc.canvas_view.is_none());
        let compact = width < px(740.);
        let mut row = h_flex()
            .w_full()
            .items_center()
            .flex_wrap()
            .gap_x(if compact { px(6.) } else { ui.inset })
            .text_size(ui.caption)
            .text_color(cx.theme().muted_foreground);
        if let Some(doc) = doc {
            if let Some(status) = doc.vim_status(self.settings.language) {
                row = row.child(div().max_w(px(180.)).truncate().child(status));
            }
            let state = match (doc.conflict, doc.dirty) {
                (true, _) if doc.file_state != Some(crate::external_file::State::Conflict) => doc
                    .file_state
                    .map(|s| s.label(self.settings.language))
                    .unwrap_or_default(),
                (true, true) => self.tr("Conflict · Unsaved", "Konflikt · Ulagret"),
                (true, false) => self.tr("Changed on disk", "Endret på disken"),
                (false, true) => self.tr("Unsaved", "Ulagret"),
                (false, false) if text.is_some() && !doc.path.as_os_str().is_empty() => {
                    self.tr("Saved", "Lagret")
                }
                _ => "",
            };
            if !state.is_empty() {
                row = row.child(
                    div()
                        .id("document-state")
                        .role(Role::Status)
                        .aria_label(state)
                        .flex_shrink_0()
                        .when(doc.conflict, |d| d.text_color(cx.theme().danger))
                        .child(state),
                );
            }
            let count = doc.outgoing_unresolved.len();
            if count > 0 {
                let warning = format!(
                    "{count} {}",
                    if count == 1 {
                        self.tr("missing link", "manglende lenke")
                    } else {
                        self.tr("missing links", "manglende lenker")
                    }
                );
                row = row.child(
                    ui.tool(
                        "link-diagnostics",
                        assets::IconName::TriangleAlert,
                        warning.clone(),
                    )
                    .child(ui.figure(if compact { count.to_string() } else { warning }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.outgoing_open = true;
                        this.settings.panes.outgoing = true;
                        this.show_panel(Panel::Links, cx);
                    })),
                );
            }
        }
        if self.reminders_due > 0 {
            let due = format!(
                "{} · {}",
                self.tr("Reminders", "Påminnelser"),
                self.reminders_due
            );
            row = row.child(
                Button::new("due-reminders")
                    .ghost()
                    .small()
                    .accessibility_label(due.clone())
                    .child(ui.figure(due))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_agenda(Some(crate::task_plan::Filter::Reminders), window, cx)
                    })),
            );
        }
        let mut overflow = vec![];
        // The path fills the middle of the bar. Without it, keep the figures right.
        if !self.settings.toolbar_layout.pinned(Tool::Path) || doc.is_none() {
            row = row.child(div().flex_1());
        }
        for tool in self.settings.toolbar_layout.visible(Bar::Status) {
            match tool {
                Tool::Path => {
                    // A dirty untitled draft already has an Unsaved status.
                    if let Some(doc) = doc {
                        if doc.path.as_os_str().is_empty() && (doc.dirty || doc.conflict) {
                            row = row.child(div().flex_1());
                            continue;
                        }
                        let path = status_path(
                            &doc.path,
                            self.vault.read(cx).root.as_deref(),
                            self.settings.language,
                        );
                        row = row.child(
                            div()
                                .id("status-path")
                                .flex_1()
                                .min_w(px(48.))
                                .truncate()
                                .role(Role::Label)
                                .aria_value(path.clone())
                                .child(path),
                        );
                    }
                }
                t if t.writing_figure() => {
                    row = row.children(self.writing_figure(t, compact, cx));
                }
                Tool::Cursor => {
                    if let Some(doc) = text.filter(|_| {
                        !compact
                            && matches!(self.settings.view_mode, ViewMode::Source | ViewMode::Split)
                    }) {
                        let editor = doc.editor.read(cx);
                        let pos = editor.cursor_position();
                        let value = format!(
                            "{} {}, {} {}",
                            self.tr("Ln", "Linje"),
                            pos.line + 1,
                            self.tr("Col", "Kol."),
                            pos.character + 1
                        );
                        row = row.child(
                            div()
                                .id("status-cursor")
                                .role(Role::Label)
                                .aria_value(value.clone())
                                .child(value),
                        );
                    }
                }
                Tool::Follow if text.is_none() || self.settings.view_mode != ViewMode::Split => {}
                Tool::Tools | Tool::Terminal | Tool::Follow => {
                    if compact {
                        overflow.push(tool);
                    } else {
                        row = row.child(self.tool_button(tool, cx));
                    }
                }
                _ => unreachable!("not a status item"),
            }
        }
        if !overflow.is_empty() {
            row = row.child(self.more_tools(Bar::Status, overflow, None, cx));
        }
        StatusBar::new()
            .px(ui.inset)
            .min_h(ui.row)
            .py(px(2.))
            .flex_shrink_0()
            .child(row)
    }
}

// Reserve space for tabs first. A menu replacing a single icon saves no space.
fn workspace_tool_count(width: Pixels, pinned: usize) -> usize {
    let limit = if width < px(840.) {
        2
    } else if width < px(1040.) {
        3
    } else {
        return pinned;
    };
    if pinned > limit + 1 {
        limit
    } else {
        pinned
    }
}

/// How far the icons of a pane that is not in use step back. Only the icon
/// does: a count beside it and the focus ring keep their full strength. The
/// built-in palettes all keep an icon at three to one or better against the
/// pane, and the chosen view's against its fill.
const RESTING_TOOLS: f32 = 0.8;

fn resting_icon(icon: assets::IconName, ink: Hsla) -> Icon {
    Icon::new(icon).text_color(ink.opacity(RESTING_TOOLS))
}

/// Reserve one full hit target for overflow. Keep the user's pin order
/// even when the visible actions include several separated mode groups.
/// `menu` means the "…" button is there anyway, for tools without a pin.
fn visible_tools(tools: &[Tool], ui: Metrics, width: Pixels, mentions: usize, menu: bool) -> usize {
    let row = width - ui.inset * 2.;
    // Reserve a folder button and a readable title before placing secondary
    // actions. In the narrowest groups the header wraps the tools as one row.
    let beside_path = row - (px(132.) + ui.label * 6.) - ui.gap;
    let available = if beside_path >= ui.target + px(2.) {
        beside_path
    } else {
        row
    };
    let mut used = px(0.);
    let mut keep = 0;
    let mut previous = None;
    for (i, tool) in tools.iter().enumerate() {
        let mode = matches!(
            tool,
            Tool::Live | Tool::Source | Tool::Split | Tool::Preview
        );
        if previous.replace(mode).is_some_and(|last| last != mode) {
            used += ui.gap - px(2.);
        }
        if i > 0 {
            used += px(2.);
        }
        used += ui.target;
        if *tool == Tool::Backlinks && mentions > 0 {
            used += px(12.) + ui.label * mentions.to_string().len() as f32;
        }
        if used + ui.target + px(2.) <= available {
            keep = i + 1;
        }
    }
    if !menu && used <= available {
        tools.len()
    } else {
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::{selection_label, status_path, word_count, Language, Path};

    #[test]
    fn spacious_document_keeps_room_for_the_crumb_title() {
        use super::{px, visible_tools, Bar};
        let ui = crate::workspace_design::Density::Spacious.metrics(16.);
        assert_eq!(
            visible_tools(Bar::Document.tools(), ui, px(444.), 4, false),
            4
        );
    }

    #[test]
    fn document_overflow_preserves_order_and_reserves_the_menu() {
        use super::{px, visible_tools, Bar, Tool};
        let ui = crate::workspace_design::Density::Spacious.metrics(13.);
        let tools = Bar::Document.tools();
        assert_eq!(visible_tools(tools, ui, px(282.), 4, false), 5);
        assert_eq!(visible_tools(tools, ui, px(192.), 4, false), 3);
        assert_eq!(visible_tools(tools, ui, px(440.), 4, false), 4);
        assert_eq!(visible_tools(tools, ui, px(720.), 4, false), 7);
        assert_eq!(visible_tools(&tools[..5], ui, px(192.), 4, true), 3);
        assert_eq!(visible_tools(&tools[..5], ui, px(720.), 4, true), 5);
        assert_eq!(
            visible_tools(
                &[Tool::Backlinks, Tool::Properties],
                ui,
                px(132.),
                100,
                false
            ),
            0
        );
    }

    #[test]
    fn selections_keep_both_figures_at_minimum_width() {
        assert_eq!(
            selection_label((1, 1), true, Language::English),
            "Sel. 1 word · 1 char"
        );
        assert_eq!(
            selection_label((3, 11), true, Language::Norwegian),
            "Valgt 3 ord · 11 tegn"
        );
        assert_eq!(
            selection_label((3, 11), false, Language::English),
            "Selected 3 words · 11 chars"
        );
    }

    #[test]
    fn status_words_and_unnamed_note_are_localized() {
        for (language, zero, one, two, untitled) in [
            (
                Language::English,
                "0 words",
                "1 word",
                "2 words",
                "Not saved",
            ),
            (
                Language::Norwegian,
                "0 ord",
                "1 ord",
                "2 ord",
                "Ikke lagret",
            ),
        ] {
            assert_eq!(word_count(0, language), zero);
            assert_eq!(word_count(1, language), one);
            assert_eq!(word_count(2, language), two);
            assert_eq!(status_path(Path::new(""), None, language), untitled);
            assert_eq!(
                status_path(
                    Path::new("/vault/note.md"),
                    Some(Path::new("/vault")),
                    language
                ),
                "note.md"
            );
        }
    }

    #[test]
    fn workspace_overflow_frees_space_without_hiding_a_single_pin() {
        use super::{px, workspace_tool_count};
        assert_eq!(workspace_tool_count(px(780.), 6), 2);
        assert_eq!(workspace_tool_count(px(780.), 3), 3);
        assert_eq!(workspace_tool_count(px(900.), 6), 3);
        assert_eq!(workspace_tool_count(px(900.), 4), 4);
        assert_eq!(workspace_tool_count(px(1280.), 6), 6);
        assert_eq!(workspace_tool_count(px(780.), 0), 0);
    }
}
