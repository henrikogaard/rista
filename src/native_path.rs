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

/// Opens a file in the app the system has chosen for it.
pub(crate) fn open_in_default_app(path: &Path, cx: &gpui_kit::App) {
    let path = desktop(path);
    #[cfg(not(windows))]
    cx.open_with_system(path);
    #[cfg(windows)]
    {
        let path = path.to_path_buf();
        cx.background_executor()
            .spawn(async move { shell_open(&path) })
            .detach();
    }
}

/// GPUI asks for the verb `open`, which an app such as Paint does not have.
/// No verb does what a double-click does. Without any app, Windows asks which
/// one to use.
#[cfg(windows)]
fn shell_open(path: &Path) {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, ptr};
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            owner: *mut c_void,
            verb: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> *mut c_void;
    }
    const SW_SHOWDEFAULT: i32 = 10;
    const SE_ERR_NOASSOC: usize = 31;
    let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let choose: Vec<u16> = "openas".encode_utf16().chain([0]).collect();
    let run = |verb: *const u16| unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb,
            file.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWDEFAULT,
        )
    } as usize;
    let mut result = run(ptr::null());
    if result == SE_ERR_NOASSOC {
        result = run(choose.as_ptr());
    }
    if result <= 32 {
        eprintln!("Rísta could not open {}: error {result}", path.display());
    }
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
    let target = target.trim_start();
    // Rust sees no server in `//server//share`. Windows may.
    let doubled = target.starts_with(['/', '\\']) && target[1..].starts_with(['/', '\\']);
    cfg!(windows) && (target.starts_with(r"\??\") || doubled && !local_absolute(Path::new(target)))
}

/// As [`names_a_server`], for a link someone follows: a file URL may name a
/// server too, and Windows would start a program it finds there.
pub(crate) fn link_names_a_server(link: &str) -> bool {
    cfg!(windows)
        && (names_a_server(link)
            || Url::parse(link)
                .is_ok_and(|url| url.scheme() == "file" && local_file(&url).is_none()))
}

/// The file a database cell opens. A row holds the whole path written with `/`,
/// and `//?/C:/Vault` would be a server to Windows.
pub(crate) fn row_file(text: &str) -> Option<PathBuf> {
    let path = if cfg!(windows) {
        text.replace('/', "\\")
    } else {
        text.to_owned()
    };
    (!names_a_server(&path)).then(|| PathBuf::from(path))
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
            "//server//share/tide.mp3",
            "///server/share/tide.mp3",
            r"\??\UNC\server\share\tide.mp3",
            " //server/share/tide.mp3",
        ] {
            assert_eq!(names_a_server(target), cfg!(windows), "{target}");
            assert_eq!(link_names_a_server(target), cfg!(windows), "{target}");
        }
        for link in [
            "file://server/share/tide.exe",
            "file:////server/share/tide.exe",
        ] {
            assert_eq!(link_names_a_server(link), cfg!(windows), "{link}");
        }
        for link in [
            "https://example.com//a",
            "mailto:a@example.com",
            "obsidian://open",
        ] {
            assert!(!link_names_a_server(link), "{link}");
        }
        #[cfg(windows)]
        for local in [r"\\?\C:\Notes\tide.mp3", "file:///C:/Notes/tide.mp3"] {
            assert!(!link_names_a_server(local), "{local}");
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
    fn a_row_opens_its_note_and_no_server() {
        let note = std::env::temp_dir().canonicalize().unwrap().join("Æ.md");
        let written = note.to_string_lossy().replace('\\', "/");
        assert_eq!(row_file(&written), Some(note));
        assert_eq!(row_file("//server/share/tide.exe").is_none(), cfg!(windows));
        assert_eq!(row_file("//?/UNC/server/tide.exe").is_none(), cfg!(windows));
    }

    #[test]
    fn a_folder_is_named_and_a_disk_shows_its_path() {
        assert_eq!(name(&std::env::temp_dir().join("Coast")), "Coast");
        assert_eq!(name(Path::new("/")), "/");
        #[cfg(windows)]
        assert_eq!(name(Path::new(r"\\?\D:\")), r"D:\");
    }

    #[cfg(windows)]
    #[test]
    fn a_file_opens_in_an_app_that_has_no_open_verb() {
        use std::{process::Command, time::Duration};
        let folder = tempfile::tempdir().unwrap();
        let marker = folder.path().join("opened");
        let id = std::process::id();
        let class = format!("rista.test.{id}");
        let extension = format!("ristatest{id}");
        let class_key = format!(r"HKCU\Software\Classes\{class}");
        let extension_key = format!(r"HKCU\Software\Classes\.{extension}");
        let edit_key = format!(r"{class_key}\shell\edit\command");
        let command = format!("cmd /c copy nul \"{}\"", marker.display());
        let reg = |arguments: &[&str]| Command::new("reg").args(arguments).status().unwrap();
        assert!(reg(&["add", &extension_key, "/ve", "/d", &class, "/f"]).success());
        assert!(reg(&["add", &edit_key, "/ve", "/d", &command, "/f"]).success());
        let file = folder.path().join(format!("Blå.{extension}"));
        std::fs::write(&file, "").unwrap();

        shell_open(&file);
        let opened = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            marker.exists()
        });

        reg(&["delete", &extension_key, "/f"]);
        reg(&["delete", &class_key, "/f"]);
        assert!(opened);
    }
}
