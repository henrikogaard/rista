//! A private receipt verifies file identities and hashes before an update. An output directory
//! (including one supplied by someone else) cannot declare ownership of files.
use super::{digest, Error, Site, MAX_BYTES, MAX_PAGES};
use crate::publish::destination::identity;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempPath};

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Stamp {
    hash: String,
    id: (u64, u64),
}

type Receipt = BTreeMap<String, Stamp>;

#[derive(PartialEq, Eq)]
pub(crate) struct Destination {
    pub folder: PathBuf,
    pub removed: Vec<String>,
    receipt: PathBuf,
    existing: Receipt,
    next: BTreeMap<String, String>,
    directory_id: (u64, u64),
}

fn valid_name(name: &str) -> bool {
    name == "index.html"
        || name
            .strip_prefix("page-")
            .and_then(|s| s.strip_suffix(".html"))
            .is_some_and(|s| {
                !s.is_empty()
                    && s.len() <= 64
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
}

// Distinguish absent files from dangling links and inaccessible paths. Never follow
// a link to decide whether an existing file belongs to this export.
fn regular(path: &Path, max: usize) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Ok(meta) if meta.is_file() && meta.len() <= max as u64 => Ok(Some(meta)),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

fn check(path: &Path, expected: &Stamp, name: &str) -> Result<(), Error> {
    let conflict = || Error::Conflict(name.to_owned());
    let meta = regular(path, MAX_BYTES)
        .ok()
        .flatten()
        .ok_or_else(conflict)?;
    if identity(&meta) != expected.id {
        return Err(conflict());
    }
    let mut file = fs::File::open(path)
        .map_err(|_| conflict())?
        .take(MAX_BYTES as u64 + 1);
    let mut hash = Sha256::new();
    let size = io::copy(&mut file, &mut hash).map_err(|_| conflict())?;
    if size != meta.len() || format!("{:x}", hash.finalize()) != expected.hash {
        return Err(conflict());
    }
    Ok(())
}

fn stage(folder: &Path, bytes: &[u8]) -> Result<TempPath, Error> {
    let mut file = NamedTempFile::new_in(folder).map_err(|_| Error::Write)?;
    file.write_all(bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| Error::Write)?;
    Ok(file.into_temp_path())
}

impl Destination {
    pub fn inspect(site: &Site, folder: &Path, config: &Path) -> Result<Self, Error> {
        // Do not let a trailing separator turn a symlink into its target directory.
        let folder = folder.components().as_path();
        if !folder.is_absolute() || folder.is_symlink() || !folder.is_dir() || !config.is_absolute()
        {
            return Err(Error::Folder);
        }
        let folder = folder.canonicalize().map_err(|_| Error::Folder)?;
        let directory_id = identity(&folder.metadata().map_err(|_| Error::Folder)?);
        if folder.components().any(|part| part.as_os_str() == ".rista") {
            return Err(Error::Folder);
        }
        let config = config.canonicalize().unwrap_or_else(|_| config.to_owned());
        if [&site.root, &config]
            .iter()
            .any(|dir| folder.starts_with(dir) || dir.starts_with(&folder))
        {
            return Err(Error::Folder);
        }
        let key = digest(
            &[
                site.root.as_os_str().as_encoded_bytes(),
                b"\0",
                folder.as_os_str().as_encoded_bytes(),
            ]
            .concat(),
        );
        let receipt = config.join(format!("site-{key}.json"));
        let previous: Receipt = match regular(&receipt, 64 * 1024).map_err(|_| Error::Folder)? {
            None => Receipt::new(),
            Some(_) => {
                let file = fs::File::open(&receipt).map_err(|_| Error::Folder)?;
                serde_json::from_reader(file.take(64 * 1024)).map_err(|_| Error::Folder)?
            }
        };
        if previous.len() > MAX_PAGES || previous.keys().any(|s| !valid_name(s)) {
            return Err(Error::Folder);
        }
        let mut existing = Receipt::new();
        let mut removed = Vec::new();
        for (name, stamp) in previous {
            let path = folder.join(&name);
            if matches!(fs::symlink_metadata(&path), Err(e) if e.kind() == io::ErrorKind::NotFound)
            {
                continue;
            }
            check(&path, &stamp, &name)?;
            if !site.pages.contains_key(&name) {
                removed.push(name.clone());
            }
            existing.insert(name, stamp);
        }
        let mut next = BTreeMap::new();
        for (name, entry) in &site.pages {
            if !valid_name(name) {
                return Err(Error::Folder);
            }
            if !existing.contains_key(name)
                && !matches!(regular(&folder.join(name), MAX_BYTES), Ok(None))
            {
                return Err(Error::Conflict(name.clone()));
            }
            next.insert(name.clone(), digest(entry.page.html.as_bytes()));
        }
        Ok(Self {
            folder,
            removed,
            directory_id,
            receipt,
            existing,
            next,
        })
    }

    pub fn write(&self, site: &Site) -> Result<(), Error> {
        let config = self.receipt.parent().ok_or(Error::Folder)?;
        fs::create_dir_all(config).map_err(|_| Error::Write)?;
        if config.canonicalize().as_deref().ok() != Some(config) {
            return Err(Error::Folder);
        }
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(config.join("site-exports.lock"))
            .map_err(|_| Error::Write)?;
        lock.try_lock().map_err(|_| Error::Write)?;
        if Self::inspect(site, &self.folder, config)? != *self {
            return Err(Error::Folder);
        }
        let mut staged = Vec::new();
        let mut updated = Receipt::new();
        for (name, entry) in &site.pages {
            let hash = self.next[name].clone();
            let id = if let Some(old) = self.existing.get(name).filter(|v| v.hash == hash) {
                old.id
            } else {
                let file = stage(&self.folder, entry.page.html.as_bytes())?;
                let id = identity(&file.metadata().map_err(|_| Error::Write)?);
                staged.push((name, file));
                id
            };
            updated.insert(name.clone(), Stamp { hash, id });
        }
        let receipt = stage(
            config,
            &serde_json::to_vec(&updated).map_err(|_| Error::Write)?,
        )?;

        // Stage all writes first. Hold old versions until every page and the new
        // receipt are installed. Recheck each moved file before retiring it.
        let mut backups = Vec::new();
        let mut installed = Vec::new();
        let result = (|| {
            if Self::inspect(site, &self.folder, config)? != *self {
                return Err(Error::Folder);
            }
            for (name, old) in &self.existing {
                if updated.get(name) == Some(old) {
                    continue;
                }
                let path = self.folder.join(name);
                let backup = stage(&self.folder, &[])?;
                fs::rename(&path, &backup).map_err(|_| Error::Write)?;
                let valid = check(&backup, old, name);
                backups.push((path, backup));
                valid?;
            }
            for (name, file) in staged {
                file.persist_noclobber(self.folder.join(name))
                    .map_err(|_| Error::Conflict(name.clone()))?;
                installed.push(name);
            }
            receipt.persist(&self.receipt).map_err(|_| Error::Write)?;
            Ok(())
        })();
        if result.is_err() {
            for name in installed {
                let path = self.folder.join(name);
                if check(&path, &updated[name], name).is_ok() {
                    let _ = fs::remove_file(path);
                }
            }
            for (path, backup) in backups {
                if let Err(err) = backup.persist_noclobber(path) {
                    // A concurrent writer won the original path. Keep both copies.
                    let _ = err.path.keep();
                }
            }
        }
        result
    }
}
