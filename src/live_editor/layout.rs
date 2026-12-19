//! Live editing shares the document's scroll view. Measure the editor at
//! the width left by the pane, paragraph padding and any list marker.
use super::{live_find::FindLayout, BlockKind, LiveDocument, LiveView, RenderSlot};
use crate::settings::{NoteMetrics, DEFAULT_LINE_HEIGHT};
use crate::style_snippets::Typography;
use crate::typography::Flow;
use gpui_kit::base::input::{DisplayMap, DisplayPoint, Rope};
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;

/// Room inside a row for its hover fill. The gap between rows sits outside.
pub(super) const ROW_PAD: f32 = 2.;

pub(super) fn flow(kind: &BlockKind) -> Flow {
    match kind {
        BlockKind::Heading(level) => Flow::Heading(*level),
        BlockKind::ThematicBreak => Flow::Rule,
        kind if kind.is_list_item() => Flow::Item,
        _ => Flow::Text,
    }
}

/// Whether the selection toolbar sits below the selected text instead of
/// above it. Above, it covers the row before: fine over a paragraph, but not
/// over a heading, and not over the title or the properties that sit above
/// the first block of a note.
pub(super) fn toolbar_below(first: bool, above: Option<Flow>) -> bool {
    first || !matches!(above, Some(Flow::Item | Flow::Text | Flow::Rule))
}

/// `gap` is the space between the text of this row and the one above.
pub(super) fn row_spacing<E: Styled>(el: E, gap: Option<f32>) -> E {
    let el = el.py(px(ROW_PAD));
    match gap {
        Some(gap) => el.mt(px(gap - ROW_PAD * 2.)),
        None => el,
    }
}

/// Where a list item sits, by the rules Preview's parser and markers follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Nesting {
    /// Marker columns in from the margin.
    pub level: usize,
    /// Level of the marker. Preview draws what a task holds as its own list.
    pub marker: usize,
    /// The first item under a plain one. Preview leaves no gap there.
    pub snug: bool,
}

impl Nesting {
    pub fn offset(self, body: f32) -> f32 {
        self.level as f32 * Typography::item_indent(body)
    }
}

/// `own_lists` is Preview's treatment of every list once a style sets the
/// list spacing: each item then holds a separate list, as a task does.
pub(super) fn nesting<'a>(
    kinds: impl Iterator<Item = &'a BlockKind>,
    own_lists: bool,
) -> Vec<Nesting> {
    // Content column, whether the item holds its own lists, and marker level.
    let mut open: Vec<(usize, bool, usize)> = Vec::new();
    kinds
        .map(|kind| {
            let width = match kind {
                BlockKind::OrderedItem { number, .. } => number.to_string().len() + 2,
                kind if kind.is_list_item() => 2,
                _ => {
                    open.clear();
                    return Nesting::default();
                }
            };
            let indent = kind.indent();
            let depth = open.len();
            while open.last().is_some_and(|(content, ..)| indent < *content) {
                open.pop();
            }
            let level = open.len();
            let parent = open.last().copied();
            let marker = match parent {
                Some((_, false, marker)) => marker + 1,
                _ => 0,
            };
            let own = own_lists || matches!(kind, BlockKind::TaskItem { .. });
            open.push((indent + width, own, marker));
            Nesting {
                level,
                marker,
                snug: level == depth && parent.is_some_and(|(_, own, _)| !own),
            }
        })
        .collect()
}

/// A row's place among its neighbours.
#[derive(Clone, Copy)]
pub(super) struct Place {
    pub gap: Option<f32>,
    pub toolbar_below: bool,
    pub nesting: Nesting,
}

pub(super) fn fold_top(level: u8, body: f32, style: &Typography) -> Pixels {
    let leading = if level == 1 { 1.25 } else { 1.35 };
    px(ROW_PAD + (style.heading_size(level, body) * leading - 24.) / 2.)
}

pub(super) struct BlockFont {
    pub size: f32,
    pub leading: f32,
    pub family: SharedString,
    pub weight: FontWeight,
}

impl BlockFont {
    pub fn new(
        kind: &BlockKind,
        size: f32,
        body: SharedString,
        mono: SharedString,
        style: &Typography,
    ) -> Self {
        match kind {
            BlockKind::Heading(level) => {
                // Match TextView's Markdown heading scale and snippet refinements.
                let i = usize::from((*level).clamp(1, 6) - 1);
                Self {
                    size: style.heading_size(*level, size),
                    leading: if *level == 1 { 1.25 } else { 1.35 },
                    family: style.heading_font.clone().map(Into::into).unwrap_or(body),
                    weight: style
                        .heading_weights
                        .as_ref()
                        .and_then(|v| v.get(i))
                        .copied()
                        .flatten()
                        .map(|w| FontWeight(w as f32))
                        .unwrap_or(FontWeight::SEMIBOLD),
                }
            }
            _ => Self {
                size: if matches!(kind, BlockKind::Code) {
                    style.code_size.unwrap_or(size)
                } else {
                    size
                },
                // Fenced code stays tighter than prose, as in Preview.
                leading: style
                    .line_height
                    .unwrap_or(if matches!(kind, BlockKind::Code) {
                        1.5
                    } else {
                        DEFAULT_LINE_HEIGHT
                    }),
                family: if matches!(kind, BlockKind::Code) {
                    style.code_font.clone().map(Into::into).unwrap_or(mono)
                } else {
                    body
                },
                weight: FontWeight::NORMAL,
            },
        }
    }
}

/// A layout-only sibling of the absolutely positioned Editor. It inherits
/// the same font. The editor's internal insets are outside this rectangle.
pub(super) struct WrappedRows(pub Rope);

#[derive(PartialEq)]
struct WrapKey {
    font: Font,
    size: Pixels,
    width: Pixels,
    text: Rope,
}

impl IntoElement for WrappedRows {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for WrappedRows {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("live-wrap".into())
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let id = id.expect("WrappedRows has a stable id").clone();
        let text = self.0.clone();
        let style = window.text_style();
        let size_px = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let layout = window.request_measured_layout(
            Style::default(),
            move |known, available, window, cx| {
                let width = known.width.or(match available.width {
                    AvailableSpace::Definite(w) => Some(w),
                    _ => None,
                });
                let Some(width) = width else {
                    return size(px(0.), line_height);
                };
                // Cursor blinks and scrolling must not re-shape a long paragraph.
                let key = WrapKey {
                    font: style.font(),
                    size: size_px,
                    width: window.pixel_snap(width).max(px(1.)),
                    text: text.clone(),
                };
                let rows = window.with_element_state(&id, |cached: Option<(WrapKey, usize)>, _| {
                    let count = match cached {
                        Some((last, rows)) if last == key => rows,
                        _ => {
                            let mut map =
                                DisplayMap::new(key.font.clone(), key.size, Some(key.width));
                            map.set_text(&key.text, cx);
                            map.wrap_row_count().max(1)
                        }
                    };
                    (count, (key, count))
                });
                size(width, line_height * rows)
            },
        );
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Frame {
    pane: Size<Pixels>,
    metrics: NoteMetrics,
    first: usize,
    top: Pixels,
    caret: Option<(usize, usize)>,
}

#[derive(Clone, Copy)]
pub(super) struct Position {
    frame: Frame,
    // A live resize can deliver another width before the previous correction
    // has appeared on screen. Keep the original target until the reader moves.
    anchor: Option<(Frame, Option<Pixels>)>,
    offset: Pixels,
}

pub(super) type SavedPosition = Rc<Cell<Option<Position>>>;

fn anchor_top(
    top: Pixels,
    before: Pixels,
    after: Pixels,
    rewrap: impl FnOnce(usize) -> usize,
) -> Pixels {
    if top >= px(0.) {
        return top;
    }
    let clipped = -top / before.max(px(1.));
    let line = clipped.round() as usize;
    let row = if line == 0 { 0 } else { rewrap(line) };
    -after * (row as f32 + (clipped - line as f32))
}

impl Frame {
    fn rewrapped_line(
        self,
        line: usize,
        text: Rope,
        font: Font,
        next: Frame,
        cx: &mut App,
    ) -> usize {
        let mut map = DisplayMap::new(font.clone(), px(self.metrics.size), Some(self.pane.width));
        map.set_text(&text, cx);
        // If only the bottom padding or a sliver of the last line remains,
        // the next paragraph is the first readable text.
        let anchor = (line < map.wrap_row_count())
            .then(|| map.display_pos_to_buffer_pos(DisplayPoint::new(line, 0)));
        map.set_font(font, px(next.metrics.size), cx);
        map.on_layout_changed(Some(next.pane.width), cx);
        anchor.map_or_else(
            || map.wrap_row_count(),
            |pos| map.buffer_pos_to_display_pos(pos).row,
        )
    }
}

impl LiveView {
    pub(super) fn keep_position(
        &self,
        metrics: NoteMetrics,
        parsed: LiveDocument,
        slots: Vec<RenderSlot>,
        find: Option<Rc<FindLayout>>,
    ) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + 'static {
        let scroll = self.scroll.clone();
        let previous = self.position.clone();
        let active = self.active_range.as_ref().map(|r| r.start);
        let editor = self.block_editor.clone();
        let doc = self.doc.clone();
        move |rows, window, cx| {
            let viewport = scroll.bounds();
            let Some(first) = rows.iter().position(|row| row.bottom() > viewport.top()) else {
                return;
            };
            let offset = scroll.offset();
            let caret = active.map(|start| (start, editor.read(cx).cursor()));
            let frame = Frame {
                pane: size(rows[first].size.width, viewport.size.height),
                metrics,
                first,
                top: rows[first].top() - viewport.top(),
                caret,
            };
            let mut position = Position {
                frame,
                anchor: None,
                offset: offset.y,
            };
            let last = previous.replace(Some(position)).unwrap_or(position);
            let reflow = last.frame.pane != frame.pane || last.frame.metrics != metrics;
            // Expanding Replace requests a fresh reveal even if the caret hasn't
            // moved. Don't restore a resize anchor over the search result.
            let follow = find.is_some()
                || matches!((last.frame.caret, caret), (Some((a, i)), Some((b, j))) if a == b && i != j);
            if !follow
                && last.frame.caret == caret
                && last.offset.max(-scroll.max_offset().y) == offset.y
            {
                position.anchor = last.anchor;
                previous.set(Some(position));
            }
            if !reflow && !follow {
                return;
            }
            // The editor commits new geometry in paint. At prepaint we can
            // still tell whether the old caret was on screen.
            let (old, pinned) = position.anchor.unwrap_or_else(|| {
                let before = editor
                    .read(cx)
                    .cursor_layout()
                    .map(|(b, _)| b.top() - viewport.top());
                let visible = before.filter(|y| {
                    caret.is_some()
                        && last.frame.caret == caret
                        && *y >= px(0.)
                        && *y < last.frame.pane.height
                });
                (last.frame, visible)
            });
            if reflow && !follow {
                position.anchor = Some((old, pinned));
                previous.set(Some(position));
            }
            let mut delta = None;
            if pinned.is_none() && !follow {
                let Some(row) = rows.get(old.first) else {
                    return;
                };
                // Each slot has one child, followed by the click-below-to-write canvas.
                let start = rows.len().saturating_sub(slots.len() + 1);
                let slot = old.first.checked_sub(start).and_then(|i| slots.get(i));
                let top = anchor_top(
                    old.top,
                    px(old.metrics.size * old.metrics.line_height).round(),
                    px(metrics.size * metrics.line_height).round(),
                    |line| {
                        let text = match slot {
                            Some(RenderSlot::Block { index, .. })
                                if parsed.blocks[*index].kind == BlockKind::Paragraph =>
                            {
                                Rope::from_str(&parsed.blocks[*index].source)
                            }
                            Some(RenderSlot::Active {
                                kind: BlockKind::Paragraph,
                                ..
                            }) => editor.read(cx).text().clone(),
                            _ => return line,
                        };
                        let mut font = window.text_style().font();
                        if let Some(gap) = doc
                            .read(cx)
                            .resolved_style
                            .typography
                            .letter_spacing
                            .filter(|gap| *gap > 0.)
                        {
                            font.features = crate::typography::spacing::features(gap);
                        }
                        if let Some(body) = &doc.read(cx).resolved_style.typography.body_font {
                            font.family = body.clone().into();
                        }
                        old.rewrapped_line(line, text, font, frame, cx)
                    },
                );
                delta = Some(top.max(px(1.) - row.size.height) - (row.top() - viewport.top()));
            }
            // refresh() is ignored during prepaint. Commit after paint, unless
            // the reader has scrolled or a newer layout has taken its place.
            let scroll = scroll.clone();
            let previous = previous.clone();
            let editor = editor.clone();
            let find = find.clone();
            window.on_next_frame(move |window, cx| {
                if scroll.offset() != offset || previous.get().map(|p| p.frame) != Some(frame) {
                    return;
                }
                let dy = if let Some(delta) = delta {
                    delta
                } else if let Some((bounds, line)) = editor.read(cx).cursor_layout() {
                    let y = bounds.top() - viewport.top();
                    let bottom = (viewport.size.height - line).max(px(0.));
                    let dy = pinned.unwrap_or(y).clamp(px(0.), bottom) - y;
                    if let Some(find) = find {
                        find.scroll_delta(editor.read(cx), viewport, line, dy)
                    } else {
                        dy
                    }
                } else {
                    return;
                };
                let target = (offset.y + dy).clamp(-scroll.max_offset().y, px(0.));
                if (offset.y - target).abs() >= px(1.) {
                    position.offset = target;
                    previous.set(Some(position));
                    scroll.set_offset(point(offset.x, target));
                    window.refresh();
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{anchor_top, toolbar_below, BlockFont, BlockKind, Flow, Typography};
    use gpui_kit::{px, FontWeight};

    #[test]
    fn the_selection_toolbar_never_covers_a_title_or_the_properties() {
        // The first block has the title or the property chips above it,
        // whatever they were laid out as.
        assert!(toolbar_below(true, None));
        assert!(toolbar_below(true, Some(Flow::Text)));
        assert!(toolbar_below(true, Some(Flow::Heading(1))));
        // Further down it may cover a paragraph, never a heading.
        assert!(!toolbar_below(false, Some(Flow::Text)));
        assert!(!toolbar_below(false, Some(Flow::Item)));
        assert!(toolbar_below(false, Some(Flow::Heading(2))));
    }

    #[test]
    fn note_zoom_keeps_the_visible_text_within_a_rewrapped_paragraph() {
        // The first visible word moves from row 12 to row 4; a quarter of
        // that line is above the viewport in both layouts.
        let top = anchor_top(px(-490.), px(40.), px(24.), |line| {
            assert_eq!(line, 12);
            4
        });
        assert_eq!(top, px(-102.));
        assert_eq!(
            anchor_top(px(16.), px(40.), px(24.), |_| unreachable!()),
            px(16.)
        );
    }

    #[test]
    fn note_zoom_uses_the_resting_heading_scale_and_sparse_overrides() {
        let style = Typography {
            body_font: Some("Charter".into()),
            line_height: Some(1.8),
            heading_font: Some("Georgia".into()),
            heading_sizes: Some(vec![Some(40.), None]),
            heading_weights: Some(vec![Some(700), None]),
            ..Default::default()
        };
        let resolve = |kind| BlockFont::new(&kind, 21., "Charter".into(), "Menlo".into(), &style);
        let body = resolve(BlockKind::Paragraph);
        assert_eq!((body.size, body.leading), (21., 1.8));
        let h1 = resolve(BlockKind::Heading(1));
        assert_eq!((h1.size, h1.leading), (40., 1.25));
        assert_eq!(h1.weight, FontWeight::BOLD);
        assert_eq!(h1.family.as_ref(), "Georgia");
        let h2 = resolve(BlockKind::Heading(2));
        assert_eq!((h2.size, h2.leading), (28., 1.35));
        assert_eq!(h2.weight, FontWeight::SEMIBOLD);
    }
}

#[cfg(test)]
mod nesting_tests {
    use super::{nesting, Typography};
    use crate::live_editor::parse_live_document;

    fn levels(raw: &str) -> Vec<(usize, usize, bool)> {
        let blocks = parse_live_document(raw).blocks;
        nesting(blocks.iter().map(|block| &block.kind), false)
            .into_iter()
            .map(|n| (n.level, n.marker, n.snug))
            .collect()
    }

    #[test]
    fn items_nest_by_structure_rather_than_by_spaces() {
        let child = [(0, 0, false), (1, 1, true), (1, 1, false), (0, 0, false)];
        assert_eq!(levels("- a\n  - b\n  - c\n- d\n"), child);
        assert_eq!(levels("- a\n    - b\n    - c\n- d\n"), child);
        assert_eq!(levels("1. a\n   - b\n   - c\n2. d\n"), child);
        // What a task holds is drawn as a list of its own.
        assert_eq!(
            levels("- [ ] a\n  - b\n    - c\n"),
            [(0, 0, false), (1, 0, false), (2, 1, true)]
        );
        // Other text ends the list.
        assert_eq!(levels("- a\n\ntext\n\n- b\n")[2], (0, 0, false));
    }

    #[test]
    fn markers_follow_the_text_view() {
        let marker = Typography::list_marker;
        assert_eq!(marker(None, 0), "•");
        assert_eq!(marker(None, 1), "◦");
        assert_eq!(marker(Some(3), 0), "3.");
        assert_eq!(marker(Some(3), 1), "C.");
        assert_eq!(marker(Some(27), 2), "a.");
    }
}
