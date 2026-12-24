//! Explicit local export of a reviewed snapshot. Closing the dialog forgets its selection.
use super::*;
use crate::{
    attachments::human_size,
    export::Style,
    publish::AssetKind,
    site::{Destination, Error, Selection, Site},
    vault::IgnoreFilters,
};
use std::sync::Arc;

struct SiteDialog {
    workspace: WeakEntity<Workspace>,
    root: PathBuf,
    filters: IgnoreFilters,
    scroll: ScrollHandle,
    language: Language,
    selection: Selection,
    dark: bool,
    review: Option<Arc<Site>>,
    preview: Option<tempfile::TempDir>,
    destination: Option<Arc<Destination>>,
    busy: bool,
    writing: bool,
    exported: bool,
    error: Option<String>,
}

impl Workspace {
    pub(super) fn open_site_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = self.settings.language;
        let note = self
            .active_document_path(cx)
            .filter(|path| crate::folder::home::is_note(path));
        let vault = self.vault.read(cx);
        let Some(root) = vault.root.as_deref().and_then(|p| p.canonicalize().ok()) else {
            self.note_status(l.text("Open a vault first", "Åpne et hvelv først"), cx);
            return;
        };
        let filters = vault.ignore_filters.clone();
        let workspace = cx.weak_entity();
        let view = cx.new(|cx| {
            let mut dialog = SiteDialog {
                workspace: workspace.clone(),
                root,
                filters,
                scroll: ScrollHandle::new(),
                language: l,
                selection: Selection::default(),
                dark: false,
                review: None,
                preview: None,
                destination: None,
                busy: false,
                writing: false,
                exported: false,
                error: None,
            };
            if let Some(note) = note {
                dialog.start_with(note, cx);
            }
            dialog
        });
        window.open_dialog(cx, move |dialog, _, cx| {
            let workspace = workspace.clone();
            let title = l.text("Export", "Eksporter");
            let dialog = if view.read(cx).writing {
                // Leaving halfway would hide an export that is still writing.
                dialog
                    .locked_dialog(title, DialogSize::Large, cx)
                    .keyboard(false)
                    .overlay_closable(false)
            } else {
                dialog.named_dialog(title, DialogSize::Large, l, cx)
            };
            dialog
                .on_ok(|_, _, _| false)
                .on_close(move |_, window, cx| {
                    let _ = workspace.update(cx, |this, cx| {
                        this.focus_active_pane_after_mount(window, cx)
                    });
                })
                .child(view.clone())
        });
    }
}

fn message(error: Error, l: Language) -> String {
    match error {
        Error::Selection => l.text(
            "Choose visible Markdown notes or a folder containing them in this vault.",
            "Velg synlige Markdown-notater eller en mappe med slike notater i dette hvelvet.",
        ).into(),
        Error::Source => l.text(
            "Some files changed or cannot be read. Check your selection and try again.",
            "Noen filer er endret eller kan ikke leses. Kontroller utvalget og prøv igjen.",
        ).into(),
        Error::Limit => l.text(
            "Select fewer notes. A site can have up to 256 pages and 128 MiB of HTML.",
            "Velg færre notater. Et nettsted kan ha opptil 256 sider og 128 MiB med HTML.",
        ).into(),
        Error::Render(source, error) => format!("{} · {}", source.display(), error.message(l)),
        Error::Folder => l.text(
            "Choose a separate local folder outside the vault and app settings. Check folder permissions.",
            "Velg en egen lokal mappe utenfor hvelvet og appinnstillingene. Kontroller tilgangene.",
        ).into(),
        Error::Conflict(name) => format!("{} · {name}", l.text(
            "Name conflict or modified page. Check this file or choose a different folder.",
            "Navnekonflikt eller endret side. Kontroller filen eller velg en annen mappe.",
        )),
        Error::Write => l.text(
            "Could not write the site. Check free space and folder access before retrying.",
            "Kunne ikke skrive nettstedet. Kontroller ledig plass og mappetilgang før du prøver igjen.",
        ).into(),
    }
}

#[derive(Clone, Copy)]
enum Pick {
    Notes,
    Folder,
    Destination,
}

impl Pick {
    fn label(self, l: Language) -> &'static str {
        match self {
            Self::Notes => l.text("Add notes…", "Legg til notater…"),
            Self::Folder => l.text("Add folder…", "Legg til mappe…"),
            Self::Destination => l.text("Choose destination…", "Velg målmappe…"),
        }
    }
}

impl SiteDialog {
    fn background<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> Result<T, Error> + Send + 'static,
        apply: fn(&mut Self, T, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = smol::unblock(work).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.scroll = ScrollHandle::new();
                this.writing = false;
                match result {
                    Ok(value) => apply(this, value, cx),
                    Err(error) => this.error = Some(message(error, this.language)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Begins with the note in front as the only page and the home page,
    /// when the site can hold it. A note that cannot be a page is left out
    /// without a message: the reader has not asked for it.
    fn start_with(&mut self, note: PathBuf, cx: &mut Context<Self>) {
        let (root, filters) = (self.root.clone(), self.filters.clone());
        cx.spawn(async move |this, cx| {
            let started = smol::unblock(move || {
                let mut selection = Selection::default();
                selection.include(&root, &[note], &filters).ok()?;
                selection.home = selection.notes.iter().next().cloned();
                Some(selection)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                // What the reader has chosen meanwhile stands.
                if let Some(selection) = started.filter(|_| this.selection.notes.is_empty()) {
                    this.selection = selection;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn pick(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: matches!(pick, Pick::Notes),
            directories: !matches!(pick, Pick::Notes),
            multiple: matches!(pick, Pick::Notes),
            prompt: Some(pick.label(self.language).into()),
        });
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let picked = crate::file_dialog::chosen(receiver, cx).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.scroll = ScrollHandle::new();
                cx.notify();
                let Some(paths) = picked else { return };
                let Some(first) = paths.first().cloned() else {
                    return;
                };
                match pick {
                    Pick::Notes | Pick::Folder => {
                        let mut selection = this.selection.clone();
                        let root = this.root.clone();
                        let filters = this.filters.clone();
                        this.background(
                            move || {
                                selection.include(&root, &paths, &filters)?;
                                Ok(selection)
                            },
                            |this, selection, _| this.selection = selection,
                            cx,
                        );
                    }
                    Pick::Destination => {
                        let Some(site) = this.review.clone() else {
                            return;
                        };
                        this.destination = None;
                        this.background(
                            move || {
                                Destination::inspect(&site, &first, &crate::settings::config_dir())
                            },
                            |this, plan, _| this.destination = Some(Arc::new(plan)),
                            cx,
                        );
                    }
                }
            });
        })
        .detach();
    }

    fn review(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let selection = self.selection.clone();
        let filters = self.filters.clone();
        let l = self.language;
        let style = Style::publication(l, self.dark, cx);
        self.background(
            move || Site::build(&root, &selection, &filters, &style, l),
            |this, site, _| this.review = Some(Arc::new(site)),
            cx,
        );
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        let Some(site) = self.review.clone() else {
            return;
        };
        self.background(
            move || site.preview(),
            |this, folder, cx| {
                if let Ok(url) = url::Url::from_file_path(folder.path().join("index.html")) {
                    this.preview = Some(folder);
                    cx.open_url(url.as_str());
                } else {
                    this.error = Some(message(Error::Write, this.language));
                }
            },
            cx,
        );
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        let (Some(site), Some(plan)) = (self.review.clone(), self.destination.clone()) else {
            return;
        };
        self.writing = true;
        self.background(
            move || plan.write(&site),
            |this, _, _| this.exported = true,
            cx,
        );
    }

    fn choice(
        &self,
        id: &'static str,
        label: &'static str,
        active: bool,
        action: fn(&mut Self),
        cx: &Context<Self>,
    ) -> Button {
        Metrics::get(cx).choice(
            Button::new(id)
                .ghost()
                .small()
                .label(label)
                .accessibility_label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    action(this);
                    cx.notify();
                })),
            active,
            cx,
        )
    }

    fn select_pages(&self, height: Pixels, cx: &Context<Self>) -> Div {
        let l = self.language;
        let ui = Metrics::get(cx);
        let mut list = v_flex()
            .id("site-selection")
            .max_h(height)
            .overflow_y_scroll()
            .gap_1();
        for (i, path) in self.selection.notes.iter().enumerate() {
            let selected = self.selection.home.as_ref() == Some(path);
            let home = if selected {
                l.text("Home", "Forside")
            } else {
                l.text("Set as home", "Velg som forside")
            };
            let remove = l.text("Remove", "Fjern");
            let label = path.display().to_string();
            let choose = path.clone();
            let exclude = path.clone();
            list = list.child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .child(div().flex_1().min_w_0().child(label.clone()))
                    .child(
                        ui.choice(
                            Button::new(("site-home", i))
                                .small()
                                .ghost()
                                .label(home)
                                .accessibility_label(format!("{home} · {label}"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.selection.home = Some(choose.clone());
                                    cx.notify();
                                })),
                            selected,
                            cx,
                        ),
                    )
                    .child(
                        Button::new(("site-remove", i))
                            .small()
                            .ghost()
                            .label(remove)
                            .accessibility_label(format!("{remove} · {label}"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selection.remove(&exclude);
                                this.error = None;
                                cx.notify();
                            })),
                    ),
            );
        }
        v_flex().gap_3()
            .child(l.text(
                "Add saved notes or a folder with its subfolders. Choose a home page. Only selected notes and embedded images leave the vault.",
                "Legg til lagrede notater eller en mappe med undermapper. Velg en forside. Bare valgte notater og innebygde bilder tas med.",
            ))
            .child(h_flex().gap_2().flex_wrap()
                .child(Button::new("site-notes").small().label(Pick::Notes.label(l))
                    .on_click(cx.listener(|this, _, _, cx| this.pick(Pick::Notes, cx))))
                .child(Button::new("site-folder").small().label(Pick::Folder.label(l))
                    .on_click(cx.listener(|this, _, _, cx| this.pick(Pick::Folder, cx))))
                .child(ui.section(format!("{} · {}", l.text("Selected", "Valgt"), self.selection.notes.len()), cx).ml_auto()))
            .when(!self.selection.notes.is_empty(), |col| col.child(list))
            .child(h_flex().gap_2().flex_wrap()
                .child(ui.section(l.text("Page list", "Sideliste"), cx).w(px(104.)))
                .child(self.choice("site-index", l.text("Home only", "Bare forsiden"), !self.selection.every_page, |s| s.selection.every_page = false, cx))
                .child(self.choice("site-nav", l.text("Every page", "Alle sider"), self.selection.every_page, |s| s.selection.every_page = true, cx)))
            .child(h_flex().gap_2().flex_wrap()
                .child(ui.section(l.text("Appearance", "Utseende"), cx).w(px(104.)))
                .child(self.choice("site-light", l.text("Light", "Lyst"), !self.dark, |s| s.dark = false, cx))
                .child(self.choice("site-dark", l.text("Dark", "Mørkt"), self.dark, |s| s.dark = true, cx)))
            .child(h_flex().justify_end().child(Button::new("site-review").small().primary()
                .label(l.text("Review site", "Se gjennom nettsted"))
                .disabled(self.selection.home.is_none())
                .on_click(cx.listener(|this, _, _, cx| this.review(cx)))))
    }

    fn back(&self, cx: &Context<Self>) -> Button {
        Button::new("site-back")
            .small()
            .label(self.language.text("Back", "Tilbake"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.scroll = ScrollHandle::new();
                if this.destination.take().is_none() {
                    this.review = None;
                    this.preview = None;
                }
                this.error = None;
                cx.notify();
            }))
    }

    fn review_list(
        &self,
        content: Div,
        label: &'static str,
        height: Pixels,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let ring = cx.theme().ring;
        let scroll = self.scroll.clone();
        div()
            .id("site-list")
            .max_h(height)
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .pr_3()
            .tab_index(0)
            .aria_label(label)
            .focus_visible(move |s| s.border_1().border_color(ring))
            .on_key_down(move |event, window, cx| {
                let step = match event.keystroke.key.as_str() {
                    "up" => px(32.),
                    "down" => px(-32.),
                    "pageup" => height,
                    "pagedown" => -height,
                    _ => return,
                };
                let mut offset = scroll.offset();
                offset.y = (offset.y + step).clamp(-scroll.max_offset().y, px(0.));
                scroll.set_offset(offset);
                window.refresh();
                cx.stop_propagation();
            })
            .child(content)
            .vertical_scrollbar(&self.scroll)
    }

    fn review_pages(&self, site: &Site, height: Pixels, cx: &Context<Self>) -> Div {
        let l = self.language;
        let mut rows = v_flex().gap_2();
        let mut assets = 0;
        let mut bytes = 0;
        for (name, entry) in &site.pages {
            let page = &entry.page;
            assets += page.assets.len();
            bytes += page.html.len();
            let mut row = v_flex()
                .gap_1()
                .flex_none()
                .border_t_1()
                .border_color(cx.theme().border)
                .pt_2()
                .child(
                    div()
                        .font_semibold()
                        .child(format!("{} → {name}", entry.source.display())),
                )
                .child(format!(
                    "{} · {}",
                    page.title,
                    human_size(page.html.len() as u64)
                ));
            if entry.collision {
                row = row.child(l.text(
                    "Name collision resolved with a unique suffix.",
                    "Navnekonflikt løst med en unik endelse.",
                ));
            }
            if page.omitted_links + page.omitted_embeds > 0 {
                row = row.child(format!(
                    "{}    {} · {}",
                    page.omission_summary(l),
                    l.text("Omitted embeds", "Utelatte innebygginger"),
                    page.omitted_embeds
                ));
            }
            for group in page.omitted_targets.chunk_by(|a, b| a.reason == b.reason) {
                row = row
                    .child(
                        div()
                            .text_caption()
                            .font_semibold()
                            .child(group[0].reason.heading(l)),
                    )
                    .children(group.iter().map(|item| item.review_label(l)));
            }
            for href in &entry.broken {
                row = row.child(format!(
                    "{} · {href}",
                    l.text("Missing heading", "Mangler overskrift")
                ));
            }
            for asset in &page.assets {
                let kind = match asset.kind {
                    AssetKind::Image => l.text("Image", "Bilde"),
                    AssetKind::Math => l.text("Math", "Matematikk"),
                    AssetKind::Diagram => l.text("Diagram", "Diagram"),
                };
                row = row.child(format!(
                    "{kind} · {} · {}",
                    asset.label,
                    human_size(asset.bytes as u64)
                ));
            }
            for url in &page.external_links {
                row = row.child(format!(
                    "{} · {url}",
                    l.text("External link", "Ekstern lenke")
                ));
            }
            rows = rows.child(row);
        }
        let title = l.text("Pages and assets", "Sider og ressurser");
        let summary = format!(
            "{title} · {} / {assets} · {}",
            site.pages.len(),
            human_size(bytes as u64)
        );
        v_flex().gap_3()
            .child(div().id("site-summary").role(Role::Status).aria_label(summary.clone()).font_semibold().child(summary))
            .child(l.text("Missing or excluded links and embeds get placeholders. Missing headings lose their link. Images are inline. Preview stays local until you close this dialog.",
                "Manglende eller utelatte lenker og innebygginger får plassholdere. Lenker til manglende overskrifter blir tekst. Bilder bygges inn. Lokal forhåndsvisning varer til du lukker dialogen."))
            .child(self.review_list(rows, title, height, cx))
            .child(h_flex().justify_end().flex_wrap().gap_2()
                .child(self.back(cx))
                .child(Button::new("site-preview").small().label(l.text("Preview locally", "Forhåndsvis lokalt"))
                    .on_click(cx.listener(|this, _, _, cx| this.preview(cx))))
                .child(Button::new("site-destination").small().primary().label(Pick::Destination.label(l))
                    .on_click(cx.listener(|this, _, _, cx| this.pick(Pick::Destination, cx)))))
    }

    fn confirm(&self, site: &Site, plan: &Destination, height: Pixels, cx: &Context<Self>) -> Div {
        let l = self.language;
        let folder = crate::native_path::desktop(&plan.folder);
        let path = folder.join("index.html");
        if self.exported {
            let done = l.text("Site exported locally", "Nettstedet er eksportert lokalt");
            return v_flex()
                .gap_3()
                .child(
                    div()
                        .id("site-done")
                        .role(Role::Status)
                        .aria_label(done)
                        .child(done),
                )
                .child(path.display().to_string())
                .child(
                    Button::new("site-show")
                        .small()
                        .label(l.text("Show in folder", "Vis i mappe"))
                        .on_click(move |_, _, cx| cx.reveal_path(&path)),
                );
        }
        let title = l.text("Pages to write", "Sider som skrives");
        let mut rows = v_flex()
            .gap_1()
            .child(
                div()
                    .font_semibold()
                    .child(format!("{title} · {}", site.pages.len())),
            )
            .children(site.pages.keys().map(|name| div().child(name.clone())));
        if !plan.removed.is_empty() {
            rows = rows
                .child(div().mt_2().font_semibold().child(format!(
                    "{} · {}",
                    l.text("Pages to remove", "Sider som fjernes"),
                    plan.removed.len()
                )))
                .children(plan.removed.iter().map(|name| div().child(name.clone())));
        }
        let label = if plan.removed.is_empty() {
            l.text("Export locally", "Eksporter lokalt")
        } else {
            l.text(
                "Export and remove listed pages",
                "Eksporter og fjern oppførte sider",
            )
        };
        v_flex().gap_3()
            .child(div().font_semibold().child(folder.display().to_string()))
            .child(l.text("Write the reviewed snapshot here. Only previous, unchanged exports from this vault can be replaced or removed. Nothing is uploaded.",
                "Skriv den gjennomgåtte kopien her. Bare uendrede filer eksportert fra dette hvelvet kan erstattes eller fjernes. Ingenting lastes opp."))
            .child(self.review_list(rows, title, height, cx))
            .child(h_flex().justify_end().gap_2().flex_wrap()
                .child(self.back(cx))
                .child(Button::new("site-export").small().primary().label(label)
                    .on_click(cx.listener(|this, _, _, cx| this.export(cx)))))
    }
}

impl Render for SiteDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = (window.viewport_size().height - px(450.)).clamp(px(96.), px(320.));
        let body = if self.busy {
            let status = if self.writing {
                self.language
                    .text("Exporting locally…", "Eksporterer lokalt…")
            } else {
                self.language.text("Preparing…", "Klargjør…")
            };
            div().child(
                div()
                    .id("site-busy")
                    .role(Role::Status)
                    .aria_label(status)
                    .child(status),
            )
        } else if let Some(site) = &self.review {
            if let Some(plan) = &self.destination {
                self.confirm(site, plan, height, cx)
            } else {
                self.review_pages(site, height, cx)
            }
        } else {
            self.select_pages(height, cx)
        };
        v_flex()
            .text_label()
            .gap(Metrics::get(cx).inset)
            .child(export_ui::export_kinds(
                export_ui::ExportKind::Site,
                self.language,
                &self.workspace,
                self.busy,
                None,
                cx,
            ))
            .child(body)
            .when_some(self.error.clone(), |col, error| {
                col.child(
                    div()
                        .id("site-error")
                        .role(Role::Alert)
                        .aria_label(error.clone())
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            })
    }
}
