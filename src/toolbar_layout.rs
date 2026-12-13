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
    ReadingTime,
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
            Self::Status => &[Path, Words, ReadingTime, Cursor, Follow, Tools, Terminal],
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
            Split => language.text("Split mode", "Delt modus"),
            Preview => language.text("Preview mode", "Forhåndsvisning"),
            Backlinks => language.text("Backlinks", "Tilbakelenker"),
            Width => language.text("Readable width", "Lesebredde"),
            Properties => language.text("Edit properties", "Rediger egenskaper"),
            Path => language.text("File path", "Filsti"),
            Words => language.text("Word count", "Antall ord"),
            ReadingTime => language.text("Reading time", "Lesetid"),
            Cursor => language.text("Cursor and selection", "Markør og markering"),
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
            pinned: Bar::ALL.into_iter().flat_map(Bar::tools).copied().collect(),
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

    pub fn pinned(&self, tool: Tool) -> bool {
        self.pinned.contains(&tool)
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
            layout.visible(Bar::Status).take(3).collect::<Vec<_>>(),
            [Path, Words, ReadingTime]
        );
        assert_eq!(serde_json::from_str::<ToolbarLayout>("{}").unwrap(), layout);
    }

    #[test]
    fn moving_visible_items_keeps_hidden_tools_in_place_when_restored() {
        let mut layout = ToolbarLayout::writing();
        assert!(!layout.allows_command("toggle_terminal"));
        assert!(layout.allows_command("view_source"));
        assert!(!layout
            .visible(Bar::Status)
            .any(|t| matches!(t, Terminal | Tools)));
        layout.move_by(Bar::Workspace, Inspector, -1);
        layout.move_by(Bar::Workspace, Inspector, -1);
        layout.set_pinned(Live, false);
        layout.set_pinned(Live, true);
        assert_eq!(layout.visible(Bar::Document).next_back(), Some(Live));
        layout.show_developer_tools = true;
        assert_eq!(
            layout.visible(Bar::Workspace).take(3).collect::<Vec<_>>(),
            [Inspector, Agent, Graph]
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
