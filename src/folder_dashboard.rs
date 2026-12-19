use super::*;
use crate::folder::{
    self,
    home::{Preferences, Section},
    Kind,
};

use gpui_kit::component::text::TextViewState;

#[path = "folder_personal.rs"]
mod personal;

pub(super) struct FolderPage {
    pub path: PathBuf,
    pub scroll: ScrollHandle,
    contents: std::io::Result<folder::Contents>,
    introduction: Option<Entity<TextViewState>>,
    /// What `introduction` was built from — reused across reloads and
    /// watcher refreshes so the markdown re-parse only happens when the
    /// note, its text, the active theme, or the vault index changed.
    introduction_source: Option<IntroductionSource>,
    introduction_error: bool,
    banner: Option<preview::BannerSpec>,
    folds: preview::CalloutFolds,
    embeds: preview::EmbedViews,
    query_embeds: preview::QueryEmbedViews,
    pdf_embeds: preview::PdfEmbedViews,
    metadata: folder::Metadata,
    config: folder::Dashboard,
    cards: Vec<FolderCard>,
    pub pages: [usize; 7],
    /// A tool that takes the page in place of the folder: the agenda or
    /// vault care. The path is then the vault itself.
    pub tool: Option<PageTool>,
}

/// A view that is shown as a page, the way a folder is.
#[derive(Clone)]
pub(super) struct PageTool {
    pub kind: ToolKind,
    pub view: AnyView,
    /// Where the keyboard goes when the page opens, so Tab goes on inside it.
    pub focus: FocusHandle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToolKind {
    Agenda,
    Care,
}

#[derive(Clone)]
struct IntroductionSource {
    note: PathBuf,
    raw: String,
    theme: (String, String, bool),
    index_epoch: u64,
}

impl IntroductionSource {
    fn can_reuse(
        &self,
        note: &Path,
        raw: &str,
        theme: &(String, String, bool),
        index_epoch: u64,
    ) -> bool {
        self.note == note
            && self.raw == raw
            && &self.theme == theme
            && self.index_epoch == index_epoch
    }
}

impl FolderPage {
    pub(super) fn contents(&self) -> Option<&folder::Contents> {
        self.contents.as_ref().ok()
    }

    /// The opening words of a file on the page, and when it last changed.
    pub(super) fn glimpse(&self, path: &Path) -> Option<(&str, Option<SystemTime>)> {
        self.cards
            .iter()
            .find(|card| card.path == path)
            .map(|card| (card.metadata.description.as_str(), card.modified))
    }

    /// A page for a tool. It reads nothing from the folder.
    fn for_tool(path: PathBuf, scroll: ScrollHandle, tool: PageTool) -> Self {
        Self {
            metadata: folder::Metadata::parse("", ""),
            path,
            scroll,
            contents: Err(std::io::Error::other("a tool page lists no files")),
            introduction: None,
            introduction_source: None,
            introduction_error: false,
            banner: None,
            folds: preview::CalloutFolds::default(),
            embeds: preview::EmbedViews::default(),
            query_embeds: preview::QueryEmbedViews::default(),
            pdf_embeds: preview::PdfEmbedViews::default(),
            config: folder::Dashboard::default(),
            cards: Vec::new(),
            pages: [0; 7],
            tool: Some(tool),
        }
    }
}

struct FolderCard {
    path: PathBuf,
    kind: Kind,
    pin_order: Option<usize>,
    metadata: folder::Metadata,
    banner: Option<preview::BannerSpec>,
    modified: Option<SystemTime>,
    /// Notes below a folder, at any depth.
    count: usize,
    /// Other files directly in a folder, counted when it holds no notes.
    files: usize,
}

fn folder_icon(metadata: &folder::Metadata, fallback: assets::IconName, cx: &App) -> AnyElement {
    if let Some(icon) = metadata.icon.as_deref() {
        if let Some(path) = crate::note_icons::icon_path(icon) {
            return svg()
                .path(path)
                .size_5()
                .text_color(cx.theme().muted_foreground)
                .into_any_element();
        }
        return div().text_lg().child(icon.to_string()).into_any_element();
    }
    Icon::new(fallback)
        .size_5()
        .text_color(cx.theme().muted_foreground)
        .into_any_element()
}

impl Workspace {
    pub(crate) fn tr(&self, en: &'static str, nb: &'static str) -> &'static str {
        self.settings.language.text(en, nb)
    }

    pub(super) fn load_folder_page(
        &self,
        path: PathBuf,
        scroll: ScrollHandle,
        cx: &mut Context<Self>,
    ) -> FolderPage {
        // A reload keeps the tool that has the page.
        if let Some(tool) = self
            .folder
            .as_ref()
            .filter(|page| page.path == path)
            .and_then(|page| page.tool.clone())
        {
            return FolderPage::for_tool(path, scroll, tool);
        }
        let contents = folder::read(&path).map(|mut contents| {
            contents.entries.retain(|entry| {
                entry.kind == Kind::Folder
                    || crate::file_preview::visible(&entry.path, self.settings.show_other_files)
            });
            contents
        });
        let mut introduction = None;
        let mut introduction_source = None;
        let mut introduction_error = false;
        let mut banner = None;
        let mut metadata =
            folder::Metadata::parse("", &path.file_name().unwrap_or_default().to_string_lossy());
        let mut config = folder::Dashboard::default();
        let theme_key = (
            self.settings.dark_theme.clone(),
            self.settings.light_theme.clone(),
            // The active appearance picks which palette `MarkColors` bakes in.
            cx.theme().is_dark(),
        );
        if let Some(note) = contents.as_ref().ok().and_then(|c| c.introduction.as_ref()) {
            // Prefer the open buffer; navigating away must never show stale saved text.
            let raw = self
                .docs
                .iter()
                .find(|d| d.entity.read(cx).path == *note)
                .map(|d| Ok(d.entity.read(cx).editor.read(cx).value().to_string()))
                .unwrap_or_else(|| std::fs::read_to_string(note));
            match raw {
                Ok(raw) => {
                    metadata = folder::Metadata::parse(&raw, &metadata.title);
                    if !crate::properties::properties(&raw)
                        .iter()
                        .any(|(key, _)| key == "description")
                    {
                        metadata.description.clear();
                    }
                    config = folder::dashboard(&raw);
                    let vault = self.vault.read(cx);
                    let resolver = vault.image_resolver();
                    let index_epoch = vault.index_epoch();
                    banner = preview::banner_spec(&raw, &path, &*resolver);
                    // A structural index change may resolve a missing
                    // image or remove an existing one even when the raw
                    // introduction is unchanged.
                    let reused = self.folder.as_ref().and_then(|page| {
                        let source = page.introduction_source.as_ref()?;
                        let entity = page.introduction.as_ref()?;
                        source
                            .can_reuse(note, &raw, &theme_key, index_epoch)
                            .then(|| (source.clone(), entity.clone()))
                    });
                    if let Some((source, entity)) = reused {
                        introduction = Some(entity);
                        introduction_source = Some(source);
                    } else {
                        let body = folder::introduction_body(&raw, &metadata.title);
                        let marks = preview::MarkColors::from_theme(cx.theme());
                        let text = preview::preprocess(
                            body,
                            note,
                            vault.root.as_deref(),
                            &*resolver,
                            &marks,
                        );
                        if !body.trim().is_empty() {
                            introduction = Some(cx.new(|cx| TextViewState::markdown(&text, cx)));
                        }
                        introduction_source = Some(IntroductionSource {
                            note: note.clone(),
                            raw,
                            theme: theme_key.clone(),
                            index_epoch,
                        });
                    }
                }
                Err(_) => introduction_error = true,
            }
        }
        let vault = self.vault.read(cx);
        let resolver = vault.image_resolver();
        // Compute pin ranks once per snapshot. The first occurrence wins,
        // matching the previous linear search even for repeated filenames.
        let pins: HashMap<_, _> = config
            .pinned
            .iter()
            .enumerate()
            .rev()
            .map(|(i, name)| (path.join(name), i))
            .collect();
        let cards = contents
            .as_ref()
            .map(|contents| {
                contents
                    .entries
                    .iter()
                    .filter(|entry| Some(&entry.path) != contents.introduction.as_ref())
                    .map(|entry| {
                        let note = if entry.kind == Kind::Folder {
                            let conventional = folder::introduction_path(&entry.path);
                            if conventional.is_file() {
                                conventional
                            } else {
                                entry.path.join("README.md")
                            }
                        } else {
                            entry.path.clone()
                        };
                        let raw = if matches!(entry.kind, Kind::Folder | Kind::Note) {
                            self.docs
                                .iter()
                                .find(|d| d.entity.read(cx).path == note)
                                .map(|d| d.entity.read(cx).editor.read(cx).value().to_string())
                                .unwrap_or_else(|| folder::summary(&note))
                        } else {
                            String::new()
                        };
                        let fallback =
                            if matches!(entry.kind, Kind::Folder | Kind::Other | Kind::Image) {
                                entry.name.clone()
                            } else {
                                entry
                                    .path
                                    .file_stem()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned()
                            };
                        let count = if entry.kind == Kind::Folder {
                            vault
                                .notes
                                .iter()
                                .filter(|p| p.starts_with(&entry.path))
                                .count()
                        } else {
                            0
                        };
                        FolderCard {
                            path: entry.path.clone(),
                            kind: entry.kind,
                            pin_order: pins.get(&entry.path).copied(),
                            metadata: folder::Metadata::parse(&raw, &fallback),
                            banner: if entry.kind == Kind::Image {
                                Some(preview::BannerSpec {
                                    source: preview::BannerSource::File(entry.path.clone()),
                                    y: None,
                                    icon: None,
                                })
                            } else {
                                preview::banner_spec(
                                    &raw,
                                    note.parent().unwrap_or(&path),
                                    &*resolver,
                                )
                            },
                            modified: std::fs::metadata(&entry.path)
                                .and_then(|m| m.modified())
                                .ok(),
                            count,
                            files: if entry.kind == Kind::Folder && count == 0 {
                                folder::read(&entry.path).map_or(0, |inside| {
                                    inside
                                        .entries
                                        .iter()
                                        .filter(|file| file.kind != Kind::Folder)
                                        .filter(|file| {
                                            crate::file_preview::visible(
                                                &file.path,
                                                self.settings.show_other_files,
                                            )
                                        })
                                        .count()
                                })
                            } else {
                                0
                            },
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        FolderPage {
            path,
            scroll,
            contents,
            introduction,
            introduction_source,
            introduction_error,
            banner,
            folds: preview::CalloutFolds::default(),
            embeds: preview::EmbedViews::default(),
            query_embeds: preview::QueryEmbedViews::default(),
            pdf_embeds: preview::PdfEmbedViews::default(),
            metadata,
            config,
            cards,
            pages: [0; 7],
            tool: None,
        }
    }

    pub(super) fn open_folder_page(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.vault.read(cx).root.clone() else {
            return;
        };
        // No file reveal here: opening a page must not change disclosure state.
        let path = path.canonicalize().unwrap_or(path);
        if !path.starts_with(&root) {
            return;
        }
        self.folder_search
            .update(cx, |input, cx| input.set_value("", window, cx));
        // Leave a tool page first, or the reload below would keep it.
        self.folder = None;
        self.folder = Some(self.load_folder_page(path.clone(), ScrollHandle::new(), cx));
        self.active = None;
        self.graph = None;
        self.peek = None;
        // The Inbox before its first capture has no folder to go back to.
        if path.is_dir() {
            self.record_nav(&path);
        }
        self.persist_tabs(cx);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// Show a tool as a page, where the editor is.
    pub(super) fn open_tool_page(
        &mut self,
        tool: PageTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.vault.read(cx).root.clone() else {
            self.note_status(self.tr("Open a folder first", "Åpne en mappe først"), cx);
            return;
        };
        tool.focus.focus(window, cx);
        self.folder = Some(FolderPage::for_tool(root, ScrollHandle::new(), tool));
        self.active = None;
        self.graph = None;
        self.peek = None;
        self.persist_tabs(cx);
        cx.notify();
    }

    /// The tool on the page, if the page is not a folder.
    pub(super) fn tool_page(&self) -> Option<ToolKind> {
        self.folder.as_ref()?.tool.as_ref().map(|tool| tool.kind)
    }

    fn edit_folder_introduction(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let note = self
            .folder
            .as_ref()
            .and_then(|p| p.contents.as_ref().ok())
            .and_then(|c| c.introduction.clone())
            .unwrap_or_else(|| folder::introduction_path(&path));
        if !note.exists() {
            use std::io::Write;
            let result = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&note)
                .and_then(|mut f| {
                    writeln!(
                        f,
                        "# {}\n",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    )
                });
            if result.is_err() {
                self.note_problem(
                    self.tr(
                        "Could not create the introduction",
                        "Kunne ikke opprette introduksjonen",
                    ),
                    cx,
                );
                return;
            }
            self.vault.update(cx, |v, cx| v.refresh(cx));
        }
        self.set_view_mode(ViewMode::Source, window, cx);
        self.open_document(note, window, cx);
    }

    pub(super) fn folder_breadcrumb(&self, path: &Path, cx: &mut Context<Self>) -> Div {
        let root = self.vault.read(cx).root.clone().unwrap_or_default();
        let mut crumbs = vec![root.clone()];
        if let Ok(relative) = path.strip_prefix(&root) {
            let mut target = root;
            for part in relative.components() {
                target.push(part);
                crumbs.push(target.clone());
            }
        }
        let last = crumbs.len() - 1;
        h_flex()
            .max_w_full()
            .flex_wrap()
            .ml(px(-4.))
            .items_center()
            .children(
                crumbs
                    .into_iter()
                    .enumerate()
                    .map(|(ix, target)| self.folder_crumb(ix, target, ix == last, cx)),
            )
    }

    pub(super) fn render_folder_page(
        &self,
        page: &FolderPage,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui = Metrics::get(cx);
        if let Some(tool) = &page.tool {
            return div()
                .size_full()
                .child(tool.view.clone())
                .into_any_element();
        }
        if self.is_inbox_page(page, cx) {
            return self.render_inbox_page(page, cx);
        }
        let prefs = self.folder_preferences(page, cx);
        if prefs.files.unwrap_or(self.settings.folder_file_list) {
            return self.render_folder_files(page, &prefs, cx);
        }
        let layout = prefs.layout.unwrap_or(page.config.layout);
        let root = self.vault.read(cx).root.as_deref() == Some(&page.path);
        let muted_foreground = cx.theme().muted_foreground;
        let path = page.path.clone();
        let title = page.metadata.title.clone();
        let mut content = v_flex()
            .w_full()
            .max_w(px(crate::workspace_design::PAGE_WIDTH))
            .gap(ui.inset)
            .px(ui.margin)
            .pt(ui.inset)
            .pb(ui.margin)
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(folder_icon(
                        &page.metadata,
                        assets::IconName::FolderOpen,
                        cx,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_2xl()
                            .font_semibold()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_caption()
                            .text_color(muted_foreground)
                            .child(if root {
                                self.tr("Vault home", "Hvelvets startside")
                            } else {
                                self.tr("This folder and subfolders", "Denne mappen og undermapper")
                            }),
                    ),
            )
            .when(!page.metadata.description.is_empty(), |d| {
                d.child(
                    div()
                        .text_label()
                        .text_color(muted_foreground)
                        .child(page.metadata.description.clone()),
                )
            })
            .child(
                h_flex()
                    .gap(ui.gap)
                    .flex_wrap()
                    .child(
                        Button::new("folder-new-note")
                            .ghost()
                            .min_h(ui.target)
                            .small()
                            .icon(assets::IconName::FilePlus)
                            .label(self.tr("New note", "Nytt notat"))
                            .on_click(cx.listener({
                                let path = path.clone();
                                move |this, _, window, cx| {
                                    this.set_view_mode(ViewMode::Source, window, cx);
                                    this.new_file_in(path.clone(), window, cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("folder-new-folder")
                            .ghost()
                            .min_h(ui.target)
                            .small()
                            .icon(assets::IconName::FolderPlus)
                            .label(self.tr("New folder", "Ny mappe"))
                            .on_click(cx.listener({
                                let path = path.clone();
                                move |this, _, window, cx| {
                                    let label = this.tr("New folder", "Ny mappe");
                                    let mut target = path.join(label);
                                    let mut n = 2;
                                    while target.exists() {
                                        target = path.join(format!("{label} {n}"));
                                        n += 1;
                                    }
                                    match std::fs::create_dir(&target) {
                                        Ok(()) => {
                                            this.vault.update(cx, |v, cx| v.refresh(cx));
                                            this.open_folder_page(target, window, cx);
                                        }
                                        Err(_) => this.note_problem(
                                            this.tr(
                                                "Could not create the folder",
                                                "Kunne ikke opprette mappen",
                                            ),
                                            cx,
                                        ),
                                    }
                                }
                            })),
                    )
                    .child(
                        ui.tool(
                            "folder-introduction",
                            assets::IconName::SquarePen,
                            self.tr("Edit shared introduction", "Rediger felles introduksjon"),
                        )
                        .on_click(cx.listener({
                            let path = path.clone();
                            move |this, _, window, cx| {
                                this.edit_folder_introduction(path.clone(), window, cx);
                            }
                        })),
                    )
                    .when(page.contents.is_ok(), |row| {
                        row.child(self.folder_search_controls(page, cx))
                    }),
            );
        let mut introduction = None;
        if let Some(intro) = &page.introduction {
            let view = cx.entity();
            let catalog = cx
                .try_global::<crate::style_snippets::StyleSnippetCatalog>()
                .map(|catalog| catalog.snapshot.clone());
            let style = catalog
                .as_ref()
                .map(|catalog| {
                    crate::style_snippets::resolve(
                        catalog,
                        &self.settings.enabled_style_snippets,
                        &[],
                        cx.theme().is_dark(),
                    )
                })
                .unwrap_or_default();
            let context = preview::PreviewCtx {
                properties_visibility: self.settings.properties_visibility,
                language: self.settings.language,
                vault: self.vault.clone(),
                workspace: cx.weak_entity(),
                views: page.embeds.clone(),
                query_views: page.query_embeds.clone(),
                pdf_views: page.pdf_embeds.clone(),
                images: None,
                doc_path: page
                    .contents
                    .as_ref()
                    .ok()
                    .and_then(|c| c.introduction.clone()),
                depth: 0,
                line_offset: 0,
                live_mode: false,
                style: std::sync::Arc::new(style),
                catalog,
                enabled_style_snippets: self.settings.enabled_style_snippets.clone(),
            };
            introduction = Some(
                TextView::new(intro)
                    .markdown_extensions(preview::extensions(&page.folds, Some(&context), false))
                    .selectable(true)
                    .scrollable(false)
                    .w_full()
                    .on_link_click(move |link, _, window, cx| {
                        if let Some(target) = link.strip_prefix("wiki:") {
                            view.update(cx, |this, cx| this.open_wikilink(target, window, cx));
                        } else {
                            cx.open_url(link);
                        }
                    })
                    .into_any_element(),
            );
        }
        if page.introduction_error {
            content = content.child(
                div()
                    .text_label()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.tr(
                        "Could not read the introduction",
                        "Kunne ikke lese introduksjonen",
                    )),
            );
        }
        match &page.contents {
            Err(_) => {
                content = content.child(div().text_label().child(self.tr(
                    "This folder is unavailable. Use the breadcrumbs to go back.",
                    "Denne mappen er utilgjengelig. Bruk mappestien for å gå tilbake.",
                )))
            }
            Ok(contents) => {
                content = content.children(self.folder_filter_chips(page, cx));
                if contents.entries.is_empty() {
                    content = content.child(
                        v_flex()
                            .gap(ui.gap)
                            .py(ui.margin)
                            .child(div().font_medium().child(
                                self.tr("A place for your next idea", "Et sted for din neste idé"),
                            ))
                            .child(
                                div()
                                    .text_label()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(self.tr(
                                        "Create a note or add files to this folder.",
                                        "Opprett et notat eller legg filer i denne mappen.",
                                    )),
                            ),
                    );
                }
                let query = self.folder_search.read(cx).value().to_string();
                let filtered = !query.is_empty()
                    || !page.config.tag.is_empty()
                    || !page.config.status.is_empty();
                let mut matched = false;
                // Compare against indexed paths only. Avoid resolving filesystem
                // components on every frame, and keep date changes live.
                let today = self.vault.read(cx).root.as_ref().and_then(|root| {
                    self.period_relative(Period::Day, chrono::Local::now().date_naive())
                        .map(|name| root.join(name))
                });
                let visits = if filtered {
                    personal::Visits::default()
                } else {
                    self.visits(page, &prefs, cx)
                };
                for item in prefs.sections().into_iter().filter(|s| prefs.visible(*s)) {
                    let (section, kind, is_pinned) = match item {
                        Section::Pinned => (0, Kind::Note, true),
                        Section::Folders => (1, Kind::Folder, false),
                        Section::Notes => (2, Kind::Note, false),
                        Section::Databases => (3, Kind::Database, false),
                        Section::Images => (4, Kind::Image, false),
                        Section::Other => (5, Kind::Other, false),
                        Section::Introduction => {
                            content = content.children(introduction.take());
                            continue;
                        }
                        _ => {
                            if !filtered {
                                content = content.children(self.shortcut_section(
                                    page,
                                    &prefs,
                                    item,
                                    &visits,
                                    today.as_deref(),
                                    cx,
                                ));
                            }
                            continue;
                        }
                    };
                    let mut entries: Vec<_> = page
                        .cards
                        .iter()
                        .filter(|e| e.kind == kind)
                        .filter(|e| kind != Kind::Note || e.pin_order.is_some() == is_pinned)
                        .filter(|e| !filtered || e.metadata.matches(&query, &page.config))
                        .collect();
                    entries.sort_by(|a, b| {
                        if is_pinned {
                            a.pin_order.cmp(&b.pin_order)
                        } else if page.config.sort == folder::Sort::Modified {
                            b.modified.cmp(&a.modified).then(a.path.cmp(&b.path))
                        } else if page.config.sort == folder::Sort::Type {
                            crate::file_preview::extension(&a.path)
                                .cmp(&crate::file_preview::extension(&b.path))
                                .then(
                                    a.metadata
                                        .title
                                        .to_lowercase()
                                        .cmp(&b.metadata.title.to_lowercase()),
                                )
                                .then(a.path.cmp(&b.path))
                        } else {
                            a.metadata
                                .title
                                .to_lowercase()
                                .cmp(&b.metadata.title.to_lowercase())
                                .then(a.path.cmp(&b.path))
                        }
                    });
                    if entries.is_empty() {
                        continue;
                    }
                    matched = true;
                    let count = entries.len();
                    let range = folder::page_range(count, page.pages[section]);
                    let mut group = v_flex().w_full().gap(ui.gap).child(
                        h_flex()
                            .justify_between()
                            .child(ui.section(item.label(self.settings.language), cx))
                            .child(self.folder_pagination(page, section, count, cx)),
                    );
                    let mut rows = h_flex().w_full().items_stretch().flex_wrap().gap(ui.gap);
                    for entry in &entries[range] {
                        rows = rows.child(self.folder_card(
                            entry,
                            page,
                            is_pinned,
                            visits.resume_on_pin.as_ref() == Some(&entry.path),
                            layout,
                            cx,
                        ));
                    }
                    if layout != folder::Layout::List {
                        // Empty tiles of the same measure fill the last row,
                        // so its cards keep the width of the rows above.
                        rows = rows.children((0..CARD_COLUMNS).map(|_| card_width(div()).h_0()));
                    }
                    group = group.child(rows);
                    content = content.child(group);
                }
                if !page.cards.is_empty() && !matched && filtered {
                    content = content.child(
                        div()
                            .py_6()
                            .text_label()
                            .text_color(muted_foreground)
                            .child(self.tr(
                                "No matching pages. Clear search or filters.",
                                "Ingen treff. Tøm søk eller filtre.",
                            )),
                    );
                }
            }
        }
        v_flex()
            .size_full()
            .tab_group()
            .child(self.folder_header(page, &prefs, !root, cx))
            .child(
                div()
                    .id("folder-page-scroll")
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_y_scroll()
                    .track_scroll(&page.scroll)
                    .child(
                        v_flex()
                            .w_full()
                            .items_center()
                            .when_some(page.banner.clone(), |d, banner| {
                                d.child(render_banner(
                                    &banner,
                                    div()
                                        .max_w(px(crate::workspace_design::PAGE_WIDTH))
                                        .px(ui.margin),
                                    cx,
                                ))
                            })
                            .child(content),
                    )
                    .vertical_scrollbar(&page.scroll),
            )
            .into_any_element()
    }

    fn render_folder_files(
        &self,
        page: &FolderPage,
        prefs: &Preferences,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui = Metrics::get(cx);
        let file_sort = prefs.file_sort.unwrap_or(self.settings.tree_sort);
        let query = self.folder_search.read(cx).value().to_lowercase();
        let filter = self.vault.read(cx).explorer_filter;
        let mut entries: Vec<_> = page
            .contents
            .as_ref()
            .map(|contents| {
                contents
                    .entries
                    .iter()
                    .filter(|entry| entry.name.to_lowercase().contains(&query))
                    .filter(|entry| entry.kind == Kind::Folder || filter.accepts(&entry.path))
                    .map(|entry| (entry, std::fs::metadata(&entry.path).ok()))
                    .collect()
            })
            .unwrap_or_default();
        entries.sort_by(|(a, am), (b, bm)| {
            (b.kind == Kind::Folder)
                .cmp(&(a.kind == Kind::Folder))
                .then_with(|| {
                    if a.kind == Kind::Folder {
                        return a.name.to_lowercase().cmp(&b.name.to_lowercase());
                    }
                    match file_sort {
                        TreeSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                        TreeSort::Type => crate::file_preview::extension(&a.path)
                            .cmp(&crate::file_preview::extension(&b.path)),
                        TreeSort::Modified => bm
                            .as_ref()
                            .and_then(|m| m.modified().ok())
                            .cmp(&am.as_ref().and_then(|m| m.modified().ok())),
                        TreeSort::Size => bm
                            .as_ref()
                            .map(|m| m.len())
                            .cmp(&am.as_ref().map(|m| m.len())),
                    }
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                })
        });
        let mut header = h_flex()
            .w_full()
            .px_2()
            .gap_3()
            .min_h(ui.row)
            .border_b_1()
            .border_color(cx.theme().border);
        for (ix, (sort, en, nb, width)) in [
            (TreeSort::Name, "Name", "Navn", 0.),
            (TreeSort::Type, "Type", "Type", 80.),
            (TreeSort::Modified, "Modified", "Endret", 140.),
            (TreeSort::Size, "Size", "Størrelse", 80.),
        ]
        .into_iter()
        .enumerate()
        {
            header = header.child(
                div()
                    .when(width == 0., |d| d.flex_1().min_w_0().pl_6())
                    .when(width > 0., |d| d.w(px(width)))
                    .child(
                        div()
                            .id(("file-column", ix))
                            .named_action(self.tr(en, nb), cx.theme().ring)
                            .w_full()
                            .flex()
                            .items_center()
                            .text_label()
                            .text_color(cx.theme().muted_foreground)
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .when(file_sort == sort, |button| button.font_semibold())
                            .child(format!(
                                "{}{}",
                                self.tr(en, nb),
                                if file_sort == sort {
                                    if matches!(sort, TreeSort::Modified | TreeSort::Size) {
                                        " ↓"
                                    } else {
                                        " ↑"
                                    }
                                } else {
                                    ""
                                }
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.sort_folder_files(sort, cx);
                            })),
                    ),
            );
        }
        let mut rows = v_flex().w_full();
        if entries.is_empty() {
            rows = rows.child(
                div()
                    .px_3()
                    .py_4()
                    .text_label()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.tr(
                        "No matching files. Check the search and file filters.",
                        "Ingen samsvarende filer. Kontroller søket og filfiltrene.",
                    )),
            );
        }
        let count = entries.len();
        let range = folder::page_range(count, page.pages[6]);
        for (ix, (entry, metadata)) in entries
            .into_iter()
            .enumerate()
            .skip(range.start)
            .take(range.len())
        {
            let path = entry.path.clone();
            let context_path = path.clone();
            let drag_path = path.clone();
            let folder = entry.kind == Kind::Folder;
            let modified = metadata
                .as_ref()
                .and_then(|m| m.modified().ok())
                .map(|time| {
                    chrono::DateTime::<chrono::Local>::from(time)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or_else(|| "—".into());
            rows = rows.child(
                h_flex()
                    .id(("file-list-row", ix))
                    .named_action(entry.name.clone(), cx.theme().ring)
                    .w_full()
                    .px_2()
                    .min_h(ui.row)
                    .gap_3()
                    .items_center()
                    .hover(|row| row.bg(cx.theme().muted))
                    .cursor_pointer()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .items_center()
                            .child(
                                Icon::new(if folder {
                                    assets::IconName::Folder
                                } else if entry.kind == Kind::Image {
                                    assets::IconName::FileImage
                                } else {
                                    assets::IconName::FileText
                                })
                                .size_4(),
                            )
                            .child(div().truncate().child(entry.name.clone())),
                    )
                    .child(
                        div()
                            .w(px(80.))
                            .truncate()
                            .text_label()
                            .text_color(cx.theme().muted_foreground)
                            .child(if folder {
                                self.tr("Folder", "Mappe").to_string()
                            } else {
                                crate::file_preview::extension(&path).to_uppercase()
                            }),
                    )
                    .child(
                        div()
                            .w(px(140.))
                            .text_label()
                            .text_color(cx.theme().muted_foreground)
                            .child(modified),
                    )
                    .child(
                        div()
                            .w(px(80.))
                            .text_label()
                            .text_color(cx.theme().muted_foreground)
                            .child(if folder {
                                "—".into()
                            } else {
                                metadata
                                    .map(|m| crate::explorer::size_label(m.len()))
                                    .unwrap_or_else(|| "—".into())
                            }),
                    )
                    .on_click(
                        cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            this.open_explorer_path(
                                path.clone(),
                                event.click_count() == 2 || event.modifiers().secondary(),
                                window,
                                cx,
                            );
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.show_file_menu(
                                context_path.clone(),
                                folder,
                                event.position,
                                window,
                                cx,
                            )
                        }),
                    )
                    .on_drag(drag_path.clone(), move |path, _, _, cx| {
                        cx.new(|_| TreeDragPreview {
                            label: path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string()
                                .into(),
                        })
                    })
                    .when(folder, |row| {
                        row.drag_over::<PathBuf>(|style, _, _, cx| style.bg(cx.theme().muted))
                            .on_drop::<PathBuf>(cx.listener(
                                move |this, source: &PathBuf, window, cx| {
                                    this.move_tree_entry(
                                        source.clone(),
                                        drag_path.clone(),
                                        window,
                                        cx,
                                    )
                                },
                            ))
                    }),
            );
        }
        v_flex()
            .size_full()
            .tab_group()
            .child(self.folder_header(page, prefs, true, cx))
            .child(
                div().px(ui.inset).py_2().child(
                    Input::new(&self.folder_search)
                        .aria_label(self.tr("Search this folder", "Søk i denne mappen"))
                        .small(),
                ),
            )
            .child(header)
            .when(count > folder::page_range(count, 0).len(), |view| {
                view.child(
                    div()
                        .px_4()
                        .py_1()
                        .child(self.folder_pagination(page, 6, count, cx)),
                )
            })
            .child(
                div()
                    .id("folder-file-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&page.scroll)
                    .child(rows),
            )
            .into_any_element()
    }

    fn folder_pagination(
        &self,
        page: &FolderPage,
        section: usize,
        total: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let first = folder::page_range(total, 0);
        if total <= first.len() {
            return div()
                .text_caption()
                .child(total.to_string())
                .into_any_element();
        }
        let range = folder::page_range(total, page.pages[section]);
        let current = range.start / first.len();
        let last = (total - 1) / first.len();
        h_flex()
            .gap_1()
            .items_center()
            .text_caption()
            .text_color(cx.theme().muted_foreground)
            .child(format!(
                "{}–{} {} {total}",
                range.start + 1,
                range.end,
                self.tr("of", "av")
            ))
            .children(
                [
                    ("first", "First page", "Første side", "«", 0),
                    (
                        "previous",
                        "Previous page",
                        "Forrige side",
                        "‹",
                        current.saturating_sub(1),
                    ),
                    (
                        "next",
                        "Next page",
                        "Neste side",
                        "›",
                        (current + 1).min(last),
                    ),
                    ("last", "Last page", "Siste side", "»", last),
                ]
                .into_iter()
                .map(|(id, en, nb, label, target)| {
                    let path = page.path.clone();
                    Button::new(SharedString::from(format!("folder-page-{section}-{id}")))
                        .ghost()
                        .small()
                        .label(label)
                        .named_icon(self.tr(en, nb))
                        .disabled(target == current)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(page) =
                                this.folder.as_mut().filter(|page| page.path == path)
                            {
                                page.pages[section] = target;
                                page.scroll.set_offset(point(px(0.), px(0.)));
                                cx.notify();
                            }
                        }))
                }),
            )
            .into_any_element()
    }

    fn folder_search_controls(&self, page: &FolderPage, cx: &mut Context<Self>) -> Div {
        let ui = Metrics::get(cx);
        let count =
            usize::from(!page.config.tag.is_empty()) + usize::from(!page.config.status.is_empty());
        let label = self.tr("Sort and filter", "Sorter og filtrer");
        let lang = self.settings.language;
        let view = cx.entity();
        let config = page.config.clone();
        let tags: Vec<String> = page
            .cards
            .iter()
            .flat_map(|card| card.metadata.tags.iter().cloned())
            .chain((!config.tag.is_empty()).then(|| config.tag.clone()))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let statuses: Vec<String> = page
            .cards
            .iter()
            .map(|card| card.metadata.status.clone())
            .chain(std::iter::once(config.status.clone()))
            .filter(|status| !status.is_empty())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        // Wrap the pair together, then let the field take the available width.
        h_flex()
            .gap(ui.gap)
            .max_w_full()
            .flex_grow(1.)
            .min_w_0()
            .child(
                div().w(px(180.)).flex_grow(1.).min_w_0().child(
                    Input::new(&self.folder_search)
                        .aria_label(self.tr("Search this folder", "Søk i denne mappen"))
                        .small(),
                ),
            )
            .child(
                ui.choice(
                    Button::new("folder-filter-toggle")
                        .ghost()
                        .small()
                        .icon(assets::IconName::Funnel)
                        .label(if count == 0 {
                            label.to_owned()
                        } else {
                            format!("{label} · {count}")
                        }),
                    count > 0,
                    cx,
                )
                .dropdown_menu_with_anchor(
                    gpui_kit::Anchor::TopRight,
                    move |menu, _, _| {
                        // One choice of the view. The sort and the filters are
                        // kept in the folder's introduction, for everyone.
                        let choice = |label: String,
                                  on: bool,
                                  change: Rc<dyn Fn(&mut folder::Dashboard)>| {
                        let view = view.clone();
                        PopupMenuItem::new(label)
                            .checked(on)
                            .on_click(move |_, window, _| {
                                let (view, change) = (view.clone(), change.clone());
                                window.on_next_frame(move |window, cx| {
                                    view.update(cx, |this, cx| {
                                        let Some(page) = &this.folder else {
                                            return;
                                        };
                                        let mut config = page.config.clone();
                                        change(&mut config);
                                        this.save_folder_view(config, window, cx);
                                    });
                                });
                            })
                    };
                        let mut menu = menu
                            .scrollable(true)
                            .max_h(px(380.))
                            .item(PopupMenuItem::label(lang.text("Sort by", "Sorter etter")));
                        for (sort, name) in [
                            (folder::Sort::Name, lang.text("Name", "Navn")),
                            (
                                folder::Sort::Modified,
                                lang.text("Recently edited", "Sist redigert"),
                            ),
                            (folder::Sort::Type, lang.text("File type", "Filtype")),
                        ] {
                            menu = menu.item(choice(
                                name.into(),
                                config.sort == sort,
                                Rc::new(move |config| config.sort = sort),
                            ));
                        }
                        if !tags.is_empty() {
                            menu = menu.separator().item(PopupMenuItem::label(
                                lang.text("Show only the tag", "Vis bare emneknaggen"),
                            ));
                        }
                        for tag in &tags {
                            let value = tag.clone();
                            menu = menu.item(choice(
                                format!("#{tag}"),
                                config.tag == *tag,
                                Rc::new(move |config| {
                                    config.tag = if config.tag == value {
                                        String::new()
                                    } else {
                                        value.clone()
                                    };
                                }),
                            ));
                        }
                        if !statuses.is_empty() {
                            menu = menu.separator().item(PopupMenuItem::label(
                                lang.text("Show only the status", "Vis bare statusen"),
                            ));
                        }
                        for status in &statuses {
                            let value = status.clone();
                            menu = menu.item(choice(
                                status.clone(),
                                config.status == *status,
                                Rc::new(move |config| {
                                    config.status = if config.status == value {
                                        String::new()
                                    } else {
                                        value.clone()
                                    };
                                }),
                            ));
                        }
                        if count > 0 {
                            menu = menu.separator().item(choice(
                                lang.text("Clear filters", "Tøm filtre").into(),
                                false,
                                Rc::new(|config| {
                                    config.tag.clear();
                                    config.status.clear();
                                }),
                            ));
                        }
                        menu.separator().item(PopupMenuItem::label(lang.text(
                            "Kept in the folder's introduction",
                            "Lagres i mappens introduksjon",
                        )))
                    },
                ),
            )
    }

    /// The filters that are on, each with a way to take it off.
    fn folder_filter_chips(&self, page: &FolderPage, cx: &mut Context<Self>) -> Option<Div> {
        let chips: Vec<(bool, String)> = [
            (true, page.config.tag.clone()),
            (false, page.config.status.clone()),
        ]
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .collect();
        if chips.is_empty() {
            return None;
        }
        let view = cx.entity();
        let lang = self.settings.language;
        Some(
            h_flex()
                .w_full()
                .flex_wrap()
                .gap_1()
                .children(chips.into_iter().enumerate().map(|(ix, (is_tag, value))| {
                    let view = view.clone();
                    let label = if is_tag { format!("#{value}") } else { value };
                    crate::workspace_design::removable_chip(
                        ("folder-filter-chip", ix),
                        label.clone(),
                        format!("{} {label}", lang.text("Remove filter", "Fjern filter")),
                        cx,
                        move |window, cx| {
                            view.update(cx, |this, cx| {
                                let Some(page) = &this.folder else {
                                    return;
                                };
                                let mut config = page.config.clone();
                                if is_tag {
                                    config.tag.clear();
                                } else {
                                    config.status.clear();
                                }
                                this.save_folder_view(config, window, cx);
                            });
                        },
                    )
                })),
        )
    }

    fn save_folder_view(
        &mut self,
        config: folder::Dashboard,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = &self.folder else {
            return;
        };
        let path = page.path.clone();
        let scroll = page.scroll.clone();
        let note = page
            .contents
            .as_ref()
            .ok()
            .and_then(|c| c.introduction.clone())
            .unwrap_or_else(|| folder::introduction_path(&path));
        let result = (|| -> anyhow::Result<()> {
            let doc = self
                .docs
                .iter()
                .find(|d| d.entity.read(cx).path == note)
                .map(|d| d.entity.clone());
            let raw = if let Some(doc) = &doc {
                anyhow::ensure!(!doc.read(cx).conflict, "conflict");
                doc.read(cx).editor.read(cx).value().to_string()
            } else if note.exists() {
                std::fs::read_to_string(&note)?
            } else {
                String::new()
            };
            let body = Some(folder::shared_body(&raw, &page.config, &config)?);
            if let Some(doc) = doc {
                doc.update(cx, |doc, cx| doc.set_properties(body, window, cx));
            } else {
                let updated = crate::properties::splice_frontmatter(&raw, body);
                if !note.exists() {
                    use std::io::Write;
                    std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&note)?
                        .write_all(updated.as_bytes())?;
                } else {
                    anyhow::ensure!(std::fs::read_to_string(&note)? == raw, "changed");
                    std::fs::write(&note, updated)?;
                }
            }
            Ok(())
        })();
        if result.is_err() {
            self.note_problem(self.tr("Could not save this view. Check the introduction's YAML and any external-edit conflict.", "Kunne ikke lagre visningen. Kontroller YAML i introduksjonen og eventuelle konflikter med eksterne endringer."), cx);
            return;
        }
        self.folder = Some(self.load_folder_page(path, scroll, cx));
        cx.notify();
    }

    fn folder_card(
        &self,
        card: &FolderCard,
        page: &FolderPage,
        pinned: bool,
        resume: bool,
        layout: folder::Layout,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui = Metrics::get(cx);
        let kind = card.kind;
        let target = card.path.clone();
        let icon = match kind {
            Kind::Folder => assets::IconName::FolderClosed,
            Kind::Note => assets::IconName::FileText,
            Kind::Database => assets::IconName::Database,
            Kind::Image => assets::IconName::FileImage,
            Kind::Other => assets::IconName::File,
        };
        let list = layout == folder::Layout::List;
        let gallery = layout == folder::Layout::Gallery;
        let muted = cx.theme().muted_foreground;
        let details = if kind == Kind::Folder {
            folder_count(card.count, card.files, self.settings.language)
        } else if !card.metadata.status.is_empty() {
            card.metadata.status.clone()
        } else {
            card.metadata
                .tags
                .iter()
                .take(3)
                .map(|t| format!("#{t}"))
                .collect::<Vec<_>>()
                .join("  ")
        };
        let details = (!details.is_empty()).then(|| {
            div()
                .min_w_0()
                .text_caption()
                .truncate()
                .text_color(muted)
                .child(details)
        });
        let resume = resume.then(|| {
            let path = target.clone();
            let label = Section::Continue.label(self.settings.language);
            h_flex().flex_none().child(
                Button::new("folder-resume")
                    .small()
                    .ghost()
                    .when(gallery, |button| button.min_h(ui.target))
                    .icon(assets::IconName::SquarePen)
                    .label(label)
                    .accessibility_label(format!("{label} · {}", card.metadata.title))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.continue_writing(&path, window, cx);
                    })),
            )
        });
        let title = div()
            .min_w_0()
            .truncate()
            .font_medium()
            .child(card.metadata.title.clone());
        let mut header = h_flex()
            .gap_2()
            .items_center()
            .child(folder_icon(&card.metadata, icon, cx))
            // In a list the pin follows the name. A card keeps it in the corner.
            .child(if list { title } else { title.flex_1() });
        if kind == Kind::Note {
            let relative = card
                .path
                .strip_prefix(&page.path)
                .unwrap_or(&card.path)
                .to_string_lossy()
                .into_owned();
            let action = if pinned {
                self.tr("Unpin shared page", "Løsne felles side")
            } else {
                self.tr("Pin shared page", "Fest felles side")
            };
            header = header.child(
                ui.choice(
                    ui.tool(
                        SharedString::from(format!("pin-{}", card.path.display())),
                        assets::IconName::Pin,
                        format!("{action} {}", card.metadata.title),
                    ),
                    pinned,
                    cx,
                )
                .when(!pinned, |button| button.text_color(muted.opacity(0.6)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    if let Some(page) = &this.folder {
                        let mut config = page.config.clone();
                        if pinned {
                            config.pinned.retain(|p| p != &relative);
                        } else {
                            config.pinned.push(relative.clone());
                        }
                        this.save_folder_view(config, window, cx);
                    }
                })),
            );
        }
        let mut body = v_flex()
            .gap(ui.gap)
            .text_size(ui.label)
            .when(gallery, |d| d.flex_grow(1.))
            .map(|d| {
                if list {
                    d.px_2().py_0p5()
                } else {
                    d.p(ui.inset)
                }
            });
        if list {
            // One line: the name and its pin, then what the page is at.
            body = body.child(
                header
                    .min_h(ui.row)
                    .child(div().flex_1())
                    .children(details.map(|details| details.max_w(relative(0.4))))
                    .children(resume),
            );
        } else {
            body = body.child(header);
            if !card.metadata.description.is_empty() {
                body = body.child(
                    div()
                        .max_h(px(36.))
                        .line_height(px(18.))
                        .overflow_hidden()
                        .text_caption()
                        .text_color(muted)
                        .child(card.metadata.description.clone()),
                );
            }
            if gallery {
                // Every tile has a picture area, so a row keeps one shape.
                body = body.child(match card.banner.as_ref() {
                    Some(banner) => {
                        let source: ImageSource = match &banner.source {
                            preview::BannerSource::File(p) => p.clone().into(),
                            preview::BannerSource::Remote(u) => u.clone().into(),
                        };
                        img(source)
                            .w_full()
                            .h(px(110.))
                            .rounded(cx.theme().radius)
                            .object_fit(ObjectFit::Cover)
                            .into_any_element()
                    }
                    None => div()
                        .w_full()
                        .h(px(110.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(cx.theme().radius)
                        .bg(cx.theme().muted.opacity(0.35))
                        .child(Icon::new(icon).size_6().text_color(muted.opacity(0.5)))
                        .into_any_element(),
                });
            }
            // The row stretches its tiles. Keep the status on a shared baseline
            // even when only one tile has a Continue writing action.
            if gallery && (details.is_some() || resume.is_some()) {
                body = body.child(
                    h_flex()
                        .mt_auto()
                        .min_h(ui.target)
                        .gap(ui.gap)
                        .children(details.map(|details| details.flex_1()))
                        .children(resume),
                );
            } else {
                body = body.children(details).children(resume);
            }
        }
        v_flex()
            .id(SharedString::from(format!(
                "folder-object-{}",
                target.display()
            )))
            .named_action(card.metadata.title.clone(), cx.theme().ring)
            .when(list, |d| d.w_full().rounded(cx.theme().radius))
            .when(!list, |d| {
                card_width(d)
                    .border_1()
                    .border_color(cx.theme().border.opacity(0.65))
                    .rounded(cx.theme().radius_lg)
                    .bg(cx.theme().background.opacity(0.4))
            })
            .overflow_hidden()
            .cursor_pointer()
            .hover(|s| s.bg(cx.theme().muted.opacity(0.45)))
            .child(body)
            .on_mouse_down(MouseButton::Right, {
                let path = target.clone();
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_file_menu(
                        path.clone(),
                        kind == Kind::Folder,
                        event.position,
                        window,
                        cx,
                    );
                })
            })
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                if kind == Kind::Database {
                    this.set_view_mode(ViewMode::Preview, window, cx);
                }
                if kind == Kind::Folder {
                    this.open_folder_page(target.clone(), window, cx);
                } else if ev.modifiers().secondary() {
                    this.open_document_new_tab(target.clone(), window, cx);
                } else if ev.click_count() == 2 {
                    this.open_document(target.clone(), window, cx);
                } else {
                    this.preview_document(target.clone(), window, cx);
                }
            }))
            .into_any_element()
    }
}

/// The most cards that fit side by side in the page's column.
const CARD_COLUMNS: usize = 4;

/// The measure every card and every filler in a row shares.
fn card_width<T: Styled>(card: T) -> T {
    card.w(px(228.)).flex_grow(1.).max_w(px(504.))
}

/// What a folder holds, said in the words of the sidebar: pages when it
/// has notes, files when it only has other things.
fn folder_count(notes: usize, files: usize, lang: Language) -> String {
    match (notes, files) {
        (0, 0) => lang.text("Empty", "Tom").into(),
        (0, 1) => lang.text("1 file", "1 fil").into(),
        (0, files) => format!("{files} {}", lang.text("files", "filer")),
        (1, _) => lang.text("1 page", "1 side").into(),
        (notes, _) => format!("{notes} {}", lang.text("pages", "sider")),
    }
}

#[cfg(test)]
mod introduction_cache_tests {
    use super::IntroductionSource;
    use std::path::PathBuf;

    #[test]
    fn introduction_reprocesses_when_the_resolver_index_changes() {
        let source = IntroductionSource {
            note: PathBuf::from("/vault/README.md"),
            raw: "![[photo.png]]".into(),
            theme: ("Graphite".into(), "Graphite Day".into(), true),
            index_epoch: 1,
        };
        assert!(source.can_reuse(&source.note, &source.raw, &source.theme, 1));
        // Creation, removal, or a move changes the vault index even
        // though the introduction itself remains unchanged.
        assert!(!source.can_reuse(&source.note, &source.raw, &source.theme, 2));
    }

    #[test]
    fn introduction_reprocesses_when_the_appearance_flips() {
        let source = IntroductionSource {
            note: PathBuf::from("/vault/README.md"),
            raw: "==marked==".into(),
            theme: ("Graphite".into(), "Graphite Day".into(), true),
            index_epoch: 1,
        };
        let light = ("Graphite".into(), "Graphite Day".into(), false);
        assert!(!source.can_reuse(&source.note, &source.raw, &light, 1));
    }
}
