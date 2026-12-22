//! Publication is an opt-in rendering policy. A page owns all the bytes the reader gets.
pub(crate) mod destination;

use crate::{
    export::{self, ExportError, Format, Options, Output, Style},
    settings::Language,
    vault::percent_decode,
    vault_move::{wiki_ranges, Index},
};
use markdown::mdast::Node;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum AssetKind {
    Image,
    Diagram,
    Math,
}

pub(crate) struct Asset {
    pub label: String,
    pub bytes: usize,
    pub kind: AssetKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Reason {
    Ambiguous,
    Excluded,
    Unresolved,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct OmittedTarget {
    pub target: String,
    pub reason: Reason,
    occurrences: usize,
}

impl OmittedTarget {
    pub fn review_label(&self, language: Language) -> String {
        if self.occurrences == 1 {
            return self.target.clone();
        }
        format!(
            "{} · {} {}",
            self.target,
            self.occurrences,
            language.text("links", "lenker")
        )
    }
}

impl Reason {
    pub fn heading(self, language: Language) -> &'static str {
        match self {
            Self::Excluded => {
                language.text("Notes outside the selection", "Notater utenfor utvalget")
            }
            Self::Unresolved => language.text("Unresolved links", "Ukjente lenkemål"),
            Self::Ambiguous => language.text("Multiple matches", "Flere treff"),
            Self::Unsupported => language.text("Unsupported links", "Lenker som ikke støttes"),
        }
    }
}

#[derive(Default)]
pub(crate) struct Page {
    pub html: String,
    pub title: String,
    pub assets: Vec<Asset>,
    pub omitted_links: usize,
    /// Private, for the local review only. Never include these in the HTML or a public manifest.
    pub omitted_targets: Vec<OmittedTarget>,
    pub omitted_embeds: usize,
    pub anchors: Vec<String>,
    pub links: Vec<String>,
    pub external_links: Vec<String>,
}

impl Page {
    pub(crate) fn omission_summary(&self, language: Language) -> String {
        let links = self.omitted_links;
        let targets = self.omitted_targets.len();
        if links == targets {
            return format!(
                "{} · {links}",
                language.text("Links omitted", "Utelatte lenker")
            );
        }
        let notes = self
            .omitted_targets
            .iter()
            .all(|item| item.reason == Reason::Excluded);
        let unit = match (notes, targets) {
            (true, 1) => language.text("note", "notat"),
            (true, _) => language.text("notes", "notater"),
            (false, 1) => language.text("destination", "mål"),
            (false, _) => language.text("destinations", "mål"),
        };
        match language {
            Language::English => format!("{links} links to {targets} {unit} omitted"),
            Language::Norwegian => format!("{links} lenker til {targets} {unit} utelatt"),
        }
    }
}

/// Files are the visible vault inventory, including excluded notes for ambiguity checks.
/// Only explicitly selected Markdown paths have public, relative HTML names.
pub(crate) fn render(
    text: &str,
    path: &Path,
    root: Option<&Path>,
    files: &[PathBuf],
    style: &Style,
    included: &HashMap<PathBuf, String>,
) -> Result<Page, ExportError> {
    Inventory::new(root, files, included).render(text, path, style)
}

/// Build the resolver once per snapshot, even for a garden of many pages.
pub(crate) struct Inventory<'a> {
    root: Option<&'a Path>,
    files: &'a [PathBuf],
    included: &'a HashMap<PathBuf, String>,
    images: HashSet<&'a Path>,
    index: Index,
}

impl<'a> Inventory<'a> {
    pub fn new(
        root: Option<&'a Path>,
        files: &'a [PathBuf],
        included: &'a HashMap<PathBuf, String>,
    ) -> Self {
        let mut index = Index::default();
        let mut images = HashSet::new();
        if let Some(root) = root {
            for file in files {
                let Ok(relative) = file.strip_prefix(root) else {
                    continue;
                };
                if relative
                    .components()
                    .any(|p| p.as_os_str().to_string_lossy().starts_with('.'))
                {
                    continue;
                }
                if crate::vault::is_image_file(file) {
                    images.insert(file.as_path());
                } else if crate::cli::is_markdown(file) {
                    index.add(root, file, &[]);
                }
            }
        }
        Self {
            root,
            files,
            included,
            images,
            index,
        }
    }

    pub fn render(&self, text: &str, path: &Path, style: &Style) -> Result<Page, ExportError> {
        let mut page = Page::default();
        let review = Review {
            page: &mut page,
            path,
            inventory: self,
            wiki: Vec::new(),
            link_bytes: 0,
            omitted: HashMap::new(),
        };
        let options = Options {
            format: Format::Html,
            ..Default::default()
        };
        let Output::File(bytes) = export::prepare_inner(
            text,
            path,
            self.root,
            self.files,
            style,
            options,
            Some(review),
        )?
        else {
            return Err(ExportError::Invalid);
        };
        page.html = String::from_utf8(bytes).map_err(|_| ExportError::Invalid)?;
        // One heading per reason, in reading order within each group.
        page.omitted_targets.sort_by_key(|item| item.reason);
        Ok(page)
    }
}

pub(crate) struct Review<'a> {
    pub page: &'a mut Page,
    path: &'a Path,
    inventory: &'a Inventory<'a>,
    link_bytes: usize,
    omitted: HashMap<(Reason, String), usize>,
    pub wiki: Vec<String>,
}

impl Review<'_> {
    // Link destinations are handled separately. A literal path in public prose,
    // code or a diagram can't be shortened reliably (filenames can contain spaces).
    pub fn check_literal(&self, node: &Node) -> Result<(), ExportError> {
        let text = match node {
            Node::Text(v) => &v.value,
            Node::Code(v) => &v.value,
            Node::InlineCode(v) => &v.value,
            Node::Math(v) => &v.value,
            Node::InlineMath(v) => &v.value,
            _ => return Ok(()),
        };
        static LOCAL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(r#"(?i)(^|[\s"'=(>])(?:file:/|~/|/(?:users|home|volumes|private|var|tmp)/|[a-z]:[\\/]|(?:\.rista|\.obsidian)/)"#).unwrap()
        });
        if LOCAL.is_match(text)
            || self
                .inventory
                .root
                .or_else(|| self.path.parent())
                .map(crate::native_path::desktop)
                .and_then(Path::to_str)
                .is_some_and(|root| root.len() > 1 && text.contains(root))
        {
            return Err(ExportError::PrivatePath);
        }
        Ok(())
    }

    pub fn allows_image(&self, path: &Path) -> bool {
        self.inventory.root.is_none() || self.inventory.images.contains(path)
    }

    // Markdown may split a wiki target across emphasis, autolinks or table cells.
    // Keep it opaque to the parser. Only text openers are eligible, never code or math.
    pub fn mask_wiki(&mut self, text: &str, ast: &Node) -> Result<String, ExportError> {
        let mut stack = vec![(ast, 0)];
        let mut out = String::new();
        let mut cursor = 0;
        while let Some((node, depth)) = stack.pop() {
            if depth > 128 {
                return Err(ExportError::TooLarge);
            }
            if let Node::Text(v) = node {
                let Some(pos) = &v.position else { continue };
                for range in wiki_ranges(text, pos.start.offset..pos.end.offset) {
                    if range.start < cursor {
                        continue;
                    }
                    out.push_str(&text[cursor..range.start]);
                    out.push_str(&format!("rista-{}", self.wiki.len()));
                    cursor = range.end;
                    self.wiki.push(text[range].to_owned());
                }
            } else if let Some(children) = node.children() {
                stack.extend(children.iter().rev().map(|n| (n, depth + 1)));
            }
        }
        out.push_str(&text[cursor..]);
        Ok(out)
    }

    pub fn omitted_embed(&mut self, language: Language) -> String {
        self.page.omitted_embeds += 1;
        format!(
            "<em>[{}]</em>",
            language.text("Embed omitted", "Innebygging utelatt")
        )
    }

    fn internal(&self, target: &str, wiki: bool) -> Result<String, (Reason, String)> {
        let omit = |reason| {
            let decoded = percent_decode(target);
            let target = if decoded.chars().any(char::is_control) || decoded.contains('�') {
                target.to_owned()
            } else {
                decoded
            };
            (reason, target)
        };
        let (file, fragment) = target
            .split_once('#')
            .map_or((target, None), |(p, f)| (p, Some(f)));
        let file = percent_decode(file.split_once('?').map_or(file, |(path, _)| path).trim());
        let mut href = if file.is_empty() && fragment.is_some() {
            String::new()
        } else {
            if file.is_empty() || file.starts_with('/') || file.contains([':', '\\']) {
                return Err(omit(Reason::Unsupported));
            }
            let root = self
                .inventory
                .root
                .ok_or_else(|| omit(Reason::Unresolved))?;
            let path = match self.inventory.index.resolve(root, self.path, &file, wiki) {
                [] => return Err(omit(Reason::Unresolved)),
                [path] => path,
                _ => return Err(omit(Reason::Ambiguous)),
            };
            // A wiki name and a relative Markdown URL can refer to one
            // excluded file. Group by its vault-relative path in the review.
            let name = self.inventory.included.get(path).ok_or_else(|| {
                (
                    Reason::Excluded,
                    path.strip_prefix(root)
                        .expect("indexed in vault")
                        .to_string_lossy()
                        .replace('\\', "/"),
                )
            })?;
            if name.starts_with('.')
                || name.contains(['/', '\\', ':', '?', '#'])
                || !name.ends_with(".html")
            {
                return Err(omit(Reason::Unsupported));
            }
            name.clone()
        };
        if let Some(fragment) = fragment {
            href.push('#');
            href.push_str(&export::anchor(&percent_decode(fragment)));
        }
        Ok(href)
    }

    pub fn link(&mut self, url: &str, wiki: bool) -> Result<Option<String>, ExportError> {
        // Repeated references can expand one very long definition even when omitted from HTML.
        self.link_bytes += url.len();
        if self.link_bytes > 64 * 1024 * 1024 {
            return Err(ExportError::TooLarge);
        }
        if !wiki
            && url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "mailto"))
        {
            self.page.external_links.push(url.to_owned());
            return Ok(Some(url.to_owned()));
        }
        match self.internal(url, wiki) {
            Ok(href) => {
                self.page.links.push(href.clone());
                Ok(Some(href))
            }
            Err((reason, target)) => {
                self.page.omitted_links += 1;
                let index =
                    self.omitted
                        .entry((reason, target))
                        .or_insert_with_key(|(_, target)| {
                            let index = self.page.omitted_targets.len();
                            self.page.omitted_targets.push(OmittedTarget {
                                target: target.clone(),
                                reason,
                                occurrences: 0,
                            });
                            index
                        });
                self.page.omitted_targets[*index].occurrences += 1;
                Ok(None)
            }
        }
    }
}

#[cfg(test)]
mod tests;
