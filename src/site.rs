//! A frozen set of public pages. No source paths, receipts or temporary files go in the HTML.
mod destination;
#[cfg(test)]
mod tests;

pub(crate) use destination::Destination;

use crate::{
    cli::is_markdown,
    export::{escape, ExportError, Style},
    publish::{self, Page},
    settings::Language,
    vault::{move_files, IgnoreFilters},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use unicode_normalization::UnicodeNormalization;

const MAX_PAGES: usize = 256;
const MAX_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug)]
pub(crate) enum Error {
    Selection,
    Source,
    Limit,
    Render(PathBuf, ExportError),
    Folder,
    Conflict(String),
    Write,
}

#[derive(Clone, Default)]
pub(crate) struct Selection {
    pub notes: BTreeSet<PathBuf>,
    pub home: Option<PathBuf>,
    pub every_page: bool,
}

fn inventory(root: &Path, filters: &IgnoreFilters) -> Result<Vec<PathBuf>, Error> {
    if !root.is_absolute() || root.canonicalize().as_deref().ok() != Some(root) {
        return Err(Error::Source);
    }
    let (files, incomplete) = move_files(root, filters);
    if incomplete {
        return Err(Error::Source);
    }
    Ok(files)
}

impl Selection {
    /// Expand folders once. A later save or a new note never enlarges a reviewed selection.
    pub fn include(
        &mut self,
        root: &Path,
        paths: &[PathBuf],
        filters: &IgnoreFilters,
    ) -> Result<(), Error> {
        let files = inventory(root, filters)?;
        let mut notes = self.notes.clone();
        for path in paths {
            let path = path.components().as_path();
            if path.is_symlink() {
                return Err(Error::Selection);
            }
            let path = path.canonicalize().map_err(|_| Error::Selection)?;
            if !path.starts_with(root) {
                return Err(Error::Selection);
            }
            let mut found = false;
            for file in files
                .iter()
                .filter(|f| f.starts_with(&path) && is_markdown(f))
            {
                found = true;
                notes.insert(
                    file.strip_prefix(root)
                        .map_err(|_| Error::Source)?
                        .to_owned(),
                );
                if notes.len() > MAX_PAGES {
                    return Err(Error::Limit);
                }
            }
            if !found {
                return Err(Error::Selection);
            }
        }
        self.notes = notes;
        Ok(())
    }

    pub fn remove(&mut self, path: &Path) {
        self.notes.remove(path);
        if self.home.as_deref() == Some(path) {
            self.home = None;
        }
    }
}

pub(crate) struct Entry {
    pub source: PathBuf,
    pub page: Page,
    pub collision: bool,
    pub broken: Vec<String>,
}

pub(crate) struct Site {
    root: PathBuf,
    pub pages: BTreeMap<String, Entry>,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

// A path suffix keeps the other copy's URL stable when a duplicate is withdrawn.
// Only the selected stem is readable. Directory names never appear in a URL.
fn slug(source: &Path) -> String {
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    let ascii = stem
        .nfkd()
        .filter(|c| c.is_ascii())
        .collect::<String>()
        .to_ascii_lowercase();
    let slug = ascii
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if slug.is_empty() {
        "note".to_owned()
    } else {
        slug.chars().take(48).collect()
    }
}

impl Site {
    pub fn build(
        root: &Path,
        selection: &Selection,
        filters: &IgnoreFilters,
        style: &Style,
        language: Language,
    ) -> Result<Self, Error> {
        let home = selection
            .home
            .as_ref()
            .filter(|p| selection.notes.contains(*p))
            .ok_or(Error::Selection)?;
        let files = inventory(root, filters)?;
        let mut included = HashMap::new();
        let mut counts = HashMap::new();
        for source in &selection.notes {
            let path = root.join(source);
            if !is_markdown(source)
                || files.binary_search(&path).is_err()
                || path.canonicalize().ok().as_ref() != Some(&path)
            {
                return Err(Error::Source);
            }
            let name = if source == home {
                "index.html".to_owned()
            } else {
                let slug = slug(source);
                *counts.entry(slug.clone()).or_insert(0usize) += 1;
                // The same name on every system.
                let mut path = source.as_os_str().as_encoded_bytes().to_vec();
                if cfg!(windows) {
                    path.iter_mut()
                        .filter(|byte| **byte == b'\\')
                        .for_each(|byte| *byte = b'/');
                }
                let hash = digest(&path);
                format!("page-{slug}-{}.html", &hash[..12])
            };
            included.insert(path, name);
        }
        let inventory = publish::Inventory::new(Some(root), &files, &included);
        let mut pages = BTreeMap::new();
        let mut bytes = 0;
        for source in &selection.notes {
            let path = root.join(source);
            let name = &included[&path];
            if pages.contains_key(name) {
                return Err(Error::Conflict(name.clone()));
            }
            let mut text = String::new();
            let mut options = fs::OpenOptions::new();
            options.read(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
            }
            let file = options.open(&path).map_err(|_| Error::Source)?;
            if !file.metadata().is_ok_and(|m| m.is_file())
                || path.canonicalize().ok().as_ref() != Some(&path)
            {
                return Err(Error::Source);
            }
            file.take(2 * 1024 * 1024 + 1)
                .read_to_string(&mut text)
                .map_err(|_| Error::Source)?;
            let page = inventory
                .render(&text, &path, style)
                .map_err(|e| Error::Render(source.clone(), e))?;
            bytes += page.html.len();
            if bytes > MAX_BYTES {
                return Err(Error::Limit);
            }
            pages.insert(
                name.clone(),
                Entry {
                    source: source.clone(),
                    page,
                    collision: source != home && counts[&slug(source)] > 1,
                    broken: Vec::new(),
                },
            );
        }

        let mut site = Self {
            root: root.to_owned(),
            pages,
        };
        site.finish(selection.every_page, language)?;
        Ok(site)
    }

    fn finish(&mut self, every_page: bool, language: Language) -> Result<(), Error> {
        let mut bytes = 0;
        let mut anchors = HashMap::new();
        let mut list = String::new();
        for (name, entry) in &self.pages {
            anchors.insert(
                name.clone(),
                entry.page.anchors.iter().cloned().collect::<HashSet<_>>(),
            );
            let title: String = entry.page.title.chars().take(120).collect();
            list.push_str(&format!(
                r#"<li><a href="{name}">{}</a></li>"#,
                escape(&title)
            ));
        }
        let count = self.pages.len();
        let menu = language.text("Pages", "Sider");
        let home = language.text("Home", "Forside");
        let lang = language.text("en", "nb");
        let link = regex::Regex::new(r#"<a href="([^"]*)">"#).unwrap();
        for (name, entry) in &mut self.pages {
            let page = &mut entry.page;
            for href in &page.links {
                let Some((file, fragment)) = href.split_once('#') else {
                    continue;
                };
                let file = if file.is_empty() { name.as_str() } else { file };
                if !anchors.get(file).is_some_and(|ids| ids.contains(fragment)) {
                    entry.broken.push(href.clone());
                }
            }
            // Only our renderer emits HTML tags. Leave a bad fragment's label as plain text.
            if !entry.broken.is_empty() {
                let broken: HashSet<_> = entry.broken.iter().map(String::as_str).collect();
                page.html = link
                    .replace_all(&page.html, |caps: &regex::Captures<'_>| {
                        if broken.contains(&caps[1]) {
                            "<a>".to_owned()
                        } else {
                            caps[0].to_owned()
                        }
                    })
                    .into_owned();
            }
            let mut nav = format!(r#"<nav aria-label="{menu}"><a href="index.html">{home}</a>"#);
            if every_page || name == "index.html" {
                let open = if name == "index.html" { " open" } else { "" };
                nav.push_str(&format!(
                    r#"<details{open}><summary>{menu} ({count})</summary><ol>{list}</ol></details>"#
                ));
            }
            nav.push_str("</nav><hr>");
            page.html = page
                .html
                .replacen("<html>", &format!(r#"<html lang="{lang}">"#), 1)
                .replacen("<body>", &format!("<body>{nav}<main>"), 1)
                .replacen("</body>", "</main></body>", 1);
            bytes += page.html.len();
            if bytes > MAX_BYTES {
                return Err(Error::Limit);
            }
        }
        Ok(())
    }

    pub fn preview(&self) -> Result<tempfile::TempDir, Error> {
        let folder = tempfile::tempdir().map_err(|_| Error::Write)?;
        for (name, entry) in &self.pages {
            crate::export::save(&folder.path().join(name), entry.page.html.as_bytes())
                .map_err(|_| Error::Write)?;
        }
        Ok(folder)
    }
}
