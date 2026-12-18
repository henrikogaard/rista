//! On-demand attachment inventory, reference navigation and reviewed moves.
use super::*;
use crate::attachments::{self, Attachment, Inventory, Usage};
use crate::note_composer::ComposeError;
use crate::vault_move::MovePlan;

struct Browser {
    workspace: Entity<Workspace>,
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
    moving: Option<(PathBuf, crate::vault::ContentStamp)>,
    review: Option<Result<MovePlan, ComposeError>>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub(super) fn show_attachments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.attachment_browser(false, window, cx);
    }

    pub(super) fn show_unused_attachments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.attachment_browser(true, window, cx);
    }

    fn attachment_browser(&mut self, unused: bool, window: &mut Window, cx: &mut Context<Self>) {
        let lang = self.settings.language;
        let Some(root) = self.vault.read(cx).root.clone() else {
            self.note_status(lang.text("Open a folder first", "Åpne en mappe først"), cx);
            return;
        };
        let search = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder(lang.text(
                "Filter by path, type:pdf, >500kb or <2mb",
                "Filtrer etter sti, type:pdf, >500kb eller <2mb",
            ));
            if unused {
                input.set_value("type:image", window, cx);
            }
            input
        });
        let destination = cx.new(|cx| InputState::new(window, cx));
        let workspace = cx.entity();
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
                cx.subscribe(&self.vault, |this, _, event, cx| {
                    if matches!(event, VaultEvent::Files { .. }) {
                        this.refresh(cx);
                    }
                }),
            ];
            Browser {
                workspace,
                root,
                language: lang,
                search: search.clone(),
                destination,
                usage: unused.then_some(Usage::Unused),
                inventory: Inventory::default(),
                matches: vec![],
                selected: 0,
                scroll: UniformListScrollHandle::new(),
                scanning: false,
                rescan: false,
                moving: None,
                review: None,
                _subscriptions: subscriptions,
            }
        });
        let browser = view.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            dialog
                .named_dialog(
                    lang.text("Attachments", "Vedlegg"),
                    DialogSize::Large,
                    lang,
                    cx,
                )
                // Single-line inputs also propagate Enter to their dialog.
                // Keep the review open until the user confirms the plan.
                .on_ok(|_, _, _| false)
                .child(view.clone())
        });
        window.defer(cx, move |window, cx| {
            // Refresh reads the workspace's vault after the opening action releases it.
            browser.update(cx, |this, cx| this.refresh(cx));
            search.update(cx, |input, cx| input.focus(window, cx))
        });
    }
}

fn list_height(rows: usize, row_height: Pixels) -> Pixels {
    row_height * rows.min(6) as f32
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
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.scanning {
            self.rescan = true;
            return;
        }
        self.scanning = true;
        let root = self.root.clone();
        let filters = self
            .workspace
            .read(cx)
            .vault
            .read(cx)
            .ignore_filters
            .clone();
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
        window.close_dialog(cx);
        window.defer(cx, move |window, cx| {
            workspace.update(cx, |ws, cx| {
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
        let value = file
            .path
            .strip_prefix(&self.root)
            .unwrap()
            .to_string_lossy()
            .into_owned();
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
        let vault = self.workspace.read(cx).vault.read(cx);
        let filters = vault.ignore_filters.clone();
        let same_vault = vault.root.as_ref() == Some(&self.root);
        let dest = attachments::destination(
            &self.root,
            source,
            &self.destination.read(cx).value(),
            &filters,
        );
        let result = dest.and_then(|dest| {
            if !same_vault || crate::vault::content_stamp(source) != Some(*stamp) {
                return Err(ComposeError::ExternalChange);
            }
            if let Some(Ok(plan)) = &self.review {
                if plan.destination == dest {
                    self.workspace.update(cx, |ws, cx| {
                        if let Some(undo) =
                            ws.commit_checked_move(source, &dest, None, Some(plan), window, cx)
                        {
                            ws.move_undo.push(undo);
                            ws.note_status(
                                ws.tr(
                                    "Moved · Undo available in explorer",
                                    "Flyttet · Angre er tilgjengelig i filutforskeren",
                                ),
                                cx,
                            );
                        }
                    });
                    window.close_dialog(cx);
                    return Ok(None);
                }
            }
            MovePlan::prepare(&self.root, source, &dest, &filters, &[], None).map(Some)
        });
        self.review = result.transpose();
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
                panel = panel.child(
                    div()
                        .text_color(cx.theme().danger)
                        .child(error.message(lang == Language::Norwegian)),
                )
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
        h_flex()
            .id(("attachment", i))
            .role(Role::ListBoxOption)
            .aria_selected(i == self.selected)
            .h(Metrics::get(cx).row)
            .w_full()
            .px_2()
            .gap_2()
            .cursor_pointer()
            .rounded(cx.theme().radius)
            .text_caption()
            .hover(|r| r.bg(cx.theme().muted))
            .when(i == self.selected, |r| r.bg(cx.theme().secondary))
            .child(
                div().flex_1().min_w_0().truncate().text_label().child(
                    file.path
                        .strip_prefix(&self.root)
                        .unwrap()
                        .display()
                        .to_string(),
                ),
            )
            .child(div().text_color(cx.theme().muted_foreground).child(size))
            .child(
                div()
                    .w(px(66.))
                    .child(usage_label(Some(file.usage()), self.language)),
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
            .child(div().ml_auto().text_caption().child(status))
            .child(
                Button::new("reload-attachments")
                    .ghost()
                    .small()
                    .label(lang.text("Refresh", "Oppdater"))
                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            );
        let hint = if self.inventory.incomplete {
            lang.text("Some saved files could not be checked. Reference lists may be incomplete.",
                "Noen lagrede filer kunne ikke kontrolleres. Referanselister kan være ufullstendige.")
        } else {
            lang.text(
                "Saved files · ↑ ↓ to select · Enter to preview",
                "Lagrede filer · ↑ ↓ for å velge · Enter for forhåndsvisning",
            )
        };
        let mut panel = v_flex()
            .w_full()
            .gap_2()
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let last = this.matches.len().saturating_sub(1);
                match event.keystroke.key.as_str() {
                    "down" => this.selected = (this.selected + 1).min(last),
                    "up" => this.selected = this.selected.saturating_sub(1),
                    _ => return,
                }
                this.scroll
                    .scroll_to_item(this.selected, ScrollStrategy::Top);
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
                    .text_caption()
                    .text_color(cx.theme().muted_foreground)
                    .child(hint),
            );
        let Some(file) = self.current() else {
            return panel.when(!self.scanning, |p| {
                p.child(
                    div()
                        .py_3()
                        .text_label()
                        .child(lang.text("No matching attachments", "Ingen samsvarende vedlegg")),
                )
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
        let actions = h_flex()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_2()
            .child(div().text_label().flex_1().min_w_0().truncate().child(name))
            .child(
                Button::new("preview-attachment")
                    .small()
                    .label(lang.text("Preview", "Forhåndsvis"))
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
                .text_caption()
                .text_color(cx.theme().muted_foreground)
                .child(summary),
        );
        let mut refs = v_flex()
            .id("attachment-references")
            .items_start()
            .max_h(px(100.))
            .overflow_y_scroll();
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
    fn attachment_list_fits_short_results_then_scrolls_at_six_rows() {
        for height in [28., 32., 36.] {
            assert_eq!(list_height(1, px(height)), px(height));
            assert_eq!(list_height(4, px(height)), px(4. * height));
            assert_eq!(list_height(400, px(height)), px(6. * height));
        }
    }
}
