//! Only replace the class field. Never serialize an entire frontmatter map.
use crate::properties::{frontmatter_cssclasses, frontmatter_span};
use serde_yaml::{Mapping, Value};
use std::ops::Range;

const WIDTHS: [&str; 3] = ["wide", "narrow", "readable"];

pub(super) fn toggle(classes: &mut Vec<String>, name: &str) {
    if classes.iter().any(|c| c == name) {
        classes.retain(|c| c != name);
    } else {
        if WIDTHS.contains(&name) {
            classes.retain(|c| !WIDTHS.contains(&c.as_str()));
        }
        classes.push(name.to_string());
    }
}

/// Carry the choices that made `from` into `chosen` over to `written`.
pub(super) fn rebase(from: &[String], chosen: &[String], written: &[String]) -> Vec<String> {
    let mut classes = written.to_vec();
    let removed = from.iter().filter(|class| !chosen.contains(class));
    let added = chosen.iter().filter(|class| !from.contains(class));
    for class in removed.chain(added) {
        if classes.contains(class) != chosen.contains(class) {
            toggle(&mut classes, class);
        }
    }
    classes
}

fn body(text: &str) -> Option<Range<usize>> {
    let block = &text[frontmatter_span(text)?];
    Some(block.find('\n')? + 1..block.trim_end().rfind('\n')? + 1)
}

fn mapping(raw: &str) -> Option<Mapping> {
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

// A hash inside a quoted class is data. Only accept a trailing comment
// when the complete preceding scalar/list parses as the expected value.
fn value_end(raw: &str, value: &Value) -> Option<usize> {
    raw.match_indices('#')
        .map(|(i, _)| i)
        .chain([raw.len()])
        .find_map(|i| {
            let prefix = raw[..i].trim_end();
            (serde_yaml::from_str::<Value>(prefix).ok().as_ref() == Some(value))
                .then_some(prefix.len())
        })
}

pub(super) fn edit(text: &str, classes: &[String]) -> Option<(Range<usize>, String)> {
    let newline = if text
        .split_once('\n')
        .is_some_and(|(first, _)| first.ends_with('\r'))
    {
        "\r\n"
    } else {
        "\n"
    };
    let list = serde_json::to_string(classes).ok()?;
    let field = format!("cssclasses: {list}{newline}");
    let Some(range) = body(text) else {
        if text
            .lines()
            .next()
            .is_some_and(|line| line.trim_end() == "---")
            || text.starts_with('\u{feff}')
        {
            return None;
        }
        return Some((0..0, format!("---{newline}{field}---{newline}{newline}")));
    };
    let raw = &text[range.clone()];
    let mut before = mapping(raw)?;
    let keys = ["cssclasses", "cssclass"]
        .into_iter()
        .filter(|key| before.contains_key(*key))
        .collect::<Vec<_>>();
    let (span, replacement) = match keys.as_slice() {
        [] => (range.start..range.start, field),
        [key] => {
            let value = before.remove(*key)?;
            let mut start = range.start;
            let mut lines = raw.split_inclusive('\n');
            let (line, rest) = lines.find_map(|line| {
                if let Some((name, rest)) = line.split_once(':') {
                    if name.trim_end() == *key {
                        return Some((line, rest));
                    }
                }
                start += line.len();
                None
            })?;
            let content = rest.trim_start();
            let colon = start + line.len() - rest.len();
            if content.is_empty() || content.starts_with('#') {
                // Preserve comments and untouched sequence items verbatim.
                let mut end = start + line.len();
                let mut out = String::from(rest);
                let mut pending = classes.to_vec();
                let mut indent = "  ";
                for line in lines {
                    let item = line.trim_start();
                    if item.is_empty() || item.starts_with('#') {
                        out.push_str(line);
                    } else if let Some(item) = item.strip_prefix("- ") {
                        indent = &line[..line.len() - item.len() - 2];
                        let value = serde_yaml::from_str::<Value>(item).ok()?;
                        let class = value.as_str()?;
                        let retained = pending.first().is_some_and(|c| c == class);
                        if retained {
                            out.push_str(line);
                            pending.remove(0);
                        } else {
                            let suffix = &item[value_end(item, &value)?..];
                            if suffix.contains('#') {
                                out.push_str(indent);
                                out.push_str(suffix.trim_start());
                            }
                        }
                    } else {
                        break;
                    }
                    end += line.len();
                }
                for class in pending {
                    out.push_str(&format!(
                        "{indent}- {}{newline}",
                        serde_json::to_string(&class).ok()?
                    ));
                }
                (colon..end, out)
            } else {
                match &value {
                    Value::String(_) => (),
                    Value::Sequence(items) if items.iter().all(Value::is_string) => (),
                    _ => return None,
                }
                let at = start + line.len() - content.len();
                (at..at + value_end(content, &value)?, list)
            }
        }
        _ => return None,
    };
    // Reject ambiguous syntax (aliases, multi-line flows, nested keys) if
    // the patch would change any other property or resolve differently.
    let mut check = text[..frontmatter_span(text)?.end].to_string();
    check.replace_range(span.clone(), &replacement);
    let mut after = mapping(&check[body(&check)?])?;
    after.remove("cssclass");
    after.remove("cssclasses");
    (before == after && frontmatter_cssclasses(&check) == classes).then_some((span, replacement))
}
