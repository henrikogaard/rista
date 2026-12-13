//! The public folder gets exactly one file. Ownership and version stamps stay on this device.
use super::Page;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const MAX_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Error {
    Folder,
    Conflict,
    Receipt,
    Preview,
    Write,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    New,
    Current,
    Changed,
}

pub(crate) struct Snapshot {
    pub page: Page,
    preview: NamedTempFile,
    source: [u8; 32],
    html: [u8; 32],
}

impl Snapshot {
    pub fn new(page: Page, text: &str) -> Result<Self, Error> {
        if page.html.len() as u64 > MAX_BYTES {
            return Err(Error::Preview);
        }
        let mut preview = NamedTempFile::with_suffix(".html").map_err(|_| Error::Preview)?;
        preview
            .write_all(page.html.as_bytes())
            .map_err(|_| Error::Preview)?;
        Ok(Self {
            source: Sha256::digest(text.as_bytes()).into(),
            html: Sha256::digest(page.html.as_bytes()).into(),
            preview,
            page,
        })
    }

    pub fn preview_url(&self) -> Result<url::Url, Error> {
        url::Url::from_file_path(self.preview.path()).map_err(|_| Error::Preview)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Version {
    number: u64,
    source: [u8; 32],
    html: [u8; 32],
    identity: (u64, u64),
}

pub(crate) fn identity(metadata: &Metadata) -> (u64, u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (metadata.dev(), metadata.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        (0, 0)
    }
}

#[derive(Clone)]
pub(crate) struct Destination {
    folder: PathBuf,
    directory_id: (u64, u64),
    receipt: PathBuf,
    version: Option<Version>,
}

fn regular(path: &Path) -> Result<Option<Metadata>, Error> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(Some(meta)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        _ => Err(Error::Conflict),
    }
}

impl Destination {
    pub fn inspect(
        source: &Path,
        vault: Option<&Path>,
        folder: &Path,
        config: &Path,
    ) -> Result<Self, Error> {
        if !folder.is_absolute() || folder.is_symlink() || !config.is_absolute() {
            return Err(Error::Folder);
        }
        let folder = folder.canonicalize().map_err(|_| Error::Folder)?;
        let metadata = folder.metadata().map_err(|_| Error::Folder)?;
        let vault = vault
            .map(Path::canonicalize)
            .transpose()
            .map_err(|_| Error::Folder)?;
        let settings = config.canonicalize().unwrap_or_else(|_| config.to_owned());
        if !metadata.is_dir()
            || vault.is_some_and(|v| folder.starts_with(v))
            || folder.starts_with(&settings)
            || settings.starts_with(&folder)
            || folder.components().any(|part| part.as_os_str() == ".rista")
        {
            return Err(Error::Folder);
        }
        let mut key = Sha256::new();
        key.update(source.as_os_str().as_encoded_bytes());
        key.update([0]);
        key.update(folder.as_os_str().as_encoded_bytes());
        let mut dest = Self {
            receipt: settings
                .join("publications")
                .join(format!("{:x}.json", key.finalize())),
            directory_id: identity(&metadata),
            folder,
            version: None,
        };
        dest.version = dest.read_version()?;
        Ok(dest)
    }

    fn path(&self) -> PathBuf {
        self.folder.join("index.html")
    }

    pub fn url(&self) -> Result<url::Url, Error> {
        url::Url::from_file_path(self.path()).map_err(|_| Error::Folder)
    }

    pub fn published(&self) -> bool {
        self.version.is_some()
    }

    pub fn number(&self) -> u64 {
        self.version.map_or(0, |v| v.number)
    }

    pub fn status(&self, snapshot: &Snapshot) -> Status {
        match self.version {
            None => Status::New,
            Some(v) if v.source == snapshot.source && v.html == snapshot.html => Status::Current,
            Some(_) => Status::Changed,
        }
    }

    fn read_version(&self) -> Result<Option<Version>, Error> {
        if self.folder.canonicalize().map_err(|_| Error::Folder)? != self.folder
            || identity(&self.folder.metadata().map_err(|_| Error::Folder)?) != self.directory_id
        {
            return Err(Error::Folder);
        }
        let path = self.path();
        let Some(metadata) = regular(&path)? else {
            return Ok(None);
        };
        if metadata.len() > MAX_BYTES || regular(&self.receipt)?.is_none() {
            return Err(Error::Conflict);
        }
        // The receipt covers either side of one atomic rename, even if interrupted.
        let receipt = File::open(&self.receipt).map_err(|_| Error::Receipt)?;
        let (before, after): (Option<Version>, Version) =
            serde_json::from_reader(receipt.take(4096)).map_err(|_| Error::Receipt)?;
        let file = File::open(path).map_err(|_| Error::Conflict)?;
        let mut digest = Sha256::new();
        let size =
            io::copy(&mut file.take(MAX_BYTES + 1), &mut digest).map_err(|_| Error::Conflict)?;
        let hash: [u8; 32] = digest.finalize().into();
        Some(after)
            .into_iter()
            .chain(before)
            .find(|v| size == metadata.len() && v.identity == identity(&metadata) && v.html == hash)
            .map(Some)
            .ok_or(Error::Conflict)
    }

    fn recheck(&self) -> Result<(), Error> {
        if self.read_version()? != self.version {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    /// None is an explicitly confirmed withdrawal. Never rebuild from the source here.
    pub fn apply(&self, snapshot: Option<&Snapshot>) -> Result<Self, Error> {
        let private = self.receipt.parent().ok_or(Error::Receipt)?;
        fs::create_dir_all(private).map_err(|_| Error::Receipt)?;
        if private.is_symlink()
            || private
                .canonicalize()
                .map_err(|_| Error::Receipt)?
                .starts_with(&self.folder)
        {
            return Err(Error::Receipt);
        }
        let lock = File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(private.join("write.lock"))
            .map_err(|_| Error::Receipt)?;
        lock.try_lock().map_err(|_| Error::Receipt)?;
        self.recheck()?;
        let Some(snapshot) = snapshot else {
            if !self.published() {
                return Err(Error::Conflict);
            }
            fs::remove_file(self.path()).map_err(|_| Error::Write)?;
            // No missing page can be treated as owned, including after an interrupted cleanup.
            let _ = fs::remove_file(&self.receipt);
            return Ok(Self {
                version: None,
                ..self.clone()
            });
        };
        let mut staged = NamedTempFile::new_in(&self.folder).map_err(|_| Error::Write)?;
        staged
            .write_all(snapshot.page.html.as_bytes())
            .and_then(|_| staged.as_file().sync_all())
            .map_err(|_| Error::Write)?;
        let next = Version {
            number: self.number().checked_add(1).ok_or(Error::Receipt)?,
            identity: identity(&staged.as_file().metadata().map_err(|_| Error::Write)?),
            source: snapshot.source,
            html: snapshot.html,
        };
        regular(&self.receipt)?;
        let mut receipt = NamedTempFile::new_in(private).map_err(|_| Error::Receipt)?;
        serde_json::to_writer(&mut receipt, &(self.version, next)).map_err(|_| Error::Receipt)?;
        receipt.as_file().sync_all().map_err(|_| Error::Receipt)?;
        receipt.persist(&self.receipt).map_err(|_| Error::Receipt)?;
        self.recheck()?;
        if self.published() {
            staged.persist(self.path()).map_err(|_| Error::Write)?;
        } else {
            staged
                .persist_noclobber(self.path())
                .map_err(|_| Error::Write)?;
        }
        Ok(Self {
            version: Some(next),
            ..self.clone()
        })
    }
}

#[cfg(test)]
#[path = "destination_tests.rs"]
mod tests;
