//! A fresh, immutable review for each invocation. No background publication or saved destination.
use super::*;
use crate::{
    export::{ExportError, Style},
    publish::{
        self,
        destination::{Destination, Error, Snapshot, Status},
        AssetKind,
    },
};
use std::sync::Arc;

impl Workspace {
    pub(super) fn publish_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lang = self.language();
        let Some(doc) = self.active_doc().map(|doc| doc.read(cx)).filter(|doc| {
            self.graph.is_none()
                && self.folder.is_none()
                && !doc.is_untitled()
                && crate::cli::is_markdown(&doc.path)
        }) else {
            self.note_status(
                lang.text(
                    "Open or save a Markdown note first.",
                    "Åpne eller lagre et Markdown-notat først.",
                ),
                cx,
            );
            return;
        };
        let source = doc.path.clone();
        let text = doc.editor.read(cx).value().to_string();
        let root = doc.vault_root.clone();
        let vault = self.vault.read(cx);
        let mut files = Arc::unwrap_or_clone(vault.attachment_path_snapshot());
        files.extend_from_slice(&vault.notes);
        let style = Style::publication(lang, false, cx);
        self.refocus(window, cx);
        self.note_status(
            lang.text(
                "Preparing local preview…",
                "Klargjør lokal forhåndsvisning…",
            ),
            cx,
        );
        cx.spawn_in(window, async move |workspace, window| {
            let (source, root, snapshot) = smol::unblock(move || {
                let snapshot = publish::render(&text, &source, root.as_deref(), &files, &style, &HashMap::new())
                    .map_err(|err| match err {
                        ExportError::TooLarge => lang.text("Reduce the note or image size and reopen the preview.", "Gjør notatet eller bildene mindre og åpne forhåndsvisningen på nytt."),
                        ExportError::PrivatePath => err.message(lang),
                        _ => lang.text("Check the metadata delimiters and reopen the preview.", "Kontroller skilletegnene rundt egenskapene og åpne forhåndsvisningen på nytt."),
                    })
                    .and_then(|page| Snapshot::new(page, &text).map_err(|e| e.message(lang)))
                    .map(Arc::new);
                (source, root, snapshot)
            }).await;
            let _ = window.update(|window, cx| {
                // If the writer changed notes while rendering, don't offer a different note for publication.
                let Ok(true) = workspace.update(cx, |ws, cx| {
                    ws.active_document_path(cx).as_ref() == Some(&source)
                }) else { return };
                let review = cx.new(|_| Publication {
                    workspace: workspace.clone(),
                    lang, source, root, snapshot, destination: None, notice: None, busy: false,
                    previewed: false, confirming_removal: false, offset: 0,
                });
                window.open_dialog(cx, move |dialog, _, cx| {
                    let review = review.clone();
                    let workspace = workspace.clone();
                    dialog
                        .named_dialog(lang.text("Export", "Eksporter"), DialogSize::Medium, lang, cx)
                        .overlay_closable(false)
                        .child(review.clone())
                        // Only the labelled action buttons may commit or withdraw the snapshot.
                        .on_ok(|_, _, _| false)
                        .on_cancel(move |_, _, cx| !review.read(cx).busy)
                        .on_close(move |_, window, cx| {
                            let _ = workspace.update(cx, |ws, cx| ws.refocus(window, cx));
                        })
                });
            });
        }).detach();
    }
}

impl Error {
    fn message(self, lang: Language) -> &'static str {
        match self {
            Self::Folder => lang.text(
                "Choose an accessible local folder outside the vault and app settings.",
                "Velg en tilgjengelig lokal mappe utenfor hvelvet og appinnstillingene.",
            ),
            Self::Conflict => lang.text(
                "This copy changed or belongs to someone else. Choose the folder again to check, or use an empty folder.",
                "Kopien er endret eller tilhører noen andre. Velg mappen på nytt for å kontrollere, eller bruk en tom mappe.",
            ),
            Self::Receipt => lang.text(
                "Could not verify ownership. Check access to Rísta’s settings and try again.",
                "Kunne ikke bekrefte eierskap. Sjekk tilgang til innstillingene for Rísta og prøv igjen.",
            ),
            Self::Preview => lang.text(
                "Could not prepare the temporary page. Check free space and reopen the preview.",
                "Kunne ikke klargjøre den midlertidige siden. Sjekk ledig plass og åpne forhåndsvisningen på nytt.",
            ),
            Self::Write => lang.text(
                "Could not change index.html. Check folder permissions and free space, then try again.",
                "Kunne ikke endre index.html. Sjekk mappetilgang og ledig plass, og prøv igjen.",
            ),
        }
    }
}

struct Publication {
    workspace: WeakEntity<Workspace>,
    lang: Language,
    source: PathBuf,
    root: Option<PathBuf>,
    snapshot: Result<Arc<Snapshot>, &'static str>,
    destination: Option<Destination>,
    notice: Option<Result<&'static str, &'static str>>,
    busy: bool,
    previewed: bool,
    confirming_removal: bool,
    offset: usize,
}

impl Publication {
    fn choose(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.source.clone();
        let root = self.root.clone();
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                self.lang
                    .text("Choose local folder", "Velg lokal mappe")
                    .into(),
            ),
        });
        self.busy = true;
        self.notice = None;
        cx.notify();
        cx.spawn_in(window, async move |view, window| {
            let result = match receiver.await {
                Ok(Ok(Some(paths))) => smol::unblock(move || {
                    Destination::inspect(
                        &source,
                        root.as_deref(),
                        paths.first().ok_or(Error::Folder)?,
                        &crate::settings::config_dir(),
                    )
                })
                .await
                .map(Some),
                Ok(Ok(None)) => Ok(None),
                _ => Err(Error::Folder),
            };
            let _ = view.update(window, |this, cx| {
                this.busy = false;
                match result {
                    Ok(Some(destination)) => this.destination = Some(destination),
                    Ok(None) => {}
                    Err(error) => {
                        this.destination = None;
                        this.notice = Some(Err(error.message(this.lang)));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn preview(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Ok(snapshot) = &self.snapshot else { return };
        match snapshot.preview_url() {
            Ok(url) => {
                cx.open_url(url.as_str());
                self.previewed = true;
                self.notice = Some(Ok(self.lang.text(
                    "Check the page in your browser before confirming.",
                    "Kontroller siden i nettleseren før du bekrefter.",
                )));
            }
            Err(error) => self.notice = Some(Err(error.message(self.lang))),
        }
        cx.notify();
    }

    fn apply(&mut self, remove: bool, cx: &mut Context<Self>) {
        let Some(destination) = self.destination.clone() else {
            return;
        };
        if self.busy || remove != self.confirming_removal {
            return;
        }
        let snapshot = if remove {
            None
        } else {
            let Ok(snapshot) = &self.snapshot else { return };
            if !self.previewed || destination.status(snapshot) == Status::Current {
                return;
            }
            Some(snapshot.clone())
        };
        self.busy = true;
        self.notice = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = smol::unblock(move || destination.apply(snapshot.as_deref())).await;
            let _ = view.update(cx, |this, cx| {
                this.busy = false;
                this.confirming_removal = false;
                match result {
                    Ok(destination) => {
                        this.destination = Some(destination);
                        this.notice = Some(Ok(if remove {
                            this.lang.text("Local copy removed. The note is unchanged.", "Lokal kopi fjernet. Notatet er uendret.")
                        } else {
                            this.lang.text("Published locally. Choose this folder again to update or remove the page.", "Publisert lokalt. Velg denne mappen igjen for å oppdatere eller fjerne siden.")
                        }));
                    }
                    Err(error) => this.notice = Some(Err(error.message(this.lang))),
                }
                cx.notify();
            });
        }).detach();
    }

    fn manifest(&self, snapshot: &Snapshot, cx: &mut Context<Self>) -> Div {
        const PAGE: usize = 5;
        let l = self.lang;
        let page = &snapshot.page;
        // What goes out in one line, then the list that itemises it.
        let mut body = v_flex().w_full().gap_1().text_label()
            .child(div().font_semibold().child(format!("{} · {}", l.text("Page title", "Sidetittel"), page.title)))
            .child(format!("index.html · {} · {} PNG · {} {}",
                crate::attachments::human_size(page.html.len() as u64),
                page.assets.len(), page.external_links.len(),
                l.text("external links", "eksterne lenker")))
            .child(div().text_caption().text_color(cx.theme().muted_foreground).child(l.text(
                "Only this snapshot, including unsaved edits. No properties, history or linked notes. Images are embedded without original metadata.",
                "Bare dette øyeblikksbildet, også ulagrede endringer. Ingen egenskaper, historikk eller lenkede notater. Bilder bygges inn uten opprinnelige metadata.",
            )));
        if page.omitted_links + page.omitted_embeds > 0 {
            let links = page.omission_summary(l);
            let embeds = l.text(
                "Missing or unsupported embeds omitted",
                "Manglende eller ustøttede innebygginger utelatt",
            );
            let warning = match (page.omitted_links, page.omitted_embeds) {
                (_, 0) => links,
                (0, n) => format!("{embeds} · {n}"),
                (_, m) => format!("{links}\n{embeds} · {m}"),
            };
            body = body.child(
                div()
                    .id("publish-omissions")
                    .role(Role::Status)
                    .aria_label(warning.clone())
                    .text_color(cx.theme().warning)
                    .child(warning),
            );
        }
        let outgoing = page.assets.len() + page.external_links.len();
        let count = outgoing + page.omitted_targets.len();
        let end = count.min(self.offset + PAGE);
        for i in self.offset..end {
            let text = if let Some(asset) = page.assets.get(i) {
                let kind = match asset.kind {
                    AssetKind::Image => l.text("Image", "Bilde"),
                    AssetKind::Math => l.text("Math", "Matematikk"),
                    AssetKind::Diagram => "Diagram",
                };
                format!("{} · {} · {} B · {}", i + 1, kind, asset.bytes, asset.label)
            } else if i < outgoing {
                page.external_links[i - page.assets.len()].clone()
            } else {
                let ix = i - outgoing;
                let item = &page.omitted_targets[ix];
                // Keep the reason visible when a group continues on a new page.
                if i == self.offset || ix == 0 || page.omitted_targets[ix - 1].reason != item.reason
                {
                    body = body.child(
                        div()
                            .text_caption()
                            .font_semibold()
                            .child(item.reason.heading(l)),
                    );
                }
                item.review_label(l)
            };
            body = body.child(
                div()
                    .id(("publish-item", i))
                    .role(Role::Label)
                    .aria_label(text.clone())
                    .text_caption()
                    .child(text),
            );
        }
        if count > PAGE {
            body = body.child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("publish-prev")
                            .small()
                            .label(l.text("Previous", "Forrige"))
                            .disabled(self.offset == 0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.offset = this.offset.saturating_sub(PAGE);
                                cx.notify();
                            })),
                    )
                    .child(format!("{}–{end} / {count}", self.offset + 1))
                    .child(
                        Button::new("publish-next")
                            .small()
                            .label(l.text("Next", "Neste"))
                            .disabled(end == count)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.offset = end;
                                cx.notify();
                            })),
                    ),
            );
        }
        body
    }
}

impl Render for Publication {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.lang;
        let published = self
            .destination
            .as_ref()
            .is_some_and(Destination::published);
        let status = self
            .destination
            .as_ref()
            .and_then(|dest| self.snapshot.as_ref().ok().map(|snap| dest.status(snap)));
        let can_publish = self.previewed && matches!(status, Some(Status::New | Status::Changed));
        let needs_preview =
            self.snapshot.is_ok() && !self.previewed && !matches!(status, Some(Status::Current));
        let mut body = v_flex().w_full().gap_2().text_label().child(
            div().font_medium().child(
                self.source
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            ),
        );
        if !self.confirming_removal {
            match &self.snapshot {
                Ok(snapshot) => body = body.child(self.manifest(snapshot, cx)),
                Err(error) => body = body.child(alert("publish-render-error", error, cx)),
            }
        }
        if let Some(dest) = &self.destination {
            let url = dest.url().map(|url| url.to_string()).unwrap_or_default();
            let state = if published {
                let detail = match status {
                    Some(Status::Changed) => l.text("Unpublished changes", "Upubliserte endringer"),
                    Some(Status::Current) => {
                        l.text("Matches this snapshot", "Samsvarer med øyeblikksbildet")
                    }
                    _ => l.text("Preview unavailable", "Forhåndsvisning utilgjengelig"),
                };
                format!(
                    "{} {} · {detail}",
                    l.text("Published version", "Publisert versjon"),
                    dest.number()
                )
            } else {
                l.text("New destination", "Nytt mål").to_owned()
            };
            body = body
                .child(
                    div()
                        .id("publish-state")
                        .role(Role::Status)
                        .aria_label(state.clone())
                        .font_semibold()
                        .child(state),
                )
                .child(
                    div()
                        .id("publish-link")
                        .role(Role::Label)
                        .aria_label(url.clone())
                        .text_caption()
                        .child(url.replace('/', "/\u{200b}")),
                );
            if published && !self.confirming_removal {
                body = body.child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("publish-copy")
                                .small()
                                .label(l.text("Copy local link", "Kopier lokal lenke"))
                                .disabled(self.busy)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                    this.notice = Some(Ok(l.text(
                                        "Local file link copied.",
                                        "Lokal fillenke kopiert.",
                                    )));
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("publish-remove")
                                .small()
                                .label(l.text("Remove copy…", "Fjern kopi…"))
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.confirming_removal = true;
                                    this.notice = None;
                                    cx.notify();
                                })),
                        ),
                );
            }
        }
        let mut actions = h_flex()
            .w_full()
            .gap_2()
            .flex_wrap()
            .justify_end()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_2();
        if self.confirming_removal {
            body = body.child(l.text(
                "Remove only this published page? Your note stays in place.",
                "Fjerne bare denne publiserte siden? Notatet ditt blir værende.",
            ));
            actions = actions
                .child(
                    Button::new("publish-back")
                        .label(l.text("Keep copy", "Behold kopi"))
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirming_removal = false;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("publish-withdraw")
                        .with_variant(crate::theme::destructive_action(cx))
                        .label(l.text("Remove local copy", "Fjern lokal kopi"))
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, _, cx| this.apply(true, cx))),
                );
        } else {
            let confirm = if published {
                l.text("Update local copy", "Oppdater lokal kopi")
            } else {
                l.text("Publish locally", "Publiser lokalt")
            };
            let preview = Button::new("publish-preview")
                .small()
                .when(needs_preview, |button| button.primary())
                .label(l.text("Preview in browser", "Vis i nettleser"))
                .disabled(self.busy || self.snapshot.is_err())
                .on_click(cx.listener(Self::preview));
            let choose = Button::new("publish-choose")
                .small()
                .when(self.previewed && self.destination.is_none(), |button| {
                    button.primary()
                })
                .label(l.text("Choose local folder…", "Velg lokal mappe…"))
                .disabled(self.busy)
                .on_click(cx.listener(Self::choose));
            let steps = if needs_preview {
                [choose, preview]
            } else {
                [preview, choose]
            };
            actions = actions
                .child(
                    Button::new("publish-close")
                        .small()
                        .ghost()
                        .label(l.text("Close", "Lukk"))
                        .disabled(self.busy)
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .children(steps)
                .when(can_publish, |row| {
                    row.child(
                        Button::new("publish-confirm")
                            .small()
                            .primary()
                            .label(confirm)
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.apply(false, cx))),
                    )
                });
        }
        let max_height = (window.viewport_size().height - px(300.)).clamp(px(100.), px(500.));
        let mut content = v_flex()
            .w_full()
            .gap(Metrics::get(cx).inset)
            .child(export_ui::export_kinds(
                export_ui::ExportKind::Page,
                l,
                &self.workspace,
                self.busy,
                None,
                cx,
            ))
            .child(ScrollableElement::overflow_y_scrollbar(
                body.max_h(max_height),
            ));
        let notice = if self.busy {
            Some(Ok(l.text("Working…", "Arbeider…")))
        } else {
            self.notice
        };
        if let Some(message) = notice {
            content = match message {
                Ok(text) => content.child(
                    div()
                        .id("publish-status")
                        .role(Role::Status)
                        .aria_label(text)
                        .text_caption()
                        .child(text),
                ),
                Err(text) => content.child(alert("publish-error", text, cx)),
            };
        }
        content.child(actions)
    }
}

fn alert(id: &'static str, text: &'static str, cx: &App) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Alert)
        .aria_label(text)
        .text_label()
        .text_color(cx.theme().danger)
        .child(text)
}
