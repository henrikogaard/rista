//! Native Live Preview (WYSIWYG) Markdown editor for Rísta.
//!
//! Renders every block cleanly (true heading scale, interactive checkboxes,
//! bullets, numbered lists, callouts, editorial tables, images, Mermaid, LaTeX,
//! wikilinks, tags, highlights) and edits any block seamlessly in place without
//! raw Markdown boxes or `# ` / `- [ ] ` prefix clutter, syncing continuously
//! back to the canonical [`Document`] buffer.

use crate::accessibility::ActionExt;
use crate::app::Workspace;
use crate::document::Document;
use crate::line_ends::LineEnds;
use crate::preview;
use crate::sentence_focus::{Dimming, FocusLayer, Typewriter};
use crate::settings::NoteMetrics;
use crate::style_snippets::Typography;
use crate::typography::Flow;
use crate::workspace_design::TypeScale as _;
use gpui_kit::assets;
use gpui_kit::base::{ElementExt, StyledExt};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{
    self, Editor, EditorState, Input, InputEvent, InputState, TabSize, TextDecorationCollection,
};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use markdown::mdast;
use std::cell::Cell;
use std::collections::BTreeSet;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

mod caret;
mod keys;
mod prose;
mod sections;
pub(crate) use sections::ReadingPosition;
mod selection;

#[path = "live_find.rs"]
pub(crate) mod live_find;

/// Kind of WYSIWYG block in Live Preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heading(u8),
    Paragraph,
    BulletItem {
        indent: usize,
        marker: char,
    },
    OrderedItem {
        indent: usize,
        number: u64,
        sep: char,
    },
    TaskItem {
        indent: usize,
        marker: char,
        checked: bool,
    },
    Blockquote {
        callout: Option<String>,
    },
    Code,
    Table,
    ThematicBreak,
    Other,
}

impl BlockKind {
    pub fn is_list_item(&self) -> bool {
        matches!(
            self,
            BlockKind::BulletItem { .. }
                | BlockKind::OrderedItem { .. }
                | BlockKind::TaskItem { .. }
        )
    }

    pub fn indent(&self) -> usize {
        match self {
            BlockKind::BulletItem { indent, .. }
            | BlockKind::OrderedItem { indent, .. }
            | BlockKind::TaskItem { indent, .. } => *indent,
            _ => 0,
        }
    }

    /// The column an item's text starts at, as Preview's parser counts it.
    /// An item indented at least this far is nested in this one.
    pub fn content_column(&self) -> Option<usize> {
        let marker = match self {
            BlockKind::OrderedItem { number, .. } => number.to_string().len() + 2,
            kind if kind.is_list_item() => 2,
            _ => return None,
        };
        Some(self.indent() + marker)
    }

    pub fn with_indent(&self, next: usize) -> Self {
        match self {
            BlockKind::BulletItem { marker, .. } => BlockKind::BulletItem {
                indent: next,
                marker: *marker,
            },
            BlockKind::OrderedItem { number, sep, .. } => BlockKind::OrderedItem {
                indent: next,
                number: *number,
                sep: *sep,
            },
            BlockKind::TaskItem {
                marker, checked, ..
            } => BlockKind::TaskItem {
                indent: next,
                marker: *marker,
                checked: *checked,
            },
            other => other.clone(),
        }
    }
}

mod layout;

/// One WYSIWYG block mapped back to its exact byte span in the note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveBlock {
    pub kind: BlockKind,
    /// Exact UTF-8 byte range inside the full canonical note string.
    pub range: Range<usize>,
    /// 1-based starting line number in the full canonical note string.
    pub start_line: usize,
    /// Raw Markdown slice (`&raw[range]`).
    pub source: String,
}

/// Parsed Live Preview representation of a Markdown note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveDocument {
    pub frontmatter: Option<(Range<usize>, String)>,
    pub body_start: usize,
    pub blocks: Vec<LiveBlock>,
    /// Link/image reference definitions (`[id]: url`) collected across the note so
    /// individually rendered block fragments resolve reference links and images.
    pub reference_definitions: String,
    /// The footnotes the note defines, by lower-case label. A block rendered
    /// on its own cannot tell a reference from text in square brackets.
    pub footnotes: Vec<String>,
    /// The parser can't read the note. It is one block, and shown as it is.
    pub unread: bool,
    /// Where the block that the open text stands in ends, when more of it
    /// comes below that text. Nothing shows those lines.
    hidden_to: usize,
}

impl LiveDocument {
    /// Markdown reads text right below a list item as more of that item, also
    /// while the text is `open` in a block of its own. The item ends above it.
    fn end_above(&mut self, open: Option<&Range<usize>>) {
        let Some(open) = open.filter(|open| !open.is_empty()) else {
            return;
        };
        for block in &mut self.blocks {
            if block.range.start < open.start && open.start < block.range.end {
                if let Some(above) = block.source.get(..open.start - block.range.start) {
                    let below = open.end.saturating_sub(block.range.start);
                    let below = block.source.get(below..).unwrap_or_default();
                    if !below.trim().is_empty() {
                        self.hidden_to = block.range.end;
                    }
                    block.source = above.trim_end().to_string();
                    block.range.end = block.range.start + block.source.len();
                }
            }
        }
    }
}

/// A visible block index plus how many subsequent blocks are folded beneath it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleBlock {
    pub index: usize,
    pub collapsed_count: usize,
}

fn detect_callout_kind(source: &str) -> Option<String> {
    let first = source.lines().next()?.trim_start();
    let after_gt = first.strip_prefix('>')?.trim_start();
    let rest = after_gt.strip_prefix("[!")?;
    let end = rest.find(']')?;
    let kind = rest[..end].trim_end_matches(['+', '-']).to_lowercase();
    (!kind.is_empty() && kind.chars().all(|c| c.is_ascii_alphanumeric())).then_some(kind)
}

/// Parse a single Markdown list line prefix (`- [ ] `, `- `, `* `, `+ `, `1. `, `1) `).
/// Returns `(BlockKind, prefix_byte_len)`.
fn parse_list_line_prefix(line: &str) -> Option<(BlockKind, usize)> {
    let trimmed = line.trim_start_matches(' ');
    let indent = line.len() - trimmed.len();

    for marker in ['-', '*', '+'] {
        if let Some(after_bullet) = trimmed
            .strip_prefix(marker)
            .and_then(|s| s.strip_prefix(' '))
        {
            for (tag, checked) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
                if after_bullet.starts_with(tag) {
                    return Some((
                        BlockKind::TaskItem {
                            indent,
                            marker,
                            checked,
                        },
                        indent + 2 + tag.len(),
                    ));
                }
            }
            // Handle bare `- [ ]` / `- [x]` with no trailing space (empty task item).
            for (tag, checked) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
                if after_bullet == tag {
                    return Some((
                        BlockKind::TaskItem {
                            indent,
                            marker,
                            checked,
                        },
                        indent + 2 + tag.len(),
                    ));
                }
            }
            return Some((BlockKind::BulletItem { indent, marker }, indent + 2));
        }
        // Handle bare `-` / `*` / `+` on an empty bullet line.
        if trimmed.len() == 1 && trimmed.starts_with(marker) {
            return Some((BlockKind::BulletItem { indent, marker }, indent + 1));
        }
    }

    let digits_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len > 0 {
        let rest = &trimmed[digits_len..];
        for sep in ['.', ')'] {
            if let Some(after_sep) = rest.strip_prefix(sep) {
                if after_sep.starts_with(' ') {
                    if let Ok(number) = trimmed[..digits_len].parse::<u64>() {
                        return Some((
                            BlockKind::OrderedItem {
                                indent,
                                number,
                                sep,
                            },
                            indent + digits_len + 2,
                        ));
                    }
                } else if after_sep.is_empty() {
                    if let Ok(number) = trimmed[..digits_len].parse::<u64>() {
                        return Some((
                            BlockKind::OrderedItem {
                                indent,
                                number,
                                sep,
                            },
                            indent + digits_len + 1,
                        ));
                    }
                }
            }
        }
    }

    None
}

/// Split an `mdast::Node::List` span into individual WYSIWYG item blocks with exact byte offsets.
fn split_list_blocks(
    raw: &str,
    list_start: usize,
    list_end: usize,
    line_at: &mut impl FnMut(usize) -> usize,
) -> Vec<LiveBlock> {
    let slice = &raw[list_start..list_end];
    let mut items: Vec<(BlockKind, usize, usize)> = Vec::new();
    let mut rel = 0usize;

    for raw_line in slice.split_inclusive('\n') {
        let line_start = list_start + rel;
        let line_no_nl = raw_line.trim_end_matches(['\n', '\r']);
        let line_end = line_start + line_no_nl.len();
        rel += raw_line.len();

        if let Some((kind, _)) = parse_list_line_prefix(line_no_nl) {
            items.push((kind, line_start, line_end));
        } else if let Some(last) = items.last_mut() {
            if !line_no_nl.trim().is_empty() {
                last.2 = line_end;
            }
        }
    }

    if items.is_empty() {
        return vec![LiveBlock {
            kind: BlockKind::Paragraph,
            range: list_start..list_end,
            start_line: line_at(list_start),
            source: raw[list_start..list_end].to_string(),
        }];
    }

    items
        .into_iter()
        .filter(|(_, s, e)| s <= e && raw.is_char_boundary(*s) && raw.is_char_boundary(*e))
        .map(|(kind, s, e)| LiveBlock {
            kind,
            range: s..e,
            start_line: line_at(s),
            source: raw[s..e].to_string(),
        })
        .collect()
}

/// Parse a Markdown note into frontmatter + WYSIWYG blocks with exact byte offsets.
pub fn parse_live_document(raw: &str) -> LiveDocument {
    let (frontmatter, body_start) = match crate::properties::frontmatter_span(raw) {
        Some(span) => (
            Some((span.clone(), raw[span.clone()].to_string())),
            span.end,
        ),
        None => (None, 0),
    };
    let body = &raw[body_start..];
    let mut constructs = markdown::Constructs::gfm();
    constructs.frontmatter = false;
    let options = markdown::ParseOptions {
        constructs,
        ..markdown::ParseOptions::gfm()
    };

    let mut blocks = Vec::new();
    let mut reference_defs: Vec<&str> = Vec::new();
    let mut footnotes = Vec::new();
    // Blocks and list items arrive in source order. Count each newline once,
    // including frontmatter, instead of scanning every preceding byte per block.
    let mut newlines = raw.match_indices('\n').peekable();
    let mut line = 1;
    let mut line_at = |offset| {
        while newlines.next_if(|(pos, _)| *pos < offset).is_some() {
            line += 1;
        }
        line
    };
    let tree = crate::markdown_tree::to_mdast(body, &options);
    let unread = tree.is_err() && !body.trim().is_empty();
    if unread {
        let start = body_start + body.len() - body.trim_start().len();
        let source = body.trim().to_string();
        blocks.push(LiveBlock {
            kind: BlockKind::Paragraph,
            range: start..start + source.len(),
            start_line: line_at(start),
            source,
        });
    }
    if let Ok(mdast::Node::Root(root)) = tree {
        for child in root.children {
            let Some(pos) = child.position() else {
                continue;
            };
            let start = body_start + pos.start.offset;
            let end = (body_start + pos.end.offset).min(raw.len());
            if start >= end || !raw.is_char_boundary(start) || !raw.is_char_boundary(end) {
                continue;
            }
            if matches!(&child, mdast::Node::List(_)) {
                blocks.extend(split_list_blocks(raw, start, end, &mut line_at));
                continue;
            }
            if matches!(&child, mdast::Node::Definition(_)) {
                reference_defs.push(&raw[start..end]);
            }
            if let mdast::Node::FootnoteDefinition(note) = &child {
                footnotes.push(note.identifier.to_lowercase());
            }
            let source = raw[start..end].to_string();
            let kind = match &child {
                mdast::Node::Heading(h) => BlockKind::Heading(h.depth),
                mdast::Node::Paragraph(_) => BlockKind::Paragraph,
                mdast::Node::Blockquote(_) => BlockKind::Blockquote {
                    callout: detect_callout_kind(&source),
                },
                mdast::Node::Code(_) => BlockKind::Code,
                mdast::Node::Table(_) => BlockKind::Table,
                mdast::Node::ThematicBreak(_) => BlockKind::ThematicBreak,
                _ => BlockKind::Other,
            };
            blocks.push(LiveBlock {
                kind,
                range: start..end,
                start_line: line_at(start),
                source,
            });
        }
    }

    LiveDocument {
        frontmatter,
        body_start,
        blocks,
        reference_definitions: reference_defs.join("\n"),
        footnotes,
        unread,
        hidden_to: 0,
    }
}

/// How far the selection toolbar sits from the text it acts on: its own
/// height, which follows the size of a tool, and a small gap.
fn toolbar_lift(cx: &App) -> Pixels {
    crate::workspace_design::Metrics::get(cx).target + px(16.)
}

/// Append document-level reference definitions (`[id]: url`) to a standalone block
/// fragment so reference-style links (`[text][id]`) and images (`![alt][id]`) resolve.
pub fn with_reference_definitions(fragment: &str, defs: &str) -> String {
    if defs.is_empty() || !fragment.contains('[') {
        return fragment.to_string();
    }
    format!("{fragment}\n\n{defs}")
}

/// Extract clean editable heading text from either ATX (`## Title`, `## Title ##`)
/// or Setext (`Title\n=====`, `Sub\n-----`) heading source.
fn strip_heading_syntax(source: &str) -> String {
    let trimmed = source.trim_start();
    if trimmed.starts_with('#') {
        let after_hashes = trimmed.trim_start_matches('#');
        let body = after_hashes.strip_prefix(' ').unwrap_or(after_hashes);
        let trimmed_end = body.trim_end();
        let without_hashes = trimmed_end.trim_end_matches('#');
        if without_hashes.len() < trimmed_end.len()
            && (without_hashes.is_empty() || without_hashes.ends_with([' ', '\t']))
        {
            return without_hashes.trim_end().to_string();
        }
        return body.to_string();
    }
    let lines: Vec<&str> = source.lines().collect();
    if lines.len() >= 2 {
        let last = lines[lines.len() - 1].trim();
        let is_setext_underline = !last.is_empty()
            && (last.bytes().all(|b| b == b'=') || last.bytes().all(|b| b == b'-'));
        if is_setext_underline {
            return lines[..lines.len() - 1]
                .iter()
                .map(|line| line.trim())
                .collect::<Vec<_>>()
                .join(" ");
        }
    }
    source.to_string()
}

/// Strip block-level Markdown syntax prefixes (`# `, Setext underlines, `- [ ] `, `- `, `1. `, `> `)
/// so the user edits clean WYSIWYG text directly without seeing raw prefix syntax.
pub fn block_editable_body(kind: &BlockKind, source: &str) -> String {
    match kind {
        BlockKind::Heading(_) => strip_heading_syntax(source),
        BlockKind::BulletItem { .. }
        | BlockKind::OrderedItem { .. }
        | BlockKind::TaskItem { .. } => {
            let first_line = source.lines().next().unwrap_or("");
            if let Some((_, prefix_len)) = parse_list_line_prefix(first_line) {
                source.get(prefix_len..).unwrap_or("").to_string()
            } else {
                source.to_string()
            }
        }
        BlockKind::Blockquote { callout: None } => selection::quote_lines(source)
            .map(|(_, line)| line)
            .collect::<Vec<_>>()
            .join("\n"),
        _ => source.to_string(),
    }
}

/// Re-serialize clean WYSIWYG body text back into exact canonical Markdown for `kind`.
pub fn serialize_block_markdown(kind: &BlockKind, body: &str) -> String {
    match kind {
        BlockKind::Heading(level) => {
            let hashes = "#".repeat((*level).clamp(1, 6) as usize);
            if body.is_empty() {
                format!("{hashes} ")
            } else {
                format!("{hashes} {body}")
            }
        }
        BlockKind::BulletItem { indent, marker } => {
            format!("{}{} {}", " ".repeat(*indent), marker, body)
        }
        BlockKind::OrderedItem {
            indent,
            number,
            sep,
        } => {
            format!("{}{}{sep} {}", " ".repeat(*indent), number, body)
        }
        BlockKind::TaskItem {
            indent,
            marker,
            checked,
        } => {
            let box_ch = if *checked { 'x' } else { ' ' };
            format!("{}{} [{}] {}", " ".repeat(*indent), marker, box_ch, body)
        }
        BlockKind::Blockquote { callout: None } => {
            if body.is_empty() {
                "> ".to_string()
            } else {
                body.split('\n')
                    .map(|line| {
                        if line.is_empty() {
                            ">".to_string()
                        } else {
                            format!("> {line}")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
        _ => body.to_string(),
    }
}

/// Live Markdown block shortcuts while typing:
/// `# `..`###### ` -> Heading, `- ` / `* ` -> Bullet, `[] ` / `[ ] ` -> Task,
/// `1. ` -> Ordered list, `> ` -> Blockquote.
/// Returns `(new_kind, stripped_body)`.
pub fn detect_live_block_transform(kind: &BlockKind, body: &str) -> Option<(BlockKind, String)> {
    match kind {
        BlockKind::Paragraph => {
            // Headings `# ` .. `###### `
            let hashes = body.bytes().take_while(|&b| b == b'#').count();
            if (1..=6).contains(&hashes) && body.as_bytes().get(hashes) == Some(&b' ') {
                let rest = body[hashes + 1..].to_string();
                return Some((BlockKind::Heading(hashes as u8), rest));
            }
            // Quick task triggers `[] `, `[ ] `, `[x] `, `[X] `
            for (prefix, checked) in [
                ("[] ", false),
                ("[ ] ", false),
                ("[x] ", true),
                ("[X] ", true),
            ] {
                if let Some(rest) = body.strip_prefix(prefix) {
                    return Some((
                        BlockKind::TaskItem {
                            indent: 0,
                            marker: '-',
                            checked,
                        },
                        rest.to_string(),
                    ));
                }
            }
            // Standard list/task prefixes `- [ ] `, `- `, `* `, `+ `, `1. `
            if let Some((list_kind, prefix_len)) = parse_list_line_prefix(body) {
                if body.len() >= prefix_len && body[..prefix_len].ends_with(' ') {
                    return Some((list_kind, body[prefix_len..].to_string()));
                }
            }
            // Blockquote `> `
            if let Some(rest) = body.strip_prefix("> ") {
                return Some((BlockKind::Blockquote { callout: None }, rest.to_string()));
            }
            None
        }
        BlockKind::BulletItem { indent, marker } => {
            // Typing `[] ` or `[ ] ` inside a bullet upgrades it to a task item!
            for (prefix, checked) in [
                ("[] ", false),
                ("[ ] ", false),
                ("[x] ", true),
                ("[X] ", true),
            ] {
                if let Some(rest) = body.strip_prefix(prefix) {
                    return Some((
                        BlockKind::TaskItem {
                            indent: *indent,
                            marker: *marker,
                            checked,
                        },
                        rest.to_string(),
                    ));
                }
            }
            None
        }
        _ => None,
    }
}

/// The first block after what folds under block `at`. A heading takes its
/// section, and a list item takes the items nested in it.
pub(crate) fn fold_end(blocks: &[LiveBlock], at: usize) -> usize {
    let mut end = at + 1;
    if let BlockKind::Heading(level) = blocks[at].kind {
        while end < blocks.len() {
            if let BlockKind::Heading(next_level) = blocks[end].kind {
                if next_level <= level {
                    break;
                }
            }
            end += 1;
        }
    } else if let Some(content) = blocks[at].kind.content_column() {
        while end < blocks.len()
            && blocks[end].kind.is_list_item()
            && blocks[end].kind.indent() >= content
        {
            end += 1;
        }
    }
    end
}

/// Filter blocks through folded headings and list items while keeping any fold
/// containing `active_range` open so the user's cursor is never hidden.
pub fn visible_blocks(
    blocks: &[LiveBlock],
    folded_lines: &BTreeSet<usize>,
    active_range: Option<&Range<usize>>,
) -> Vec<VisibleBlock> {
    let mut out = Vec::with_capacity(blocks.len());
    let mut i = 0;
    while i < blocks.len() {
        let block = &blocks[i];
        if folded_lines.contains(&block.start_line) {
            let end = fold_end(blocks, i);
            let active_inside = end > i + 1
                && active_range.is_some_and(|act| {
                    let sec_start = blocks[i].range.end;
                    let sec_end = blocks[end - 1].range.end;
                    act.start >= sec_start && act.start <= sec_end
                });
            if !active_inside && end > i + 1 {
                out.push(VisibleBlock {
                    index: i,
                    collapsed_count: end - (i + 1),
                });
                i = end;
                continue;
            }
        }
        out.push(VisibleBlock {
            index: i,
            collapsed_count: 0,
        });
        i += 1;
    }
    out
}

/// Ordered visual rows in Live Preview derived purely from byte ranges in `raw`.
/// Because `Active` is matched strictly by byte span (`active_range`), a block can
/// never render twice or drift below/above its real position in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderSlot {
    Active {
        range: Range<usize>,
        kind: BlockKind,
    },
    Block {
        index: usize,
        collapsed_count: usize,
    },
    EmptyLine {
        offset: usize,
    },
}

fn emit_gap_empty_lines(
    raw: &str,
    gap_start: usize,
    gap_end: usize,
    normal_newlines: usize,
    out: &mut Vec<RenderSlot>,
) {
    let start = gap_start.min(raw.len());
    let end = gap_end.min(raw.len());
    if start >= end {
        return;
    }
    let slice = &raw[start..end];
    let nl_positions: Vec<usize> = slice
        .bytes()
        .enumerate()
        .filter_map(|(i, b)| (b == b'\n').then_some(start + i))
        .collect();
    if nl_positions.len() <= normal_newlines {
        return;
    }
    for &nl_pos in &nl_positions[normal_newlines..] {
        // Each extra blank line sits immediately before its terminating `\n`,
        // so clicking it activates that exact byte position.
        out.push(RenderSlot::EmptyLine { offset: nl_pos });
    }
}

/// Build the exact ordered list of visual rows (inactive blocks, clickable blank lines,
/// and at most one active editor slot) for `raw`.
pub fn build_render_slots(
    raw: &str,
    parsed: &LiveDocument,
    active_range: Option<&Range<usize>>,
    active_kind: Option<&BlockKind>,
    folded_lines: &BTreeSet<usize>,
) -> Vec<RenderSlot> {
    let visible = visible_blocks(&parsed.blocks, folded_lines, active_range);
    let active_norm = active_range.map(|r| {
        let s = r.start.min(raw.len());
        let e = r.end.min(raw.len()).max(s);
        s..e
    });
    let active_kind_owned = active_kind.cloned().unwrap_or(BlockKind::Paragraph);
    // Frontmatter ends with `---\n` (1 `\n` already inside the span); one extra `\n`
    // after it is the normal visual separator before the first body block.
    let leading_normal_nl = if parsed.frontmatter.is_some() { 1 } else { 0 };

    let mut out = Vec::with_capacity(visible.len() + 4);
    let mut prev_end = parsed.body_start.min(raw.len());
    let mut prev_was_list = false;
    let mut seen_any_block = false;
    let mut active_emitted = false;

    for vis in &visible {
        let block = &parsed.blocks[vis.index];
        // A collapsed section occupies one row. Consume its entire source
        // span before measuring blank lines between visible blocks.
        let visible_end = parsed.blocks[vis.index + vis.collapsed_count].range.end;
        let base_normal_nl = if !seen_any_block {
            leading_normal_nl
        } else if prev_was_list && block.kind.is_list_item() {
            1
        } else {
            2
        };

        if let Some(act) = active_norm.as_ref() {
            if !active_emitted {
                let is_empty_before_or_at = act.start == act.end && act.start <= block.range.start;
                let is_nonempty_before = act.start < act.end && act.end <= block.range.start;
                let overlaps = act.start < act.end
                    && act.start < block.range.end
                    && block.range.start < act.end;

                if is_empty_before_or_at || is_nonempty_before {
                    let left_normal = if !seen_any_block {
                        leading_normal_nl
                    } else if prev_was_list && active_kind_owned.is_list_item() {
                        1
                    } else {
                        2
                    };
                    emit_gap_empty_lines(raw, prev_end, act.start, left_normal, &mut out);
                    out.push(RenderSlot::Active {
                        range: act.clone(),
                        kind: active_kind_owned.clone(),
                    });
                    active_emitted = true;

                    let right_normal =
                        if active_kind_owned.is_list_item() && block.kind.is_list_item() {
                            1
                        } else {
                            2
                        };
                    let below = act.end.max(parsed.hidden_to);
                    emit_gap_empty_lines(raw, below, block.range.start, right_normal, &mut out);
                    out.push(RenderSlot::Block {
                        index: vis.index,
                        collapsed_count: vis.collapsed_count,
                    });
                    prev_end = visible_end;
                    prev_was_list = block.kind.is_list_item();
                    seen_any_block = true;
                    continue;
                }

                if overlaps {
                    emit_gap_empty_lines(
                        raw,
                        prev_end,
                        block.range.start,
                        base_normal_nl,
                        &mut out,
                    );
                    out.push(RenderSlot::Active {
                        range: act.clone(),
                        kind: active_kind_owned.clone(),
                    });
                    active_emitted = true;
                    prev_end = visible_end.max(act.end);
                    prev_was_list = active_kind_owned.is_list_item();
                    seen_any_block = true;
                    continue;
                }
            } else if act.start < act.end
                && act.start < block.range.end
                && block.range.start < act.end
            {
                // Skip any secondary parsed block already covered by the active range.
                prev_end = prev_end.max(block.range.end);
                continue;
            }
        }

        emit_gap_empty_lines(raw, prev_end, block.range.start, base_normal_nl, &mut out);
        out.push(RenderSlot::Block {
            index: vis.index,
            collapsed_count: vis.collapsed_count,
        });
        prev_end = visible_end;
        prev_was_list = block.kind.is_list_item();
        seen_any_block = true;
    }

    // Trailing gap / active block at EOF.
    let tail_left_normal = if !seen_any_block {
        leading_normal_nl
    } else if prev_was_list && active_kind_owned.is_list_item() {
        1
    } else {
        2
    };
    if let Some(act) = active_norm.as_ref() {
        if !active_emitted {
            emit_gap_empty_lines(raw, prev_end, act.start, tail_left_normal, &mut out);
            out.push(RenderSlot::Active {
                range: act.clone(),
                kind: active_kind_owned,
            });
            let below = act.end.max(parsed.hidden_to);
            emit_gap_empty_lines(raw, below, raw.len(), 2, &mut out);
            return out;
        }
    }
    emit_gap_empty_lines(raw, prev_end, raw.len(), 2, &mut out);
    out
}

/// Returns true when the first block is already an H1 heading matching the filename stem.
pub fn inline_title_duplicated(stem: &str, blocks: &[LiveBlock]) -> bool {
    let Some(first) = blocks.first() else {
        return false;
    };
    if first.kind != BlockKind::Heading(1) {
        return false;
    }
    let heading_text = block_editable_body(&first.kind, &first.source);
    heading_text.trim().eq_ignore_ascii_case(stem.trim())
}

/// Compute a merge of `blocks[idx]`'s body onto the end of `blocks[idx - 1]`.
/// Preserves the previous block's WYSIWYG kind and returns:
/// `(prev_kind, merged_editable_body, full_byte_range_in_raw, caret_offset_in_body)`.
pub fn merge_block_with_previous(
    raw: &str,
    blocks: &[LiveBlock],
    idx: usize,
) -> Option<(BlockKind, String, Range<usize>, usize)> {
    if idx == 0 || idx >= blocks.len() {
        return None;
    }
    let prev = &blocks[idx - 1];
    let curr = &blocks[idx];
    if matches!(
        prev.kind,
        BlockKind::Table | BlockKind::ThematicBreak | BlockKind::Code
    ) {
        return None;
    }
    let full_range = prev.range.start..curr.range.end;
    if full_range.end > raw.len() {
        return None;
    }
    let prev_body = block_editable_body(&prev.kind, &prev.source);
    let curr_body = block_editable_body(&curr.kind, &curr.source);
    let sep = if prev_body.is_empty()
        || curr_body.is_empty()
        || prev_body.ends_with(' ')
        || curr_body.starts_with(' ')
    {
        ""
    } else {
        " "
    };
    let caret = prev_body.len() + sep.len();
    let merged_body = format!("{prev_body}{sep}{curr_body}");
    Some((prev.kind.clone(), merged_body, full_range, caret))
}

/// Toggle inline Markdown delimiters (`**`, `*`, `~~`, `` ` ``, `==`) around `sel`.
pub fn toggle_wrap_selection(
    text: &str,
    sel: Range<usize>,
    marker: &str,
) -> (String, Range<usize>) {
    let mut start = sel.start.min(text.len());
    while start > 0 && !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = sel.end.min(text.len()).max(start);
    while end < text.len() && !text.is_char_boundary(end) {
        end += 1;
    }
    if start == end {
        if let Some((i, word)) = text
            .unicode_word_indices()
            .find(|(i, word)| *i <= start && start <= *i + word.len())
        {
            start = i;
            end = i + word.len();
        }
    }
    if text[start..end].contains('\n') {
        return selection::wrap_blocks(text, start..end, marker)
            .unwrap_or_else(|| (text.to_owned(), start..end));
    }
    if start != end {
        let Some(trimmed) = selection::trim_selection(text, start..end) else {
            return (text.to_owned(), start..end);
        };
        start = trimmed.start;
        end = trimmed.end;
    }
    let m = marker.len();
    if start >= m
        && end + m <= text.len()
        && text.get(start - m..start) == Some(marker)
        && text.get(end..end + m) == Some(marker)
    {
        let mut out = String::with_capacity(text.len() - 2 * m);
        out.push_str(&text[..start - m]);
        out.push_str(&text[start..end]);
        out.push_str(&text[end + m..]);
        return (out, (start - m)..(end - m));
    }
    let selected = &text[start..end];
    if selected.len() >= 2 * m && selected.starts_with(marker) && selected.ends_with(marker) {
        let inner = &selected[m..selected.len() - m];
        let mut out = String::with_capacity(text.len() - 2 * m);
        out.push_str(&text[..start]);
        out.push_str(inner);
        out.push_str(&text[end..]);
        return (out, start..(start + inner.len()));
    }
    let mut out = String::with_capacity(text.len() + 2 * m);
    out.push_str(&text[..start]);
    out.push_str(marker);
    out.push_str(selected);
    out.push_str(marker);
    out.push_str(&text[end..]);
    (out, (start + m)..(end + m))
}

/// WYSIWYG Live Preview view bound to one [`Document`].
pub struct LiveView {
    workspace: WeakEntity<Workspace>,
    doc: Entity<Document>,
    block_editor: Entity<EditorState>,
    /// The suggestions under the caret of `block_editor`.
    completion_menu: Entity<crate::completion_menu::CompletionMenu>,
    block_decorations: Option<TextDecorationCollection>,
    /// Only the column's width is used: images are resized in Preview.
    images: crate::image_resize::ImagePreview,
    focus_layer: FocusLayer,
    typewriter: Typewriter,
    searching: bool,
    /// Exact byte span in `Document::editor` currently being edited in `block_editor`.
    /// Empty (`start == end`) represents an active blank line/paragraph at `start`.
    active_range: Option<Range<usize>>,
    active_kind: Option<BlockKind>,
    /// Exact full document text last written by LiveView (eliminates GPUI deferred-event races).
    last_doc_text: String,
    /// The line endings of the note. Every text and place in this view is as
    /// if they are "\n".
    ends: LineEnds,
    /// Exact editable body text last programmatically loaded into `block_editor`.
    last_block_text: String,
    /// A block has been open for editing. The caret stays where it was put when
    /// the block closes, also before all text, which is where it is in a note
    /// nobody has clicked in.
    caret_placed: bool,
    /// The caret stood in a table when a cell of it was opened. Live has none
    /// then until it is put somewhere, and the source editor keeps its own.
    caret_given_up: bool,
    /// The keyboard was in a cell last, and the caret has not been put anywhere
    /// since.
    cell_left: bool,
    arrival: Option<keys::Arrival>,
    column: Option<keys::Column>,
    drag: Option<prose::Drag>,
    hovered_wiki: Option<(usize, PathBuf)>,
    // GPUI's public set_selected_range normalizes its endpoints. Retain the
    // moving edge when extending a backwards range across editors.
    reverse_selection: Option<Range<usize>>,
    title_input: Entity<InputState>,
    /// The title its open field began with.
    editing_title: Option<String>,
    find_reveal: Option<live_find::FindReveal>,
    folded_headings: BTreeSet<usize>,
    section: sections::Position,
    scroll: ScrollHandle,
    position: layout::SavedPosition,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for LiveView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl LiveView {
    #[cfg(feature = "perf-probe")]
    pub(crate) fn scroll_y(&self) -> Pixels {
        self.scroll.offset().y
    }

    #[cfg(test)]
    pub(crate) fn block_editor(&self) -> &Entity<EditorState> {
        &self.block_editor
    }

    pub(crate) fn title_input(&self) -> &Entity<InputState> {
        &self.title_input
    }

    pub fn new(
        workspace: WeakEntity<Workspace>,
        vault: Option<Entity<crate::vault::Vault>>,
        tab_size: usize,
        doc: Entity<Document>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (title, path, ends, initial_doc_text) = {
            let d = doc.read(cx);
            let note = d.editor.read(cx).value();
            let ends = LineEnds::of(&note);
            (
                d.title(),
                d.path.clone(),
                ends,
                ends.read(&note).into_owned(),
            )
        };
        let completion_title = Rc::new(std::cell::RefCell::new(title.clone()));
        let completion_path = Rc::new(std::cell::RefCell::new(path));
        let menu_slot = crate::slash::MenuSlot::default();
        let completions_menu = menu_slot.clone();

        // Plain-text EditorState (NO `.language("markdown")` tree-sitter code highlighting)
        // so active blocks look like clean proportional WYSIWYG prose with soft inline decorations.
        let block_editor = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .scroll_beyond_last_line(Some(0))
                .cursor_surrounding_lines(Some(0))
                .line_number(false)
                .soft_wrap(true)
                .folding(false)
                .searchable(false)
                .tab_size(TabSize {
                    tab_size,
                    hard_tabs: false,
                });
            state.lsp_mut().completion_provider =
                Some(Rc::new(crate::slash::VaultCompletions::new(
                    vault,
                    completion_title,
                    completion_path,
                    completions_menu,
                )));
            state
        });
        crate::pairs::follow(&block_editor, window, cx);
        // The block has "\n". Writing it to the note adds the note's own.
        let clean = ends.own().map(|_| "\n");
        block_editor.update(cx, |block, _| block.set_line_break(clean));
        let completion_menu = crate::completion_menu::CompletionMenu::new(
            block_editor.clone(),
            "live-editor",
            window,
            cx,
        );
        *menu_slot.borrow_mut() = Some(completion_menu.downgrade());

        let title_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Untitled");
            state.set_value(title, window, cx);
            state
        });

        let block_sub = cx.subscribe_in(
            &block_editor,
            window,
            |this, _editor, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.on_block_editor_change(window, cx),
                InputEvent::Blur => cx.notify(),
                _ => cx.notify(),
            },
        );

        let title_sub = cx.subscribe_in(
            &title_input,
            window,
            |this, _input, event: &InputEvent, window, cx| match event {
                // A name that is refused can be corrected in its field.
                InputEvent::PressEnter { .. } => {
                    if this.commit_inline_title(window, cx) {
                        this.activate_block_index(0, true, window, cx);
                    }
                }
                InputEvent::Blur => this.title_left(window, cx),
                _ => {}
            },
        );

        let selection_sub = cx.observe_in(&block_editor, window, |this, editor, window, cx| {
            if this.active_range.is_some()
                && editor.read(cx).value().as_ref() == this.last_block_text
            {
                this.sync_selection(cx);
                this.refresh_writing(window, cx);
            }
        });
        let doc_editor = doc.read(cx).editor.clone();
        let search_sub = cx.observe_in(&doc_editor, window, |this, editor, window, cx| {
            let searching = editor.read(cx).search_session().is_active();
            if this.searching != searching {
                this.searching = searching;
                this.refresh_writing(window, cx);
                cx.notify();
            }
        });
        let doc_sub = cx.subscribe_in(
            &doc_editor,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    // An undo can put the caret back in other text. This reads
                    // the whole note, so only when there is a caret to give back.
                    this.caret_given_up = this.caret_given_up && this.caret_beside_bars(cx);
                    this.follow_document(false, window, cx);
                }
                // Source and Split show the caret, so it is one again.
                InputEvent::Focus => this.caret_given_up = false,
                _ => {}
            },
        );
        // The source editor says nothing when a whole new text is loaded.
        let reload_sub = cx.subscribe_in(&doc, window, |this, _, event, window, cx| {
            if let crate::document::DocumentEvent::Reloaded { from_top } = event {
                this.follow_document(*from_top, window, cx);
            }
        });
        let name_sub = cx.observe_in(&doc, window, |this, _, window, cx| {
            this.follow_name(window, cx);
        });

        let images = crate::image_resize::ImagePreview::new(doc.downgrade(), "", 0, Vec::new());
        Self {
            workspace,
            doc,
            block_editor,
            completion_menu,
            block_decorations: None,
            images,
            focus_layer: Default::default(),
            typewriter: Default::default(),
            searching: false,
            active_range: None,
            active_kind: None,
            last_doc_text: initial_doc_text,
            ends,
            last_block_text: String::new(),
            caret_placed: false,
            caret_given_up: false,
            cell_left: false,
            arrival: None,
            column: None,
            drag: None,
            hovered_wiki: None,
            reverse_selection: None,
            title_input,
            editing_title: None,
            find_reveal: None,
            folded_headings: BTreeSet::new(),
            section: Default::default(),
            scroll: ScrollHandle::new(),
            position: Default::default(),
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![
                block_sub,
                title_sub,
                doc_sub,
                reload_sub,
                name_sub,
                selection_sub,
                search_sub,
            ],
        }
    }

    fn notify_selection(&self, cx: &mut Context<Self>) {
        self.doc.update(cx, |_, cx| {
            cx.emit(crate::document::DocumentEvent::Selection)
        });
    }

    pub(crate) fn selection_stats(&self, cx: &App) -> Option<(usize, usize)> {
        if self.editing_title.is_some() {
            return None;
        }
        let range = self.document_selection(cx)?;
        let selected = self.last_doc_text.get(range)?;
        (!selected.is_empty()).then(|| crate::writing::word_stats(selected))
    }

    /// The note's text is not what this view last read: find the block being
    /// edited again, because its place in the text may have moved. `from_top`
    /// says that the caret stood before all text until now.
    fn follow_document(&mut self, from_top: bool, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.doc.read(cx).editor.clone();
        self.ends = LineEnds::of(&editor.read(cx).value());
        let clean = self.ends.own().map(|_| "\n");
        self.block_editor
            .update(cx, |block, _| block.set_line_break(clean));
        let current = self.note(cx);
        if current == self.last_doc_text {
            // This view wrote it. Stay in the block.
            return;
        }
        self.update_document_text(current);
        // Nobody has put the caret anywhere yet, so there is no place to keep.
        let in_source = editor.read(cx).focus_handle(cx).is_focused(window);
        let untouched = !in_source
            && !self.caret_placed
            && (from_top || self.is_untouched(cx))
            // Source and Split show the caret, and write there.
            && !(self.workspace.upgrade())
                .is_some_and(|ws| ws.read(cx).shows_source(&self.doc));
        if untouched && !self.caret_given_up {
            editor.update(cx, |editor, cx| {
                if editor.selected_range() != (0..0) {
                    editor.set_selected_range(0..0, cx);
                }
            });
        }
        let focused = self
            .block_editor
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
            || self.focus_handle.is_focused(window);
        self.active_range = None;
        self.active_kind = None;
        self.drag = None;
        self.completion_menu.update(cx, |menu, cx| {
            menu.dismiss(cx);
        });
        if focused && !untouched {
            let selection = self.note_selection(cx);
            self.select_document(selection.start, selection.end, window, cx);
        }
        cx.notify();
    }

    /// The note, with "\n" for every line break.
    fn note(&self, cx: &App) -> String {
        let note = self.doc.read(cx).editor.read(cx).value();
        self.ends.read(&note).into_owned()
    }

    /// What is selected in the source editor, as places in `note`.
    fn note_selection(&self, cx: &App) -> Range<usize> {
        let editor = self.doc.read(cx).editor.read(cx);
        self.ends
            .range_read(&editor.value(), &editor.selected_range())
    }

    /// Replace `range` inside the canonical `Document::editor` and snapshot the resulting
    /// text in `self.last_doc_text` so GPUI's queued `InputEvent::Change` never kicks the
    /// user out of the active WYSIWYG block.
    fn write_doc_range(
        &mut self,
        range: Range<usize>,
        replacement: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Range<usize> {
        let new_range = range.start..range.start + replacement.len();
        debug_assert_eq!(
            self.note(cx),
            self.last_doc_text,
            "a range of an older text would overwrite something else"
        );
        let range = self.ends.range_in_note(&self.last_doc_text, &range);
        self.doc.update(cx, |doc, cx| {
            doc.replace_live_range(range, &replacement, window, cx);
        });
        self.update_document_text(self.note(cx));
        self.reverse_selection = None;
        cx.defer_in(window, |this, _, cx| {
            this.sync_selection(cx);
            this.doc.update(cx, |doc, cx| doc.finish_projected_edit(cx));
        });
        new_range
    }

    /// Programmatically load clean editable body text into `block_editor` without triggering
    /// a redundant echo back to `Document::editor`.
    fn load_block_editor(
        &mut self,
        body: String,
        caret: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caret = caret.min(body.len());
        self.caret_placed = true;
        self.caret_given_up = false;
        self.cell_left = false;
        self.last_block_text = body.clone();
        self.block_editor.update(cx, |ed, cx| {
            ed.set_value(body, window, cx);
            ed.set_selected_range(caret..caret, cx);
            ed.focus(window, cx);
        });
        self.refresh_block_decorations(cx);
    }

    /// Live edits use a separate editor for the active block. The source
    /// editor's selection can still describe a previous edit or pane.
    pub(crate) fn selected_block_text(&self, cx: &App) -> Option<String> {
        self.active_range.as_ref()?;
        let editor = self.block_editor.read(cx);
        let range = editor.selected_range();
        if range.is_empty() {
            return None;
        }
        editor.value().as_ref().get(range).map(str::to_owned)
    }

    pub fn focus_block_for_line(
        &mut self,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self.note(cx);
        let parsed = parse_live_document(&raw);
        if parsed.blocks.is_empty() {
            return;
        }
        let target = parsed
            .blocks
            .iter()
            .enumerate()
            .rfind(|(_, b)| b.start_line <= line)
            .map(|(ix, _)| ix)
            .unwrap_or(0);
        sections::unfold_path(&parsed.blocks, target, &mut self.folded_headings);
        self.section.line = line;
        self.section.reveal = true;
        self.activate_block_index(target, true, window, cx);
        self.sync_selection(cx);
    }

    /// The caret as a place in the source editor.
    pub(crate) fn prose_caret(&self, window: &mut Window, cx: &mut App) -> Option<usize> {
        if !self
            .block_editor
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
            || self
                .block_editor
                .update(cx, |ed, cx| ed.marked_text_range(window, cx).is_some())
        {
            return None;
        }
        let selection = self.document_selection(cx)?;
        selection.is_empty().then(|| {
            self.ends
                .place_in_note(&self.last_doc_text, selection.start)
        })
    }

    /// No block is open for editing and no caret has been placed yet, or it was
    /// given up.
    pub(crate) fn is_untouched(&self, cx: &App) -> bool {
        let editor = self.doc.read(cx).editor.read(cx);
        let placed = self.caret_placed || editor.selected_range() != (0..0);
        self.caret_given_up || !placed && editor.text().len() > 0
    }

    /// A cell of the table with its heading on `line` opens. The table, and the
    /// quote it is in, is text while the caret is in it, so a caret there is
    /// given up. The note has none then, as before the first click in it.
    pub(crate) fn give_up_caret_in_table(&mut self, line: usize, cx: &mut Context<Self>) {
        self.cell_left = true;
        let note = self.note(cx);
        let heading: usize = note.split_inclusive('\n').take(line).map(str::len).sum();
        let open = selection::project(&note, self.note_selection(cx));
        if open.is_some_and(|block| block.span.contains(&heading.saturating_sub(1))) {
            self.caret_placed = false;
            self.caret_given_up = true;
        }
    }

    /// The caret was in a table when a cell of it was opened, and has no other
    /// place yet. The table is drawn, so nothing shows where the caret is.
    pub(crate) fn has_given_up_caret(&self) -> bool {
        self.caret_given_up
    }

    /// The caret goes to another place, as with a link to a heading.
    pub(crate) fn place_caret(&mut self) {
        self.caret_given_up = false;
        self.cell_left = false;
    }

    /// Whether the caret can be in a table still, also one in a quote.
    fn caret_beside_bars(&self, cx: &App) -> bool {
        use BlockKind::{Blockquote, Other, Paragraph, Table};
        let open = selection::project(&self.note(cx), self.note_selection(cx));
        open.is_some_and(|block| match block.kind {
            Table | Blockquote { .. } | Other => block.body.contains('|'),
            // A table with `[[a|b]]` in its heading is one only when drawn.
            Paragraph => block.body.lines().any(crate::table_edit::is_rules),
            _ => false,
        })
    }

    pub fn focus_active_or_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sel = self.note_selection(cx);
        let has_caret = !self.caret_given_up && (sel != (0..0) || self.caret_placed);
        if has_caret && self.document_selection(cx) != Some(sel.clone()) {
            self.select_document(sel.start, sel.end, window, cx);
        } else if self.active_range.is_some() {
            self.block_editor.update(cx, |ed, cx| ed.focus(window, cx));
        } else if self.doc.read(cx).editor.read(cx).text().len() == 0 {
            self.activate_empty_line(0, window, cx);
        } else {
            self.focus_handle.focus(window, cx);
        }
    }

    pub(crate) fn scroll_handle(&self) -> ScrollHandle {
        self.scroll.clone()
    }

    pub(crate) fn writing_modes_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.doc.read(cx).typewriter_mode {
            self.typewriter.reset();
        }
        self.refresh_writing(window, cx);
        cx.notify();
    }

    fn dimming(&self, cx: &App) -> Option<Dimming> {
        self.doc
            .read(cx)
            .dimming
            .filter(|_| self.active_range.is_some() && !self.searching)
    }

    fn refresh_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dimming = self.dimming(cx);
        self.focus_layer.update(&self.block_editor, dimming, cx);
        if self.doc.read(cx).typewriter_mode
            && !self.searching
            && self.active_range.is_some()
            && self.drag.is_none()
            && self
                .block_editor
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            && self
                .typewriter
                .follow(&self.block_editor, Some(&self.scroll), cx)
        {
            cx.notify();
        }
    }

    /// The active block has the theme's colours in its editor, as the note does.
    pub(crate) fn retheme(&mut self, cx: &mut Context<Self>) {
        self.refresh_block_decorations(cx);
        cx.notify();
    }

    fn refresh_block_decorations(&mut self, cx: &mut Context<Self>) {
        self.focus_layer.invalidate();
        let dimming = self.dimming(cx);
        self.focus_layer.update(&self.block_editor, dimming, cx);
        if matches!(self.active_kind, Some(BlockKind::Code)) {
            if let Some(collection) = &self.block_decorations {
                collection.set(Vec::new(), cx);
            }
            return;
        }
        let items = self.block_editor.update(cx, |state, cx| {
            let text = state.value().to_string();
            let caret = state.cursor();
            crate::decorations::markdown_decorations_with_caret(&text, cx.theme(), Some(caret))
        });
        match &self.block_decorations {
            Some(collection) => collection.set(items, cx),
            None => {
                let collection = self.block_editor.update(cx, |state, cx| {
                    state.create_decorations_collection(items, cx)
                });
                self.block_decorations = Some(collection);
            }
        }
    }

    pub(crate) fn perform_undo(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.queue_history(false, cx);
    }

    pub(crate) fn perform_redo(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.queue_history(true, cx);
    }

    fn queue_history(&self, redo: bool, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        let doc = self.doc.clone();
        cx.defer(move |cx| {
            let _ = workspace.update(cx, |ws, cx| ws.queue_preview_history_pub(doc, redo, cx));
        });
    }

    fn activate_block_index(
        &mut self,
        idx: usize,
        caret_at_start: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self.note(cx);
        let parsed = parse_live_document(&raw);
        let Some(block) = parsed.blocks.get(idx) else {
            return;
        };
        let body = block_editable_body(&block.kind, &block.source);
        let caret = if caret_at_start { 0 } else { body.len() };
        let caret = caret::safe(block, &body, caret);
        self.active_range = Some(block.range.clone());
        self.active_kind = Some(block.kind.clone());
        self.load_block_editor(body, caret, window, cx);
        cx.notify();
    }

    /// A block as a screen reader has it: a button that opens its text.
    pub(crate) fn name_block(
        row: Stateful<Div>,
        name: String,
        block_ix: usize,
        live: Entity<Self>,
    ) -> Stateful<Div> {
        row.role(Role::Button)
            .aria_label(name)
            // GPUI normally clicks the center of a control, where a link or a
            // row of a database can be.
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                live.update(cx, |live, cx| {
                    live.activate_block_index(block_ix, false, window, cx)
                });
            })
    }

    fn activate_empty_line(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let pos = offset.min(self.note(cx).len());
        self.active_range = Some(pos..pos);
        self.active_kind = Some(BlockKind::Paragraph);
        self.load_block_editor(String::new(), 0, window, cx);
        cx.notify();
    }

    fn deactivate_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.active_range = None;
        self.active_kind = None;
        self.notify_selection(cx);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// Folds what starts on this line, or shows it again, and says whether it
    /// is folded now. The open block closes, but `button` keeps the keyboard.
    fn toggle_fold(
        &mut self,
        line: usize,
        button: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        cx.notify();
        if self.folded_headings.remove(&line) {
            return false;
        }
        self.folded_headings.insert(line);
        let on_button = button.is_focused(window);
        self.deactivate_block(window, cx);
        if on_button {
            button.focus(window, cx);
        }
        true
    }

    fn on_block_editor_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(range) = self.active_range.clone() else {
            return;
        };
        let Some(mut kind) = self.active_kind.clone() else {
            return;
        };
        let (mut body, new_caret) = {
            let ed = self.block_editor.read(cx);
            (ed.value().to_string(), ed.cursor())
        };
        if body == self.last_block_text {
            return;
        }
        if kind == BlockKind::Other {
            let start = range.start;
            self.write_doc_range(range, body, window, cx);
            self.select_document(start + new_caret, start + new_caret, window, cx);
            return;
        }

        let old_body = self.last_block_text.clone();
        let old_kind = kind.clone();
        // Live WYSIWYG block shortcut transforms (`# `, `- `, `[ ] `, `1. `, `> `):
        if let Some((next_kind, stripped_body)) = detect_live_block_transform(&kind, &body) {
            kind = next_kind;
            body = stripped_body;
            self.active_kind = Some(kind.clone());
            self.load_block_editor(body.clone(), body.len(), window, cx);
        } else {
            self.last_block_text = body.clone();
        }

        // Horizontal rule shortcut (`--- ` on a paragraph):
        if kind == BlockKind::Paragraph && body == "--- " {
            let raw = self.note(cx);
            let after_slice = &raw[range.end.min(raw.len())..];
            let trailing = if after_slice.starts_with('\n')
                && !after_slice.starts_with("\n\n")
                && after_slice.len() > 1
            {
                "\n"
            } else {
                ""
            };
            let new_range = self.write_doc_range(range, format!("---\n\n{trailing}"), window, cx);
            let next_start = new_range.start + 5;
            self.active_range = Some(next_start..next_start);
            self.active_kind = Some(BlockKind::Paragraph);
            self.load_block_editor(String::new(), 0, window, cx);
            cx.notify();
            return;
        }

        // Preserve original task case, setext underlines and optional closing
        // hashes when only the literal body changed.
        let serialized =
            if kind == old_kind && (kind.is_list_item() || matches!(kind, BlockKind::Heading(_))) {
                selection::replace_body(&kind, &self.last_doc_text[range.clone()], &old_body, &body)
            } else {
                serialize_block_markdown(&kind, &body)
            };
        // When typing the first character onto a previously empty line that is followed
        // by a single `\n` before another block, insert an extra `\n` after it so the
        // new block stays cleanly separated instead of merging into the next block.
        let needs_trailing_sep = if range.start == range.end && !serialized.is_empty() {
            let raw = self.note(cx);
            let after_slice = &raw[range.end.min(raw.len())..];
            after_slice.starts_with('\n')
                && !after_slice.starts_with("\n\n")
                && after_slice.len() > 1
        } else {
            false
        };
        let to_write = if needs_trailing_sep {
            format!("{serialized}\n")
        } else {
            serialized.clone()
        };
        let lead = if range.is_empty()
            && crate::properties::ends_properties(&self.last_doc_text, range.start)
        {
            "\n"
        } else {
            ""
        };
        let written = self.write_doc_range(range, format!("{lead}{to_write}"), window, cx);
        let start = written.start + lead.len();
        self.active_range = Some(start..start + serialized.len());
        self.refresh_block_decorations(cx);
        cx.notify();
    }

    fn append_and_focus_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.note(cx);
        let parsed = parse_live_document(&raw);
        if parsed.blocks.is_empty() && raw[parsed.body_start.min(raw.len())..].trim().is_empty() {
            let pos = raw.len();
            self.active_range = Some(pos..pos);
            self.active_kind = Some(BlockKind::Paragraph);
            self.load_block_editor(String::new(), 0, window, cx);
            cx.notify();
            return;
        }
        let suffix = if raw.ends_with("\n\n") {
            ""
        } else if raw.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        let insert_at = raw.len();
        if !suffix.is_empty() {
            self.write_doc_range(insert_at..insert_at, suffix.to_string(), window, cx);
        }
        let start = insert_at + suffix.len();
        self.active_range = Some(start..start);
        self.active_kind = Some(BlockKind::Paragraph);
        self.load_block_editor(String::new(), 0, window, cx);
        cx.notify();
    }

    /// With an empty line above and below, or Markdown reads the text there as
    /// part of the paragraph.
    fn unwrap_to_paragraph(
        &mut self,
        range: Range<usize>,
        body: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self.note(cx);
        let before_slice = &raw[..range.start.min(raw.len())];
        let after_slice = &raw[range.end.min(raw.len())..];
        // Nothing at the top of the note can take the text in.
        let top = parse_live_document(&raw).body_start;
        let needs_leading_nl = before_slice.ends_with('\n')
            && !before_slice.ends_with("\n\n")
            && before_slice
                .get(top..)
                .is_some_and(|above| !above.trim().is_empty());
        let needs_trailing_nl = after_slice.starts_with('\n')
            && !after_slice.starts_with("\n\n")
            && after_slice.len() > 1;
        let mut replacement = String::new();
        if needs_leading_nl {
            replacement.push('\n');
        }
        let body_offset = replacement.len();
        replacement.push_str(&body);
        if needs_trailing_nl {
            replacement.push('\n');
        }
        let written = self.write_doc_range(range, replacement, window, cx);
        let body_start = written.start + body_offset;
        let body_end = body_start + body.len();
        self.active_kind = Some(BlockKind::Paragraph);
        self.active_range = Some(body_start..body_end);
        self.load_block_editor(body, 0, window, cx);
        cx.notify();
    }

    pub(crate) fn active_task_line(&self, cx: &App) -> Option<usize> {
        if !matches!(self.active_kind, Some(BlockKind::TaskItem { .. })) {
            return None;
        }
        let start = self.active_range.as_ref()?.start;
        let value = self.note(cx);
        Some(value.get(..start)?.bytes().filter(|&b| b == b'\n').count() + 1)
    }

    fn toggle_active_task_checkbox(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(BlockKind::TaskItem {
            indent,
            marker,
            checked,
        }) = self.active_kind.clone()
        else {
            return;
        };
        let Some(range) = self.active_range.clone() else {
            return;
        };
        // A plan is read by the note itself: a repeating task moves on, and
        // a line in Tasks notation records the day it was done.
        let planned = {
            let value = self.block_editor.read(cx).value();
            let row = value.lines().next().unwrap_or_default();
            (!checked && value.contains("@due(")) || crate::task_plan::tasks_format(row)
        };
        if planned {
            if let Some(line) = self.active_task_line(cx) {
                // The canonical editor records one change. Its subscription
                // also adds the discrete Live undo snapshot.
                let toggled = self
                    .doc
                    .update(cx, |doc, cx| doc.toggle_task(line, window, cx));
                if !toggled {
                    let (workspace, doc) = (self.workspace.clone(), self.doc.clone());
                    window.defer(cx, move |_, cx| {
                        let _ = workspace.update(cx, |ws, cx| {
                            ws.explain_stuck_task(&doc, line, cx);
                        });
                    });
                }
                return;
            }
        }
        let next_kind = BlockKind::TaskItem {
            indent,
            marker,
            checked: !checked,
        };
        let body = self.block_editor.read(cx).value().to_string();
        let serialized = serialize_block_markdown(&next_kind, &body);
        let new_range = self.write_doc_range(range, serialized, window, cx);
        self.active_kind = Some(next_kind);
        self.active_range = Some(new_range);
        cx.notify();
    }

    fn handle_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(kind) = self.active_kind.clone() else {
            return false;
        };
        // Code blocks & raw tables keep native Enter for normal multi-line editing.
        if matches!(kind, BlockKind::Code | BlockKind::Table) {
            return false;
        }
        let Some(range) = self.active_range.clone() else {
            return false;
        };
        let (body, sel) = {
            let ed = self.block_editor.read(cx);
            (ed.value().to_string(), ed.selected_range())
        };
        let before = body[..sel.start.min(body.len())].to_string();
        let after = body[sel.end.min(body.len())..].to_string();

        // List / Task items:
        // - Empty item -> exit the list cleanly into a plain Paragraph in place,
        //   keeping blank-line separation from neighboring list items.
        // - Non-empty item -> split into the next matching list item on the next line.
        if kind.is_list_item() {
            if body.trim().is_empty() {
                self.unwrap_to_paragraph(range, String::new(), window, cx);
                return true;
            }
            let next_kind = match &kind {
                BlockKind::BulletItem { indent, marker } => BlockKind::BulletItem {
                    indent: *indent,
                    marker: *marker,
                },
                BlockKind::TaskItem { indent, marker, .. } => BlockKind::TaskItem {
                    indent: *indent,
                    marker: *marker,
                    checked: false,
                },
                BlockKind::OrderedItem {
                    indent,
                    number,
                    sep,
                } => BlockKind::OrderedItem {
                    indent: *indent,
                    number: number + 1,
                    sep: *sep,
                },
                _ => BlockKind::Paragraph,
            };
            let first_md = serialize_block_markdown(&kind, &before);
            let second_md = serialize_block_markdown(&next_kind, &after);
            let combined = format!("{first_md}\n{second_md}");
            let written = self.write_doc_range(range, combined, window, cx);
            let next_start = written.start + first_md.len() + 1;
            let next_end = written.end;
            self.active_range = Some(next_start..next_end);
            self.active_kind = Some(next_kind);
            self.load_block_editor(after, 0, window, cx);
            cx.notify();
            return true;
        }

        // Plain blockquote: Enter on an empty trailing line exits to a Paragraph below;
        // otherwise keep writing inside the quote.
        if matches!(kind, BlockKind::Blockquote { callout: None }) {
            if before.ends_with('\n') && after.is_empty() {
                let kept = before.trim_end_matches('\n');
                let first_md = serialize_block_markdown(&kind, kept);
                let combined = format!("{first_md}\n\n");
                let written = self.write_doc_range(range, combined, window, cx);
                self.active_range = Some(written.end..written.end);
                self.active_kind = Some(BlockKind::Paragraph);
                self.load_block_editor(String::new(), 0, window, cx);
                cx.notify();
                return true;
            }
            return false;
        }

        // Callouts keep multi-line editing inside the callout unless double-Enter at end.
        if matches!(kind, BlockKind::Blockquote { callout: Some(_) }) {
            if before.ends_with('\n') && after.is_empty() {
                let kept = before.trim_end_matches('\n');
                let combined = format!("{kept}\n\n");
                let written = self.write_doc_range(range, combined, window, cx);
                self.active_range = Some(written.end..written.end);
                self.active_kind = Some(BlockKind::Paragraph);
                self.load_block_editor(String::new(), 0, window, cx);
                cx.notify();
                return true;
            }
            return false;
        }

        // Empty Paragraph: insert a single newline so every Enter visibly creates one
        // new blank line and moves the cursor down by one line without ever drifting.
        if kind == BlockKind::Paragraph && body.is_empty() {
            let written = self.write_doc_range(range, "\n".to_string(), window, cx);
            self.active_range = Some(written.end..written.end);
            self.active_kind = Some(BlockKind::Paragraph);
            self.load_block_editor(String::new(), 0, window, cx);
            cx.notify();
            return true;
        }

        // Pressing Enter at column 0 of a non-empty Paragraph pushes it down by 1 blank line.
        if kind == BlockKind::Paragraph && before.is_empty() && !after.is_empty() {
            let written =
                self.write_doc_range(range.start..range.start, "\n".to_string(), window, cx);
            let shift = written.len();
            self.active_range = Some((range.start + shift)..(range.end + shift));
            self.active_kind = Some(BlockKind::Paragraph);
            self.load_block_editor(after, 0, window, cx);
            cx.notify();
            return true;
        }

        // Heading or non-empty Paragraph: split cleanly into a new Paragraph block below
        // while keeping clean `\n\n` separation from any following block.
        let raw = self.note(cx);
        let after_slice = &raw[range.end.min(raw.len())..];
        let trailing_nl = if after_slice.is_empty() || after_slice.starts_with("\n\n") {
            ""
        } else if after_slice.starts_with('\n') {
            if after_slice.len() > 1 {
                "\n"
            } else {
                ""
            }
        } else {
            "\n\n"
        };
        let first_md = serialize_block_markdown(&kind, &before);
        let after_clean = if matches!(kind, BlockKind::Heading(_)) {
            after.trim_start().to_string()
        } else {
            after
        };
        let combined = format!("{first_md}\n\n{after_clean}{trailing_nl}");
        let written = self.write_doc_range(range, combined, window, cx);
        let next_start = written.start + first_md.len() + 2;
        let next_end = next_start + after_clean.len();
        self.active_range = Some(next_start..next_end);
        self.active_kind = Some(BlockKind::Paragraph);
        self.load_block_editor(after_clean, 0, window, cx);
        cx.notify();
        true
    }

    fn handle_backspace(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let sel = self.block_editor.read(cx).selected_range();
        if !sel.is_empty() || sel.start != 0 {
            return false;
        }
        let Some(kind) = self.active_kind.clone() else {
            return false;
        };
        let Some(range) = self.active_range.clone() else {
            return false;
        };

        // 1. Backspace at column 0 of a Heading, List/Task item, or plain Quote unwraps
        // its block type into a plain Paragraph while keeping all text intact!
        if kind.is_list_item()
            || matches!(
                kind,
                BlockKind::Heading(_) | BlockKind::Blockquote { callout: None }
            )
        {
            let body = self.block_editor.read(cx).value().to_string();
            self.unwrap_to_paragraph(range, body, window, cx);
            return true;
        }

        // 2. Paragraph at column 0: pull up through extra blank lines first, then merge
        // cleanly onto the previous block!
        let raw = self.note(cx);
        let parsed = parse_live_document(&raw);
        let start = range.start.min(raw.len());
        let end = range.end.min(raw.len()).max(start);

        // Markdown reads text right below a list item as more of that item. The
        // text goes up to the end of the line above, and the whole item opens.
        let part = |b: &LiveBlock| b.range.start < start && start < b.range.end;
        if start < end && raw[..start].ends_with('\n') && parsed.blocks.iter().any(part) {
            self.write_doc_range((start - 1)..start, String::new(), window, cx);
            self.select_document(start - 1, start - 1, window, cx);
            return true;
        }

        let prev_block_ix = parsed.blocks.iter().rposition(|b| b.range.end <= start);
        let prev_end = prev_block_ix
            .map(|i| parsed.blocks[i].range.end)
            .unwrap_or_else(|| parsed.body_start.min(raw.len()));
        let normal_nl = if prev_block_ix.is_some() {
            2
        } else if parsed.frontmatter.is_some() {
            1
        } else {
            0
        };
        let gap_nl_count = if prev_end < start {
            raw[prev_end..start].bytes().filter(|&b| b == b'\n').count()
        } else {
            0
        };

        // If there is an extra visible blank line immediately above, delete 1 `\n`
        // to move the cursor (or paragraph) up by one line cleanly.
        if gap_nl_count > normal_nl && start > 0 && raw.as_bytes()[start - 1] == b'\n' {
            self.write_doc_range((start - 1)..start, String::new(), window, cx);
            self.active_range = Some((start - 1)..(end - 1));
            cx.notify();
            return true;
        }

        // Empty active line directly after a previous block: remove the separator we
        // created on Enter and return focus to the end of the previous block.
        if start == end {
            let Some(prev_ix) = prev_block_ix else {
                return false;
            };
            let prev_end = parsed.blocks[prev_ix].range.end;
            if start > prev_end {
                self.write_doc_range(prev_end..start, String::new(), window, cx);
            }
            self.activate_block_index(prev_ix, false, window, cx);
            return true;
        }

        // Non-empty paragraph directly after a previous block: merge onto previous block.
        let Some(curr_ix) = parsed
            .blocks
            .iter()
            .position(|b| b.range.start < end && start < b.range.end)
        else {
            return false;
        };
        let Some((prev_kind, merged_body, full_range, caret)) =
            merge_block_with_previous(&raw, &parsed.blocks, curr_ix)
        else {
            return false;
        };
        let serialized = serialize_block_markdown(&prev_kind, &merged_body);
        let written = self.write_doc_range(full_range, serialized, window, cx);
        self.active_range = Some(written);
        self.active_kind = Some(prev_kind);
        self.load_block_editor(merged_body, caret, window, cx);
        cx.notify();
        true
    }

    fn handle_indent(
        &mut self,
        outdent: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(kind) = self.active_kind.clone() else {
            return false;
        };
        if !kind.is_list_item() {
            return false;
        }
        let Some(range) = self.active_range.clone() else {
            return false;
        };
        let current = kind.indent();
        let next = if outdent {
            current.saturating_sub(2)
        } else {
            (current + 2).min(12)
        };
        if next == current {
            return true;
        }
        let next_kind = kind.with_indent(next);
        let body = self.block_editor.read(cx).value().to_string();
        let serialized = serialize_block_markdown(&next_kind, &body);
        let written = self.write_doc_range(range, serialized, window, cx);
        self.active_kind = Some(next_kind);
        self.active_range = Some(written);
        cx.notify();
        true
    }

    fn handle_paste(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        for entry in &item.entries {
            if let ClipboardEntry::String(text) = entry {
                let url = text.text.trim();
                let is_url = (url.starts_with("https://") || url.starts_with("http://"))
                    && !url.chars().any(char::is_whitespace)
                    && url.len() < 2048;
                if is_url {
                    let sel = self.block_editor.read(cx).selected_range();
                    if !sel.is_empty() {
                        let current = self.block_editor.read(cx).value().to_string();
                        let label = current[sel.clone()].to_string();
                        let replacement = format!("[{label}]({url})");
                        let end = sel.start + replacement.len();
                        self.block_editor.update(cx, |ed, cx| {
                            ed.set_selected_range(sel, cx);
                            ed.replace(replacement, window, cx);
                            ed.set_selected_range(end..end, cx);
                        });
                        return true;
                    }
                }
            }
        }
        false
    }

    pub(crate) fn apply_inline_wrap(
        &mut self,
        marker: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_selection(cx);
        self.doc
            .update(cx, |doc, cx| doc.toggle_wrap(marker, window, cx));
        let sel = self.note_selection(cx);
        self.update_document_text(self.note(cx));
        self.select_document(sel.start, sel.end, window, cx);
    }

    fn apply_link_wrap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, sel) = {
            let ed = self.block_editor.read(cx);
            (ed.value().to_string(), ed.selected_range())
        };
        if sel.is_empty() {
            return;
        }
        let selected = &text[sel.clone()];
        let replacement = format!("[[{selected}]]");
        let end = sel.start + replacement.len();
        self.block_editor.update(cx, |ed, cx| {
            ed.set_selected_range(sel, cx);
            ed.replace(replacement, window, cx);
            ed.set_selected_range(end..end, cx);
            ed.focus(window, cx);
        });
    }

    fn toggle_heading_block(&mut self, level: u8, window: &mut Window, cx: &mut Context<Self>) {
        let Some(range) = self.active_range.clone() else {
            return;
        };
        let next_kind = if self.active_kind == Some(BlockKind::Heading(level)) {
            BlockKind::Paragraph
        } else {
            BlockKind::Heading(level)
        };
        let body = self.block_editor.read(cx).value().to_string();
        let serialized = serialize_block_markdown(&next_kind, &body);
        let written = self.write_doc_range(range, serialized, window, cx);
        self.active_kind = Some(next_kind);
        self.active_range = Some(written);
        self.block_editor.update(cx, |ed, cx| ed.focus(window, cx));
        cx.notify();
    }

    fn begin_inline_title_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stem = self.doc.read(cx).title();
        self.editing_title = Some(stem.clone());
        self.notify_selection(cx);
        self.title_input.update(cx, |input, cx| {
            input.set_value(stem, window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    fn close_title(&mut self, cx: &mut Context<Self>) {
        self.editing_title = None;
        self.notify_selection(cx);
        cx.notify();
    }

    /// A title that was refused is not asked for any more.
    fn title_settled(&self, cx: &mut Context<Self>) {
        let path = self.doc.read(cx).path.clone();
        let _ = self
            .workspace
            .update(cx, |ws, cx| ws.name_settled(&path, cx));
    }

    /// Escape: the note keeps its title, and its file its name.
    fn cancel_inline_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.title_settled(cx);
        self.close_title(cx);
        self.focus_active_or_first(window, cx);
    }

    /// The note can get another name while its title is open behind another
    /// window. A title nobody changed follows it.
    fn follow_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(was) = &self.editing_title else {
            return;
        };
        let name = self.doc.read(cx).title();
        let shown = self.title_input.read(cx).value();
        // The name can also be the one that was typed.
        if *was != name && (shown == was.as_str() || shown == name.as_str()) {
            self.title_input
                .update(cx, |input, cx| input.set_value(name.clone(), window, cx));
            self.editing_title = Some(name);
        }
    }

    /// Focus that went elsewhere keeps the title.
    pub(crate) fn title_left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let left = (self.workspace.upgrade())
            .is_none_or(|ws| ws.read(cx).name_left(&self.title_input, window, cx));
        if self.editing_title.is_some() && left && !self.commit_inline_title(window, cx) {
            self.close_title(cx);
        }
    }

    /// The note and the new name typed in its title, which is still open.
    pub(crate) fn typed_name(&self, cx: &App) -> Option<(PathBuf, String)> {
        let was = self.editing_title.as_ref()?;
        let doc = self.doc.read(cx);
        let shown = self.title_input.read(cx).value();
        let typed = shown.trim();
        // The name of the file can itself end in a space.
        let is = |name: &str| shown == name || typed == name;
        let new = !typed.is_empty() && !is(was) && !is(&doc.title());
        new.then(|| (doc.path.clone(), typed.to_string()))
    }

    /// False when the title is refused, and still open. The workspace has said
    /// why.
    fn commit_inline_title(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some((path, name)) = self.typed_name(cx) {
            let given = self
                .workspace
                .update(cx, |ws, cx| ws.rename_note_inline(path, name, window, cx));
            if !given.unwrap_or(true) {
                return false;
            }
        }
        self.title_settled(cx);
        self.close_title(cx);
        true
    }

    /// Where the toolbar sits next to the selected text, from the block's
    /// first character. `None` until that text has been laid out.
    fn toolbar_place(&self, below: bool, cx: &App) -> Option<(Pixels, Pixels)> {
        const ROOM: Pixels = px(340.);
        let editor = self.block_editor.read(cx);
        let selected = editor.selected_range();
        let at = |offset: usize| editor.range_to_bounds(&(offset..offset));
        let (first, start, end) = (at(0)?, at(selected.start)?, at(selected.end)?);
        let x = if start.top() == end.top() {
            let last = self.scroll.bounds().right() - first.left() - ROOM;
            (start.left() - first.left()).min(last).max(px(0.))
        } else {
            px(0.)
        };
        let y = if below {
            end.bottom() - first.top() + px(6.)
        } else {
            start.top() - first.top() - toolbar_lift(cx)
        };
        Some((x, y))
    }

    fn render_selection_toolbar(
        &self,
        place_below: bool,
        indent: f32,
        language: crate::settings::Language,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if self.find_reveal.is_some() {
            return None;
        }
        let selected_text = self.selected_block_text(cx)?;
        let developer_tools = self
            .workspace
            .upgrade()
            .is_some_and(|ws| ws.read(cx).settings().toolbar_layout.show_developer_tools);
        let theme = cx.theme().colors;
        let ui = crate::workspace_design::Metrics::get(cx);
        let place = self.toolbar_place(place_below, cx);
        Some(
            h_flex()
                .absolute()
                .when_some(place, |el, (x, y)| el.left(x + px(indent)).top(y))
                .when(place.is_none(), |el| {
                    let el = el.left_0();
                    if place_below {
                        el.bottom(-toolbar_lift(cx))
                    } else {
                        el.top(-toolbar_lift(cx))
                    }
                })
                .p(px(4.))
                .gap(px(2.))
                .items_center()
                .rounded(cx.theme().radius_lg)
                .bg(theme.popover)
                .border_1()
                .border_color(theme.border.opacity(0.85))
                .shadow_md()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    ui.tool(
                        "live-fmt-bold",
                        assets::IconName::Bold,
                        crate::hotkeys::hint(cx, "toggle_bold", language.text("Bold", "Fet")),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.apply_inline_wrap("**", window, cx);
                    })),
                )
                .child(
                    ui.tool(
                        "live-fmt-italic",
                        assets::IconName::Italic,
                        crate::hotkeys::hint(
                            cx,
                            "toggle_italic",
                            language.text("Italic", "Kursiv"),
                        ),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.apply_inline_wrap("*", window, cx);
                    })),
                )
                .child(
                    ui.tool(
                        "live-fmt-strike",
                        assets::IconName::Strikethrough,
                        crate::hotkeys::hint(
                            cx,
                            "toggle_strikethrough",
                            language.text("Strikethrough", "Gjennomstreking"),
                        ),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.apply_inline_wrap("~~", window, cx);
                    })),
                )
                .child(
                    ui.tool(
                        "live-fmt-code",
                        assets::IconName::Code,
                        crate::hotkeys::hint(
                            cx,
                            "toggle_code",
                            language.text("Inline code", "Kode"),
                        ),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.apply_inline_wrap("`", window, cx);
                    })),
                )
                .child(
                    ui.tool(
                        "live-fmt-highlight",
                        assets::IconName::Highlighter,
                        crate::hotkeys::hint(
                            cx,
                            "toggle_highlight",
                            language.text("Highlight", "Utheving"),
                        ),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.apply_inline_wrap("==", window, cx);
                    })),
                )
                .child(
                    ui.tool(
                        "live-fmt-link",
                        assets::IconName::Link2,
                        language.text("Wikilink", "Wikilenke"),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.apply_link_wrap(window, cx);
                    })),
                )
                .child(
                    ui.tool(
                        "live-fmt-h2",
                        assets::IconName::Heading2,
                        crate::hotkeys::hint(
                            cx,
                            "heading_2",
                            language.text("Heading 2", "Overskrift 2"),
                        ),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_heading_block(2, window, cx);
                    })),
                )
                .when(developer_tools, |bar| {
                    bar.child(
                        div()
                            .w(px(1.))
                            .h(px(14.))
                            .mx_0p5()
                            .bg(theme.border.opacity(0.6)),
                    )
                    .child(
                        Button::new("live-fmt-agent")
                            .ghost()
                            .small()
                            .icon(assets::IconName::MessageSquareQuote)
                            .label(language.text("Ask Agent", "Spør agent"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(ws) = this.workspace.upgrade() {
                                    ws.update(cx, |ws, cx| {
                                        ws.ask_agent_about_selection(
                                            selected_text.clone(),
                                            window,
                                            cx,
                                        );
                                    });
                                }
                            })),
                    )
                }),
        )
    }

    pub(crate) fn handle_link_click(
        workspace: WeakEntity<Workspace>,
        link: SharedString,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(ws) = workspace.upgrade() else {
            return;
        };
        let url = link.to_string();
        if let Some(target) = url.strip_prefix("wiki:") {
            let target = target.to_string();
            ws.update(cx, |this, cx| {
                this.open_wikilink(&target, window, cx);
            });
        } else if let Some(target) = url.strip_prefix("missing:") {
            let target = target.to_string();
            ws.update(cx, |this, cx| {
                let message = this.language().pick(
                    format!("No file named “{target}”"),
                    format!("Ingen filer heter «{target}»"),
                );
                this.note_status(message, cx);
            });
        } else if let Some(tag) = url.strip_prefix("tag:") {
            let query = format!("#{tag}");
            crate::search::open_project_search_for(ws, Some(query.as_str()), window, cx);
        } else {
            ws.update(cx, |this, cx| this.open_link_outside(&url, cx));
        }
    }

    fn render_list_gutter(
        &self,
        kind: &BlockKind,
        actual_line: Option<usize>,
        active: bool,
        metrics: NoteMetrics,
        level: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = cx.theme();
        // Read before the text of the item, whatever draws that.
        let mark = |number| {
            let mark = Typography::list_marker(number, level);
            Typography::item_marker(metrics.size, mark.clone(), theme.muted_foreground)
                .id("live-list-mark")
                .role(Role::Label)
                .aria_value(mark)
                .into_any_element()
        };
        match kind {
            BlockKind::TaskItem { checked, .. } => {
                let language = self
                    .workspace
                    .upgrade()
                    .map(|ws| ws.read(cx).language())
                    .unwrap_or_default();
                let task = match actual_line {
                    Some(line) => preview::task_on_line(line, language),
                    None => language
                        .text("Current task", "Gjeldende oppgave")
                        .to_owned(),
                };
                let checked = *checked;
                let mut cb = crate::workspace_design::task_checkbox(
                    (
                        "live-task-cb",
                        actual_line.unwrap_or(0) * 2 + usize::from(active),
                    ),
                    checked,
                    active || actual_line.is_some(),
                    cx,
                )
                .aria_label(task);
                if active {
                    cb = cb
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.toggle_active_task_checkbox(window, cx);
                        }));
                } else if let Some(line) = actual_line {
                    let ws = self.workspace.clone();
                    cb = cb
                        .debug_selector(|| format!("live-task-{line}"))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            let _ = ws.update(cx, |ws, cx| ws.toggle_task_pub(line, window, cx));
                        });
                }
                Some(Typography::item_check(metrics, cb).into_any_element())
            }
            BlockKind::BulletItem { .. } => Some(mark(None)),
            BlockKind::OrderedItem { number, .. } => Some(mark(Some(*number))),
            _ => None,
        }
    }

    fn render_active_block(
        &self,
        slot_ix: usize,
        kind: &BlockKind,
        place: layout::Place,
        metrics: NoteMetrics,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let layout::Place {
            gap,
            toolbar_below,
            nesting,
        } = place;
        let theme = cx.theme().colors;
        let language = self
            .workspace
            .upgrade()
            .map(|ws| ws.read(cx).language())
            .unwrap_or_default();
        let typography = &self.doc.read(cx).resolved_style.typography;
        let font = layout::BlockFont::new(
            kind,
            metrics.size,
            typography
                .body_font
                .clone()
                .map(SharedString::from)
                .unwrap_or_else(|| cx.theme().font_family.clone()),
            cx.theme().mono_font_family.clone(),
            typography,
        );
        let state = self.block_editor.clone();
        let editor = Editor::new(&self.block_editor)
            .aria_label(language.text("Live editor", "Direkteredigering"))
            .context_menu(move |menu, _, cx| {
                crate::app::source_menu::text(menu, state.read(cx), language)
            })
            .appearance(false)
            .bordered(false)
            .h_full()
            .text_size(px(font.size))
            .line_height(relative(font.leading))
            .font_weight(font.weight)
            .font_family(font.family.clone());

        let indent_px = nesting.offset(metrics.size);
        let list_gutter = self.render_list_gutter(kind, None, true, metrics, nesting.marker, cx);
        let marker = if list_gutter.is_some() {
            Typography::item_indent(metrics.size)
        } else {
            0.
        };
        let toolbar =
            self.render_selection_toolbar(toolbar_below, indent_px + marker, language, cx);

        let editor_wrap = div()
            .id("live-active-editor-wrap")
            .flex_1()
            .min_w_0()
            .relative()
            .text_size(px(font.size))
            .line_height(relative(font.leading))
            .font_weight(font.weight)
            .font_family(font.family)
            .key_context("RistaLiveBlock")
            .capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                if ev.button == MouseButton::Left {
                    this.reverse_selection = None;
                    cx.defer_in(window, |this, _, cx| {
                        if let Some(sel) = this.document_selection(cx) {
                            this.drag = Some(prose::Drag {
                                anchor: sel.start,
                                head: sel.start,
                                from_editor: true,
                            });
                        }
                    });
                }
            }))
            .capture_any_mouse_up(cx.listener(|this, ev: &MouseUpEvent, window, cx| {
                if ev.button == MouseButton::Left {
                    this.end_editor_drag(ev.position, window, cx);
                }
            }))
            .capture_action::<gpui_kit::base::actions::SelectLeft>(
                cx.listener(|this, _, window, cx| this.extend(true, false, window, cx)),
            )
            .capture_action::<gpui_kit::base::actions::SelectRight>(
                cx.listener(|this, _, window, cx| this.extend(false, false, window, cx)),
            )
            .capture_action::<gpui_kit::base::actions::SelectUp>(
                cx.listener(|this, _, window, cx| this.extend(true, true, window, cx)),
            )
            .capture_action::<gpui_kit::base::actions::SelectDown>(
                cx.listener(|this, _, window, cx| this.extend(false, true, window, cx)),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .capture_action::<input::Undo>(cx.listener(|this, _, window, cx| {
                this.perform_undo(window, cx);
                cx.stop_propagation();
            }))
            .capture_action::<input::Redo>(cx.listener(|this, _, window, cx| {
                this.perform_redo(window, cx);
                cx.stop_propagation();
            }))
            .capture_action::<input::Enter>(cx.listener(
                |this, enter: &input::Enter, window, cx| {
                    if !enter.shift && this.handle_enter(window, cx) {
                        cx.stop_propagation();
                    }
                },
            ))
            .capture_action::<input::Backspace>(cx.listener(|this, _, window, cx| {
                if this.handle_backspace(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action::<input::IndentInline>(cx.listener(|this, _, window, cx| {
                if this.handle_indent(false, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action::<input::OutdentInline>(cx.listener(|this, _, window, cx| {
                if this.handle_indent(true, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action::<input::Paste>(cx.listener(|this, _, window, cx| {
                if this.handle_paste(window, cx) {
                    cx.stop_propagation();
                }
            }))
            // The field moves inside the block, and keeps the key at its ends.
            .capture_action::<input::MoveUp>(cx.listener(|this, _, window, cx| {
                if this.handle_arrow_boundary(true, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action::<input::MoveDown>(cx.listener(|this, _, window, cx| {
                if this.handle_arrow_boundary(false, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    this.deactivate_block(window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_drop::<PathBuf>(cx.listener(|this, path: &PathBuf, window, cx| {
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                if !stem.is_empty() {
                    let link = format!("[[{stem}]]");
                    this.block_editor.update(cx, |ed, cx| {
                        ed.replace(link, window, cx);
                    });
                }
            }))
            .child(layout::WrappedRows(
                self.block_editor.read(cx).text().clone(),
            ))
            .when(
                self.active_range
                    .as_ref()
                    .is_some_and(|range| range.is_empty())
                    && self.doc.read(cx).editor.read(cx).text().len() == 0
                    && self.block_editor.read(cx).text().len() == 0,
                |row| {
                    row.child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(3.))
                            .right_0()
                            .truncate()
                            .text_color(theme.muted_foreground)
                            .child(language.text(
                                "Start writing, or type / for commands…",
                                "Begynn å skrive, eller skriv / for kommandoer…",
                            )),
                    )
                },
            )
            // The Medium editor adds 6 + 10 px padding and reserves another
            // 6 + 10 px for its gutter and cursor, even with numbers off.
            .child(
                div()
                    .absolute()
                    .left(px(-12.))
                    .right(px(-20.))
                    .top(px(-8.))
                    .bottom(px(-8.))
                    .child(editor),
            );

        let is_callout = matches!(kind, BlockKind::Blockquote { callout: Some(_) });
        let is_quote = matches!(kind, BlockKind::Blockquote { callout: None });
        let block_surface = h_flex()
            .w_full()
            .items_start()
            .when(indent_px > 0.0, |row| row.pl(px(indent_px)))
            .when(matches!(kind, BlockKind::Code), |box_el| {
                box_el
                    .rounded(px(8.))
                    .px_3()
                    .py_2()
                    .bg(theme.muted.opacity(0.65))
                    .border_1()
                    .border_color(theme.border.opacity(0.75))
            })
            .when(is_callout, |box_el| {
                box_el
                    .rounded(px(8.))
                    .px_3()
                    .py_2()
                    .bg(preview::callout_fill(theme.info, cx))
            })
            .when(is_quote, |box_el| {
                box_el
                    .pl_3()
                    .py_0p5()
                    .border_l_2() // Markdown content rule for a blockquote.
                    .border_color(theme.border.opacity(0.85))
            })
            .when_some(list_gutter, |row, g| row.child(g))
            .child(editor_wrap);

        v_flex()
            .id(("live-active-block", slot_ix))
            .relative()
            .w_full()
            .map(|el| layout::row_spacing(el, gap))
            .child(block_surface)
            // A toolbar below its text can cover the next block. Paint it
            // after that block and keep the covered links out of hit testing.
            .when_some(toolbar, |container, bar| {
                if toolbar_below {
                    container.child(deferred(bar.occlude()))
                } else {
                    container.child(bar)
                }
            })
    }
}

/// The keyboard on a button of this line: `live-fold` folds what starts there,
/// and `live-folded` shows it again.
fn fold_focus(button: &'static str, line: usize, window: &mut Window, cx: &mut App) -> FocusHandle {
    let focus = window.use_keyed_state((button, line), cx, |_, cx| {
        cx.focus_handle().tab_stop(true).tab_index(0)
    });
    focus.read(cx).clone()
}

impl Render for LiveView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(workspace) = self.workspace.upgrade() else {
            return div().size_full().into_any_element();
        };

        let (
            raw,
            doc_path,
            doc_title,
            banner,
            folds,
            embeds,
            query_embeds,
            pdf_embeds,
            images,
            style,
            note_classes,
        ) = {
            let doc = self.doc.read(cx);
            (
                self.note(cx),
                doc.path.clone(),
                doc.title(),
                doc.banner.clone(),
                doc.callout_folds.clone(),
                doc.base_embeds.clone(),
                doc.query_embeds.clone(),
                doc.pdf_embeds.clone(),
                self.images.clone(),
                doc.resolved_style.clone(),
                doc.css_classes.clone(),
            )
        };

        let (
            vault,
            vault_root,
            settings_language,
            properties_visibility,
            page,
            metrics,
            enabled_style_snippets,
        ) = {
            let ws = workspace.read(cx);
            let s = ws.settings();
            (
                ws.vault_entity().clone(),
                ws.vault_entity().read(cx).root.clone(),
                s.language,
                s.properties_visibility,
                s.page(&style, &note_classes),
                s.note_metrics(&style.typography),
                s.enabled_style_snippets.clone(),
            )
        };

        let style = workspace.read(cx).settings().for_render(&style);
        let body_font_size = metrics.size;
        let theme = cx.theme().colors;
        let mark_colors = preview::MarkColors::from_theme(cx.theme());

        let mut parsed = parse_live_document(&raw);
        let reveal_find = self.apply_find(&parsed, window, cx);
        parsed.end_above(self.active_range.as_ref());
        let slots = build_render_slots(
            &raw,
            &parsed,
            self.active_range.as_ref(),
            self.active_kind.as_ref(),
            &self.folded_headings,
        );
        let show_inline_title = !inline_title_duplicated(&doc_title, &parsed.blocks);
        let dimming = self.dimming(cx);

        let image_resolver = {
            let vault_ref = vault.read(cx);
            let images_map = vault_ref.images.clone();
            let root_for_img = vault_root.clone();
            move |name: &str| -> Option<PathBuf> {
                let candidate = PathBuf::from(name);
                if candidate.is_absolute() && candidate.is_file() {
                    return Some(candidate);
                }
                if let Some(root) = &root_for_img {
                    let joined = root.join(name);
                    if joined.is_file() {
                        return Some(joined);
                    }
                }
                images_map.borrow().get(&name.to_lowercase()).cloned()
            }
        };

        let base_ctx = preview::PreviewCtx {
            properties_visibility,
            language: settings_language,
            vault: vault.clone(),
            workspace: self.workspace.clone(),
            views: embeds,
            query_views: query_embeds,
            pdf_views: pdf_embeds,
            images: Some(images),
            doc_path: Some(doc_path.clone()),
            depth: 0,
            line_offset: 0,
            live_mode: true,
            style: style.clone(),
            catalog: cx
                .try_global::<crate::style_snippets::StyleSnippetCatalog>()
                .map(|c| c.snapshot.clone()),
            enabled_style_snippets,
        };

        let mut column = v_flex()
            .line_height(relative(metrics.line_height))
            .w_full()
            .min_h_full()
            .flex_shrink_0()
            .map(|el| page.column(el))
            .map(|el| style.typography.spaced(el))
            .pb_8();
        // The kind of row above the next one, so the gaps between the title,
        // the properties and the text follow the same rhythm as the note.
        let mut above = None;

        // ── Add property (notes without frontmatter) ──
        if parsed.frontmatter.is_none()
            && properties_visibility != crate::settings::PropertiesVisibility::Hidden
        {
            let ws = self.workspace.clone();
            let id = "live-properties-empty";
            column = column.child(div().w_full().mb(px(-layout::ROW_PAD)).child(
                crate::properties::add_property_row(id, page, settings_language, cx).on_click(
                    move |_, window, cx| {
                        cx.stop_propagation();
                        let _ = ws.update(cx, |ws, cx| ws.show_add_property_dialog(window, cx));
                    },
                ),
            ));
        } else {
            column = column.pt_4();
        }

        // ── Inline Editable Title (when the note doesn't already start with a matching H1) ──
        if show_inline_title && !self.doc.read(cx).is_untitled() {
            let title = layout::BlockFont::new(
                &BlockKind::Heading(1),
                body_font_size,
                cx.theme().font_family.clone(),
                cx.theme().mono_font_family.clone(),
                &style.typography,
            );
            above = Some(Flow::Heading(1));
            let title_style = StyleRefinement::default()
                .text_size(px(title.size))
                .font_family(title.family)
                .font_weight(title.weight)
                .line_height(relative(title.leading));
            if self.editing_title.is_some() {
                column = column.child(
                    div()
                        .id("live-title-edit-wrap")
                        .w_full()
                        .capture_action::<input::Escape>(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.cancel_inline_title(window, cx);
                        }))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            Input::new(&self.title_input)
                                .aria_label(settings_language.text("Note title", "Notattittel"))
                                .appearance(false)
                                .bordered(false)
                                .refine_style(&title_style.p_0().h_auto()),
                        ),
                );
            } else {
                let text = div().debug_selector(|| "live-title-text".into());
                column = column.child(
                    v_flex().w_full().child(
                        div()
                            .id("live-inline-title")
                            .debug_selector(|| "live-inline-title".into())
                            .named_action(
                                settings_language.text("Edit title", "Rediger tittel"),
                                theme.ring,
                            )
                            .ring_inside(theme.ring)
                            .ring_room(page.ring_room())
                            .py_1()
                            .my_neg_1()
                            .aria_value(doc_title.clone())
                            .cursor_text()
                            .rounded(px(6.))
                            .hover(|s| s.bg(theme.muted.opacity(0.25)))
                            .refine_style(&title_style)
                            .text_color(theme.foreground)
                            .child(text.child(doc_title.clone()))
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.begin_inline_title_edit(window, cx);
                            })),
                    ),
                );
            }
        }

        // ── Interactive Properties Card (hiding raw YAML frontmatter) ──
        if properties_visibility != crate::settings::PropertiesVisibility::Hidden {
            if let Some((_, fm_yaml)) = &parsed.frontmatter {
                let fm_ctx = base_ctx.clone();
                let fm_view =
                    gpui_kit::base::TextView::markdown("live-properties", fm_yaml.clone())
                        .style(preview::text_style(&fm_ctx, cx))
                        .markdown_extensions(preview::extensions(&folds, Some(&fm_ctx), true))
                        .selectable(false)
                        .w_full();
                let gap = above.replace(Flow::Text).map_or(0., |above| {
                    style.typography.flow_gap(body_font_size, above, Flow::Text)
                });
                column = column.child(
                    div()
                        .id("live-properties-wrap")
                        .w_full()
                        .pb(px(layout::ROW_PAD))
                        .mt(px(gap))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(fm_view),
                );
            }
        }

        // ── Empty Note Starter ──
        if parsed.blocks.is_empty() && self.active_range.is_none() {
            let text = div().debug_selector(|| "live-starter-text".into());
            column = column.child(
                v_flex().w_full().child(
                    div()
                        .id("live-empty-starter")
                        .debug_selector(|| "live-empty-starter".into())
                        .named_action(
                            settings_language.text("Start writing", "Begynn å skrive"),
                            theme.ring,
                        )
                        .ring_inside(theme.ring)
                        .ring_room(page.ring_room())
                        .py_3()
                        .cursor_text()
                        .text_size(px(body_font_size))
                        .text_color(theme.muted_foreground)
                        .child(text.child(settings_language.text(
                            "Start writing, or type / for commands…",
                            "Begynn å skrive, eller skriv / for kommandoer…",
                        )))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.append_and_focus_block(window, cx);
                        })),
                ),
            );
        }

        // ── Live Blocks (matched strictly by byte span; never duplicated) ──
        let empty_line_h = (body_font_size * metrics.line_height).round();
        let nesting = layout::nesting(
            parsed.blocks.iter().map(|block| &block.kind),
            style.typography.list_spacing.is_some(),
        );
        for (slot_ix, slot) in slots.iter().enumerate() {
            // A blank line takes the room of the paragraph that typing in it starts.
            let flow = match slot {
                RenderSlot::Active { kind, .. } => layout::flow(kind),
                RenderSlot::Block { index, .. } => layout::flow(&parsed.blocks[*index].kind),
                RenderSlot::EmptyLine { .. } => Flow::Text,
            };
            let toolbar_below = layout::toolbar_below(slot_ix == 0, above);
            let nesting = match slot {
                RenderSlot::Active { range, .. } => parsed
                    .blocks
                    .binary_search_by_key(&range.start, |block| block.range.start)
                    .ok(),
                RenderSlot::Block { index, .. } => Some(*index),
                RenderSlot::EmptyLine { .. } => None,
            }
            .map_or_else(Default::default, |ix| nesting[ix]);
            let gap = above.replace(flow).map(|above| {
                if nesting.snug && above == Flow::Item {
                    0.
                } else {
                    style.typography.flow_gap(body_font_size, above, flow)
                }
            });
            let (block_ix, collapsed_count) = match slot {
                RenderSlot::Active { range, kind } => {
                    let heading_line = parsed
                        .blocks
                        .binary_search_by_key(&range.start, |block| block.range.start)
                        .ok()
                        .map(|ix| &parsed.blocks[ix])
                        .filter(|block| matches!(block.kind, BlockKind::Heading(_)))
                        .map(|block| block.start_line);
                    let place = layout::Place {
                        gap,
                        toolbar_below,
                        nesting,
                    };
                    let row = self.render_active_block(slot_ix, kind, place, metrics, cx);
                    column =
                        column.child(row.on_prepaint(self.measure_section(heading_line, true)));
                    continue;
                }
                RenderSlot::EmptyLine { offset } => {
                    let offset = *offset;
                    column = column.child(
                        div()
                            .id(("live-empty-line", slot_ix))
                            .w_full()
                            .map(|el| layout::row_spacing(el, gap))
                            .rounded(px(6.))
                            .cursor_text()
                            .hover(|s| s.bg(theme.muted.opacity(0.10)))
                            .child(div().h(px(empty_line_h)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.activate_empty_line(offset, window, cx);
                            })),
                    );
                    continue;
                }
                RenderSlot::Block {
                    index,
                    collapsed_count,
                } => (*index, *collapsed_count),
            };
            let block = &parsed.blocks[block_ix];

            let block_ctx = preview::PreviewCtx {
                line_offset: block.start_line.saturating_sub(1),
                ..base_ctx.clone()
            };
            let ws_for_links = self.workspace.clone();

            // Only prose has an editable glyph layout. Tables, embeds, HTML,
            // and other rich blocks keep their existing preview plugins.
            let is_item = block.kind.is_list_item();
            let prepare = |source: &str| {
                preview::preprocess(
                    &with_reference_definitions(source, &parsed.reference_definitions),
                    &doc_path,
                    vault_root.as_deref(),
                    &image_resolver,
                    &mark_colors,
                )
            };
            let body = block_editable_body(&block.kind, &block.source);
            let prepared = prepare(&body);
            // Each quote keeps the folds of its own callouts.
            let block_folds = if matches!(block.kind, BlockKind::Blockquote { .. }) {
                folds.for_quote(
                    parsed.blocks[..block_ix]
                        .iter()
                        .filter(|earlier| matches!(earlier.kind, BlockKind::Blockquote { .. }))
                        .count(),
                )
            } else {
                folds.clone()
            };
            let text_el = self
                .prose(
                    block,
                    prose::Source {
                        body: &body,
                        prepared: &prepared,
                        footnotes: &parsed.footnotes,
                    },
                    &block_ctx,
                    body_font_size,
                    window.is_a11y_active(),
                    cx,
                )
                .unwrap_or_else(|| {
                    if parsed.unread {
                        return div().child(block.source.clone()).into_any_element();
                    }
                    let source = match block.kind {
                        BlockKind::Code | BlockKind::ThematicBreak => preview::preprocess(
                            &block.source,
                            &doc_path,
                            vault_root.as_deref(),
                            &image_resolver,
                            &mark_colors,
                        ),
                        _ if !is_item && body != block.source => prepare(&block.source),
                        _ => prepared,
                    };
                    gpui_kit::base::TextView::markdown(
                        SharedString::from(format!("live-block-{}-{}", block_ix, block.start_line)),
                        source,
                    )
                    .style(
                        if matches!(block.kind, BlockKind::TaskItem { checked: true, .. }) {
                            preview::done_style(&block_ctx, cx)
                        } else {
                            preview::text_style(&block_ctx, cx)
                        },
                    )
                    .when_some(style.typography.body_font.clone(), |el, font| {
                        el.font_family(font)
                    })
                    .text_size(px(body_font_size))
                    .when_some(style.typography.line_height, |el, lh| {
                        el.line_height(relative(lh))
                    })
                    .markdown_extensions(preview::extensions(
                        &block_folds,
                        Some(&block_ctx),
                        !is_item,
                    ))
                    .selectable(false)
                    .on_link_click(move |link, _ev, window, cx| {
                        Self::handle_link_click(ws_for_links.clone(), link.clone(), window, cx);
                    })
                    .w_full()
                    .map(|view| {
                        // The text view leaves a gap before the reference
                        // definitions added above, although they show nothing.
                        let text = if is_item { &body } else { &block.source };
                        let gap = if parsed.reference_definitions.is_empty()
                            || !text.contains('[')
                            || matches!(block.kind, BlockKind::Code | BlockKind::ThematicBreak)
                        {
                            0.
                        } else {
                            style.typography.flow_gap(
                                body_font_size,
                                match layout::flow(&block.kind) {
                                    Flow::Item => Flow::Text,
                                    flow => flow,
                                },
                                Flow::Text,
                            )
                        };
                        v_flex()
                            .w_full()
                            .child(div().w_full().mb(px(-gap)).child(view))
                    })
                    .into_any_element()
                });
            let block_body_el = if is_item {
                let gutter = self.render_list_gutter(
                    &block.kind,
                    Some(block.start_line),
                    false,
                    metrics,
                    nesting.marker,
                    cx,
                );
                let indent_px = nesting.offset(body_font_size);
                h_flex()
                    .w_full()
                    .items_start()
                    .when(indent_px > 0.0, |r| r.pl(px(indent_px)))
                    .when_some(gutter, |r, g| r.child(g))
                    .child(div().flex_1().min_w_0().child(text_el))
                    .into_any_element()
            } else {
                text_el
            };

            // A click in a code block, or in a footnote, puts the caret on the
            // line under it.
            let code = matches!(block.kind, BlockKind::Code | BlockKind::Other).then(|| {
                let body_font = style.typography.body_font.clone().map(Into::into);
                let font = layout::BlockFont::new(
                    &block.kind,
                    body_font_size,
                    body_font.unwrap_or_else(|| cx.theme().font_family.clone()),
                    cx.theme().mono_font_family.clone(),
                    &style.typography,
                );
                (font, Rc::new(Cell::new(Bounds::default())))
            });
            let block_body_el = match &code {
                Some((_, drawn)) => {
                    let drawn = drawn.clone();
                    div()
                        .w_full()
                        .on_prepaint(move |bounds, _, _| drawn.set(bounds))
                        .child(block_body_el)
                        .into_any_element()
                }
                None => block_body_el,
            };

            let is_heading = matches!(block.kind, BlockKind::Heading(_));
            let is_table = matches!(block.kind, BlockKind::Table);
            let heading_line = block.start_line;
            // An item that holds other items folds as a heading does.
            let folds_items =
                block.kind.is_list_item() && fold_end(&parsed.blocks, block_ix) > block_ix + 1;
            let is_folded =
                (is_heading || folds_items) && self.folded_headings.contains(&heading_line);
            let heading_level = match block.kind {
                BlockKind::Heading(lvl) => Some(lvl),
                _ => None,
            };
            // Centre the 24 px target on the heading's first line.
            let fold_top = layout::fold_top(
                heading_level.unwrap_or(1),
                body_font_size,
                &style.typography,
            );

            let mut row = h_flex()
                .id(("live-block-row", block_ix))
                .debug_selector(move || format!("live-block-{block_ix}"))
                .when(window.is_a11y_active(), |row| {
                    let line = settings_language.text("Edit line", "Rediger linje");
                    let name = format!("{line} {heading_line}");
                    Self::name_block(row, name, block_ix, cx.entity())
                        // Narrator reads the text in the row as well, and said
                        // it twice. VoiceOver may stop at the row.
                        .when(cfg!(target_os = "macos"), |row| {
                            row.aria_value(block.source.clone())
                        })
                })
                .group(SharedString::from(format!("live-blk-{block_ix}")))
                .relative()
                .w_full()
                .items_start()
                .rounded(px(6.))
                .map(|el| layout::row_spacing(el, gap))
                .cursor_text()
                .hover(|s| s.bg(theme.muted.opacity(0.14)))
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    if (this.workspace.upgrade()).is_some_and(|ws| ws.read(cx).press_taken) {
                        return;
                    }
                    this.activate_block_index(block_ix, false, window, cx);
                    let at = code.as_ref().and_then(|(font, drawn)| {
                        let body = &this.last_block_text;
                        caret::in_code(body, font, drawn.get(), event.position(), window)
                    });
                    if let Some(at) = at {
                        this.block_editor
                            .update(cx, |ed, cx| ed.set_selected_range(at..at, cx));
                    }
                }));

            if is_heading {
                if matches!(slots.get(slot_ix + 1), Some(RenderSlot::Active { .. })) {
                    if let Some(find) = reveal_find.clone() {
                        row = row.on_prepaint(move |bounds, _, _| find.heading.set(Some(bounds)));
                    }
                }
                row = row.on_prepaint(self.measure_section(Some(heading_line), false));
                let button = fold_focus("live-fold", heading_line, window, cx);
                row = row.child(
                    div()
                        .id(("live-heading-fold", heading_line))
                        .track_focus(&button)
                        .debug_selector(|| format!("fold-{heading_line}"))
                        .named_fold(
                            &format!(
                                "{} {heading_line}",
                                settings_language.text("Heading on line", "Overskrift på linje")
                            ),
                            !is_folded,
                            cx,
                        )
                        .absolute()
                        .left(px(-24.))
                        .top(fold_top)
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .text_color(theme.muted_foreground)
                        .hover(|s| s.bg(theme.muted.opacity(0.5)).text_color(theme.foreground))
                        .child(
                            Icon::new(if is_folded {
                                assets::IconName::ChevronRight
                            } else {
                                assets::IconName::ChevronDown
                            })
                            .size_3(),
                        )
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            if this.toggle_fold(heading_line, &button, window, cx) {
                                this.section.line = heading_line;
                                App::notify(cx, this.workspace.entity_id());
                            }
                        })),
                );
            }

            if folds_items {
                let group = SharedString::from(format!("live-blk-{block_ix}"));
                let top = layout::ROW_PAD + (body_font_size * metrics.line_height - 24.) / 2.;
                let button = fold_focus("live-fold", heading_line, window, cx);
                row = row.child(
                    div()
                        .id(("live-item-fold", heading_line))
                        .track_focus(&button)
                        .debug_selector(|| format!("fold-{heading_line}"))
                        .named_fold(
                            &format!(
                                "{} {heading_line}",
                                settings_language.text("List item on line", "Listepunkt på linje")
                            ),
                            !is_folded,
                            cx,
                        )
                        .absolute()
                        // Beside the marker, where the level above has no text.
                        .left(px(nesting.offset(body_font_size) - 24.))
                        .top(px(top))
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .text_color(theme.muted_foreground)
                        // A folded item keeps its sign. An open one shows it
                        // with the pointer on the row, and with the keyboard.
                        .when(!is_folded, |fold| {
                            fold.opacity(0.)
                                .group_hover(group, |s| s.opacity(1.))
                                .focus_visible(|s| {
                                    s.opacity(1.).border_2().border_color(theme.ring)
                                })
                        })
                        .hover(|s| {
                            s.opacity(1.)
                                .bg(theme.muted.opacity(0.5))
                                .text_color(theme.foreground)
                        })
                        .child(
                            Icon::new(if is_folded {
                                assets::IconName::ChevronRight
                            } else {
                                assets::IconName::ChevronDown
                            })
                            .size_3(),
                        )
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.toggle_fold(heading_line, &button, window, cx);
                        })),
                );
            }

            row = row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when_some(dimming, |body, level| body.opacity(1. - level.fade()))
                    .child(block_body_el),
            );

            if is_folded && collapsed_count > 0 {
                let button = fold_focus("live-fold", heading_line, window, cx);
                let number = fold_focus("live-folded", heading_line, window, cx);
                row = row.child(
                    div()
                        .id(("live-fold-badge", heading_line))
                        .track_focus(&number)
                        .debug_selector(|| format!("folded-{heading_line}"))
                        .named_action(
                            settings_language
                                .text("Show folded blocks", "Vis sammenfoldede blokker"),
                            theme.ring,
                        )
                        .ring_inside(theme.ring)
                        .aria_value(collapsed_count.to_string())
                        .ml_2()
                        .mt_2()
                        .px_1p5()
                        .py_0p5()
                        .flex_shrink_0()
                        .rounded(px(5.))
                        .bg(theme.muted.opacity(0.75))
                        .text_size(px(10.5))
                        .text_color(theme.muted_foreground)
                        .cursor_pointer()
                        .child(format!("+{collapsed_count}"))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            // This one goes away with the fold.
                            if number.is_focused(window) {
                                button.focus(window, cx);
                            }
                            this.folded_headings.remove(&heading_line);
                            cx.notify();
                        })),
                );
            } else if is_table {
                let raw_label =
                    settings_language.text("Edit table Markdown", "Rediger tabell-Markdown");
                row = row.child(
                    // Below the table's own "+". It appears with the pointer
                    // on the table or the button, and with keyboard focus.
                    div()
                        .id(("live-table-raw", block_ix))
                        .named_action(raw_label, theme.ring)
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(raw_label).build(window, cx)
                        })
                        .absolute()
                        .top(px(36.))
                        .right(px(-24.))
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .text_color(theme.muted_foreground)
                        .opacity(0.)
                        .group_hover(SharedString::from(format!("live-blk-{block_ix}")), |s| {
                            s.opacity(1.)
                        })
                        .focus_visible(|s| s.opacity(1.).border_2().border_color(theme.ring))
                        .hover(|s| s.opacity(1.).bg(theme.muted).text_color(theme.foreground))
                        .child(Icon::new(assets::IconName::Code).size_3p5())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.activate_block_index(block_ix, false, window, cx);
                        })),
                );
            }

            column = column.child(row);
        }

        // ── Click-below-to-write full-height tail canvas ──
        column = column.child(
            div()
                .id("live-tail-canvas")
                .debug_selector(|| "live-column".into())
                .on_prepaint(Self::finish_sections(cx))
                .w_full()
                .flex_1()
                .min_h(px(280.))
                .cursor_text()
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.append_and_focus_block(window, cx);
                })),
        );

        let column =
            column.on_children_prepainted(self.keep_position(metrics, parsed, slots, reveal_find));

        v_flex()
            .size_full()
            .relative()
            .overflow_hidden()
            .id("live-editor")
            .role(Role::Group)
            .aria_label(doc_title)
            .track_focus(&self.focus_handle)
            .key_context("RistaLivePreview")
            .on_key_down(cx.listener(Self::key_at_rest))
            .when_some(self.find_reveal.as_ref(), |view, reveal| {
                if let live_find::FindReveal::Source(hint) = reveal {
                    view.child(
                        div()
                            .w_full()
                            .px(crate::workspace_design::Metrics::get(cx).inset)
                            .text_label()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(hint.clone()),
                    )
                } else {
                    view
                }
            })
            .on_action(cx.listener(|this, _: &input::Undo, window, cx| {
                if !crate::app::in_text_field(window) {
                    this.perform_undo(window, cx);
                }
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &input::Redo, window, cx| {
                if !crate::app::in_text_field(window) {
                    this.perform_redo(window, cx);
                }
                cx.stop_propagation();
            }))
            .when_some(style.colors.get("background").copied(), |el, bg| el.bg(bg))
            // Out of the flow: the menu anchors itself to the caret.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .child(self.completion_menu.clone()),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("live-preview-scroll")
                            .size_full()
                            .v_flex()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .on_mouse_up_out(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    if this.drag.take().is_some() {
                                        cx.notify();
                                    }
                                }),
                            )
                            // Between two blocks, or beside the text. Whoever
                            // is writing goes on where the caret is, with
                            // nothing selected. A picture, a formula or a
                            // table that was opened is drawn again.
                            .on_click(cx.listener(|this, _, window, cx| {
                                let drawn = this.active_kind.as_ref().is_some_and(|kind| {
                                    prose::is_drawn(kind, &this.block_editor.read(cx).value())
                                });
                                if drawn {
                                    this.deactivate_block(window, cx);
                                } else if this.active_range.is_some() {
                                    this.block_editor.update(cx, |ed, cx| {
                                        let at = ed.cursor();
                                        ed.set_selected_range(at..at, cx);
                                        ed.focus(window, cx);
                                    });
                                    // Typewriter mode follows the caret now.
                                    // The page stays until the next letter.
                                    let scrolled = this.scroll.offset();
                                    cx.defer_in(window, move |this, _, _| {
                                        this.scroll.set_offset(scrolled);
                                    });
                                }
                            }))
                            .when_some(banner, |el, b| {
                                el.child(crate::app::render_banner(&b, page.column(div()), cx))
                            })
                            .child(column),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
            .when(!workspace.read(cx).in_zen(), |this| {
                this.children(crate::app::render_linked_mentions(
                    &self.doc,
                    page,
                    settings_language,
                    self.workspace.clone(),
                    cx,
                ))
            })
            .child(self.hear_the_keyboard(cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        block_editable_body, build_render_slots, detect_live_block_transform, fold_end,
        inline_title_duplicated, merge_block_with_previous, parse_live_document,
        serialize_block_markdown, toggle_wrap_selection, visible_blocks, BlockKind, RenderSlot,
    };
    use std::collections::BTreeSet;

    #[test]
    fn live_lines_match_source_after_frontmatter_and_list_continuations() {
        let raw = "---\r\ntitle: Ålesund\r\n---\r\n\r\n# Quay\r\n\r\n- Wind\r\n  from the west\r\n  - Rain\r\n- [ ] Fog\r\n\r\nEnd 🪶\r\n";
        let blocks = parse_live_document(raw).blocks;
        assert_eq!(
            blocks.iter().map(|b| b.start_line).collect::<Vec<_>>(),
            [5, 7, 9, 10, 12]
        );
    }

    #[test]
    fn parse_live_document_splits_list_and_task_items_with_exact_byte_ranges() {
        let raw = "---\ntags: [a]\n---\n\n# Title\n\nHello **world**\n\n> [!info] Note\n> Body\n\n- [ ] Task one\n- [x] Task two\n  - Nested bullet\n";
        let doc = parse_live_document(raw);
        assert!(doc.frontmatter.is_some());
        assert_eq!(doc.blocks.len(), 6);
        assert_eq!(doc.blocks[0].kind, BlockKind::Heading(1));
        assert_eq!(&raw[doc.blocks[0].range.clone()], "# Title");
        assert_eq!(doc.blocks[0].start_line, 5);
        assert_eq!(doc.blocks[1].kind, BlockKind::Paragraph);
        assert_eq!(
            doc.blocks[2].kind,
            BlockKind::Blockquote {
                callout: Some("info".to_string())
            }
        );
        assert_eq!(
            doc.blocks[3].kind,
            BlockKind::TaskItem {
                indent: 0,
                marker: '-',
                checked: false
            }
        );
        assert_eq!(&raw[doc.blocks[3].range.clone()], "- [ ] Task one");
        assert_eq!(
            doc.blocks[4].kind,
            BlockKind::TaskItem {
                indent: 0,
                marker: '-',
                checked: true
            }
        );
        assert_eq!(&raw[doc.blocks[4].range.clone()], "- [x] Task two");
        assert_eq!(
            doc.blocks[5].kind,
            BlockKind::BulletItem {
                indent: 2,
                marker: '-'
            }
        );
        assert_eq!(&raw[doc.blocks[5].range.clone()], "  - Nested bullet");
    }

    #[test]
    fn editable_body_and_serialization_strip_and_restore_block_prefixes() {
        let h = BlockKind::Heading(2);
        assert_eq!(block_editable_body(&h, "## Release plan"), "Release plan");
        assert_eq!(
            serialize_block_markdown(&h, "Release plan"),
            "## Release plan"
        );

        let t = BlockKind::TaskItem {
            indent: 2,
            marker: '-',
            checked: false,
        };
        assert_eq!(
            block_editable_body(&t, "  - [ ] Review [[Docs]]"),
            "Review [[Docs]]"
        );
        assert_eq!(
            serialize_block_markdown(&t, "Review [[Docs]]"),
            "  - [ ] Review [[Docs]]"
        );

        let b = BlockKind::BulletItem {
            indent: 0,
            marker: '-',
        };
        assert_eq!(block_editable_body(&b, "- Item"), "Item");
        assert_eq!(serialize_block_markdown(&b, "Item"), "- Item");

        let q = BlockKind::Blockquote { callout: None };
        assert_eq!(
            block_editable_body(&q, "> Line 1\n> Line 2"),
            "Line 1\nLine 2"
        );
        assert_eq!(
            serialize_block_markdown(&q, "Line 1\nLine 2"),
            "> Line 1\n> Line 2"
        );
    }

    #[test]
    fn live_block_transforms_convert_markdown_triggers_without_showing_syntax() {
        assert_eq!(
            detect_live_block_transform(&BlockKind::Paragraph, "## "),
            Some((BlockKind::Heading(2), String::new()))
        );
        assert_eq!(
            detect_live_block_transform(&BlockKind::Paragraph, "- "),
            Some((
                BlockKind::BulletItem {
                    indent: 0,
                    marker: '-'
                },
                String::new()
            ))
        );
        assert_eq!(
            detect_live_block_transform(&BlockKind::Paragraph, "[] "),
            Some((
                BlockKind::TaskItem {
                    indent: 0,
                    marker: '-',
                    checked: false
                },
                String::new()
            ))
        );
        assert_eq!(
            detect_live_block_transform(&BlockKind::Paragraph, "3. "),
            Some((
                BlockKind::OrderedItem {
                    indent: 0,
                    number: 3,
                    sep: '.'
                },
                String::new()
            ))
        );
        assert_eq!(
            detect_live_block_transform(&BlockKind::Paragraph, "> "),
            Some((BlockKind::Blockquote { callout: None }, String::new()))
        );
        assert_eq!(
            detect_live_block_transform(
                &BlockKind::BulletItem {
                    indent: 2,
                    marker: '-'
                },
                "[ ] "
            ),
            Some((
                BlockKind::TaskItem {
                    indent: 2,
                    marker: '-',
                    checked: false
                },
                String::new()
            ))
        );
    }

    #[test]
    fn visible_blocks_folds_section_until_equal_or_higher_heading() {
        let raw = "# Top\n\nIntro\n\n## Section A\n\nPara A\n\n### Sub A\n\nSub para\n\n## Section B\n\nPara B\n";
        let doc = parse_live_document(raw);
        let section_a_line = doc.blocks[2].start_line;
        let folded = BTreeSet::from([section_a_line]);

        let vis = visible_blocks(&doc.blocks, &folded, None);
        assert_eq!(vis.len(), 5);
        assert_eq!(vis[2].index, 2);
        assert_eq!(vis[2].collapsed_count, 3);
        assert_eq!(vis[3].index, 6);
        // Folded source must not come back as clickable empty rows in the
        // gap before the next section, including when the heading is active.
        for active in [None, Some(&doc.blocks[2].range)] {
            let slots = build_render_slots(raw, &doc, active, None, &folded);
            assert_eq!(slots.len(), vis.len());
        }

        let active_range = doc.blocks[4].range.clone();
        let vis_active = visible_blocks(&doc.blocks, &folded, Some(&active_range));
        assert_eq!(vis_active.len(), doc.blocks.len());
    }

    #[test]
    fn a_folded_list_item_hides_the_items_nested_in_it() {
        let raw = "- Boats\n  - Skiff\n    1. Oars\n       - Left\n    2. Sail\n  - Ketch\n- Harbours\n  - [ ] Herføl\n\nAfter\n";
        let doc = parse_live_document(raw);
        assert_eq!(doc.blocks.len(), 9);
        // What an item holds ends at the next item that is not indented
        // to its text, and a paragraph ends every list.
        let ends: Vec<_> = (0..doc.blocks.len())
            .map(|at| fold_end(&doc.blocks, at))
            .collect();
        assert_eq!(ends, [6, 5, 4, 4, 5, 6, 8, 8, 9]);

        let line = |at: usize| doc.blocks[at].start_line;
        let folded = BTreeSet::from([line(1), line(6), line(7)]);
        let vis = visible_blocks(&doc.blocks, &folded, None);
        let shown: Vec<_> = vis.iter().map(|v| (v.index, v.collapsed_count)).collect();
        assert_eq!(shown, [(0, 0), (1, 3), (5, 0), (6, 1), (8, 0)]);
        for active in [None, Some(&doc.blocks[1].range)] {
            let slots = build_render_slots(raw, &doc, active, None, &folded);
            assert_eq!(slots.len(), vis.len());
        }
        // The caret in a folded item's list opens that item and no other.
        let caret = doc.blocks[3].range.clone();
        let shown: Vec<_> = visible_blocks(&doc.blocks, &folded, Some(&caret))
            .iter()
            .map(|v| v.index)
            .collect();
        assert_eq!(shown, [0, 1, 2, 3, 4, 5, 6, 8]);
    }

    #[test]
    fn build_render_slots_never_duplicates_active_block_or_drifts_past_following_blocks() {
        let raw = "paragraph one\n\nparagraph two\n\n\n\nwewe\n\nasdasds\n\n\n\ndd\n\ndddd\n\nd\n";
        let doc = parse_live_document(raw);
        let asdasds_start = raw.find("asdasds").unwrap();
        let active_range = asdasds_start..(asdasds_start + "asdasds".len());
        let slots = build_render_slots(
            raw,
            &doc,
            Some(&active_range),
            Some(&BlockKind::Paragraph),
            &BTreeSet::new(),
        );

        // Exactly one Active slot, positioned right after `wewe` and BEFORE `dd`, `dddd`, `d`.
        let active_positions: Vec<usize> = slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| matches!(s, RenderSlot::Active { .. }).then_some(i))
            .collect();
        assert_eq!(active_positions.len(), 1);
        let act_pos = active_positions[0];

        // None of the Block slots may refer to `asdasds`.
        for slot in &slots {
            if let RenderSlot::Block { index, .. } = slot {
                assert_ne!(doc.blocks[*index].source, "asdasds");
            }
        }
        // `dd` must appear AFTER the active slot.
        let dd_pos = slots
            .iter()
            .position(|s| matches!(s, RenderSlot::Block { index, .. } if doc.blocks[*index].source == "dd"))
            .unwrap();
        assert!(act_pos < dd_pos);
    }

    #[test]
    fn build_render_slots_emits_visible_empty_lines_on_repeated_enters() {
        // After "hello\n\n" (normal break) + two extra Enters -> "\n\n\n\n" with active at EOF:
        let raw = "hello\n\n\n\n";
        let doc = parse_live_document(raw);
        let eof = raw.len();
        let slots = build_render_slots(
            raw,
            &doc,
            Some(&(eof..eof)),
            Some(&BlockKind::Paragraph),
            &BTreeSet::new(),
        );
        // Block("hello"), EmptyLine, EmptyLine, Active(eof..eof)
        assert_eq!(slots.len(), 4);
        assert!(matches!(slots[0], RenderSlot::Block { index: 0, .. }));
        assert!(matches!(slots[1], RenderSlot::EmptyLine { .. }));
        assert!(matches!(slots[2], RenderSlot::EmptyLine { .. }));
        assert!(matches!(slots[3], RenderSlot::Active { .. }));

        // Pressing Enter between two paragraphs (`hello\n\n\n\ndd` with active at 7..7)
        // produces ZERO stray empty lines around the active slot!
        let mid = "hello\n\n\n\ndd";
        let mid_doc = parse_live_document(mid);
        let mid_slots = build_render_slots(
            mid,
            &mid_doc,
            Some(&(7..7)),
            Some(&BlockKind::Paragraph),
            &BTreeSet::new(),
        );
        assert_eq!(mid_slots.len(), 3);
        assert!(matches!(mid_slots[0], RenderSlot::Block { index: 0, .. }));
        assert!(matches!(mid_slots[1], RenderSlot::Active { .. }));
        assert!(matches!(mid_slots[2], RenderSlot::Block { index: 1, .. }));
    }

    #[test]
    fn merge_block_with_previous_preserves_wysiwyg_kind_and_caret() {
        let raw = "# Heading\n\nSecond paragraph";
        let doc = parse_live_document(raw);
        let (kind, body, range, caret) = merge_block_with_previous(raw, &doc.blocks, 1).unwrap();
        assert_eq!(kind, BlockKind::Heading(1));
        assert_eq!(body, "Heading Second paragraph");
        assert_eq!(range, 0..raw.len());
        assert_eq!(caret, "Heading ".len());
    }

    #[test]
    fn format_across_blocks_preserves_markdown_and_reference_definitions() {
        let raw = "Before 🐚 café\n\n## Tide e\u{301}\n\n- [x] Last [map][id]\n\n[id]: https://example.org";
        let range = raw.find("🐚").unwrap()..raw.find(" [map]").unwrap();
        let (formatted, selected) = toggle_wrap_selection(raw, range.clone(), "**");
        assert_eq!(
            formatted,
            "Before **🐚 café**\n\n## **Tide e\u{301}**\n\n- [x] **Last** [map][id]\n\n[id]: https://example.org"
        );
        assert_eq!(
            &formatted[selected.clone()],
            "🐚 café**\n\n## **Tide e\u{301}**\n\n- [x] **Last"
        );
        assert_eq!(
            toggle_wrap_selection(&formatted, selected, "**"),
            (raw.to_string(), range)
        );
    }

    #[test]
    fn a_single_line_selection_leaves_whitespace_outside_emphasis() {
        let (marked, sel) = toggle_wrap_selection("First light falls", 5..12, "*");
        assert_eq!(marked, "First *light* falls");
        assert_eq!(&marked[sel], "light");
        assert_eq!(
            toggle_wrap_selection("a b", 1..2, "**"),
            ("a b".to_string(), 1..2)
        );
    }

    #[test]
    fn toggle_wrap_selection_wraps_and_unwraps_cleanly() {
        let (wrapped, sel) = toggle_wrap_selection("hello world", 6..11, "**");
        assert_eq!(wrapped, "hello **world**");
        assert_eq!(sel, 8..13);

        let (unwrapped, sel2) = toggle_wrap_selection(&wrapped, sel, "**");
        assert_eq!(unwrapped, "hello world");
        assert_eq!(sel2, 6..11);
    }

    #[test]
    fn inline_title_duplication_matches_case_insensitively() {
        let doc = parse_live_document("# Website Relaunch\n\nBody");
        assert!(inline_title_duplicated("Website relaunch", &doc.blocks));
        assert!(!inline_title_duplicated("Other Note", &doc.blocks));
    }

    #[test]
    fn toggle_wrap_selection_handles_multibyte_utf8_neighbors_without_panicking() {
        let (wrapped, sel) = toggle_wrap_selection("你好世界", 3..9, "*");
        assert_eq!(wrapped, "你*好世*界");
        assert_eq!(sel, 4..10);

        let (unwrapped, sel2) = toggle_wrap_selection(&wrapped, sel, "*");
        assert_eq!(unwrapped, "你好世界");
        assert_eq!(sel2, 3..9);

        // Two-byte ASCII marker next to 3-byte / 4-byte UTF-8 chars also stays safe.
        let (bolded, sel3) = toggle_wrap_selection("🎉你好🎉", 4..10, "**");
        assert_eq!(bolded, "🎉**你好**🎉");
        assert_eq!(sel3, 6..12);
    }

    #[test]
    fn block_editable_body_strips_setext_heading_underlines_and_closing_hashes() {
        let raw = "Main Title\n=====\n\nSubheading\n-----\n\n## ATX Closed ##";
        let doc = parse_live_document(raw);
        assert_eq!(doc.blocks.len(), 3);
        assert_eq!(doc.blocks[0].kind, BlockKind::Heading(1));
        assert_eq!(
            block_editable_body(&doc.blocks[0].kind, &doc.blocks[0].source),
            "Main Title"
        );
        assert_eq!(
            serialize_block_markdown(&doc.blocks[0].kind, "Main Title!"),
            "# Main Title!"
        );

        assert_eq!(doc.blocks[1].kind, BlockKind::Heading(2));
        assert_eq!(
            block_editable_body(&doc.blocks[1].kind, &doc.blocks[1].source),
            "Subheading"
        );

        assert_eq!(doc.blocks[2].kind, BlockKind::Heading(2));
        assert_eq!(
            block_editable_body(&doc.blocks[2].kind, &doc.blocks[2].source),
            "ATX Closed"
        );
    }

    #[test]
    fn only_defined_footnotes_are_known_to_the_blocks() {
        let doc = parse_live_document(
            "A claim[^Tide] and a class [^a-z].\n\n[^tide]: Measured at the pier.\n",
        );
        assert_eq!(doc.footnotes, ["tide"]);
        assert!(parse_live_document("Plain [^a-z] text.")
            .footnotes
            .is_empty());
    }

    #[test]
    fn reference_definitions_are_preserved_for_fragment_rendering() {
        let raw = "See [Read more][guide] and ![Diagram][fig].\n\n[guide]: https://example.com\n[fig]: https://example.com/fig.png";
        let doc = parse_live_document(raw);
        assert!(doc
            .reference_definitions
            .contains("[guide]: https://example.com"));
        assert!(doc
            .reference_definitions
            .contains("[fig]: https://example.com/fig.png"));

        let fragment =
            super::with_reference_definitions(&doc.blocks[0].source, &doc.reference_definitions);
        let ast = markdown::to_mdast(&fragment, &markdown::ParseOptions::gfm()).unwrap();
        let markdown::mdast::Node::Root(root) = ast else {
            panic!("expected root");
        };
        let markdown::mdast::Node::Paragraph(para) = &root.children[0] else {
            panic!("expected paragraph");
        };
        assert!(para
            .children
            .iter()
            .any(|n| matches!(n, markdown::mdast::Node::LinkReference(_))));
        assert!(para
            .children
            .iter()
            .any(|n| matches!(n, markdown::mdast::Node::ImageReference(_))));
        assert!(root.children.iter().any(
            |n| matches!(n, markdown::mdast::Node::Definition(d) if d.url == "https://example.com")
        ));
        assert!(root.children.iter().any(|n| matches!(
            n,
            markdown::mdast::Node::Definition(d) if d.url == "https://example.com/fig.png"
        )));
    }
}
