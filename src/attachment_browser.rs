//! On-demand attachment inventory, reference navigation and reviewed moves.
//! It is a part of the Maintenance page.
use super::*;
use crate::accessibility::arrows_came_to;
use crate::attachments::{self, Attachment, Inventory, Usage};
use crate::note_composer::ComposeError;
use crate::vault_move::MovePlan;

/// The side of the picture shown beside the selected file's name.
const THUMBNAIL: f32 = 40.;

pub(super) struct Browser {
    workspace: WeakEntity<Workspace>,
    vault: Entity<Vault>,
    root: PathBuf,
    language: Language,
    search: Entity<InputState>,
    destination: Entity<InputState>,
    usage: Option<Usage>,
    inventory: Inventory,
    matches: Vec<usize>,
    selected: usize,
    scroll: UniformListScrollHandle,
    scanning: bool,
    rescan: bool,
    /// Files changed while the list was not on screen.
    stale: bool,
    moving: Option<(PathBuf, crate::vault::ContentStamp)>,
    review: Option<Result<MovePlan, ComposeError>>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub(super) fn new_attachment_browser(
        &mut self,
        root: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Browser> {
        let lang = self.settings.language;
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(lang.text(
                "Filter by path, type:pdf, >500kb or <2mb",
                "Filtrer etter sti, type:pdf, >500kb eller <2mb",
            ))
        });
        let destination = cx.new(|cx| InputState::new(window, cx));
        let workspace = cx.weak_entity();
        let vault = self.vault.clone();
        let view = cx.new(|cx: &mut Context<Browser>| {
            let subscriptions = vec![
                cx.subscribe_in(&search, window, |this, _, event, window, cx| match event {
                    input::InputEvent::Change => this.filter(None, cx),
                    input::InputEvent::PressEnter { .. } => this.open(None, window, cx),
                    _ => {}
                }),
                cx.subscribe_in(
                    &destination,
                    window,
                    |this, _, event, window, cx| match event {
                        input::InputEvent::Change => {
                            this.review = None;
                            cx.notify();
                        }
                        input::InputEvent::PressEnter { .. } => this.review_move(window, cx),
                        _ => {}
                    },
                ),
                cx.subscribe(&vault, |this, _, event, cx| {
                    if !matches!(event, VaultEvent::Files { .. }) {
                        return;
                    }
                    // A scan reads every file. A list nobody is looking at waits.
                    let shown = this.workspace.upgrade().is_some_and(|workspace| {
                        workspace
                            .read(cx)
                            .care_shows(vault_care::Part::Attachments, cx)
                    });
                    if shown {
                        this.refresh(cx);
                    } else {
                        this.stale = true;
                    }
                }),
            ];
            Browser {
                workspace,
                vault,
                root,
                language: lang,
                search,
                destination,
                usage: None,
                inventory: Inventory::default(),
                matches: vec![],
                selected: 0,
                scroll: UniformListScrollHandle::new(),
                scanning: false,
                rescan: false,
                stale: false,
                moving: None,
                review: None,
                _subscriptions: subscriptions,
            }
        });
        view.update(cx, |browser, cx| browser.refresh(cx));
        view
    }
}

/// A page has room for more rows than the dialog this list came from.
fn list_height(rows: usize, row_height: Pixels) -> Pixels {
    row_height * rows.min(12) as f32
}

fn usage_label(usage: Option<Usage>, lang: Language) -> &'static str {
    match usage {
        None => lang.text("All", "Alle"),
        Some(Usage::Used) => lang.text("Used", "I bruk"),
        Some(Usage::Unused) => lang.text("Unused", "Ubrukt"),
        Some(Usage::Unknown) => lang.text("Unknown", "Ukjent"),
    }
}

impl Browser {
    pub(super) fn set_language(&mut self, language: Language) {
        self.language = language;
    }

    /// Scan again if files changed while the list was away.
    pub(super) fn catch_up(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.stale) {
            self.refresh(cx);
        }
    }

    /// Typing and the arrow keys go to the list from its filter.
    pub(super) fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Every attachment: what the "browse attachments" command asks for.
    pub(super) fn show_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.usage.is_none() && self.search.read(cx).value().is_empty() {
            return;
        }
        self.usage = None;
        self.moving = None;
        self.review = None;
        self.search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.filter(None, cx);
    }

    /// The images no note uses: what the "unused attachments" command asks for.
    pub(super) fn only_unused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.usage = Some(Usage::Unused);
        self.moving = None;
        self.review = None;
        self.search
            .update(cx, |input, cx| input.set_value("type:image", window, cx));
        self.filter(None, cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.scanning {
            self.rescan = true;
            return;
        }
        self.scanning = true;
        let root = self.root.clone();
        let filters = self.vault.read(cx).ignore_filters.clone();
        cx.spawn(async move |this, cx| {
            let inventory = smol::unblock(move || attachments::scan(&root, &filters)).await;
            let _ = this.update(cx, |this, cx| {
                this.scanning = false;
                if std::mem::take(&mut this.rescan) {
                    this.refresh(cx);
                    return;
                }
                let previous = this.current().map(|f| f.path.clone());
                this.inventory = inventory;
                this.filter(previous, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn current(&self) -> Option<&Attachment> {
        self.matches
            .get(self.selected)
            .map(|&i| &self.inventory.files[i])
    }

    fn filter(&mut self, previous: Option<PathBuf>, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_lowercase();
        self.matches = self
            .inventory
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| {
                self.usage.is_none_or(|u| u == file.usage()) && file.matches(&self.root, &query)
            })
            .map(|(i, _)| i)
            .collect();
        self.selected = self
            .matches
            .iter()
            .position(|&i| Some(&self.inventory.files[i].path) == previous.as_ref())
            .unwrap_or(0);
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Top);
        // The row the arrows came to may be another file now, or gone.
        self.search
            .update(cx, |search, cx| search.clear_active_row(cx));
        cx.notify();
    }

    fn open(&self, reference: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.current() else { return };
        let (path, line, card) = match reference {
            Some(i) => {
                let Some(r) = file.references.get(i) else {
                    return;
                };
                (
                    r.note.clone(),
                    r.card.is_none().then_some(r.line),
                    r.card.clone(),
                )
            }
            None => (file.path.clone(), None, None),
        };
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |ws, cx| {
                ws.navigate_search_result(path.clone(), line, window, cx);
                if let Some(id) = card {
                    cx.on_next_frame(window, move |ws, window, cx| {
                        if let Some(canvas) = ws
                            .active_doc()
                            .filter(|d| d.read(cx).path == path)
                            .and_then(|d| d.read(cx).canvas_view.clone())
                        {
                            canvas.update(cx, |canvas, cx| canvas.reveal_card(id, window, cx));
                        }
                    });
                }
            });
        });
    }

    fn begin_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.current() else { return };
        let Some(stamp) = file.stamp else { return };
        let value = crate::native_path::portable(file.path.strip_prefix(&self.root).unwrap());
        self.moving = Some((file.path.clone(), stamp));
        self.review = None;
        self.destination
            .update(cx, |input, cx| input.set_value(value, window, cx));
        let input = self.destination.clone();
        window.defer(cx, move |window, cx| {
            input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            })
        });
        cx.notify();
    }

    fn review_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((source, stamp)) = &self.moving else {
            return;
        };
        let vault = self.vault.read(cx);
        let filters = vault.ignore_filters.clone();
        let same_vault = vault.root.as_ref() == Some(&self.root);
        let dest = attachments::destination(
            &self.root,
            source,
            &crate::native_path::portable(Path::new(&*self.destination.read(cx).value())),
            &filters,
        );
        let mut moved = false;
        let result = dest.and_then(|dest| {
            if !same_vault || crate::vault::content_stamp(source) != Some(*stamp) {
                return Err(ComposeError::ExternalChange);
            }
            if let Some(Ok(plan)) = &self.review {
                if plan.destination == dest {
                    let _ = self.workspace.update(cx, |ws, cx| {
                        if let Some(undo) =
                            ws.commit_checked_move(source, &dest, None, Some(plan), window, cx)
                        {
                            let moved = undo.clone();
                            ws.move_undo.push(undo);
                            ws.note_action(
                                ws.tr("Moved", "Flyttet"),
                                ws.tr("Undo", "Angre"),
                                move |this, window, cx| this.undo_this_move(&moved, window, cx),
                                cx,
                            );
                        }
                    });
                    moved = true;
                    return Ok(None);
                }
            }
            MovePlan::prepare(&self.root, source, &dest, &filters, &[], None).map(Some)
        });
        self.review = result.transpose();
        if let Some(Err(_)) = self.review {
            crate::dialogs::count_refusal(cx);
        }
        if moved {
            // Back to the list, which the vault's own change then refreshes.
            self.moving = None;
            self.review = None;
        }
        cx.notify();
    }

    fn render_move(&self, source: &Path, cx: &mut Context<Self>) -> Div {
        let lang = self.language;
        let instructions = lang.text(
            "Rename or move · Enter the full path from the vault root, keeping the extension.",
            "Gi nytt navn eller flytt · Skriv hele stien fra roten av hvelvet og behold filtypen.",
        );
        let scope = lang.text(
            "Only indexed Markdown, image properties and Canvas references are updated. Check ignored files and other formats separately.",
            "Bare indekserte Markdown-lenker, bildeegenskaper og Canvas-referanser oppdateres. Kontroller ignorerte filer og andre formater selv.",
        );
        let original = source
            .strip_prefix(&self.root)
            .unwrap()
            .display()
            .to_string();
        let mut panel = v_flex()
            .w_full()
            .gap_2()
            .text_label()
            .child(instructions)
            .child(div().truncate().child(original))
            .child(
                Input::new(&self.destination)
                    .aria_label(lang.text("New path in vault", "Ny sti i hvelvet")),
            )
            .child(
                div()
                    .text_caption()
                    .text_color(cx.theme().muted_foreground)
                    .child(scope),
            );
        let mut action = lang.text("Review changes", "Se endringer");
        match &self.review {
            Some(Err(error)) => {
                panel = panel.child(crate::dialogs::refusal(
                    "move-problem",
                    error.message(lang == Language::Norwegian),
                    cx,
                ))
            }
            Some(Ok(plan)) => {
                let paths = plan
                    .changed_files()
                    .map(|p| p.strip_prefix(&self.root).unwrap().display().to_string())
                    .collect::<Vec<_>>();
                panel = panel
                    .child(format!(
                        "{} · {}",
                        lang.text("Files to update", "Filer som oppdateres"),
                        paths.len()
                    ))
                    .child(
                        v_flex()
                            .id("attachment-changes")
                            .max_h(px(190.))
                            .overflow_y_scroll()
                            .children(paths.into_iter().map(|p| div().text_caption().child(p))),
                    );
                action = lang.text("Move and update links", "Flytt og oppdater lenker");
            }
            None => {}
        }
        panel.child(
            h_flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("move-back")
                        .small()
                        .label(lang.text("Back", "Tilbake"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.moving = None;
                            this.review = None;
                            this.search
                                .update(cx, |search, cx| search.focus(window, cx));
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("review-move")
                        .primary()
                        .small()
                        .label(action)
                        .on_click(cx.listener(|this, _, window, cx| this.review_move(window, cx))),
                ),
        )
    }

    fn row(&self, i: usize, cx: &Context<Self>) -> impl IntoElement {
        let file = &self.inventory.files[self.matches[i]];
        let size = file
            .stamp
            .map(|(_, bytes)| attachments::human_size(bytes))
            .unwrap_or_else(|| "—".into());
        let path = file.path.strip_prefix(&self.root).unwrap();
        let path = path.display().to_string();
        let usage = usage_label(Some(file.usage()), self.language);
        h_flex()
            .id(("attachment", i))
            .role(Role::ListBoxOption)
            .aria_label(format!("{path}, {size}, {usage}"))
            .aria_selected(i == self.selected)
            .h(Metrics::get(cx).row)
            .w_full()
            .px_2()
            .gap_2()
            .cursor_pointer()
            .rounded(cx.theme().radius)
            .hover(|r| r.bg(cx.theme().muted.opacity(0.45)))
            .when(i == self.selected, |r| {
                r.bg(cx.theme().primary.opacity(crate::workspace_design::TINT))
                    .font_medium()
            })
            .child(div().flex_1().min_w_0().truncate().child(path))
            .child(
                div()
                    .text_label()
                    .text_color(cx.theme().muted_foreground)
                    .child(size),
            )
            .child(
                div()
                    .w(px(72.))
                    .text_label()
                    .text_color(cx.theme().muted_foreground)
                    .child(usage),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = i;
                cx.notify();
            }))
    }
}

impl Render for Browser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((source, _)) = &self.moving {
            return self.render_move(source, cx);
        }
        let lang = self.language;
        let ui = Metrics::get(cx);
        let mut filters = h_flex().w_full().flex_wrap().gap_1();
        for (i, usage) in [
            None,
            Some(Usage::Used),
            Some(Usage::Unused),
            Some(Usage::Unknown),
        ]
        .into_iter()
        .enumerate()
        {
            filters = filters.child(
                Button::new(("attachment-usage", i))
                    .ghost()
                    .small()
                    .label(usage_label(usage, lang))
                    .map(|b| ui.choice(b, self.usage == usage, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.usage = usage;
                        this.filter(None, cx);
                    })),
            );
        }
        let status = if self.scanning {
            lang.text("Scanning…", "Skanner…").to_string()
        } else {
            format!("{} / {}", self.matches.len(), self.inventory.files.len())
        };
        filters = filters
            .child(
                div()
                    .ml_auto()
                    .text_label()
                    .text_color(cx.theme().muted_foreground)
                    .child(status),
            )
            .child(
                Button::new("reload-attachments")
                    .ghost()
                    .small()
                    .min_h(ui.target)
                    .icon(assets::IconName::RefreshCw)
                    .label(lang.text("Check again", "Sjekk på nytt"))
                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            );
        let hint = if self.inventory.incomplete {
            lang.text("Some saved files could not be checked. Reference lists may be incomplete.",
                "Noen lagrede filer kunne ikke kontrolleres. Referanselister kan være ufullstendige.")
        } else {
            lang.text(
                "Every file that is not a note, as saved on disk. ↑ ↓ to select, Enter to open.",
                "Alle filer som ikke er notater, slik de er lagret. ↑ ↓ for å velge, Enter for å åpne.",
            )
        };
        let mut panel = v_flex()
            .w_full()
            .gap(ui.gap)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let last = this.matches.len().saturating_sub(1);
                match event.keystroke.key.as_str() {
                    "down" => this.selected = (this.selected + 1).min(last),
                    "up" => this.selected = this.selected.saturating_sub(1),
                    _ => return,
                }
                this.scroll
                    .scroll_to_item(this.selected, ScrollStrategy::Top);
                if !this.matches.is_empty() {
                    let row = [
                        "attachment-list".into(),
                        "attachments".into(),
                        ("attachment", this.selected).into(),
                    ];
                    arrows_came_to(ElementId::View(cx.entity_id()), row, window, cx);
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                Input::new(&self.search)
                    .aria_label(lang.text("Filter attachments", "Filtrer vedlegg")),
            )
            .child(filters)
            .child(
                div()
                    .text_label()
                    .text_color(cx.theme().muted_foreground)
                    .child(hint),
            );
        let Some(file) = self.current() else {
            return panel.when(!self.scanning, |p| {
                p.child(if self.inventory.files.is_empty() {
                    empty_state(
                        assets::IconName::Paperclip,
                        lang.text("No attachments", "Ingen vedlegg"),
                        lang.text(
                            "Pictures, PDFs and other files you add to the vault are listed here.",
                            "Bilder, PDF-er og andre filer du legger i hvelvet, vises her.",
                        ),
                        cx,
                    )
                } else {
                    empty_state(
                        assets::IconName::Search,
                        lang.text("No matching attachments", "Ingen samsvarende vedlegg"),
                        lang.text(
                            "Try another filter, or show all.",
                            "Prøv et annet filter, eller vis alle.",
                        ),
                        cx,
                    )
                })
            });
        };
        let view = cx.entity();
        let rows = uniform_list("attachments", self.matches.len(), move |range, _, cx| {
            view.update(cx, |this, cx| {
                range.map(|i| this.row(i, cx)).collect::<Vec<_>>()
            })
        })
        .w_full()
        .h(list_height(self.matches.len(), ui.row))
        .track_scroll(&self.scroll);
        let rows = div()
            .id("attachment-list")
            .role(Role::ListBox)
            .aria_label(lang.text("Attachments", "Vedlegg"))
            .child(rows);
        let name = file
            .path
            .strip_prefix(&self.root)
            .unwrap()
            .display()
            .to_string();
        let summary = if file.uncertain {
            lang.text(
                "Incomplete scan or ambiguous link. Check references before moving.",
                "Ufullstendig skanning eller tvetydig lenke. Kontroller referanser før flytting.",
            )
            .to_string()
        } else {
            format!(
                "{} · {}",
                lang.text("Referred to by", "Referanser fra"),
                file.references.len()
            )
        };
        // A picture shows beside its name, so the row says what is selected.
        let thumbnail = crate::vault::is_image_file(&file.path).then(|| {
            img(ImageSource::from(file.path.clone()))
                .flex_none()
                .size(px(THUMBNAIL))
                .rounded(cx.theme().radius)
                .object_fit(ObjectFit::Contain)
        });
        let actions = h_flex()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_2()
            .children(thumbnail)
            .child(
                div()
                    .font_medium()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(name),
            )
            .child(
                Button::new("preview-attachment")
                    .small()
                    .label(lang.text("Open", "Åpne"))
                    .on_click(cx.listener(|this, _, window, cx| this.open(None, window, cx))),
            )
            .child(
                Button::new("move-attachment")
                    .small()
                    .label(lang.text("Rename or move…", "Gi nytt navn eller flytt…"))
                    .disabled(file.uncertain)
                    .on_click(cx.listener(|this, _, window, cx| this.begin_move(window, cx))),
            );
        panel = panel.child(rows).child(actions).child(
            div()
                .text_label()
                .text_color(cx.theme().muted_foreground)
                .child(summary),
        );
        let mut refs = v_flex().id("attachment-references").items_start();
        for (i, reference) in file.references.iter().enumerate() {
            let note = reference.note.strip_prefix(&self.root).unwrap().display();
            let label = if reference.card.is_some() {
                note.to_string()
            } else {
                format!("{note} · {}", reference.line)
            };
            refs = refs.child(
                Button::new(("attachment-ref", i))
                    .ghost()
                    .small()
                    .label(label)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.open(Some(i), window, cx)),
                    ),
            );
        }
        panel.when(!file.references.is_empty(), |panel| panel.child(refs))
    }
}

#[cfg(test)]
mod tests {
    use super::{list_height, px};

    #[test]
    fn attachment_list_fits_short_results_then_scrolls_at_twelve_rows() {
        for height in [28., 32., 36.] {
            assert_eq!(list_height(1, px(height)), px(height));
            assert_eq!(list_height(4, px(height)), px(4. * height));
            assert_eq!(list_height(400, px(height)), px(12. * height));
        }
    }
}
