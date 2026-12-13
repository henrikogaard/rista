//! Workspace, document and status controls share actions between their pinned
//! buttons and compact menus. File state and warnings stay outside the pins.
use super::*;
use crate::toolbar_layout::{Bar, Tool, ToolbarLayout};
use gpui_kit::component::status_bar::StatusBar;

pub(super) fn shortcut_tip(label: &str, command: &str, cx: &App) -> String {
    crate::hotkeys::shortcut(cx, command).map_or_else(
        || label.to_owned(),
        |key| format!("{label} ({})", crate::settings_panel::key_label(&key)),
    )
}

impl Tool {
    fn tip(self, language: Language, cx: &App) -> String {
        let label = self.label(language);
        let id = match self {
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
            _ => return label.to_owned(),
        };
        shortcut_tip(label, id, cx)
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
        .unwrap_or(path)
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
            Tool::Palette => (IconName::Search, None),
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
            Tool::Layouts => self.show_workspace_picker(PaletteCmd::LoadWorkspace, window, cx),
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
        .when_some(active, |button, on| ui.choice(button, on, cx))
        .on_click(cx.listener(move |this, _, window, cx| this.activate_tool(tool, window, cx)))
    }

    fn more_tools(&self, bar: Bar, tools: Vec<Tool>, cx: &Context<Self>) -> impl IntoElement {
        let label = if bar == Bar::Status {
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
                ("more-tools", bar as usize),
                assets::IconName::Ellipsis,
                label,
            )
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    let workspace = cx.weak_entity();
                    let origin = window
                        .focused(cx)
                        .unwrap_or_else(|| this.focus_handle.clone());
                    let menu = PopupMenu::build(window, cx, |mut menu, _, cx| {
                        for &tool in &tools {
                            let (icon, active) = this.tool_state(tool);
                            let view = workspace.clone();
                            menu = menu.item(
                                PopupMenuItem::new(tool.tip(this.settings.language, cx))
                                    .icon(icon)
                                    .checked(active.unwrap_or_default())
                                    .on_click(move |_, window, _| {
                                        let view = view.clone();
                                        window.on_next_frame(move |window, cx| {
                                            let _ = view.update(cx, |ws, cx| {
                                                ws.activate_tool(tool, window, cx)
                                            });
                                        });
                                    }),
                            );
                        }
                        menu.action_context(origin)
                    });
                    this.present_workspace_menu(menu, event.position(), window, cx);
                }),
            )
    }

    pub(super) fn workspace_tools(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let mut tools: Vec<_> = self
            .settings
            .toolbar_layout
            .visible(Bar::Workspace)
            .collect();
        // Leave room for note titles and the active close button before scrolling.
        let overflow = tools.split_off(if width < px(840.) {
            tools.len().min(2)
        } else {
            tools.len()
        });
        h_flex()
            .items_center()
            .gap_0p5()
            .children(tools.into_iter().map(|tool| self.tool_button(tool, cx)))
            .when(!overflow.is_empty(), |row| {
                row.child(self.more_tools(Bar::Workspace, overflow, cx))
            })
    }

    pub(super) fn document_tools(
        &self,
        group: GroupId,
        mode: ViewMode,
        mentions: usize,
        cx: &Context<Self>,
    ) -> Option<Div> {
        use assets::IconName;
        let ui = Metrics::get(cx);
        let mut tools = self
            .settings
            .toolbar_layout
            .visible(Bar::Document)
            .peekable();
        tools.peek()?;
        let mut row = h_flex()
            .flex_wrap()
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
            let (id, icon, active) = match tool {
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
            };
            let mut label = tool.tip(self.settings.language, cx);
            if tool == Tool::Backlinks {
                label = format!("{label} ({mentions})");
            }
            row = row.child(
                ui.tool((id, group.value()), icon, label)
                    .when_some(active, |button, on| ui.choice(button, on, cx))
                    .when(new_group, |button| button.ml(ui.gap - px(2.)))
                    .when(tool == Tool::Backlinks && mentions > 0, |button| {
                        button.label(mentions.to_string())
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.focus_pane(group, cx);
                        match tool {
                            Tool::Backlinks => {
                                this.backlinks_open = true;
                                this.settings.panes.backlinks = true;
                                this.show_panel(Panel::Links, cx);
                            }
                            Tool::Properties => this.show_properties(window, cx),
                            Tool::Width => this.run_command(PaletteCmd::ToggleReadable, window, cx),
                            Tool::Live => this.set_view_mode(ViewMode::Live, window, cx),
                            Tool::Source => this.set_view_mode(ViewMode::Source, window, cx),
                            Tool::Split => this.set_view_mode(ViewMode::Split, window, cx),
                            Tool::Preview => this.set_view_mode(ViewMode::Preview, window, cx),
                            _ => unreachable!("not a document action"),
                        }
                    })),
            );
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
                .aria_label(format!("{} · {label}", tool.label(language)))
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
        let compact = width < px(740.) || self.status_note.is_some();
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
                    .label(if compact { count.to_string() } else { warning })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.outgoing_open = true;
                        this.settings.panes.outgoing = true;
                        this.show_panel(Panel::Links, cx);
                    })),
                );
            }
        }
        if self.reminders_due > 0 {
            row = row.child(
                Button::new("due-reminders")
                    .ghost()
                    .xsmall()
                    .label(format!(
                        "{} · {}",
                        self.tr("Reminders", "Påminnelser"),
                        self.reminders_due
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_agenda(crate::task_plan::Filter::Reminders, window, cx)
                    })),
            );
        }
        let mut overflow = vec![];
        for tool in self.settings.toolbar_layout.visible(Bar::Status) {
            match tool {
                Tool::Path => {
                    if let Some(doc) = doc {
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
                                .aria_label(path.clone())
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
                        row = row.child(div().child(value));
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
            row = row.child(self.more_tools(Bar::Status, overflow, cx));
        }
        if let Some(note) = &self.status_note {
            row = row.child(
                div()
                    .min_w_0()
                    .max_w_full()
                    .truncate()
                    .text_color(cx.theme().warning)
                    .child(note.clone()),
            );
        }
        StatusBar::new()
            .px(ui.inset)
            .min_h(ui.row)
            .py(px(2.))
            .flex_shrink_0()
            .child(row)
    }
}

#[cfg(test)]
mod tests {
    use super::{selection_label, status_path, word_count, Language, Path};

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
}
