//! Frontmatter properties: an key/value editor that
//! round-trips through the note's `--- YAML ---` block, plus a vault-wide
//! tag index (`tags:` frontmatter + inline `#tags`).

use crate::accessibility::ActionExt;
use crate::dialogs::{DialogExt, DialogSize};
use crate::document::Document;
use crate::settings::Language;
use crate::workspace_design::TypeScale as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::date_picker::{DatePicker, DatePickerEvent, DatePickerState, DateTime};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable, WindowExt};
use gpui_kit::*;
use serde_yaml::{Mapping, Value};
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::PathBuf;

// ------------------------------------------------------------------
// Frontmatter parsing / serialization
// ------------------------------------------------------------------

/// Byte range covering the whole `---\n…\n---` frontmatter block:
/// the opening delimiter through the closing delimiter's newline.
pub fn frontmatter_span(text: &str) -> Option<Range<usize>> {
    let first_nl = text.find('\n')?;
    if text[..first_nl].trim_end() != "---" {
        return None;
    }
    let mut offset = first_nl + 1;
    for line in text[offset..].split_inclusive('\n') {
        let trimmed = line.trim_end();
        if trimmed == "---" || trimmed == "..." {
            return Some(0..offset + line.len());
        }
        offset += line.len();
    }
    None
}

/// Where a command should insert when the caret still sits at byte 0, above
/// the properties. Text placed there would push the opening `---` off the
/// first line, and the whole block would stop being read as properties.
pub(crate) fn caret_below_frontmatter(text: &str, selection: &Range<usize>) -> Option<usize> {
    let span = frontmatter_span(text)?;
    (selection.start == 0 && selection.end == 0).then_some(span.end)
}

/// YAML body inside the frontmatter block (between the delimiters).
pub(crate) fn frontmatter_yaml(text: &str) -> Option<String> {
    let span = frontmatter_span(text)?;
    let mut body = String::new();
    let mut seen_open = false;
    for line in text[span].lines() {
        let trimmed = line.trim_end();
        if !seen_open {
            seen_open = trimmed == "---";
            continue;
        }
        if trimmed == "---" || trimmed == "..." {
            break;
        }
        body.push_str(line);
        body.push('\n');
    }
    Some(body)
}

/// Ordered top-level `key → value` pairs from the frontmatter block.
pub fn properties(text: &str) -> Vec<(String, Value)> {
    frontmatter_yaml(text)
        .and_then(|body| serde_yaml::from_str::<Mapping>(&body).ok())
        .map(|map| {
            map.into_iter()
                .filter_map(|(key, value)| key.as_str().map(|k| (k.to_string(), value)))
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn unreadable_message(language: Language) -> &'static str {
    language.text(
        "The properties of this note can't be read. Correct them in Source first.",
        "Egenskapene i notatet kan ikke leses. Rett dem i Kilde først.",
    )
}

/// The lines between the delimiters of the properties block.
pub(crate) fn yaml_range(text: &str) -> Option<Range<usize>> {
    let block = &text[frontmatter_span(text)?];
    Some(block.find('\n')? + 1..block.trim_end().rfind('\n')? + 1)
}

/// The properties in the lines of a block. Empty lines and comments are none.
pub(crate) fn yaml_mapping(raw: &str) -> Option<Mapping> {
    match serde_yaml::from_str(raw).ok()? {
        Value::Mapping(map) => Some(map),
        Value::Null
            if raw
                .lines()
                .all(|line| line.trim().is_empty() || line.trim_start().starts_with('#')) =>
        {
            Some(Mapping::new())
        }
        _ => None,
    }
}

/// Every property of a note, also those with a number for a name.
fn all_properties(text: &str) -> Mapping {
    yaml_range(text)
        .and_then(|range| yaml_mapping(&text[range]))
        .unwrap_or_default()
}

/// Whether a note begins with a properties block that can't be read, such as
/// one with a merge conflict in it, or one behind a byte order mark.
pub(crate) fn unreadable(text: &str) -> bool {
    match text.strip_prefix('\u{feff}') {
        Some(text) => frontmatter_span(text).is_some(),
        None => yaml_range(text).is_some_and(|range| yaml_mapping(&text[range]).is_none()),
    }
}

/// The line end a text uses.
fn line_end(text: &str) -> &'static str {
    let first = text.split_once('\n').map_or("", |(first, _)| first);
    if first.ends_with('\r') {
        "\r\n"
    } else {
        "\n"
    }
}

/// Where a value ends on its line. A `#` in quotes is data: a comment starts
/// only where all before it reads as the expected value.
pub(crate) fn value_end(raw: &str, value: &Value) -> Option<usize> {
    raw.match_indices('#')
        .map(|(i, _)| i)
        .chain([raw.len()])
        .find_map(|i| {
            let prefix = raw[..i].trim_end();
            (serde_yaml::from_str::<Value>(prefix).ok().as_ref() == Some(value))
                .then_some(prefix.len())
        })
}

/// The lines of one property and where its value starts, after the colon.
fn lines_of(raw: &str, key: &Value) -> Option<(Range<usize>, usize)> {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let first = raw.lines().find(|line| {
        let line = line.trim_start();
        !line.is_empty() && !line.starts_with('#')
    });
    let own = first.map_or(0, indent);
    let mut found: Option<(Range<usize>, usize)> = None;
    let mut next = 0;
    for line in raw.split_inclusive('\n') {
        let start = next;
        next += line.len();
        // A list may stand as far out as its name does, and so may the
        // bracket that ends one.
        let inner = line.trim_start();
        let belongs = indent(line) > own
            || inner.starts_with("- ")
            || inner.trim_end() == "-"
            || inner.starts_with([']', '}']);
        match &mut found {
            Some((lines, _)) if belongs => {
                if !inner.is_empty() {
                    lines.end = next;
                }
            }
            Some(_) if inner.is_empty() || inner.starts_with('#') => {}
            Some(_) => break,
            // The same name can stand in a part of another property.
            None if indent(line) != own => {}
            None => {
                let colon = line.match_indices(':').map(|(at, _)| at).find(|&at| {
                    line[at + 1..].starts_with([' ', '\t', '\r', '\n'])
                        && serde_yaml::from_str::<Value>(&line[..at]).ok().as_ref() == Some(key)
                });
                found = colon.map(|at| (start..next, start + at + 1));
            }
        }
    }
    found
}

/// The change to a note that gives the property `key` the name and value in
/// `to`, or takes it away. Every other line stays as it is written. `None`
/// when the properties can't be read, or another one would change with it.
pub(crate) fn property_edit(
    text: &str,
    key: &str,
    to: Option<(&str, &Value)>,
) -> Option<(Range<usize>, String)> {
    if unreadable(text) {
        return None;
    }
    let end = line_end(text);
    let field = |name: &str, value: &Value| -> Option<String> {
        let one = Mapping::from_iter([(Value::String(name.to_owned()), value.clone())]);
        let yaml = serde_yaml::to_string(&one).ok()?;
        Some(yaml.replace('\n', end))
    };
    let Some(range) = yaml_range(text) else {
        let Some((name, value)) = to else {
            return Some((0..0, String::new()));
        };
        // Below a byte order mark they would not be found again.
        let mark = text.len() - text.trim_start_matches('\u{feff}').len();
        let field = field(name, value)?;
        return Some((0..mark, format!("---{end}{field}---{end}{end}")));
    };
    let raw = &text[range.clone()];
    let before = yaml_mapping(raw)?;
    let old = before.get(key);
    if old == to.map(|(_, value)| value) && to.is_none_or(|(name, _)| name == key) {
        return Some((range.start..range.start, String::new()));
    }
    let mut expected = before.clone();
    if to.is_none_or(|(name, _)| name != key) {
        expected.shift_remove(key);
    }
    if let Some((name, value)) = to {
        if name != key && before.contains_key(name) {
            return None;
        }
        expected.insert(Value::String(name.to_owned()), value.clone());
    }

    let in_place = || -> Option<(Range<usize>, String)> {
        let Some(old) = old else {
            let (name, value) = to?;
            return Some((raw.len()..raw.len(), field(name, value)?));
        };
        let (lines, value_at) = lines_of(raw, &Value::String(key.to_owned()))?;
        let Some((name, value)) = to else {
            return Some((lines, String::new()));
        };
        let new = field(name, value)?;
        let written = raw[value_at..lines.end].trim_end_matches(['\r', '\n']);
        if !written.contains('\n') && new.matches('\n').count() == 1 {
            // On one line before and after: keep a comment behind it.
            let value = written.trim_start();
            if let Some(length) = value_end(value, old) {
                let rest = if value[length..].starts_with('#') {
                    " "
                } else {
                    ""
                };
                let until = value_at + written.len() - value.len() + length;
                let line = &raw[lines.clone()];
                let start = lines.start + line.len() - line.trim_start().len();
                return Some((start..until, new.trim_end().to_owned() + rest));
            }
        }
        Some((lines, new))
    };
    let fits = |(range, new): &(Range<usize>, String)| {
        let mut after = raw.to_owned();
        after.replace_range(range.clone(), new);
        yaml_mapping(&after).as_ref() == Some(&expected)
    };
    // `{a: 1}` and other rare forms are written anew, but never over a comment.
    let anew = || {
        let yaml = serde_yaml::to_string(&expected).ok()?;
        (!raw.contains('#')).then(|| (0..raw.len(), yaml.replace('\n', end)))
    };
    let (at, new) = in_place().filter(fits).or_else(|| anew().filter(fits))?;
    if expected.is_empty() {
        let mut after = raw.to_owned();
        after.replace_range(at.clone(), &new);
        if after.trim().is_empty() || after.trim() == "{}" {
            return Some((0..below_block(text), String::new()));
        }
    }
    Some((range.start + at.start..range.start + at.end, new))
}

/// Where a note goes on once its properties are gone: the empty line below
/// them goes too.
fn below_block(text: &str) -> usize {
    let end = frontmatter_span(text).map_or(0, |span| span.end);
    let rest = &text[end..];
    let empty = ["\r\n", "\n"].iter().find(|line| rest.starts_with(**line));
    end + empty.map_or(0, |line| line.len())
}

/// Whether every property is still there, with its value, after a change that
/// adds to them.
pub(crate) fn keeps_properties(text: &str, (range, new): &(Range<usize>, String)) -> bool {
    if unreadable(text) {
        return false;
    }
    if frontmatter_span(text).is_none() {
        return true;
    }
    let mut after = text.to_owned();
    after.replace_range(range.clone(), new);
    let now = all_properties(&after);
    !unreadable(&after)
        && all_properties(text)
            .iter()
            .all(|(key, value)| now.get(key) == Some(value))
}

/// Whether text typed at `at` would stand on the line that ends the
/// properties, which would end them no longer.
pub(crate) fn ends_properties(text: &str, at: usize) -> bool {
    frontmatter_span(text).is_some_and(|span| span.end == at) && !text[..at].ends_with('\n')
}

/// The block of properties to write into `text`, and the place it takes.
/// `None` takes the block away.
pub(crate) fn block_edit(text: &str, body: Option<&str>) -> (Range<usize>, String) {
    let end = line_end(text);
    let block = body.map(|body| {
        let body = body.trim_end_matches('\n').replace('\n', end);
        format!("---{end}{body}{end}---{end}")
    });
    match (frontmatter_span(text), block) {
        (Some(span), Some(block)) => (span, block),
        (Some(_), None) => (0..below_block(text), String::new()),
        (None, Some(block)) => (0..0, block + end),
        (None, None) => (0..0, String::new()),
    }
}

/// Whole-document equivalent of `Document::set_properties` for notes
/// that aren't open in an editor — splices a new frontmatter block into
/// `text` (`None` removes it) and returns the whole file.
pub fn splice_frontmatter(text: &str, body: Option<String>) -> String {
    let (range, block) = block_edit(text, body.as_deref());
    let mut text = text.to_owned();
    text.replace_range(range, &block);
    text
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum PropKind {
    Text,
    Bool,
    Number,
    List,
    Other,
}

fn kind_of(value: &Value) -> PropKind {
    match value {
        Value::Bool(_) => PropKind::Bool,
        Value::Number(_) => PropKind::Number,
        Value::Sequence(_) => PropKind::List,
        Value::String(_) | Value::Null => PropKind::Text,
        _ => PropKind::Other,
    }
}

fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => serde_yaml::to_string(other)
            .map(|s| s.trim_end().to_string())
            .unwrap_or_default(),
    }
}

/// Display form: lists become `a, b, c`, scalars their plain text.
pub(crate) fn display_value(value: &Value) -> String {
    match value {
        Value::Sequence(items) => items.iter().map(scalar_text).collect::<Vec<_>>().join(", "),
        other => scalar_text(other),
    }
}

/// Parse edited text back into a YAML value of the original kind.
/// Values that no longer parse as their kind fall back to strings.
fn value_from_text(kind: PropKind, raw: &str) -> Value {
    let raw = raw.trim();
    match kind {
        PropKind::Bool => raw
            .parse::<bool>()
            .map(Value::Bool)
            .unwrap_or_else(|_| Value::String(raw.into())),
        PropKind::Number => raw
            .parse::<i64>()
            .map(|n| Value::Number(n.into()))
            .or_else(|_| raw.parse::<f64>().map(|n| Value::Number(n.into())))
            .unwrap_or_else(|_| Value::String(raw.into())),
        PropKind::List => match crate::bases::typed(crate::bases::CellKind::List, raw) {
            Value::Null => Value::Sequence(Vec::new()),
            list => list,
        },
        PropKind::Other => {
            serde_yaml::from_str::<Value>(raw).unwrap_or_else(|_| Value::String(raw.into()))
        }
        PropKind::Text => Value::String(raw.into()),
    }
}

// ------------------------------------------------------------------
// Note tags — frontmatter `tags:` plus inline `#tags`.
// ------------------------------------------------------------------

/// All of one note's tags — `tags:` frontmatter plus inline `#tag`s,
/// deduplicated, bare names (no `#`). Bases expose this as `file.tags`.
pub fn note_tags(text: &str, props: &[(String, Value)]) -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    for tag in property_list(props, &["tags"]) {
        found.insert(tag);
    }
    for tag in inline_tags(text) {
        found.insert(tag);
    }
    found.into_iter().collect()
}

/// A note's first tag as written — the first `tags:` entry, else the
/// first inline `#tag`. The graph groups tag colors by it.
pub fn first_tag(text: &str) -> Option<String> {
    property_list(&properties(text), &["tags"])
        .into_iter()
        .next()
        .or_else(|| inline_tags(text).into_iter().next())
}

/// Tags and aliases both accept YAML sequences and comma-separated scalars.
/// If several names match, the first key in document order wins.
fn property_list(props: &[(String, Value)], names: &[&str]) -> Vec<String> {
    props
        .iter()
        .find(|(key, _)| names.contains(&key.as_str()))
        .map(|(_, value)| match value {
            Value::Sequence(items) => items.iter().map(scalar_text).collect::<Vec<_>>(),
            other => scalar_text(other)
                .split(',')
                .map(|s| s.trim().to_string())
                .collect(),
        })
        .unwrap_or_default()
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect()
}

/// An open `- [ ]` checkbox somewhere in the vault — one sidebar row.
#[derive(Debug, Clone)]
pub struct VaultTask {
    pub path: PathBuf,
    /// 1-based source line — the click target.
    pub line: usize,
    /// Task text after the marker.
    pub text: String,
    /// Parsed once per note change, shared by the agenda and reminder clock.
    pub plan: Option<crate::task_plan::Plan>,
}

/// Follows fenced code blocks line by line. A fence closes only on the same
/// character, at least as long as the opener, with no info string.
#[derive(Default)]
pub struct FenceTracker {
    open: Option<(char, usize)>,
}

impl FenceTracker {
    /// Feed the next line; true when it is a fence line or inside a fence.
    pub fn in_fence(&mut self, line: &str) -> bool {
        let trimmed = line.trim_start();
        let marker = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'));
        let run = marker.map_or(0, |m| trimmed.chars().take_while(|c| *c == m).count());
        let (Some(marker), true) = (marker, run >= 3) else {
            return self.open.is_some();
        };
        let rest = trimmed[run..].trim();
        match self.open {
            None if marker == '`' && rest.contains('`') => false,
            None => {
                self.open = Some((marker, run));
                true
            }
            Some((open, len)) => {
                if marker == open && run >= len && rest.is_empty() {
                    self.open = None;
                }
                true
            }
        }
    }
}

/// All open `- [ ]` checkboxes in one note's text as `(1-based line,
/// text)` pairs, in file order. Skips fenced blocks and `%%` comment
/// regions like the tag scan; done markers (`[x]`, `[/]`, …) don't
/// count. The vault caches this per note for the sidebar Tasks index.
pub fn open_task_lines(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut fences = FenceTracker::default();
    let mut in_comment = false;
    let start = frontmatter_span(text).map_or(0, |span| span.end);
    let line_offset = text[..start].lines().count();
    for (ix, line) in text[start..].lines().enumerate() {
        let trimmed = line.trim_start();
        if fences.in_fence(line) {
            continue;
        }
        // Inside a `%%` region a `%%` closes it; nothing else counts.
        if in_comment {
            if trimmed.contains("%%") {
                in_comment = false;
            }
            continue;
        }
        if let Some(text) = task_line_text(trimmed) {
            out.push((line_offset + ix + 1, text));
        }
        // An odd number of `%%` on the line leaves a comment open.
        if trimmed.matches("%%").count() % 2 == 1 {
            in_comment = true;
        }
    }
    out
}

/// The text after `- [ ]` / `* [ ]` / `+ [ ]`, or `None` when the line
/// isn't an open task (`[ ]x` without a space isn't a marker either).
fn task_line_text(trimmed: &str) -> Option<String> {
    let rest = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))?;
    let text = rest.strip_prefix("[ ]")?;
    if !text.is_empty() && !text.starts_with(' ') {
        return None;
    }
    Some(text.trim().to_string())
}

/// `aliases:` entries from frontmatter — sequence or comma-separated
/// scalar, same shapes `vault_tags` accepts.
pub fn frontmatter_aliases(text: &str) -> Vec<String> {
    aliases_from_properties(&properties(text))
}

pub(crate) fn aliases_from_properties(props: &[(String, Value)]) -> Vec<String> {
    property_list(props, &["aliases", "alias"])
}

/// `cssclasses:`/`cssclass:` frontmatter — the per-note styling
/// hook. Accepts a YAML list or a space/comma-separated string.
pub fn frontmatter_cssclasses(text: &str) -> Vec<String> {
    fn split(s: &str) -> Vec<String> {
        s.split(|c: char| c.is_whitespace() || c == ',')
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect()
    }
    properties(text)
        .into_iter()
        .find(|(key, _)| key == "cssclasses" || key == "cssclass")
        .map(|(_, value)| match value {
            Value::Sequence(items) => items.iter().flat_map(|i| split(&scalar_text(i))).collect(),
            other => split(&scalar_text(&other)),
        })
        .unwrap_or_default()
}

/// Inline `#tags` outside fenced code, inline `code` and `%%` comments —
/// same state machine `preview::rewrite_line` uses so the index and the
/// rendered links agree on what counts as a tag.
fn inline_tags(text: &str) -> Vec<String> {
    inline_tag_spans(text)
        .into_iter()
        .map(|(_, tag)| tag)
        .collect()
}

/// Byte range + name of every inline `#tag` — the tag index maps to
/// names; tag renames edit the ranges directly.
fn inline_tag_spans(text: &str) -> Vec<(Range<usize>, String)> {
    let mut tags = Vec::new();
    let mut in_fence = false;
    let mut in_comment = false;
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let bytes = line.as_bytes();
        let mut ix = 0;
        let mut in_code = false;
        // `ix` always sits on a char boundary — it advances by len_utf8.
        while ix < bytes.len() {
            let ch = line[ix..].chars().next().unwrap();
            if in_comment {
                if line[ix..].starts_with("%%") {
                    in_comment = false;
                    ix += 1;
                }
                ix += ch.len_utf8();
                continue;
            }
            if ch == '`' {
                in_code = !in_code;
                ix += 1;
                continue;
            }
            if in_code {
                ix += ch.len_utf8();
                continue;
            }
            if line[ix..].starts_with("%%") {
                in_comment = true;
                ix += 2;
                continue;
            }
            // `#anchor`s inside `[[wikilinks]]` and `[l](urls)` are link
            // targets, not tags.
            if line[ix..].starts_with("[[") {
                ix += line[ix + 2..].find("]]").map(|e| 2 + e + 2).unwrap_or(2);
                continue;
            }
            if line[ix..].starts_with("](") {
                ix += line[ix + 2..].find(')').map(|e| 2 + e + 1).unwrap_or(2);
                continue;
            }
            let bounded = ix == 0
                || bytes[ix - 1].is_ascii_whitespace()
                || (bytes[ix - 1].is_ascii_punctuation() && bytes[ix - 1] != b'#');
            if ch == '#' && bounded {
                let rest = &line[ix + 1..];
                let tag_len: usize = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_' || *c == '/')
                    .map(char::len_utf8)
                    .sum();
                let tag = &rest[..tag_len];
                // `#123`-style digits, `#` runs and trailing `/` aren't tags.
                let first = tag.chars().next();
                if !tag.is_empty()
                    && !tag.ends_with('/')
                    && first.is_some_and(|c| c.is_alphabetic() || c == '_')
                {
                    tags.push((offset + ix..offset + ix + 1 + tag_len, tag.to_string()));
                }
                ix += 1 + tag_len;
            } else {
                ix += ch.len_utf8();
            }
        }
        offset += line.len();
    }
    tags
}

/// Edits renaming tag `old` → `new` throughout `text`: inline `#old`
/// and `#old/sub` (→ `#new`/`#new/sub`) plus `tags:` frontmatter
/// entries written without the `#`. Tag characters only — `old` must
/// already be a bare tag name.
pub fn tag_rename_edits(text: &str, old: &str, new: &str) -> Vec<(Range<usize>, String)> {
    let mut edits = Vec::new();
    for (span, tag) in inline_tag_spans(text) {
        if tag == old {
            edits.push((span.start + 1..span.end, new.to_string()));
        } else if let Some(suffix) = tag.strip_prefix(&format!("{old}/")) {
            edits.push((span.start + 1..span.end, format!("{new}/{suffix}")));
        }
    }
    // `tags:` frontmatter — same swap on each bare token (the `- `
    // list item or `tags: [a, b]` inline list), nested `old/x` kept.
    if let Some(fm) = frontmatter_span(text) {
        let mut offset = fm.start;
        let mut in_tags = false;
        for line in text[fm].split_inclusive('\n') {
            let t = line.trim_start();
            if in_tags && (t.starts_with("- ") || t.trim_end().is_empty()) {
                tag_token_edits(line, offset, old, new, &mut edits);
            } else if let Some(values) = t.strip_prefix("tags:") {
                in_tags = true;
                let start = offset + line.len() - values.len();
                tag_token_edits(values, start, old, new, &mut edits);
            } else if !t.trim_end().is_empty() {
                in_tags = false;
            }
            offset += line.len();
        }
    }
    edits.sort_by_key(|(r, _)| r.start);
    // `"#tag"` in the properties is found both ways.
    edits.dedup();
    edits
}

/// Token-bounded `old`/`old/sub` → `new`/`new/sub` inside `slice` —
/// scans tag characters only, so `,`, `]`, `'` and `- ` boundaries are
/// left alone.
fn tag_token_edits(
    slice: &str,
    base: usize,
    old: &str,
    new: &str,
    out: &mut Vec<(Range<usize>, String)>,
) {
    let mut i = 0;
    while i < slice.len() {
        let start = i;
        while i < slice.len() {
            let c = slice[i..].chars().next().unwrap();
            if !(c.is_alphanumeric() || c == '-' || c == '_' || c == '/') {
                break;
            }
            i += c.len_utf8();
        }
        if i == start {
            i += slice[i..].chars().next().unwrap().len_utf8();
            continue;
        }
        let token = &slice[start..i];
        if let Some(suffix) = token
            .strip_prefix(old)
            .filter(|s| s.is_empty() || s.starts_with('/'))
        {
            out.push((base + start..base + i, format!("{new}{suffix}")));
        }
    }
}

// ------------------------------------------------------------------
// Vault property schema — inferred controls and value suggestions.
// ------------------------------------------------------------------

/// The control a property row offers, inferred from how the vault uses the key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PropertyControl {
    /// A plain text field.
    Plain,
    /// A true/false toggle.
    Bool,
    /// A date picker.
    Date,
    /// A text field with the key's known values offered as chips.
    Select,
}

/// Per-key controls and value suggestions, inferred from the vault's notes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PropertySchema {
    /// Every key seen in frontmatter, sorted.
    pub keys: Vec<String>,
    controls: BTreeMap<String, PropertyControl>,
    suggestions: BTreeMap<String, Vec<String>>,
}

/// Distinct values offered before a text key stops looking like a choice.
const MAX_SUGGESTIONS: usize = 12;
/// Values longer than this are free text, not choices.
const MAX_SUGGESTION_CHARS: usize = 40;

impl PropertySchema {
    /// The control to use for `key`, falling back to the current value's own
    /// kind when the vault has not seen the key before.
    pub fn control_for(&self, key: &str, value: &Value) -> PropertyControl {
        if let Some(control) = self.controls.get(key) {
            return *control;
        }
        match value {
            Value::Bool(_) => PropertyControl::Bool,
            Value::String(text) if parse_iso_date(text).is_some() => PropertyControl::Date,
            _ => PropertyControl::Plain,
        }
    }

    /// Known values for a text key, for use as chips. Empty when unknown.
    pub fn suggestions_for(&self, key: &str) -> &[String] {
        self.suggestions.get(key).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// Controls and suggestions inferred from the notes' frontmatter. The
/// vault builds its schema from cached properties; this reads from disk
/// and serves as the reference for tests.
#[cfg(test)]
pub fn vault_schema(notes: &[PathBuf]) -> PropertySchema {
    schema_from_properties(
        notes
            .iter()
            .filter(|path| path.extension().and_then(|extension| extension.to_str()) == Some("md"))
            .filter_map(|path| std::fs::read_to_string(path).ok())
            .flat_map(|text| properties(&text)),
    )
}

/// Builds the schema from `(key, value)` pairs already read from
/// frontmatter, so callers with cached properties skip the disk.
pub fn schema_from_properties(pairs: impl IntoIterator<Item = (String, Value)>) -> PropertySchema {
    let mut tallies: BTreeMap<String, KindTally> = BTreeMap::new();
    for (key, value) in pairs {
        tallies.entry(key).or_default().observe(&value);
    }
    let mut schema = PropertySchema::default();
    for (key, tally) in tallies {
        schema.controls.insert(key.clone(), tally.control());
        if let Some(values) = tally.suggestions() {
            schema.suggestions.insert(key.clone(), values);
        }
        schema.keys.push(key);
    }
    schema
}

/// `YYYY-MM-DD` or `YYYY/MM/DD`, the shapes date properties use.
fn parse_iso_date(text: &str) -> Option<chrono::NaiveDate> {
    let text = text.trim();
    ["%Y-%m-%d", "%Y/%m/%d"]
        .into_iter()
        .find_map(|format| chrono::NaiveDate::parse_from_str(text, format).ok())
}

#[derive(Default)]
struct KindTally {
    bools: usize,
    dates: usize,
    texts: usize,
    scalars: usize,
    values: BTreeMap<String, usize>,
}

impl KindTally {
    fn observe(&mut self, value: &Value) {
        match value {
            Value::Bool(_) => self.bools += 1,
            Value::String(text) => {
                if parse_iso_date(text).is_some() {
                    self.dates += 1;
                } else {
                    self.texts += 1;
                }
                if text.chars().count() <= MAX_SUGGESTION_CHARS {
                    *self.values.entry(text.clone()).or_default() += 1;
                }
            }
            Value::Null => {}
            Value::Number(_) | Value::Sequence(_) | Value::Mapping(_) | Value::Tagged(_) => {
                self.scalars += 1
            }
        }
    }

    fn control(&self) -> PropertyControl {
        let (count, control) = [
            (self.bools, PropertyControl::Bool),
            (self.dates, PropertyControl::Date),
            (self.texts, PropertyControl::Select),
            (self.scalars, PropertyControl::Plain),
        ]
        .into_iter()
        .max_by_key(|(count, _)| *count)
        .unwrap();
        if count == 0 {
            return PropertyControl::Plain;
        }
        match control {
            PropertyControl::Select if !(2..=MAX_SUGGESTIONS).contains(&self.values.len()) => {
                PropertyControl::Plain
            }
            control => control,
        }
    }

    fn suggestions(&self) -> Option<Vec<String>> {
        if self.values.is_empty() || self.values.len() > MAX_SUGGESTIONS {
            return None;
        }
        let mut ranked = self
            .values
            .iter()
            .map(|(value, count)| (value.clone(), *count))
            .collect::<Vec<_>>();
        ranked.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
        Some(ranked.into_iter().map(|(value, _)| value).collect())
    }
}

/// The parse kind a control writes back as: booleans stay booleans, dates and
/// selects are strings (or lists), everything else keeps the value's own kind.
fn kind_for(control: PropertyControl, value: &Value) -> PropKind {
    match control {
        PropertyControl::Bool => PropKind::Bool,
        PropertyControl::Date => PropKind::Text,
        PropertyControl::Select => match value {
            Value::Sequence(_) => PropKind::List,
            _ => PropKind::Text,
        },
        PropertyControl::Plain => kind_of(value),
    }
}

/// The parse kind for a row: an existing value keeps its own YAML type, and a
/// key with no value yet takes the control's kind.
fn initial_control_value(control: PropertyControl, value: &str) -> String {
    if control == PropertyControl::Bool && value.trim().is_empty() {
        "false".to_string()
    } else {
        value.to_string()
    }
}

/// The text shown for an existing property. Only a missing value (`Null`)
/// takes the control's default; an existing empty string stays as it is.
fn row_value_text(control: PropertyControl, value: &Value) -> String {
    match value {
        Value::Null => initial_control_value(control, ""),
        _ => display_value(value),
    }
}

fn row_kind(control: PropertyControl, value: &Value) -> PropKind {
    match value {
        Value::Null => kind_for(control, value),
        _ => kind_of(value),
    }
}

/// Notes without frontmatter keep this row in the space above the title. It
/// shows with the pointer or keyboard focus and is always in the
/// accessibility tree.
pub(crate) fn add_property_row(id: &'static str, language: Language, cx: &App) -> Stateful<Div> {
    let theme = cx.theme().colors;
    div()
        .id(id)
        .named_action(
            language.text("Add property", "Legg til egenskap"),
            theme.ring,
        )
        .w_full()
        .h(px(24.))
        .flex()
        .items_center()
        .rounded(cx.theme().radius)
        .cursor_pointer()
        .text_size(crate::workspace_design::Metrics::get(cx).label)
        .text_color(theme.muted_foreground)
        .opacity(0.)
        .hover(|row| row.opacity(1.).text_color(theme.foreground))
        .focus_visible(move |row| row.opacity(1.).border_2().border_color(theme.ring))
        .child(language.text("+ Add property", "+ Legg til egenskap"))
}

// ------------------------------------------------------------------
// Properties panel — rows of typed key/value controls, applied on commit.
// ------------------------------------------------------------------

/// A row of the dialog as it stands: the name its property had when the
/// dialog opened, the name now, and the value.
type Edited = (Option<String>, String, Value);

/// What to write for one property: its new name and value, or `None` to take
/// it away.
type Change = (String, Option<(String, Value)>);

/// What was changed in the dialog. Another program can have changed the note
/// while it was open: what that wrote stays. `None` when both changed the
/// same property.
fn changes(
    before: &Mapping,
    opened: &Mapping,
    rows: &[Edited],
    now: &Mapping,
) -> Option<Vec<Change>> {
    let same = |key: &str| now.get(key) == before.get(key);
    let (mut gone, mut renames, mut set) = (Vec::new(), Vec::new(), Vec::new());
    for key in opened.keys().filter_map(Value::as_str) {
        if rows.iter().all(|(was, ..)| was.as_deref() != Some(key)) && now.contains_key(key) {
            if !same(key) {
                return None;
            }
            gone.push((key.to_owned(), None));
        }
    }
    for (was, key, value) in rows {
        // A value nobody touched keeps the form it has in the note.
        let written = was.as_deref().filter(|was| opened.get(was) == Some(value));
        let value = written.and_then(|was| before.get(was)).unwrap_or(value);
        let to = Some((key.clone(), value.clone()));
        let renamed = was.as_ref().filter(|was| *was != key);
        if renamed.is_none() && written.is_some() {
            continue;
        }
        if !same(key) && now.get(key) != Some(value) || renamed.is_some_and(|was| !same(was)) {
            return None;
        }
        match renamed {
            Some(was) if now.contains_key(key) => {
                gone.push((was.clone(), None));
                set.push((key.clone(), to));
            }
            Some(was) => renames.push((was.clone(), to)),
            None => set.push((key.clone(), to)),
        }
    }
    // Two properties can have traded names. What goes, goes last: the block
    // is taken away with its last property.
    gone.retain(|(key, _): &Change| set.iter().all(|(name, _): &Change| name != key));
    Some([renames, set, gone].concat())
}

/// The note with every change made. `None` when one of them can't be.
fn with_changes(text: &str, changes: &[Change]) -> Option<String> {
    let mut text = text.to_owned();
    for (key, to) in changes {
        let to = to.as_ref().map(|(name, value)| (name.as_str(), value));
        let (range, new) = property_edit(&text, key, to)?;
        text.replace_range(range, &new);
    }
    Some(text)
}

struct PropRow {
    /// The property's name when the dialog opened. `None` for a new one.
    was: Option<String>,
    key: Entity<InputState>,
    value: Entity<InputState>,
    /// Whether one line of text can hold the value. If not, it is changed in
    /// the note.
    editable: bool,
    kind: PropKind,
    control: PropertyControl,
    date_state: Option<Entity<DatePickerState>>,
}

pub struct PropertiesPanel {
    language: Language,
    doc: Entity<Document>,
    rows: Vec<PropRow>,
    /// The note's properties when the dialog opened, and the same as the
    /// rows had them, to tell what was changed here.
    before: Mapping,
    opened: Mapping,
    /// Why **Apply** wrote nothing.
    problem: Option<&'static str>,
    schema: PropertySchema,
    _subscriptions: Vec<Subscription>,
}

impl PropertiesPanel {
    fn new(
        doc: Entity<Document>,
        schema: PropertySchema,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = doc.read(cx).editor.read(cx).value().to_string();
        let mut subscriptions = Vec::new();
        let before = all_properties(&text);
        let rows: Vec<PropRow> = properties(&text)
            .into_iter()
            .map(|(key, value)| {
                let control = schema.control_for(&key, &value);
                // Keep an existing value's own YAML type; infer the type from
                // the control only when the note has no value yet. Otherwise a
                // mixed-type key (e.g. one note with `status: 42`) would be
                // rewritten as a string just by applying the dialog.
                let kind = row_kind(control, &value);
                let mut row = Self::make_row(
                    &key,
                    &row_value_text(control, &value),
                    kind,
                    control,
                    window,
                    cx,
                    &mut subscriptions,
                );
                row.editable = crate::bases::fits_a_field(&value);
                row.was = Some(key);
                row
            })
            .collect();
        let opened = Self::edited(&rows, cx)
            .into_iter()
            .map(|(_, key, value)| (Value::String(key), value))
            .collect();
        Self {
            doc,
            rows,
            before,
            opened,
            problem: None,
            language,
            schema,
            _subscriptions: subscriptions,
        }
    }

    fn make_row(
        key: &str,
        value: &str,
        kind: PropKind,
        control: PropertyControl,
        window: &mut Window,
        cx: &mut Context<Self>,
        subscriptions: &mut Vec<Subscription>,
    ) -> PropRow {
        let key_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("name");
            state.set_value(key.to_string(), window, cx);
            state
        });
        let value_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("value");
            state.set_value(value.to_string(), window, cx);
            state
        });
        // A key chosen or typed after the row was built must still pick up the
        // inferred control (e.g. a boolean key added from a chip gets a toggle).
        subscriptions.push(cx.subscribe_in(&key_input, window, {
            let key_input = key_input.clone();
            move |panel, _input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    panel.refresh_row_control(&key_input, window, cx);
                }
            }
        }));
        let date_state = (control == PropertyControl::Date).then(|| {
            let state = cx.new(|cx| DatePickerState::new(window, cx));
            if let Some(date) = parse_iso_date(value) {
                state.update(cx, |state, cx| state.set_date(date, window, cx));
            }
            subscriptions.push(cx.subscribe_in(&state, window, {
                let value_input = value_input.clone();
                move |_panel, _state, event: &DatePickerEvent, window, cx| {
                    if let DatePickerEvent::Change(DateTime::Single(Some(when))) = event {
                        let iso = when.date().format("%Y-%m-%d").to_string();
                        value_input.update(cx, |input, cx| input.set_value(iso, window, cx));
                    }
                }
            }));
            state
        });
        PropRow {
            was: None,
            key: key_input,
            value: value_input,
            editable: true,
            kind,
            control,
            date_state,
        }
    }

    /// Recompute a row's control after its key changes — and, while the value
    /// is still empty, its parse kind — so a key taken from the vault schema
    /// gets the inferred editor.
    fn refresh_row_control(
        &mut self,
        key: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .rows
            .iter()
            .position(|row| row.key.entity_id() == key.entity_id())
        else {
            return;
        };
        let key_text = self.rows[index].key.read(cx).value().trim().to_string();
        let value_empty = self.rows[index].value.read(cx).value().trim().is_empty();
        let control = self.schema.control_for(&key_text, &Value::Null);
        let mut changed = self.rows[index].control != control;
        self.rows[index].control = control;
        if value_empty {
            let value = initial_control_value(control, "");
            if !value.is_empty() {
                self.rows[index]
                    .value
                    .update(cx, |input, cx| input.set_value(value, window, cx));
                changed = true;
            }
            let kind = row_kind(control, &Value::Null);
            if self.rows[index].kind != kind {
                self.rows[index].kind = kind;
                changed = true;
            }
        }
        if control == PropertyControl::Date && self.rows[index].date_state.is_none() {
            let state = cx.new(|cx| DatePickerState::new(window, cx));
            let value_input = self.rows[index].value.clone();
            self._subscriptions.push(cx.subscribe_in(&state, window, {
                move |_panel, _state, event: &DatePickerEvent, window, cx| {
                    if let DatePickerEvent::Change(DateTime::Single(Some(when))) = event {
                        let iso = when.date().format("%Y-%m-%d").to_string();
                        value_input.update(cx, |input, cx| input.set_value(iso, window, cx));
                    }
                }
            }));
            self.rows[index].date_state = Some(state);
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    fn add_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut subscriptions = Vec::new();
        let row = Self::make_row(
            "",
            "",
            PropKind::Text,
            PropertyControl::Plain,
            window,
            cx,
            &mut subscriptions,
        );
        row.key.update(cx, |input, cx| input.focus(window, cx));
        self.rows.push(row);
        self._subscriptions.extend(subscriptions);
        cx.notify();
    }

    fn edited(rows: &[PropRow], cx: &App) -> Vec<Edited> {
        rows.iter()
            .map(|row| {
                let value = value_from_text(row.kind, &row.value.read(cx).value());
                let key = row.key.read(cx).value().trim().to_string();
                (row.was.clone(), key, value)
            })
            .filter(|(_, key, _)| !key.is_empty())
            .collect()
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.doc.read(cx).editor.read(cx).value();
        let rows = Self::edited(&self.rows, cx);
        let changes = changes(&self.before, &self.opened, &rows, &all_properties(&text));
        let problem = if unreadable(&text) {
            unreadable_message(self.language)
        } else if let Some(changes) = changes {
            if let Some(now) = with_changes(&text, &changes) {
                self.doc
                    .update(cx, |doc, cx| doc.change_properties(&now, window, cx));
                window.close_dialog(cx);
                return;
            }
            self.language.text(
                "These properties can't be changed here. Change them in Source.",
                "Disse egenskapene kan ikke endres her. Endre dem i Kilde.",
            )
        } else {
            self.language.text(
                "A property you changed here also changed in the note. Close this and open it again.",
                "En egenskap du endret her, ble også endret i notatet. Lukk og åpne på nytt.",
            )
        };
        self.problem = Some(problem);
        cx.notify();
    }
}

impl Render for PropertiesPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let this = cx.entity();
        let language = self.language;
        let mut list = v_flex().w_full().gap_2();
        for (ix, row) in self.rows.iter().enumerate() {
            let key_text = row.key.read(cx).value().trim().to_string();
            let key_label = format!(
                "{} {}",
                language.text("Property name", "Navn på egenskap"),
                ix + 1
            );
            let property = if key_text.is_empty() {
                key_label.clone()
            } else {
                key_text.clone()
            };
            let key_suggestions = if key_text.is_empty() {
                self.schema.keys.clone()
            } else {
                Vec::new()
            };
            let select_suggestions = if row.control == PropertyControl::Select && row.editable {
                self.schema.suggestions_for(&key_text).to_vec()
            } else {
                Vec::new()
            };

            let mut value_cell = v_flex().w_full().gap_1();
            match row.control {
                _ if !row.editable => {
                    value_cell = value_cell
                        .child(
                            Input::new(&row.value)
                                .aria_label(format!(
                                    "{} {property}",
                                    language.text("Value for", "Verdi for")
                                ))
                                .disabled(true),
                        )
                        .child(
                            div()
                                .text_caption()
                                .text_color(theme.muted_foreground)
                                .child(language.text(
                                    "Has several lines or parts. Change it in the note.",
                                    "Har flere linjer eller deler. Endre det i notatet.",
                                )),
                        );
                }
                PropertyControl::Bool => {
                    let on = row
                        .value
                        .read(cx)
                        .value()
                        .trim()
                        .eq_ignore_ascii_case("true");
                    let target = row.value.clone();
                    value_cell = value_cell.child(
                        Button::new(("prop-bool", ix))
                            .accessibility_label(property.clone())
                            .toggled(on)
                            .small()
                            .icon(if on {
                                assets::IconName::Check
                            } else {
                                assets::IconName::X
                            })
                            .label(if on {
                                language.text("Yes", "Ja")
                            } else {
                                language.text("No", "Nei")
                            })
                            .on_click({
                                let this = this.clone();
                                move |_, window, cx| {
                                    let next = if on { "false" } else { "true" };
                                    target
                                        .update(cx, |input, cx| input.set_value(next, window, cx));
                                    // The label and `on` are captured per render;
                                    // repaint so the next click toggles back.
                                    this.update(cx, |_panel, cx| cx.notify());
                                }
                            }),
                    );
                }
                PropertyControl::Date => {
                    if let Some(state) = &row.date_state {
                        value_cell = value_cell.child(
                            div()
                                .id(("prop-date", ix))
                                .role(Role::Group)
                                .aria_label(property.clone())
                                .aria_value(row.value.read(cx).value())
                                .w_full()
                                .child(DatePicker::new(state)),
                        );
                    }
                }
                PropertyControl::Select | PropertyControl::Plain => {
                    value_cell = value_cell.child(
                        Input::new(&row.value)
                            .aria_label(format!(
                                "{} {property}",
                                language.text("Value for", "Verdi for")
                            ))
                            .appearance(true),
                    );
                }
            }
            if row.kind == PropKind::List && row.editable {
                value_cell = value_cell.child(
                    div()
                        .text_caption()
                        .text_color(theme.muted_foreground)
                        .child(
                            language
                                .text("Separate items with commas.", "Skill elementer med komma."),
                        ),
                );
            }
            if !select_suggestions.is_empty() {
                let target = row.value.clone();
                value_cell = value_cell.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            div()
                                .text_caption()
                                .text_color(theme.muted_foreground)
                                .child(language.text("Suggestions", "Forslag")),
                        )
                        .children(select_suggestions.into_iter().enumerate().map(
                            move |(chip_ix, value)| {
                                let target = target.clone();
                                let picked = value.clone();
                                Button::new(("prop-value-chip", ix * 100 + chip_ix))
                                    .ghost()
                                    .small()
                                    .label(picked.clone())
                                    .on_click(move |_, window, cx| {
                                        target.update(cx, |input, cx| {
                                            input.set_value(picked.clone(), window, cx)
                                        });
                                    })
                                    .into_any_element()
                            },
                        )),
                );
            }

            let mut key_cell = v_flex()
                .w(px(150.))
                .gap_1()
                .child(Input::new(&row.key).aria_label(key_label).appearance(true));
            if !key_suggestions.is_empty() {
                let target = row.key.clone();
                let panel = this.clone();
                key_cell = key_cell.child(
                    h_flex().w_full().flex_wrap().gap_1().children(
                        key_suggestions
                            .into_iter()
                            .take(MAX_SUGGESTIONS)
                            .enumerate()
                            .map(move |(chip_ix, value)| {
                                let target = target.clone();
                                let panel = panel.clone();
                                let picked = value.clone();
                                Button::new(("prop-key-chip", ix * 100 + chip_ix))
                                    .ghost()
                                    .small()
                                    .label(picked.clone())
                                    .on_click(move |_, window, cx| {
                                        target.update(cx, |input, cx| {
                                            input.set_value(picked.clone(), window, cx)
                                        });
                                        // set_value does not emit InputEvent::Change.
                                        panel.update(cx, |panel, cx| {
                                            panel.refresh_row_control(&target, window, cx);
                                        });
                                    })
                                    .into_any_element()
                            }),
                    ),
                );
            }

            list = list.child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_start()
                    .child(key_cell)
                    .child(div().flex_1().child(value_cell))
                    .child(
                        Button::new(("prop-delete", ix))
                            .ghost()
                            .small()
                            .icon(assets::IconName::Close)
                            .accessibility_label(format!(
                                "{} {property}",
                                language.text("Remove", "Fjern")
                            ))
                            .on_click({
                                let this = this.clone();
                                move |_, window, cx| {
                                    this.update(cx, |panel, cx| {
                                        panel.rows.remove(ix);
                                        if let Some(row) =
                                            panel.rows.get(ix).or_else(|| panel.rows.last())
                                        {
                                            row.key.update(cx, |input, cx| input.focus(window, cx));
                                        } else {
                                            window.focus_next(cx);
                                        }
                                        cx.notify();
                                    });
                                }
                            }),
                    ),
            );
        }
        v_flex()
            .w_full()
            .gap_2()
            .child(
                gpui_kit::component::scroll::ScrollableElement::overflow_y_scrollbar(
                    list.max_h(px(320.)),
                ),
            )
            .children(
                self.problem
                    .map(|problem| crate::dialogs::problem("properties-problem", problem, cx)),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .child(
                        Button::new("add-property")
                            .ghost()
                            .icon(assets::IconName::Plus)
                            .label(language.text("Add property", "Legg til egenskap"))
                            .on_click({
                                let this = this.clone();
                                move |_, window, cx| {
                                    this.update(cx, |panel, cx| panel.add_row(window, cx));
                                }
                            }),
                    )
                    .child(
                        Button::new("apply-properties")
                            .primary()
                            .label(language.text("Apply", "Bruk"))
                            .on_click({
                                let this = this.clone();
                                move |_, window, cx| {
                                    this.update(cx, |panel, cx| panel.apply(window, cx));
                                }
                            }),
                    ),
            )
    }
}

/// Open the properties dialog for `doc`, using `schema` for typed controls.
pub fn open_properties(
    doc: Entity<Document>,
    schema: PropertySchema,
    language: Language,
    window: &mut Window,
    cx: &mut App,
) {
    let panel = cx.new(|cx| PropertiesPanel::new(doc, schema, language, window, cx));
    window.open_dialog(cx, move |dialog, _window, cx| {
        dialog
            .named_dialog(
                language.text("Properties", "Egenskaper"),
                DialogSize::Medium,
                language,
                cx,
            )
            .overlay_closable(true)
            .child(panel.clone())
    });
}

#[cfg(test)]
mod tests {
    use super::{
        caret_below_frontmatter, initial_control_value, row_kind, row_value_text, value_from_text,
        vault_schema, PropKind, PropertyControl,
    };
    use serde_yaml::{Mapping, Value};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_vault() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "rista-properties-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn commands_at_an_untouched_caret_stay_below_the_properties() {
        let raw = "---\ntags: [a]\n---\n\n# Title\n";
        assert_eq!(caret_below_frontmatter(raw, &(0..0)), Some(18));
        assert_eq!(&raw[18..], "\n# Title\n");
        // A caret or selection someone placed stays where it is.
        assert_eq!(caret_below_frontmatter(raw, &(20..20)), None);
        assert_eq!(caret_below_frontmatter(raw, &(0..9)), None);
        assert_eq!(caret_below_frontmatter("# Title\n", &(0..0)), None);
    }

    #[test]
    fn schema_infers_bool_date_and_select_controls() {
        let root = temp_vault();
        std::fs::write(
            root.join("a.md"),
            "---\ndone: true\ndue: 2026-01-02\nstatus: Draft\n---\nbody\n",
        )
        .unwrap();
        std::fs::write(
            root.join("b.md"),
            "---\ndone: false\ndue: 2026-02-03\nstatus: Done\n---\nbody\n",
        )
        .unwrap();
        std::fs::write(root.join("c.md"), "---\nstatus: Draft\n---\nbody\n").unwrap();
        let schema = vault_schema(&[root.join("a.md"), root.join("b.md"), root.join("c.md")]);
        assert_eq!(
            schema.keys,
            vec!["done".to_string(), "due".to_string(), "status".to_string()]
        );
        assert_eq!(
            schema.control_for("done", &Value::Bool(true)),
            PropertyControl::Bool
        );
        assert_eq!(
            schema.control_for("due", &Value::String("2026-01-02".into())),
            PropertyControl::Date
        );
        assert_eq!(
            schema.control_for("status", &Value::String("Draft".into())),
            PropertyControl::Select
        );
        assert_eq!(
            schema.suggestions_for("status").to_vec(),
            vec!["Draft".to_string(), "Done".to_string()]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn many_unique_values_stay_plain() {
        let root = temp_vault();
        let paths = (0..20)
            .map(|index| {
                let path = root.join(format!("n{index}.md"));
                std::fs::write(&path, format!("---\ntitle: Note {index}\n---\nbody\n")).unwrap();
                path
            })
            .collect::<Vec<_>>();
        let schema = vault_schema(&paths);
        assert_eq!(
            schema.control_for("title", &Value::String("Note".into())),
            PropertyControl::Plain
        );
        assert!(schema.suggestions_for("title").is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unknown_keys_fall_back_to_the_value_kind() {
        let schema = vault_schema(&[]);
        assert_eq!(
            schema.control_for("drafted", &Value::Bool(true)),
            PropertyControl::Bool
        );
        assert_eq!(
            schema.control_for("when", &Value::String("2026-03-04".into())),
            PropertyControl::Date
        );
        assert_eq!(
            schema.control_for("note", &Value::String("free".into())),
            PropertyControl::Plain
        );
    }

    #[test]
    fn existing_values_keep_their_own_kind() {
        // A Select control must not retype an existing number.
        assert_eq!(
            row_kind(PropertyControl::Select, &Value::Number(42i64.into())),
            PropKind::Number
        );
        // A Bool control must not retype an existing string.
        assert_eq!(
            row_kind(PropertyControl::Bool, &Value::String("true".into())),
            PropKind::Text
        );
        // A key with no value yet follows the control.
        assert_eq!(
            row_kind(PropertyControl::Bool, &Value::Null),
            PropKind::Bool
        );
        assert_eq!(
            row_kind(PropertyControl::Select, &Value::Null),
            PropKind::Text
        );
    }

    #[test]
    fn empty_boolean_matches_its_displayed_false_value() {
        let raw = initial_control_value(PropertyControl::Bool, "");
        assert_eq!(raw, "false");
        assert_eq!(value_from_text(PropKind::Bool, &raw), Value::Bool(false));
        assert_eq!(initial_control_value(PropertyControl::Bool, "true"), "true");
        assert_eq!(initial_control_value(PropertyControl::Plain, ""), "");
    }

    #[test]
    fn existing_empty_string_is_not_initialized_to_false() {
        let empty = Value::String(String::new());
        assert_eq!(row_value_text(PropertyControl::Bool, &empty), "");
        assert_eq!(row_value_text(PropertyControl::Bool, &Value::Null), "false");
    }

    #[test]
    fn a_block_that_is_not_properties_is_left_alone() {
        for text in [
            "",
            "Text.\n",
            "---\n---\n",
            "---\n# note\n---\n",
            "---\na: 1\n---\n",
        ] {
            assert!(!super::unreadable(text), "{text:?}");
        }
        for body in [
            "a: 1\na: 2",
            "<<<<<<< mine\na: 1\n=======",
            "a: b: c",
            "Just text.",
        ] {
            assert!(
                super::unreadable(&format!("---\n{body}\n---\nText.\n")),
                "{body:?}"
            );
        }
    }

    /// The note after `key` was given a value, written as YAML, or none.
    fn set(text: &str, key: &str, value: Option<&str>) -> Option<String> {
        let value = value.map(|value| serde_yaml::from_str::<Value>(value).unwrap());
        let to = value.as_ref().map(|value| (key, value));
        let (range, new) = super::property_edit(text, key, to)?;
        let mut text = text.to_owned();
        text.replace_range(range, &new);
        Some(text)
    }

    #[test]
    fn setting_a_property_leaves_the_others_as_they_are_written() {
        let note = "---\n# Why\ntitle: 'Sprint #3'   # shown\nversion: 1.10\nphone: +4791234567\n2026: Goals\ncreated: {{date}}\ntags:\n- a\n\n# Below\ntext: |\n  One\n\n  Two\nlast: x\n---\nText.\n";
        for (key, value, from, to) in [
            (
                "title",
                Some("New"),
                "title: 'Sprint #3'   # shown",
                "title: New   # shown",
            ),
            ("title", None, "title: 'Sprint #3'   # shown\n", ""),
            ("tags", Some("[b, c]"), "tags:\n- a\n", "tags:\n- b\n- c\n"),
            ("tags", None, "tags:\n- a\n", ""),
            (
                "text",
                Some("short"),
                "text: |\n  One\n\n  Two\n",
                "text: short\n",
            ),
            ("last", Some("true"), "last: x", "last: true"),
            ("new", Some("7"), "last: x\n", "last: x\nnew: 7\n"),
            ("version", Some("1.1"), "", ""),
            ("missing", None, "", ""),
        ] {
            let expected = note.replacen(from, to, 1);
            assert_eq!(
                set(note, key, value).as_deref(),
                Some(expected.as_str()),
                "{key}"
            );
            let windows = set(&note.replace('\n', "\r\n"), key, value);
            assert_eq!(windows, Some(expected.replace('\n', "\r\n")), "{key}");
        }
    }

    #[test]
    fn a_property_is_set_in_every_kind_of_note() {
        for (note, value, expected) in [
            ("Text.\n", Some("done"), "---\nstatus: done\n---\n\nText.\n"),
            ("", Some("done"), "---\nstatus: done\n---\n\n"),
            (
                "\u{feff}Text.\n",
                Some("done"),
                "---\nstatus: done\n---\n\nText.\n",
            ),
            (
                "---\n---\nText.\n",
                Some("done"),
                "---\nstatus: done\n---\nText.\n",
            ),
            (
                "---\n# Weekly log\n---\nText.\n",
                Some("done"),
                "---\n# Weekly log\nstatus: done\n---\nText.\n",
            ),
            (
                "---\nstatus:\n...\nText.\n",
                Some("done"),
                "---\nstatus: done\n...\nText.\n",
            ),
            (
                "---\nstatus: # why\n---\n",
                Some("done"),
                "---\nstatus: done # why\n---\n",
            ),
            (
                "---\n\"status\": a\n---\n",
                Some("done"),
                "---\nstatus: done\n---\n",
            ),
            (
                "---\n{a: 1}\n---\nText.\n",
                Some("done"),
                "---\na: 1\nstatus: done\n---\nText.\n",
            ),
            // The last one takes the block with it, but not a comment.
            ("---\nstatus: a\n---\n\nText.\n", None, "Text.\n"),
            (
                "---\r\nstatus: a\r\n---\r\n\r\nText.\r\n",
                None,
                "Text.\r\n",
            ),
            (
                "---\n# Log\nstatus: a\n---\nText.\n",
                None,
                "---\n# Log\n---\nText.\n",
            ),
        ] {
            assert_eq!(
                set(note, "status", value).as_deref(),
                Some(expected),
                "{note:?}"
            );
        }
        for note in [
            "---\na: 1\na: 2\n---\n",
            "---\n<<<<<<< mine\na: 1\n=======\n---\n",
            "\u{feff}---\nstatus: a\n---\n",
            // Another property needs this one, and one would lose its comment.
            "---\nstatus: &x a\nb: *x # b\n---\n",
            "---\n{a: 1} # one\n---\n",
        ] {
            assert_eq!(set(note, "status", Some("done")), None, "{note:?}");
        }
    }

    #[test]
    fn a_property_is_told_from_the_parts_of_another() {
        for (note, key, expected) in [
            (
                "---\nauthor:\n  name: Kari\n  url: https://a.no/#kari\nname: Report\n---\n",
                "name",
                "---\nauthor:\n  name: Kari\n  url: https://a.no/#kari\nname: done\n---\n",
            ),
            (
                "---\nsteps:\n- status: a\n  text: x\nstatus: draft # c\n---\n",
                "status",
                "---\nsteps:\n- status: a\n  text: x\nstatus: done # c\n---\n",
            ),
            (
                "---\ntags: [\n  a,\n  b\n]\nstatus: draft # c\n---\n",
                "tags",
                "---\ntags: done\nstatus: draft # c\n---\n",
            ),
            (
                "---\n  # whole\n  a: 1\n  b: 2\n---\n",
                "a",
                "---\n  # whole\n  a: done\n  b: 2\n---\n",
            ),
        ] {
            assert_eq!(
                set(note, key, Some("done")).as_deref(),
                Some(expected),
                "{note:?}"
            );
        }
    }

    #[test]
    fn typing_goes_below_properties_without_a_line_end() {
        let note = "---\na: 1\n---";
        assert!(super::ends_properties(note, note.len()));
        assert!(!super::ends_properties(note, 4));
        assert!(!super::ends_properties("---\na: 1\n---\n", 13));
        assert!(!super::ends_properties("Text", 4));
    }

    #[test]
    fn renaming_a_tag_changes_each_place_once() {
        let renamed = |text: &str, old: &str, new: &str| {
            let mut text = text.to_owned();
            for (range, new) in super::tag_rename_edits(&text, old, new).into_iter().rev() {
                text.replace_range(range, &new);
            }
            text
        };
        assert_eq!(
            renamed(
                "---\ntags: [\"#project\", project/a]\n---\n#project\n",
                "project",
                "work"
            ),
            "---\ntags: [\"#work\", work/a]\n---\n#work\n"
        );
        assert_eq!(
            renamed("---\ntags: [tags]\n---\n", "tags", "labels"),
            "---\ntags: [labels]\n---\n"
        );
    }

    #[test]
    fn the_dialog_writes_only_what_was_changed_in_it() {
        let map = |text: &str| serde_yaml::from_str::<Mapping>(text).unwrap();
        let yaml = "status: draft # keep\ntext: |\n  One\n  Two\nold: 1\n7: seven\n";
        // The rows show a text of several lines as one.
        let opened = "status: draft\ntext: One Two\nold: 1";
        let row = |was: Option<&str>, key: &str, value: &str| {
            let value = serde_yaml::from_str::<Value>(value).unwrap();
            (was.map(str::to_owned), key.to_owned(), value)
        };
        let apply = |rows: &[super::Edited], now: &str| {
            let found = super::changes(&map(yaml), &map(opened), rows, &map(now))?;
            super::with_changes(&format!("---\n{now}---\n"), &found)
        };
        let note = |yaml: &str| Some(format!("---\n{yaml}---\n"));
        let text = row(Some("text"), "text", "One Two");
        let same = [
            row(Some("status"), "status", "draft"),
            text.clone(),
            row(Some("old"), "old", "1"),
        ];
        assert_eq!(apply(&same, yaml), note(yaml));
        let rows = [
            row(Some("status"), "status", "done"),
            row(Some("text"), "summary", "One Two"),
            row(None, "mine", "2"),
        ];
        assert_eq!(
            apply(&rows, yaml),
            note("status: done # keep\nsummary: |-\n  One\n  Two\n7: seven\nmine: 2\n")
                .map(|note| note.replace("|-", "|"))
        );
        // Another program added a tag, and changed what is not changed here.
        let now = yaml.replace("One", "Other") + "added: true\n";
        let rows = [row(Some("status"), "status", "done"), text.clone()];
        assert_eq!(
            apply(&rows, &now),
            note(&(now.replace("draft", "done").replace("old: 1\n", "")))
        );
        // The same property changed on both sides, or was removed here.
        assert_eq!(apply(&rows, &yaml.replace("draft", "review")), None);
        assert_eq!(apply(&rows, &yaml.replace("old: 1", "old: 2")), None);
        // All go and one comes: the text below is not touched.
        let only = map("a: 1");
        let found = super::changes(&only, &only, &[row(None, "b", "2")], &only).unwrap();
        assert_eq!(
            super::with_changes("---\na: 1\n---\n\n---\nx: y\n---\n", &found).as_deref(),
            Some("---\nb: 2\n---\n\n---\nx: y\n---\n")
        );
        // Two properties trade names.
        let rows = [
            row(Some("status"), "old", "draft"),
            text,
            row(Some("old"), "status", "1"),
        ];
        let traded = map(&apply(&rows, yaml).unwrap().replace("---\n", ""));
        assert_eq!(traded.get("old"), Some(&Value::from("draft")));
        assert_eq!(traded.get("status"), Some(&Value::from(1)));
    }
}
