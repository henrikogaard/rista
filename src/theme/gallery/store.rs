//! An installed copy and its independent receipt live outside the user's
//! themes/*.json namespace. A missing or unrecognised receipt grants no ownership.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Read, Write};

const OWNER: &str = "rista-theme-gallery/1";
const MAX_ENTRIES: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    owner: String,
    current: Entry,
    previous: Option<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Installed {
    receipt: Receipt,
    working: Option<Vec<u8>>,
    modified: bool,
}

impl Installed {
    fn effective(&self) -> Option<Entry> {
        let original = &self.receipt.current;
        if !self.modified {
            return Some(original.clone());
        }
        self.working
            .as_deref()
            .and_then(|data| parse(std::str::from_utf8(data).ok()?).ok())
            .filter(|e| e.same_palette(original) && e.revision == original.revision)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Item {
    pub entry: Entry,
    installed: Option<Installed>,
}

impl Item {
    pub fn revision(&self) -> Option<u32> {
        self.installed.as_ref().map(|i| i.receipt.current.revision)
    }

    pub fn previous(&self) -> Option<u32> {
        self.installed
            .as_ref()?
            .receipt
            .previous
            .as_ref()
            .map(|e| e.revision)
    }

    pub fn modified(&self) -> bool {
        self.installed.as_ref().is_some_and(|i| i.modified)
    }
}

#[derive(Default)]
pub(super) struct Gallery {
    pub items: Vec<Item>,
    pub skipped: usize,
}

fn directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

fn files(dir: &Path, extension: &str, skipped: &mut usize) -> Vec<PathBuf> {
    if !directory(dir) {
        *skipped += usize::from(dir.symlink_metadata().is_ok());
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(dir) else {
        *skipped += 1;
        return Vec::new();
    };
    let mut paths = BTreeSet::new();
    for path in entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == extension))
    {
        paths.insert(path);
        if paths.len() > MAX_ENTRIES {
            paths.pop_last();
            *skipped += 1;
        }
    }
    paths.into_iter().collect()
}

fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && meta.len() <= limit as u64,
        "Expected a small regular file"
    );
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    ensure!(file.metadata()?.is_file(), "Expected regular file");
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "File grew");
    Ok(bytes)
}

fn installed(path: &Path) -> Result<Installed> {
    let bytes = read(path, LIMIT * 3)?;
    let receipt: Receipt = serde_json::from_slice(&bytes)?;
    let current = &receipt.current;
    ensure!(
        receipt.owner == OWNER
            && path.file_stem().and_then(|s| s.to_str()) == Some(current.id.as_str())
            && serde_json::to_vec_pretty(&receipt)? == bytes,
        "Not a gallery receipt"
    );
    for entry in std::iter::once(current).chain(&receipt.previous) {
        ensure!(
            parse(&serde_json::to_string(entry)?)? == *entry && current.same_palette(entry),
            "Invalid receipt"
        );
    }
    let working = read(&path.with_extension("json"), LIMIT).ok();
    let modified = working.as_deref() != Some(serde_json::to_vec_pretty(current)?.as_slice());
    Ok(Installed {
        receipt,
        working,
        modified,
    })
}

fn installations(themes: &Path, skipped: &mut usize) -> Vec<Installed> {
    if !directory(themes) {
        return Vec::new();
    }
    files(&themes.join("gallery"), "receipt", skipped)
        .iter()
        .filter_map(|path| installed(path).map_err(|_| *skipped += 1).ok())
        .collect()
}

pub(in crate::theme) fn register(
    themes: &Path,
    excluding: Option<&str>,
    catalog: &mut theme::ThemeCatalog,
) {
    let mut skipped = 0;
    for copy in installations(themes, &mut skipped) {
        if excluding == Some(copy.receipt.current.id.as_str()) {
            continue;
        }
        let effective = copy.effective();
        let collision = collides(&copy.receipt.current, catalog);
        if effective.is_none() || collision {
            catalog
                .errors
                .push(format!("gallery/{}.json", copy.receipt.current.id));
        }
        let entry = effective.unwrap_or(copy.receipt.current);
        if collision {
            continue;
        }
        if let Ok(set) = theme::parse_custom(&entry.pack().to_string()) {
            for (config, source) in set.themes.into_iter().zip(entry.themes) {
                catalog.sources.insert(config.name.to_string(), source);
                catalog.themes.push(std::rc::Rc::new(config));
            }
        }
    }
    if skipped > 0 {
        catalog.errors.push(format!("gallery ({skipped})"));
    }
}

fn collides(entry: &Entry, catalog: &theme::ThemeCatalog) -> bool {
    entry
        .themes
        .iter()
        .any(|v| catalog.sources.contains_key(v["name"].as_str().unwrap()))
}

pub(super) fn browse(root: &Path) -> Gallery {
    let mut skipped = 0;
    let mut entries = BTreeMap::new();
    for raw in EXAMPLES {
        let entry = parse(raw).expect("bundled example");
        entries.insert(
            entry.id.clone(),
            Item {
                entry,
                installed: None,
            },
        );
    }
    for copy in installations(&root.join("themes"), &mut skipped) {
        let entry = copy
            .effective()
            .unwrap_or_else(|| copy.receipt.current.clone());
        let item = entries.entry(entry.id.clone()).or_insert_with(|| Item {
            entry: entry.clone(),
            installed: None,
        });
        if item.entry.revision <= entry.revision || !item.entry.same_palette(&entry) {
            item.entry = entry;
        }
        item.installed = Some(copy);
    }
    for path in files(&root.join("theme-gallery"), "json", &mut skipped) {
        let loaded = read(&path, LIMIT).and_then(|bytes| parse(std::str::from_utf8(&bytes)?));
        let Ok(entry) = loaded else {
            skipped += 1;
            continue;
        };
        if let Some(item) = entries.get_mut(&entry.id) {
            if !item.entry.same_palette(&entry)
                || (item.entry.revision == entry.revision
                    && item.entry != entry
                    && !item.modified())
            {
                skipped += 1;
            } else if item.entry.revision < entry.revision {
                item.entry = entry;
            }
        } else {
            entries.insert(
                entry.id.clone(),
                Item {
                    entry,
                    installed: None,
                },
            );
        }
    }
    Gallery {
        items: entries.into_values().collect(),
        skipped,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Install,
    Update,
    Revert,
    Remove,
    Restore,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Failure {
    Collision,
    Changed,
    Write,
}

// Publish only complete files. A hard link reserves a previously absent target
// without replacing a file created since the gallery opened.
fn publish(path: &Path, before: Option<&[u8]>, after: Option<&[u8]>) -> Result<()> {
    let verify = || -> Result<()> {
        if let Some(bytes) = before {
            ensure!(read(path, 3 * LIMIT)? == bytes, "Changed file");
        }
        Ok(())
    };
    let Some(bytes) = after else {
        ensure!(before.is_some(), "No owned file");
        verify()?;
        fs::remove_file(path)?;
        return Ok(());
    };
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    let result = (|| -> Result<()> {
        out.write_all(bytes)?;
        out.sync_all()?;
        drop(out);
        if before.is_some() {
            verify()?;
            fs::rename(&temp, path)?;
        } else {
            fs::hard_link(&temp, path)?;
        }
        Ok(())
    })();
    if before.is_none() || result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub(super) fn change(root: &Path, item: &Item, action: Change) -> Result<(), Failure> {
    use Failure::*;
    let themes = root.join("themes");
    let dir = themes.join("gallery");
    let id = &item.entry.id;
    if !valid_id(id) || !browse(root).items.contains(item) {
        return Err(Changed);
    }
    fs::create_dir_all(root).map_err(|_| Write)?;
    for folder in [&themes, &dir] {
        match fs::create_dir(folder) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists && directory(folder) => {}
            _ => return Err(Write),
        }
    }
    let path = dir.join(format!("{id}.json"));
    let receipt = dir.join(format!("{id}.receipt"));
    let old = item.installed.as_ref();
    let before = old.map(|i| &i.receipt);
    let working = old.and_then(|i| i.working.as_deref());
    if action == Change::Restore && item.modified() {
        let record = before.ok_or(Changed)?;
        if let Some(bytes) = working {
            let backup = (1..10000)
                .map(|i| dir.join(format!("{id}-{i}.backup")))
                .find(|p| p.symlink_metadata().is_err())
                .ok_or(Write)?;
            publish(&backup, None, Some(bytes)).map_err(|_| Write)?;
        }
        let pristine = serde_json::to_vec_pretty(&record.current).map_err(|_| Write)?;
        return publish(&path, working, Some(&pristine)).map_err(|_| Write);
    }
    if item.modified() {
        return Err(Changed);
    }
    let next = match (action, before) {
        (Change::Install, None) => {
            if path.symlink_metadata().is_ok()
                || receipt.symlink_metadata().is_ok()
                || files(&dir, "receipt", &mut 0).len() >= MAX_ENTRIES
            {
                return Err(Collision);
            }
            Some((item.entry.clone(), None))
        }
        (Change::Update, Some(r))
            if r.current.revision < item.entry.revision && r.current.same_palette(&item.entry) =>
        {
            Some((item.entry.clone(), Some(r.current.clone())))
        }
        (Change::Revert, Some(r)) => Some((r.previous.clone().ok_or(Changed)?, None)),
        (Change::Remove, Some(_)) => None,
        _ => return Err(Changed),
    };
    let next = next.map(|(current, previous)| Receipt {
        owner: OWNER.into(),
        current,
        previous,
    });
    if let Some(r) = &next {
        if collides(
            &r.current,
            &theme::load_catalog_excluding(&themes, Some(id)),
        ) {
            return Err(Collision);
        }
    }
    let new_data = next
        .as_ref()
        .map(|r| serde_json::to_vec_pretty(&r.current))
        .transpose()
        .map_err(|_| Write)?;
    let new_record = next
        .as_ref()
        .map(serde_json::to_vec_pretty)
        .transpose()
        .map_err(|_| Write)?;
    let old_record = before
        .map(serde_json::to_vec_pretty)
        .transpose()
        .map_err(|_| Write)?;
    publish(&path, working, new_data.as_deref()).map_err(|_| Write)?;
    if publish(&receipt, old_record.as_deref(), new_record.as_deref()).is_err() {
        let _ = publish(&path, new_data.as_deref(), working);
        return Err(Write);
    }
    Ok(())
}
