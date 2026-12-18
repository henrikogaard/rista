//! Application actions — dispatched by menus, key bindings, and the palette.

use gpui_kit::*;

actions!(
    rista,
    [
        // File
        NewFile,
        NewCanvas,
        NewWindow,
        OpenInNewWindow,
        MoveToNewWindow,
        NewFolder,
        OpenFile,
        OpenFolder,
        OpenDailyNote,
        QuickCapture,
        OpenInbox,
        CloseFolder,
        SaveFile,
        SaveFileAs,
        CloseTab,
        ReopenTab,
        // Edit
        MoveLineUp,
        MoveLineDown,
        ToggleCheckbox,
        ProseAssistance,
        ScheduleTask,
        EditTaskDate,
        ToggleItalic,
        DuplicateBlock,
        DeleteLine,
        ToggleComment,
        CopyBlockLink,
        CopyBlockEmbed,
        CanvasDelete,
        // Navigation
        FocusFiles,
        OpenTreeEntry,
        RenameTreeEntry,
        FocusEditor,
        NextTab,
        PrevTab,
        SplitPaneRight,
        SplitPaneDown,
        NextPane,
        PrevPane,
        SearchNextResult,
        SearchPreviousResult,
        NavigateBack,
        NavigateForward,
        FollowLink,
        ToggleSidebar,
        ToggleZen,
        ToggleSentenceFocus,
        ToggleTypewriter,
        WritingFocus,
        // View
        ViewLive,
        ViewSource,
        ViewSplit,
        ViewPreview,
        ToggleEditPreview,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        OpenGraph,
        OpenLocalGraph,
        CloseGraph,
        ToggleLocalGraphPanel,
        ToggleAgentPanel,
        // App
        OpenCommandPalette,
        QuickOpen,
        OpenProjectSearch,
        OpenSettings,
        ToggleTerminal,
        OpenTools,
        ToggleTheme,
        DesktopCapture,
        InstallCli,
        CheckForUpdates,
        Quit,
        About,
    ]
);

#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = rista, no_json)]
pub struct RunPaletteCommand {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = rista, no_json)]
pub struct OpenPathInNewWindow {
    pub path: String,
}

/// Auto-pair actions — `pair` is the two-character pair string
/// ("()", "\"\"", "~~", …) whose first half opens and second half closes.
/// `PairInsert` is bound on openers and symmetric chars; `PairClose` on the
/// closers `)]}`. Bound with the "RistaEditor" key context so they only fire
/// in the document editor (dialog/search inputs type the plain chars).
#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = rista, no_json)]
pub struct PairInsert {
    pub pair: &'static str,
}

/// Editor menu "Highlight colour" — `emoji` is one of
/// `preview::HIGHLIGHT_COLORS` (`""` removes the color).
#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = rista, no_json)]
pub struct SetHighlightColor {
    pub emoji: &'static str,
}

#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = rista, no_json)]
pub struct PairClose {
    pub pair: &'static str,
}

#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = rista, no_json)]
pub struct SpellCorrection {
    pub document_id: u64,
    pub revision: u64,
    pub start: usize,
    pub end: usize,
    pub original: String,
    pub replacement: String,
}

#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = rista, no_json)]
pub struct SpellIgnore {
    pub document_id: u64,
    pub revision: u64,
    pub start: usize,
    pub end: usize,
    pub original: String,
}

#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = rista, no_json)]
pub struct SpellLearn {
    pub document_id: u64,
    pub revision: u64,
    pub start: usize,
    pub end: usize,
    pub original: String,
}

#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = rista, no_json)]
pub struct SpellNoSuggestions;
