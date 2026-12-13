//! Only hashes in the app's private receipt authorize updates. An output directory
//! (including one supplied by someone else) cannot declare ownership of files.
use super::{digest, Error, Site, MAX_BYTES, MAX_PAGES};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempPath};

type Receipt = BTreeMap<String, String>;

#[derive(PartialEq, Eq)]
pub(crate) struct Destination {
    pub folder: PathBuf,
    pub removed: Vec<String>,
    receipt: PathBuf,
    existing: Receipt,
    next: Receipt,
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
fn read(path: &Path, max: usize) -> io::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Ok(meta) if meta.is_file() && meta.len() <= max as u64 => {
            let mut bytes = Vec::new();
            fs::File::open(path)?
                .take(max as u64 + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() > max {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(Some(bytes))
        }
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

fn check(path: &Path, expected: Option<&String>, name: &str) -> Result<(), Error> {
    let actual = read(path, MAX_BYTES).map_err(|_| Error::Conflict(name.to_owned()))?;
    if actual.map(|bytes| digest(&bytes)).as_ref() != expected {
        return Err(Error::Conflict(name.to_owned()));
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
        if !folder.is_absolute() || folder.is_symlink() || !folder.is_dir() || !config.is_absolute()
        {
            return Err(Error::Folder);
        }
        let folder = folder.canonicalize().map_err(|_| Error::Folder)?;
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
        let previous: Receipt = match read(&receipt, 64 * 1024).map_err(|_| Error::Folder)? {
            None => Receipt::new(),
            Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| Error::Folder)?,
        };
        if previous.len() > MAX_PAGES || previous.keys().any(|s| !valid_name(s)) {
            return Err(Error::Folder);
        }
        let mut existing = Receipt::new();
        let mut removed = Vec::new();
        for (name, hash) in &previous {
            let path = folder.join(name);
            if matches!(fs::symlink_metadata(&path), Err(e) if e.kind() == io::ErrorKind::NotFound)
            {
                continue;
            }
            check(&path, Some(hash), name)?;
            existing.insert(name.clone(), hash.clone());
            if !site.pages.contains_key(name) {
                removed.push(name.clone());
            }
        }
        let mut next = Receipt::new();
        for (name, entry) in &site.pages {
            if !valid_name(name) {
                return Err(Error::Folder);
            }
            if !existing.contains_key(name) {
                check(&folder.join(name), None, name)?;
            }
            next.insert(name.clone(), digest(entry.page.html.as_bytes()));
        }
        Ok(Self {
            folder,
            removed,
            receipt,
            existing,
            next,
        })
    }

    pub fn write(&self, site: &Site) -> Result<(), Error> {
        let config = self.receipt.parent().ok_or(Error::Folder)?;
        fs::create_dir_all(config).map_err(|_| Error::Write)?;
        if Self::inspect(site, &self.folder, config)? != *self {
            return Err(Error::Folder);
        }
        let receipt = stage(
            config,
            &serde_json::to_vec(&self.next).map_err(|_| Error::Write)?,
        )?;
        let mut staged = Vec::new();
        for (name, entry) in &site.pages {
            if self.existing.get(name) != self.next.get(name) {
                staged.push((name, stage(&self.folder, entry.page.html.as_bytes())?));
            }
        }

        // Stage all writes first. Hold old versions until every page and the new
        // receipt are installed. Recheck each moved file before retiring it.
        let mut backups = Vec::new();
        let mut installed = Vec::new();
        let result = (|| {
            if Self::inspect(site, &self.folder, config)? != *self {
                return Err(Error::Folder);
            }
            for (name, hash) in &self.existing {
                if self.next.get(name) == Some(hash) {
                    continue;
                }
                let path = self.folder.join(name);
                let backup = stage(&self.folder, &[])?;
                fs::rename(&path, &backup).map_err(|_| Error::Write)?;
                let valid = check(&backup, Some(hash), name);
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
                if check(&path, self.next.get(name), name).is_ok() {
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
