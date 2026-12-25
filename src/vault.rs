//! Vault: an opened folder. Owns the file tree, the flattened note index,
//! and the filesystem watcher that keeps both honest.

#[path = "external_move.rs"]
mod external_move;
pub(crate) use external_move::ExternalMove;

use gpui_kit::component::tree::{TreeEvent, TreeItem, TreeState};
use gpui_kit::*;
use notify::{RecursiveMode, Watcher};
use regex::{Regex, RegexBuilder};

use crate::settings::{LinkFormat, TreeSort};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

pub(crate) const SKIP_DIRS: &[&str] = &[".git", "node_modules", "target", "dist", ".build"];

/// Emitted after a filesystem burst settles — the tree was already refreshed.
pub enum VaultEvent {
    TreeExpansion,
    Moved(Vec<ExternalMove>),
    /// The file index was refreshed. `changed` carries the watcher's
    /// paths for incremental refreshes; `None` means a full rebuild, so
    /// consumers should treat every path as changed.
    Files {
        changed: Option<Vec<PathBuf>>,
    },
    /// Star/unstar flipped — `.base` `file.starred` rows recompute.
    Starred,
}

impl EventEmitter<VaultEvent> for Vault {}

pub struct Vault {
    pub root: Option<PathBuf>,
    pub tree: Entity<TreeState>,
    /// Flattened list of every `.md`, `.base`, and `.canvas` file in the vault,
    /// sorted.
    pub notes: Vec<PathBuf>,
    /// Image files indexed by lowercase file name — the reference editor resolves
    /// `![[name.png]]` vault-wide, so basename is the key.
    /// Shared behind one `Rc`: resolvers handed out to documents stay live
    /// and see files added later (paste/drop, watcher refreshes).
    pub images: Rc<RefCell<std::collections::HashMap<String, PathBuf>>>,
    attachments: Rc<RefCell<std::collections::HashMap<String, PathBuf>>>,
    /// `(tag, note_count)` pairs, rebuilt with the index — completions read
    /// this snapshot instead of re-parsing every note per keystroke.
    pub tags: Vec<(String, usize)>,
    /// Open `- [ ]` checkboxes vault-wide — the sidebar Tasks index.
    /// Rebuilt with the note index.
    pub tasks: Vec<crate::properties::VaultTask>,
    /// Per-key controls and value suggestions inferred from frontmatter —
    /// the properties dialog reads this instead of scanning notes per open.
    pub property_schema: crate::properties::PropertySchema,
    search_paths: Arc<Vec<PathBuf>>,
    /// Lowercase `aliases:` frontmatter values → the note declaring them,
    /// so `[[Alias]]` resolves. Rebuilt with the index.
    pub aliases: std::collections::HashMap<String, PathBuf>,
    /// `folder/note` (extensionless, lowercase) → note — the full-path
    /// branch of wikilink resolution without a linear scan.
    by_rel: std::collections::HashMap<String, PathBuf>,
    /// Lowercase file stem → note — basename resolution. First note wins
    /// on duplicates, matching the old `.find()` scan order.
    by_stem: std::collections::HashMap<String, PathBuf>,
    stem_counts: std::collections::HashMap<String, usize>,
    /// Parsed per-note content, keyed by stamp — a refresh re-reads only
    /// files whose stamp (mtime + size) changed. Feeds the tag, task,
    /// alias, and backlink indexes without touching disk.
    content_cache: std::collections::HashMap<PathBuf, (ContentStamp, NoteContent)>,
    /// Every indexed path — notes, images, attachments — for deciding
    /// whether a watcher event can refresh incrementally or needs a
    /// full rebuild.
    known_paths: std::collections::HashSet<PathBuf>,
    /// Bumped whenever the index content is rebuilt — cached derived
    /// views key off it.
    index_epoch: u64,
    /// Starred notes (absolute path strings) — mirrors
    /// `Settings::starred` so `.base` `file.starred` can read it
    /// without touching the workspace borrow.
    pub starred: std::collections::BTreeSet<String>,
    watcher: Option<notify::RecommendedWatcher>,
    watcher_task: Option<Task<()>>,
    identities: external_move::Files,
    missing: external_move::Files,
    pending_events: usize,
    /// Folder ids the user expanded — reapplied to rebuilt trees so
    /// watcher refreshes don't collapse the sidebar.
    expanded: std::collections::BTreeSet<String>,
    all_items: Vec<TreeItem>,
    pub explorer_query: String,
    pub explorer_filter: crate::explorer::FileFilter,
    /// File ordering inside each folder — dirs stay alphabetical.
    pub tree_sort: TreeSort,
    pub show_other_files: bool,
    pub link_format: LinkFormat,
    /// Templates folder relative to the root — its notes stay visible
    /// and linkable but their scaffolding (`{{cursor}}` tasks, tags,
    /// aliases) doesn't pollute the vault indexes. Mirrors
    /// `Settings::templates_dir`, set by the workspace on open.
    pub templates_dir: String,
    pub(crate) ignore_filters: IgnoreFilters,
    _tree_sub: Subscription,
}

#[derive(Clone, Default)]
pub(crate) struct IgnoreFilters {
    paths: Vec<String>,
    regexes: Vec<Regex>,
}

impl IgnoreFilters {
    fn from_settings(filters: &[String]) -> Self {
        let mut compiled = Self::default();
        for filter in filters.iter().take(1_000) {
            if let Some(pattern) = filter.strip_prefix('/').and_then(|s| s.strip_suffix('/')) {
                let mut builder = RegexBuilder::new(pattern);
                builder.size_limit(256 * 1024).dfa_size_limit(256 * 1024);
                if let Ok(regex) = builder.build() {
                    compiled.regexes.push(regex);
                }
            } else if !filter.is_empty()
                && filter.len() <= 4096
                && !filter.starts_with('/')
                && !filter.contains('\\')
                && !filter.contains('*')
                && !filter.contains('?')
                && !Path::new(filter).components().any(|component| {
                    matches!(
                        component,
                        std::path::Component::ParentDir
                            | std::path::Component::RootDir
                            | std::path::Component::Prefix(_)
                    )
                })
            {
                compiled.paths.push(filter.trim_matches('/').to_string());
            }
        }
        compiled
    }

    pub(crate) fn matches(&self, root: &Path, path: &Path) -> bool {
        let Some(relative) = path.strip_prefix(root).ok().and_then(Path::to_str) else {
            return false;
        };
        let relative = relative.replace('\\', "/");
        self.paths
            .iter()
            .any(|ignored| relative == *ignored || relative.starts_with(&format!("{ignored}/")))
            || self.regexes.iter().any(|regex| regex.is_match(&relative))
    }
}

impl Vault {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let tree = cx.new(|cx| TreeState::new(cx));
        let tree_sub = cx.subscribe(&tree, |this, _tree, event, cx| {
            match event {
                TreeEvent::Expanded(id) => {
                    this.expanded.insert(id.to_string());
                }
                TreeEvent::Collapsed(id) => {
                    this.expanded.remove(id.as_str());
                }
            };
            cx.emit(VaultEvent::TreeExpansion);
        });
        Self {
            root: None,
            tree,
            notes: Vec::new(),
            images: Rc::new(RefCell::new(std::collections::HashMap::new())),
            attachments: Rc::new(RefCell::new(std::collections::HashMap::new())),
            watcher: None,
            watcher_task: None,
            identities: Default::default(),
            missing: Default::default(),
            pending_events: 0,
            tags: Vec::new(),
            tasks: Vec::new(),
            property_schema: crate::properties::PropertySchema::default(),
            search_paths: Arc::new(Vec::new()),
            aliases: std::collections::HashMap::new(),
            by_rel: std::collections::HashMap::new(),
            by_stem: std::collections::HashMap::new(),
            stem_counts: std::collections::HashMap::new(),
            content_cache: std::collections::HashMap::new(),
            known_paths: std::collections::HashSet::new(),
            index_epoch: 0,
            starred: std::collections::BTreeSet::new(),
            expanded: Default::default(),
            all_items: Vec::new(),
            explorer_query: String::new(),
            explorer_filter: Default::default(),
            tree_sort: TreeSort::default(),
            show_other_files: false,
            link_format: LinkFormat::Shortest,
            templates_dir: "templates".to_string(),
            ignore_filters: IgnoreFilters::default(),
            _tree_sub: tree_sub,
        }
    }

    pub fn is_open(&self) -> bool {
        self.root.is_some()
    }

    pub(crate) fn set_ignore_filters(&mut self, filters: &[String]) {
        self.ignore_filters = IgnoreFilters::from_settings(filters);
    }

    pub(crate) fn set_link_format(&mut self, format: crate::settings::LinkFormat) {
        self.link_format = format;
    }

    pub fn open(&mut self, root: PathBuf, restored_expanded: Vec<String>, cx: &mut Context<Self>) {
        self.stop_watching();
        self.expanded = restored_expanded.into_iter().collect();
        self.explorer_query.clear();
        self.explorer_filter = Default::default();
        self.root = Some(root);
        crate::note_composer::remove_leftovers(&self.refresh_tree(cx));
        self.start_watcher(cx);
        cx.emit(VaultEvent::Files { changed: None });
        cx.notify();
    }

    /// The folder can have been away since it was opened, and then nothing
    /// tells of its changes any more.
    pub(crate) fn look_again(&mut self, cx: &mut Context<Self>) {
        self.start_watcher(cx);
        self.refresh(cx);
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.stop_watching();
        self.root = None;
        self.all_items.clear();
        self.search_paths = Arc::new(Vec::new());
        self.notes.clear();
        self.tasks.clear();
        self.tags.clear();
        self.attachments.borrow_mut().clear();
        self.by_rel.clear();
        self.by_stem.clear();
        self.stem_counts.clear();
        self.aliases.clear();
        self.property_schema = Default::default();
        self.content_cache.clear();
        self.known_paths.clear();
        self.index_epoch = self.index_epoch.wrapping_add(1);
        self.tree
            .update(cx, |tree, cx| tree.set_items(Vec::new(), cx));
        cx.emit(VaultEvent::Files { changed: None });
        cx.notify();
    }

    /// Gives the temporary files of saves it came past.
    fn refresh_tree(&mut self, cx: &mut Context<Self>) -> Vec<PathBuf> {
        let Some(root) = self.root.clone() else {
            return Vec::new();
        };
        self.all_items = build_items(
            &root,
            &root,
            0,
            self.tree_sort,
            self.show_other_files,
            &self.ignore_filters,
        );
        self.search_paths = Arc::new(crate::explorer::paths(&self.all_items));
        let items = mark_expanded(self.all_items.clone(), &self.expanded);
        let items = crate::explorer::filtered_tree(
            &items,
            &root,
            &self.explorer_query,
            self.explorer_filter,
        );
        let FileIndex {
            notes,
            images,
            attachments,
            identities,
            pending,
            leftovers,
            ..
        } = collect_files(&root, &self.ignore_filters);
        self.identities = identities;
        // Template files are scaffolding, not notes — they stay in the
        // tree and resolve as links, but their tags/tasks/aliases don't
        // index (a `- [ ] {{cursor}}` placeholder is not a vault task).
        let tpl_root = root.join(&self.templates_dir);
        // Link-resolution indexes. Note content is cached per note by
        // stamp, so a refresh re-reads only files that changed and the
        // tag/task/alias/backlink/property indexes rebuild without disk reads.
        self.by_rel.clear();
        self.by_stem.clear();
        self.stem_counts.clear();
        for note in notes.iter().chain(
            pending
                .iter()
                .filter(|p| crate::file_preview::is_document(p)),
        ) {
            if let Some(rel) = note.strip_prefix(&root).ok().and_then(|rel| rel.to_str()) {
                let key = rel
                    .trim_end_matches(".md")
                    .replace(std::path::MAIN_SEPARATOR, "/")
                    .to_lowercase();
                self.by_rel.insert(key, note.clone());
            }
            if let Some(stem) = note.file_stem().and_then(|s| s.to_str()) {
                let stem = stem.to_lowercase();
                *self.stem_counts.entry(stem.clone()).or_default() += 1;
                self.by_stem.entry(stem).or_insert_with(|| note.clone());
            }
        }
        let note_set: std::collections::HashSet<&PathBuf> = notes.iter().collect();
        self.content_cache.retain(|p, _| note_set.contains(p));
        for note in &notes {
            Self::refresh_note_content(&mut self.content_cache, note, &tpl_root);
        }
        Self::aggregate_content(
            &notes,
            &self.content_cache,
            &mut self.tags,
            &mut self.tasks,
            &mut self.aliases,
        );
        self.property_schema = Self::schema_from_cache(&notes, &self.content_cache);
        self.known_paths = notes
            .iter()
            .cloned()
            .chain(images.values().cloned())
            .chain(attachments.values().cloned())
            .collect();
        self.index_epoch = self.index_epoch.wrapping_add(1);
        self.list(items, cx);
        self.tree.update(cx, |tree, _| {
            // A scroll offset that outlives a shrunken entry list leaves the
            // tree rendering whitespace — snap back to the top in that case.
            let top = tree
                .scroll_handle()
                .0
                .borrow()
                .base_handle
                .logical_scroll_top()
                .0;
            if top > 0 && tree.entry(top).is_none() {
                tree.scroll_to_item(0, ScrollStrategy::Top);
            }
        });
        self.notes = notes;
        *self.images.borrow_mut() = images;
        *self.attachments.borrow_mut() = attachments;
        cx.notify();
        leftovers
    }

    /// Public refresh — called after our own writes so the index stays warm.
    pub fn expanded_folders(&self) -> Vec<String> {
        self.expanded.iter().cloned().collect()
    }

    pub(crate) fn restore_expanded_folders(
        &mut self,
        folders: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.expanded = folders.into_iter().collect();
        self.filter_tree(cx);
    }

    pub(crate) fn contains_file(&self, path: &Path) -> bool {
        self.known_paths.contains(path)
    }

    pub(crate) fn note_tasks(&self, path: &Path) -> &[NoteTask] {
        self.content_cache
            .get(path)
            .map_or(&[], |(_, note)| note.tasks.as_slice())
    }

    pub fn explorer_paths(&self) -> Vec<PathBuf> {
        self.search_paths.as_ref().clone()
    }

    pub fn explorer_path_snapshot(&self) -> Arc<Vec<PathBuf>> {
        self.search_paths.clone()
    }

    pub fn attachment_path_snapshot(&self) -> Arc<Vec<PathBuf>> {
        let mut paths: Vec<_> = self.attachments.borrow().values().cloned().collect();
        paths.sort();
        paths.dedup();
        Arc::new(paths)
    }

    pub fn filter_tree(&mut self, cx: &mut Context<Self>) {
        let Some(root) = &self.root else {
            return;
        };
        let items = mark_expanded(self.all_items.clone(), &self.expanded);
        let items = crate::explorer::filtered_tree(
            &items,
            root,
            &self.explorer_query,
            self.explorer_filter,
        );
        self.list(items, cx);
        cx.notify();
    }

    /// The tree forgets the chosen row when it gets new ones.
    fn list(&self, items: Vec<TreeItem>, cx: &mut Context<Self>) {
        let chosen = self.chosen_row(cx);
        self.tree.update(cx, |tree, cx| tree.set_items(items, cx));
        self.choose_row(chosen, cx);
    }

    fn chosen_row(&self, cx: &App) -> Option<SharedString> {
        let chosen = self.tree.read(cx).selected_item();
        chosen.map(|item| item.id.clone())
    }

    /// Leaves the scroll position and the keyboard where they are.
    pub(crate) fn choose_row(&self, id: Option<SharedString>, cx: &mut Context<Self>) {
        self.tree.update(cx, |tree, cx| {
            if let Some(ix) = id.and_then(|id| tree.index_of(&id)) {
                tree.set_selected_index(Some(ix), cx);
            }
        });
    }

    /// The chosen row stays chosen where `source` is now, and the folders that
    /// are open stay open.
    pub(crate) fn follow_move(
        &mut self,
        source: &Path,
        destination: &Path,
        changed: &[&Path],
        cx: &mut Context<Self>,
    ) {
        let repoint = |id: &str| {
            let mut path = PathBuf::from(id);
            crate::explorer::repoint_path(&mut path, source, destination);
            path.to_string_lossy().into_owned()
        };
        let chosen = self.chosen_row(cx).map(|id| repoint(&id).into());
        let open = self.expanded.iter().map(|id| repoint(id)).collect();
        let was_open = std::mem::replace(&mut self.expanded, open);
        self.refresh_after_move(changed, cx);
        self.choose_row(chosen, cx);
        if was_open != self.expanded {
            cx.emit(VaultEvent::TreeExpansion);
        }
    }

    pub(crate) fn refresh_after_move(&mut self, changed: &[&Path], cx: &mut Context<Self>) {
        for path in changed {
            self.content_cache.remove(*path);
        }
        self.refresh(cx);
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh_tree(cx);
        cx.emit(VaultEvent::Files { changed: None });
    }

    /// Bumped whenever index content is rebuilt — cached derived views
    /// (backlink panes, mentions memos) key off it to know when to
    /// recompute.
    pub fn index_epoch(&self) -> u64 {
        self.index_epoch
    }

    /// Incremental refresh for a watcher burst that only touched
    /// existing files. Re-reads those notes and rebuilds the derived
    /// indexes from the content cache — no directory walk, and
    /// unchanged notes are never re-read.
    fn refresh_changed_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let tpl_root = root.join(&self.templates_dir);
        for path in paths {
            external_move::refresh(&mut self.identities, path);
        }
        let content_changed =
            Self::refresh_watched_content(&mut self.content_cache, paths, &tpl_root);
        if content_changed {
            Self::aggregate_content(
                &self.notes,
                &self.content_cache,
                &mut self.tags,
                &mut self.tasks,
                &mut self.aliases,
            );
            self.property_schema = Self::schema_from_cache(&self.notes, &self.content_cache);
            self.index_epoch = self.index_epoch.wrapping_add(1);
        }
        cx.emit(VaultEvent::Files {
            changed: Some(paths.to_vec()),
        });
        cx.notify();
    }

    /// Re-read notes the watcher reported. A watcher event is evidence of
    /// change even when the stamp matches (sync tools can preserve mtime),
    /// so each cached parse is dropped before re-reading.
    fn refresh_watched_content(
        cache: &mut std::collections::HashMap<PathBuf, (ContentStamp, NoteContent)>,
        paths: &[PathBuf],
        tpl_root: &Path,
    ) -> bool {
        let mut changed = false;
        for path in paths {
            let is_md = matches!(
                crate::file_preview::extension(path).as_str(),
                "md" | "markdown"
            );
            if is_md || crate::canvas::is_canvas(path) {
                let dropped = cache.remove(path).is_some();
                changed |= Self::refresh_note_content(cache, path, tpl_root) || dropped;
                // Templates are never cached, but the unlinked-mention scan
                // reads them, so their edits must still advance the epoch.
                changed |= path.starts_with(tpl_root);
            }
        }
        changed
    }

    /// Re-read one note's cached parse when its stamp changed. Returns
    /// whether the cache entry was replaced or dropped.
    fn refresh_note_content(
        cache: &mut std::collections::HashMap<PathBuf, (ContentStamp, NoteContent)>,
        note: &Path,
        tpl_root: &Path,
    ) -> bool {
        let is_md = matches!(
            crate::file_preview::extension(note).as_str(),
            "md" | "markdown"
        );
        let is_canvas = crate::canvas::is_canvas(note);
        if note.starts_with(tpl_root) || (!is_md && !is_canvas) {
            // A settings change can exclude an already cached note.
            // Drop it so aggregate_content cannot reuse stale indexes.
            return cache.remove(note).is_some();
        }
        let stamp = content_stamp(note);
        if let (Some(stamp), Some((cached, _))) = (stamp, cache.get(note)) {
            if *cached == stamp {
                return false;
            }
        }
        let Ok(text) = crate::external_file::read(note) else {
            return cache.remove(note).is_some();
        };
        let content = parse_note_content(&text, is_canvas);
        if let Some(stamp) = stamp {
            cache.insert(note.to_path_buf(), (stamp, content));
        }
        true
    }

    /// Rebuild the tag, task, and alias indexes from the content cache,
    /// in note order (aliases last-wins like the old per-note inserts).
    fn aggregate_content(
        notes: &[PathBuf],
        cache: &std::collections::HashMap<PathBuf, (ContentStamp, NoteContent)>,
        tags: &mut Vec<(String, usize)>,
        tasks: &mut Vec<crate::properties::VaultTask>,
        aliases: &mut std::collections::HashMap<String, PathBuf>,
    ) {
        let mut counts: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        tasks.clear();
        aliases.clear();
        for note in notes {
            let Some((_, content)) = cache.get(note) else {
                continue;
            };
            for tag in &content.tags {
                *counts.entry(tag.clone()).or_default() += 1;
            }
            for (line, text, plan) in &content.tasks {
                tasks.push(crate::properties::VaultTask {
                    path: note.clone(),
                    line: *line,
                    text: text.clone(),
                    plan: *plan,
                });
            }
            for alias in &content.aliases {
                aliases.insert(alias.to_lowercase(), note.clone());
            }
        }
        *tags = counts.into_iter().collect();
    }

    /// Property schema from cached frontmatter, in note order. Matches
    /// `vault_schema`: `.md` notes only, templates are never cached.
    fn schema_from_cache(
        notes: &[PathBuf],
        cache: &std::collections::HashMap<PathBuf, (ContentStamp, NoteContent)>,
    ) -> crate::properties::PropertySchema {
        crate::properties::schema_from_properties(
            notes
                .iter()
                .filter(|note| note.extension().and_then(|e| e.to_str()) == Some("md"))
                .filter_map(|note| cache.get(note))
                .flat_map(|(_, content)| content.properties.iter().cloned()),
        )
    }

    fn start_watcher(&mut self, cx: &mut Context<Self>) {
        // A test says itself when the app hears of a change on disk.
        if cfg!(test) {
            return;
        }
        let Some(root) = self.root.clone() else {
            return;
        };
        let (tx, rx) = smol::channel::unbounded::<notify::Event>();
        let result =
            notify::recommended_watcher(move |res: Result<notify::Event, notify::Error>| {
                let event = res.unwrap_or_else(|_| notify::Event::new(notify::EventKind::Any));
                let _ = tx.send_blocking(event);
            });
        let Ok(mut watcher) = result else {
            return;
        };
        if watcher.watch(&root, RecursiveMode::Recursive).is_err() {
            return;
        }
        self.watcher = Some(watcher);

        // Debounce: a burst of events collapses into one refresh. The
        // event paths decide between an incremental content refresh and
        // a full rebuild, so one edited note no longer re-walks the
        // vault or re-reads its neighbours.
        self.watcher_task = Some(cx.spawn(async move |this: WeakEntity<Vault>, cx| {
            while let Ok(first) = rx.recv().await {
                let mut batch = vec![first];
                smol::Timer::after(QUICK_SETTLE).await;
                batch.extend(std::iter::from_fn(|| rx.try_recv().ok()));
                let quick = this
                    .update(&mut *cx, |this, _| {
                        this.root.as_deref().is_some_and(|root| {
                            settles_quickly(root, &batch, &this.ignore_filters, &this.known_paths)
                        })
                    })
                    .unwrap_or(false);
                if !quick {
                    // Let the dust settle — saves, renames and builds emit clusters.
                    smol::Timer::after(BURST_SETTLE - QUICK_SETTLE).await;
                    batch.extend(std::iter::from_fn(|| rx.try_recv().ok()));
                }
                let _ = this.update(&mut *cx, |this, cx| {
                    this.pending_events += 1;
                    this.apply_watcher_batch(&batch, cx);
                });
            }
        }));
    }

    /// Route one debounced watcher batch: content-only changes refresh
    /// the touched notes, anything structural (create/remove/rename,
    /// folders, new files) rebuilds the tree and indexes.
    pub(crate) fn apply_watcher_batch(&mut self, batch: &[notify::Event], cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let (paths, structural, rescan) =
            watcher_changes(&root, batch, &self.ignore_filters, &self.known_paths);
        if paths.is_empty() && !structural {
            return;
        }
        if structural {
            // A simultaneous rename must not hide a same-stamp edit in this burst.
            if rescan {
                self.content_cache.clear();
            } else {
                for path in &paths {
                    self.content_cache.remove(path);
                }
                for path in paths.iter().filter(|path| path.is_dir()) {
                    self.content_cache.retain(|note, _| !note.starts_with(path));
                }
            }
            let previous = std::mem::take(&mut self.identities);
            self.refresh_tree(cx);
            let moves = external_move::detect(previous, &self.identities, &mut self.missing);
            if !moves.is_empty() {
                cx.emit(VaultEvent::Moved(moves));
            }
            cx.emit(VaultEvent::Files { changed: None });
        } else {
            self.refresh_changed_paths(&paths, cx);
        }
    }

    fn stop_watching(&mut self) {
        self.watcher_task.take();
        self.identities.clear();
        self.missing.clear();
        if let Some(mut watcher) = self.watcher.take() {
            if let Some(root) = self.root.clone() {
                let _ = watcher.unwatch(&root);
            }
        }
    }

    /// Resolve a wikilink target (`[[Note]]` or `[[folder/Note]]`) to a path.
    pub fn resolve_wikilink(&self, target: &str) -> Option<PathBuf> {
        let target = target
            .split('#')
            .next()
            .unwrap_or(target)
            .split('|')
            .next()
            .unwrap_or(target);
        let needle = target.trim_end_matches(".md").to_lowercase();
        if needle.is_empty() {
            return None;
        }
        // Full path match first, then basename match, then aliases —
        // O(1) lookups against the index built on the last refresh.
        self.by_rel
            .get(&needle)
            .or_else(|| self.by_stem.get(&needle))
            .or_else(|| self.aliases.get(&needle))
            .cloned()
    }

    pub fn resolve_wikilink_from(&self, target: &str, source: &Path) -> Option<PathBuf> {
        let raw = target.split(['#', '|']).next().unwrap_or(target).trim();
        if raw.starts_with("./") || raw.starts_with("../") {
            return resolve_relative_file(self.root.as_deref(), source.parent()?, raw);
        }
        self.resolve_wikilink(raw)
    }

    pub fn link_target_for(&self, target: &Path, source: &Path) -> Option<String> {
        let root = self.root.as_deref()?;
        let target_rel = without_markdown_extension(target.strip_prefix(root).ok()?);
        let target_text = target_rel.to_string_lossy().replace('\\', "/");
        match self.link_format {
            LinkFormat::Absolute => Some(target_text),
            LinkFormat::Relative => relative_link_path_for(root, source, target),
            LinkFormat::Shortest => {
                let stem = target.file_stem()?.to_string_lossy().to_string();
                let count = self
                    .stem_counts
                    .get(&stem.to_lowercase())
                    .copied()
                    .unwrap_or(0);
                Some(if count <= 1 { stem } else { target_text })
            }
        }
    }

    /// Vault-wide broken links and orphan notes for the Markdown notes.
    /// Scans note bodies — O(vault); callers should cache the result.
    pub fn link_health(&self) -> crate::link_health::LinkHealth {
        crate::link_health::analyze(&self.notes, |text, dir| self.outgoing_from(text, dir))
    }

    /// Resolve cached targets against the current paths without re-reading notes.
    pub fn backlinks_to(&self, target: &Path) -> Vec<PathBuf> {
        let resolve = |link: &str, wiki: bool, note: &Path| {
            if wiki {
                self.resolve_wikilink_from(link, note)
            } else {
                lookup_markdown(self.root.as_deref(), note.parent()?, link, |path| {
                    self.known_paths.contains(path)
                })
            }
        };
        let canvas = |note: &Path, content: &NoteContent| {
            let Some((references, text_targets)) = &content.canvas_refs else {
                return Vec::new();
            };
            let from_dir = note.parent().unwrap_or(Path::new(""));
            self.canvas_outgoing_targets(references, text_targets, from_dir)
                .0
        };
        backlinks_from_cache(&self.notes, &self.content_cache, target, &resolve, &canvas)
    }

    /// First line of `note` containing a local link that resolves to
    /// `target` — the context snippet shown beside a backlink row.
    pub fn backlink_context(&self, note: &Path, target: &Path) -> Option<String> {
        let text = std::fs::read_to_string(note).ok()?;
        if crate::canvas::is_canvas(note) {
            let canvas = crate::canvas::CanvasDocument::parse(&text).ok()?;
            let from_dir = note.parent().unwrap_or(Path::new(""));
            for node in canvas.nodes() {
                if let Some(reference) = node["file"].as_str() {
                    if self.root.as_deref().is_some_and(|root| {
                        reference
                            .split(['#', '^'])
                            .next()
                            .and_then(|path| crate::canvas::resolve_vault_path(root, path).ok())
                            .as_deref()
                            == Some(target)
                    }) {
                        return Some(node["title"].as_str().unwrap_or(reference).to_string());
                    }
                }
                if let Some(background) = node["background"].as_str() {
                    if self.root.as_deref().is_some_and(|root| {
                        crate::canvas::resolve_vault_path(root, background)
                            .ok()
                            .as_deref()
                            == Some(target)
                    }) {
                        return Some(background.to_string());
                    }
                }
                if node["type"].as_str() == Some("text") {
                    if let Some(content) = node["text"].as_str() {
                        let (resolved, _) =
                            self.outgoing_targets(&local_link_targets(content), from_dir);
                        if resolved.contains(&target.to_path_buf()) {
                            let excerpt = content
                                .lines()
                                .find(|line| !line.trim().is_empty())
                                .unwrap_or(content)
                                .trim();
                            let excerpt = excerpt.chars().take(96).collect::<String>();
                            return Some(excerpt);
                        }
                    }
                }
            }
            return None;
        }
        let (_, content) = self.content_cache.get(note)?;
        content.link_targets.iter().find_map(|(link, wiki)| {
            let resolved = if *wiki {
                self.resolve_wikilink_from(link, note)
            } else {
                self.md_link_path(link, note.parent()?)
            }?;
            if resolved != target {
                return None;
            }
            text.lines()
                .find(|line| line.contains('[') && line.contains(link))
                .map(|line| line.trim().to_owned())
        })
    }

    /// Line containing the first plain-text `needle` mention in `note`
    /// — the context snippet shown beside an unlinked-mention row.
    /// `needle` must already be lowercase (see `unlinked_mentions`).
    pub fn unlinked_context(&self, note: &Path, needle: &str) -> Option<String> {
        let text = std::fs::read_to_string(note).ok()?;
        let at = plain_mention_offset(&text, needle)?;
        let start = text[..at].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let end = text[at..].find('\n').map(|i| at + i).unwrap_or(text.len());
        Some(text[start..end].trim().to_string())
    }

    /// Notes whose body mentions the target's file stem as plain
    /// text outside `[[...]]` — the "unlinked mentions".
    /// Whole-phrase, case-insensitive; linked mentions don't count.
    pub fn unlinked_mentions(&self, target: &Path) -> Vec<PathBuf> {
        let Some(stem) = target.file_stem().and_then(|s| s.to_str()) else {
            return Vec::new();
        };
        let needle = stem.to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for note in &self.notes {
            if *note == target || note.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(note) else {
                continue;
            };
            if plain_mention_offset(&text, &needle).is_some() {
                out.push(note.clone());
            }
        }
        out
    }

    /// Everything `text` links at: `[[wiki]]`, `![[embed]]` and
    /// `[label](target)` forms. `(resolved, unresolved)` — resolved
    /// paths deduped in order, unresolvable targets as display strings.
    /// `from_dir` is the note's folder for relative md links.
    pub fn outgoing_from(&self, text: &str, from_dir: &Path) -> (Vec<PathBuf>, Vec<String>) {
        self.outgoing_targets(&local_link_targets(text), from_dir)
    }

    /// `outgoing_from` over already-parsed `local_link_targets` — lets
    /// callers cache the markdown parse and only redo the cheap
    /// resolution.
    pub fn outgoing_targets(
        &self,
        targets: &[(String, bool)],
        from_dir: &Path,
    ) -> (Vec<PathBuf>, Vec<String>) {
        let mut resolved: Vec<PathBuf> = Vec::new();
        let mut unresolved: Vec<String> = Vec::new();
        for (target, wiki) in targets {
            match if *wiki {
                if target.starts_with("./") || target.starts_with("../") {
                    resolve_relative_file(self.root.as_deref(), from_dir, target)
                } else {
                    self.resolve_link_target(target)
                }
            } else {
                self.md_link_path(target, from_dir)
            } {
                Some(p) => {
                    if !resolved.contains(&p) {
                        resolved.push(p);
                    }
                }
                None => {
                    if !target.is_empty() && !unresolved.contains(target) {
                        unresolved.push(target.clone());
                    }
                }
            }
        }
        (resolved, unresolved)
    }

    pub(crate) fn canvas_outgoing_targets(
        &self,
        file_references: &[String],
        text_targets: &[(String, bool)],
        from_dir: &Path,
    ) -> (Vec<PathBuf>, Vec<String>) {
        let mut resolved = Vec::new();
        let mut unresolved = Vec::new();
        if let Some(root) = &self.root {
            for reference in file_references {
                let target = reference
                    .split('#')
                    .next()
                    .unwrap_or(reference)
                    .split('^')
                    .next()
                    .unwrap_or(reference);
                match crate::canvas::resolve_vault_path(root, target) {
                    Ok(path) if path.is_file() => {
                        if !resolved.contains(&path) {
                            resolved.push(path);
                        }
                    }
                    _ if !unresolved.contains(reference) => unresolved.push(reference.clone()),
                    _ => {}
                }
            }
        } else {
            unresolved.extend(file_references.iter().cloned());
        }
        let (text_resolved, text_unresolved) = self.outgoing_targets(text_targets, from_dir);
        for path in text_resolved {
            if !resolved.contains(&path) {
                resolved.push(path);
            }
        }
        for target in text_unresolved {
            if !unresolved.contains(&target) {
                unresolved.push(target);
            }
        }
        (resolved, unresolved)
    }

    /// Where a markdown link's inner `target` points: `<>`-unwrap,
    /// `%`-decode, drop `#anchor`/`?query`; relative to `from_dir`
    /// first, then the vault root. External URLs and pure anchors
    /// return `None`.
    pub(crate) fn md_link_path(&self, inner: &str, from_dir: &Path) -> Option<PathBuf> {
        markdown_target(self.root.as_deref(), from_dir, inner)
    }

    /// Note links and attachments, including files hidden from the sidebar.
    pub(crate) fn resolve_link_target(&self, target: &str) -> Option<PathBuf> {
        self.resolve_wikilink(target).or_else(|| {
            let name = target
                .split(['#', '|'])
                .next()
                .unwrap_or(target)
                .trim()
                .to_lowercase();
            self.attachments.borrow().get(&name).cloned()
        })
    }

    /// Resolve image embeds by basename or vault-relative path.
    pub fn image_resolver(&self) -> crate::document::ImageResolver {
        Self::image_resolver_for(Rc::clone(&self.attachments))
    }

    fn image_resolver_for(
        attachments: Rc<RefCell<std::collections::HashMap<String, PathBuf>>>,
    ) -> crate::document::ImageResolver {
        Rc::new(move |name: &str| {
            attachments
                .borrow()
                .get(&name.to_lowercase())
                .filter(|path| is_image_file(path))
                .cloned()
        })
    }
}

pub(crate) fn markdown_target(
    root: Option<&Path>,
    from_dir: &Path,
    inner: &str,
) -> Option<PathBuf> {
    lookup_markdown(root, from_dir, inner, Path::is_file)
}

fn lookup_markdown(
    root: Option<&Path>,
    from_dir: &Path,
    inner: &str,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let raw = inner.trim();
    let raw = raw
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .unwrap_or(raw);
    let raw = raw.split(['#', '?']).next()?;
    if raw.is_empty() || raw.contains(':') || raw.starts_with('/') {
        return None;
    }
    let decoded = percent_decode(raw);
    if crate::native_path::names_a_server(&decoded) {
        return None;
    }
    let candidate = normalize_path(&from_dir.join(&decoded));
    if exists(&candidate) {
        return Some(candidate);
    }
    if is_relative_link_path(&decoded) {
        return None;
    }
    let candidate = normalize_path(&root?.join(&decoded));
    exists(&candidate).then_some(candidate)
}

pub(crate) fn resolve_relative_file(
    root: Option<&Path>,
    from_dir: &Path,
    target: &str,
) -> Option<PathBuf> {
    let root = root?;
    resolve_relative_note(root, from_dir, target).or_else(|| {
        let file = from_dir
            .join(target.split(['#', '|']).next()?)
            .canonicalize()
            .ok()?;
        (file.starts_with(root) && file.is_file()).then_some(file)
    })
}

pub fn is_relative_link_path(inner: &str) -> bool {
    let trimmed = inner.trim();
    let path = trimmed
        .strip_prefix('<')
        .and_then(|value| value.strip_suffix('>'))
        .unwrap_or(trimmed);
    path.starts_with("./") || path.starts_with("../")
}

fn normalize_path(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn relative_link_path_for(root: &Path, source: &Path, target: &Path) -> Option<String> {
    let root = root.canonicalize().ok()?;
    let source = canonicalize_with_missing_tail(&normalize_path(source.parent()?))?;
    let target = canonicalize_with_missing_tail(&normalize_path(target))?;
    (source.starts_with(&root) && target.starts_with(&root))
        .then(|| relative_link_path_from_dirs(&root, &source, &target, true))?
}

fn canonicalize_with_missing_tail(path: &Path) -> Option<PathBuf> {
    let mut existing = path;
    let mut missing = Vec::new();
    while std::fs::symlink_metadata(existing).is_err() {
        missing.push(existing.file_name()?.to_os_string());
        existing = existing.parent()?;
    }
    let mut resolved = existing.canonicalize().ok()?;
    for component in missing.iter().rev() {
        resolved.push(component);
    }
    Some(normalize_path(&resolved))
}

pub(crate) fn relative_link_path_from_dirs(
    root: &Path,
    source: &Path,
    target: &Path,
    strip_markdown_extension: bool,
) -> Option<String> {
    let source = source.strip_prefix(root).ok()?;
    let target = target.strip_prefix(root).ok()?;
    let target = if strip_markdown_extension {
        without_markdown_extension(target)
    } else {
        target.to_path_buf()
    };
    let source: Vec<_> = source
        .components()
        .filter_map(|component| component.as_os_str().to_str())
        .collect();
    let target: Vec<_> = target
        .components()
        .filter_map(|component| component.as_os_str().to_str())
        .collect();
    let common = source
        .iter()
        .zip(&target)
        .take_while(|(left, right)| left == right)
        .count();
    let mut parts = vec![".."; source.len() - common];
    parts.extend(target[common..].iter().copied());
    let path = parts.join("/");
    Some(if path.starts_with("../") {
        path
    } else {
        format!("./{path}")
    })
}

fn without_markdown_extension(path: &Path) -> PathBuf {
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
    {
        let value = path.to_string_lossy();
        PathBuf::from(value.strip_suffix(".md").unwrap_or(&value))
    } else {
        path.to_path_buf()
    }
}

fn resolve_relative_note(root: &Path, from_dir: &Path, target: &str) -> Option<PathBuf> {
    let target = target.split(['#', '|']).next()?.trim();
    let root = root.canonicalize().ok()?;
    let from_dir = from_dir.canonicalize().ok()?;
    if !from_dir.starts_with(&root) {
        return None;
    }
    let mut candidate = from_dir.join(target);
    if !candidate
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(".md"))
    {
        candidate = PathBuf::from(format!("{}.md", candidate.to_string_lossy()));
    }
    let candidate = candidate.canonicalize().ok()?;
    (candidate.starts_with(&root)
        && candidate.is_file()
        && candidate.extension().is_some_and(|ext| ext == "md"))
    .then_some(candidate)
}

pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = s
                .get(i + 1..i + 3)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn should_skip(entry: &std::fs::DirEntry) -> bool {
    let name = entry.file_name();
    let name = name.to_string_lossy();
    name.starts_with('.') || (entry.path().is_dir() && SKIP_DIRS.iter().any(|d| name == *d))
}

fn build_items(
    root: &Path,
    dir: &Path,
    depth: usize,
    sort: TreeSort,
    show_other_files: bool,
    ignore_filters: &IgnoreFilters,
) -> Vec<TreeItem> {
    if depth > 12 {
        return Vec::new();
    }
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in read.flatten() {
        if let Some(path) = crate::external_file::logical_path(&entry.path()) {
            if !path.exists()
                && !ignore_filters.matches(root, &path)
                && crate::file_preview::visible(&path, show_other_files)
            {
                let label = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                files.push(TreeItem::new(path.to_string_lossy().to_string(), label));
            }
            continue;
        }
        if should_skip(&entry) || entry.file_type().map(|t| t.is_symlink()).unwrap_or(true) {
            continue;
        }
        let path = entry.path();
        if ignore_filters.matches(root, &path) {
            continue;
        }
        let label = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if entry
                .metadata()
                .is_ok_and(|m| crate::external_file::dataless(&m))
            {
                continue;
            }
            dirs.push(
                TreeItem::new(path.to_string_lossy().to_string(), label).children(build_items(
                    root,
                    &path,
                    depth + 1,
                    sort,
                    show_other_files,
                    ignore_filters,
                )),
            );
        } else if path.is_file() && crate::file_preview::visible(&path, show_other_files) {
            files.push(TreeItem::new(path.to_string_lossy().to_string(), label));
        }
    }
    dirs.sort_by(|a, b| a.label.cmp(&b.label));
    match sort {
        TreeSort::Size => files.sort_by_key(|f| {
            std::cmp::Reverse(
                std::fs::metadata(f.id.as_str())
                    .map(|m| m.len())
                    .unwrap_or(0),
            )
        }),
        TreeSort::Name => files.sort_by(|a, b| a.label.cmp(&b.label)),
        TreeSort::Type => files.sort_by_key(|f| {
            (
                crate::file_preview::extension(Path::new(f.id.as_str())),
                f.label.to_lowercase(),
                f.id.clone(),
            )
        }),
        TreeSort::Modified => files.sort_by_key(|f| {
            std::cmp::Reverse(
                std::fs::metadata(f.id.as_str())
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH),
            )
        }),
    }
    dirs.extend(files);
    dirs
}

/// Re-mark folders expanded after a rebuild — `set_items` drops the
/// previous `TreeItem`s and their expansion flags with them.
fn mark_expanded(
    items: Vec<TreeItem>,
    expanded: &std::collections::BTreeSet<String>,
) -> Vec<TreeItem> {
    items
        .into_iter()
        .map(|item| {
            let is_expanded = expanded.contains(item.id.as_str());
            let mut item = item.expanded(is_expanded);
            item.children = mark_expanded(std::mem::take(&mut item.children), expanded);
            item
        })
        .collect()
}

pub(crate) const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp"];

/// Whether the path's extension is one of the vault's image types.
pub fn is_image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_EXTS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

/// Byte offset of the first whole-phrase, case-insensitive
/// occurrence of `needle` outside `[[...]]` spans — shared by
/// unlinked mentions and the link-up action. `needle` must already
/// be lowercase.
pub(crate) fn plain_mention_offset(text: &str, needle: &str) -> Option<usize> {
    // Everything is scanned in lowercase space so positions are
    // comparable; the returned offset is verified against `text`.
    let hay = text.to_lowercase();
    let mut spans = Vec::new();
    let mut cur = 0;
    while let Some(at) = hay[cur..].find("[[") {
        let start = cur + at;
        match hay[start + 2..].find("]]") {
            Some(e) => {
                spans.push(start..(start + 2 + e + 2));
                cur = start + 2 + e + 2;
            }
            None => break,
        }
    }
    let boundary = |c: Option<char>| c.map(|c| c.is_alphanumeric() || c == '_').unwrap_or(false);
    let mut cur = 0;
    while let Some(at) = hay[cur..].find(needle) {
        let start = cur + at;
        let end = start + needle.len();
        let in_link = spans.iter().any(|r| start >= r.start && start < r.end);
        let before = hay[..start].chars().next_back();
        let after = hay[end..].chars().next();
        if !in_link && !boundary(before) && !boundary(after) {
            // Lowercasing can shift byte offsets for exotic Unicode;
            // verify the slice is really the needle before splicing.
            return text
                .get(start..end)
                .filter(|s| s.to_lowercase() == needle)
                .map(|_| start);
        }
        cur = end;
    }
    None
}

/// `(modified, len)` — the content cache's invalidation stamp. Size
/// backs up mtime so a same-timestamp write that changed length still
/// invalidates.
pub(crate) type ContentStamp = (std::time::SystemTime, u64);

pub(crate) fn content_stamp(path: &Path) -> Option<ContentStamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Canvas link sources: `(file references, text targets)` — parsed
/// once per change for the backlink scan.
type CanvasRefs = (Vec<String>, Vec<(String, bool)>);

/// Open checkbox with its 1-based source line, text and optional due date.
type NoteTask = (usize, String, Option<crate::task_plan::Plan>);

/// Parsed per-note content the vault reuses across refreshes.
#[derive(Default)]
struct NoteContent {
    aliases: Vec<String>,
    /// Deduplicated bare tags (frontmatter + inline).
    tags: Vec<String>,
    tasks: Vec<NoteTask>,
    /// Local destinations and their syntax, in body order.
    link_targets: Vec<(String, bool)>,
    /// Frontmatter `(key, value)` pairs for the property schema.
    properties: Vec<(String, serde_yaml::Value)>,
    /// Canvas `(file references, text targets)`; `Some` only for canvas
    /// documents so backlinks can branch without re-parsing JSON.
    canvas_refs: Option<CanvasRefs>,
}

fn parse_note_content(text: &str, is_canvas: bool) -> NoteContent {
    let mut content = NoteContent::default();
    if is_canvas {
        content.canvas_refs = Some(match crate::canvas::CanvasDocument::parse(text) {
            Ok(canvas) => (canvas.vault_file_references(), canvas.text_link_targets()),
            Err(_) => (Vec::new(), Vec::new()),
        });
    } else {
        content.tasks = crate::properties::open_task_lines(text)
            .into_iter()
            .map(|(line, text)| {
                let plan = crate::task_plan::split(&text).1;
                (line, text, plan)
            })
            .collect();
        content.link_targets = local_link_targets(text);
        content.properties = crate::properties::properties(text);
        content.aliases = crate::properties::aliases_from_properties(&content.properties);
        content.tags = crate::properties::note_tags(text, &content.properties);
    }
    content
}

#[cfg(test)]
fn wiki_targets(text: &str) -> Vec<String> {
    local_link_targets(text)
        .into_iter()
        .filter_map(|(target, wiki)| wiki.then_some(target))
        .collect()
}

/// How long the watcher waits after the first event before it reads. One
/// indexed file written in place is read after the short wait. A new,
/// removed or renamed file, or several files at once, is the start of a
/// burst and gets the long one.
const QUICK_SETTLE: std::time::Duration = std::time::Duration::from_millis(100);
const BURST_SETTLE: std::time::Duration = std::time::Duration::from_millis(250);

/// One save may name the note, a temporary file and the app's own files.
/// More names than this is a burst whatever they are.
const QUICK_PATHS: usize = 8;

/// Whether the events so far touch at most one indexed file and leave the
/// set of files as it was.
fn settles_quickly(
    root: &Path,
    batch: &[notify::Event],
    filters: &IgnoreFilters,
    known: &std::collections::HashSet<PathBuf>,
) -> bool {
    // A sync or a switch of branch is not looked at file by file twice.
    let mut named = std::collections::HashSet::new();
    let many = batch
        .iter()
        .flat_map(|event| &event.paths)
        .any(|path| named.insert(path) && named.len() > QUICK_PATHS);
    if many {
        return false;
    }
    let (paths, structural, _) = watcher_changes(root, batch, filters, known);
    !structural && paths.len() <= 1
}

fn watcher_changes(
    root: &Path,
    batch: &[notify::Event],
    filters: &IgnoreFilters,
    known: &std::collections::HashSet<PathBuf>,
) -> (Vec<PathBuf>, bool, bool) {
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut structural = false;
    let mut rescan = false;
    let mut seen = std::collections::HashSet::new();
    for event in batch {
        // Pure reads don't change files.
        if matches!(event.kind, notify::EventKind::Access(_)) {
            continue;
        }
        // An event without paths can't be attributed — rebuild
        // rather than risk a stale index.
        if event.paths.is_empty() || event.need_rescan() {
            rescan = true;
            structural = true;
            continue;
        }
        for path in &event.paths {
            let logical = crate::external_file::logical_path(path);
            let path = logical.as_ref().unwrap_or(path);
            if !seen.insert(path.clone()) {
                continue;
            }
            match classify_path(root, path, filters, known) {
                PathChange::Ignore => {}
                PathChange::Content => paths.push(path.clone()),
                PathChange::Structural => {
                    structural = true;
                    paths.push(path.clone());
                }
            }
        }
    }
    (paths, structural, rescan)
}

/// How one watcher path affects the index.
enum PathChange {
    /// Hidden, ignored, or irrelevant — no index work.
    Ignore,
    /// An indexed file's content changed — incremental refresh.
    Content,
    /// The file set changed (create, remove, rename, folder) — the
    /// tree and indexes need a full rebuild.
    Structural,
}

fn classify_path(
    root: &Path,
    path: &Path,
    ignore_filters: &IgnoreFilters,
    known: &std::collections::HashSet<PathBuf>,
) -> PathChange {
    let Ok(relative) = path.strip_prefix(root) else {
        return PathChange::Ignore;
    };
    // Hidden entries (including `.rista` history) and build folders
    // never enter the tree or indexes.
    for component in relative.components() {
        let std::path::Component::Normal(name) = component else {
            return PathChange::Ignore;
        };
        let name = name.to_string_lossy();
        if name.starts_with('.') || SKIP_DIRS.iter().any(|skip| name == *skip) {
            return PathChange::Ignore;
        }
    }
    if ignore_filters.matches(root, path) {
        return PathChange::Ignore;
    }
    match std::fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() || crate::external_file::dataless(&meta) => {
            PathChange::Structural
        }
        Ok(_) if known.contains(path) => PathChange::Content,
        Ok(_) => PathChange::Structural,
        // Directories aren't in `known`, and a removal event may name
        // only the directory. Rebuild conservatively for missing paths.
        Err(_) => PathChange::Structural,
    }
}

/// Notes whose cached content links to `target`. Link resolution and
/// canvas handling come in as closures so the scan is testable without
/// a vault.
fn backlinks_from_cache(
    notes: &[PathBuf],
    cache: &std::collections::HashMap<PathBuf, (ContentStamp, NoteContent)>,
    target: &Path,
    resolve: &dyn Fn(&str, bool, &Path) -> Option<PathBuf>,
    canvas_targets: &dyn Fn(&Path, &NoteContent) -> Vec<PathBuf>,
) -> Vec<PathBuf> {
    let mut links = Vec::new();
    for note in notes {
        if note == target {
            continue;
        }
        let Some((_, content)) = cache.get(note) else {
            continue;
        };
        let linked = if content.canvas_refs.is_some() {
            canvas_targets(note, content)
                .iter()
                .any(|path| path == target)
        } else {
            content
                .link_targets
                .iter()
                .any(|(link, wiki)| resolve(link, *wiki, note).as_deref() == Some(target))
        };
        if linked {
            links.push(note.clone());
        }
    }
    links
}

pub(crate) fn local_link_targets(text: &str) -> Vec<(String, bool)> {
    let mut options = markdown::ParseOptions::gfm();
    options.constructs.frontmatter = true;
    let Ok(root) = crate::markdown_tree::to_mdast(text, &options) else {
        return Vec::new();
    };
    local_targets_in(&root)
}

pub(crate) fn local_targets_in(root: &markdown::mdast::Node) -> Vec<(String, bool)> {
    use markdown::mdast::Node;
    fn definitions(node: &Node, out: &mut std::collections::HashMap<String, String>) {
        if let Node::Definition(def) = node {
            out.entry(def.identifier.clone())
                .or_insert_with(|| def.url.clone());
        }
        for child in node.children().into_iter().flatten() {
            definitions(child, out);
        }
    }
    fn walk(
        node: &Node,
        defs: &std::collections::HashMap<String, String>,
        out: &mut Vec<(String, bool)>,
    ) {
        let url = match node {
            Node::Link(link) => Some(&link.url),
            Node::Image(image) => Some(&image.url),
            Node::LinkReference(link) => defs.get(&link.identifier),
            Node::ImageReference(image) => defs.get(&image.identifier),
            _ => None,
        };
        if let Some(url) = url.filter(|url| {
            !url.is_empty() && !url.starts_with('#') && !url.starts_with("//") && !url.contains(':')
        }) {
            out.push((url.clone(), false));
        }
        if let Node::Text(text) = node {
            let mut rest = text.value.as_str();
            while let Some((_, tail)) = rest.split_once("[[") {
                let Some((target, tail)) = tail.split_once("]]") else {
                    break;
                };
                let target = target.split('|').next().unwrap_or("").trim();
                if !target.is_empty() && !target.starts_with('#') {
                    out.push((target.to_string(), true));
                }
                rest = tail;
            }
        }
        for child in node.children().into_iter().flatten() {
            walk(child, defs, out);
        }
    }
    let mut defs = std::collections::HashMap::new();
    definitions(root, &mut defs);
    let mut out = Vec::new();
    walk(root, &defs, &mut out);
    out
}

#[cfg(test)]
mod content_index_tests {
    use super::{
        backlinks_from_cache, classify_path, content_stamp, parse_note_content, wiki_targets,
        ContentStamp, IgnoreFilters, NoteContent, PathChange, Vault,
    };
    use std::collections::{HashMap, HashSet};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::SystemTime;

    static NEXT: AtomicU64 = AtomicU64::new(1);

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "rista-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn stamp() -> ContentStamp {
        (SystemTime::UNIX_EPOCH, 0)
    }

    #[gpui_kit::test]
    fn an_opened_vault_loses_what_old_saves_left(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("Trips")).unwrap();
        std::fs::create_dir_all(root.join(".rista/composer/7-1")).unwrap();
        let write = |name: &str, hours: u64| {
            let file = std::fs::File::create(root.join(name)).unwrap();
            let age = std::time::Duration::from_secs(hours * 60 * 60);
            file.set_modified(SystemTime::now() - age).unwrap();
        };
        let left = [
            ".Note.md.rista-compose-36667-1798119098123456789-0.tmp",
            "Trips/.Å (2).canvas.rista-compose-1-2-15.tmp",
        ];
        let kept = [
            // Another device can be writing this one.
            (
                "Trips/.Note.md.rista-compose-36667-1798119098123456789-0.tmp",
                23,
            ),
            // None of these is a name that a save gives.
            ("Note.md.rista-compose-1-2-3.tmp", 48),
            (".Note.md.rista-compose-1-2.tmp", 48),
            (".Note.md.rista-compose-1-2-3-4.tmp", 48),
            (".Note.md.rista-compose-1-2-x.tmp", 48),
            (".Note.md.rista-compose-1-2-3.md", 48),
            (".rista-compose-1-2-3.tmp", 48),
            // What is in here takes back an operation that was cut off.
            (".rista/composer/7-1/.a.rista-compose-1-2-3.tmp", 48),
        ];
        left.iter().for_each(|name| write(name, 25));
        kept.iter().for_each(|(name, hours)| write(name, *hours));
        let folder = ".Folder.rista-compose-1-2-3.tmp";
        std::fs::create_dir(root.join(folder)).unwrap();
        #[cfg(unix)]
        let elsewhere = {
            let elsewhere = tempfile::tempdir().unwrap();
            let name = elsewhere.path().join(left[0]);
            let file = std::fs::File::create(&name).unwrap();
            file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
            std::os::unix::fs::symlink(elsewhere.path(), root.join("Linked")).unwrap();
            let link = root.join(".L.rista-compose-1-2-3.tmp");
            std::os::unix::fs::symlink(&name, &link).unwrap();
            // As old as the file it leads to.
            let link = std::ffi::CString::new(link.to_str().unwrap()).unwrap();
            let long_ago = [libc::timeval {
                tv_sec: 0,
                tv_usec: 0,
            }; 2];
            // SAFETY: the terminated path and both times live through this call.
            assert_eq!(
                unsafe { libc::lutimes(link.as_ptr(), long_ago.as_ptr()) },
                0
            );
            (elsewhere, name)
        };

        let vault = cx.new(Vault::new);
        vault.update(cx, |vault, cx| vault.open(root.clone(), Vec::new(), cx));
        for name in left {
            assert!(!root.join(name).exists(), "{name}");
        }
        for (name, _) in kept {
            assert!(root.join(name).exists(), "{name}");
        }
        assert!(root.join(folder).is_dir());
        #[cfg(unix)]
        {
            assert!(elsewhere.1.exists());
            assert!(root.join(".L.rista-compose-1-2-3.tmp").is_symlink());
        }
    }

    /// The files a test writes must not reach the app at a time of their own.
    #[gpui_kit::test]
    fn a_vault_in_a_test_watches_no_files(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let folder = tempfile::tempdir().unwrap();
        let vault = cx.new(Vault::new);
        vault.update(cx, |vault, cx| {
            vault.open(folder.path().to_path_buf(), Vec::new(), cx);
            assert!(vault.watcher.is_none());
        });
    }

    #[test]
    fn changing_template_folder_evicts_previously_indexed_content() {
        let root = temp_root("template-cache");
        let new_templates = root.join("new-templates");
        std::fs::create_dir(&new_templates).unwrap();
        let note = new_templates.join("example.md");
        let text = "---\naliases: [Example]\ntags: [template]\n---\n- [ ] scaffold\n[[Target]]\n";
        std::fs::write(&note, text).unwrap();
        let notes = vec![note.clone()];
        let mut cache = HashMap::new();
        assert!(Vault::refresh_note_content(
            &mut cache,
            &note,
            &root.join("old-templates")
        ));
        assert!(cache.contains_key(&note));

        assert!(Vault::refresh_note_content(
            &mut cache,
            &note,
            &new_templates
        ));
        assert!(!cache.contains_key(&note));
        let mut tags = Vec::new();
        let mut tasks = Vec::new();
        let mut aliases = HashMap::new();
        Vault::aggregate_content(&notes, &cache, &mut tags, &mut tasks, &mut aliases);
        assert!(tags.is_empty());
        assert!(tasks.is_empty());
        assert!(aliases.is_empty());

        // Subsequent edits inside the template directory cannot
        // repopulate the excluded content.
        std::fs::write(&note, format!("{text}#edited\n")).unwrap();
        assert!(!Vault::refresh_note_content(
            &mut cache,
            &note,
            &new_templates
        ));
        assert!(!cache.contains_key(&note));
        // Moving the setting away makes the note eligible again.
        assert!(Vault::refresh_note_content(
            &mut cache,
            &note,
            &root.join("old-templates")
        ));
        assert!(cache.contains_key(&note));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn watched_path_is_reread_even_when_the_stamp_matches() {
        let root = temp_root("watched-stamp");
        let note = root.join("a.md");
        std::fs::write(&note, "#one\n").unwrap();
        let tpl = root.join("templates");
        let mut cache = HashMap::new();
        Vault::refresh_note_content(&mut cache, &note, &tpl);
        // Same size, and a forged equal stamp: the stamp check alone
        // would call this unchanged.
        std::fs::write(&note, "#two\n").unwrap();
        let (_, content) = cache.remove(&note).unwrap();
        cache.insert(note.clone(), (content_stamp(&note).unwrap(), content));
        assert!(!Vault::refresh_note_content(&mut cache, &note, &tpl));
        assert!(Vault::refresh_watched_content(
            &mut cache,
            std::slice::from_ref(&note),
            &tpl
        ));
        assert_eq!(cache[&note].1.tags, vec!["two".to_string()]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn task_plans_follow_external_edits_moves_and_a_fresh_cache() {
        let root = temp_root("task-plans");
        let tpl = root.join("templates");
        let old = root.join("a.md");
        let moved = root.join("b.md");
        let mut cache = HashMap::new();
        let mut tasks = Vec::new();
        let now = chrono::NaiveDate::from_ymd_opt(2027, 1, 1)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        let mut check = |path: &PathBuf, expected, reopen| {
            if reopen {
                cache.clear();
            }
            let notes = std::slice::from_ref(path);
            assert!(Vault::refresh_watched_content(&mut cache, notes, &tpl));
            Vault::aggregate_content(
                notes,
                &cache,
                &mut Vec::new(),
                &mut tasks,
                &mut HashMap::new(),
            );
            assert_eq!(tasks.len(), 1);
            assert_eq!(tasks[0].path, *path);
            assert_eq!(crate::task_plan::reminder_count(&tasks, now), expected);
        };
        std::fs::write(&old, "- [ ] Call @due(2027-01-01 08:00)").unwrap();
        check(&old, 1, false);
        std::fs::write(&old, "- [ ] Call @due(2027-01-01 10:00)").unwrap();
        check(&old, 0, false);
        std::fs::rename(&old, &moved).unwrap();
        std::fs::write(&moved, "Note\n- [ ] Call @due(2027-01-01 08:00)").unwrap();
        check(&moved, 1, false);
        check(&moved, 1, true);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn template_edit_reports_a_change_so_the_epoch_advances() {
        let root = temp_root("template-epoch");
        let tpl = root.join("templates");
        std::fs::create_dir(&tpl).unwrap();
        let template = tpl.join("t.md");
        std::fs::write(&template, "mentions Target\n").unwrap();
        let mut cache = HashMap::new();
        assert!(Vault::refresh_watched_content(
            &mut cache,
            std::slice::from_ref(&template),
            &tpl
        ));
        assert!(!cache.contains_key(&template));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cached_schema_matches_vault_schema() {
        let root = temp_root("schema-cache");
        let tpl = root.join("templates");
        std::fs::create_dir(&tpl).unwrap();
        let files = [
            ("a.md", "---\nstatus: Draft\nrank: 1\ndone: true\n---\nx\n"),
            (
                "b.md",
                "---\nstatus: Done\nrank: high\nwhen: 2026-01-02\n---\nx\n",
            ),
            ("c.md", "---\nstatus: Draft\n---\nx\n"),
            (
                "templates/t.md",
                "---\ntemplate_only: yes\nstatus: Never\n---\n",
            ),
        ];
        let mut notes = Vec::new();
        for (name, text) in files {
            let path = root.join(name);
            std::fs::write(&path, text).unwrap();
            notes.push(path);
        }
        let mut cache = HashMap::new();
        for note in &notes {
            Vault::refresh_note_content(&mut cache, note, &tpl);
        }
        let cached = Vault::schema_from_cache(&notes, &cache);
        let included: Vec<PathBuf> = notes[..3].to_vec();
        assert_eq!(cached, crate::properties::vault_schema(&included));
        assert!(!cached.keys.contains(&"template_only".to_string()));
        assert!(cached.keys.contains(&"rank".to_string()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn wiki_targets_skip_metadata_fences_and_inline_code() {
        let text = "---\nrelated: \"[[Frontmatter]]\"\n---\n\
            [[Alpha|alias]] and ![[Beta#Head]] and [[#section]] and `[[Code]]`\n\
            \n```\n[[Fenced]]\n```\n[[Gamma#h]] and [[Delta|d#h]]\n";
        assert_eq!(
            wiki_targets(text),
            vec!["Alpha", "Beta#Head", "Gamma#h", "Delta"]
        );
    }

    #[test]
    fn index_preserves_first_alias_key_and_deduplicates_scalar_tags() {
        let text = "---\nalias: West, East\naliases: [South]\ntags: rain, fog\n---\n#rain #wind";
        let content = parse_note_content(text, false);
        assert_eq!(content.aliases, ["West", "East"]);
        assert_eq!(content.tags, ["fog", "rain", "wind"]);
        assert_eq!(content.properties, crate::properties::properties(text));
    }

    #[test]
    fn parse_note_content_collects_tags_tasks_aliases_and_wiki_links() {
        let text = "---\ntags: [a, b]\naliases: [Zeta]\n---\n- [ ] open\n- [x] done\n#inline and [[Link]]\n";
        let content = parse_note_content(text, false);
        assert_eq!(
            content.tags,
            vec!["a".to_string(), "b".to_string(), "inline".to_string()]
        );
        assert_eq!(content.aliases, vec!["Zeta".to_string()]);
        assert_eq!(content.tasks, vec![(5, "open".to_string(), None)]);
        assert_eq!(content.link_targets, vec![("Link".to_string(), true)]);
        assert!(content.canvas_refs.is_none());
    }

    #[test]
    fn canvas_content_records_references_without_note_indexes() {
        let text = r#"{"nodes":[{"type":"file","file":"Note.md"}],"edges":[]}"#;
        let content = parse_note_content(text, true);
        assert!(content.canvas_refs.is_some());
        assert!(content.tags.is_empty());
        assert!(content.aliases.is_empty());
        assert!(content.tasks.is_empty());
    }

    #[test]
    fn aggregate_content_keeps_note_order_and_last_alias_wins() {
        let notes = vec![PathBuf::from("/v/a.md"), PathBuf::from("/v/b.md")];
        let mut cache: HashMap<PathBuf, (ContentStamp, NoteContent)> = HashMap::new();
        let a = NoteContent {
            tags: vec!["x".to_string()],
            tasks: vec![(2, "one".to_string(), None)],
            aliases: vec!["Ali".to_string()],
            ..NoteContent::default()
        };
        let b = NoteContent {
            tags: vec!["x".to_string(), "y".to_string()],
            tasks: vec![(1, "two".to_string(), None)],
            aliases: vec!["ali".to_string()],
            ..NoteContent::default()
        };
        cache.insert(notes[0].clone(), (stamp(), a));
        cache.insert(notes[1].clone(), (stamp(), b));

        let mut tags = Vec::new();
        let mut tasks = Vec::new();
        let mut aliases = HashMap::new();
        Vault::aggregate_content(&notes, &cache, &mut tags, &mut tasks, &mut aliases);

        assert_eq!(tags, vec![("x".to_string(), 2), ("y".to_string(), 1)]);
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].path, notes[0]);
        assert_eq!(tasks[0].line, 2);
        assert_eq!(tasks[1].path, notes[1]);
        assert_eq!(
            aliases.get("ali"),
            Some(&notes[1].clone()),
            "later notes win the case-folded alias"
        );
    }

    #[test]
    fn backlinks_from_cache_resolves_wiki_markdown_and_canvases() {
        let target = PathBuf::from("/v/Target.md");
        let notes = vec![
            PathBuf::from("/v/a.md"),
            PathBuf::from("/v/b.md"),
            PathBuf::from("/v/c.canvas"),
            PathBuf::from("/v/nested/d.md"),
        ];
        let mut cache: HashMap<PathBuf, (ContentStamp, NoteContent)> = HashMap::new();
        let a = NoteContent {
            link_targets: vec![("Target".to_string(), true)],
            ..NoteContent::default()
        };
        let b = NoteContent {
            link_targets: vec![("Other".to_string(), true)],
            ..NoteContent::default()
        };
        let c = NoteContent {
            canvas_refs: Some((vec!["Target.md".to_string()], Vec::new())),
            ..NoteContent::default()
        };
        cache.insert(notes[0].clone(), (stamp(), a));
        cache.insert(notes[1].clone(), (stamp(), b));
        cache.insert(notes[2].clone(), (stamp(), c));

        cache.insert(
            notes[3].clone(),
            (stamp(), parse_note_content("[map](../Target.md#H)", false)),
        );
        let expected = target.clone();
        let resolve = move |link: &str, wiki: bool, note: &Path| {
            if wiki {
                (link == "Target").then(|| expected.clone())
            } else {
                super::lookup_markdown(Some(Path::new("/v")), note.parent()?, link, |path| {
                    path == expected
                })
            }
        };
        let canvas = |_note: &Path, content: &NoteContent| {
            content
                .canvas_refs
                .as_ref()
                .map(|(references, _)| {
                    references
                        .iter()
                        .map(|reference| PathBuf::from("/v").join(reference))
                        .collect()
                })
                .unwrap_or_default()
        };
        assert_eq!(
            backlinks_from_cache(&notes, &cache, &target, &resolve, &canvas),
            vec![notes[0].clone(), notes[2].clone(), notes[3].clone()]
        );
    }

    #[test]
    fn classify_path_separates_hidden_content_and_structural_events() {
        let root = temp_root("classify");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::create_dir_all(root.join("private")).unwrap();
        let known_file = root.join("note.md");
        std::fs::write(&known_file, "body").unwrap();
        let new_file = root.join("new.md");
        std::fs::write(&new_file, "body").unwrap();
        let mut known = HashSet::new();
        known.insert(known_file.clone());

        let filters = IgnoreFilters::from_settings(&["private".to_string()]);
        {
            let classify = |path: &Path| classify_path(&root, path, &filters, &known);
            assert!(matches!(
                classify(&root.join(".git/config")),
                PathChange::Ignore
            ));
            assert!(matches!(
                classify(&root.join("node_modules/x.js")),
                PathChange::Ignore
            ));
            assert!(matches!(
                classify(&root.join("private/note.md")),
                PathChange::Ignore
            ));
            assert!(matches!(classify(&known_file), PathChange::Content));
            assert!(matches!(classify(&new_file), PathChange::Structural));
            assert!(matches!(
                classify(&root.join("sub")),
                PathChange::Structural
            ));
            assert!(matches!(
                classify(&root.join("gone.md")),
                PathChange::Structural
            ));
        }
        known.insert(root.join("gone.md"));
        assert!(matches!(
            classify_path(&root, &root.join("gone.md"), &filters, &known),
            PathChange::Structural
        ));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn external_file_watch_burst_coalesces_legacy_markers_and_reordered_paths() {
        use notify::{Event, EventKind};
        let root = temp_root("external-burst");
        let note = root.join("Plan.md");
        let marker = root.join(".Plan.md.icloud");
        let other = root.join("Other.md");
        std::fs::write(&marker, "metadata").unwrap();
        std::fs::write(&other, "#other").unwrap();
        let known = HashSet::from([note.clone(), other.clone()]);
        let filters = IgnoreFilters::default();
        let event = |path: &Path| Event::new(EventKind::Any).add_path(path.to_owned());
        let mut batch = vec![event(&marker), event(&other), event(&note), event(&other)];
        for _ in 0..2 {
            let (mut paths, full, rescan) = super::watcher_changes(&root, &batch, &filters, &known);
            paths.sort();
            assert_eq!(paths, vec![other.clone(), note.clone()]);
            assert!(full && !rescan);
            batch.reverse();
        }
        let index = super::collect_files(&root, &filters);
        assert!(index.incomplete);
        assert_eq!(index.pending, vec![note.clone()]);
        assert_eq!(index.notes, vec![other]);
        assert!(index.attachment_paths.is_empty());
        std::fs::rename(marker, &note).unwrap();
        assert!(!super::watcher_changes(&root, &batch, &filters, &known).1);
        let rescan = Event::new(EventKind::Any);
        assert!(super::watcher_changes(&root, &[rescan], &filters, &known).2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn one_note_written_in_place_is_read_after_the_short_wait() {
        use notify::{Event, EventKind};
        let root = temp_root("quick-settle");
        let (note, other, new) = (
            root.join("Plan.md"),
            root.join("Other.md"),
            root.join("New.md"),
        );
        for path in [&note, &other, &new] {
            std::fs::write(path, "text").unwrap();
        }
        std::fs::create_dir(root.join(".rista")).unwrap();
        let history = root.join(".rista/history.json");
        std::fs::write(&history, "{}").unwrap();
        let known = HashSet::from([note.clone(), other.clone()]);
        let filters = IgnoreFilters::default();
        let event = |path: &Path| Event::new(EventKind::Any).add_path(path.to_owned());
        let quick = |batch: &[Event]| super::settles_quickly(&root, batch, &filters, &known);
        // An editor may report one write several times, and the app's own
        // files beside it do not count.
        assert!(quick(&[event(&note), event(&note), event(&history)]));
        assert!(quick(&[event(&history)]));
        // Two notes, a file the index has not seen, a removed note and an
        // event with no path each start a burst.
        assert!(!quick(&[event(&note), event(&other)]));
        assert!(!quick(&[event(&new)]));
        std::fs::remove_file(&other).unwrap();
        assert!(!quick(&[event(&other)]));
        assert!(!quick(&[event(&note), Event::new(EventKind::Any)]));
        // Many names are a burst before any of them is looked at.
        let ignored: Vec<Event> = (0..=super::QUICK_PATHS)
            .map(|i| event(&root.join(format!(".rista/cache-{i}.json"))))
            .collect();
        assert!(!quick(&ignored));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn external_file_move_across_batches_repairs_linked_notes_and_preserves_attachments() {
        use super::{collect_files, external_move::detect};
        use crate::vault_move::{MovePlan, Unsaved};
        let root = temp_root("external-move").canonicalize().unwrap();
        std::fs::create_dir(root.join("Logbook")).unwrap();
        std::fs::create_dir(root.join("Assets")).unwrap();
        let report = root.join("Logbook/Report.md");
        let route = root.join("Logbook/Route.md");
        let signal = root.join("Assets/signal.svg");
        let original = include_str!("../docs/fixtures/External recovery/Logbook/Report.md");
        let svg = include_bytes!("../docs/fixtures/External recovery/Assets/signal.svg");
        std::fs::write(&report, original).unwrap();
        std::fs::write(
            &route,
            include_bytes!("../docs/fixtures/External recovery/Logbook/Route.md"),
        )
        .unwrap();
        std::fs::write(&signal, svg).unwrap();
        let filters = IgnoreFilters::default();
        let scan = || collect_files(&root, &filters).identities;
        let before = scan();
        let stage = root.join(".in-transit");
        let dest = root.join("Voyage.md");
        std::fs::rename(&route, &stage).unwrap();
        let between = scan();
        let mut missing = HashMap::new();
        assert!(detect(before, &between, &mut missing).is_empty());
        std::fs::rename(&stage, &dest).unwrap();
        let mut moves = detect(between, &scan(), &mut missing);
        assert_eq!(moves.len(), 1);
        let moved = moves.pop().unwrap();
        assert_eq!(moved.from, route);
        assert_eq!(moved.to, dest);
        let dirty = Unsaved {
            path: report.clone(),
            text: "unsaved".into(),
        };
        assert!(MovePlan::repair_external(&root, &moved, &filters, &[dirty]).is_err());
        assert_eq!(std::fs::read_to_string(&report).unwrap(), original);
        let changed = MovePlan::repair_external(&root, &moved, &filters, &[]).unwrap();
        assert!(changed.contains(&report) && changed.contains(&dest));
        let text = std::fs::read_to_string(&report).unwrap();
        assert!(text.contains("[[Voyage]]") && text.contains("../Voyage.md#Pier"));
        assert!(std::fs::read_to_string(&dest)
            .unwrap()
            .contains("](Assets/signal.svg)"));
        assert_eq!(
            std::fs::read(&crate::history::snapshots(&root, &report)[0].1).unwrap(),
            original.as_bytes()
        );
        let before = scan();
        let lamp = root.join("Assets/lamp.svg");
        std::fs::rename(&signal, &lamp).unwrap();
        let moved = detect(before, &scan(), &mut missing).pop().unwrap();
        std::fs::write(&signal, "new file").unwrap();
        assert!(MovePlan::repair_external(&root, &moved, &filters, &[]).is_err());
        assert_eq!(std::fs::read(&signal).unwrap(), b"new file");
        std::fs::remove_file(&signal).unwrap();
        assert_eq!(
            MovePlan::repair_external(&root, &moved, &filters, &[])
                .unwrap()
                .len(),
            2
        );
        assert_eq!(std::fs::read(&lamp).unwrap(), svg);
        assert!(std::fs::read_to_string(&report)
            .unwrap()
            .contains("../Assets/lamp.svg"));
        assert!(detect(scan(), &scan(), &mut missing).is_empty());
        let before = scan();
        std::fs::copy(&lamp, root.join("copy.svg")).unwrap();
        std::fs::remove_file(lamp).unwrap();
        assert!(detect(before, &scan(), &mut missing).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn content_stamp_tracks_writes_and_missing_files() {
        let root = temp_root("stamp");
        let file = root.join("note.md");
        std::fs::write(&file, "one").unwrap();
        let first = content_stamp(&file).unwrap();
        std::fs::write(&file, "two-and-longer").unwrap();
        assert_ne!(first, content_stamp(&file).unwrap());
        std::fs::remove_file(&file).unwrap();
        assert_eq!(content_stamp(&file), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn removed_directories_require_a_tree_rebuild() {
        let root = temp_root("removed-directories");
        let empty = root.join("empty");
        let populated = root.join("populated");
        std::fs::create_dir(&empty).unwrap();
        std::fs::create_dir(&populated).unwrap();
        let note = populated.join("note.md");
        std::fs::write(&note, "body").unwrap();
        let known = HashSet::from([note]);
        std::fs::remove_dir(&empty).unwrap();
        std::fs::remove_dir_all(&populated).unwrap();
        for directory in [&empty, &populated] {
            assert!(matches!(
                classify_path(&root, directory, &IgnoreFilters::default(), &known),
                PathChange::Structural
            ));
        }
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn cached_backlinks_preserve_markdown_delimiter_semantics() {
        for source in [
            "``[[Code]]`` [[Real]]",
            "literal ` then [[Real]]",
            "```outer\n[[Code]]\n````\n[[Real]]",
            "---\n\n[[Real]]",
            "    [[Code]]\n\n[[Real]]",
        ] {
            assert_eq!(wiki_targets(source), vec!["Real"], "{source:?}");
        }
    }
}

#[cfg(test)]
mod link_diagnostics_tests {
    use std::path::PathBuf;

    #[test]
    fn literal_percent_before_unicode_is_not_an_escape() {
        assert_eq!(super::percent_decode("100%雪%20❄.md"), "100%雪 ❄.md");
    }

    #[test]
    fn relative_link_targets_round_trip_for_unicode_paths() {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);

        let root = std::env::temp_dir().join(format!(
            "rista-relative-links-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        let source_dir = root.join("source/深い");
        let target_dir = root.join("target");
        std::fs::create_dir_all(&source_dir).unwrap();
        std::fs::create_dir_all(&target_dir).unwrap();
        let source = source_dir.join("source.md");
        let target = target_dir.join("Å v1.2.md");
        std::fs::write(&source, "").unwrap();
        std::fs::write(&target, "").unwrap();

        assert_eq!(
            super::relative_link_path_for(&root, &source, &target).as_deref(),
            Some("../../target/Å v1.2")
        );
        assert_eq!(
            super::resolve_relative_note(&root, &source_dir, "../../target/Å v1.2"),
            Some(target.canonicalize().unwrap())
        );
        for reference in [
            "../../target/Å v1.2#section",
            "../../target/Å v1.2#^block|Label",
        ] {
            assert_eq!(
                super::resolve_relative_note(&root, &source_dir, reference),
                Some(target.canonicalize().unwrap())
            );
        }
        assert!(super::is_relative_link_path(
            "<../target/Å v1.2.md#heading>"
        ));
        assert!(!super::is_relative_link_path("target/Å v1.2.md"));
        assert!(!super::is_relative_link_path("/target/Å v1.2.md"));
        assert_eq!(
            super::relative_link_path_for(&root, &source, &root.join("target/new.v1.2.md"),)
                .as_deref(),
            Some("../../target/new.v1.2")
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn moved_notes_keep_relative_wiki_and_markdown_targets() {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);

        let root = std::env::temp_dir().join(format!(
            "rista-relative-rename-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let old_dir = root.join("old");
        let target_dir = root.join("target");
        let incoming_dir = root.join("incoming");
        std::fs::create_dir_all(&old_dir).unwrap();
        std::fs::create_dir_all(&target_dir).unwrap();
        std::fs::create_dir_all(&incoming_dir).unwrap();
        let old_source = old_dir.join("source.md");
        let target = target_dir.join("Å v1.2.md");
        let incoming = incoming_dir.join("linker.md");
        std::fs::write(&old_source, "").unwrap();
        std::fs::write(&target, "").unwrap();
        std::fs::write(&incoming, "").unwrap();

        let text = concat!(
            "[[../target/Å v1.2#section|alias]]\n",
            "[target](../target/Å%20v1.2.md#section)\n",
            "[[./source|self]]\n",
            "[self](./source.md)\n"
        );
        std::fs::write(&old_source, text).unwrap();
        std::fs::write(&incoming, "[file](../old/source.md#heading)").unwrap();
        let root = root.canonicalize().unwrap();
        let old_source = old_source.canonicalize().unwrap();
        let new_source = root.join("new/deep/source.md");
        crate::vault_move::MovePlan::prepare(
            &root,
            &old_source,
            &new_source,
            &Default::default(),
            &[],
            None,
        )
        .unwrap()
        .apply(&root)
        .unwrap();
        let text = std::fs::read_to_string(&new_source).unwrap();
        assert!(text.contains("[[../../target/Å v1.2#section|alias]]"));
        assert!(text.contains("[target](../../target/Å%20v1.2.md#section)"));
        assert!(text.contains("[[./source|self]]"));
        assert!(text.contains("[self](./source.md)"));
        assert_eq!(
            std::fs::read_to_string(&incoming).unwrap(),
            "[file](../new/deep/source.md#heading)"
        );
        for (dir, link, file) in [
            (
                new_source.parent().unwrap(),
                "../../target/Å%20v1.2.md#section",
                &target,
            ),
            (new_source.parent().unwrap(), "./source.md", &new_source),
            (
                incoming.parent().unwrap(),
                "../new/deep/source.md#heading",
                &new_source,
            ),
        ] {
            assert_eq!(
                super::markdown_target(Some(&root), dir, link)
                    .unwrap()
                    .canonicalize()
                    .unwrap(),
                file.canonicalize().unwrap()
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn attachment_index_includes_non_images_and_drops_removed_files() {
        let root = std::env::temp_dir().join(format!(
            "rista-attachment-index-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("attachments")).unwrap();
        let report = root.join("attachments/QA-report.txt");
        let image = root.join("attachments/image.png");
        let note = root.join("note.md");
        std::fs::write(&report, "Report").unwrap();
        std::fs::write(&image, b"image fixture").unwrap();
        std::fs::write(&note, "[[QA-report.txt]]").unwrap();
        let index = super::collect_files(&root, &super::IgnoreFilters::default());
        assert_eq!(index.attachments.get("qa-report.txt"), Some(&report));
        assert_eq!(
            index.attachments.get("attachments/qa-report.txt"),
            Some(&report)
        );
        assert_eq!(index.attachments.get("image.png"), Some(&image));
        assert_eq!(index.attachments.get("attachments/image.png"), Some(&image));
        assert_eq!(index.images.get("image.png"), Some(&image));
        let resolver = super::Vault::image_resolver_for(std::rc::Rc::new(std::cell::RefCell::new(
            index.attachments.clone(),
        )));
        assert_eq!(resolver("attachments/image.png"), Some(image.clone()));
        assert!(!index.images.contains_key("qa-report.txt"));
        assert_eq!(index.notes, vec![note]);
        std::fs::remove_file(&report).unwrap();
        let refreshed = super::collect_files(&root, &super::IgnoreFilters::default());
        assert!(!refreshed.attachments.contains_key("qa-report.txt"));
        assert!(!refreshed
            .attachments
            .contains_key("attachments/qa-report.txt"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn image_resolver_supports_live_vault_paths_without_basename_collisions() {
        let first = PathBuf::from("/vault/Assets/Grid.png");
        let second = PathBuf::from("/vault/Other/Grid.png");
        let attachments =
            std::rc::Rc::new(std::cell::RefCell::new(std::collections::HashMap::from([
                ("grid.png".to_string(), first.clone()),
                ("assets/grid.png".to_string(), first.clone()),
                ("other/grid.png".to_string(), second.clone()),
                ("report.txt".to_string(), PathBuf::from("/vault/report.txt")),
            ])));
        let resolver = super::Vault::image_resolver_for(attachments.clone());
        assert_eq!(resolver("Grid.png"), Some(first.clone()));
        assert_eq!(resolver("Assets/Grid.png"), Some(first));
        assert_eq!(resolver("Other/Grid.png"), Some(second.clone()));
        assert!(resolver("Missing/Grid.png").is_none());
        assert!(resolver("../Assets/Grid.png").is_none());
        assert!(resolver("report.txt").is_none());

        attachments.borrow_mut().remove("other/grid.png");
        attachments
            .borrow_mut()
            .insert("new/grid.png".to_string(), second.clone());
        assert!(resolver("Other/Grid.png").is_none());
        assert_eq!(resolver("New/Grid.png"), Some(second));
        attachments.borrow_mut().clear();
        assert!(resolver("Grid.png").is_none());
    }

    #[test]
    fn links_and_images_ignore_code_frontmatter_urls_and_anchors() {
        let source = "---\nexample: '[[metadata]]'\n---\n[[Note|Label]] ![[missing.png]] [file](missing.md) ![photo][pic]\n\n[pic]: photo.png\n\n`[[inline]]`\n~~~\n[[code]]\n~~~\n[web](https://example.com) [mail](mailto:a@b.com) [anchor](#here) [[#Heading]]";
        assert_eq!(
            super::local_link_targets(source),
            vec![
                ("Note".into(), true),
                ("missing.png".into(), true),
                ("missing.md".into(), false),
                ("photo.png".into(), false)
            ]
        );
    }

    #[test]
    fn ignore_filters_hide_paths_from_tree_index_and_search_snapshot() {
        let root = std::env::temp_dir().join(format!(
            "rista-ignore-index-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("private")).unwrap();
        let visible = root.join("visible.md");
        let hidden = root.join("private/hidden.md");
        std::fs::write(&visible, "visible").unwrap();
        std::fs::write(&hidden, "hidden").unwrap();
        let filters = super::IgnoreFilters::from_settings(&[
            "private".to_string(),
            "/visible\\.md$/".to_string(),
        ]);
        let index = super::collect_files(&root, &filters);
        assert!(index.notes.is_empty());
        let visible_only = super::IgnoreFilters::from_settings(&["private".to_string()]);
        let index = super::collect_files(&root, &visible_only);
        assert_eq!(index.notes, vec![visible]);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[derive(Default)]
struct FileIndex {
    identities: external_move::Files,
    pending: Vec<PathBuf>,
    notes: Vec<PathBuf>,
    images: std::collections::HashMap<String, PathBuf>,
    attachments: std::collections::HashMap<String, PathBuf>,
    attachment_paths: Vec<PathBuf>,
    /// The temporary files of saves, which are hidden.
    leftovers: Vec<PathBuf>,
    incomplete: bool,
}

/// Read the current path set even if a watcher burst is still pending.
pub(crate) fn move_files(root: &Path, filters: &IgnoreFilters) -> (Vec<PathBuf>, bool) {
    let files = collect_files(root, filters);
    let mut paths = files.notes;
    paths.extend(files.attachment_paths);
    paths.sort();
    (paths, files.incomplete)
}

fn collect_files(root: &Path, ignore_filters: &IgnoreFilters) -> FileIndex {
    let mut files = FileIndex::default();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            files.incomplete = true;
            continue;
        };
        for entry in read {
            let Ok((entry, kind)) = entry.and_then(|e| e.file_type().map(|kind| (e, kind))) else {
                files.incomplete = true;
                continue;
            };
            let path = entry.path();
            if let Some(logical) = crate::external_file::logical_path(&path) {
                if !logical.exists() && !ignore_filters.matches(root, &logical) {
                    files.incomplete = true;
                    files.pending.push(logical);
                }
                continue;
            }
            if kind.is_file()
                && path
                    .file_name()
                    .and_then(std::ffi::OsStr::to_str)
                    .is_some_and(crate::note_composer::is_temporary)
            {
                files.leftovers.push(path);
                continue;
            }
            if kind.is_symlink() || should_skip(&entry) || ignore_filters.matches(root, &path) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                files.incomplete = true;
                continue;
            };
            if crate::external_file::dataless(&meta) {
                files.incomplete = true;
                files.pending.push(path);
                continue;
            }
            if let Some(id) = external_move::identity(&meta) {
                files.identities.insert(path.clone(), id);
            }
            if kind.is_dir() {
                stack.push(path);
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase());
            match ext.as_deref() {
                Some("md" | "markdown" | "base" | "canvas") => files.notes.push(path),
                _ => {
                    files.attachment_paths.push(path.clone());
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        files
                            .attachments
                            .entry(name.to_lowercase())
                            .or_insert_with(|| path.clone());
                        if ext.as_deref().is_some_and(|ext| IMAGE_EXTS.contains(&ext)) {
                            files
                                .images
                                .entry(name.to_lowercase())
                                .or_insert_with(|| path.clone());
                        }
                    }
                    if let Some(relative) = path.strip_prefix(root).ok().and_then(|p| p.to_str()) {
                        files.attachments.insert(
                            relative
                                .replace(std::path::MAIN_SEPARATOR, "/")
                                .to_lowercase(),
                            path,
                        );
                    }
                }
            }
        }
    }
    files.notes.sort();
    files
}

/// Frontmatter keys whose value can show an image: the preview's banner keys,
/// the Cards cover keys, and any custom key a Base view names.
pub(crate) fn is_image_key(key: &str, custom: &std::collections::HashSet<String>) -> bool {
    matches!(key, "banner_icon" | "icon")
        || crate::bases::DEFAULT_COVER_KEYS.contains(&key)
        || custom.contains(key)
}

#[cfg(test)]
mod banner_path_tests {
    use super::is_image_key;

    #[test]
    fn image_keys_include_card_covers_and_custom_properties() {
        let custom = std::collections::HashSet::from(["hero".to_string()]);
        for key in [
            "banner",
            "cover",
            "banner_icon",
            "image",
            "cover_image",
            "hero",
        ] {
            assert!(is_image_key(key, &custom), "{key}");
        }
        assert!(!is_image_key("title", &custom));
    }
}
