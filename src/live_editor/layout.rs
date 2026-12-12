//! Live editing shares the document's scroll view. Measure the editor at
//! the width left by the pane, paragraph padding and any list marker.
use super::{BlockKind, LiveView};
use crate::settings::NoteMetrics;
use crate::style_snippets::Typography;
use gpui_kit::base::input::{DisplayMap, Rope};
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;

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
                let scale = [1.8, 4. / 3., 17. / 15., 1., 14. / 15., 13. / 15.][i];
                Self {
                    size: style
                        .heading_sizes
                        .as_ref()
                        .and_then(|v| v.get(i))
                        .copied()
                        .flatten()
                        .unwrap_or(size * scale),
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
                size,
                leading: style.line_height.unwrap_or(1.5),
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

#[derive(Clone, Copy)]
pub(super) struct Position {
    pane: Size<Pixels>,
    metrics: NoteMetrics,
    first: usize,
    top: Pixels,
    caret: Option<(usize, usize)>,
}

pub(super) type SavedPosition = Rc<Cell<Option<Position>>>;

fn scroll_by(scroll: &ScrollHandle, dy: Pixels, window: &mut Window) {
    let mut offset = scroll.offset();
    let target = (offset.y + dy).clamp(-scroll.max_offset().y, px(0.));
    if (offset.y - target).abs() >= px(1.) {
        offset.y = target;
        scroll.set_offset(offset);
        window.refresh();
    }
}

impl LiveView {
    pub(super) fn keep_position(
        &self,
        metrics: NoteMetrics,
    ) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + 'static {
        let scroll = self.scroll.clone();
        let previous = self.position.clone();
        let active = self.active_range.as_ref().map(|r| r.start);
        let editor = self.block_editor.clone();
        move |rows, window, cx| {
            let viewport = scroll.bounds();
            let Some(first) = rows.iter().position(|row| row.bottom() > viewport.top()) else {
                return;
            };
            let caret = active.map(|start| (start, editor.read(cx).cursor()));
            let position = Position {
                pane: size(rows[first].size.width, viewport.size.height),
                metrics,
                first,
                top: rows[first].top() - viewport.top(),
                caret,
            };
            let Some(old) = previous.replace(Some(position)) else {
                return;
            };
            let reflow = old.pane != position.pane || old.metrics != metrics;
            let moved =
                matches!((old.caret, caret), (Some((a, i)), Some((b, j))) if a == b && i != j);
            if !reflow && !moved {
                return;
            }
            // At prepaint the Editor still holds the previous frame's caret.
            // Its new bounds are committed in paint. Only follow a visible
            // caret through reflow, so reading elsewhere never snaps back.
            let before = editor
                .read(cx)
                .cursor_layout()
                .map(|(b, _)| b.top() - viewport.top());
            let pinned = before.filter(|y| {
                caret.is_some() && old.caret == caret && *y >= px(0.) && *y < old.pane.height
            });
            if pinned.is_some() || moved {
                let editor = editor.clone();
                let scroll = scroll.clone();
                let offset = scroll.offset();
                window.on_next_frame(move |window, cx| {
                    if scroll.offset() != offset {
                        return;
                    }
                    if let Some((bounds, line)) = editor.read(cx).cursor_layout() {
                        let y = bounds.top() - viewport.top();
                        let bottom = (viewport.size.height - line).max(px(0.));
                        let target = pinned.unwrap_or(y).clamp(px(0.), bottom);
                        scroll_by(&scroll, target - y, window);
                    }
                });
            } else if let Some(row) = rows.get(old.first) {
                scroll_by(&scroll, old.top - (row.top() - viewport.top()), window);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BlockFont, BlockKind, Typography};
    use gpui_kit::FontWeight;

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
