//! Plan a vault move against the old and projected paths before changing disk.
//! The explorer and Inbox keep the committed plan for byte-exact undo.
use crate::note_composer::{self, links, ComposeError as Error};
use crate::vault::{is_relative_link_path, percent_decode, IgnoreFilters};
use markdown::mdast::Node;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

pub(crate) struct Unsaved {
    pub path: PathBuf,
    pub text: String,
}

#[derive(Debug, PartialEq)]
struct Edit {
    path: PathBuf,
    next: PathBuf,
    before: String,
    after: String,
}

#[derive(Debug, PartialEq)]
pub(crate) struct MovePlan {
    pub source: PathBuf,
    pub destination: PathBuf,
    edits: Vec<Edit>,
    attachment_stamp: Option<crate::vault::ContentStamp>,
}

impl MovePlan {
    pub fn prepare(
        root: &Path,
        source: &Path,
        destination: &Path,
        filters: &IgnoreFilters,
        unsaved: &[Unsaved],
        undo: Option<&Self>,
    ) -> Result<Self, Error> {
        for path in [source, destination] {
            let relative = path.strip_prefix(root).map_err(|_| Error::InvalidPath)?;
            if relative.as_os_str().is_empty()
                || relative
                    .components()
                    .any(|c| !matches!(c, Component::Normal(_)))
            {
                return Err(Error::InvalidPath);
            }
        }
        if destination.starts_with(source) || source.is_symlink() || !source.exists() {
            return Err(Error::InvalidPath);
        }
        if destination.exists() || destination.is_symlink() {
            return Err(Error::DestinationExists);
        }
        let attachment_stamp = if source.is_file() && !crate::file_preview::is_document(source) {
            Some(crate::vault::content_stamp(source).ok_or(Error::ExternalChange)?)
        } else {
            None
        };
        if undo.is_some_and(|plan| plan.attachment_stamp != attachment_stamp) {
            return Err(Error::ExternalChange);
        }
        let edits = Self::plan_edits(root, source, destination, filters, unsaved, undo, false)?;
        Ok(Self {
            source: source.to_owned(),
            destination: destination.to_owned(),
            edits,
            attachment_stamp,
        })
    }

    fn plan_edits(
        root: &Path,
        source: &Path,
        destination: &Path,
        filters: &IgnoreFilters,
        unsaved: &[Unsaved],
        undo: Option<&Self>,
        external: bool,
    ) -> Result<Vec<Edit>, Error> {
        if unsaved
            .iter()
            .any(|doc| doc.path.starts_with(source) || doc.path.starts_with(destination))
        {
            return Err(Error::ExternalChange);
        }
        let mut paths = MovePaths::new(root, source, destination);
        let mut documents = Vec::new();
        let (files, incomplete) = crate::vault::move_files(root, filters);
        if incomplete || (external && !files.iter().any(|p| p == destination)) {
            return Err(Error::UnreadableNote);
        }
        paths.covers = cover_keys(&files)?;
        for path in files {
            // For a move already performed by the provider, read the new file
            // but resolve references as they were before the path changed.
            let logical = if external && path == destination {
                source.to_owned()
            } else {
                path.clone()
            };
            let mut aliases = Vec::new();
            if reference_document(&path) {
                let text = crate::external_file::read(&path).map_err(|_| Error::UnreadableNote)?;
                if !crate::canvas::is_canvas(&path) {
                    aliases = crate::properties::frontmatter_aliases(&text);
                }
                if text.contains('[') || text.starts_with("---") || crate::canvas::is_canvas(&path)
                {
                    documents.push((logical.clone(), text));
                }
            }
            paths.index(&logical, &aliases);
        }

        // A dirty editor can add a new reference or remove one still on disk.
        // Neither version may be silently overwritten or saved by a move.
        for doc in unsaved {
            if doc.path.starts_with(root) && paths.rewrite(&doc.path, &doc.text)?.is_some() {
                return Err(Error::ExternalChange);
            }
        }

        let mut originals = HashMap::new();
        if let Some(undo) = undo {
            if undo.source != destination || undo.destination != source {
                return Err(Error::InvalidPath);
            }
            for edit in &undo.edits {
                originals.insert(&edit.next, edit);
            }
        }
        let mut edits = Vec::new();
        for (path, before) in documents {
            let after = if let Some(edit) = originals.remove(&path) {
                if before != edit.after {
                    return Err(Error::ExternalChange);
                }
                edit.before.clone()
            } else if let Some(text) = paths.rewrite(&path, &before)? {
                text
            } else {
                continue;
            };
            if unsaved.iter().any(|doc| doc.path == path) {
                return Err(Error::ExternalChange);
            }
            edits.push(Edit {
                next: paths.mapped(&path),
                path,
                before,
                after,
            });
        }
        if !originals.is_empty() {
            return Err(Error::ExternalChange);
        }
        Ok(edits)
    }

    /// Repair links only. The provider already owns the move, including on error.
    pub fn repair_external(
        root: &Path,
        moved: &crate::vault::ExternalMove,
        filters: &IgnoreFilters,
        unsaved: &[Unsaved],
    ) -> Result<Vec<PathBuf>, Error> {
        if !moved.from.starts_with(root) || !moved.to.starts_with(root) || !moved.current() {
            return Err(Error::ExternalChange);
        }
        let edits = Self::plan_edits(root, &moved.from, &moved.to, filters, unsaved, None, true)?;
        if !moved.current() {
            return Err(Error::ExternalChange);
        }
        Self::write_edits(root, &edits)?;
        Ok(edits.into_iter().map(|edit| edit.next).collect())
    }

    pub fn changed_files(&self) -> impl Iterator<Item = &Path> {
        self.edits.iter().map(|edit| edit.next.as_path())
    }

    pub fn apply(&self, root: &Path) -> Result<(), Error> {
        if self.attachment_stamp.is_some()
            && self.attachment_stamp != crate::vault::content_stamp(&self.source)
        {
            return Err(Error::ExternalChange);
        }
        // Check the complete write set before creating directories or moving.
        for edit in &self.edits {
            if fs::read(&edit.path).ok().as_deref() != Some(edit.before.as_bytes()) {
                return Err(Error::ExternalChange);
            }
        }
        note_composer::checked_vault_dir(
            root,
            self.destination.parent().ok_or(Error::InvalidPath)?,
        )?;
        crate::explorer::move_entry(root, &self.source, &self.destination)
            .map_err(|_| Error::TransactionFailed)?;
        if let Err(error) = Self::write_edits(root, &self.edits) {
            crate::explorer::move_entry(root, &self.destination, &self.source)
                .map_err(|_| Error::RecoveryConflict)?;
            return Err(error);
        }
        Ok(())
    }

    fn write_edits(root: &Path, edits: &[Edit]) -> Result<(), Error> {
        if edits.is_empty() {
            return Ok(());
        }
        let changes = edits
            .iter()
            .map(|edit| {
                (
                    edit.next.clone(),
                    Some(edit.before.as_bytes().to_vec()),
                    Some(edit.after.as_bytes().to_vec()),
                )
            })
            .collect::<Vec<_>>();
        // Composer stages the bytes, checks each baseline and rolls back partial writes.
        note_composer::edit_transaction(root, &changes)
    }
}

pub(crate) fn reference_document(path: &Path) -> bool {
    matches!(
        crate::file_preview::extension(path).as_str(),
        "md" | "markdown" | "canvas"
    )
}

pub(crate) fn cover_keys(files: &[PathBuf]) -> Result<HashSet<String>, Error> {
    let mut keys = HashSet::new();
    for path in files
        .iter()
        .filter(|p| crate::file_preview::extension(p) == "base")
    {
        let yaml = fs::read_to_string(path).map_err(|_| Error::UnreadableNote)?;
        serde_yaml::from_str::<serde_yaml::Value>(&yaml).map_err(|_| Error::InvalidFrontmatter)?;
        keys.extend(crate::bases::view_image_properties(&yaml));
    }
    Ok(keys)
}

#[derive(Default)]
pub(crate) struct Index {
    files: HashMap<String, Vec<PathBuf>>,
    names: HashMap<String, Vec<PathBuf>>,
    aliases: HashMap<String, Vec<PathBuf>>,
}

// Compare ordinary drive paths with canonical Windows vault roots without
// following symlinks or requiring the projected destination to exist.
fn absolute_cover<'a>(root: &Path, path: &'a Path) -> Option<&'a Path> {
    use crate::native_path::{desktop, local_absolute};
    if !local_absolute(path) {
        return None;
    }
    desktop(path).strip_prefix(desktop(root)).ok()
}

impl Index {
    pub(crate) fn add(&mut self, root: &Path, path: &Path, aliases: &[String]) {
        let relative = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let key = relative.to_lowercase();
        self.files
            .entry(key.clone())
            .or_default()
            .push(path.to_owned());
        let name = key.rsplit('/').next().unwrap();
        self.names
            .entry(name.strip_suffix(".md").unwrap_or(name).to_owned())
            .or_default()
            .push(path.to_owned());
        for alias in aliases {
            let matches = self.aliases.entry(alias.to_lowercase()).or_default();
            if !matches.contains(&path.to_owned()) {
                matches.push(path.to_owned());
            }
        }
    }

    pub(crate) fn resolve(&self, root: &Path, note: &Path, raw: &str, wiki: bool) -> &[PathBuf] {
        // Absolute covers identify one indexed file. Never fall back to a basename.
        if Path::new(raw).is_absolute() {
            return absolute_cover(root, Path::new(raw))
                .and_then(|path| {
                    self.file(
                        &path.to_string_lossy().replace('\\', "/").to_lowercase(),
                        false,
                    )
                })
                .unwrap_or_default();
        }
        let relative = is_relative_link_path(raw);
        let key = raw.to_lowercase();
        let pdf = wiki && key.ends_with(".pdf");
        if relative || !wiki || pdf {
            let Some(dir) = note.parent().and_then(|p| p.strip_prefix(root).ok()) else {
                return &[];
            };
            let mut local = PathBuf::new();
            for part in dir.join(&key).components() {
                match part {
                    Component::Normal(part) => local.push(part),
                    Component::CurDir => {}
                    Component::ParentDir if local.pop() => {}
                    _ => return &[],
                }
            }
            let local = local.to_string_lossy().replace('\\', "/").to_lowercase();
            if let Some(paths) = self.file(&local, wiki) {
                return paths;
            }
            if relative {
                return &[];
            }
        }
        if let Some(paths) = self.file(&key, wiki) {
            return paths;
        }
        if !wiki {
            return &[];
        }
        // Image embeds also try a document-relative path. PDF embeds
        // fall back to the filename even when a folder was supplied.
        if key.contains('/') && !pdf {
            return if crate::vault::is_image_file(Path::new(raw)) {
                self.resolve(root, note, raw, false)
            } else {
                &[]
            };
        }
        let name = if pdf {
            key.rsplit('/').next().unwrap()
        } else {
            key.strip_suffix(".md").unwrap_or(&key)
        };
        self.names
            .get(name)
            .or_else(|| self.aliases.get(name))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    fn file(&self, key: &str, wiki: bool) -> Option<&[PathBuf]> {
        self.files
            .get(key)
            .or_else(|| {
                if wiki && !key.ends_with(".md") {
                    self.files.get(&format!("{key}.md"))
                } else {
                    None
                }
            })
            .map(Vec::as_slice)
    }
}

struct MovePaths<'a> {
    root: &'a Path,
    source: &'a Path,
    destination: &'a Path,
    before: Index,
    after: Index,
    covers: HashSet<String>,
}

impl<'a> MovePaths<'a> {
    fn new(root: &'a Path, source: &'a Path, destination: &'a Path) -> Self {
        Self {
            root,
            source,
            destination,
            before: Index::default(),
            after: Index::default(),
            covers: HashSet::new(),
        }
    }

    fn mapped(&self, path: &Path) -> PathBuf {
        let mut next = path.to_owned();
        crate::explorer::repoint_path(&mut next, self.source, self.destination);
        next
    }

    fn index(&mut self, path: &Path, aliases: &[String]) {
        self.before.add(self.root, path, aliases);
        self.after.add(self.root, &self.mapped(path), aliases);
    }

    fn rewrite(&self, note: &Path, text: &str) -> Result<Option<String>, Error> {
        let next = self.mapped(note);
        let rewrite = |text: &str| self.markdown(note, &next, text);
        if crate::canvas::is_canvas(note) {
            let mut board =
                crate::canvas::CanvasDocument::parse(text).map_err(|_| Error::InvalidCanvas)?;
            if board.retarget_paths(
                self.source.strip_prefix(self.root).unwrap(),
                self.destination.strip_prefix(self.root).unwrap(),
                rewrite,
            )? {
                return board
                    .serialize()
                    .map(Some)
                    .map_err(|_| Error::InvalidCanvas);
            }
            Ok(None)
        } else {
            rewrite(text)
        }
    }

    fn markdown(&self, note: &Path, next: &Path, text: &str) -> Result<Option<String>, Error> {
        let mut edits = Vec::new();
        for link in markdown_targets(self.root, text, &self.covers)? {
            let old = link.resolve(&self.before, self.root, note);
            let Target {
                span,
                kind,
                path,
                wiki,
            } = link;
            let body = &text[span.clone()];
            // Explicit relative paths can also refer to a file in an
            // unindexed folder. Only the moving note itself needs checking.
            let unindexed;
            let target = match old {
                [target] => target,
                [] if note != next && is_relative_link_path(&path) => {
                    let dir = note.parent().ok_or(Error::InvalidPath)?;
                    let file = if wiki {
                        crate::vault::resolve_relative_file(Some(self.root), dir, &path)
                    } else {
                        crate::vault::markdown_target(Some(self.root), dir, body)
                    };
                    let Some(file) = file.filter(|f| f.starts_with(self.root)) else {
                        continue;
                    };
                    unindexed = file;
                    &unindexed
                }
                _ if old.iter().any(|p| p.starts_with(self.source)) => {
                    return Err(Error::AmbiguousLink)
                }
                _ => continue,
            };
            let mapped = self.mapped(target);
            if matches!(kind, LinkKind::FileUrl) {
                if &mapped != target {
                    edits.push((
                        span,
                        url::Url::from_file_path(mapped)
                            .map_err(|_| Error::InvalidPath)?
                            .to_string(),
                    ));
                }
                continue;
            }
            let resolves = |value: &str| {
                self.after.resolve(self.root, next, value, wiki) == std::slice::from_ref(&mapped)
            };
            // A PDF's basename fallback can still find a moved file through
            // a stale qualified path. Keep the explicit folder accurate.
            let moved_pdf = wiki
                && path.contains('/')
                && mapped != *target
                && crate::file_preview::extension(target) == "pdf";
            if !moved_pdf && resolves(&path) {
                continue;
            }
            // A bare wiki name may need qualification if this move introduces
            // a duplicate. Preserve aliases that still resolve, even on rename.
            let mut value = if Path::new(&path).is_absolute() {
                let original = Path::new(&path);
                let output = if crate::native_path::desktop(original) == original {
                    crate::native_path::desktop(&mapped)
                } else {
                    &mapped
                };
                output.to_str().ok_or(Error::InvalidPath)?.to_owned()
            } else if wiki && !is_relative_link_path(&path) {
                let full = mapped
                    .strip_prefix(self.root)
                    .map_err(|_| Error::InvalidPath)?
                    .to_string_lossy()
                    .replace('\\', "/");
                let full = if path.ends_with(".md") {
                    &full
                } else {
                    full.strip_suffix(".md").unwrap_or(&full)
                };
                let name = full.rsplit('/').next().unwrap();
                if !path.contains('/') && resolves(name) {
                    name.to_string()
                } else {
                    full.to_string()
                }
            } else {
                let relative = crate::vault::relative_link_path_from_dirs(
                    self.root,
                    next.parent().ok_or(Error::InvalidPath)?,
                    &mapped,
                    wiki && !path.ends_with(".md"),
                )
                .ok_or(Error::InvalidPath)?;
                if wiki || path.starts_with("./") {
                    relative
                } else {
                    relative.trim_start_matches("./").to_owned()
                }
            };
            if (!old.is_empty() && !resolves(&value))
                || (wiki && value.contains(['#', '|', '[', ']']))
            {
                return Err(Error::AmbiguousLink);
            }
            value = match kind {
                LinkKind::Markdown => encode_path(&value, body, text[..span.start].ends_with('<')),
                LinkKind::Quoted('\'') | LinkKind::Cover(Some('\'')) => value.replace('\'', "''"),
                LinkKind::Quoted(_) | LinkKind::Cover(Some(_)) => {
                    value.replace('\\', "\\\\").replace('"', "\\\"")
                }
                LinkKind::Cover(None)
                    if value.contains([',', '{', '}'])
                        || value
                            .strip_prefix(['-', '?'])
                            .is_some_and(|rest| rest.starts_with(char::is_whitespace))
                        || value.starts_with(['!', '&', '*', '%', '@', '\'', '"', '`']) =>
                {
                    format!("'{}'", value.replace('\'', "''"))
                }
                LinkKind::Wiki | LinkKind::Cover(None) => value,
                LinkKind::FileUrl => unreachable!(),
            };
            if value == body {
                continue;
            }
            edits.push((span, value));
        }
        if edits.is_empty() {
            Ok(None)
        } else {
            links::apply_edits(text, edits).map(Some)
        }
    }
}

// Keep the original escaping of path segments that survive a move. Encode
// reserved characters in new names without touching the query or fragment.
fn encode_path(path: &str, original: &str, wrapped: bool) -> String {
    let mut old = original.rsplit('/');
    let mut parts = Vec::new();
    for part in path.rsplit('/') {
        let original_part = old.next();
        if let Some(raw) = original_part {
            if percent_decode(&links::markdown_unescape(raw)) == part {
                parts.push(raw.to_string());
                continue;
            }
        }
        let escaped_unicode =
            original_part.is_some_and(|raw| raw.is_ascii() && !percent_decode(raw).is_ascii());
        let mut encoded = String::new();
        for ch in part.chars() {
            if matches!(ch, '%' | '#' | '?' | '<' | '>' | '\\')
                || (!wrapped && matches!(ch, ' ' | '(' | ')'))
                || (ch == ' ' && original.contains("%20"))
                || ch.is_control()
                || (escaped_unicode && !ch.is_ascii())
            {
                for byte in ch.to_string().as_bytes() {
                    encoded.push_str(&format!("%{byte:02X}"));
                }
            } else {
                encoded.push(ch);
            }
        }
        parts.push(encoded);
    }
    parts.reverse();
    parts.join("/")
}

#[derive(Clone, Copy)]
enum LinkKind {
    Markdown,
    Wiki,
    Quoted(char),
    Cover(Option<char>),
    FileUrl,
}

pub(crate) struct Target {
    pub span: Range<usize>,
    pub path: String,
    pub wiki: bool,
    kind: LinkKind,
}

impl Target {
    pub fn resolve<'a>(&self, index: &'a Index, root: &Path, note: &Path) -> &'a [PathBuf] {
        if matches!(self.kind, LinkKind::FileUrl) {
            index
                .file(&self.path.to_lowercase(), false)
                .unwrap_or_default()
        } else {
            index.resolve(root, note, &self.path, self.wiki)
        }
    }
}

pub(crate) fn markdown_targets(
    root: &Path,
    text: &str,
    covers: &HashSet<String>,
) -> Result<Vec<Target>, Error> {
    if !text.contains('[') && !text.starts_with("---") {
        return Ok(Vec::new());
    }
    let mut spans = Vec::new();
    // Rísta also accepts "..." as the YAML terminator, unlike Markdown.
    let body_start = crate::properties::frontmatter_span(text).map_or(0, |r| r.end);
    let body = &text[body_start..];
    link_spans(&note_composer::parse(body)?, body, &mut spans);
    if body_start > 0 {
        for (range, _) in &mut spans {
            range.start += body_start;
            range.end += body_start;
        }
        property_links(&text[..body_start], &mut spans);
        image_properties(&text[..body_start], covers, &mut spans)?;
    }
    let mut targets = Vec::new();
    for (span, mut kind) in spans {
        let wiki = !matches!(kind, LinkKind::Markdown);
        let raw = &text[span.clone()];
        let body = raw
            .split(if wiki {
                &['#', '|'][..]
            } else {
                &['#', '?'][..]
            })
            .next()
            .unwrap()
            .trim();
        // A Windows drive colon is meaningful only after decoding the YAML scalar.
        let cover = matches!(kind, LinkKind::Cover(_));
        if body.is_empty()
            || (body.starts_with(['/', '\\']) && !cover)
            || (body.contains(':') && !cover && (wiki || !body.starts_with("file:")))
        {
            continue;
        }
        let path = match kind {
            LinkKind::Markdown if body.starts_with("file:") => {
                let Some(file) = url::Url::parse(body)
                    .ok()
                    .and_then(|u| crate::native_path::vault_file(&u, root))
                else {
                    continue;
                };
                let Ok(relative) = file.strip_prefix(root) else {
                    continue;
                };
                kind = LinkKind::FileUrl;
                crate::native_path::portable(relative)
            }
            LinkKind::Markdown => percent_decode(&links::markdown_unescape(body)),
            LinkKind::Quoted(quote) | LinkKind::Cover(Some(quote)) => {
                serde_yaml::from_str::<String>(&format!("{quote}{body}{quote}"))
                    .map_err(|_| Error::InvalidFrontmatter)?
            }
            LinkKind::Wiki | LinkKind::Cover(None) => body.to_string(),
            LinkKind::FileUrl => unreachable!(),
        };
        if Path::new(&path).is_absolute() {
            if !cover || absolute_cover(root, Path::new(&path)).is_none() {
                continue;
            }
        } else if cover && path.contains(':') {
            continue;
        }
        let start = span.start + raw.len() - raw.trim_start().len();
        targets.push(Target {
            span: start..start + body.len(),
            kind,
            path,
            wiki,
        });
    }
    targets.sort_by_key(|t| t.span.start);
    Ok(targets)
}

// Verify the exact scalar by changing a scratch copy and parsing it again.
// This distinguishes a cover from identical prose, comments and other keys
// without serializing a user's YAML or guessing where a list item ends.
fn image_properties(
    yaml: &str,
    covers: &HashSet<String>,
    spans: &mut Vec<(Range<usize>, LinkKind)>,
) -> Result<(), Error> {
    let body = crate::properties::frontmatter_yaml(yaml).ok_or(Error::InvalidFrontmatter)?;
    let map: Option<serde_yaml::Mapping> =
        serde_yaml::from_str(&body).map_err(|_| Error::InvalidFrontmatter)?;
    for (key, value) in map.unwrap_or_default() {
        let Some(key) = key
            .as_str()
            .filter(|k| crate::vault::is_image_key(k, covers))
        else {
            continue;
        };
        let values = value
            .as_sequence()
            .map_or(std::slice::from_ref(&value), Vec::as_slice);
        for (i, value) in values.iter().enumerate() {
            let Some(raw) = value.as_str().map(str::trim) else {
                continue;
            };
            if raw.is_empty()
                || raw.contains("://")
                || raw.starts_with("[[")
                || raw.starts_with("![[")
            {
                continue;
            }
            let name = raw
                .strip_prefix("![](")
                .or_else(|| raw.strip_prefix("[]("))
                .and_then(|s| s.strip_suffix(')'))
                .unwrap_or(raw);
            if !crate::vault::is_image_file(Path::new(name.split('|').next().unwrap().trim())) {
                continue;
            }
            let encoded = [
                name.to_owned(),
                name.replace('\'', "''"),
                name.replace('\\', "\\\\").replace('"', "\\\""),
            ];
            let mut found = false;
            'candidate: for candidate in &encoded {
                for (at, _) in yaml.match_indices(candidate) {
                    let range = at..at + candidate.len();
                    let mut marked = yaml.to_string();
                    marked.replace_range(range.clone(), "rista-marker");
                    if !crate::properties::properties(&marked)
                        .into_iter()
                        .any(|(k, v)| {
                            k == key
                                && v.as_sequence()
                                    .map_or(std::slice::from_ref(&v), Vec::as_slice)
                                    .get(i)
                                    .and_then(|v| v.as_str())
                                    .is_some_and(|s| {
                                        s.trim() == raw.replacen(name, "rista-marker", 1)
                                    })
                        })
                    {
                        continue;
                    }
                    let start = at.saturating_sub(raw.find(name).unwrap());
                    let quote = yaml[..start]
                        .trim_end()
                        .chars()
                        .next_back()
                        .filter(|c| matches!(c, '\'' | '"'));
                    spans.push((range, LinkKind::Cover(quote)));
                    found = true;
                    break 'candidate;
                }
            }
            if !found {
                return Err(Error::InvalidFrontmatter);
            }
        }
    }
    Ok(())
}

// Only accept openers in a text node, never code, math, or a URL. The label
// can include emphasis and other nodes before the closing brackets.
pub(crate) fn wiki_ranges(
    text: &str,
    openers: Range<usize>,
) -> impl Iterator<Item = Range<usize>> + '_ {
    text[openers.clone()]
        .match_indices("[[")
        .filter_map(move |(offset, _)| {
            let at = openers.start + offset;
            let slashes = text[..at].bytes().rev().take_while(|&b| b == b'\\').count();
            if slashes % 2 == 1 {
                return None;
            }
            let start = at + 2;
            let end = start
                + text.as_bytes()[start..].windows(2).position(|pair| {
                    pair == b"]]" || pair == b"[[" || matches!(pair[0], b'\n' | b'\r')
                })?;
            text[end..].starts_with("]]").then_some(start..end)
        })
}

// Tag each candidate in a scratch copy so the YAML parser can distinguish
// scalar links from comments or prose. Only patch bytes in the original.
fn property_links(yaml: &str, spans: &mut Vec<(Range<usize>, LinkKind)>) {
    let mut marked = String::new();
    let mut ranges = Vec::new();
    let mut cursor = 0;
    for range in wiki_ranges(yaml, 0..yaml.len()) {
        marked.push_str(&yaml[cursor..range.start]);
        marked.push_str(&ranges.len().to_string());
        cursor = range.end;
        ranges.push(Some(range));
    }
    if ranges.is_empty() {
        return;
    }
    marked.push_str(&yaml[cursor..]);
    for (_, value) in crate::properties::properties(&marked) {
        let items = value
            .as_sequence()
            .map_or(std::slice::from_ref(&value), Vec::as_slice);
        for item in items {
            let Some(index) = item.as_str().and_then(|s| {
                let s = s.trim();
                s.strip_prefix('!')
                    .unwrap_or(s)
                    .strip_prefix("[[")?
                    .strip_suffix("]]")?
                    .parse::<usize>()
                    .ok()
            }) else {
                continue;
            };
            if let Some(range) = ranges.get_mut(index).and_then(Option::take) {
                let quote = yaml[..range.start - 2]
                    .trim_end_matches('!')
                    .trim_end()
                    .chars()
                    .next_back();
                let kind = match quote {
                    Some(c @ ('\'' | '"')) => LinkKind::Quoted(c),
                    _ => LinkKind::Wiki,
                };
                spans.push((range, kind));
            }
        }
    }
}

fn link_spans(node: &Node, text: &str, spans: &mut Vec<(Range<usize>, LinkKind)>) {
    if let Some(position) = node.position() {
        let start = position.start.offset;
        let end = position.end.offset;
        match node {
            Node::Link(_) | Node::Image(_) | Node::Definition(_) => {
                if let Some(range) =
                    links::destination_range(text, start..end, matches!(node, Node::Definition(_)))
                {
                    spans.push((range, LinkKind::Markdown));
                }
            }
            Node::Text(_) => {
                spans.extend(wiki_ranges(text, start..end).map(|r| (r, LinkKind::Wiki)))
            }
            _ => {}
        }
    }
    for child in node.children().into_iter().flatten() {
        link_spans(child, text, spans);
    }
}

#[cfg(test)]
pub(crate) fn rewrite_fixture(
    text: &str,
    source: &Path,
    destination: &Path,
    from: &Path,
    to: &Path,
) -> Result<Option<String>, Error> {
    let mut paths = MovePaths::new(Path::new(""), source, destination);
    for path in [
        "folder/a b.md",
        "folder/note.md",
        "folder/sub/note.md",
        "moved/sub/note.md",
        "other.md",
    ] {
        if !Path::new(path).starts_with(destination) {
            paths.index(Path::new(path), &[]);
        }
    }
    paths.markdown(from, to, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "rista-move-links-{}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&path).unwrap();
            Self(path.canonicalize().unwrap())
        }

        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).unwrap()
        }

        fn plan(&self, from: &str, to: &str, unsaved: &[Unsaved]) -> Result<MovePlan, Error> {
            MovePlan::prepare(
                &self.0,
                &self.0.join(from),
                &self.0.join(to),
                &Default::default(),
                unsaved,
                None,
            )
        }

        fn undo(&self, plan: &MovePlan) -> Result<(), Error> {
            MovePlan::prepare(
                &self.0,
                &plan.destination,
                &plan.source,
                &Default::default(),
                &[],
                Some(plan),
            )?
            .apply(&self.0)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn attachment_pdf_moves_keep_explicit_paths_even_when_basename_would_resolve() {
        let f = Fixture::new();
        f.write("docs/guide.pdf", "pdf");
        let note = "![[docs/guide.pdf#page=5]] [PDF](../docs/guide.pdf)";
        let board = r##"{"nodes":[{"id":"pdf","type":"file","file":"./docs/guide.pdf#page=2","x":0,"y":0,"width":20,"height":20}]}"##;
        f.write("notes/view.md", note);
        f.write("map.canvas", board);
        let plan = f.plan("docs/guide.pdf", "papers/guide.pdf", &[]).unwrap();
        plan.apply(&f.0).unwrap();
        assert_eq!(f.read("notes/view.md"), note.replace("docs/", "papers/"));
        assert!(f.read("map.canvas").contains("papers/guide.pdf#page=2"));
        f.undo(&plan).unwrap();
        assert_eq!(f.read("map.canvas"), board);
        assert_eq!(f.read("notes/view.md"), note);
    }

    #[test]
    fn attachment_inventory_survives_move_undo_external_edit_and_rescan() {
        use crate::attachments::{scan, Usage};
        let f = Fixture::new();
        let photo = f.write("assets/Coast map.png", "image");
        f.write("other/Coast map.png", "other");
        f.write("docs/Guide.pdf", &"x".repeat(2048));
        f.write("spare.mov", "unused");
        let url = url::Url::from_file_path(&photo).unwrap();
        let body = format!("# Trip\n\n![coast](../assets/Coast%20map.png)\n![[assets/Coast map.png|100]]\n[guide](../docs/Guide.pdf#page=2)\n[local]({url})\n");
        f.write("notes/trip.md", &body);
        f.write(
            "notes/cover.markdown",
            "---\ncover: ../assets/Coast map.png\n---\n",
        );
        f.write(
            "notes/index.md",
            "![[Guide.pdf#page=3&height=400]]\n`![[spare.mov]]`",
        );
        let board = r##"{"nodes":[
            {"id":"photo","type":"file","file":"assets/Coast map.png","x":0,"y":0,"width":20,"height":20},
            {"id":"pdf","type":"text","text":"![[docs/Guide.pdf#page=5]]","x":0,"y":0,"width":20,"height":20},
            {"id":"group","type":"group","background":"other/Coast map.png","x":0,"y":0,"width":20,"height":20}
        ]}"##;
        f.write("notes/board.canvas", board);
        let get = |name: &str| {
            let inventory = scan(&f.0, &Default::default());
            assert!(!inventory.incomplete);
            assert_eq!(inventory.files.len(), 4);
            assert!(inventory.files[0].matches(&f.0, "docs type:pdf >1kb <0.1mb"));
            assert!(!inventory.files[0].matches(&f.0, "type:image"));
            assert!(!inventory.files[0].matches(&f.0, ">2kb"));
            inventory
                .files
                .into_iter()
                .find(|a| a.path == f.0.join(name))
                .unwrap()
        };
        let image = get("assets/Coast map.png");
        assert_eq!(image.usage(), Usage::Used);
        assert!(image.matches(&f.0, "type:image coast map"));
        assert_eq!(image.references.len(), 3);
        assert_eq!(image.references[0].card.as_deref(), Some("photo"));
        assert_eq!(image.references[1].line, 2);
        assert_eq!(image.references[2].line, 3);
        assert_eq!(
            get("other/Coast map.png").references[0].card.as_deref(),
            Some("group")
        );
        assert_eq!(get("docs/Guide.pdf").references.len(), 3);
        assert_eq!(get("spare.mov").usage(), Usage::Unused);
        let plan = f
            .plan("assets/Coast map.png", "moved/New map.png", &[])
            .unwrap();
        assert_eq!(plan.changed_files().count(), 3);
        assert!(photo.is_file());
        plan.apply(&f.0).unwrap();
        assert_eq!(get("moved/New map.png").references.len(), 3);
        assert!(f.read("notes/trip.md").contains("/moved/New%20map.png)"));
        f.undo(&plan).unwrap();
        assert_eq!(f.read("notes/trip.md"), body);
        assert_eq!(f.read("notes/board.canvas"), board);
        assert_eq!(get("assets/Coast map.png").references.len(), 3);
        f.write("notes/index.md", "![[spare.mov]]");
        assert_eq!(get("spare.mov").usage(), Usage::Used);
        assert_eq!(get("docs/Guide.pdf").references.len(), 2);
    }

    #[test]
    fn attachment_ambiguity_and_scan_failures_never_become_unused() {
        use crate::attachments::{scan, Usage};
        let f = Fixture::new();
        f.write("a/pic.png", "a");
        f.write("b/pic.png", "b");
        f.write("other.png", "other");
        f.write("spare.jpg", "unused");
        f.write("note.md", "![[pic.png]] ![[other.png]]");
        let status = |name: &str| {
            scan(&f.0, &Default::default())
                .files
                .into_iter()
                .find(|a| a.path == f.0.join(name))
                .unwrap()
                .usage()
        };
        for file in ["a/pic.png", "b/pic.png"] {
            assert_eq!(status(file), Usage::Unknown);
            assert_eq!(
                f.plan(file, "new.png", &[]).unwrap_err(),
                Error::AmbiguousLink
            );
        }
        assert_eq!(status("spare.jpg"), Usage::Unused);
        f.write("bad.canvas", "{");
        assert_eq!(status("spare.jpg"), Usage::Unknown);
        assert_eq!(status("other.png"), Usage::Used);
        f.write("bad.canvas", r#"{"nodes":[]}"#);
        f.write("bad.md", "---\ncover: [\n---");
        assert_eq!(status("spare.jpg"), Usage::Unknown);
        fs::write(f.0.join("bad.md"), [0xff]).unwrap();
        assert_eq!(status("spare.jpg"), Usage::Unknown);
        assert_eq!(
            f.plan("spare.jpg", "ok.jpg", &[]).unwrap_err(),
            Error::UnreadableNote
        );
    }

    #[test]
    fn attachment_move_guards_review_destination_and_undo() {
        let f = Fixture::new();
        let path = f.write("images/pic.png", "image");
        let filters = IgnoreFilters::default();
        for invalid in [
            "",
            "../outside.png",
            "/abs.png",
            "test//file.png",
            ".rista/t.png",
            "test/.hidden/t.png",
            "target/test.png",
            "photo.md",
            "a#b.png",
        ] {
            assert_eq!(
                crate::attachments::destination(&f.0, &path, invalid, &filters),
                Err(Error::InvalidPath)
            );
        }
        assert_eq!(
            crate::attachments::destination(&f.0, &path, "pic.png", &filters),
            Ok(f.0.join("pic.png"))
        );
        f.write("occupied.png", "keep");
        assert_eq!(
            f.plan("images/pic.png", "occupied.png", &[]).unwrap_err(),
            Error::DestinationExists
        );
        let plan = f.plan("images/pic.png", "new.png", &[]).unwrap();
        f.write("ref.md", "![[images/pic.png]]");
        let revised = f.plan("images/pic.png", "new.png", &[]).unwrap();
        assert_ne!(plan, revised);
        f.write("images/pic.png", "changed data");
        assert_eq!(revised.apply(&f.0), Err(Error::ExternalChange));
        let plan = f.plan("images/pic.png", "new.png", &[]).unwrap();
        plan.apply(&f.0).unwrap();
        f.write("new.png", "different");
        assert_eq!(f.undo(&plan), Err(Error::ExternalChange));
        assert_eq!(f.read("new.png"), "different");
        assert_eq!(f.read("occupied.png"), "keep");
    }

    #[test]
    fn attachment_cover_yaml_indicators_stay_scalar_after_a_move() {
        use crate::attachments::{scan, Usage};
        for name in ["- it's.png", "? foo.png", "@ foo.png"] {
            let f = Fixture::new();
            f.write("photo.png", "image");
            let original = "---\r\ncover: photo.png # keep\r\n---\r\n";
            f.write("note.md", original);
            let plan = f.plan("photo.png", name, &[]).unwrap();
            let note = &plan.edits[0].after;
            let yaml = crate::properties::frontmatter_yaml(note).unwrap();
            let parsed: serde_yaml::Mapping = serde_yaml::from_str(&yaml).unwrap();
            assert_eq!(parsed["cover"].as_str(), Some(name));
            assert!(note.contains(" # keep\r\n"));
            // Windows cannot create the '?' filename, but its YAML must still round-trip.
            if cfg!(windows) && name.starts_with('?') {
                continue;
            }
            plan.apply(&f.0).unwrap();
            assert_eq!(f.read("note.md"), *note);
            assert_eq!(
                scan(&f.0, &Default::default()).files[0].usage(),
                Usage::Used
            );
            f.undo(&plan).unwrap();
            assert_eq!(f.read("note.md"), original);
        }
    }

    #[test]
    fn attachment_cover_absolute_paths_stay_in_the_vault_and_undo_exactly() {
        use crate::attachments::scan;
        let f = Fixture::new();
        let photo = f.write("assets/old.png", "image");
        f.write("other/old.png", "other");
        let outside = format!("{}-sibling/assets/old.png", f.0.display());
        let note = |image: &Path| {
            let quoted = image.display().to_string().replace('\'', "''");
            format!(
                "---\ncover: {} # keep\nbanner: '{quoted}'\n---\n",
                crate::native_path::desktop(image).display()
            )
        };
        let original = note(&photo);
        let album = f.write("notes/album.md", &original);
        let external = format!("---\nicon: {outside}\n---\n![external]({outside})\n");
        f.write("outside.md", &external);
        let check = |path: &Path| {
            let inventory = scan(&f.0, &Default::default());
            assert!(!inventory.incomplete);
            assert_eq!(f.read("outside.md"), external);
            for image in &inventory.files {
                // The inventory lists the first matching line in each referring note.
                if image.path == path {
                    assert_eq!(image.references.len(), 1);
                    assert_eq!(image.references[0].note, album);
                    assert_eq!(image.references[0].line, 2);
                } else {
                    assert!(image.references.is_empty());
                }
            }
            assert!(inventory.files.iter().any(|image| image.path == path));
        };
        check(&photo);
        let plan = f
            .plan("assets/old.png", "media/June's trip.png", &[])
            .unwrap();
        plan.apply(&f.0).unwrap();
        let moved = f.0.join("media/June's trip.png");
        assert_eq!(f.read("notes/album.md"), note(&moved));
        check(&moved);
        f.undo(&plan).unwrap();
        assert_eq!(f.read("notes/album.md"), original);
        check(&photo);
    }

    #[test]
    fn attachment_cover_move_updates_only_the_image_property_and_undo_restores_bytes() {
        let f = Fixture::new();
        f.write("assets/photo.png", "image");
        f.write(
            "cards.base",
            "views:\n  - type: cards\n    name: Gallery\n    image: note.hero\n",
        );
        let before = "---\r\ntitle: assets/photo.png\r\ncover: assets/photo.png # keep\r\nhero: ['assets/photo.png']\r\n---\r\n";
        f.write("notes/album.md", before);
        let plan = f.plan("assets/photo.png", "archive/map.png", &[]).unwrap();
        plan.apply(&f.0).unwrap();
        assert_eq!(f.read("notes/album.md"), "---\r\ntitle: assets/photo.png\r\ncover: archive/map.png # keep\r\nhero: ['archive/map.png']\r\n---\r\n");
        f.undo(&plan).unwrap();
        assert_eq!(f.read("notes/album.md"), before);
    }

    #[test]
    fn vault_move_escaping_keeps_encoded_segments_and_reserved_characters() {
        assert_eq!(
            encode_path("New/Øya #1.md", "Old/%C3%85%20one.md", false),
            "New/%C3%98ya%20%231.md"
        );
        assert_eq!(
            encode_path("New/Å 100%.md", "Old/Å 100%25.md", true),
            "New/Å 100%25.md"
        );
    }

    #[test]
    fn nested_folder_preserves_markdown_canvas_and_attachment_identity() {
        let f = Fixture::new();
        let before = concat!(
            "[[Old/sub/Light#^id|keeper]] ![[Old/sub/map.png|240]]\n",
            "[map](Old/sub/map.png?size=2#overview \"Map\")\n",
            "\n[note]: <Old/sub/Light.md#Part> \"title\"\n",
            "[external](https://example.org/Old/sub/Light.md)\n",
            "`[[Old/sub/Light]]` `[link](Old/sub/Light.md)`\n",
            "~~~\n![[Old/sub/map.png]]\n~~~\n",
            "[[Older/sub/Light]] [[Lighthouse]]\n"
        );
        f.write("index.md", before);
        let local = "---\naliases: [Lighthouse]\n---\n![map](map.png) [[./Light#H]] [[../../Outside]] [out](../../Outside.md) ![[Old/sub/map.png]]";
        f.write("Old/sub/Light.md", local);
        f.write("Old/sub/map.png", "binary");
        f.write("Outside.md", "");
        f.write("Older/sub/Light.md", "");
        let board = r##"{
          "nodes":[{"id":"card","type":"file","x":0,"y":0,"width":100,"height":100,"file":"Old/sub/Light.md#^id","extra":"Old/sub/Light.md"},
          {"id":"image","type":"group","x":0,"y":0,"width":200,"height":200,"background":"Old/sub/map.png"},
          {"id":"note","type":"text","x":0,"y":0,"width":100,"height":100,"text":"[[../Outside]] [map](sub/map.png) [[Old/sub/Light]]"}],
          "edges":[], "future":123456789012345678901234567890
        }"##;
        f.write("Old/board.canvas", board);
        let plan = f.plan("Old", "Archive/New", &[]).unwrap();
        plan.apply(&f.0).unwrap();
        assert_eq!(
            f.read("index.md"),
            before.replacen("Old/sub/", "Archive/New/sub/", 4)
        );
        assert_eq!(
            f.read("Archive/New/sub/Light.md"),
            local
                .replace("../../Outside", "../../../Outside")
                .replace("Old/sub/", "Archive/New/sub/")
        );
        let updated: serde_json::Value =
            serde_json::from_str(&f.read("Archive/New/board.canvas")).unwrap();
        assert_eq!(updated["nodes"][0]["file"], "Archive/New/sub/Light.md#^id");
        assert_eq!(updated["nodes"][0]["extra"], "Old/sub/Light.md");
        assert_eq!(updated["nodes"][1]["background"], "Archive/New/sub/map.png");
        assert_eq!(
            updated["nodes"][2]["text"],
            "[[../../Outside]] [map](sub/map.png) [[Archive/New/sub/Light]]"
        );
        assert_eq!(
            updated["future"].to_string(),
            "123456789012345678901234567890"
        );
        f.undo(&plan).unwrap();
        assert_eq!(f.read("index.md"), before);
        assert_eq!(f.read("Old/board.canvas"), board);
        assert_eq!(f.read("Old/sub/Light.md"), local);
    }

    #[test]
    fn ambiguous_bare_name_stops_before_writing_but_qualified_moves_work() {
        let f = Fixture::new();
        f.write("A/Twin.md", "one");
        f.write("B/Twin.md", "two");
        f.write("links.md", "[[Twin]] [[A/Twin]]");
        assert_eq!(
            f.plan("A/Twin.md", "C/Twin.md", &[]).unwrap_err(),
            Error::AmbiguousLink
        );
        assert_eq!(f.read("A/Twin.md"), "one");
        assert!(!f.0.join("C").exists());
        f.write("links.md", "[[A/Twin]] [[B/Twin]] [x](A/Twin.md)");
        f.plan("A/Twin.md", "C/Twin.md", &[])
            .unwrap()
            .apply(&f.0)
            .unwrap();
        assert_eq!(f.read("links.md"), "[[C/Twin]] [[B/Twin]] [x](C/Twin.md)");
    }

    #[test]
    fn rename_qualifies_new_collisions_and_preserves_aliases_escapes_and_titles() {
        let f = Fixture::new();
        f.write("Inbox/Å old.md", "---\naliases: [Beacon]\n---\n");
        f.write("Other/New note.md", "");
        let before = "[[Beacon]] [[Å old|alias]] [[New note]] [map](Inbox/%C3%85%20old.md#^block \"Label\")\n\n[ref]: <Inbox/Å old.md#H> 'title'\n";
        f.write("ref.md", before);
        let plan = f.plan("Inbox/Å old.md", "Inbox/New note.md", &[]).unwrap();
        plan.apply(&f.0).unwrap();
        assert_eq!(f.read("ref.md"), "[[Beacon]] [[Inbox/New note|alias]] [[Other/New note]] [map](Inbox/New%20note.md#^block \"Label\")\n\n[ref]: <Inbox/New note.md#H> 'title'\n");
        f.undo(&plan).unwrap();
        assert_eq!(f.read("ref.md"), before);
    }

    #[test]
    fn rename_updates_wikilinks_in_frontmatter_and_restores_original_yaml() {
        let f = Fixture::new();
        f.write("Old.md", "");
        f.write("assets/photo.png", "binary");
        let before = concat!(
            "---\r\n",
            "related: \"[[Old]]\" # [[Old]]\r\n",
            "notes: ['[[Old#Part|Øya]]', '[[Other]]']\r\n",
            "banner: '![[assets/photo.png|240]]'\r\n",
            "description: 'Type [[Old]] here'\r\n",
            "---\r\nBody\r\n"
        );
        f.write("index.md", before);
        let note = f.plan("Old.md", "New.md", &[]).unwrap();
        note.apply(&f.0).unwrap();
        let renamed = before
            .replacen("[[Old]]", "[[New]]", 1)
            .replace("[[Old#", "[[New#");
        assert_eq!(f.read("index.md"), renamed);
        let banner = f.plan("assets/photo.png", "media/image.png", &[]).unwrap();
        banner.apply(&f.0).unwrap();
        assert_eq!(
            f.read("index.md"),
            renamed.replace("assets/photo.png", "media/image.png")
        );
        f.undo(&banner).unwrap();
        f.undo(&note).unwrap();
        assert_eq!(f.read("index.md"), before);
    }

    #[test]
    fn rename_escapes_both_yaml_quote_styles_and_checks_dirty_properties() {
        let f = Fixture::new();
        f.write("O'Brien.md", "");
        let before = "---\na: '[[O''Brien]]'\nb: \"[[O'Brien]]\"\n...\n[[O'Brien]]\n";
        f.write("index.md", before);
        let target = "Anna's \"House\".md";
        let dirty = Unsaved {
            path: f.write("draft.md", "No links yet"),
            text: "---\nrelated: '[[O''Brien]]'\n...\n".into(),
        };
        assert_eq!(
            f.plan("O'Brien.md", target, &[dirty]).unwrap_err(),
            Error::ExternalChange
        );
        let plan = f.plan("O'Brien.md", target, &[]).unwrap();
        assert_eq!(
            plan.edits[0].after,
            "---\na: '[[Anna''s \"House\"]]'\nb: \"[[Anna's \\\"House\\\"]]\"\n...\n[[Anna's \"House\"]]\n"
        );
        // Exercise the transaction with a legal filename after checking both
        // quote styles above. Windows forbids literal double quotes in names.
        let plan = if cfg!(windows) {
            f.plan("O'Brien.md", "Anna's House.md", &[]).unwrap()
        } else {
            plan
        };
        plan.apply(&f.0).unwrap();
        assert_eq!(f.read("index.md"), plan.edits[0].after);
        f.undo(&plan).unwrap();
        assert_eq!(f.read("index.md"), before);
    }

    #[test]
    fn rename_updates_wikilinks_across_inline_formatting_but_skips_literals() {
        let f = Fixture::new();
        f.write("Old.md", "");
        let before = concat!(
            "[[Old|*label*]] and ![[Old#Part|**Øya**]] and [[Old]]\n",
            "\\[[Old|*escaped*]] `[[Old|*code*]]` $[[Old]]$\n",
            "```\n[[Old|*example*]]\n```\n",
            "<!-- [[Old|*hidden*]] -->\n"
        );
        f.write("index.md", before);
        let plan = f.plan("Old.md", "New.md", &[]).unwrap();
        plan.apply(&f.0).unwrap();
        assert_eq!(f.read("index.md"), before.replacen("[[Old", "[[New", 3));
        f.undo(&plan).unwrap();
        assert_eq!(f.read("index.md"), before);
    }

    #[test]
    fn dirty_source_incoming_and_unsaved_only_links_are_guarded() {
        let f = Fixture::new();
        let note = f.write("Inbox/Note.md", "original");
        let links = f.write("links.md", "[[Inbox/Note]]");
        let unrelated = f.write("other.md", "text");
        for (path, text) in [
            (note, "unsaved"),
            (links, "removed in editor"),
            (unrelated.clone(), "[[Inbox/Note]]"),
        ] {
            assert_eq!(
                f.plan(
                    "Inbox/Note.md",
                    "New/Note.md",
                    &[Unsaved {
                        path,
                        text: text.into()
                    }]
                )
                .unwrap_err(),
                Error::ExternalChange
            );
        }
        assert!(f
            .plan(
                "Inbox/Note.md",
                "New/Note.md",
                &[Unsaved {
                    path: unrelated,
                    text: "unrelated".into()
                }]
            )
            .is_ok());
        assert_eq!(f.read("Inbox/Note.md"), "original");
        assert_eq!(f.read("links.md"), "[[Inbox/Note]]");
    }

    #[test]
    fn external_edit_before_apply_or_undo_is_never_overwritten() {
        let f = Fixture::new();
        f.write("A.md", "original");
        f.write("links.md", "[[A]]");
        let plan = f.plan("A.md", "B.md", &[]).unwrap();
        f.write("links.md", "[[X]]");
        assert_eq!(plan.apply(&f.0), Err(Error::ExternalChange));
        assert_eq!(f.read("A.md"), "original");
        f.write("links.md", "[[A]]");
        plan.apply(&f.0).unwrap();
        f.write("links.md", "[[Y]]");
        assert_eq!(f.undo(&plan), Err(Error::ExternalChange));
        assert_eq!(f.read("B.md"), "original");
        assert_eq!(f.read("links.md"), "[[Y]]");
        f.write("A.md", "occupied");
        assert_eq!(f.undo(&plan), Err(Error::DestinationExists));
        assert_eq!(f.read("A.md"), "occupied");
    }

    #[cfg(unix)]
    #[test]
    fn second_write_failure_rolls_back_the_first_and_preserves_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let f = Fixture::new();
        f.write("A.md", "original");
        let first = f.write("a-link.md", "[[A]]");
        let second = f.write("b-link.md", "[target](A.md)");
        fs::set_permissions(&first, fs::Permissions::from_mode(0o600)).unwrap();
        fs::set_permissions(&second, fs::Permissions::from_mode(0o400)).unwrap();
        let plan = f.plan("A.md", "B.md", &[]).unwrap();
        assert_eq!(plan.apply(&f.0), Err(Error::TransactionFailed));
        assert_eq!(f.read("A.md"), "original");
        assert!(!f.0.join("B.md").exists());
        assert_eq!(f.read("a-link.md"), "[[A]]");
        assert_eq!(f.read("b-link.md"), "[target](A.md)");
        assert_eq!(
            fs::metadata(first).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(note_composer::recover_pending_transactions(&f.0), Ok(0));
    }

    #[test]
    fn moving_an_attachment_rebases_local_links_and_leaves_unrelated_paths_alone() {
        let f = Fixture::new();
        f.write("assets/Coast map.png", "image");
        f.write("docs/assets/Coast map.png", "other image");
        let before = concat!(
            "![same](assets/Coast%20map.png) ![other](../assets/Coast%20map.png#part)\n",
            "![[../assets/Coast map.png|160]] ![[assets/Coast map.png]]\n",
            "![remote](https://example.org/assets/Coast%20map.png)\n"
        );
        f.write("docs/plan.md", before);
        let plan = f
            .plan("assets/Coast map.png", "Images/Map #1.png", &[])
            .unwrap_err();
        assert_eq!(plan, Error::AmbiguousLink);
        let plan = f
            .plan("assets/Coast map.png", "Images/Map 1.png", &[])
            .unwrap();
        plan.apply(&f.0).unwrap();
        assert_eq!(
            f.read("docs/plan.md"),
            concat!(
                "![same](assets/Coast%20map.png) ![other](../Images/Map%201.png#part)\n",
                "![[../Images/Map 1.png|160]] ![[Images/Map 1.png]]\n",
                "![remote](https://example.org/assets/Coast%20map.png)\n"
            )
        );
        f.undo(&plan).unwrap();
        assert_eq!(f.read("docs/plan.md"), before);
    }

    #[test]
    fn failed_write_restores_the_original_location_and_all_references() {
        let f = Fixture::new();
        f.write("A.md", "original");
        f.write("a-link.md", "[[A]]");
        f.write("b-link.md", "[target](A.md)");
        let plan = f.plan("A.md", "B.md", &[]).unwrap();
        f.write(".rista/composer", "cannot create staging directory");
        assert!(plan.apply(&f.0).is_err());
        assert_eq!(f.read("A.md"), "original");
        assert!(!f.0.join("B.md").exists());
        assert_eq!(f.read("a-link.md"), "[[A]]");
        assert_eq!(f.read("b-link.md"), "[target](A.md)");
    }
}
