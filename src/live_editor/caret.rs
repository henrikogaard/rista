//! Where the caret stands in a block that opens for editing. The next letter
//! must not land in the signs that make the block what it is.
use super::{
    block_editable_body, layout::BlockFont, parse_live_document, selection, BlockKind, LiveBlock,
};
use gpui_kit::*;
use markdown::mdast::Node;
use std::ops::Range;

/// The place nearest to `at` in `body` where a letter leaves the block whole.
pub(super) fn safe(block: &LiveBlock, body: &str, at: usize) -> usize {
    let words = words(&block.kind, body);
    let at = at.clamp(words.start, words.end);
    selection::source_byte(&block.kind, &block.source, body, at)
        .map(|at| block.range.start + off_signs(&block.source, at))
        .and_then(|at| selection::body_byte(block, body, at))
        .unwrap_or(at)
}

/// For a caret right below the properties of `note`, in front of its first
/// block: the place behind the signs of that block, such as `#`.
pub(super) fn below_properties(note: &str, caret: &Range<usize>) -> Option<usize> {
    let properties = crate::properties::frontmatter_span(note)?;
    if *caret != (properties.end..properties.end) {
        return None;
    }
    let parsed = parse_live_document(note);
    let block = parsed.blocks.first()?;
    let body = block_editable_body(&block.kind, &block.source);
    let at = safe(block, &body, 0);
    let at = selection::source_byte(&block.kind, &block.source, &body, at)?;
    (block.range.start == properties.end).then_some(block.range.start + at)
}

/// The length of `text` without a space in front.
fn space(text: &str) -> usize {
    text.strip_prefix(' ').unwrap_or(text).len()
}

/// `body` without the signs at its start and its end.
fn words(kind: &BlockKind, body: &str) -> Range<usize> {
    let first = body.lines().next().unwrap_or_default();
    match kind {
        BlockKind::Table => cells(body),
        BlockKind::Paragraph => {
            let formula = body.trim();
            let inner = formula
                .strip_prefix("$$")
                .and_then(|text| text.strip_suffix("$$"));
            let Some(inner) = inner else {
                return 0..body.len();
            };
            let before = body.len() - body.trim_start().len() + 2;
            let start = before + inner.len() - inner.trim_start().len();
            start..start + inner.trim().len()
        }
        BlockKind::Blockquote { callout: Some(_) } => {
            let title = first.split_once(']').map_or("", |(_, title)| title);
            let title = title.strip_prefix(['+', '-']).unwrap_or(title);
            first.len() - space(title)..body.len()
        }
        BlockKind::Other if first.starts_with("[^") => {
            let note = first.split_once("]:").map_or(first, |(_, note)| note);
            let start = first.len() - space(note);
            // The empty lines below it are in the block, and a letter there
            // joins it to what follows.
            start..body.trim_end().len().max(start)
        }
        _ => 0..body.len(),
    }
}

/// A letter before the first bar of a table or after the last one is a cell
/// too many. The second row has the lines of the table.
fn cells(table: &str) -> Range<usize> {
    let first = table.lines().next().unwrap_or_default();
    let head = first.trim_start();
    let start = first.len() - head.strip_prefix('|').map_or(head.len(), space);
    let row = match table.rfind('\n') {
        Some(end) if table[..end].contains('\n') => end + 1,
        _ => 0,
    };
    let text = table[row..].lines().next().unwrap_or_default().trim_end();
    let text = text
        .strip_suffix('|')
        .filter(|text| !text.ends_with('\\'))
        .unwrap_or(text);
    start..(row + text.trim_end().len()).max(start)
}

/// A letter on a fence, or after the last one, takes the code block or the
/// formula apart and draws the rest of the note into it.
fn off_signs(source: &str, at: usize) -> usize {
    let mut options = markdown::ParseOptions::gfm();
    options.constructs.math_flow = true;
    let mut blocks = Vec::new();
    if let Ok(root) = crate::markdown_tree::to_mdast(source, &options) {
        signed_blocks(&root, &mut blocks);
    }
    for (block, table) in blocks {
        if table {
            if (block.start..=block.end).contains(&at) {
                let cells = cells(&source[block.clone()]);
                return at.clamp(block.start + cells.start, block.start + cells.end);
            }
            continue;
        }
        let Some(Fences { open, close }) = Fences::of(&source[block.clone()]) else {
            continue;
        };
        let (open, close) = (block.start + open, close.map(|at| block.start + at));
        if close.is_some_and(|close| (close..=block.end).contains(&at)) {
            return close.unwrap_or(at) - 1;
        }
        let line = source[..block.start].rfind('\n').map_or(0, |end| end + 1);
        if (line..=open).contains(&at) {
            // With no line between the fences, a letter names the language.
            if close == Some(open + 1) {
                return open;
            }
            // Behind the signs of the quotes or the list the block stands in.
            let text = source[open + 1..].lines().next().unwrap_or_default();
            let mut shown = text.trim_start_matches([' ', '\t']);
            for _ in source[line..block.start].matches('>') {
                shown = shown.strip_prefix('>').unwrap_or(shown);
                shown = shown.trim_start_matches([' ', '\t']);
            }
            return open + 1 + text.len() - shown.len();
        }
    }
    at
}

/// Code, formulas and tables, and whether it is a table.
fn signed_blocks(node: &Node, found: &mut Vec<(Range<usize>, bool)>) {
    if let (Node::Code(_) | Node::Math(_) | Node::Table(_), Some(at)) = (node, node.position()) {
        let table = matches!(node, Node::Table(_));
        found.push((at.start.offset..at.end.offset, table));
    }
    for child in node.children().into_iter().flatten() {
        signed_blocks(child, found);
    }
}

/// Where the first line of a code block or a formula ends and the last fence
/// begins.
struct Fences {
    open: usize,
    close: Option<usize>,
}

impl Fences {
    fn of(code: &str) -> Option<Self> {
        let fence = code.trim_start_matches(' ');
        let sign = ["```", "~~~", "$$"]
            .into_iter()
            .find(|sign| fence.starts_with(sign))?;
        // Four spaces make code of what stands after them.
        let open = (code.len() - fence.len() < 4).then(|| code.find('\n'))??;
        let last = code.rfind('\n')? + 1;
        let close = code[last..]
            .trim_start_matches([' ', '\t', '>'])
            .starts_with(sign)
            .then_some(last);
        Some(Self { open, close })
    }
}

/// The place in a closed code block, or in a footnote of plain words, that
/// shows at `point`, for a block drawn in `font` within `bounds`. `None` when
/// something else is drawn for it, such as a diagram.
pub(super) fn in_code(
    body: &str,
    font: &BlockFont,
    bounds: Bounds<Pixels>,
    point: Point<Pixels>,
    window: &Window,
) -> Option<usize> {
    let fences = Fences::of(body);
    // The words of a footnote. Signs and lines are not drawn as they are written.
    let note = body
        .starts_with("[^")
        .then(|| words(&BlockKind::Other, body))
        .filter(|note| {
            let sign = |c: char| c.is_ascii_punctuation() && !".,;?!()'\"-".contains(c);
            !body[note.clone()].contains(|c| sign(c) || c == '\n')
        });
    let (from, to, indent) = match &fences {
        Some(Fences { open, close }) => (
            open + 1,
            close.map_or(body.len(), |close| close - 1),
            body.len() - body.trim_start_matches(' ').len(),
        ),
        None if body.starts_with('\t') || body.starts_with("    ") => (0, body.len(), 4),
        // Without a note, only the first fence, with no line below it.
        None => note.as_ref().map(|note| (note.start, note.end, 0))?,
    };
    let mut at = from;
    let mut shown = Vec::new();
    for line in body.get(from..to)?.split('\n') {
        let text = match line.strip_prefix('\t') {
            Some(text) if fences.is_none() => text,
            _ => &line[line.bytes().take(indent).take_while(|b| *b == b' ').count()..],
        };
        shown.push((at + line.len() - text.len(), text));
        at += line.len() + 1;
    }
    let text = shown.iter().map(|(_, text)| *text).collect::<Vec<_>>();
    let text = SharedString::from(text.join("\n"));
    let run = TextRun {
        len: text.len(),
        font: gpui_kit::font(font.family.clone()),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    // The frame of the text view's code block. The name of a language takes a
    // line of its own above the code.
    let rem = window.rem_size();
    let language =
        fences.is_some_and(|fences| !body[..fences.open].trim_matches([' ', '`', '~']).is_empty());
    let is_note = note.is_some();
    let (left, right, top, bottom) = match note {
        // Beside its number.
        Some(_) => (px(30.), px(0.), rem / 8., rem / 8.),
        None => (
            rem + px(1.),
            rem + px(1.),
            px(if language { 29. } else { 15. }),
            px(15.),
        ),
    };
    let lines = window
        .text_system()
        .shape_text(
            text,
            px(font.size),
            &[run],
            Some(bounds.size.width - left - right),
            None,
        )
        .ok()?;
    let rows = |line: &WrappedLine| line.wrap_boundaries().len() + 1;
    let mut height =
        (bounds.size.height - top - bottom) / lines.iter().map(rows).sum::<usize>() as f32;
    let row = px(font.size * font.leading);
    // The number beside a footnote can be higher than the words.
    if is_note {
        height = height.min(row);
    }
    if (height - row).abs() > px(1.) {
        return None;
    }
    let mut y = (point.y - bounds.top() - top).max(px(0.));
    let last = lines.len() - 1;
    for (ix, (line, (start, _))) in lines.iter().zip(&shown).enumerate() {
        let below = height * rows(line) as f32;
        if y < below || ix == last {
            let place = gpui_kit::point(
                (point.x - bounds.left() - left).max(px(0.)),
                y.min(below - px(1.)),
            );
            let (Ok(ix) | Err(ix)) = line.closest_index_for_position(place, height);
            return Some(start + ix);
        }
        y -= below;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::safe;
    use crate::live_editor::{block_editable_body, parse_live_document};

    /// Where the caret goes from the start and from the end of the one block
    /// in `note`, shown as `|` in the text of the block.
    fn ends(note: &str) -> [String; 2] {
        let parsed = parse_live_document(note);
        let block = &parsed.blocks[0];
        let body = block_editable_body(&block.kind, &block.source);
        [0, body.len()].map(|at| {
            let mut shown = body.clone();
            shown.insert(safe(block, &body, at), '|');
            shown
        })
    }

    #[test]
    fn the_caret_stays_between_the_signs_of_a_block() {
        for (note, start, end) in [
            ("```\na\n\n```", "```\n|a\n\n```", "```\na\n|\n```"),
            ("```\n\n```", "```\n|\n```", "```\n|\n```"),
            // Nothing but fences: the first one still leaves a block.
            ("```\n```", "```|\n```", "```|\n```"),
            // Without its last fence.
            ("```\na", "```\n|a", "```\na|"),
            // Fences that are the text of the code.
            (
                "~~~\n```\na\n```\n~~~",
                "~~~\n|```\na\n```\n~~~",
                "~~~\n```\na\n```|\n~~~",
            ),
            (
                "    ```\n    a\n    ```",
                "|    ```\n    a\n    ```",
                "    ```\n    a\n    ```|",
            ),
            ("> ```\n> > a\n> ```", "```\n|> a\n```", "```\n> a|\n```"),
            (
                "| a |  |\n|---|--|",
                "| |a |  |\n|---|--|",
                "| a ||  |\n|---|--|",
            ),
            (
                "a | b\n-|-\n1 | \\|",
                "|a | b\n-|-\n1 | \\|",
                "a | b\n-|-\n1 | \\||",
            ),
            ("$$\nx\n$$", "$$\n|x\n$$", "$$\nx|\n$$"),
            ("> $$\n> x\n> $$", "$$\n|x\n$$", "$$\nx|\n$$"),
            (
                "> | a | b |\n> |---|---|",
                "| |a | b |\n|---|---|",
                "| a | b| |\n|---|---|",
            ),
            ("[^1]: Note.\n\n", "[^1]: |Note.\n", "[^1]: Note.|\n"),
            ("[^1]: \n\n", "[^1]: |\n", "[^1]: |\n"),
            ("Words.", "|Words.", "Words.|"),
            ("> [!tip]", "> [!tip]|", "> [!tip]|"),
        ] {
            assert_eq!(ends(note), [start, end], "{note}");
        }
    }
}
