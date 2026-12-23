//! Optional, read-only compatibility inventory. No execution, network, or writes.
use crate::{bases, canvas::CanvasDocument, file_preview, properties, vault};
use markdown::mdast::{Node, Text, Yaml};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Missing,
    Ambiguous,
    Classes,
    Snippet,
    PartialCanvas,
    BaseIssue,
    Skipped,
    Script,
    Plugin,
    QueryIssue,
    Links,
    Template,
    Query,
    Base,
    Canvas,
}

#[derive(Default)]
pub struct Examples {
    pub count: usize,
    pub paths: Vec<String>,
}

#[derive(Default)]
pub struct Report {
    pub documents: usize,
    pub groups: BTreeMap<Kind, Examples>,
    pub enabled: Vec<String>,
}

impl Report {
    fn record(&mut self, kind: Kind, path: &Path, detail: &str) {
        let group = self.groups.entry(kind).or_default();
        group.count += 1;
        if group.paths.len() < 5 {
            let mut example = crate::native_path::portable(path);
            if !detail.is_empty() {
                example.push_str(" · ");
                example.extend(detail.lines().next().unwrap_or("").chars().take(120));
            }
            if !group.paths.contains(&example) {
                group.paths.push(example);
            }
        }
    }

    fn base(&mut self, path: &Path, yaml: &str) {
        for view in bases::base_diagnostics(yaml) {
            match view {
                Ok(()) => self.record(Kind::Base, path, ""),
                Err(detail) => self.record(Kind::BaseIssue, path, &detail),
            }
        }
    }

    fn inspect_node(&mut self, path: &Path, node: &Node) {
        match node {
            Node::Code(code) => {
                let lang = code.lang.as_deref().unwrap_or("");
                let kind = match lang {
                    "query" if crate::search_query::parse_query(&code.value).is_ok() => Kind::Query,
                    "query" => Kind::QueryIssue,
                    "dataview" if bases::dataview_diagnostic(&code.value).is_ok() => Kind::Query,
                    "dataview" => Kind::QueryIssue,
                    "base" => return self.base(path, &code.value),
                    "dataviewjs" => Kind::Script,
                    "tasks" | "tracker" | "button" | "meta-bind" | "charts" | "ad-note" => {
                        Kind::Plugin
                    }
                    _ => return,
                };
                self.record(kind, path, lang);
            }
            Node::InlineCode(code)
                if code.value.starts_with('=') || code.value.starts_with("$=") =>
            {
                self.record(Kind::Plugin, path, "Dataview")
            }
            Node::Text(Text { value, .. }) | Node::Yaml(Yaml { value, .. }) => {
                if value.contains("{{") || value.contains("<%") {
                    {
                        let supported = crate::templater::diagnostics(value).is_empty();
                        self.record(
                            if supported {
                                Kind::Template
                            } else {
                                Kind::Script
                            },
                            path,
                            if value.contains("<%") {
                                "Templater"
                            } else {
                                "{{…}}"
                            },
                        );
                    }
                }
            }
            _ => {
                for child in node.children().into_iter().flatten() {
                    self.inspect_node(path, child);
                }
            }
        }
    }
}

#[derive(Default)]
struct Index {
    paths: HashSet<String>,
    wiki_paths: HashSet<String>,
    names: HashMap<String, usize>,
}

impl Index {
    fn add(&mut self, path: &Path) {
        let key = crate::native_path::portable(path).to_lowercase();
        self.paths.insert(key);
        if let Some(name) = path.file_name() {
            *self
                .names
                .entry(name.to_string_lossy().to_lowercase())
                .or_default() += 1;
        }
        if matches!(file_preview::extension(path).as_str(), "md" | "markdown") {
            self.wiki_paths
                .insert(crate::native_path::portable(&path.with_extension("")).to_lowercase());
            if let Some(name) = path.file_stem() {
                *self
                    .names
                    .entry(name.to_string_lossy().to_lowercase())
                    .or_default() += 1;
            }
        }
    }

    fn add_aliases(&mut self, path: &Path, aliases: Vec<String>) {
        if aliases.is_empty() {
            return;
        }
        // Count distinct destination files, even when a note repeats an alias
        // or uses its own title as an alias with different capitalization.
        let mut seen = HashSet::new();
        for name in [path.file_name(), path.file_stem()].into_iter().flatten() {
            seen.insert(name.to_string_lossy().to_lowercase());
        }
        for alias in aliases {
            let key = alias.to_lowercase();
            if seen.insert(key.clone()) {
                *self.names.entry(key).or_default() += 1;
            }
        }
    }

    fn resolve(&self, source: &Path, target: &str, wiki: bool) -> Kind {
        let plain = target.split(['#', '?']).next().unwrap_or_default().trim();
        let key = if wiki {
            plain.to_lowercase()
        } else {
            vault::percent_decode(plain).to_lowercase()
        };
        let exists = |path: &Path| {
            let mut rel = PathBuf::new();
            for part in path.components() {
                match part {
                    Component::Normal(p) => rel.push(p),
                    Component::CurDir => {}
                    Component::ParentDir if rel.pop() => {}
                    _ => return false,
                }
            }
            let key = crate::native_path::portable(&rel).to_lowercase();
            self.paths.contains(&key) || (wiki && self.wiki_paths.contains(&key))
        };
        if !wiki || key.starts_with("./") || key.starts_with("../") {
            if exists(&source.parent().unwrap_or(Path::new("")).join(&key)) {
                return Kind::Links;
            }
        } else if !key.contains('/') {
            return match self.names.get(&key) {
                Some(1) => Kind::Links,
                Some(_) => Kind::Ambiguous,
                None => Kind::Missing,
            };
        }
        if exists(Path::new(&key)) {
            Kind::Links
        } else {
            Kind::Missing
        }
    }
}

const MAX_FILE: u64 = 4 * 1024 * 1024;

fn read(root: &Path, path: &Path) -> Option<String> {
    let absolute = root.join(path);
    if !absolute.canonicalize().ok()?.starts_with(root) {
        return None;
    }
    let input = fs::File::open(absolute).ok()?;
    if input.metadata().ok()?.len() > MAX_FILE {
        return None;
    }
    let mut text = String::new();
    input.take(MAX_FILE + 1).read_to_string(&mut text).ok()?;
    (text.len() <= MAX_FILE as usize).then_some(text)
}

pub fn scan(root: &Path, enabled: Vec<String>, cancel: &AtomicBool) -> Option<Report> {
    let mut report = Report {
        enabled,
        ..Report::default()
    };
    let mut index = Index::default();
    let mut documents = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(root.join(&dir)) else {
            report.record(Kind::Skipped, &dir, "");
            continue;
        };
        for entry in entries {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let Ok(entry) = entry else {
                report.record(Kind::Skipped, &dir, "");
                continue;
            };
            let name = entry.file_name();
            let path = dir.join(&name);
            if name.to_string_lossy().starts_with('.') && path != Path::new(".obsidian") {
                continue;
            }
            if dir == Path::new(".obsidian") && name != "snippets" {
                continue;
            }
            let Ok(ty) = entry.file_type() else {
                report.record(Kind::Skipped, &path, "");
                continue;
            };
            if ty.is_symlink() {
                report.record(Kind::Skipped, &path, "");
                continue;
            }
            if ty.is_dir() {
                pending.push(path);
                continue;
            }
            if !ty.is_file() {
                continue;
            }
            if path.starts_with(".obsidian") {
                if file_preview::extension(&path) == "css" {
                    report.record(Kind::Snippet, &path, "")
                }
                continue;
            }
            index.add(&path);
            if file_preview::is_document(&path) {
                documents.push(path)
            }
        }
    }
    documents.sort();
    // Resolve aliases after all notes have been seen, without retaining document bodies.
    let mut deferred = Vec::new();
    for (i, path) in documents.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let Some(text) = read(root, path) else {
            report.record(Kind::Skipped, path, "");
            continue;
        };
        report.documents += 1;
        let links = match file_preview::extension(path).as_str() {
            "base" => {
                report.base(path, &text);
                continue;
            }
            "canvas" => {
                let Ok(canvas) = CanvasDocument::parse(&text) else {
                    report.record(Kind::PartialCanvas, path, "JSON");
                    continue;
                };
                let partial = canvas.nodes().iter().any(|node| {
                    canvas.geometry_is_unsupported(node)
                        || !matches!(
                            node["type"].as_str(),
                            Some("file" | "text" | "link" | "group")
                        )
                });
                report.record(
                    if partial {
                        Kind::PartialCanvas
                    } else {
                        Kind::Canvas
                    },
                    path,
                    "",
                );
                for target in canvas.vault_file_references() {
                    let kind = index.resolve(Path::new(""), &target, false);
                    report.record(kind, path, &target);
                }
                canvas.text_link_targets()
            }
            _ => {
                if text.starts_with("---") {
                    index.add_aliases(path, properties::frontmatter_aliases(&text));
                    for class in properties::frontmatter_cssclasses(&text) {
                        report.record(Kind::Classes, path, &class);
                    }
                }
                if !text.contains(['[', '~', '\u{60}', '{', '<']) {
                    continue;
                }
                let mut options = markdown::ParseOptions::gfm();
                options.constructs.frontmatter = true;
                let Ok(node) = crate::markdown_tree::to_mdast(&text, &options) else {
                    report.record(Kind::Skipped, path, "Markdown");
                    continue;
                };
                report.inspect_node(path, &node);
                vault::local_targets_in(&node)
            }
        };
        for (target, wiki) in links {
            if wiki && !target.contains('/') {
                deferred.push((i, target));
            } else {
                report.record(index.resolve(path, &target, wiki), path, &target);
            }
        }
    }
    for (i, target) in deferred {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let path = &documents[i];
        report.record(index.resolve(path, &target, true), path, &target);
    }
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_vault_distinguishes_configured_plugins_from_use_without_writing() {
        use Kind::*;
        let root = std::env::temp_dir().join(format!("rista-check-{}", std::process::id()));
        fs::create_dir_all(root.join(".obsidian/snippets")).unwrap();
        // Match plan_import even when the temporary directory is a symlink on macOS.
        let root = root.canonicalize().unwrap();
        let files=[
            ("Index.md","---\ncssclasses: [wide]\n---\n[[Harbour]] [[Port]] ![[waves.png]] [missing](absent.md)\n\n~~~query\nhello\n~~~\n~~~dataviewjs\ndv.list()\n~~~\n~~~tasks\nnot done\n~~~\n~~~rust\n[[skip]]\n~~~\n"),
            ("Harbour.md","---\naliases: [Port, PORT, Harbour, Harbour.md]\n---\n# Harbour\n"),
            ("Template.md","{{date:YYYY-MM-DD}} · <% tp.file.title %>"),
            ("Script.md","<%* tp.user.no() %>"),
            (".obsidian/snippets/column.css",".wide {}"),
            ("Projects.base","views:\n  - type: table\n  - type: map\n"),
            ("Bad.base","formulas:\n  sum: '1 + )'\nviews:\n  - type: table\n"),
            ("Board.canvas",r#"{"nodes":[],"edges":[]}"#),
            ("waves.png","fixture"),
        ];
        for (name, text) in files {
            fs::write(root.join(name), text).unwrap()
        }
        let enabled = vec!["unused-plugin".to_string()];
        let stop = AtomicBool::new(true);
        assert!(scan(&root, enabled.clone(), &stop).is_none());
        stop.store(false, Ordering::Relaxed);
        for _ in 0..2 {
            let r = scan(&root, enabled.clone(), &stop).unwrap();
            assert_eq!(r.documents, 7);
            assert_eq!(r.enabled, enabled);
            for (kind, count) in [
                (Links, 3),
                (Missing, 1),
                (Classes, 1),
                (Snippet, 1),
                (Script, 2),
                (Template, 1),
                (Query, 1),
                (Plugin, 1),
                (Base, 1),
                (BaseIssue, 2),
                (Canvas, 1),
            ] {
                assert_eq!(
                    r.groups.get(&kind).map(|g| g.count),
                    Some(count),
                    "{kind:?}"
                );
            }
            assert_eq!(r.groups[&Missing].paths, ["Index.md · absent.md"]);
            assert!(r.groups[&BaseIssue]
                .paths
                .iter()
                .any(|p| p.starts_with("Projects.base")));
        }
        for (name, text) in files {
            assert_eq!(fs::read(root.join(name)).unwrap(), text.as_bytes())
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn template_expressions_in_frontmatter_are_checked_once() {
        let mut options = markdown::ParseOptions::gfm();
        options.constructs.frontmatter = true;
        for (tag, kind) in [
            ("<% tp.user.created() %>", Kind::Script),
            ("<% tp.file.title %>", Kind::Template),
        ] {
            let source = format!("---\ncreated: {tag}\n---\n# Note\n");
            let node = markdown::to_mdast(&source, &options).unwrap();
            let mut report = Report::default();
            report.inspect_node(Path::new("Daily.md"), &node);
            assert_eq!(report.groups.get(&kind).map(|g| g.count), Some(1));
            assert_eq!(report.groups[&kind].paths, ["Daily.md · Templater"]);
        }
    }

    #[test]
    fn markdown_destinations_require_a_literal_file_path() {
        let mut index = Index::default();
        let source = Path::new("Index.md");
        index.add(Path::new("Notes/Target.md"));
        assert_eq!(index.resolve(source, "Notes/Target", true), Kind::Links);
        assert_eq!(index.resolve(source, "Notes/Target", false), Kind::Missing);
        assert_eq!(index.resolve(source, "Notes/Target.md", false), Kind::Links);
        index.add(Path::new("Notes/Target"));
        assert_eq!(index.resolve(source, "Notes/Target", false), Kind::Links);
    }

    #[test]
    fn relative_targets_remain_inside_the_inventory() {
        let mut index = Index::default();
        index.add(Path::new("A/Bay.md"));
        index.add(Path::new("C/Bay.md"));
        index.add(Path::new("A/Blå sky.png"));
        let p = Path::new("B/Sky.md");
        assert_eq!(index.resolve(p, "Bay", true), Kind::Ambiguous);
        assert_eq!(index.resolve(p, "../A/Bay#One", true), Kind::Links);
        assert_eq!(
            index.resolve(p, "../A/Bl%C3%A5%20sky.png", false),
            Kind::Links
        );
        assert_eq!(index.resolve(p, "../../A/Bay.md", false), Kind::Missing);
    }
}
