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

/// Whether a note begins with a properties block that can't be read, such as
/// one with a merge conflict in it. Writing one property would drop the rest.
pub(crate) fn unreadable(text: &str) -> bool {
    frontmatter_yaml(text).is_some_and(|body| {
        !matches!(
            serde_yaml::from_str::<Value>(&body),
            Ok(Value::Null | Value::Mapping(_))
        )
    })
}

/// The frontmatter body of `text` with `key` set to `value` (`Null`
/// removes the key), serialized back to YAML. `None` when the block
/// would be left empty. Existing keys keep their order; new keys append.
pub fn body_with(text: &str, key: &str, value: Value) -> Option<String> {
    let mut map = Mapping::new();
    for (k, v) in properties(text) {
        map.insert(Value::String(k), v);
    }
    if matches!(value, Value::Null) {
        map.remove(Value::String(key.into()));
    } else {
        map.insert(Value::String(key.into()), value);
    }
    if map.is_empty() {
        None
    } else {
        serde_yaml::to_string(&map).ok()
    }
}

/// Whole-document equivalent of `Document::set_properties` for notes
/// that aren't open in an editor — splices a new frontmatter block into
/// `text` (`None` removes it) and returns the whole file.
pub fn splice_frontmatter(text: &str, body: Option<String>) -> String {
    match (frontmatter_span(text), body) {
        (Some(span), Some(body)) => {
            let block = format!("---\n{}\n---\n", body.trim_end_matches('\n'));
            format!("{}{}{}", &text[..span.start], block, &text[span.end..])
        }
        (Some(mut span), None) => {
            if text[span.end..].starts_with('\n') {
                span.end += 1;
            }
            format!("{}{}", &text[..span.start], &text[span.end..])
        }
        (None, Some(body)) => format!("---\n{}\n---\n\n{text}", body.trim_end_matches('\n')),
        (None, None) => text.to_string(),
    }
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
        PropKind::List => Value::Sequence(
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|item| {
                    serde_yaml::from_str::<Value>(item)
                        .unwrap_or_else(|_| Value::String(item.to_string()))
                })
                .collect(),
        ),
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
            } else if t.starts_with("tags:") {
                in_tags = true;
                tag_token_edits(line, offset, old, new, &mut edits);
            } else if !t.trim_end().is_empty() {
                in_tags = false;
            }
            offset += line.len();
        }
    }
    edits.sort_by_key(|(r, _)| r.start);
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

/// What the dialog writes. Another program can have changed the note while
/// it was open: only what was changed in the dialog is taken from it. `None`
/// when both changed the same property.
fn merged(
    before: &[(String, Value)],
    opened: &Mapping,
    edited: Mapping,
    now: Vec<(String, Value)>,
) -> Option<Mapping> {
    if now == before {
        return Some(edited);
    }
    let value_in = |list: &[(String, Value)], key: &Value| {
        let found = list.iter().find(|(name, _)| key.as_str() == Some(name));
        found.map(|(_, value)| value.clone())
    };
    let mut out: Mapping = now
        .iter()
        .map(|(key, value)| (Value::String(key.clone()), value.clone()))
        .collect();
    for key in opened.keys().chain(edited.keys()) {
        let mine = edited.get(key);
        if mine == opened.get(key) {
            continue;
        }
        let theirs = value_in(&now, key);
        if theirs != value_in(before, key) && theirs.as_ref() != mine {
            return None;
        }
        match mine {
            Some(value) => out.insert(key.clone(), value.clone()),
            None => out.shift_remove(key),
        };
    }
    Some(out)
}

struct PropRow {
    key: Entity<InputState>,
    value: Entity<InputState>,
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
    before: Vec<(String, Value)>,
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
        let before = properties(&text);
        let rows: Vec<PropRow> = before
            .clone()
            .into_iter()
            .map(|(key, value)| {
                let control = schema.control_for(&key, &value);
                // Keep an existing value's own YAML type; infer the type from
                // the control only when the note has no value yet. Otherwise a
                // mixed-type key (e.g. one note with `status: 42`) would be
                // rewritten as a string just by applying the dialog.
                let kind = row_kind(control, &value);
                Self::make_row(
                    &key,
                    &row_value_text(control, &value),
                    kind,
                    control,
                    window,
                    cx,
                    &mut subscriptions,
                )
            })
            .collect();
        let opened = Self::mapping(&rows, cx);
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
            key: key_input,
            value: value_input,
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

    fn mapping(rows: &[PropRow], cx: &App) -> Mapping {
        let mut map = Mapping::new();
        for row in rows {
            let key = row.key.read(cx).value().trim().to_string();
            if key.is_empty() {
                continue;
            }
            let raw = row.value.read(cx).value();
            map.insert(Value::String(key), value_from_text(row.kind, &raw));
        }
        map
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.doc.read(cx).editor.read(cx).value();
        let map = (!unreadable(&text))
            .then(|| {
                merged(
                    &self.before,
                    &self.opened,
                    Self::mapping(&self.rows, cx),
                    properties(&text),
                )
            })
            .flatten();
        let Some(map) = map else {
            self.problem = Some(if unreadable(&text) {
                unreadable_message(self.language)
            } else {
                self.language.text(
                    "A property you changed here also changed in the note. Close this and open it again.",
                    "En egenskap du endret her, ble også endret i notatet. Lukk og åpne på nytt.",
                )
            });
            cx.notify();
            return;
        };
        let body = if map.is_empty() {
            None
        } else {
            serde_yaml::to_string(&map).ok()
        };
        self.doc
            .update(cx, |doc, cx| doc.set_properties(body, window, cx));
        window.close_dialog(cx);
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
            let select_suggestions = if row.control == PropertyControl::Select {
                self.schema.suggestions_for(&key_text).to_vec()
            } else {
                Vec::new()
            };

            let mut value_cell = v_flex().w_full().gap_1();
            match row.control {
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
            if row.kind == PropKind::List {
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
        caret_below_frontmatter, initial_control_value, merged, row_kind, row_value_text,
        value_from_text, vault_schema, PropKind, PropertyControl,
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

    #[test]
    fn the_dialog_writes_only_what_was_changed_in_it() {
        let map = |text: &str| serde_yaml::from_str::<Mapping>(text).unwrap();
        let note = |yaml: &str| super::properties(&format!("---\n{yaml}\n---\n"));
        let opened = "status: draft\ntags: [a]\nold: 1";
        let edited = map("status: done\ntags: [a]\nmine: 2");
        let before = note(opened);
        assert_eq!(
            merged(&before, &map(opened), edited.clone(), before.clone()),
            Some(edited.clone())
        );
        // The same property changed on both sides, or was removed here.
        let both = note("status: review\ntags: [a]\nold: 1");
        assert_eq!(merged(&before, &map(opened), edited.clone(), both), None);
        let both = note("status: draft\ntags: [a]\nold: 2");
        assert_eq!(merged(&before, &map(opened), edited.clone(), both), None);
        // Another program added a tag and a key.
        let now = note("status: draft\ntags: [a, b]\nold: 1\nadded: true");
        assert_eq!(
            serde_yaml::to_string(&merged(&before, &map(opened), edited, now).unwrap()).unwrap(),
            "status: done\ntags:\n- a\n- b\nadded: true\nmine: 2\n"
        );
    }
}
