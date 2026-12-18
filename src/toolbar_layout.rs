//! A tool belongs to one bar. Hiding developer features temporarily filters
//! every surface without losing pins, their order or the user's keymap.
use crate::settings::Language;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    Graph,
    Agent,
    Inspector,
    Palette,
    Layouts,
    Appearance,
    Live,
    Source,
    Split,
    Preview,
    Backlinks,
    Width,
    Properties,
    Path,
    Words,
    Characters,
    ReadingTime,
    Selection,
    DocumentGoal,
    SessionGoal,
    Cursor,
    Follow,
    Tools,
    Terminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    Workspace,
    Document,
    Status,
}

impl Bar {
    pub const ALL: [Self; 3] = [Self::Workspace, Self::Document, Self::Status];

    pub fn tools(self) -> &'static [Tool] {
        use Tool::*;
        match self {
            Self::Workspace => &[Graph, Agent, Inspector, Palette, Layouts, Appearance],
            Self::Document => &[Live, Source, Split, Preview, Backlinks, Width, Properties],
            Self::Status => &[
                Path,
                Words,
                ReadingTime,
                Characters,
                DocumentGoal,
                SessionGoal,
                Selection,
                Cursor,
                Follow,
                Tools,
                Terminal,
            ],
        }
    }

    /// The original pins leave the rarely used tools to each bar's "…" menu.
    fn default_pins(self) -> &'static [Tool] {
        use Tool::*;
        match self {
            Self::Workspace => &[Agent, Inspector],
            Self::Document => &[Live, Source, Split, Preview, Backlinks],
            Self::Status => &[
                Words,
                ReadingTime,
                DocumentGoal,
                SessionGoal,
                Selection,
                Cursor,
                Follow,
            ],
        }
    }

    pub fn label(self, language: Language) -> &'static str {
        match self {
            Self::Workspace => {
                language.text("Workspace toolbar", "Verktøylinje for arbeidsområdet")
            }
            Self::Document => language.text("Document toolbar", "Verktøylinje for dokumentet"),
            Self::Status => language.text("Status bar", "Statuslinje"),
        }
    }
}

impl Tool {
    pub fn writing_figure(self) -> bool {
        use Tool::*;
        matches!(
            self,
            Words | Characters | ReadingTime | Selection | DocumentGoal | SessionGoal
        )
    }

    pub fn label(self, language: Language) -> &'static str {
        use Tool::*;
        match self {
            Graph => language.text("Local graph", "Lokal graf"),
            Agent => "Agent",
            Inspector => language.text("Inspector", "Inspektør"),
            Palette => language.text("Command palette", "Kommandopalett"),
            Layouts => language.text("Workspace layouts", "Arbeidsområdeoppsett"),
            Appearance => language.text("Toggle appearance", "Bytt utseende"),
            Live => language.text("Live preview", "Direkteforhåndsvisning"),
            Source => language.text("Source mode", "Kildemodus"),
            Split => language.text("Split mode", "Delt visning"),
            Preview => language.text("Preview mode", "Forhåndsvisning"),
            Backlinks => language.text("Backlinks", "Tilbakelenker"),
            Width => language.text("Readable width", "Lesebredde"),
            Properties => language.text("Edit properties", "Rediger egenskaper"),
            Path => language.text("File path", "Filsti"),
            Words => language.text("Word count", "Antall ord"),
            Characters => language.text("Character count", "Antall tegn"),
            ReadingTime => language.text("Reading time", "Lesetid"),
            Selection => language.text("Selection statistics", "Markert tekst"),
            DocumentGoal => language.text("Document goal", "Dokumentmål"),
            SessionGoal => language.text("Session goal", "Øktmål"),
            Cursor => language.text("Cursor position", "Markørposisjon"),
            Follow => language.text(
                "Preview follows source scrolling",
                "Forhåndsvisning følger rulling i kilden",
            ),
            Tools => language.text("Tools", "Verktøy"),
            Terminal => "Terminal",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "serde_json::Value")]
pub struct ToolbarLayout {
    pub show_developer_tools: bool,
    pinned: Vec<Tool>,
    zen_figures: Vec<Tool>,
}

// Preserve unrelated preferences and developer visibility when loading
// a newer layout or a damaged list of pins.
impl From<serde_json::Value> for ToolbarLayout {
    fn from(value: serde_json::Value) -> Self {
        let mut layout = Self::default();
        if let Some(show) = value["show_developer_tools"].as_bool() {
            layout.show_developer_tools = show;
        }
        if let Some(pins) = value["pinned"].as_array() {
            layout.pinned.clear();
            for pin in pins {
                if let Ok(tool) = Tool::deserialize(pin) {
                    layout.set_pinned(tool, true);
                }
            }
            // Version 0.5 pinned every tool. Nobody chose that list, so it
            // moves to the shorter one. Any other selection or order stays.
            let untouched = Bar::ALL.into_iter().flat_map(Bar::tools).copied();
            if layout
                .pinned
                .iter()
                .copied()
                .eq(untouched.filter(|&t| t != Tool::Characters))
            {
                layout.pinned = Self::writing().pinned;
            }
            // Older windows bundled the selection with the cursor. Preserve
            // hidden bars and offer progress alongside existing writing totals.
            if value.get("zen_figures").is_none() {
                layout.set_pinned(Tool::Selection, layout.pinned(Tool::Cursor));
                if layout.pinned(Tool::Words) && layout.pinned(Tool::ReadingTime) {
                    layout.set_pinned(Tool::DocumentGoal, true);
                    layout.set_pinned(Tool::SessionGoal, true);
                }
            }
        }
        if let Some(figures) = value["zen_figures"].as_array() {
            for figure in figures {
                if let Ok(tool) = Tool::deserialize(figure) {
                    layout.set_zen(tool, true);
                }
            }
        }
        layout
    }
}

impl Default for ToolbarLayout {
    fn default() -> Self {
        Self {
            show_developer_tools: true,
            ..Self::writing()
        }
    }
}

impl ToolbarLayout {
    pub fn writing() -> Self {
        Self {
            show_developer_tools: false,
            pinned: Bar::ALL
                .into_iter()
                .flat_map(Bar::default_pins)
                .copied()
                .collect(),
            zen_figures: Vec::new(),
        }
    }

    pub fn available(&self, tool: Tool) -> bool {
        self.show_developer_tools || !matches!(tool, Tool::Agent | Tool::Terminal | Tool::Tools)
    }

    pub fn allows_command(&self, id: &str) -> bool {
        self.show_developer_tools
            || !matches!(id, "toggle_agent_panel" | "toggle_terminal" | "open_tools")
    }

    pub fn visible(&self, bar: Bar) -> impl DoubleEndedIterator<Item = Tool> + Clone + '_ {
        self.pinned
            .iter()
            .copied()
            .filter(move |&tool| bar.tools().contains(&tool) && self.available(tool))
    }

    /// Tools for the bar's "…" menu. A bar without pins has no menu either.
    pub fn unpinned(&self, bar: Bar) -> Vec<Tool> {
        if self.visible(bar).next().is_none() {
            return Vec::new();
        }
        bar.tools()
            .iter()
            .copied()
            .filter(|&tool| !self.pinned(tool) && self.available(tool))
            .collect()
    }

    pub fn pinned(&self, tool: Tool) -> bool {
        self.pinned.contains(&tool)
    }

    pub fn zen_figures(&self) -> &[Tool] {
        &self.zen_figures
    }

    pub fn set_zen(&mut self, tool: Tool, visible: bool) {
        if visible && tool.writing_figure() && !self.zen_figures.contains(&tool) {
            self.zen_figures.push(tool);
        } else if !visible {
            self.zen_figures.retain(|&item| item != tool);
        }
    }

    pub fn set_pinned(&mut self, tool: Tool, pinned: bool) {
        if pinned && !self.pinned(tool) {
            self.pinned.push(tool);
        } else if !pinned {
            self.pinned.retain(|&item| item != tool);
        }
    }

    pub fn move_by(&mut self, bar: Bar, tool: Tool, delta: isize) {
        let slots: Vec<_> = self
            .pinned
            .iter()
            .enumerate()
            .filter_map(|(i, &item)| {
                (bar.tools().contains(&item) && self.available(item)).then_some(i)
            })
            .collect();
        let Some(index) = slots.iter().position(|&i| self.pinned[i] == tool) else {
            return;
        };
        if let Some(&next) = index.checked_add_signed(delta).and_then(|i| slots.get(i)) {
            self.pinned.swap(slots[index], next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Tool::*;

    #[test]
    fn zen_and_status_can_be_hidden_or_chosen_independently() {
        let mut layout: ToolbarLayout = serde_json::from_str(r#"{"pinned":[]}"#).unwrap();
        assert_eq!(layout.visible(Bar::Status).count(), 0);
        assert!(layout.zen_figures().is_empty());
        layout.set_pinned(Selection, true);
        layout.set_zen(Characters, true);
        layout.set_zen(SessionGoal, true);
        layout.set_zen(SessionGoal, true);
        layout.set_zen(Terminal, true);
        let mut restored: ToolbarLayout =
            serde_json::from_value(serde_json::to_value(&layout).unwrap()).unwrap();
        assert_eq!(restored.zen_figures(), &[Characters, SessionGoal]);
        assert_eq!(
            restored.visible(Bar::Status).collect::<Vec<_>>(),
            [Selection]
        );
        restored.set_zen(Characters, false);
        restored.set_zen(SessionGoal, false);
        assert!(restored.zen_figures().is_empty());
    }

    #[test]
    fn legacy_selection_migrates_once_and_respects_hiding() {
        let mut layout: ToolbarLayout =
            serde_json::from_str(r#"{"pinned":["cursor","words","reading_time"]}"#).unwrap();
        assert!(
            layout.pinned(Selection) && layout.pinned(DocumentGoal) && layout.pinned(SessionGoal)
        );
        layout.set_pinned(Selection, false);
        layout.set_pinned(SessionGoal, false);
        assert_eq!(
            serde_json::from_value::<ToolbarLayout>(serde_json::to_value(&layout).unwrap())
                .unwrap(),
            layout
        );
    }

    #[test]
    fn invalid_pins_keep_the_visibility_choice_and_profile() {
        let settings: crate::settings::Settings = serde_json::from_str(
            r#"{"daily_format":"DD.MM","toolbar_layout":{"show_developer_tools":false,"pinned":1}}"#
        ).unwrap();
        assert_eq!(settings.daily_format, "DD.MM");
        assert_eq!(settings.toolbar_layout, ToolbarLayout::writing());
    }

    #[test]
    fn every_default_pin_has_one_home() {
        let layout = ToolbarLayout::default();
        for &tool in &layout.pinned {
            assert_eq!(
                Bar::ALL
                    .into_iter()
                    .filter(|bar| bar.tools().contains(&tool))
                    .count(),
                1
            );
        }
        assert_eq!(
            layout.visible(Bar::Status).take(2).collect::<Vec<_>>(),
            [Words, ReadingTime]
        );
        assert_eq!(
            layout.unpinned(Bar::Workspace),
            [Graph, Palette, Layouts, Appearance]
        );
        assert_eq!(layout.unpinned(Bar::Document), [Width, Properties]);
        assert_eq!(serde_json::from_str::<ToolbarLayout>("{}").unwrap(), layout);
    }

    #[test]
    fn only_the_untouched_old_pins_move_to_the_shorter_list() {
        let everything: Vec<_> = Bar::ALL
            .into_iter()
            .flat_map(Bar::tools)
            .copied()
            .filter(|&t| t != Characters)
            .collect();
        let load = |pinned: &[Tool]| -> ToolbarLayout {
            serde_json::from_value(serde_json::json!({"pinned": pinned, "zen_figures": []}))
                .unwrap()
        };
        assert_eq!(load(&everything), ToolbarLayout::default());
        let mut chosen = everything.clone();
        chosen.swap(0, 1);
        assert_eq!(load(&chosen).pinned, chosen);
        chosen.retain(|&t| t != Palette);
        assert_eq!(load(&chosen).pinned, chosen);
        // Hiding a whole bar hides its menu too.
        assert!(load(&[Words]).unpinned(Bar::Document).is_empty());
    }

    #[test]
    fn moving_visible_items_keeps_hidden_tools_in_place_when_restored() {
        let mut layout = ToolbarLayout::writing();
        assert!(!layout.allows_command("toggle_terminal"));
        assert!(layout.allows_command("view_source"));
        assert!(!layout
            .visible(Bar::Status)
            .any(|t| matches!(t, Terminal | Tools)));
        layout.set_pinned(Graph, true);
        layout.move_by(Bar::Workspace, Graph, -1);
        layout.set_pinned(Live, false);
        layout.set_pinned(Live, true);
        assert_eq!(layout.visible(Bar::Document).next_back(), Some(Live));
        layout.show_developer_tools = true;
        assert_eq!(
            layout.visible(Bar::Workspace).collect::<Vec<_>>(),
            [Agent, Graph, Inspector]
        );
        assert_eq!(
            serde_json::from_value::<ToolbarLayout>(serde_json::to_value(&layout).unwrap())
                .unwrap(),
            layout
        );
    }

    #[test]
    fn unfamiliar_and_repeated_pins_do_not_break_an_intentionally_empty_bar() {
        let layout: ToolbarLayout =
            serde_json::from_str(r#"{"pinned":["width","future","width"]}"#).unwrap();
        assert_eq!(layout.visible(Bar::Document).collect::<Vec<_>>(), [Width]);
        assert_eq!(layout.visible(Bar::Workspace).count(), 0);
    }
}
