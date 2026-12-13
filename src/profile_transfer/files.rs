//! Only new, data-only assets can be installed. Roll back the batch if a
//! later write or the checked window-manager publication fails.
use super::*;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};

const RESTORE_FILE: &str = "personal-transfer-undo.json";

fn read(path: &Path, limit: usize) -> Result<Option<Vec<u8>>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        meta.is_file() && meta.len() <= limit as u64,
        "not a regular, bounded file"
    );
    let mut bytes = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "size");
    Ok(Some(bytes))
}

pub(super) fn import(path: &Path) -> Result<Value> {
    decode(&read(path, MAX_BYTES)?.ok_or_else(|| anyhow::anyhow!("missing profile"))?)
}

pub(super) fn restore(dir: &Path) -> Result<Receipt> {
    let bytes = read(&dir.join(RESTORE_FILE), MAX_BYTES * 3)?
        .ok_or_else(|| anyhow::anyhow!("no transfer"))?;
    let receipt: Receipt = serde_json::from_slice(&bytes)?;
    decode(&serde_json::to_vec(&receipt.after)?)?;
    Ok(receipt)
}

pub(super) fn export(path: &Path, profile: &Value) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(profile)?;
    decode(&bytes)?;
    create(path, &bytes)
}

fn create(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = File::options().write(true).create_new(true).open(path)?;
    if let Err(e) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(e.into());
    }
    Ok(())
}

struct Change {
    path: PathBuf,
    old: Option<Vec<u8>>,
    new: Option<Vec<u8>>,
}

impl Change {
    fn write(&self, reverse: bool) -> Result<()> {
        let (from, to) = if reverse {
            (&self.new, &self.old)
        } else {
            (&self.old, &self.new)
        };
        ensure!(&read(&self.path, MAX_BYTES * 3)? == from, "changed file");
        match (from, to) {
            (None, Some(bytes)) => create(&self.path, bytes)?,
            (Some(_), Some(bytes)) => {
                let temp = self
                    .path
                    .with_extension(format!("{}.tmp", std::process::id()));
                create(&temp, bytes)?;
                if let Err(e) = fs::rename(&temp, &self.path) {
                    let _ = fs::remove_file(temp);
                    return Err(e.into());
                }
            }
            (Some(_), None) => fs::remove_file(&self.path)?,
            _ => {}
        }
        Ok(())
    }
}

fn directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    ensure!(fs::symlink_metadata(path)?.is_dir(), "linked directory");
    Ok(())
}

pub(super) fn commit(
    dir: &Path,
    receipt: &Receipt,
    undo: bool,
    keys: &Bindings,
    publish: impl FnOnce() -> Result<()>,
) -> Result<()> {
    directory(dir)?;
    let mut batch = Vec::new();
    let mut added_snippets = 0;
    let themes = dir.join("themes");
    let snippets = dir.join("snippets");
    let existing = if !undo && receipt.after.get("themes").is_some() {
        directory(&themes)?;
        Some(theme::load_catalog(&themes))
    } else {
        None
    };
    for (group, name, value) in entries(&receipt.after) {
        if !matches!(group, "themes" | "snippets") {
            continue;
        }
        let checked = portable::checked(group, name, value, OS, Language::English)
            .map_err(anyhow::Error::msg)?;
        ensure!(&checked == value, "non-canonical asset");
        let (path, bytes) = if group == "themes" {
            ensure!(
                existing
                    .as_ref()
                    .is_none_or(|c| !c.sources.contains_key(name)),
                "palette exists"
            );
            let id = crc32fast::hash(name.as_bytes());
            (
                themes.join(format!("personal-{id:08x}.json")),
                serde_json::to_vec(&json!({"themes":[value]}))?,
            )
        } else {
            added_snippets += 1;
            (
                snippets.join(format!("{name}.json")),
                serde_json::to_vec(value)?,
            )
        };
        directory(path.parent().unwrap())?;
        let (old, new) = if undo {
            (Some(bytes), None)
        } else {
            (None, Some(bytes))
        };
        batch.push(Change { path, old, new });
    }
    if added_snippets > 0 && !undo {
        let count = fs::read_dir(&snippets)?
            .collect::<std::io::Result<Vec<_>>>()?
            .iter()
            .filter(|e| e.path().extension().is_some_and(|s| s == "json"))
            .count();
        ensure!(
            count + added_snippets <= style_snippets::MAX_ENTRIES,
            "snippet limit"
        );
    }
    if receipt.after.get("shortcuts").is_some() {
        let path = dir.join("keymap.json");
        let old = read(&path, MAX_BYTES)?;
        let new = serde_json::to_vec_pretty(&json!({"version":1,"bindings":keys}))?;
        batch.push(Change {
            path,
            old,
            new: Some(new),
        });
    }
    let path = dir.join(RESTORE_FILE);
    let old = read(&path, MAX_BYTES * 3)?;
    let new = if undo {
        ensure!(restore(dir)? == *receipt, "different transfer");
        None
    } else {
        decode(&serde_json::to_vec(&receipt.after)?)?;
        let bytes = serde_json::to_vec(receipt)?;
        ensure!(bytes.len() <= MAX_BYTES * 3, "size");
        Some(bytes)
    };
    batch.push(Change { path, old, new });
    let mut done = 0;
    let result = (|| {
        for change in &batch {
            change.write(false)?;
            done += 1;
        }
        publish()
    })();
    if result.is_err() {
        for change in batch[..done].iter().rev() {
            let _ = change.write(true);
        }
    }
    result
}
