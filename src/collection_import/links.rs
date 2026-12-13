//! Inspect parsed destinations, including reference definitions. Rewrite
//! only unambiguous wiki links in prose, keeping the rest byte for byte.
use super::*;
use crate::vault::{percent_decode, relative_link_path_from_dirs};
use markdown::mdast::Node;
use regex::Regex;
use std::{collections::HashMap, ops::Range};

#[derive(Default)]
struct Index {
    files: HashSet<PathBuf>,
    titles: HashMap<String, Option<PathBuf>>,
}

pub(super) fn prepare(plan: &mut Plan) -> Result<(), String> {
    let mut index = Index::default();
    for entry in &plan.files {
        index.files.insert(entry.path.clone());
        if entry.note {
            let stem = entry.path.with_extension("");
            let mut register = |name: &Path| {
                index
                    .titles
                    .entry(key(name))
                    .and_modify(|target| *target = None)
                    .or_insert_with(|| Some(entry.path.clone()));
            };
            register(&stem);
            if stem.components().count() > 1 {
                register(Path::new(stem.file_name().unwrap()));
            }
        }
    }
    let wiki = Regex::new(r"!?\[\[([^\[\]\r\n]+)\]\]").unwrap();
    let mut total = 0;
    for item in &mut plan.files {
        if item.note {
            let text = std::str::from_utf8(&item.bytes).unwrap();
            let mut check = Check {
                index: &index,
                path: &item.path,
                text,
                lang: plan.language,
                warnings: &mut plan.warnings,
                edits: vec![],
                wiki: &wiki,
            };
            let tree = crate::note_composer::parse(text).map_err(|_| {
                error(
                    &item.path,
                    plan.language
                        .text("Cannot parse Markdown", "Kan ikke lese Markdown"),
                )
            })?;
            check.visit(&tree, false)?;
            if !check.edits.is_empty() {
                let mut output = String::new();
                let mut cursor = 0;
                for (span, replacement) in check.edits {
                    output.push_str(&text[cursor..span.start]);
                    output.push_str(&replacement);
                    cursor = span.end;
                }
                output.push_str(&text[cursor..]);
                item.bytes = output.into_bytes();
            }
        }
        total += item.bytes.len() as u64;
        if total > MAX_BYTES {
            return Err(error(
                &item.path,
                plan.language.text(
                    "Output exceeds 128 MiB. Split the export.",
                    "Resultatet er over 128 MiB. Del eksporten.",
                ),
            ));
        }
    }
    Ok(())
}

struct Check<'a> {
    index: &'a Index,
    path: &'a Path,
    text: &'a str,
    lang: Language,
    warnings: &'a mut Vec<String>,
    edits: Vec<(Range<usize>, String)>,
    wiki: &'a Regex,
}

impl Check<'_> {
    fn visit(&mut self, node: &Node, in_label: bool) -> Result<(), String> {
        match node {
            Node::Link(link) => self.check_url(&link.url),
            Node::Definition(def) => self.check_url(&def.url),
            Node::Image(image) => self.check_url(&image.url),
            Node::Html(_) => self.warnings.push(error(
                self.path,
                self.lang.text(
                    "HTML retained. Check formatting.",
                    "HTML beholdt. Sjekk formateringen.",
                ),
            )),
            Node::Text(_) if !in_label => {
                if let Some(pos) = node.position() {
                    self.convert_wiki(pos.start.offset..pos.end.offset)?;
                }
            }
            _ => {}
        }
        if self.warnings.len() > MAX_ENTRIES {
            return Err(self.limit_error());
        }
        // A wiki link inside a link label would produce nested Markdown links.
        let in_label = in_label || matches!(node, Node::Link(_) | Node::LinkReference(_));
        for child in node.children().into_iter().flatten() {
            self.visit(child, in_label)?;
        }
        Ok(())
    }

    fn limit_error(&self) -> String {
        error(
            self.path,
            self.lang.text(
                "Too many links or warnings. Split the export.",
                "For mange lenker eller varsler. Del eksporten.",
            ),
        )
    }

    fn check_url(&mut self, url: &str) {
        let raw = url.split(['#', '?']).next().unwrap_or("");
        if raw.is_empty() || url.starts_with("//") {
            return;
        }
        if let Ok(parsed) = url::Url::parse(url) {
            if !matches!(parsed.scheme(), "http" | "https" | "mailto" | "tel") {
                self.warn_link(url);
            }
            return;
        }
        let mut target = self.path.parent().unwrap().to_path_buf();
        for part in Path::new(&percent_decode(raw)).components() {
            match part {
                Component::CurDir => {}
                Component::Normal(name) => target.push(name),
                Component::ParentDir if target.pop() => {}
                _ => return self.warn_link(url),
            }
        }
        if !self.index.files.contains(&target) {
            self.warn_link(url);
        }
    }

    fn warn_link(&mut self, url: &str) {
        let short: String = url.chars().take(240).collect();
        self.warnings.push(error(
            self.path,
            format!(
                "{} → {short}",
                self.lang.text(
                    "Check missing, ambiguous or app-specific link",
                    "Sjekk manglende, tvetydig eller appspesifikk lenke"
                )
            ),
        ));
    }

    fn convert_wiki(&mut self, span: Range<usize>) -> Result<(), String> {
        for caps in self.wiki.captures_iter(&self.text[span.clone()]) {
            if self.edits.len() + self.warnings.len() >= MAX_ENTRIES {
                return Err(self.limit_error());
            }
            let token = caps.get(0).unwrap();
            let start = span.start + token.start();
            if self.text[..start].ends_with('\\') {
                continue;
            }
            let body = &caps[1];
            let (target, label) = body.split_once('|').unwrap_or((body, body));
            let (title, fragment) = target.split_at(target.find('#').unwrap_or(target.len()));
            let title = title.trim().strip_suffix(".md").unwrap_or(title.trim());
            let Some(Some(path)) = self.index.titles.get(&key(Path::new(title))) else {
                self.warn_link(body);
                continue;
            };
            if token.as_str().starts_with('!') {
                self.warn_link(body);
                continue;
            }
            let relative = relative_link_path_from_dirs(
                Path::new(""),
                self.path.parent().unwrap(),
                path,
                false,
            )
            .unwrap();
            let href = encode(relative.trim_start_matches("./"));
            let anchor = fragment
                .strip_prefix('#')
                .map(|f| format!("#{}", encode(f)))
                .unwrap_or_default();
            let replacement = format!("[{label}]({href}{anchor})");
            self.edits
                .push((start..span.start + token.end(), replacement));
        }
        Ok(())
    }
}

fn encode(value: &str) -> String {
    let mut result = String::new();
    for c in value.chars() {
        if !c.is_ascii() || c.is_ascii_alphanumeric() || "-._~/".contains(c) {
            result.push(c);
        } else {
            result.push_str(&format!("%{:02X}", c as u8));
        }
    }
    result
}
