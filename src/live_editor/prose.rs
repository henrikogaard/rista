//! Editable prose keeps the GPUI layout that painted the glyphs. The byte
//! positions in that layout exclude Markdown delimiters and link targets.
use super::{selection, BlockKind, LiveBlock, LiveView};
use crate::{app::PeekKind, preview};
use gpui_kit::base::{StyledExt, TextViewStyle};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use markdown::mdast::Node;
use std::{ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

/// How far a link to a note that does not exist yet steps back. The
/// preview draws the same link at 45 % strength.
const MISSING_FADE: f32 = 0.55;

/// Underline links faintly. The colour already tells them from the prose.
fn link_underline(color: Hsla) -> UnderlineStyle {
    UnderlineStyle {
        thickness: px(1.),
        color: Some(color.opacity(0.4)),
        ..Default::default()
    }
}

#[derive(Default)]
struct Prose {
    text: String,
    // Each literal run is byte-for-byte identical to its Markdown source.
    runs: Vec<(Range<usize>, usize)>,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, SharedString)>,
    /// Where `[^label]` sits in the text. Whether it is a footnote depends
    /// on the rest of the note.
    footnotes: Vec<Range<usize>>,
    mark: Option<(usize, Hsla)>,
}

/// What a block's prose is made from: its editable text, the same text
/// prepared for rendering, the footnotes the note defines, and the bullet or
/// number beside it.
pub(super) struct Source<'a> {
    pub body: &'a str,
    pub prepared: &'a str,
    pub footnotes: &'a [String],
    pub mark: Option<String>,
}

impl Prose {
    fn parse(body: &str, prepared: &str, style: &TextViewStyle) -> Option<Self> {
        let Node::Root(root) =
            crate::markdown_tree::to_mdast(prepared, &markdown::ParseOptions::gfm()).ok()?
        else {
            return None;
        };
        let mut result = Self::default();
        let Node::Paragraph(p) = root.children.first()? else {
            return None;
        };
        if !root.children[1..]
            .iter()
            .all(|n| matches!(n, Node::Definition(_)))
        {
            return None;
        }
        let mut cursor = 0;
        for node in &p.children {
            result.push(node, body, prepared, &root.children, style, &mut cursor)?;
        }
        (!result.text.is_empty() && result.mark.is_none()).then_some(result)
    }

    fn push(
        &mut self,
        node: &Node,
        body: &str,
        prepared: &str,
        nodes: &[Node],
        style: &TextViewStyle,
        cursor: &mut usize,
    ) -> Option<()> {
        let pos = node.position()?;
        let start = self.text.len();
        let mut link = None;
        let mut highlight = HighlightStyle::default();
        match node {
            Node::Text(_) | Node::InlineCode(_) => {
                let literal = match node {
                    Node::Text(text) => &text.value,
                    Node::InlineCode(code) => {
                        highlight = style.inline_code();
                        &code.value
                    }
                    _ => unreachable!(),
                };
                let token = prepared.get(pos.start.offset..pos.end.offset)?;
                // The preview preprocessor rewrites wiki links, tags and URLs.
                // Use parser offsets until a rewrite, then consume runs in order.
                let offset = if prepared.starts_with(body) {
                    pos.start.offset + token.find(literal)?
                } else {
                    *cursor + body.get(*cursor..)?.find(literal)?
                };
                *cursor = offset + literal.len();
                body.get(offset..*cursor)?;
                self.text.push_str(literal);
                self.runs.push((start..self.text.len(), offset));
                if matches!(node, Node::Text(_)) {
                    for mark in footnote_marks(literal) {
                        self.footnotes.push(start + mark.start..start + mark.end);
                    }
                }
            }
            Node::Html(tag) if tag.value == "</mark>" => {
                let (from, color) = self.mark.take()?;
                let style = HighlightStyle {
                    background_color: Some(color),
                    ..Default::default()
                };
                self.highlights.push((from..start, style));
            }
            Node::Html(tag) if self.mark.is_none() => {
                // Only consume the inline color emitted by preview::preprocess.
                let hex = tag
                    .value
                    .strip_prefix("<mark color=\"")?
                    .strip_suffix("\">")?;
                self.mark = Some((start, Rgba::try_from(hex).ok()?.into()));
            }
            Node::Emphasis(_) => highlight.font_style = Some(FontStyle::Italic),
            Node::Strong(_) => highlight.font_weight = Some(FontWeight::BOLD),
            Node::Delete(_) => {
                highlight.strikethrough = Some(StrikethroughStyle {
                    thickness: px(1.),
                    ..Default::default()
                })
            }
            Node::Link(l) => link = Some(l.url.clone()),
            Node::LinkReference(l) => {
                link = Some(nodes.iter().find_map(|n| match n {
                    Node::Definition(d) if d.identifier == l.identifier => Some(d.url.clone()),
                    _ => None,
                })?);
            }
            // Preserve the rich preview renderer for embeds, HTML and plugins.
            _ => return None,
        }
        // After a rewrite, keep label runs inside the original link and
        // resume after its entire destination, title or reference identifier.
        let mut link_end = None;
        if let Some(url) = &link {
            let token = prepared.get(pos.start.offset..pos.end.offset)?;
            if !prepared.starts_with(body) && token.starts_with('[') && !url.starts_with("tag:") {
                let open = *cursor + body.get(*cursor..)?.find('[')?;
                let raw = &body[open..];
                if raw.starts_with(token) {
                    *cursor = open + 1;
                    link_end = Some(open + token.len());
                } else if let Some(wiki) = raw.strip_prefix("[[") {
                    let end = wiki.find("]]")?;
                    *cursor = open + 2 + wiki[..end].find('|').map_or(0, |i| i + 1);
                    link_end = Some(open + 2 + end + 2);
                } else {
                    // Relative Markdown links retain the label even when
                    // preview::preprocess changes the URL to wiki: or file:.
                    let (label, _) = token.split_once("](")?;
                    let dest = raw.strip_prefix(label)?.strip_prefix("](")?;
                    let (_, _, used) = preview::split_link_dest(dest)?;
                    *cursor = open + 1;
                    link_end = Some(open + label.len() + 2 + used);
                }
            }
        }
        if let Some(children) = node.children() {
            for child in children {
                self.push(child, body, prepared, nodes, style, cursor)?;
            }
        }
        if let Some(end) = link_end {
            if *cursor > end {
                return None;
            }
            *cursor = end;
        }
        let range = start..self.text.len();
        if let Some(url) = link {
            self.links.push((range.clone(), url.into()));
            highlight.color = Some(style.link());
            highlight.underline = Some(link_underline(style.link()));
        }
        if highlight != HighlightStyle::default() {
            self.highlights.push((range, highlight));
        }
        Some(())
    }

    fn offset(&self, ix: usize, trailing: bool) -> usize {
        let run = self
            .runs
            .iter()
            .find(|(span, _)| ix < span.end || (trailing && ix == span.end));
        let (span, source) = run.unwrap_or_else(|| self.runs.last().unwrap());
        source + (ix.clamp(span.start, span.end) - span.start)
    }

    fn hit(&self, layout: &TextLayout, point: Point<Pixels>) -> (usize, Option<SharedString>) {
        let ix = match layout.index_for_position(point) {
            Ok(ix) => ix,
            Err(ix) => return (self.offset(ix, true), None),
        };
        let link = self
            .links
            .iter()
            .find(|(r, _)| r.contains(&ix))
            .map(|(_, url)| url.clone());
        // Snap the two halves of a shaped grapheme to its leading/trailing
        // caret. A glyph in an emoji sequence is not a separate caret stop.
        let (start, grapheme) = self
            .text
            .grapheme_indices(true)
            .take_while(|(i, _)| *i <= ix)
            .last()
            .unwrap();
        let end = start + grapheme.len();
        let right = match (
            layout.position_for_index(start),
            layout.position_for_index(end),
        ) {
            (Some(a), Some(b)) if a.y == b.y => point.x >= (a.x + b.x) / 2.,
            _ => false,
        };
        (self.offset(if right { end } else { start }, right), link)
    }
}

/// Where `[^label]` footnote references sit in a run of text.
fn footnote_marks(text: &str) -> Vec<Range<usize>> {
    let mut marks = Vec::new();
    let mut from = 0;
    while let Some(open) = text[from..].find("[^").map(|ix| from + ix) {
        let label = &text[open + 2..];
        let end = label.find(|c: char| c == ']' || c == '[' || c.is_whitespace());
        match end {
            Some(end) if end > 0 && label[end..].starts_with(']') => {
                from = open + 2 + end + 1;
                marks.push(open..from);
            }
            _ => from = open + 2,
        }
    }
    marks
}

/// A paragraph that is one formula: `$$ … $$` on a single line. The rich
/// renderer typesets it; as editable prose it would stay LaTeX source.
fn display_math(body: &str) -> bool {
    let body = body.trim();
    body.len() > 4 && !body.contains('\n') && body.starts_with("$$") && body.ends_with("$$")
}

/// Whether a closed block shows something else than the words in `body`, such
/// as a picture, a formula, a table or a diagram.
pub(super) fn is_drawn(kind: &BlockKind, body: &str) -> bool {
    let first = body.trim_start().lines().next().unwrap_or_default();
    match kind {
        BlockKind::Table | BlockKind::ThematicBreak => true,
        BlockKind::Blockquote { callout: Some(_) } => true,
        BlockKind::Code => {
            let language = first.trim_start_matches(['`', '~']);
            let word = language.split_whitespace().next().unwrap_or_default();
            language.len() < first.len()
                && matches!(
                    word.to_lowercase().as_str(),
                    "mermaid" | "query" | "columns" | "base" | "dataview" | "dataviewjs"
                )
        }
        // Also a selection over several blocks.
        BlockKind::Other => first.starts_with("$$") || first.starts_with('<'),
        _ => first.starts_with("$$") || body.contains("!["),
    }
}

#[derive(Clone, Copy)]
pub(super) struct Drag {
    pub anchor: usize,
    pub head: usize,
    pub from_editor: bool,
}

impl Drag {
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

impl LiveView {
    fn clear_wiki_hover(&mut self, origin: usize, cx: &mut Context<Self>) {
        if self
            .hovered_wiki
            .as_ref()
            .is_some_and(|(id, _)| *id == origin)
        {
            if let Some((_, path)) = self.hovered_wiki.take() {
                let _ = self
                    .workspace
                    .update(cx, |ws, cx| ws.hide_peek(&PeekKind::Wikilink(path), cx));
            }
        }
    }

    pub(super) fn prose(
        &self,
        block: &LiveBlock,
        source: Source<'_>,
        context: &preview::PreviewCtx,
        size: f32,
        screen_reader: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Source {
            body,
            prepared,
            footnotes,
            mark,
        } = source;
        let mark = mark.filter(|_| screen_reader);
        if !matches!(block.kind, BlockKind::Paragraph | BlockKind::Heading(_))
            && !block.kind.is_list_item()
        {
            return None;
        }
        if matches!(block.kind, BlockKind::Paragraph) && display_math(body) {
            return None;
        }
        let style = preview::text_style(context, cx);
        let mut prose = Prose::parse(body, prepared, &style)?;
        // A fragment is parsed without the note's footnotes, so a reference
        // stays text. Colour the ones the note defines as the links they are.
        for mark in std::mem::take(&mut prose.footnotes) {
            let label = prose.text[mark.start + 2..mark.end - 1].to_lowercase();
            if footnotes.contains(&label) {
                let colour = HighlightStyle {
                    color: Some(style.link()),
                    ..Default::default()
                };
                prose.highlights.push((mark, colour));
            }
        }
        let origin = selection::body_start(block, body);
        let mut wiki = Vec::new();
        for (span, url) in &prose.links {
            // A highlight colour is blended over the text colour, so a
            // translucent one comes out pale, not dim. Fade the run instead.
            let (color, fade) = if let Some(target) = url.strip_prefix("wiki:") {
                let color = preview::semantic_color("info.background", Some(context), cx);
                if let Some(path) = context.wiki_path(target, cx) {
                    wiki.push((span.clone(), path));
                    (color, None)
                } else {
                    (color, Some(MISSING_FADE))
                }
            } else if url.starts_with("tag:") {
                let role = context.style.tag_token.as_deref().unwrap_or("link");
                (preview::semantic_color(role, Some(context), cx), None)
            } else {
                continue;
            };
            if let Some((_, style)) = prose
                .highlights
                .iter_mut()
                .find(|(r, h)| r == span && h.underline.is_some())
            {
                style.color = Some(color);
                style.fade_out = fade;
                style.underline = Some(link_underline(
                    color.opacity(fade.map_or(1., |fade| 1. - fade)),
                ));
            }
        }
        let done = matches!(block.kind, BlockKind::TaskItem { checked: true, .. });
        let mut selection = Vec::new();
        if let Some(drag) = self.drag {
            let range = drag.range();
            for (span, offset) in &prose.runs {
                let start = origin + offset;
                let left = range.start.saturating_sub(start).min(span.len());
                let right = range.end.saturating_sub(start).min(span.len());
                if left < right {
                    selection.push((
                        span.start + left..span.start + right,
                        HighlightStyle {
                            background_color: Some(style.selection()),
                            ..Default::default()
                        },
                    ));
                }
            }
        }
        let text = StyledText::new(prose.text.clone()).with_highlights(combine_highlights(
            std::mem::take(&mut prose.highlights),
            selection,
        ));
        let layout = text.layout().clone();
        let hover_layout = layout.clone();
        // The kit's text is a line of its own for a screen reader. In a heading
        // it would be the heading once more, and in a list the mark is part of it.
        let heading = matches!(block.kind, BlockKind::Heading(_));
        let text = if heading && screen_reader || mark.is_some() {
            text.into_any_element()
        } else {
            InteractiveText::new(("live-runs", block.range.start), text)
                .on_click(
                    prose.links.iter().map(|(span, _)| span.clone()).collect(),
                    |_, _, _| {},
                )
                .into_any_element()
        };
        let name = prose.text.clone();
        let prose = Rc::new(prose);
        let hit = move |point| {
            let (offset, link) = prose.hit(&layout, point);
            (origin + offset, link)
        };
        let down = hit.clone();
        let moving = hit.clone();
        let mut el = div()
            .id(("live-prose", block.range.start))
            .w_full()
            .whitespace_normal()
            // A done task steps back so the open ones stand out.
            .text_color(if done {
                style.muted_foreground()
            } else {
                style.foreground()
            })
            .text_size(px(size))
            .when_some(
                self.doc
                    .read(cx)
                    .resolved_style
                    .typography
                    .body_font
                    .clone(),
                |el, font| el.font_family(font),
            )
            .when_some(
                self.doc.read(cx).resolved_style.typography.line_height,
                |el, h| el.line_height(relative(h)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.clear_wiki_hover(origin, cx);
                    let (anchor, _) = down(ev.position);
                    this.drag = Some(Drag {
                        anchor,
                        head: anchor,
                        from_editor: false,
                    });
                    cx.stop_propagation();
                }),
            )
            .when(!wiki.is_empty(), |el| {
                el.on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                    let path = hover_layout
                        .index_for_position(ev.position)
                        .ok()
                        .and_then(|ix| {
                            wiki.iter()
                                .find(|(span, _)| span.contains(&ix))
                                .map(|(_, p)| p)
                        });
                    if let Some(path) = path.filter(|_| ev.pressed_button.is_none()) {
                        this.hovered_wiki = Some((origin, path.clone()));
                        let _ = this
                            .workspace
                            .update(cx, |ws, cx| ws.hover_live_link(path.clone(), ev, cx));
                    } else {
                        this.clear_wiki_hover(origin, cx);
                    }
                }))
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if !hovered {
                        this.clear_wiki_hover(origin, cx);
                    }
                }))
            })
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if ev.dragging() {
                    if let Some(drag) = &mut this.drag {
                        let (head, _) = moving(ev.position);
                        if head != drag.head {
                            drag.head = head;
                            cx.notify();
                        }
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseUpEvent, window, cx| {
                    let Some(drag) = this.drag.take() else { return };
                    let (head, link) = hit(ev.position);
                    cx.stop_propagation();
                    if let Some(link) = link.filter(|_| drag.anchor == head && !ev.modifiers.alt) {
                        if let Some(target) = link.strip_prefix("wiki:") {
                            let source = this.doc.read(cx).path.clone();
                            let _ = this.workspace.update(cx, |ws, cx| {
                                ws.open_wikilink_from(
                                    target,
                                    Some(&source),
                                    ev.modifiers.secondary(cx),
                                    window,
                                    cx,
                                );
                            });
                        } else {
                            Self::handle_link_click(this.workspace.clone(), link, window, cx);
                        }
                    } else {
                        this.select_document(drag.anchor, head, window, cx);
                    }
                }),
            );
        if let BlockKind::Heading(level) = block.kind {
            let scale =
                [1.8, 4. / 3., 17. / 15., 1., 14. / 15., 13. / 15.][level.clamp(1, 6) as usize - 1];
            el = el
                .role(Role::Heading)
                .aria_label(name)
                // Counted from zero, as each platform adds its own one.
                .aria_level(usize::from(level.clamp(1, 6)) - 1)
                .text_size(px(size * scale))
                .line_height(relative(if level == 1 { 1.25 } else { 1.35 }))
                .font_weight(FontWeight::SEMIBOLD)
                .when(level >= 6, |el| el.text_color(style.muted_foreground()))
                .refine_style(&style.heading(level));
        } else if let Some(mark) = mark {
            el = el.role(Role::Label).aria_value(format!("{mark} {name}"));
        }
        Some(el.child(text).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{display_math, footnote_marks, Prose, TextViewStyle};

    #[test]
    fn footnote_references_are_found_in_plain_text() {
        let text = "a footnote[^1] and [^long-name], not [^ ] or [^] or [^open";
        let marks: Vec<&str> = footnote_marks(text)
            .into_iter()
            .map(|mark| &text[mark])
            .collect();
        assert_eq!(marks, ["[^1]", "[^long-name]"]);
        assert!(footnote_marks("Øre [^é] done")
            .iter()
            .all(|mark| "Øre [^é] done".is_char_boundary(mark.start)));
    }

    #[test]
    fn one_line_formulas_go_to_the_rich_renderer() {
        assert!(display_math("$$ h(t) = A \\cos(\\omega t) $$"));
        assert!(display_math("  $$x$$  "));
        assert!(!display_math("$$$$"));
        assert!(!display_math("costs $$ and more"));
        assert!(!display_math("$x$"));
        assert!(!display_math("$$\nx\n$$"));
    }

    #[test]
    fn rewritten_links_skip_hidden_destinations_and_reference_labels() {
        for (body, prepared) in [
            (
                "[one](two.md)[two](x.md) [[Map]]",
                "[one](wiki:two)[two](wiki:x) [Map](wiki:Map)",
            ),
            (
                "[one][two][two](x.md) [[Map]]",
                "[one][two][two](wiki:x) [Map](wiki:Map)\n\n[two]: y.md",
            ),
            (
                "[**one**](<a two.md> \"two\")[two](x.md) [[Map]]",
                "[**one**](<wiki:a two> \"two\")[two](wiki:x) [Map](wiki:Map)",
            ),
        ] {
            let prose = Prose::parse(body, prepared, &TextViewStyle::default()).unwrap();
            assert_eq!(prose.text, "onetwo Map");
            let start = body.rfind("[two]").unwrap() + 1;
            assert_eq!(prose.offset(3, false), start, "{body}");
            assert_eq!(prose.offset(6, true), start + 3);
            assert_eq!(prose.offset(7, false), body.find("Map").unwrap());
        }
    }

    #[test]
    fn local_links_and_highlights_before_a_wiki_alias_keep_their_own_offsets() {
        let body = "[same](same.md) ==same== [[same|same]]";
        let prepared =
            r##"[same](wiki:same) <mark color="#ff000059">same</mark> [same](wiki:same)"##;
        let prose = Prose::parse(body, prepared, &TextViewStyle::default()).unwrap();
        assert_eq!(prose.text, "same same same");
        assert_eq!(prose.offset(0, false), 1);
        assert_eq!(prose.offset(5, false), body.find("==").unwrap() + 2);
        assert_eq!(prose.offset(10, false), body.rfind("same").unwrap());
    }

    #[test]
    fn wiki_aliases_and_repeated_words_map_past_hidden_targets() {
        let body = "See [[map path|map]] path";
        let prepared = "See [map](<wiki:map path>) path";
        let prose = Prose::parse(body, prepared, &TextViewStyle::default()).unwrap();
        assert_eq!(prose.offset(4, false), body.find("|map").unwrap() + 1);
        assert_eq!(prose.offset(8, false), body.rfind("path").unwrap());
    }

    #[test]
    fn positions_use_the_actual_occurrence_and_exclude_markers_and_destinations() {
        let body = "Å **same** [same][ref] e\u{301} 🐚";
        let prepared = format!("{body}\n\n[ref]: https://example.org");
        let prose = Prose::parse(body, &prepared, &TextViewStyle::default()).unwrap();
        assert_eq!(prose.text, "Å same same e\u{301} 🐚");
        let first = prose.text.find("same").unwrap();
        let second = prose.text.rfind("same").unwrap();
        assert_eq!(prose.offset(first, false), body.find("same").unwrap());
        assert_eq!(prose.offset(first + 4, true), body.find("** [").unwrap());
        assert_eq!(prose.offset(second, false), body.rfind("same").unwrap());
        assert_eq!(prose.offset(prose.text.len(), true), body.len());
        assert_eq!(prose.links[0].1.as_ref(), "https://example.org");
    }
}
