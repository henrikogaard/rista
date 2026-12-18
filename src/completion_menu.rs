//! The menu that completes what is being typed: blocks after `/`, notes and
//! images after `[[`, tags after `#`, emoji after `:`.
//!
//! gpui-component draws a menu of its own for a completion provider, and its
//! rows cannot be changed from outside. The provider in `slash.rs` therefore
//! hands its rows to this menu and answers the editor with nothing. The editor
//! still decides when a completion starts; Rísta decides how it looks.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt;
use gpui_kit::component::input::{EditorState, InputEvent};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use lsp_types::CompletionItem;
use serde::{Deserialize, Serialize};

use crate::settings::Language;
use crate::workspace_design::{Metrics, TypeScale};

/// The most rows the menu lays out. A vault can hold thousands of notes, and
/// the next letter narrows the list faster than scrolling does.
pub(crate) const LIMIT: usize = 40;
const WIDTH: f32 = 320.;
const MAX_HEIGHT: f32 = 304.;
const GAP: f32 = 4.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RowIcon {
    Heading1,
    Heading2,
    Heading3,
    Bullets,
    Numbers,
    Task,
    Quote,
    Callout,
    Divider,
    Code,
    Table,
    Image,
    Link,
    Math,
    Base,
    Template,
    Note,
    NewNote,
    Heading,
    Block,
    Tag,
}

impl RowIcon {
    fn name(self) -> IconName {
        match self {
            Self::Heading1 => IconName::Heading1,
            Self::Heading2 => IconName::Heading2,
            Self::Heading3 => IconName::Heading3,
            Self::Bullets => IconName::List,
            Self::Numbers => IconName::ListOrdered,
            Self::Task => IconName::ListTodo,
            Self::Quote => IconName::Quote,
            Self::Callout => IconName::MessageSquareQuote,
            Self::Divider => IconName::Minus,
            Self::Code => IconName::SquareCode,
            Self::Table => IconName::Table,
            Self::Image => IconName::Image,
            Self::Link => IconName::Link,
            Self::Math => IconName::Sigma,
            Self::Base => IconName::Database,
            Self::Template => IconName::LayoutTemplate,
            Self::Note => IconName::FileText,
            Self::NewNote => IconName::FilePlus,
            Self::Heading => IconName::Heading,
            Self::Block => IconName::Brackets,
            Self::Tag => IconName::Hash,
        }
    }
}

/// What a row carries beside its label and detail. It travels in
/// `CompletionItem::data`, so the provider keeps its LSP-shaped rows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct RowMeta {
    /// The heading the row sits under. Rows of one group arrive together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<RowIcon>,
    /// A command that does the same thing. The row shows its shortcut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// What to type to get the same thing, shown when no shortcut is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The note the row points at. Its opening lines show under the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<PathBuf>,
}

impl RowMeta {
    pub(crate) fn icon(icon: RowIcon) -> Self {
        Self {
            icon: Some(icon),
            ..Self::default()
        }
    }

    pub(crate) fn of(item: &CompletionItem) -> Self {
        item.data
            .as_ref()
            .and_then(|data| serde_json::from_value(data.clone()).ok())
            .unwrap_or_default()
    }

    pub(crate) fn data(self) -> Option<serde_json::Value> {
        serde_json::to_value(self).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Up,
    Down,
    Confirm,
    Dismiss,
}

struct Row {
    item: CompletionItem,
    meta: RowMeta,
    /// Set on the first row of a group.
    heading: Option<SharedString>,
    shortcut: Option<SharedString>,
}

/// The one menu that is open, if any. The workspace asks it first when a key
/// arrives, before lists continue, blocks split or the caret moves.
#[derive(Default)]
struct OpenMenu(Option<WeakEntity<CompletionMenu>>);

impl Global for OpenMenu {}

/// Give `key` to the open menu of this window. False when none took it.
pub(crate) fn key(key: Key, window: &mut Window, cx: &mut App) -> bool {
    let Some(menu) = cx
        .try_global::<OpenMenu>()
        .and_then(|open| open.0.as_ref()?.upgrade())
    else {
        return false;
    };
    if menu.read(cx).window != window.window_handle() {
        return false;
    }
    menu.update(cx, |menu, cx| menu.key(key, window, cx))
}

pub(crate) struct CompletionMenu {
    editor: Entity<EditorState>,
    window: AnyWindowHandle,
    rows: Vec<Row>,
    /// How many rows the provider found, shown or not.
    total: usize,
    selected: usize,
    /// Where the caret stood when the rows were made. The menu belongs to
    /// that spot and closes when the caret is anywhere else.
    cursor: usize,
    open: bool,
    scroll: ScrollHandle,
    /// The opening lines of the selected note.
    preview: Option<(PathBuf, Vec<String>)>,
    _subscriptions: Vec<Subscription>,
}

impl CompletionMenu {
    pub(crate) fn new(editor: Entity<EditorState>, window: &Window, cx: &mut App) -> Entity<Self> {
        let window = window.window_handle();
        cx.new(|cx| {
            let subscriptions = vec![
                cx.observe(&editor, |this: &mut Self, editor, cx| {
                    if this.open && editor.read(cx).cursor() != this.cursor {
                        this.close(cx);
                    }
                }),
                cx.subscribe(&editor, |this: &mut Self, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Blur) {
                        this.close(cx);
                    }
                }),
            ];
            Self {
                editor,
                window,
                rows: Vec::new(),
                total: 0,
                selected: 0,
                cursor: 0,
                open: false,
                scroll: ScrollHandle::new(),
                preview: None,
                _subscriptions: subscriptions,
            }
        })
    }

    /// Show `items` for a caret at `cursor`, or close when there are none.
    /// Runs while the editor is being updated, so it must not read the editor.
    pub(crate) fn offer(
        &mut self,
        cursor: usize,
        items: Vec<CompletionItem>,
        cx: &mut Context<Self>,
    ) {
        self.total = items.len();
        self.cursor = cursor;
        self.selected = 0;
        self.rows.clear();
        let mut group: Option<String> = None;
        for item in items.into_iter().take(LIMIT) {
            let meta = RowMeta::of(&item);
            let heading = (meta.group != group && meta.group.is_some())
                .then(|| SharedString::from(meta.group.clone().unwrap_or_default()));
            group.clone_from(&meta.group);
            let shortcut = meta
                .command
                .as_deref()
                .and_then(|id| crate::hotkeys::shortcut_label(cx, id))
                .or_else(|| meta.hint.clone())
                .map(SharedString::from);
            self.rows.push(Row {
                item,
                meta,
                heading,
                shortcut,
            });
        }
        self.open = !self.rows.is_empty();
        self.scroll = ScrollHandle::new();
        self.refresh_preview();
        if self.open {
            cx.set_global(OpenMenu(Some(cx.weak_entity())));
        }
        cx.notify();
    }

    pub(crate) fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.close(cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            self.rows.clear();
            self.preview = None;
            cx.notify();
        }
    }

    fn key(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.open || self.rows.is_empty() {
            return false;
        }
        match key {
            Key::Up => self.select(
                self.selected.checked_sub(1).unwrap_or(self.rows.len() - 1),
                cx,
            ),
            Key::Down => self.select((self.selected + 1) % self.rows.len(), cx),
            Key::Confirm => self.confirm(self.selected, window, cx),
            Key::Dismiss => self.close(cx),
        }
        true
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = ix;
        self.scroll.scroll_to_item(ix);
        self.refresh_preview();
        cx.notify();
    }

    fn confirm(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.rows.get(ix).map(|row| row.item.clone()) else {
            return;
        };
        let at = self.cursor;
        self.close(cx);
        self.editor.update(cx, |editor, cx| {
            editor.insert_completion(&item, at..at, window, cx);
        });
    }

    fn refresh_preview(&mut self) {
        let path = self
            .rows
            .get(self.selected)
            .and_then(|row| row.meta.note.clone());
        if self.preview.as_ref().map(|(shown, _)| shown) == path.as_ref() {
            return;
        }
        self.preview = path.map(|path| {
            let stem = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().to_string());
            let lines = std::fs::read_to_string(&path)
                .map(|text| crate::app::preview_lines(&text, stem.as_deref(), 2))
                .unwrap_or_default();
            (path, lines)
        });
    }

    fn language(cx: &App) -> Language {
        cx.global::<crate::windows::WindowManager>()
            .settings
            .language
    }

    fn render_row(&self, ix: usize, row: &Row, cx: &mut Context<Self>) -> impl IntoElement {
        let (accent, accent_foreground, muted_foreground, radius) = {
            let theme = cx.theme();
            (
                theme.accent,
                theme.accent_foreground,
                theme.muted_foreground,
                theme.radius,
            )
        };
        let ui = Metrics::get(cx);
        let selected = ix == self.selected;
        let matched = row
            .item
            .filter_text
            .as_ref()
            .map_or(0, String::len)
            .min(row.item.label.len());
        let label = StyledText::new(SharedString::from(row.item.label.clone())).with_highlights(
            (matched > 0 && row.item.label.is_char_boundary(matched))
                .then(|| {
                    (
                        0..matched,
                        HighlightStyle {
                            font_weight: Some(FontWeight::BOLD),
                            ..Default::default()
                        },
                    )
                })
                .into_iter()
                .collect::<Vec<_>>(),
        );
        let detail = row
            .item
            .detail
            .clone()
            .filter(|detail| !detail.trim().is_empty() && detail != "\u{a0}");
        let quiet = if selected {
            accent_foreground.opacity(0.72)
        } else {
            muted_foreground
        };
        v_flex()
            .w_full()
            .when_some(row.heading.clone(), |el, heading| {
                el.child(
                    div()
                        .px(px(8.))
                        .pt(px(if ix == 0 { 2. } else { 8. }))
                        .pb(px(2.))
                        .text_caption()
                        .font_medium()
                        .text_color(muted_foreground)
                        .child(heading),
                )
            })
            .child(
                h_flex()
                    .id(("completion-row", ix))
                    .w_full()
                    .h(ui.row)
                    .px(px(8.))
                    .gap(px(8.))
                    .items_center()
                    .rounded(radius)
                    .cursor_pointer()
                    .text_size(rems(1.))
                    .when(selected, |el| el.bg(accent).text_color(accent_foreground))
                    .when(!selected, |el| el.hover(|el| el.bg(accent.opacity(0.5))))
                    .when_some(row.meta.icon, |el, icon| {
                        el.child(
                            Icon::new(icon.name())
                                .size(ui.icon)
                                .flex_shrink_0()
                                .text_color(quiet),
                        )
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w(px(WIDTH * 0.62))
                            .truncate()
                            .when(selected, |el| el.font_medium())
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_caption()
                            .text_color(quiet)
                            .when_some(detail, |el, detail| el.child(detail)),
                    )
                    .when_some(row.shortcut.clone(), |el, shortcut| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .text_caption()
                                .text_color(quiet)
                                .child(shortcut),
                        )
                    })
                    // The editor keeps the keyboard, so the caret stays put.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.confirm(ix, window, cx);
                        }),
                    ),
            )
    }
}

impl Render for CompletionMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open || self.rows.is_empty() {
            return Empty.into_any_element();
        }
        let (caret, line_height, scrolled) = {
            let editor = self.editor.read(cx);
            let Some((caret, line_height)) = editor.cursor_layout() else {
                return Empty.into_any_element();
            };
            (caret, line_height, editor.scroll_offset())
        };
        let origin = scrolled + caret.origin;
        let language = Self::language(cx);
        let rows = (0..self.rows.len())
            .map(|ix| self.render_row(ix, &self.rows[ix], cx).into_any_element())
            .collect::<Vec<_>>();
        let theme = cx.theme();
        let ui = Metrics::get(cx);

        // Below the caret when the list fits there, else above the line.
        let headings = self.rows.iter().filter(|row| row.heading.is_some()).count();
        let hidden = self.total.saturating_sub(self.rows.len());
        let preview = self
            .preview
            .as_ref()
            .map(|(_, lines)| lines.join(" "))
            .filter(|text| !text.trim().is_empty());
        let needed = (ui.row * self.rows.len() as f32 + px(24. * headings as f32))
            .min(px(MAX_HEIGHT))
            + px(10.)
            + px(if hidden > 0 { 26. } else { 0. })
            + px(if preview.is_some() { 46. } else { 0. });
        let viewport = window.viewport_size();
        let below = origin.y + line_height + px(GAP) + needed <= viewport.height - px(8.)
            || origin.y < needed + px(8.);
        let (position, corner) = if below {
            (
                point(origin.x - px(GAP), origin.y + line_height + px(GAP)),
                Anchor::TopLeft,
            )
        } else {
            (
                point(origin.x - px(GAP), origin.y - px(GAP)),
                Anchor::BottomLeft,
            )
        };

        let menu = v_flex()
            .id("completion-menu")
            .role(Role::ListBox)
            .aria_label(language.text("Suggestions", "Forslag"))
            .occlude()
            .w(px(WIDTH).min(viewport.width - px(16.)))
            .p(px(4.))
            .rounded(theme.radius_lg)
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_md()
            .text_color(theme.popover_foreground)
            .font_family(theme.font_family.clone())
            .line_height(relative(1.3))
            .font_weight(FontWeight::NORMAL)
            .child(
                v_flex()
                    .id("completion-rows")
                    .w_full()
                    .max_h(px(MAX_HEIGHT))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .when(hidden > 0, |el| {
                el.child(
                    div()
                        .px(px(8.))
                        .pt(px(6.))
                        .pb(px(2.))
                        .text_caption()
                        .text_color(theme.muted_foreground)
                        .child(language.pick(
                            format!("{hidden} more. Keep typing to narrow the list."),
                            format!("{hidden} til. Skriv videre for å snevre inn."),
                        )),
                )
            })
            .when_some(preview, |el, preview| {
                el.child(
                    div()
                        .mt(px(4.))
                        .pt(px(6.))
                        .px(px(8.))
                        .pb(px(4.))
                        .border_t_1()
                        .border_color(theme.border)
                        .text_caption()
                        .text_color(theme.muted_foreground)
                        .line_clamp(2)
                        .child(preview),
                )
            });

        deferred(
            anchored()
                .position(position)
                .anchor(corner)
                .snap_to_window_with_margin(px(8.))
                .child(menu),
        )
        .with_priority(gpui_kit::base::POPUP_PRIORITY)
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{RowIcon, RowMeta};
    use lsp_types::CompletionItem;

    #[test]
    fn row_meta_survives_the_trip_through_a_completion_item() {
        let meta = RowMeta {
            group: Some("Lists".into()),
            icon: Some(RowIcon::Task),
            command: Some("toggle_task_list".into()),
            hint: Some("- [ ]".into()),
            note: None,
        };
        let item = CompletionItem {
            label: "To-do".into(),
            data: meta.clone().data(),
            ..Default::default()
        };
        assert_eq!(RowMeta::of(&item), meta);
        assert_eq!(RowMeta::of(&CompletionItem::default()), RowMeta::default());
    }
}
