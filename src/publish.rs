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

#[derive(Default)]
pub(crate) struct Page {
    pub html: String,
    pub title: String,
    pub assets: Vec<Asset>,
    pub omitted_links: usize,
    /// Private, for the local review only. Never include these in the HTML or a public manifest.
    pub omitted_targets: Vec<String>,
    pub omitted_embeds: usize,
    pub anchors: Vec<String>,
    pub links: Vec<String>,
    pub external_links: Vec<String>,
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
    let mut page = Page::default();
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
            } else if !included.is_empty() && crate::cli::is_markdown(file) {
                index.add(root, file, &[]);
            }
        }
    }
    let review = Review {
        page: &mut page,
        path,
        root,
        images,
        included,
        index,
        wiki: Vec::new(),
        link_bytes: 0,
    };
    let options = Options {
        format: Format::Html,
        ..Default::default()
    };
    let Output::File(bytes) =
        export::prepare_inner(text, path, root, files, style, options, Some(review))?
    else {
        return Err(ExportError::Invalid);
    };
    page.html = String::from_utf8(bytes).map_err(|_| ExportError::Invalid)?;
    Ok(page)
}

pub(crate) struct Review<'a> {
    pub page: &'a mut Page,
    path: &'a Path,
    root: Option<&'a Path>,
    images: HashSet<&'a Path>,
    included: &'a HashMap<PathBuf, String>,
    index: Index,
    link_bytes: usize,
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
                .root
                .or_else(|| self.path.parent())
                .and_then(Path::to_str)
                .is_some_and(|root| root.len() > 1 && text.contains(root))
        {
            return Err(ExportError::PrivatePath);
        }
        Ok(())
    }

    pub fn allows_image(&self, path: &Path) -> bool {
        self.root.is_none() || self.images.contains(path)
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

    fn internal(&self, target: &str, wiki: bool) -> Option<String> {
        let (file, fragment) = target
            .split_once('#')
            .map_or((target, None), |(p, f)| (p, Some(f)));
        let file = percent_decode(file.split('?').next()?.trim());
        let mut href = if file.is_empty() && fragment.is_some() {
            String::new()
        } else {
            if file.is_empty() || file.starts_with('/') || file.contains([':', '\\']) {
                return None;
            }
            let [path] = self.index.resolve(self.root?, self.path, &file, wiki) else {
                return None;
            };
            let name = self.included.get(path)?;
            if name.starts_with('.')
                || name.contains(['/', '\\', ':', '?', '#'])
                || !name.ends_with(".html")
            {
                return None;
            }
            name.clone()
        };
        if let Some(fragment) = fragment {
            href.push('#');
            href.push_str(&export::anchor(&percent_decode(fragment)));
        }
        Some(href)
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
        if let Some(href) = self.internal(url, wiki) {
            self.page.links.push(href.clone());
            Ok(Some(href))
        } else {
            self.page.omitted_links += 1;
            self.page.omitted_targets.push(url.to_owned());
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests;
