//! A local Markdown export is already a tree. Keep its names (including
//! Notion IDs) so relative links, reference definitions and assets survive.
use crate::{file_preview::extension, settings::Language};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};
use unicode_normalization::UnicodeNormalization;

mod links;
mod ui;
pub(crate) use ui::open;
#[cfg(test)]
mod tests;

const MIB: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 10_000;
const MAX_BYTES: u64 = 128 * MIB;

#[derive(Debug, PartialEq, Eq)]
enum Status {
    New,
    Identical,
    Conflict,
}

#[derive(Debug, PartialEq, Eq)]
struct Entry {
    path: PathBuf,
    note: bool,
    bytes: Vec<u8>,
    modified: Option<SystemTime>,
    status: Status,
}

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    source: PathBuf,
    destination: PathBuf,
    language: Language,
    files: Vec<Entry>,
    warnings: Vec<String>,
}

fn key(path: &Path) -> String {
    path.to_string_lossy()
        .nfc()
        .collect::<String>()
        .to_lowercase()
}

fn error(path: &Path, reason: impl std::fmt::Display) -> String {
    format!("{} — {reason}", path.display())
}

fn real_dir(path: &Path) -> io::Result<bool> {
    // A trailing slash makes symlink_metadata follow a directory link on Unix.
    match fs::symlink_metadata(path.components().as_path()) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(io::ErrorKind::NotADirectory.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn is_bundle(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "textbundle" | "app" | "rtfd" | "bearbk"
    )
}

fn preview(source: &Path, destination: &Path, language: Language) -> Result<Plan, String> {
    let invalid = language.text(
        "Use absolute folder paths. Only the last destination folder may be new. Avoid symbolic links and ..",
        "Bruk absolutte mappestier. Bare siste målmappe kan være ny. Unngå symbolske lenker og ..",
    );
    for path in [source, destination] {
        if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
            return Err(error(path, invalid));
        }
    }
    if !real_dir(source).unwrap_or(false) {
        return Err(error(source, invalid));
    }
    let source = source.canonicalize().map_err(|e| error(source, e))?;
    if is_bundle(&source) {
        return Err(error(
            &source,
            language.text(
                "Choose a Markdown export folder instead of a package.",
                "Velg en mappe med eksporterte Markdown-filer.",
            ),
        ));
    }
    let destination = if real_dir(destination).map_err(|_| error(destination, invalid))? {
        destination
            .canonicalize()
            .map_err(|e| error(destination, e))?
    } else {
        destination
            .parent()
            .and_then(|p| p.canonicalize().ok())
            .filter(|p| p.is_dir())
            .ok_or_else(|| error(destination, invalid))?
            .join(destination.file_name().ok_or(invalid)?)
    };
    if destination.starts_with(&source) || source.starts_with(&destination) {
        return Err(language
            .text(
                "Choose separate, non-nested folders.",
                "Velg to mapper som ligger utenfor hverandre.",
            )
            .into());
    }

    let mut plan = Plan {
        source,
        destination,
        language,
        files: vec![],
        warnings: vec![],
    };
    plan.scan()?;
    links::prepare(&mut plan)?;
    for item in &mut plan.files {
        if item.status != Status::Conflict {
            item.status = inspect(&plan.destination, item).unwrap_or(Status::Conflict);
        }
    }
    // Put blocking paths first even when reviewing a large tree.
    plan.files
        .sort_by_key(|item| item.status != Status::Conflict);
    Ok(plan)
}

impl Plan {
    fn scan(&mut self) -> Result<(), String> {
        let lang = self.language;
        let mut pending = vec![PathBuf::new()];
        let mut names = HashSet::new();
        let mut count = 0;
        let mut remaining = MAX_BYTES;
        while let Some(dir) = pending.pop() {
            let absolute = self.source.join(&dir);
            let read_error = |e| error(&absolute, e);
            if !real_dir(&absolute).map_err(read_error)? {
                return Err(error(
                    &absolute,
                    lang.text("Folder disappeared", "Mappen forsvant"),
                ));
            }
            for child in fs::read_dir(&absolute).map_err(read_error)? {
                let child = child.map_err(read_error)?;
                let path = dir.join(child.file_name());
                count += 1;
                if count > MAX_ENTRIES || path.components().count() > 64 {
                    return Err(error(
                        &path,
                        lang.text(
                            "Split the export into smaller folders (10,000 entries, 64 levels).",
                            "Del eksporten i mindre mapper (10 000 oppføringer, 64 nivåer).",
                        ),
                    ));
                }
                let meta = fs::symlink_metadata(child.path()).map_err(|e| error(&path, e))?;
                let name = child.file_name();
                if !name.to_str().is_some_and(|s| {
                    !s.starts_with('.') && !s.contains(['\\', ':']) && !s.contains(char::is_control)
                }) || !(meta.is_dir() || meta.is_file())
                {
                    self.warnings.push(error(
                        &path,
                        lang.text(
                            "Skipped hidden, linked or non-portable entry",
                            "Hoppet over skjult oppføring, lenke eller ugyldig navn",
                        ),
                    ));
                    continue;
                }
                let unique = names.insert(key(&path));
                if meta.is_dir() {
                    if is_bundle(&path) {
                        self.warnings.push(error(
                            &path,
                            lang.text(
                                "Skipped package. Export as Markdown.",
                                "Pakke utelatt. Eksporter som Markdown.",
                            ),
                        ));
                        continue;
                    }
                    if !unique {
                        return Err(error(
                            &path,
                            lang.text(
                                "Name collision. Rename this folder in an export copy.",
                                "Navnekollisjon. Gi mappen nytt navn i en kopi av eksporten.",
                            ),
                        ));
                    }
                    pending.push(path);
                    continue;
                }
                let note = match extension(&path).as_str() {
                    "md" | "markdown" => true,
                    "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" | "heic" | "avif" | "tif"
                    | "tiff" | "pdf" | "csv" | "txt" | "doc" | "docx" | "xls" | "xlsx" | "ppt"
                    | "pptx" | "mov" | "mp4" | "webm" | "mp3" | "m4a" | "wav" | "ogg" | "aac" => {
                        false
                    }
                    _ => {
                        self.warnings.push(error(&path, lang.text("Skipped format. Export as Markdown or copy separately.", "Formatet ble utelatt. Eksporter som Markdown eller kopier separat.")));
                        continue;
                    }
                };
                if note && meta.len() > 4 * MIB {
                    self.warnings.push(error(
                        &path,
                        lang.text(
                            "Skipped note over 4 MiB. Split it first.",
                            "Notat over 4 MiB utelatt. Del det opp først.",
                        ),
                    ));
                    continue;
                }
                let mut bytes = Vec::new();
                if meta.len() > remaining {
                    return Err(error(
                        &path,
                        lang.text(
                            "Split this export into batches under 128 MiB.",
                            "Del eksporten i grupper under 128 MiB.",
                        ),
                    ));
                }
                File::open(child.path())
                    .and_then(|file| file.take(meta.len() + 1).read_to_end(&mut bytes))
                    .map_err(|e| error(&path, e))?;
                if bytes.len() as u64 != meta.len() {
                    return Err(error(
                        &path,
                        lang.text(
                            "File changed. Preview again.",
                            "Filen ble endret. Forhåndsvis på nytt.",
                        ),
                    ));
                }
                remaining -= meta.len();
                if note && (bytes.contains(&0) || std::str::from_utf8(&bytes).is_err()) {
                    self.warnings.push(error(
                        &path,
                        lang.text(
                            "Skipped unreadable note. Save as UTF-8.",
                            "Uleselig notat utelatt. Lagre som UTF-8.",
                        ),
                    ));
                    continue;
                }
                self.files.push(Entry {
                    path,
                    note,
                    bytes,
                    modified: meta.modified().ok(),
                    status: if unique {
                        Status::New
                    } else {
                        Status::Conflict
                    },
                });
            }
        }
        self.files.sort_by(|a, b| a.path.cmp(&b.path));
        self.warnings.sort();
        Ok(())
    }

    fn new_count(&self) -> usize {
        self.files
            .iter()
            .filter(|item| item.status == Status::New)
            .count()
    }

    fn can_apply(&self) -> bool {
        self.files.iter().any(|item| item.note)
            && self
                .files
                .iter()
                .all(|item| item.status != Status::Conflict)
    }

    fn apply(&self) -> Result<usize, String> {
        let lang = self.language;
        // Rebuild the entire plan before the first write. A different source,
        // changed link resolution or a new collision requires fresh consent.
        if !self.can_apply() || &preview(&self.source, &self.destination, lang)? != self {
            return Err(lang
                .text(
                    "The export or destination changed or has conflicts. Preview again.",
                    "Eksporten eller målet er endret eller har konflikter. Forhåndsvis på nytt.",
                )
                .into());
        }
        let mut written = 0;
        for item in self.files.iter().filter(|item| item.status == Status::New) {
            if let Err(e) = install(&self.destination, item) {
                return Err(format!(
                    "{} · {written} {}. {}",
                    error(&item.path, e),
                    lang.text("written", "skrevet"),
                    lang.text(
                        "Check the folder and preview again to resume.",
                        "Sjekk mappen og forhåndsvis på nytt for å fortsette."
                    )
                ));
            }
            written += 1;
        }
        Ok(written)
    }
}

// Only traverse real directories. Check again immediately before each write.
fn parent_dirs(root: &Path, relative: &Path, create: bool) -> io::Result<bool> {
    let mut current = root.to_path_buf();
    let mut parts = relative.parent().unwrap().iter();
    loop {
        if !real_dir(&current)? {
            if !create {
                return Ok(false);
            }
            fs::create_dir(&current)?;
        }
        let Some(part) = parts.next() else {
            return Ok(true);
        };
        current.push(part);
    }
}

fn inspect(root: &Path, item: &Entry) -> io::Result<Status> {
    if !parent_dirs(root, &item.path, false)? {
        return Ok(Status::New);
    }
    let path = root.join(&item.path);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Status::New),
        Ok(meta) if meta.is_file() && meta.len() == item.bytes.len() as u64 => {
            let mut bytes = Vec::new();
            File::open(path)?
                .take(meta.len() + 1)
                .read_to_end(&mut bytes)?;
            Ok(if bytes == item.bytes {
                Status::Identical
            } else {
                Status::Conflict
            })
        }
        _ => Ok(Status::Conflict),
    }
}

fn install(root: &Path, item: &Entry) -> io::Result<()> {
    parent_dirs(root, &item.path, true)?;
    let target = root.join(&item.path);
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = target.with_file_name(format!(".rista-import-{}-{stamp}.tmp", std::process::id()));
    let mut file = File::create_new(&temp)?;
    let result = (|| {
        file.write_all(&item.bytes)?;
        if let Some(date) = item.modified {
            file.set_modified(date)?;
        }
        file.sync_all()?;
        // Like note composition, publish only complete files, never replace.
        fs::hard_link(&temp, &target)
    })();
    drop(file);
    let cleanup = fs::remove_file(&temp);
    result.and(cleanup)
}
