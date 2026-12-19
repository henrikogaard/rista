//! Maintenance: one page for a vault's links, attachments, compatibility
//! check and deleted files. Each used to be a dialog of its own.
use super::*;
use crate::link_health::LinkHealth;
use folder_dashboard::{PageTool, ToolKind};

/// The parts of the Maintenance page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Links,
    Attachments,
    Compatibility,
    Deleted,
}

/// How many rows a list shows before the reader asks for more.
const ROWS: usize = 100;

struct Deleted {
    trashed: String,
    original: String,
    at: Option<i64>,
    /// The first words of a deleted note.
    excerpt: String,
}

/// When a file went to the trash. Its name there is `<seconds>--<name>`.
fn deleted_at(trashed: &str) -> Option<i64> {
    trashed.split_once("--")?.0.parse().ok()
}

fn deleted_excerpt(path: &Path) -> String {
    if !crate::folder::home::is_note(path) {
        return String::new();
    }
    let mut start = Vec::new();
    let read = std::fs::File::open(path).and_then(|file| file.take(8192).read_to_end(&mut start));
    if read.is_err() {
        return String::new();
    }
    // The note's own description, or its first words: what its card showed.
    crate::folder::Metadata::parse(&String::from_utf8_lossy(&start), "").description
}

pub(super) struct Care {
    workspace: WeakEntity<Workspace>,
    vault: Entity<Vault>,
    language: Language,
    part: Part,
    health: LinkHealth,
    deleted: Vec<Deleted>,
    /// Files changed while the page was not on screen.
    stale: bool,
    /// Rows the open part's lists show.
    rows: usize,
    attachments: Option<Entity<attachment_browser::Browser>>,
    compatibility: Option<Entity<migration_panel::Migration>>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl Workspace {
    /// Open Maintenance on `part`, or where the reader left it.
    pub(super) fn open_care(
        &mut self,
        part: Option<Part>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.vault.read(cx).root.clone() else {
            self.note_status(self.tr("Open a folder first", "Åpne en mappe først"), cx);
            return;
        };
        let care = match &self.care {
            Some(care) => care.clone(),
            None => {
                let workspace = cx.weak_entity();
                let vault = self.vault.clone();
                let language = self.settings.language;
                let care = cx.new(|cx: &mut Context<Care>| Care {
                    workspace,
                    language,
                    part: Part::Links,
                    health: LinkHealth::default(),
                    deleted: Vec::new(),
                    // The first showing reads the trash, for the count on its part.
                    stale: true,
                    rows: ROWS,
                    attachments: None,
                    compatibility: None,
                    focus: cx.focus_handle(),
                    scroll: ScrollHandle::new(),
                    _subscription: cx.subscribe(&vault, |this, _, event, cx| {
                        if !matches!(event, VaultEvent::Files { .. }) {
                            return;
                        }
                        // A page nobody is looking at reads nothing until it is shown.
                        let shown = this.workspace.upgrade().is_some_and(|workspace| {
                            workspace.read(cx).tool_page() == Some(ToolKind::Care)
                        });
                        if shown {
                            this.read_deleted(cx);
                            cx.notify();
                        } else {
                            this.stale = true;
                        }
                    }),
                    vault,
                });
                self.care = Some(care.clone());
                care
            }
        };
        let part = part.unwrap_or_else(|| care.read(cx).part);
        match part {
            Part::Attachments if care.read(cx).attachments.is_none() => {
                let browser = self.new_attachment_browser(root, window, cx);
                care.update(cx, |care, _| care.attachments = Some(browser));
            }
            Part::Compatibility if care.read(cx).compatibility.is_none() => {
                // A vault that cannot be read has already said why.
                let Some(plan) = self.vault_import_plan(false, window, cx) else {
                    return;
                };
                let check = self.new_migration(plan, cx);
                care.update(cx, |care, _| care.compatibility = Some(check));
            }
            Part::Compatibility => {
                // The page outlives a change of settings. Show what an import
                // would change now.
                let check = care.read(cx).compatibility.clone();
                if let (Some(check), Some(plan)) =
                    (check, self.vault_import_plan(false, window, cx))
                {
                    check.update(cx, |check, cx| check.set_plan(plan, cx));
                }
            }
            _ => {}
        }
        care.update(cx, |care, cx| care.show(part, cx));
        // The offer to review this vault's settings is taken up, whichever
        // way the page was opened.
        if part == Part::Compatibility {
            self.offer_answered();
        }
        if self.tool_page() == Some(ToolKind::Care) {
            cx.notify();
        } else {
            let focus = care.read(cx).focus.clone();
            self.open_tool_page(
                PageTool {
                    kind: ToolKind::Care,
                    view: care.clone().into(),
                    focus,
                },
                window,
                cx,
            );
        }
        // The list of attachments answers to the arrow keys from its filter.
        if part == Part::Attachments {
            if let Some(browser) = care.read(cx).attachments.clone() {
                browser.update(cx, |browser, cx| browser.focus_filter(window, cx));
            }
        }
    }

    /// Whether `part` of Maintenance is what the window shows.
    pub(super) fn care_shows(&self, part: Part, cx: &App) -> bool {
        self.tool_page() == Some(ToolKind::Care)
            && self
                .care
                .as_ref()
                .is_some_and(|care| care.read(cx).part == part)
    }

    pub(super) fn show_link_health(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_care(Some(Part::Links), window, cx);
    }

    pub(super) fn show_attachments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_care(Some(Part::Attachments), window, cx);
        // The command asks for every attachment, whatever was filtered before.
        if let Some(browser) = self
            .care
            .as_ref()
            .and_then(|care| care.read(cx).attachments.clone())
        {
            browser.update(cx, |browser, cx| browser.show_all(window, cx));
        }
    }

    pub(super) fn show_unused_attachments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_care(Some(Part::Attachments), window, cx);
        if let Some(browser) = self
            .care
            .as_ref()
            .and_then(|care| care.read(cx).attachments.clone())
        {
            browser.update(cx, |browser, cx| browser.only_unused(window, cx));
        }
    }

    pub(super) fn show_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_care(Some(Part::Deleted), window, cx);
    }

    /// Put a deleted file back where it was.
    fn restore_deleted(&mut self, trashed: &str, original: &str, cx: &mut Context<Self>) {
        let Some(root) = self.vault.read(cx).root.clone() else {
            return;
        };
        if crate::history::restore(&root, trashed).is_ok() {
            self.note_status(
                self.settings.language.pick(
                    format!("Restored {original}"),
                    format!("Gjenopprettet {original}"),
                ),
                cx,
            );
        } else {
            self.note_problem(
                self.tr(
                    "Cannot restore. Check the original location and file availability.",
                    "Kan ikke gjenopprette. Kontroller originalplasseringen og tilgangen til filen.",
                ),
                cx,
            );
        }
        self.vault.update(cx, |vault, cx| vault.refresh(cx));
        if let Some(care) = &self.care {
            care.update(cx, |care, cx| {
                care.read_deleted(cx);
                cx.notify();
            });
        }
    }
}

impl Care {
    fn show(&mut self, part: Part, cx: &mut Context<Self>) {
        self.part = part;
        self.rows = ROWS;
        // A scan reads every note. It runs when the reader asks for it.
        match part {
            Part::Links => self.health = self.vault.read(cx).link_health(),
            Part::Attachments => {
                if let Some(browser) = &self.attachments {
                    browser.update(cx, |browser, cx| browser.catch_up(cx));
                }
            }
            Part::Deleted | Part::Compatibility => {}
        }
        if std::mem::take(&mut self.stale) || part == Part::Deleted {
            self.read_deleted(cx);
        }
        cx.notify();
    }

    fn read_deleted(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.vault.read(cx).root.clone() else {
            self.deleted.clear();
            return;
        };
        let mut known: HashMap<String, String> = self
            .deleted
            .drain(..)
            .map(|deleted| (deleted.trashed, deleted.excerpt))
            .collect();
        self.deleted = crate::history::trash_entries(&root)
            .into_iter()
            .map(|entry| Deleted {
                at: deleted_at(&entry.trashed),
                excerpt: known.remove(&entry.trashed).unwrap_or_else(|| {
                    deleted_excerpt(&crate::history::trashed_path(&root, &entry.trashed))
                }),
                trashed: entry.trashed,
                original: entry.original,
            })
            .collect();
        // Newest first: the file just deleted is the one looked for.
        self.deleted
            .sort_by_key(|deleted| std::cmp::Reverse(deleted.at));
    }

    fn open(&self, path: PathBuf) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let workspace = self.workspace.clone();
        move |_, window, cx| {
            let workspace = workspace.clone();
            let path = path.clone();
            window.defer(cx, move |window, cx| {
                let _ = workspace.update(cx, |ws, cx| ws.open_path(path, window, cx));
            });
        }
    }

    fn more(&self, total: usize, cx: &Context<Self>) -> Option<Button> {
        let lang = self.language;
        (total > self.rows).then(|| {
            Button::new("care-more")
                .ghost()
                .small()
                .min_h(Metrics::get(cx).target)
                .label(format!(
                    "{} {}",
                    lang.text("Show more of", "Vis flere av"),
                    total - self.rows
                ))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.rows += 2 * ROWS;
                    cx.notify();
                }))
        })
    }

    fn links(&self, cx: &Context<Self>) -> Div {
        let lang = self.language;
        let ui = Metrics::get(cx);
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let root = self.vault.read(cx).root.clone();
        let mut list = v_flex().w_full().gap(ui.inset).child(
            h_flex()
                .gap(ui.gap)
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_label()
                        .text_color(muted)
                        .child(lang.text(
                            "Links that lead nowhere, and notes that nothing links to. Open one to mend it.",
                            "Lenker som ikke fører noe sted, og notater ingenting lenker til. Åpne et for å rette det.",
                        )),
                )
                .child(
                    Button::new("care-links-again")
                        .ghost()
                        .small()
                        .min_h(ui.target)
                        .icon(assets::IconName::RefreshCw)
                        .label(lang.text("Check again", "Sjekk på nytt"))
                        .on_click(cx.listener(|this, _, _, cx| this.show(Part::Links, cx))),
                ),
        );
        if self.health.is_empty() {
            return list.child(empty_state(
                assets::IconName::CircleCheck,
                lang.text("Every link leads somewhere", "Alle lenker fører et sted"),
                lang.text(
                    "No broken links, and every note is linked from another.",
                    "Ingen ødelagte lenker, og alle notater er lenket fra et annet.",
                ),
                cx,
            ));
        }
        let row = |id: (&'static str, usize), path: &Path, target: Option<&str>| {
            let source = root
                .as_deref()
                .and_then(|root| path.strip_prefix(root).ok())
                .unwrap_or(path);
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let folder = source
                .parent()
                .filter(|dir| !dir.as_os_str().is_empty())
                .map(|dir| dir.display().to_string());
            let label = match target {
                Some(target) => format!("{} → {target}", source.display()),
                None => source.display().to_string(),
            };
            h_flex()
                .id(id)
                .named_action(label, theme.ring)
                .w_full()
                .min_h(ui.row)
                .px_2()
                .gap(ui.gap)
                .items_center()
                .rounded(theme.radius)
                .cursor_pointer()
                .hover(|row| row.bg(theme.muted.opacity(0.45)))
                .child(
                    Icon::new(if target.is_some() {
                        assets::IconName::Link2Off
                    } else {
                        assets::IconName::FileText
                    })
                    .size_4()
                    .flex_none()
                    .text_color(muted),
                )
                .child(div().min_w_0().truncate().child(name))
                .when_some(target, |row, target| {
                    row.child(
                        Icon::new(assets::IconName::ArrowRight)
                            .size_3()
                            .flex_none()
                            .text_color(muted),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.danger)
                            .child(target.to_owned()),
                    )
                })
                .child(div().flex_1())
                .when_some(folder, |row, folder| {
                    row.child(
                        div()
                            .flex_none()
                            .max_w(relative(0.4))
                            .truncate()
                            .text_label()
                            .text_color(muted)
                            .child(folder),
                    )
                })
                .on_click(self.open(path.to_owned()))
        };
        let heading = |label: &'static str, count: usize, hint: &'static str| {
            v_flex()
                .px_2()
                .pb_1()
                .child(ui.section(format!("{label} · {count}"), cx))
                .child(div().text_caption().text_color(muted).child(hint))
        };
        if !self.health.broken.is_empty() {
            list = list.child(
                v_flex()
                    .w_full()
                    .child(heading(
                        lang.text("Broken links", "Ødelagte lenker"),
                        self.health.broken.len(),
                        lang.text(
                            "The note on the left links to something that is not in the vault.",
                            "Notatet til venstre lenker til noe som ikke finnes i hvelvet.",
                        ),
                    ))
                    .children(self.health.broken.iter().take(self.rows).enumerate().map(
                        |(index, broken)| {
                            row(("care-broken", index), &broken.source, Some(&broken.target))
                        },
                    )),
            );
        }
        if !self.health.orphans.is_empty() {
            list = list.child(
                v_flex()
                    .w_full()
                    .child(heading(
                        lang.text("Notes without links to them", "Notater uten lenker til seg"),
                        self.health.orphans.len(),
                        lang.text(
                            "Nothing wrong with these. They are only reachable by name or search.",
                            "Ikke noe galt med disse. De kan bare nås med navn eller søk.",
                        ),
                    ))
                    .children(
                        self.health
                            .orphans
                            .iter()
                            .take(self.rows)
                            .enumerate()
                            .map(|(index, orphan)| row(("care-orphan", index), orphan, None)),
                    ),
            );
        }
        list.children(self.more(self.health.broken.len().max(self.health.orphans.len()), cx))
    }

    fn deleted_files(&self, cx: &Context<Self>) -> Div {
        let lang = self.language;
        let ui = Metrics::get(cx);
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let today = chrono::Local::now().date_naive();
        let mut list = v_flex().w_full().child(
            div()
                .pb(ui.gap)
                .text_label()
                .text_color(muted)
                .child(lang.text(
                "Files you deleted, newest first. Restore puts one back where it was.",
                "Filer du har slettet, nyeste først. Gjenopprett legger en tilbake der den var.",
            )),
        );
        if self.deleted.is_empty() {
            return list.child(empty_state(
                assets::IconName::Trash,
                lang.text("The trash is empty", "Papirkurven er tom"),
                lang.text(
                    "Notes you delete wait here until you restore them.",
                    "Notater du sletter, ligger her til du henter dem tilbake.",
                ),
                cx,
            ));
        }
        for (index, deleted) in self.deleted.iter().take(self.rows).enumerate() {
            let original = Path::new(&deleted.original);
            let name = original
                .file_name()
                .unwrap_or(original.as_os_str())
                .to_string_lossy()
                .into_owned();
            let folder = original
                .parent()
                .filter(|dir| !dir.as_os_str().is_empty())
                .map(|dir| dir.display().to_string());
            let day = deleted
                .at
                .and_then(|at| chrono::TimeZone::timestamp_opt(&chrono::Local, at, 0).single())
                .map(|at| crate::workspace_design::day_label(at.date_naive(), today, lang));
            let icon = if original.extension().is_none() {
                assets::IconName::Folder
            } else if crate::folder::home::is_note(original) {
                assets::IconName::FileText
            } else {
                assets::IconName::File
            };
            let workspace = self.workspace.clone();
            let (trashed, path) = (deleted.trashed.clone(), deleted.original.clone());
            list = list.child(
                h_flex()
                    .w_full()
                    .min_h(ui.row)
                    .px_2()
                    .py_1p5()
                    .gap(ui.gap)
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border.opacity(0.6))
                    .child(Icon::new(icon).size_4().flex_none().text_color(muted))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().w_full().truncate().font_medium().child(name))
                            .when(!deleted.excerpt.is_empty(), |text| {
                                text.child(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .text_label()
                                        .text_color(muted)
                                        .child(deleted.excerpt.clone()),
                                )
                            }),
                    )
                    .children(folder.map(|folder| {
                        div()
                            .flex_none()
                            .max_w(relative(0.3))
                            .truncate()
                            .text_label()
                            .text_color(muted)
                            .child(folder)
                    }))
                    .children(day.map(|day| {
                        div()
                            .flex_none()
                            .text_caption()
                            .text_color(muted)
                            .child(day)
                    }))
                    .child(
                        Button::new(("care-restore", index))
                            .ghost()
                            .small()
                            .min_h(ui.target)
                            .icon(assets::IconName::ArchiveRestore)
                            .label(lang.text("Restore", "Gjenopprett"))
                            .accessibility_label(format!(
                                "{} · {}",
                                lang.text("Restore", "Gjenopprett"),
                                deleted.original
                            ))
                            .on_click(move |_, window, cx| {
                                let workspace = workspace.clone();
                                let (trashed, path) = (trashed.clone(), path.clone());
                                window.defer(cx, move |_, cx| {
                                    let _ = workspace.update(cx, |ws, cx| {
                                        ws.restore_deleted(&trashed, &path, cx)
                                    });
                                });
                            }),
                    ),
            );
        }
        list.children(self.more(self.deleted.len(), cx))
    }
}

impl Render for Care {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(workspace) = self.workspace.upgrade() {
            let language = workspace.read(cx).settings.language;
            if language != self.language {
                self.language = language;
                if let Some(browser) = &self.attachments {
                    browser.update(cx, |browser, _| browser.set_language(language));
                }
                if let Some(check) = &self.compatibility {
                    check.update(cx, |check, _| check.set_language(language));
                }
            }
        }
        let lang = self.language;
        let ui = Metrics::get(cx);
        let muted = cx.theme().muted_foreground;
        let parts = [
            (
                Part::Links,
                assets::IconName::Link2Off,
                lang.text("Links", "Lenker"),
                self.health.broken.len(),
            ),
            (
                Part::Attachments,
                assets::IconName::Paperclip,
                lang.text("Attachments", "Vedlegg"),
                0,
            ),
            (
                Part::Compatibility,
                assets::IconName::ShieldCheck,
                lang.text("Compatibility", "Kompatibilitet"),
                0,
            ),
            (
                Part::Deleted,
                assets::IconName::Trash,
                lang.text("Deleted files", "Slettede filer"),
                self.deleted.len(),
            ),
        ];
        let tabs =
            h_flex()
                .flex_wrap()
                .gap_1()
                .children(parts.into_iter().enumerate().map(
                    |(index, (part, icon, label, count))| {
                        Button::new(("care-part", index))
                            .ghost()
                            .small()
                            .icon(icon)
                            .label(label)
                            .when(count > 0, |button| {
                                button
                                    .accessibility_label(format!("{label} · {count}"))
                                    .child(
                                        div()
                                            .text_caption()
                                            .text_color(muted)
                                            .child(count.to_string()),
                                    )
                            })
                            .map(|button| ui.choice(button, part == self.part, cx))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                // The workspace makes the part's own view the first time.
                                let workspace = this.workspace.clone();
                                window.defer(cx, move |window, cx| {
                                    let _ = workspace
                                        .update(cx, |ws, cx| ws.open_care(Some(part), window, cx));
                                });
                            }))
                    },
                ));
        let body = match self.part {
            Part::Links => self.links(cx).into_any_element(),
            Part::Deleted => self.deleted_files(cx).into_any_element(),
            Part::Attachments => self
                .attachments
                .clone()
                .map(IntoElement::into_any_element)
                .unwrap_or_else(|| div().into_any_element()),
            Part::Compatibility => self
                .compatibility
                .clone()
                .map(IntoElement::into_any_element)
                .unwrap_or_else(|| div().into_any_element()),
        };
        // A list ends where a line of a note would, under a title and tabs
        // that stay in place from part to part. Attachments is a table.
        let body = div()
            .w_full()
            .when(self.part != Part::Attachments, |body| {
                body.max_w(px(crate::workspace_design::READING_WIDTH))
            })
            .child(body);
        let column = ui
            .page_column()
            .child(ui.page_title(
                assets::IconName::Wrench,
                lang.text("Maintenance", "Vedlikehold"),
                "",
                cx,
            ))
            .child(tabs)
            .child(body);
        v_flex()
            .size_full()
            .tab_group()
            .track_focus(&self.focus)
            .child(
                div()
                    .id("care-page")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(v_flex().w_full().items_center().child(column)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::deleted_at;

    #[test]
    fn a_deleted_file_remembers_when_it_went() {
        assert_eq!(deleted_at("1797559141--Sound map.md"), Some(1_797_559_141));
        assert_eq!(deleted_at("1797559141--a--b.md"), Some(1_797_559_141));
        assert_eq!(deleted_at("Sound map.md"), None);
        assert_eq!(deleted_at("soon--Sound map.md"), None);
    }
}
