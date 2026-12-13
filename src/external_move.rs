//! Match only local file identities, including across split remove/create bursts.
//! A copy with the same bytes (or a hard link) is not evidence of a move.
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Identity(u64, u64, SystemTime);

#[cfg(unix)]
pub(super) fn identity(meta: &fs::Metadata) -> Option<Identity> {
    use std::os::unix::fs::MetadataExt;
    if !meta.is_file() || meta.nlink() != 1 {
        return None;
    }
    Some(Identity(meta.dev(), meta.ino(), meta.created().ok()?))
}

#[cfg(not(unix))]
pub(super) fn identity(_: &fs::Metadata) -> Option<Identity> {
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExternalMove {
    pub from: PathBuf,
    pub to: PathBuf,
    id: Identity,
}

impl ExternalMove {
    /// A guarded local save deliberately replaces the inode at this path.
    pub fn follow_save(&mut self) {
        if let Some(id) = fs::symlink_metadata(&self.to)
            .ok()
            .as_ref()
            .and_then(identity)
        {
            self.id = id;
        }
    }

    pub fn current(&self) -> bool {
        fs::symlink_metadata(&self.from).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            && !crate::external_file::reserved(&self.from)
            && crate::external_file::state(&self.to).is_none()
            && fs::symlink_metadata(&self.to)
                .ok()
                .as_ref()
                .and_then(identity)
                == Some(self.id)
    }
}

pub(super) type Files = HashMap<PathBuf, Identity>;

pub(super) fn detect(previous: Files, current: &Files, missing: &mut Files) -> Vec<ExternalMove> {
    if missing.len() > 512 {
        missing.clear();
    }
    missing.retain(|p, _| !current.contains_key(p));
    let added: HashMap<_, _> = current
        .iter()
        .filter(|(p, _)| !previous.contains_key(*p))
        .map(|(path, id)| (*id, path))
        .collect();
    missing.extend(
        previous
            .into_iter()
            .filter(|(p, _)| !current.contains_key(p)),
    );
    let mut moves = Vec::new();
    missing.retain(|from, id| {
        let Some(&to) = added.get(id) else {
            return true;
        };
        let change = ExternalMove {
            from: from.clone(),
            to: to.clone(),
            id: *id,
        };
        if crate::file_preview::extension(from) == crate::file_preview::extension(to)
            && change.current()
        {
            moves.push(change);
        }
        false
    });
    moves.sort_by(|a, b| a.from.cmp(&b.from));
    moves
}

pub(super) fn refresh(files: &mut Files, path: &Path) {
    if let Some(id) = fs::symlink_metadata(path).ok().as_ref().and_then(identity) {
        files.insert(path.to_owned(), id);
    } else {
        files.remove(path);
    }
}
