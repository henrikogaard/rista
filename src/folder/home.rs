//! Personal dashboard state lives in the user's settings, outside the vault.
use super::Layout;
use crate::settings::TreeSort;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub recent: Vec<PathBuf>,
    pub folders: BTreeMap<PathBuf, Preferences>,
}

impl Home {
    pub fn remember(&mut self, path: &Path) {
        if self.recent.first().is_some_and(|first| first == path) {
            return;
        }
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(48);
    }

    pub fn repoint(&mut self, source: &Path, destination: &Path) {
        let mut seen = std::collections::HashSet::new();
        self.recent.retain_mut(|path| {
            crate::explorer::repoint_path(path, source, destination);
            seen.insert(path.clone())
        });
        let moved: Vec<_> = self
            .folders
            .keys()
            .filter(|path| path.starts_with(source))
            .cloned()
            .collect();
        for mut path in moved {
            if let Some(prefs) = self.folders.remove(&path) {
                crate::explorer::repoint_path(&mut path, source, destination);
                self.folders.insert(path, prefs);
            }
        }
    }
}

/// Filter before taking the first item so missing paths cannot mask the
/// next valid note. Match path components, not string prefixes or basenames.
pub fn in_scope<'a>(
    paths: impl Iterator<Item = &'a Path> + 'a,
    folder: &'a Path,
    indexed: impl Fn(&Path) -> bool + 'a,
) -> impl Iterator<Item = &'a Path> + 'a {
    paths.filter(move |p| p.starts_with(folder) && is_note(p) && indexed(p))
}

pub fn is_note(path: &Path) -> bool {
    matches!(
        crate::file_preview::extension(path).as_str(),
        "md" | "markdown"
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Introduction,
    Continue,
    Recent,
    Favourites,
    Today,
    Pinned,
    Folders,
    Notes,
    Databases,
    Images,
    Other,
    Tasks,
    #[serde(other)]
    Unknown,
}

impl Section {
    const ALL: [Self; 12] = [
        Self::Introduction,
        Self::Continue,
        Self::Pinned,
        Self::Today,
        Self::Recent,
        Self::Favourites,
        Self::Folders,
        Self::Notes,
        Self::Databases,
        Self::Images,
        Self::Other,
        Self::Tasks,
    ];
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub files: Option<bool>,
    pub file_sort: Option<TreeSort>,
    pub layout: Option<Layout>,
    pub order: Vec<Section>,
    pub hidden: Vec<Section>,
}

impl Preferences {
    /// Ignore unknown and repeated entries, appending any newly available sections.
    pub fn sections(&self) -> Vec<Section> {
        let mut result = Vec::with_capacity(Section::ALL.len());
        for &section in self.order.iter().chain(&Section::ALL) {
            if section != Section::Unknown && !result.contains(&section) {
                result.push(section);
            }
        }
        result
    }

    pub fn visible(&self, section: Section) -> bool {
        !self.hidden.contains(&section)
    }

    pub fn toggle(&mut self, section: Section) {
        if self.visible(section) {
            self.hidden.push(section);
        } else {
            self.hidden.retain(|s| *s != section);
        }
    }

    pub fn shift(&mut self, section: Section, offset: isize) {
        let mut order = self.sections();
        if let Some(i) = order.iter().position(|s| *s == section) {
            let target = i.saturating_add_signed(offset).min(order.len() - 1);
            order.swap(i, target);
            self.order = order;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personal_order_recovers_missing_and_unknown_sections() {
        let mut prefs: Preferences = serde_json::from_str(
            r#"{"order":["notes","future","notes","recent"],"hidden":["future"]}"#,
        )
        .unwrap();
        assert_eq!(prefs.sections().len(), Section::ALL.len());
        assert_eq!(&prefs.sections()[..2], &[Section::Notes, Section::Recent]);
        prefs.toggle(Section::Recent);
        prefs.shift(Section::Recent, -1);
        assert!(!prefs.visible(Section::Recent));
        prefs.toggle(Section::Recent);
        assert_eq!(prefs.sections()[0], Section::Recent);
        assert!(prefs.visible(Section::Recent));
    }

    #[test]
    fn shortcuts_skip_missing_notes_and_never_cross_project_boundaries() {
        let paths = [
            "/v/P/gone.md",
            "/v/Peer/main.md",
            "/v/P/map.base",
            "/v/P/Sub/main.md",
        ];
        let found = in_scope(paths.iter().map(Path::new), Path::new("/v/P"), |path| {
            !path.ends_with("gone.md")
        });
        assert_eq!(found.collect::<Vec<_>>(), [Path::new("/v/P/Sub/main.md")]);
    }

    #[test]
    fn recent_notes_follow_nested_moves_and_undo_without_matching_sibling_prefixes() {
        let mut home = Home::default();
        let before = Path::new("/v/P");
        let after = Path::new("/v/Renamed");
        home.folders
            .insert(before.join("Child"), Preferences::default());
        for name in ["P/One.md", "Peer/Two.md", "P/One.md"] {
            home.remember(&Path::new("/v").join(name));
        }
        home.repoint(before, after);
        assert_eq!(
            home.recent,
            [after.join("One.md"), PathBuf::from("/v/Peer/Two.md")]
        );
        assert!(home.folders.contains_key(&after.join("Child")));
        home.repoint(after, before);
        assert!(home.folders.contains_key(&before.join("Child")));
        assert_eq!(home.recent[0], before.join("One.md"));
        home.repoint(&before.join("One.md"), Path::new("/v/Peer/Two.md"));
        assert_eq!(home.recent.len(), 1);
    }

    #[test]
    fn history_is_bounded_and_only_markdown_is_resumable() {
        let mut home = Home::default();
        for i in 0..100 {
            home.remember(&PathBuf::from(format!("{i}.md")));
        }
        assert_eq!(home.recent.len(), 48);
        assert_eq!(home.recent[0], Path::new("99.md"));
        assert!(is_note(Path::new("Note.MARKDOWN")));
        assert!(!is_note(Path::new("Tasks.base")));
        assert!(!is_note(Path::new("Photo.jpg")));
    }
}
