//! Saved-vault attachment inventory. Resolve against the same complete path
//! set as a move, without collapsing duplicate filenames or reading binaries.
use crate::file_preview::{extension, is_document};
use crate::note_composer::ComposeError as Error;
use crate::vault::{self, ContentStamp, IgnoreFilters};
use crate::vault_move::{self, Index};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Usage {
    Used,
    Unused,
    Unknown,
}

pub struct Reference {
    pub note: PathBuf,
    pub line: usize,
    pub card: Option<String>,
}

pub struct Attachment {
    pub path: PathBuf,
    pub stamp: Option<ContentStamp>,
    pub references: Vec<Reference>,
    pub uncertain: bool,
}

impl Attachment {
    pub fn usage(&self) -> Usage {
        if !self.references.is_empty() {
            Usage::Used
        } else if self.uncertain {
            Usage::Unknown
        } else {
            Usage::Unused
        }
    }

    pub fn matches(&self, root: &Path, query: &str) -> bool {
        let path = self
            .path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .to_lowercase();
        query.split_whitespace().all(|word| {
            if let Some(kind) = word.strip_prefix("type:") {
                return match kind {
                    "image" | "bilde" => vault::is_image_file(&self.path),
                    _ => extension(&self.path) == kind,
                };
            }
            if let Some(size) = word.strip_prefix(['>', '<']) {
                let (number, unit) = size.split_at(
                    size.find(|c: char| !c.is_ascii_digit() && c != '.')
                        .unwrap_or(size.len()),
                );
                let factor = match unit {
                    "" | "b" => 1.,
                    "kb" => 1024.,
                    "mb" => 1024. * 1024.,
                    "gb" => 1024. * 1024. * 1024.,
                    _ => return false,
                };
                return self.stamp.zip(number.parse::<f64>().ok()).is_some_and(
                    |((_, bytes), n)| {
                        if word.starts_with('>') {
                            bytes as f64 > n * factor
                        } else {
                            (bytes as f64) < n * factor
                        }
                    },
                );
            }
            path.contains(word)
        })
    }
}

#[derive(Default)]
pub struct Inventory {
    pub files: Vec<Attachment>,
    pub incomplete: bool,
}

pub fn scan(root: &Path, filters: &IgnoreFilters) -> Inventory {
    let (paths, mut incomplete) = vault::move_files(root, filters);
    let covers = vault_move::cover_keys(&paths).unwrap_or_else(|_| {
        incomplete = true;
        Default::default()
    });
    let mut index = Index::default();
    let mut files = HashMap::new();
    for path in &paths {
        index.add(root, path, &[]);
        if !is_document(path) {
            let stamp = vault::content_stamp(path);
            files.insert(
                path.clone(),
                Attachment {
                    path: path.clone(),
                    stamp,
                    references: Vec::new(),
                    uncertain: stamp.is_none(),
                },
            );
        }
    }
    for note in paths.iter().filter(|p| vault_move::reference_document(p)) {
        let Ok(text) = std::fs::read_to_string(note) else {
            incomplete = true;
            continue;
        };
        let mut record = |matches: &[PathBuf], line, card: Option<&str>| {
            for path in matches {
                let Some(file) = files.get_mut(path) else {
                    continue;
                };
                if matches.len() != 1 {
                    file.uncertain = true;
                } else if file.references.last().is_none_or(|r| r.note != *note) {
                    file.references.push(Reference {
                        note: note.clone(),
                        line,
                        card: card.map(str::to_owned),
                    });
                }
            }
        };
        let mut markdown = |text: &str, card: Option<&str>| -> Result<(), Error> {
            let mut line = 1;
            let mut previous = 0;
            for link in vault_move::markdown_targets(root, text, &covers)? {
                line += text[previous..link.span.start]
                    .bytes()
                    .filter(|&b| b == b'\n')
                    .count();
                previous = link.span.start;
                record(link.resolve(&index, root, note), line, card);
            }
            Ok(())
        };
        if !crate::canvas::is_canvas(note) {
            incomplete |= markdown(&text, None).is_err();
            continue;
        }
        let Ok(board) = crate::canvas::CanvasDocument::parse(&text) else {
            incomplete = true;
            continue;
        };
        for node in board.nodes().iter().filter(|n| n["type"] == "text") {
            if let Some(text) = node["text"].as_str() {
                incomplete |= markdown(text, node["id"].as_str()).is_err();
            }
        }
        for node in board.nodes() {
            let field = match node["type"].as_str() {
                Some("file") => "file",
                Some("group") => "background",
                _ => continue,
            };
            if let Some(raw) = node[field].as_str() {
                let relative = raw.split(['#', '^']).next().unwrap().replace('\\', "/");
                let target = root.join(relative);
                record(&[target], 1, node["id"].as_str());
            }
        }
    }
    let mut files: Vec<_> = files.into_values().collect();
    for file in &mut files {
        file.uncertain |= incomplete;
    }
    files.sort_by(|a, b| {
        b.stamp
            .map(|s| s.1)
            .cmp(&a.stamp.map(|s| s.1))
            .then_with(|| a.path.cmp(&b.path))
    });
    Inventory { files, incomplete }
}

pub fn destination(
    root: &Path,
    source: &Path,
    input: &str,
    filters: &IgnoreFilters,
) -> Result<PathBuf, Error> {
    let mut path = root.to_owned();
    for part in input.trim().split('/') {
        path.push(part);
        if part.is_empty()
            || part.starts_with('.')
            || part != part.trim()
            || part.contains([':', '\\', '<', '>', '"', '|', '?', '*', '#', '^', '[', ']'])
            || part.chars().any(char::is_control)
            || vault::SKIP_DIRS.contains(&part)
            || filters.matches(root, &path)
            || path.is_symlink()
        {
            return Err(Error::InvalidPath);
        }
    }
    if path == source || extension(&path) != extension(source) || is_document(&path) {
        return Err(Error::InvalidPath);
    }
    Ok(path)
}

/// A compact byte size for the status line, e.g. `4.2 MB`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024. && unit < UNITS.len() - 1 {
        value /= 1024.;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_size_uses_readable_units() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(2048), "2.0 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
    }
}
