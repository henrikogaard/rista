//! Frontmatter properties: an key/value editor that
//! round-trips through the note's `--- YAML ---` block, plus a vault-wide
//! tag index (`tags:` frontmatter + inline `#tags`).

use crate::accessibility::{inner_ring, ActionExt};
use crate::dialogs::{DialogExt, DialogSize};
use crate::document::Document;
use crate::settings::Language;
use crate::workspace_design::TypeScale as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::date_picker::{DatePicker, DatePickerEvent, DatePickerState, DateTime};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable, WindowExt};
use gpui_kit::*;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserialize as _;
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

/// `selection` without what is in the properties, for where they are not shown
/// as text.
pub(crate) fn below_frontmatter(text: &str, selection: &Range<usize>) -> Range<usize> {
    let end = frontmatter_span(text).map_or(0, |span| span.end);
    selection.start.max(end)..selection.end.max(end)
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

/// A value and, when it holds numbers, the same value with each of them as
/// text. `1.10` is the number 1.1, and only the text tells what the note says.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Written {
    pub value: Value,
    text: Option<Value>,
}

impl Written {
    pub(crate) fn new(value: Value, text: Value) -> Self {
        let text = holds_numbers(&value).then_some(text);
        Self { value, text }
    }

    /// The value as people read it: a number is the text it is written as.
    pub(crate) fn shown(&self) -> &Value {
        self.text.as_ref().unwrap_or(&self.value)
    }
}

impl From<Value> for Written {
    fn from(value: Value) -> Self {
        Self { value, text: None }
    }
}

impl From<&str> for Written {
    fn from(text: &str) -> Self {
        Value::from(text).into()
    }
}

pub(crate) fn holds_numbers(value: &Value) -> bool {
    value.is_number()
        || value
            .as_sequence()
            .is_some_and(|items| items.iter().any(Value::is_number))
}

/// Reads YAML again for the text of the numbers in a value, or in the values
/// of a mapping. A number deeper inside than in a list stays a number.
struct NumberText<'a>(&'a Value);

impl<'de> DeserializeSeed<'de> for NumberText<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, yaml: D) -> Result<Value, D::Error> {
        match self.0 {
            Value::Number(_) => String::deserialize(yaml).map(Value::String),
            Value::Sequence(_) => yaml.deserialize_seq(self),
            other => IgnoredAny::deserialize(yaml).map(|_| other.clone()),
        }
    }
}

impl<'de> Visitor<'de> for NumberText<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the value that was read before")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Value, A::Error> {
        let mut texts = Vec::new();
        for item in self.0.as_sequence().into_iter().flatten() {
            if item.is_number() {
                texts.extend(list.next_element()?.map(Value::String));
            } else {
                list.next_element::<IgnoredAny>()?;
                texts.push(item.clone());
            }
        }
        Ok(Value::Sequence(texts))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut texts = Mapping::new();
        while let Some(key) = map.next_key::<Value>()? {
            let value = self.0.get(&key).unwrap_or(&Value::Null);
            let text = map.next_value_seed(NumberText(value))?;
            texts.insert(key, text);
        }
        Ok(Value::Mapping(texts))
    }
}

/// A list typed as YAML, with its numbers as they are written there.
pub(crate) fn written_list(yaml: &str, list: Value) -> Written {
    match NumberText(&list).deserialize(serde_yaml::Deserializer::from_str(yaml)) {
        Ok(text) => Written::new(list, text),
        Err(_) => list.into(),
    }
}

/// The properties that hold numbers, with each number as text.
fn number_texts(yaml: &str, properties: &Mapping) -> Mapping {
    if !properties.values().any(holds_numbers) {
        return Mapping::new();
    }
    let read = serde_yaml::Deserializer::from_str(yaml)
        .deserialize_map(NumberText(&Value::Mapping(properties.clone())));
    let Ok(Value::Mapping(mut texts)) = read else {
        return Mapping::new();
    };
    texts.retain(|key, _| properties.get(key).is_some_and(holds_numbers));
    texts
}

/// As [`properties`], with the text of the numbers.
pub(crate) fn written(text: &str) -> Vec<(String, Written)> {
    frontmatter_yaml(text)
        .map(|body| written_yaml(&body))
        .unwrap_or_default()
}

/// The properties in the YAML of a block, with the text of the numbers.
pub(crate) fn written_yaml(yaml: &str) -> Vec<(String, Written)> {
    let map = serde_yaml::from_str::<Mapping>(yaml).unwrap_or_default();
    let mut texts = number_texts(yaml, &map);
    map.into_iter()
        .filter_map(|(key, value)| {
            let text = texts.remove(&key);
            Some((key.as_str()?.to_owned(), Written { value, text }))
        })
        .collect()
}

/// A property as YAML, with its numbers as they are written.
fn yaml_field(name: &Value, to: &Written) -> Option<String> {
    let field =
        |value: Value| serde_yaml::to_string(&Mapping::from_iter([(name.clone(), value)])).ok();
    let same = |yaml: &String| {
        yaml_mapping(yaml).as_ref().and_then(|map| map.get(name)) == Some(&to.value)
    };
    // `!!float 5` is 5.0, which its text alone is not.
    with_texts(to, field(Value::Null)?)
        .filter(same)
        .or_else(|| field(to.value.clone()))
}

fn with_texts(to: &Written, empty: String) -> Option<String> {
    let text = to.text.as_ref()?;
    let name = empty.strip_suffix(" null\n")?;
    match (&to.value, text) {
        (Value::Sequence(items), Value::Sequence(texts)) => {
            let mut yaml = format!("{name}\n");
            for (item, text) in items.iter().zip(texts) {
                match (item, text) {
                    (Value::Number(_), Value::String(text)) => yaml += &format!("- {text}\n"),
                    _ => yaml += &serde_yaml::to_string(&[item]).ok()?,
                }
            }
            Some(yaml)
        }
        (_, text) => Some(format!("{name} {}\n", text.as_str()?)),
    }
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
    to: Option<(&str, &Written)>,
) -> Option<(Range<usize>, String)> {
    if unreadable(text) {
        return None;
    }
    let end = line_end(text);
    let field = |name: &str, value: &Written| -> Option<String> {
        let yaml = yaml_field(&Value::String(name.to_owned()), value)?;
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
    let mut texts = number_texts(raw, &before);
    // The same number with nothing typed is the number as the note has it.
    let to = to.map(|(name, to)| {
        let text = to.text.as_ref().or_else(|| {
            let same = old == Some(&to.value);
            texts.get(key).filter(|_| same)
        });
        let (value, text) = (to.value.clone(), text.cloned());
        (name, Written { value, text })
    });
    let to = to.as_ref().map(|(name, to)| (*name, to));
    if old == to.map(|(_, to)| &to.value)
        && to.is_none_or(|(name, to)| name == key && to.text.as_ref() == texts.get(key))
    {
        return Some((range.start..range.start, String::new()));
    }
    let mut expected = before.clone();
    if to.is_none_or(|(name, _)| name != key) {
        expected.shift_remove(key);
    }
    if let Some((name, to)) = to {
        if name != key && before.contains_key(name) {
            return None;
        }
        expected.insert(Value::String(name.to_owned()), to.value.clone());
        texts.remove(name);
        texts.extend(to.text.clone().map(|text| (Value::from(name), text)));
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
        let mut yaml = String::new();
        for (name, value) in &expected {
            let (value, text) = (value.clone(), texts.get(name).cloned());
            yaml += &yaml_field(name, &Written { value, text })?;
        }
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

/// A text on one line, with one space for each run of white space.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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
        PropKind::Number => match crate::bases::typed(crate::bases::CellKind::Number, raw) {
            Value::Null => Value::String(String::new()),
            value => value,
        },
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
    for tag in property_tags(props) {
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
    property_tags(&properties(text))
        .into_iter()
        .next()
        .or_else(|| inline_tags(text).into_iter().next())
}

/// The `tags:` entries as names: `"#work"` in quotes is the tag `work`.
pub(crate) fn property_tags(props: &[(String, Value)]) -> Vec<String> {
    property_list(props, &["tags"])
        .iter()
        .map(|tag| tag.trim().trim_start_matches('#').to_owned())
        .filter(|tag| !tag.is_empty())
        .collect()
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

/// Where tag `old` stands throughout `text`, for a new name: inline `#old` and
/// the first part of `#old/sub`, plus `tags:` frontmatter entries written
/// without the `#`. Tag characters only — `old` must already be a bare tag
/// name.
pub fn tag_ranges(text: &str, old: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    for (span, tag) in inline_tag_spans(text) {
        if is_or_under(&tag, old) {
            ranges.push(span.start + 1..span.start + 1 + old.len());
        }
    }
    // `tags:` frontmatter — same on each bare token (the `- `
    // list item or `tags: [a, b]` inline list), nested `old/x` kept.
    if let Some(fm) = frontmatter_span(text) {
        let mut offset = fm.start;
        let mut in_tags = false;
        for line in text[fm].split_inclusive('\n') {
            let t = line.trim_start();
            if in_tags && (t.starts_with("- ") || t.trim_end().is_empty()) {
                tag_tokens(line, offset, old, &mut ranges);
            } else if let Some(values) = t.strip_prefix("tags:") {
                in_tags = true;
                let start = offset + line.len() - values.len();
                tag_tokens(values, start, old, &mut ranges);
            } else if !t.trim_end().is_empty() {
                in_tags = false;
            }
            offset += line.len();
        }
    }
    ranges.sort_by_key(|range| range.start);
    // `"#tag"` in the properties is found both ways.
    ranges.dedup();
    ranges
}

fn is_or_under(tag: &str, old: &str) -> bool {
    tag.strip_prefix(old)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Token-bounded `old`/`old/sub` inside `slice` — scans tag characters only,
/// so `,`, `]`, `'` and `- ` boundaries are left alone.
fn tag_tokens(slice: &str, base: usize, old: &str, out: &mut Vec<Range<usize>>) {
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
        if is_or_under(&slice[start..i], old) {
            out.push(base + start..base + start + old.len());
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

/// The calendar of a date property. Its week starts on Monday, as in the
/// sidebar.
pub(crate) fn date_state(window: &mut Window, cx: &mut App) -> Entity<DatePickerState> {
    let monday = jiff::civil::Weekday::Monday;
    cx.new(|cx| DatePickerState::new(window, cx).first_day_of_week(monday))
}

/// `YYYY-MM-DD` or `YYYY/MM/DD`, the shapes date properties use.
fn parse_iso_date(text: &str) -> Option<jiff::civil::Date> {
    let text = text.trim();
    ["%Y-%m-%d", "%Y/%m/%d"]
        .into_iter()
        .find_map(|format| jiff::civil::Date::strptime(format, text).ok())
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
pub(crate) fn add_property_row(
    id: &'static str,
    page: crate::typography::Page,
    language: Language,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme().colors;
    let text = div().debug_selector(|| "add-property-text".into());
    div()
        .id(id)
        .named_action(
            language.text("Add property", "Legg til egenskap"),
            theme.ring,
        )
        .debug_selector(|| "add-property".into())
        .ring_room(page.ring_room())
        .h(px(24.))
        .flex()
        .items_center()
        .rounded(cx.theme().radius)
        .cursor_pointer()
        .text_size(crate::workspace_design::Metrics::get(cx).label)
        .text_color(theme.muted_foreground)
        .opacity(0.)
        .hover(|row| row.opacity(1.).text_color(theme.foreground))
        .focus_visible(move |row| inner_ring(row, theme.ring).opacity(1.))
        .child(text.child(language.text("+ Add property", "+ Legg til egenskap")))
}

// ------------------------------------------------------------------
// Properties panel — rows of typed key/value controls, applied on commit.
// ------------------------------------------------------------------

/// A row of the dialog as it stands: the name its property had when the
/// dialog opened, the name now, and the value.
type Edited = (Option<String>, String, Written);

/// What to write for one property: its new name and value, or `None` to take
/// it away.
type Change = (String, Option<(String, Written)>);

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
        let written = was
            .as_deref()
            .filter(|was| opened.get(was) == Some(value.shown()));
        let value = match written.and_then(|was| before.get(was)) {
            Some(before) => before.clone().into(),
            None => value.clone(),
        };
        let to = Some((key.clone(), value.clone()));
        let renamed = was.as_ref().filter(|was| *was != key);
        if renamed.is_none() && written.is_some() {
            continue;
        }
        if !same(key) && now.get(key) != Some(&value.value) || renamed.is_some_and(|was| !same(was))
        {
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
    /// The value it had then.
    held: Option<Written>,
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
    /// rows showed them, to tell what was changed here.
    before: Mapping,
    opened: Mapping,
    /// Why **Apply** writes nothing.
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
        let rows: Vec<PropRow> = written(&text)
            .into_iter()
            .map(|(key, held)| {
                let value = &held.value;
                let control = schema.control_for(&key, value);
                // Keep an existing value's own YAML type; infer the type from
                // the control only when the note has no value yet. Otherwise a
                // mixed-type key (e.g. one note with `status: 42`) would be
                // rewritten as a string just by applying the dialog.
                let kind = row_kind(control, value);
                let editable = crate::bases::fits_a_field(value);
                let mut shown = row_value_text(control, held.shown());
                if !editable {
                    // A field would join the last word of a line to the next.
                    shown = one_line(&shown);
                }
                let mut row =
                    Self::make_row(&key, &shown, kind, control, window, cx, &mut subscriptions);
                row.editable = editable;
                row.was = Some(key);
                row.held = Some(held);
                row
            })
            .collect();
        let opened = Self::edited(&rows, cx)
            .into_iter()
            .map(|(_, key, value)| (Value::String(key), value.shown().clone()))
            .collect();
        Self {
            doc,
            rows,
            before,
            opened,
            // Said at once: such a note shows no properties to change.
            problem: unreadable(&text).then(|| unreadable_message(language)),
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
            let state = date_state(window, cx);
            if let Some(date) = parse_iso_date(value) {
                state.update(cx, |state, cx| state.set_date(date, window, cx));
            }
            subscriptions.push(cx.subscribe_in(&state, window, {
                let value_input = value_input.clone();
                move |_panel, _state, event: &DatePickerEvent, window, cx| {
                    if let DatePickerEvent::Change(DateTime::Single(Some(when))) = event {
                        let iso = when.date().to_string();
                        value_input.update(cx, |input, cx| input.set_value(iso, window, cx));
                    }
                }
            }));
            state
        });
        PropRow {
            was: None,
            held: None,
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
            let state = date_state(window, cx);
            let value_input = self.rows[index].value.clone();
            self._subscriptions.push(cx.subscribe_in(&state, window, {
                move |_panel, _state, event: &DatePickerEvent, window, cx| {
                    if let DatePickerEvent::Change(DateTime::Single(Some(when))) = event {
                        let iso = when.date().to_string();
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
                let text = row.value.read(cx).value();
                let value = value_from_text(row.kind, &text);
                let value = crate::bases::as_typed(value, &text, row.held.as_ref());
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
        self.problem = crate::dialogs::refused(problem, cx);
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
                    value_cell = value_cell.child(beside_a_field(
                        Button::new(("prop-bool", ix))
                            .flex_1()
                            .debug_selector(|| format!("prop-bool-{ix}"))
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
                    ));
                }
                PropertyControl::Date => {
                    if let Some(state) = &row.date_state {
                        let picker = DatePicker::new(state).accessibility_label(format!(
                            "{} {property}",
                            language.text("Value for", "Verdi for")
                        ));
                        value_cell = value_cell.child(div().w_full().child(picker));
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
                    .child(key_cell.debug_selector(|| format!("prop-key-{ix}")))
                    .child(div().flex_1().child(value_cell))
                    .child(beside_a_field(
                        Button::new(("prop-delete", ix))
                            .debug_selector(|| format!("prop-delete-{ix}"))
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
                    )),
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
                    .map(|problem| crate::dialogs::refusal("properties-problem", problem, cx)),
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

/// A small button in the middle of the field it stands beside: as high as an
/// `Input`, whatever else the row holds under it.
fn beside_a_field(button: Button) -> Div {
    h_flex().flex_none().h_8().child(button)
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
            .on_ok({
                let panel = panel.clone();
                move |_, window, cx| {
                    if window.has_focused_input(cx) {
                        // Closes the dialog itself when it could be applied.
                        panel.update(cx, |panel, cx| panel.apply(window, cx));
                    } else {
                        // The key goes on to the button it was pressed on.
                        cx.propagate();
                    }
                    false
                }
            })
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
        let value = value.map(|value| serde_yaml::from_str::<Value>(value).unwrap().into());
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
    fn a_number_is_shown_as_the_note_writes_it() {
        let written = |value: &str| {
            let note = format!("---\na: 1\nx: {value}\nb: 2 # two\n---\n");
            for note in [note.clone(), note.replace('\n', "\r\n")] {
                let found = super::written(&note);
                assert_eq!(found.len(), 3, "{note:?}");
                assert_eq!(found[2].1.shown(), &Value::from("2"));
                // The value itself is what it always was.
                let plain = super::properties(&note).swap_remove(1).1;
                assert_eq!(found[1].1.value, plain, "{note:?}");
            }
            super::display_value(super::written(&note)[1].1.shown())
        };
        for number in [
            "1.10",
            "1.0",
            "007",
            "1e3",
            "0x10",
            "+5",
            "-0.50",
            "1_000",
            ".5",
            "5.",
            "2026-12-20",
            "true",
        ] {
            assert_eq!(written(number), number);
        }
        for (value, shown) in [
            ("1.10 # the next", "1.10"),
            ("'1.10'", "1.10"),
            ("\"1.10\"", "1.10"),
            ("[1.10, sea, 0x10]", "1.10, sea, 0x10"),
            ("\n- 1.10\n- '2.0'\n- true", "1.10, 2.0, true"),
            ("[]", ""),
        ] {
            assert_eq!(written(value), shown, "{value}");
        }
    }

    #[test]
    fn a_number_is_written_as_it_is_typed() {
        use crate::bases::{as_typed, typed, typed_over, CellKind};
        let set = |note: &str, key: &str, text: &str| {
            let was = super::written(note)
                .into_iter()
                .find_map(|(name, value)| (name == key).then_some(value));
            let value = typed_over(was.as_ref().map(|was| &was.value), text);
            let to = as_typed(value, text, was.as_ref());
            let (range, new) = super::property_edit(note, key, Some((key, &to))).unwrap();
            let mut note = note.to_owned();
            note.replace_range(range, &new);
            note
        };
        let note = "---\nversion: 1.1 # next\nlist: [1.10, 1e3, sea]\nname: x\n---\n";
        for (key, text, from, to) in [
            ("version", "1.20", "1.1", "1.20"),
            // The same number, written another way.
            ("version", "1.10", "1.1", "1.10"),
            ("version", "1.1", "", ""),
            ("version", "0x10", "1.1", "0x10"),
            ("version", "+5", "1.1", "+5"),
            ("version", "007", "1.1", "'007'"),
            ("version", "1.2.0", "1.1", "1.2.0"),
            ("version", "2026-12-20", "1.1", "2026-12-20"),
            ("name", "1.20", "name: x", "name: 1.20"),
            ("new", "1.20", "name: x\n", "name: x\nnew: 1.20\n"),
            // As text it stays text.
            ("name", "'1.20'", "name: x", "name: '''1.20'''"),
            ("list", "1.10, 1e3, sea", "", ""),
            (
                "list",
                "1.10, 1e3, sea, 2.0",
                " [1.10, 1e3, sea]",
                "\n- 1.10\n- 1e3\n- sea\n- 2.0",
            ),
            (
                "list",
                "[1.20, '1.30', sea]",
                " [1.10, 1e3, sea]",
                "\n- 1.20\n- '1.30'\n- sea",
            ),
        ] {
            assert_eq!(set(note, key, text), note.replacen(from, to, 1), "{text}");
        }
        // Another name, or a block written anew, keeps the numbers too.
        let note = "---\n{version: 1.10, a: [1.0, b], name: x}\n---\n";
        assert_eq!(
            set(note, "name", "y"),
            "---\nversion: 1.10\na:\n- 1.0\n- b\nname: y\n---\n"
        );
        let note = "---\nversion: 1.10\n---\n";
        let was = super::properties(note).remove(0).1.into();
        let (range, new) = super::property_edit(note, "version", Some(("release", &was))).unwrap();
        assert_eq!(
            (&note[range], new.as_str()),
            ("version: 1.10", "release: 1.10")
        );
        // A tag says what `5` is, so the value is not `5` alone.
        let note = "---\n{a: !!float 5, name: x}\n---\n";
        assert_eq!(set(note, "name", "y"), "---\na: 5.0\nname: y\n---\n");
        // What is no number is written as the value it is read as.
        for text in ["12 boats", "1.10 # x", "~", "&a", "*b", "!!int 5"] {
            let read = as_typed(typed(CellKind::Number, text), text, None);
            assert_eq!(read, Value::from(text).into(), "{text}");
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
    fn a_tag_in_quotes_is_the_same_tag() {
        for tags in [
            "[\"#work\", home]",
            "\"#work, home\"",
            "\n- '#work'\n- home",
        ] {
            let text = format!("---\ntags: {tags}\n---\nInline #work\n");
            let props = super::properties(&text);
            let found = super::note_tags(&text, &props);
            assert_eq!(found, ["home", "work"], "{tags}");
            // The tag filter and `rista query` read them on their own.
            assert_eq!(crate::search_query::extract_tags(&text, &props), found);
            assert_eq!(super::first_tag(&text).as_deref(), Some("work"));
            let card = crate::folder::Metadata::parse(&text, "Note");
            assert_eq!(card.tags, ["work", "home"], "{tags}");
        }
    }

    #[test]
    fn renaming_a_tag_changes_each_place_once() {
        let renamed = |text: &str, old: &str, new: &str| {
            let mut text = text.to_owned();
            for range in super::tag_ranges(&text, old).into_iter().rev() {
                text.replace_range(range, new);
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
            (was.map(str::to_owned), key.to_owned(), value.into())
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

    #[gpui_kit::test]
    fn the_dialog_shows_values_as_the_note_has_them(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let note = "---\nversion: 1.10 # next\nlist: [1.0, sea]\nsummary: |\n  First line\n  Second line\n---\nText.\n";
        std::fs::write(root.join("Note.md"), note).unwrap();
        crate::headless::start(&crate::settings::Settings::default(), cx);
        let record = crate::headless::open_note(&root, "Note.md", cx);
        let workspace = record.workspace.upgrade().unwrap();
        let doc = workspace.read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
        for (typed, expected) in [
            (None, note.to_owned()),
            (Some("1.20"), note.replace("1.10", "1.20")),
            (Some("1.2"), note.replace("1.10", "1.2")),
        ] {
            cx.update_window(record.window, |_, window, cx| {
                let panel = cx.new(|cx| {
                    super::PropertiesPanel::new(
                        doc.clone(),
                        Default::default(),
                        Default::default(),
                        window,
                        cx,
                    )
                });
                panel.update(cx, |panel, cx| {
                    if let Some(typed) = typed {
                        let field = panel.rows[0].value.clone();
                        field.update(cx, |field, cx| field.set_value(typed, window, cx));
                    } else {
                        let shown = panel.rows.iter().map(|row| row.value.read(cx).value());
                        assert_eq!(
                            shown.collect::<Vec<_>>(),
                            ["1.10", "1.0, sea", "First line Second line"]
                        );
                    }
                    panel.apply(window, cx);
                    assert_eq!(panel.problem, None);
                });
            })
            .unwrap();
            let now = doc.read_with(cx, |doc, cx| doc.editor.read(cx).value().to_string());
            assert_eq!(now, expected);
        }
    }
}
