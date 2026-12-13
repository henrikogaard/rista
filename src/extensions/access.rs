//! Local opt-in is bound to a vault, a file, and the entire reviewed manifest.
//! No vault file can supply grants. Never infer consent from an ID or version.
use super::{Capability, Command, Installed, Plugin, Setting};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Choices {
    pub permissions: BTreeSet<Capability>,
    pub values: BTreeMap<String, bool>,
}

impl Choices {
    pub fn enabled(&self) -> bool {
        !self.permissions.is_empty()
    }

    pub fn value(&self, setting: &Setting) -> bool {
        if self.permissions.contains(&Capability::Settings) {
            if let Some(value) = self.values.get(&setting.id) {
                return *value;
            }
        }
        setting.default
    }

    pub fn allows(&self, plugin: &Plugin, command: &Command) -> bool {
        self.permissions.contains(&command.action.capability())
            && command.when.as_ref().is_none_or(|key| {
                plugin
                    .settings
                    .iter()
                    .any(|s| &s.id == key && self.value(s))
            })
    }
}

#[derive(Serialize, Deserialize)]
struct Grant {
    root: PathBuf,
    installed: Installed,
    choices: Choices,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Access(Vec<Grant>);

const MAX_BYTES: u64 = 32 * 1024 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(0);

fn state_path() -> PathBuf {
    crate::settings::config_dir().join("plugin-access.json")
}

impl Access {
    pub fn load() -> io::Result<Self> {
        Self::read(&state_path())
    }

    fn read(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
            Ok(m) if !m.is_file() => return Err(io::ErrorKind::InvalidData.into()),
            Ok(_) => {}
        }
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(serde_json::from_slice(&bytes)?)
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(parent)?;
        let temp = parent.join(format!(
            ".plugin-access-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = fs::File::create_new(&temp)?;
        let result = (|| {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }

    fn previous(&self, root: &Path, item: &Installed) -> Option<&Grant> {
        self.0
            .iter()
            .find(|g| g.root == root && g.installed.path == item.path)
    }

    pub fn changed(&self, root: &Path, item: &Installed) -> bool {
        self.previous(root, item)
            .is_some_and(|g| &g.installed != item)
    }

    pub fn choices(&self, root: &Path, item: &Installed) -> Choices {
        let Some(previous) = self.previous(root, item) else {
            return Choices::default();
        };
        if previous.installed == *item {
            return previous.choices.clone();
        }
        // Keep known options across upgrades, but require fresh permissions.
        let mut choices = Choices::default();
        if previous.installed.plugin.id == item.plugin.id {
            for setting in &item.plugin.settings {
                if let Some(value) = previous.choices.values.get(&setting.id) {
                    choices.values.insert(setting.id.clone(), *value);
                }
            }
        }
        choices
    }

    pub(super) fn set(&mut self, root: &Path, item: &Installed, choices: Choices) {
        self.0
            .retain(|g| g.root != root || g.installed.path != item.path);
        self.0.push(Grant {
            root: root.to_owned(),
            installed: item.clone(),
            choices,
        });
    }

    pub fn save(
        root: &Path,
        item: &Installed,
        before: &Choices,
        mut choices: Choices,
    ) -> io::Result<()> {
        let mut state = Self::load()?;
        if &state.choices(root, item) != before {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if !choices.permissions.contains(&Capability::Settings) {
            choices.values.clone_from(&before.values);
        }
        state.set(root, item, choices);
        state.write(&state_path())
    }
}

/// Clear all vault approvals for a source before removal or replacement.
pub fn forget(path: &Path) -> io::Result<()> {
    let mut state = Access::load()?;
    let count = state.0.len();
    state.0.retain(|g| g.installed.path != path);
    if state.0.len() != count {
        state.write(&state_path())?;
    }
    Ok(())
}

impl Installed {
    /// The caller has just checked the registry again. Keep a recoverable copy
    /// outside direct JSON discovery, without overwriting an existing backup.
    pub fn remove(&self) -> io::Result<()> {
        super::forget(&self.path)?;
        archive(&self.path)
    }
}

fn archive(path: &Path) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let folder = parent.join(format!(
        "removed-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&folder)?;
    fs::rename(path, folder.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::{v2, Registry};

    #[test]
    fn reload_preserves_choices_and_removal_keeps_the_original_bytes_and_notes() {
        let root = std::env::temp_dir().join(format!(
            "rista-native-plugin-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let vault = root.join("vault");
        let plugins = vault.join(".rista/plugins");
        fs::create_dir_all(&plugins).unwrap();
        let path = plugins.join("kit.json");
        let state_path = root.join("profile/access.json");
        let note = vault.join("note.md");
        let source = "---\ntitle: Havna\n---\n# Øy\n";
        fs::write(&note, source).unwrap();
        let bytes = include_bytes!("../../docs/fixtures/writing-kit.json");
        fs::write(&path, bytes).unwrap();
        let load = || Registry::load_with_mode(&root.join("user"), Some(&vault), false);
        let item = load().native.pop().unwrap();
        assert_eq!(v2::parse(bytes).unwrap(), item.plugin);
        let mut state = Access::read(&state_path).unwrap();
        let mut choices = state.choices(&vault, &item);
        assert!(!choices.enabled());
        choices
            .permissions
            .extend(item.plugin.permissions.iter().copied());
        choices.values.insert("show-task".into(), false);
        state.set(&vault, &item, choices.clone());
        state.write(&state_path).unwrap();
        let saved = Access::read(&state_path).unwrap();
        assert_eq!(saved.choices(&vault, &load().native[0]), choices);
        let mut updated = item.plugin.clone();
        updated.version = "1.0.1".into();
        fs::write(&path, serde_json::to_vec(&updated).unwrap()).unwrap();
        let review = saved.choices(&vault, &load().native[0]);
        assert!(review.permissions.is_empty());
        assert_eq!(review.values, choices.values);
        fs::write(&path, bytes).unwrap();
        archive(&path).unwrap();
        assert!(load().native.is_empty());
        let backup = fs::read_dir(&plugins)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path()
            .join("kit.json");
        assert_eq!(fs::read(backup).unwrap(), bytes);
        assert_eq!(fs::read_to_string(&note).unwrap(), source);
        fs::write(&state_path, "{").unwrap();
        assert!(Access::read(&state_path).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
