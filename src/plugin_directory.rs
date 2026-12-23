//! Optional catalog browser. No catalog is consulted at launch or when opening a vault.
use super::*;
use crate::accessibility::{KeyboardScroll, KeyboardStopExt as _};
use crate::extensions::{
    self,
    directory::{self, Action, Entries, Entry, Problem},
    v2::{self, Capability},
};

struct Directory {
    workspace: WeakEntity<Workspace>,
    root: PathBuf,
    language: Language,
    query: Entity<InputState>,
    _search: Subscription,
    source: Option<String>,
    /// The catalog file behind `entries`. `None` lists previous versions.
    catalog: Option<PathBuf>,
    entries: Entries,
    busy: bool,
    error: Option<Problem>,
    scroll: KeyboardScroll,
}

impl Workspace {
    /// The catalog browser sits on the Extensions page. `None` in safe mode
    /// and without a vault, where there is nothing to install into.
    pub(crate) fn directory_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyView> {
        let l = self.settings.language;
        if v2::safe_mode() {
            return None;
        }
        let root = self.vault.read(cx).root.clone()?;
        let workspace = cx.weak_entity();
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(search_label(l)));
        let directory = cx.new(|cx: &mut Context<Directory>| {
            let search = cx.subscribe(&query, |this, _, event, cx| {
                if matches!(event, input::InputEvent::Change) {
                    this.scroll.set_offset(Default::default());
                    cx.notify();
                }
            });
            Directory {
                workspace,
                root,
                language: l,
                query,
                _search: search,
                source: None,
                catalog: None,
                entries: vec![],
                busy: false,
                error: None,
                scroll: Default::default(),
            }
        });
        Some(directory.into())
    }

    /// A catalog on that page, read at once. The threads that read files are
    /// all taken when every test runs.
    #[cfg(test)]
    pub(crate) fn open_catalog(page: AnyView, file: &Path, cx: &mut App) {
        let page = page.downcast::<Directory>().unwrap();
        page.update(cx, |page, cx| {
            page.source = Some(file.display().to_string());
            let read = directory::load(&page.root, &extensions::user_dir(), Some(file));
            page.entries = read.unwrap();
            cx.notify();
        });
    }
}

fn search_label(l: Language) -> &'static str {
    l.text(
        "Search plugins, authors or permissions…",
        "Søk etter utvidelser, forfattere eller tillatelser…",
    )
}

impl Problem {
    fn text(self, l: Language) -> &'static str {
        match self {
            Self::SafeMode => l.text("Safe mode skips all third-party plugins.", "Sikker modus hopper over alle tredjepartsutvidelser."),
            Self::Catalog => l.text("Cannot read this local catalog. Choose a regular JSON file of up to 2 MiB and 128 entries.",
                "Kan ikke lese katalogen. Velg en vanlig JSON-fil på inntil 2 MiB med høyst 128 oppføringer."),
            Self::Unavailable => l.text("Package unavailable in this catalog", "Pakken mangler i denne katalogen"),
            Self::Invalid => l.text("Invalid listing or package", "Ugyldig oppføring eller pakke"),
            Self::Incompatible => l.text("Incompatible platform or API version", "Ikke kompatibel med plattformen eller API-versjonen"),
            Self::Conflict => l.text("Conflicting ID, version or file. Check installed plugins.", "Konflikt i ID, versjon eller fil. Sjekk installerte utvidelser."),
            Self::Installed => l.text("Installed", "Installert"),
            Self::Older => l.text("Newer version installed", "Nyere versjon er installert"),
            Self::Changed => l.text("Vault or installation changed. Reopen the directory.", "Hvelvet eller installasjonen er endret. Åpne katalogen på nytt."),
            Self::Storage => l.text("Cannot use the plugin folder. Check files and permissions.", "Kan ikke bruke utvidelsesmappen. Sjekk filer og tillatelser."),
            Self::Full => l.text("Plugin or recovery folder full (128 files).", "Mappen for utvidelser eller sikkerhetskopier er full (128 filer)."),
            Self::Access => l.text("Could not reset permissions. The plugin is unchanged.", "Kunne ikke nullstille tillatelser. Utvidelsen er uendret."),
        }
    }
}

impl Action {
    fn label(self, l: Language) -> &'static str {
        match self {
            Self::Install => l.text("Install", "Installer"),
            Self::Update => l.text("Update", "Oppdater"),
            Self::Restore => l.text("Restore", "Gjenopprett"),
        }
    }

    fn title(self, l: Language) -> &'static str {
        match self {
            Self::Install => l.text("Review installation", "Se gjennom installasjonen"),
            Self::Update => l.text("Review update", "Se gjennom oppdateringen"),
            Self::Restore => l.text("Review recovery", "Se gjennom gjenopprettingen"),
        }
    }
}

fn permissions(items: &[Capability], l: Language) -> String {
    if items.is_empty() {
        return l.text("None", "Ingen").to_owned();
    }
    items
        .iter()
        .map(|p| p.description(l))
        .collect::<Vec<_>>()
        .join(" · ")
}

impl Directory {
    fn choose(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.language.text("Open catalog", "Åpne katalog").into()),
        });
        cx.spawn_in(window, async move |this, window| {
            let paths = crate::file_dialog::chosen(paths, window).await;
            if let Some(path) = paths.and_then(|paths| paths.into_iter().next()) {
                let _ = window.update(|window, cx| {
                    this.update(cx, |this, cx| this.load(Some(path), window, cx))
                });
            }
        })
        .detach();
    }

    fn load(&mut self, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        self.entries.clear();
        self.scroll = Default::default();
        self.catalog.clone_from(&path);
        let l = self.language;
        self.source = Some(path.as_ref().map_or_else(
            || {
                l.text("Previous versions", "Tidligere versjoner")
                    .to_owned()
            },
            |p| p.display().to_string(),
        ));
        self.query
            .update(cx, |field, cx| field.set_value("", window, cx));
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, window| {
            let result = smol::unblock(move || {
                directory::load(&root, &extensions::user_dir(), path.as_deref())
            })
            .await;
            let _ = window.update(|window, cx| {
                this.update(cx, |this, cx| {
                    this.busy = false;
                    match result {
                        Ok(entries) => {
                            this.entries = entries;
                            this.query.update(cx, |field, cx| field.focus(window, cx));
                        }
                        Err(problem) => this.error = Some(problem),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
        cx.notify();
    }

    fn confirm(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let ws = workspace.read(cx);
        let review = self
            .entries
            .get(index)
            .and_then(|e| e.as_ref().ok())
            .and_then(|e| e.review.as_ref().ok());
        let result = if ws.vault.read(cx).root.as_ref() == Some(&self.root)
            && ws.settings.toolbar_layout.show_developer_tools
        {
            review
                .ok_or(Problem::Changed)
                .and_then(|plan| plan.apply(&self.root))
        } else {
            Err(Problem::Changed)
        };
        match result {
            Ok(()) => {
                workspace.update(cx, |ws, cx| {
                    ws.palette_sections.clear();
                    // The Plugins list above reads the new files.
                    ws.plugin_listing = None;
                    cx.notify();
                });
                let catalog = self.catalog.clone();
                self.load(catalog, window, cx);
            }
            Err(problem) => {
                self.error = Some(problem);
                cx.notify();
            }
        }
    }

    fn review(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Ok(entry)) = self.entries.get(index) else {
            return;
        };
        let Ok(plan) = &entry.review else {
            return;
        };
        let l = self.language;
        let owner = cx.entity();
        let action = plan.action;
        let title = action.title(l);
        let label = action.label(l);
        let plugin = &plan.plugin;
        let name = format!("{} · {}", plugin.name.text(l), plugin.id);
        let confirm = format!("{label} · {name} · {}", plugin.version);
        let version = plan.before.as_ref().map_or_else(
            || plugin.version.clone(),
            |old| format!("{} → {}", old.plugin.version, plugin.version),
        );
        let mut lines = vec![format!("{name} · {version} · API {}", plugin.api_version)];
        if let Some(info) = &entry.listing {
            lines.push(format!(
                "{} · {} · {}",
                l.text("Source", "Kilde"),
                info.author,
                info.source
            ));
        }
        lines.extend([
            format!(
                "{} · {}",
                l.text("Destination", "Mål"),
                crate::native_path::desktop(&plan.target).display()
            ),
            format!(
                "{} · {}",
                l.text("Requested access", "Ønsket tilgang"),
                permissions(&plugin.permissions, l)
            ),
        ]);
        if plan.before.is_some() {
            lines.push(format!(
                "{} · {}",
                l.text("Added", "Lagt til"),
                permissions(&plan.added(), l)
            ));
            lines.push(format!(
                "{} · {}",
                l.text("Removed", "Fjernet"),
                permissions(&plan.removed(), l)
            ));
        }
        for command in &plugin.commands {
            lines.push(plugin_panel::describe_command(command, l));
        }
        let notice = l.text("Only this vault changes. The plugin will be disabled. Review its permissions under Plugins before enabling it.",
            "Bare dette hvelvet endres. Utvidelsen blir deaktivert. Se gjennom tillatelsene under Programtillegg før du aktiverer den.");
        window.open_dialog(cx, move |dialog, window, cx| {
            let owner = owner.clone();
            dialog
                .named_dialog(title, DialogSize::Medium, l, cx)
                .overlay_closable(false)
                .on_ok(|_, _, _| false)
                .child(
                    v_flex()
                        .w_full()
                        .gap_2()
                        .text_label()
                        .max_h((window.viewport_size().height - px(245.)).clamp(px(90.), px(410.)))
                        .children(lines.iter().enumerate().map(|(i, text)| {
                            div()
                                .flex_none()
                                .id(("review-line", i))
                                .role(Role::Label)
                                .aria_label(text.clone())
                                .when(i == 0, |d| d.font_semibold())
                                .child(text.clone())
                        }))
                        .overflow_y_scrollbar(),
                )
                .child(div().text_label().child(notice))
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("cancel-plugin-install")
                                .label(l.text("Cancel", "Avbryt"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("confirm-plugin-install")
                                .primary()
                                .label(label)
                                .accessibility_label(confirm.clone())
                                .on_click(move |_, window, cx| {
                                    owner.update(cx, |this, cx| this.confirm(index, window, cx))
                                }),
                        ),
                )
        });
    }

    fn row(&self, index: usize, entry: &Entry, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.language;
        let h = &entry.header;
        let mut title = format!("{} · {}", h.name.text(l), h.version);
        let mut lines = Vec::new();
        if let Some(info) = &entry.listing {
            title.push_str(&format!(" · {}", info.author));
            lines.push(info.purpose.text(l).to_owned());
            lines.push(format!(
                "{} · API {} · {}",
                h.id,
                h.api_version,
                info.platforms.join(", ")
            ));
            lines.push(format!("{} · {}", l.text("Source", "Kilde"), info.source));
            lines.push(format!(
                "{} · {}",
                l.text("Release", "Utgave"),
                info.release.text(l)
            ));
        } else {
            lines.push(format!(
                "{} · API {} · {}",
                h.id,
                h.api_version,
                l.text("Local backup", "Lokal sikkerhetskopi")
            ));
        }
        lines.push(format!(
            "{} · {}",
            l.text("Access", "Tilgang"),
            permissions(&h.permissions, l)
        ));
        let mut top = h_flex().w_full().gap_2().flex_wrap().child(
            div()
                .id(("listing", index))
                .role(Role::Heading)
                .aria_label(title.clone())
                .font_semibold()
                .child(title.clone()),
        );
        match &entry.review {
            Ok(plan) => {
                let label = format!("{}…", plan.action.title(l));
                top = top.child(
                    Button::new(("plugin-review", index))
                        .small()
                        .accessibility_label(format!("{label} · {title}"))
                        .label(label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.review(index, window, cx);
                        })),
                );
            }
            Err(problem) => {
                let status = problem.text(l);
                top = top.child(
                    div()
                        .id(("package-state", index))
                        .role(Role::Status)
                        .aria_label(status)
                        .text_caption()
                        .text_color(cx.theme().muted_foreground)
                        .child(status),
                );
            }
        }
        v_flex()
            .flex_none()
            .w_full()
            .gap_1()
            .py_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(top)
            .children(lines.into_iter().enumerate().map(|(i, text)| {
                div()
                    .id(("listing-detail", index * 5 + i))
                    .role(Role::Label)
                    .aria_label(text.clone())
                    .text_caption()
                    .child(text)
            }))
    }
}

impl Render for Directory {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.language;
        let open = l.text("Open catalog…", "Åpne katalog…");
        let previous = l.text("Previous versions", "Tidligere versjoner");
        let mut content = v_flex().w_full().gap_2().text_label()
            .child(div().text_caption().text_color(cx.theme().muted_foreground).child(l.text("Open a local JSON catalog to compare plugins offline. Browsing runs nothing. Check the author and source before installing.",
                "Åpne en lokal JSON-katalog for å sammenligne utvidelser uten nett. Ingenting kjøres. Sjekk forfatter og kilde før installasjon.")))
            .child(h_flex().w_full().gap_2().flex_wrap()
                .child(Button::new("open-catalog").small().label(open).accessibility_label(open)
                    .disabled(self.busy).on_click(cx.listener(Self::choose)))
                .child(Button::new("recover-plugins").small().label(previous).accessibility_label(previous)
                    .disabled(self.busy).on_click(cx.listener(|this, _, window, cx| this.load(None, window, cx))))
                .keyboard_stop());
        if let Some(problem) = self.error {
            let text = problem.text(l);
            content = content.child(
                div()
                    .id("catalog-error")
                    .role(Role::Alert)
                    .aria_label(text)
                    .text_color(cx.theme().danger)
                    .child(text),
            );
        }
        let Some(source) = &self.source else {
            if self.error.is_some() || self.busy {
                return content;
            }
            return content.child(crate::dialogs::empty_panel(
                assets::IconName::BookOpen,
                l.text("No catalog open", "Ingen katalog åpen"),
                l.text(
                    "A catalog is a JSON file on this computer that lists plugins. Rísta keeps no catalog between visits: open the file each time.",
                    "En katalog er en JSON-fil på denne maskinen med en liste over utvidelser. Rísta husker ingen katalog: åpne filen hver gang.",
                ),
                cx,
            ));
        };
        if self.busy {
            return content.child(l.text("Reading local files…", "Leser lokale filer…"));
        }
        if self.entries.is_empty() && self.error.is_some() {
            return content;
        }
        let query = self.query.read(cx).value().trim().to_lowercase();
        let mut results = v_flex()
            .w_full()
            .id("directory-results")
            .track_scroll(&self.scroll)
            .max_h(px(360.))
            .overflow_y_scroll();
        let mut count = 0;
        for (i, item) in self.entries.iter().enumerate() {
            match item {
                Ok(entry) if entry.matches(&query) => {
                    results = results.child(self.row(i, entry, cx).keyboard_stop())
                }
                Err(problem) if query.is_empty() => {
                    let message = format!("#{} · {}", i + 1, problem.text(l));
                    results = results.child(
                        div()
                            .id(("invalid-package", i))
                            .role(Role::Alert)
                            .aria_label(message.clone())
                            .text_color(cx.theme().danger)
                            .child(message),
                    );
                }
                _ => continue,
            }
            count += 1;
        }
        let status = if count == 0 {
            l.text("No matching plugins", "Ingen treff").to_owned()
        } else {
            format!("{} · {count}", l.text("Results", "Treff"))
        };
        content
            .child(
                Input::new(&self.query)
                    .aria_label(search_label(l))
                    .keyboard_stop(),
            )
            .child(
                h_flex()
                    .gap_2()
                    .w_full()
                    .text_caption()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        div()
                            .id("directory-count")
                            .role(Role::Status)
                            .aria_label(status.clone())
                            .child(status),
                    )
                    .child(div().min_w_0().flex_1().truncate().child(source.clone())),
            )
            .child(results.follows_keyboard(&self.scroll))
    }
}
