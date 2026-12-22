//! Local paths passed between the desktop, file URLs and a canonical vault.
use std::path::{Path, PathBuf};
use url::Url;

/// Markdown links, search filters and vault metadata use forward slashes.
pub(crate) fn portable(path: &Path) -> String {
    path.to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/")
}

/// Windows Explorer expects an ordinary drive path even when the vault
/// was opened via canonicalize(). Keep the verbatim form for file I/O.
pub(crate) fn desktop(path: &Path) -> &Path {
    #[cfg(windows)]
    if let Some(normal) = path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        if local_absolute(Path::new(normal)) {
            return Path::new(normal);
        }
    }
    path
}

pub(crate) fn local_absolute(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(path.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return false;
        }
    }
    path.is_absolute()
}

/// A folder's own name, or the whole path of a disk, which has none.
pub(crate) fn name(path: &Path) -> String {
    let path = desktop(path);
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Whether a target written in a note names a server or a device, such as
/// `//server/share/x.png`. Looking such a file up makes Windows connect to the
/// server with the user's login, so ask before touching the disk. Always false
/// on macOS and Linux, where it is an ordinary path.
pub(crate) fn names_a_server(target: &str) -> bool {
    use std::path::{Component, Prefix};
    matches!(Path::new(target).components().next(), Some(Component::Prefix(p))
        if !matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

pub(crate) fn local_file(url: &Url) -> Option<PathBuf> {
    if url.scheme() != "file" || url.host_str().is_some() {
        return None;
    }
    #[cfg(windows)]
    if !url.path().trim_start_matches('/').contains('/') {
        return None;
    }
    url.to_file_path().ok().filter(|p| local_absolute(p))
}

/// On Windows canonicalize() returns a verbatim drive path. A file URL
/// round-trip drops that prefix. Restore it before lexical vault comparisons,
/// without resolving links or requiring the target to exist.
pub(crate) fn vault_file(url: &Url, _root: &Path) -> Option<PathBuf> {
    let path = local_file(url)?;
    #[cfg(windows)]
    if matches!(_root.components().next(), Some(std::path::Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::VerbatimDisk(_)))
    {
        let mut verbatim = std::ffi::OsString::from(r"\\?\");
        verbatim.push(&path);
        return Some(verbatim.into());
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_file_urls_round_trip_canonical_paths_without_disk_lookups() {
        let root = std::env::temp_dir().canonicalize().unwrap();
        let file = root.join("Blå øy").join("東京").join("Æ (1) #%.png");
        let url = Url::from_file_path(&file).unwrap();
        assert_eq!(vault_file(&url, &root).unwrap(), file);
        assert_eq!(local_file(&url).unwrap(), desktop(&file));
        assert_eq!(
            portable(file.strip_prefix(&root).unwrap()),
            "Blå øy/東京/Æ (1) #%.png"
        );
        assert!(local_file(&Url::parse("file://server/item.png").unwrap()).is_none());
    }

    #[test]
    fn only_windows_reads_a_target_as_a_server() {
        for target in [
            "//server/share/tide.mp3",
            r"\\server\share\tide.mp3",
            r"/\server/share/tide.mp3",
            r"\\?\UNC\server\share\tide.mp3",
            r"\\.\pipe\tide",
        ] {
            assert_eq!(names_a_server(target), cfg!(windows), "{target}");
        }
        for target in [
            "tide.mp3",
            "../tide.mp3",
            "/tide.mp3",
            "C:/tide.mp3",
            "",
            "#tide",
        ] {
            assert!(!names_a_server(target), "{target}");
        }
    }

    #[test]
    fn a_folder_is_named_and_a_disk_shows_its_path() {
        assert_eq!(name(&std::env::temp_dir().join("Coast")), "Coast");
        assert_eq!(name(Path::new("/")), "/");
        #[cfg(windows)]
        assert_eq!(name(Path::new(r"\\?\D:\")), r"D:\");
    }
}
