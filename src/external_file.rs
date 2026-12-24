//! Provider observations and recovery. A watcher path is a hint, never proof of deletion.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::settings::Language;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum State {
    Pending,
    Unavailable,
    Missing,
    Conflict,
}

impl State {
    pub fn label(self, language: Language) -> &'static str {
        match self {
            Self::Pending => language.text("Download pending", "Venter på nedlasting"),
            Self::Unavailable => language.text("File unavailable", "Filen er utilgjengelig"),
            Self::Missing => {
                language.text("File moved or deleted", "Filen er flyttet eller slettet")
            }
            Self::Conflict => language.text("Changed on disk", "Endret på disken"),
        }
    }

    pub fn error(self) -> io::Error {
        let kind = match self {
            Self::Pending => io::ErrorKind::WouldBlock,
            Self::Missing => io::ErrorKind::NotFound,
            _ => io::ErrorKind::Other,
        };
        io::Error::new(kind, self.label(Language::English))
    }
}

/// Finder's legacy .<name>.icloud marker contains metadata, never note text.
pub(crate) fn logical_path(marker: &Path) -> Option<PathBuf> {
    let name = marker
        .file_name()?
        .to_str()?
        .strip_prefix('.')?
        .strip_suffix(".icloud")?;
    (!matches!(name, "" | "." | "..")).then(|| marker.with_file_name(name))
}

pub(crate) fn marker_path(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?;
    let mut marker = std::ffi::OsString::from(".");
    marker.push(name);
    marker.push(".icloud");
    Some(path.with_file_name(marker))
}

pub(crate) fn reserved(path: &Path) -> bool {
    logical_path(path).is_some()
        || marker_path(path).is_none_or(|marker| marker.try_exists().unwrap_or(true))
}

#[cfg(target_os = "macos")]
pub(crate) fn dataless(metadata: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    // Darwin <sys/stat.h>, SF_DATALESS. Opening this file can block on a download.
    metadata.st_flags() & 0x4000_0000 != 0
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn dataless(_: &fs::Metadata) -> bool {
    false
}

pub(crate) fn state(path: &Path) -> Option<State> {
    if logical_path(path).is_some() {
        return Some(State::Pending);
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if dataless(&meta) => Some(State::Pending),
        Ok(meta) if meta.is_file() => None,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            Some(match marker_path(path).map(|marker| marker.try_exists()) {
                Some(Ok(true)) => State::Pending,
                Some(Ok(false)) if path.parent().is_some_and(Path::is_dir) => State::Missing,
                _ => State::Unavailable,
            })
        }
        _ => Some(State::Unavailable),
    }
}

pub(crate) fn read(path: &Path) -> Result<String, State> {
    if let Some(problem) = state(path) {
        return Err(problem);
    }
    fs::read_to_string(path).map_err(|_| state(path).unwrap_or(State::Unavailable))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    Local,
    Disk,
    Both(&'static str),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Reconcile {
    Saved,
    Resume,
    Reload,
    Conflict,
}

pub(crate) fn reconcile(base: &[u8], local: &[u8], disk: &[u8]) -> Reconcile {
    if local == disk {
        Reconcile::Saved
    } else if base == disk {
        Reconcile::Resume
    } else if local == base {
        Reconcile::Reload
    } else {
        Reconcile::Conflict
    }
}

/// Keep attachments relative to both notes and publish a complete, exclusive sibling.
pub(crate) fn keep_both(path: &Path, suffix: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .ok_or(io::ErrorKind::InvalidInput)?;
    for i in 1..=1000 {
        let number = if i == 1 {
            String::new()
        } else {
            format!(" {i}")
        };
        let copy = path.with_file_name(format!("{stem} ({suffix}{number}).{ext}"));
        match crate::cli::write_new_file(&copy, bytes) {
            Ok(()) => return Ok(copy),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

// Private, ordinary files outside the synced tree. The hash is only a bucket:
// check the original path byte-for-byte, including for a missing document.
fn bucket(profile: &Path, path: &Path) -> io::Result<PathBuf> {
    if !profile.is_absolute() || !path.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let key = crc32fast::hash(path.as_os_str().as_encoded_bytes());
    Ok(profile.join("recovery").join(format!("{key:08x}")))
}

/// Ends the name of a draft while the save it was staged for is under way. After
/// that the draft is removed, or kept under its ordinary name. One that still
/// has it belongs to a save that was cut off.
const STAGED: &str = "_saving";

fn checkpoint_in(profile: &Path, path: &Path, text: &str, mark: &str) -> io::Result<PathBuf> {
    let dir = bucket(profile, path)?;
    fs::create_dir_all(profile)?;
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    for folder in [profile.join("recovery"), dir.clone()] {
        match builder.create(&folder) {
            Ok(()) => {}
            Err(err)
                if err.kind() == io::ErrorKind::AlreadyExists
                    && fs::symlink_metadata(&folder)?.is_dir() => {}
            Err(err) => return Err(err),
        }
    }
    let source = dir.join("source");
    let name = path.as_os_str().as_encoded_bytes();
    if !source.exists() {
        crate::cli::write_new_file(&source, name)?;
    }
    if !fs::symlink_metadata(&source)?.is_file() || fs::read(&source)? != name {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("md");
    for i in 0..16 {
        let draft = dir.join(format!("{now}-{i}.{ext}{mark}"));
        match crate::cli::write_new_file(&draft, text.as_bytes()) {
            Ok(()) => return Ok(draft),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Keep the draft on error or interruption. A missing profile must not
/// prevent an ordinary filesystem save.
pub(crate) fn publish(
    profile: &Path,
    path: &Path,
    text: &str,
    write: impl FnOnce() -> io::Result<()>,
) -> Result<(), (io::Error, Option<PathBuf>)> {
    let draft = checkpoint_in(profile, path, text, STAGED).ok();
    if let Err(err) = write() {
        return Err((err, draft.map(|draft| settle(&draft).unwrap_or(draft))));
    }
    if let Some(draft) = draft {
        let _ = fs::remove_file(draft);
    }
    Ok(())
}

/// The ordinary name of a draft that was staged for a save.
fn unstaged(draft: &Path) -> Option<PathBuf> {
    let name = draft.file_name()?.to_str()?.strip_suffix(STAGED)?;
    Some(draft.with_file_name(name))
}

fn settle(draft: &Path) -> io::Result<PathBuf> {
    let kept = unstaged(draft).ok_or(io::ErrorKind::InvalidInput)?;
    fs::rename(draft, &kept)?;
    Ok(kept)
}

/// Whether a save of the note at `path` was cut off with a newer text than the
/// note has, one that is not in it or in any of its `saved` versions. A draft
/// counts once, the first time it is asked about.
fn cut_off_in(profile: &Path, path: &Path, saved: impl FnOnce() -> Vec<PathBuf>) -> bool {
    let mut staged = drafts_in(profile, path);
    staged.retain(|(_, draft)| unstaged(draft).is_some());
    if staged.is_empty() {
        return false;
    }
    let modified = fs::metadata(path).and_then(|meta| meta.modified()).ok();
    let mut versions = saved();
    versions.push(path.to_owned());
    let mut found = false;
    for (_, draft) in staged {
        let newer = drafted_at(&draft) > modified;
        let missing = read(&draft).is_ok_and(|text| {
            !versions.iter().any(|version| {
                // Most have another length and are not read.
                fs::metadata(version).is_ok_and(|meta| meta.len() == text.len() as u64)
                    && read(version).as_ref() == Ok(&text)
            })
        });
        found |= settle(&draft).is_ok() && newer && missing;
    }
    found
}

pub(crate) fn cut_off(path: &Path, saved: impl FnOnce() -> Vec<PathBuf>) -> bool {
    cut_off_in(&crate::settings::config_dir(), path, saved)
}

fn drafted_at(draft: &Path) -> Option<std::time::SystemTime> {
    let nanos = draft
        .file_name()?
        .to_str()?
        .split_once('-')?
        .0
        .parse()
        .ok()?;
    std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_nanos(nanos))
}

fn drafts_in(profile: &Path, path: &Path) -> Vec<(u64, PathBuf)> {
    let Ok(dir) = bucket(profile, path) else {
        return vec![];
    };
    if profile.join("recovery").is_symlink()
        || dir.is_symlink()
        || dir.join("source").is_symlink()
        || fs::read(dir.join("source")).ok().as_deref() != Some(path.as_os_str().as_encoded_bytes())
    {
        return vec![];
    }
    let mut drafts: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let nanos = name.to_str()?.split_once('-')?.0.parse::<u64>().ok()?;
            entry
                .file_type()
                .ok()?
                .is_file()
                .then(|| (nanos / 1_000_000_000, entry.path()))
        })
        .collect();
    drafts.sort_unstable_by(|a, b| b.cmp(a));
    drafts
}

pub(crate) fn drafts(path: &Path) -> Vec<(u64, PathBuf)> {
    drafts_in(&crate::settings::config_dir(), path)
}

pub(crate) fn checkpoint(path: &Path, text: &str) -> io::Result<PathBuf> {
    checkpoint_in(&crate::settings::config_dir(), path, text, "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "rista-external-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir.canonicalize().unwrap())
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn pending_download_is_neither_missing_nor_an_empty_note() {
        let dir = Folder::new();
        let path = dir.0.join("Plan.md");
        let marker = dir.0.join(".Plan.md.icloud");
        assert_eq!(state(&path), Some(State::Missing));
        fs::write(&marker, b"provider metadata").unwrap();
        assert_eq!(logical_path(&marker).as_deref(), Some(path.as_path()));
        assert_eq!(state(&path), Some(State::Pending));
        assert!(crate::document::Document::load_initial(&marker).is_err());
        assert!(crate::cli::write_new_file(&path, b"edit").is_err());
        assert!(crate::note_composer::guarded_write(&path, None, b"edit").is_err());
        assert_eq!(fs::read(&marker).unwrap(), b"provider metadata");
        assert!(!path.exists());
        fs::write(&path, b"").unwrap();
        assert_eq!(read(&path).unwrap(), "");
        fs::remove_file(&marker).unwrap();
        fs::write(&path, [0xff]).unwrap();
        assert_eq!(read(&path), Err(State::Unavailable));
        assert_eq!(
            state(&dir.0.join("offline/Plan.md")),
            Some(State::Unavailable)
        );
    }

    #[test]
    fn reordered_events_always_reconcile_the_latest_three_versions() {
        use Reconcile::*;
        let base = b"base";
        for _ in 0..2 {
            assert_eq!(reconcile(base, b"mine", b"peer"), Conflict);
            assert_eq!(reconcile(base, b"mine", base), Resume);
            assert_eq!(reconcile(base, b"mine", b"mine"), Saved);
            assert_eq!(reconcile(base, base, b"peer"), Reload);
            assert_eq!(reconcile(base, base, base), Saved);
        }
    }

    #[test]
    fn interrupted_save_and_two_clients_preserve_both_versions() {
        let dir = Folder::new();
        let path = dir.0.join("Plan.md");
        let drafts = dir.0.join("profile");
        fs::write(&path, "base").unwrap();
        let local = "---\ntitle: Å\n---\n![[photo.png]]\n";
        let (err, checkpoint) = publish(&drafts, &path, local, || {
            assert_eq!(drafts_in(&drafts, &path).len(), 1);
            Err(io::ErrorKind::Interrupted.into())
        })
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        let checkpoint = checkpoint.unwrap();
        let other = checkpoint_in(&drafts, &path, "other window", "").unwrap();
        assert_ne!(checkpoint, other);
        // An interruption after staging leaves the original and a recoverable draft.
        assert_eq!(fs::read_to_string(&path).unwrap(), "base");
        assert_eq!(drafts_in(&drafts, &path).len(), 2);
        assert!(drafts_in(&drafts, &dir.0.join("other/Plan.md")).is_empty());
        publish(&drafts, &path, "peer", || {
            crate::document::guarded_write(&path, b"base", b"peer")
        })
        .unwrap();
        assert_eq!(drafts_in(&drafts, &path).len(), 2);
        assert!(crate::document::guarded_write(&path, b"base", local.as_bytes()).is_err());
        fs::write(&path, "late").unwrap();
        assert!(crate::document::guarded_write(&path, b"peer", local.as_bytes()).is_err());
        fs::write(dir.0.join("Plan (local).md"), "existing").unwrap();
        fs::write(dir.0.join(".Plan (local 2).md.icloud"), "metadata").unwrap();
        let copy = keep_both(&path, "local", local.as_bytes()).unwrap();
        assert_eq!(copy, dir.0.join("Plan (local 3).md"));
        assert_eq!(fs::read_to_string(&copy).unwrap(), local);
        assert_eq!(fs::read_to_string(&checkpoint).unwrap(), local);
        assert_eq!(fs::read_to_string(&path).unwrap(), "late");
        assert_eq!(
            fs::read_to_string(dir.0.join("Plan (local).md")).unwrap(),
            "existing"
        );
    }

    #[test]
    fn a_draft_of_a_save_that_was_cut_off_counts_once() {
        let dir = Folder::new();
        let path = dir.0.join("Plan.md");
        let version = dir.0.join("version.md");
        let profile = dir.0.join("profile");
        fs::write(&path, "old").unwrap();
        fs::write(&version, "saved").unwrap();
        let cut_off = || cut_off_in(&profile, &path, || vec![version.clone()]);
        // What the app ends in the middle of `publish` leaves behind.
        let staged = |text: &str| {
            let mut draft = None;
            publish(&profile, &path, text, || {
                draft = drafts_in(&profile, &path).into_iter().next();
                Ok(())
            })
            .unwrap();
            fs::write(draft.unwrap().1, text).unwrap();
        };
        let age = |days: i64| {
            let day = std::time::Duration::from_secs(24 * 60 * 60);
            let now = std::time::SystemTime::now();
            let at = if days < 0 { now + day } else { now - day };
            let note = fs::File::options().write(true).open(&path).unwrap();
            note.set_modified(at).unwrap();
        };
        age(1);
        assert!(!cut_off());

        // Kept on purpose: a blocked edit, and a save that was refused.
        checkpoint_in(&profile, &path, "blocked", "").unwrap();
        publish(&profile, &path, "refused", || {
            Err(io::ErrorKind::Other.into())
        })
        .unwrap_err();
        assert!(!cut_off());

        staged("newer");
        assert!(cut_off());
        assert!(!cut_off());
        // The text is in the note or in a saved version already.
        for text in ["old", "saved"] {
            staged(text);
            assert!(!cut_off(), "{text}");
        }
        // The note was saved after it, and what is said once stays said.
        staged("older");
        age(-1);
        assert!(!cut_off());
        age(1);
        assert!(!cut_off());
        let texts = drafts_in(&profile, &path)
            .iter()
            .map(|(_, draft)| fs::read_to_string(draft).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            texts,
            ["older", "saved", "old", "newer", "refused", "blocked"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_replaced_link_and_a_readonly_file_are_never_overwritten() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = Folder::new();
        let note = dir.0.join("Note.md");
        let link = dir.0.join("Link.md");
        fs::write(&note, "base").unwrap();
        symlink(&note, &link).unwrap();
        assert!(crate::document::guarded_write(&link, b"base", b"next").is_err());
        assert!(link.is_symlink());
        fs::set_permissions(&note, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(crate::document::guarded_write(&note, b"base", b"next").is_err());
        assert_eq!(fs::read(&note).unwrap(), b"base");
    }
}
