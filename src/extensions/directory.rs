//! Explicit, offline discovery. A review owns the exact bytes it can publish.
//! Catalog values are never paths or links, and no discovery step grants access.
use super::v2::{self, Capability, Installed, Plugin};
use super::{validate_id, Localized, Registry, MAX_MANIFESTS_PER_DIRECTORY, MAX_MANIFEST_BYTES};
use crate::settings::Language;
use serde::Deserialize;
use serde_json::Value;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_CATALOG_BYTES: u64 = 2 * 1024 * 1024;
const STORAGE: &str = ".rista/plugins";
const PREVIOUS: &str = ".rista/plugins/previous";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    SafeMode,
    Catalog,
    Unavailable,
    Invalid,
    Incompatible,
    Conflict,
    Installed,
    Older,
    Changed,
    Storage,
    Full,
    Access,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub author: String,
    pub purpose: Localized,
    pub platforms: Vec<String>,
    pub source: String,
    pub release: Localized,
    available: bool,
    plugin: Value,
}

/// Even unavailable packages can carry a searchable declaration. Only the
/// full v2 parser can turn a declaration into a reviewable package.
#[derive(Deserialize)]
pub struct Header {
    pub id: String,
    pub name: Localized,
    pub version: String,
    pub permissions: Vec<Capability>,
    pub api_version: u32,
}

pub struct Entry {
    pub listing: Option<Listing>,
    pub header: Header,
    pub review: Result<Review, Problem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Install,
    Update,
    Restore,
}

#[derive(Debug)]
pub struct Review {
    pub action: Action,
    pub plugin: Plugin,
    pub before: Option<Installed>,
    pub target: PathBuf,
    bytes: Vec<u8>,
}

pub type Entries = Vec<Result<Entry, Problem>>;

fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = parts.next()?;
        *n = part.parse().ok()?;
        if n.to_string() != part {
            return None;
        }
    }
    parts.next().is_none().then_some(result)
}

fn label(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= 512 && !text.chars().any(char::is_control)
}

fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

pub fn load(root: &Path, user: &Path, catalog: Option<&Path>) -> Result<Entries, Problem> {
    if v2::safe_mode() {
        return Err(Problem::SafeMode);
    }
    let registry = Registry::load(user, Some(root));
    let Some(path) = catalog else {
        return previous(root, &registry);
    };
    let bytes = read(path, MAX_CATALOG_BYTES).map_err(|_| Problem::Catalog)?;
    let rows: Vec<Value> = serde_json::from_slice(&bytes).map_err(|_| Problem::Catalog)?;
    if rows.len() > MAX_MANIFESTS_PER_DIRECTORY {
        return Err(Problem::Catalog);
    }
    Ok(rows
        .into_iter()
        .map(|row| Entry::parse(root, &registry, row))
        .collect())
}

impl Entry {
    fn parse(root: &Path, registry: &Registry, row: Value) -> Result<Self, Problem> {
        let mut listing: Listing = serde_json::from_value(row).map_err(|_| Problem::Invalid)?;
        let value = listing.plugin.take();
        let bytes = serde_json::to_vec(&value).map_err(|_| Problem::Invalid)?;
        let header: Header = serde_json::from_value(value).map_err(|_| Problem::Invalid)?;
        if ![
            &listing.author,
            &listing.source,
            &listing.purpose.en,
            &listing.purpose.nb,
            &listing.release.en,
            &listing.release.nb,
            &header.name.en,
            &header.name.nb,
        ]
        .iter()
        .all(|s| label(s))
            || validate_id("plugin id", &header.id).is_err()
            || version(&header.version).is_none()
            || listing.platforms.is_empty()
            || listing.platforms.len() > 3
            || listing
                .platforms
                .iter()
                .any(|p| !matches!(p.as_str(), "macos" | "linux" | "windows"))
            || header.permissions.len() > 4
        {
            return Err(Problem::Invalid);
        }
        let review = if header.api_version != v2::API_VERSION
            || !listing.platforms.iter().any(|p| p == std::env::consts::OS)
        {
            Err(Problem::Incompatible)
        } else if !listing.available {
            Err(Problem::Unavailable)
        } else {
            Review::new(root, registry, bytes, false)
        };
        Ok(Self {
            listing: Some(listing),
            header,
            review,
        })
    }

    /// The UI normalizes the query once, then filters the in-memory snapshot.
    pub fn matches(&self, query: &str) -> bool {
        let h = &self.header;
        let contains = |text: &str| text.to_lowercase().contains(query);
        let localized = |s: &Localized| contains(&s.en) || contains(&s.nb);
        query.is_empty()
            || contains(&h.id)
            || localized(&h.name)
            || contains(&h.version)
            || contains(&format!("API {}", h.api_version))
            || h.permissions.iter().any(|p| {
                contains(p.description(Language::English))
                    || contains(p.description(Language::Norwegian))
            })
            || self.listing.as_ref().is_some_and(|l| {
                contains(&l.author)
                    || contains(&l.source)
                    || localized(&l.purpose)
                    || localized(&l.release)
                    || l.platforms.iter().any(|p| contains(p))
            })
    }
}

fn backup(root: &Path, plugin: &Plugin) -> PathBuf {
    root.join(PREVIOUS)
        .join(format!("{}-{}.json", plugin.id, plugin.version))
}

fn previous(root: &Path, registry: &Registry) -> Result<Entries, Problem> {
    for dir in [
        root.to_owned(),
        root.join(".rista"),
        root.join(STORAGE),
        root.join(PREVIOUS),
    ] {
        match fs::symlink_metadata(dir) {
            Ok(m) if m.is_dir() => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            _ => return Err(Problem::Storage),
        }
    }
    let mut entries = Vec::new();
    for path in json_paths(&root.join(PREVIOUS))? {
        let entry = (|| {
            let bytes = read(&path, MAX_MANIFEST_BYTES).map_err(|_| Problem::Invalid)?;
            let header = serde_json::from_slice(&bytes).map_err(|_| Problem::Invalid)?;
            let review = Review::new(root, registry, bytes, true)?;
            if path != backup(root, &review.plugin) {
                return Err(Problem::Invalid);
            }
            Ok(Entry {
                listing: None,
                header,
                review: Ok(review),
            })
        })();
        // Removal leaves recovery files inert. Hide the currently active copy.
        if !matches!(entry, Err(Problem::Installed | Problem::Conflict)) {
            entries.push(entry);
        }
    }
    Ok(entries)
}

fn json_paths(dir: &Path) -> Result<Vec<PathBuf>, Problem> {
    let mut paths = Vec::new();
    for item in fs::read_dir(dir).map_err(|_| Problem::Storage)? {
        let path = item.map_err(|_| Problem::Storage)?.path();
        if path.extension().is_some_and(|ext| ext == "json") {
            if paths.len() >= MAX_MANIFESTS_PER_DIRECTORY {
                return Err(Problem::Full);
            }
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

impl Review {
    fn new(
        root: &Path,
        registry: &Registry,
        bytes: Vec<u8>,
        restore: bool,
    ) -> Result<Self, Problem> {
        let plugin = v2::parse(&bytes).map_err(|_| Problem::Invalid)?;
        if registry.plugins.iter().any(|p| p.id == plugin.id) {
            return Err(Problem::Conflict);
        }
        let dir = root.join(STORAGE);
        let before = registry
            .native
            .iter()
            .find(|p| p.plugin.id == plugin.id)
            .cloned();
        let (target, action) = if let Some(old) = &before {
            if old.path.parent() != Some(&dir) {
                return Err(Problem::Conflict);
            }
            if old.plugin == plugin {
                return Err(Problem::Installed);
            }
            let from = version(&old.plugin.version).ok_or(Problem::Conflict)?;
            let to = version(&plugin.version).ok_or(Problem::Invalid)?;
            if from == to {
                return Err(Problem::Conflict);
            }
            if !restore && from > to {
                return Err(Problem::Older);
            }
            (
                old.path.clone(),
                if restore {
                    Action::Restore
                } else {
                    Action::Update
                },
            )
        } else if restore {
            return Err(Problem::Conflict);
        } else {
            (dir.join(format!("{}.json", plugin.id)), Action::Install)
        };
        Ok(Self {
            action,
            plugin,
            before,
            target,
            bytes,
        })
    }

    pub fn added(&self) -> Vec<Capability> {
        self.plugin
            .permissions
            .iter()
            .copied()
            .filter(|p| {
                self.before
                    .as_ref()
                    .is_none_or(|old| !old.plugin.permissions.contains(p))
            })
            .collect()
    }

    pub fn removed(&self) -> Vec<Capability> {
        self.before
            .iter()
            .flat_map(|old| old.plugin.permissions.iter().copied())
            .filter(|p| !self.plugin.permissions.contains(p))
            .collect()
    }

    pub fn apply(&self, root: &Path) -> Result<(), Problem> {
        self.apply_with(root, &super::user_dir(), |path| {
            if self.before.is_none() {
                return v2::forget(path);
            }
            // Resolve matching options through the same migration rules as
            // Manage plugins. Even an exact restore needs a new permission grant.
            let next = Installed {
                plugin: self.plugin.clone(),
                path: path.to_owned(),
            };
            let choices = v2::Access::load()?.choices(root, &next);
            if choices.values.is_empty() {
                return v2::forget(path);
            }
            v2::Access::save(root, &next, &choices, v2::Choices::default())
        })
    }

    fn apply_with(
        &self,
        root: &Path,
        user: &Path,
        revoke: impl FnOnce(&Path) -> io::Result<()>,
    ) -> Result<(), Problem> {
        if v2::safe_mode() {
            return Err(Problem::SafeMode);
        }
        if root.canonicalize().ok().as_deref() != Some(root) {
            return Err(Problem::Changed);
        }
        let registry = Registry::load(user, Some(root));
        let fresh = Self::new(
            root,
            &registry,
            self.bytes.clone(),
            self.action == Action::Restore,
        )
        .map_err(|_| Problem::Changed)?;
        if self.target != fresh.target || self.before != fresh.before {
            return Err(Problem::Changed);
        }
        crate::cli::create_parent_directories(root, &self.target).map_err(|_| Problem::Storage)?;
        let Some(before) = &self.before else {
            if json_paths(&root.join(STORAGE))?.len() >= MAX_MANIFESTS_PER_DIRECTORY {
                return Err(Problem::Full);
            }
            if !matches!(fs::symlink_metadata(&self.target), Err(e) if e.kind() == io::ErrorKind::NotFound)
            {
                return Err(Problem::Conflict);
            }
            revoke(&self.target).map_err(|_| Problem::Access)?;
            return crate::cli::write_new_file(&self.target, &self.bytes)
                .map_err(|_| Problem::Storage);
        };

        let original = read(&self.target, MAX_MANIFEST_BYTES).map_err(|_| Problem::Changed)?;
        if v2::parse(&original).ok().as_ref() != Some(&before.plugin) {
            return Err(Problem::Changed);
        }
        // Immutable versioned copies never participate in registry discovery.
        let saved = backup(root, &before.plugin);
        crate::cli::create_parent_directories(root, &saved).map_err(|_| Problem::Storage)?;
        match read(&saved, MAX_MANIFEST_BYTES) {
            Ok(bytes) if bytes == original => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if json_paths(&root.join(PREVIOUS))?.len() >= MAX_MANIFESTS_PER_DIRECTORY {
                    return Err(Problem::Full);
                }
                crate::cli::write_new_file(&saved, &original).map_err(|_| Problem::Storage)?;
            }
            _ => return Err(Problem::Conflict),
        }

        // Stage before revoking. A failed grant write must leave the old file intact.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let temp = self.target.with_file_name(format!(
            ".update-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = fs::File::create_new(&temp).map_err(|_| Problem::Storage)?;
        let result = (|| {
            file.write_all(&self.bytes)
                .and_then(|_| file.sync_all())
                .map_err(|_| Problem::Storage)?;
            drop(file);
            if read(&self.target, MAX_MANIFEST_BYTES).ok().as_ref() != Some(&original) {
                return Err(Problem::Changed);
            }
            revoke(&self.target).map_err(|_| Problem::Access)?;
            if read(&self.target, MAX_MANIFEST_BYTES).ok().as_ref() != Some(&original) {
                return Err(Problem::Changed);
            }
            fs::rename(&temp, &self.target).map_err(|_| Problem::Storage)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}

#[cfg(test)]
#[path = "directory_tests.rs"]
mod tests;
