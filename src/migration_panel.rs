//! Optional compatibility check and explicit, vault-scoped preference mapping.
use super::*;
use crate::vault_check::{self, Kind, Report};
use crate::vault_settings_import::{ImportCategory, ImportPlan, PreviewChange};
use gpui_kit::component::checkbox::Checkbox;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub(super) struct Migration {
    workspace: WeakEntity<Workspace>,
    language: Language,
    plan: ImportPlan,
    selected: Vec<bool>,
    first_offer: bool,
    /// On the Maintenance page it shows the check alone, without a footer.
    page: bool,
    checking: bool,
    report: Option<Report>,
    cancel: Arc<AtomicBool>,
    scroll: ScrollHandle,
}

impl Drop for Migration {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Workspace {
    pub(super) fn new_migration(
        &self,
        plan: ImportPlan,
        first_offer: bool,
        scan: bool,
        page: bool,
        cx: &mut Context<Self>,
    ) -> Entity<Migration> {
        let language = self.settings.language;
        let workspace = cx.weak_entity();
        cx.new(|cx| {
            let mut view = Migration {
                workspace,
                language,
                selected: vec![true; plan.preview.len()],
                plan,
                first_offer,
                page,
                checking: false,
                report: None,
                cancel: Arc::new(AtomicBool::new(false)),
                scroll: ScrollHandle::new(),
            };
            if scan {
                view.start(cx)
            }
            view
        })
    }

    pub(super) fn show_vault_import_preview(
        &self,
        plan: ImportPlan,
        first_offer: bool,
        scan: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = self.settings.language;
        let panel = self.new_migration(plan, first_offer, scan, false, cx);
        window.open_dialog(cx, move |dialog, _, cx| {
            let view = panel.clone();
            dialog
                .named_dialog(
                    language.text(
                        "Vault compatibility and import",
                        "Hvelvkompatibilitet og import",
                    ),
                    DialogSize::Medium,
                    language,
                    cx,
                )
                .child(panel.clone())
                .on_close(move |_, window, cx| {
                    view.update(cx, |panel, cx| panel.dismiss(window, cx));
                })
        });
    }
}

impl Migration {
    pub(super) fn set_language(&mut self, language: Language) {
        self.language = language;
    }

    fn dismiss(&self, window: &mut Window, cx: &mut App) {
        let workspace = self.workspace.clone();
        let root = self.plan.root.clone();
        let first = self.first_offer;
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |ws, cx| {
                if first {
                    ws.persist_vault_import_dismissal(&root, cx);
                }
                ws.refocus(window, cx);
            });
        });
    }

    /// Check again. The enabled plugins are read from the vault again first:
    /// the page stays for as long as the vault is open, and they may have
    /// been turned off since it opened. What was chosen for import stays.
    fn check_again(&mut self, cx: &mut Context<Self>) {
        let fresh = self.workspace.upgrade().and_then(|workspace| {
            crate::vault_settings_import::plan_import(&self.plan.root, &workspace.read(cx).settings)
                .ok()
        });
        if let Some(fresh) = fresh {
            self.plan.unsupported_plugins = fresh.unsupported_plugins;
        }
        self.start(cx);
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.checking = true;
        self.scroll = ScrollHandle::new();
        self.report = None;
        let root = self.plan.root.clone();
        let enabled = self.plan.unsupported_plugins.clone();
        let cancel = self.cancel.clone();
        let token = cancel.clone();
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let result = smol::unblock(move || vault_check::scan(&root, enabled, &cancel)).await;
            let _ = this.update(cx, |view, cx| {
                if !Arc::ptr_eq(&view.cancel, &token) {
                    return;
                }
                view.report = result;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn mapping(&self, change: &PreviewChange) -> String {
        let l = self.language;
        let field = &change.field;
        let category = Workspace::import_category_label(change.category, l);
        if change.category == ImportCategory::Hotkeys {
            let name = hotkeys::command(field).map_or(field.as_str(), |c| c.label(l));
            let show = |s: &str| {
                if s.is_empty() {
                    l.text("Unbound", "Ikke tilordnet").to_string()
                } else {
                    Keystroke::parse(s)
                        .ok()
                        .map(|k| Kbd::format(&k))
                        .unwrap_or_else(|| s.to_string())
                }
            };
            let old = self
                .plan
                .hotkey_baseline
                .get(field)
                .and_then(|k| k.as_deref())
                .unwrap_or("");
            return format!(
                "{category} · {name}   {} → {}",
                show(old),
                show(&change.value)
            );
        }
        let label = Workspace::import_field_label(field, l);
        let value = match (change.category, change.value.as_str()) {
            (ImportCategory::Links, "shortest") => l.text("Shortest", "Korteste"),
            (ImportCategory::Links, "relative") => l.text("Relative", "Relativ"),
            (ImportCategory::Links, "absolute") => l.text("Absolute", "Absolutt"),
            (_, "(none)") => l.text("None", "Ingen"),
            (_, value) => value,
        };
        if label == category {
            format!("{label} · {value}")
        } else {
            format!("{category} · {label}   {value}")
        }
    }

    fn choices(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.language;
        let mut list = v_flex().w_full().gap_2();
        if self.plan.preview.is_empty() {
            list = list.child(l.text(
                "No compatible changes to import.",
                "Ingen kompatible endringer å importere.",
            ));
        }
        for (i, row) in self.plan.preview.iter().enumerate() {
            list = list.child(
                div().flex_none().child(
                    Checkbox::new(("mapping", i))
                        .label(self.mapping(row))
                        .checked(self.selected[i])
                        .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                            this.selected[i] = *checked;
                            cx.notify();
                        })),
                ),
            );
        }
        let mut details = self
            .plan
            .warnings
            .iter()
            .map(|w| Workspace::import_warning_label(w, l))
            .collect::<Vec<_>>();
        if self.plan.bookmarks_skipped > 0 {
            details.push(format!(
                "{} · {}",
                l.text("Skipped bookmarks", "Utelatte bokmerker"),
                self.plan.bookmarks_skipped
            ));
        }
        if !self.plan.unsupported_plugins.is_empty() {
            details.push(format!(
                "{} · {}",
                l.text("Enabled plugins", "Aktiverte programtillegg"),
                self.plan.unsupported_plugins.join(", ")
            ));
        }
        if !details.is_empty() {
            list = list
                .child(
                    div()
                        .mt_2()
                        .font_semibold()
                        .child(l.text("Excluded from import", "Utelatt fra importen")),
                )
                .children(details.into_iter().map(|s| div().flex_none().child(s)));
        }
        list
    }

    fn summary(&self, cx: &App) -> Div {
        let l = self.language;
        let ui = Metrics::get(cx);
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let mut list = v_flex().w_full().gap(ui.inset);
        let Some(report) = &self.report else {
            return list.child(
                div()
                    .text_color(muted)
                    .child(l.text("Checking local files…", "Sjekker lokale filer…")),
            );
        };
        let levels = [
            (
                Level::Unsupported,
                assets::IconName::OctagonX,
                theme.danger,
                l.text("Unsupported", "Ikke støttet"),
            ),
            (
                Level::Partial,
                assets::IconName::TriangleAlert,
                theme.warning,
                l.text("Needs review", "Bør sjekkes"),
            ),
            (
                Level::Supported,
                assets::IconName::CircleCheck,
                theme.success,
                l.text("Supported", "Støttet"),
            ),
        ];
        let total = |level: Level| -> usize {
            report
                .groups
                .iter()
                .filter(|(kind, _)| info(**kind, l).0 == level)
                .map(|(_, group)| group.count)
                .sum()
        };
        // The answer first: how much of the vault is in each state.
        let figure = |count: usize, label: &'static str| {
            v_flex()
                .flex_1()
                .min_w(px(104.))
                .px_3()
                .py_2()
                .rounded(theme.radius)
                .bg(theme.muted.opacity(0.35))
                .child(div().text_xl().font_semibold().child(count.to_string()))
                .child(div().text_caption().text_color(muted).child(label))
        };
        list = list.child(
            h_flex()
                .w_full()
                .flex_wrap()
                // A label that wraps must not leave its tile taller than the others.
                .items_stretch()
                .gap(ui.gap)
                .child(figure(
                    report.documents,
                    l.text("Documents checked", "Sjekkede dokumenter"),
                ))
                .children(
                    levels
                        .iter()
                        .map(|(level, _, _, title)| figure(total(*level), title)),
                ),
        );
        for (level, icon, colour, title) in levels {
            let count = total(level);
            if count == 0 {
                continue;
            }
            let mut findings = v_flex().w_full().child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .pb_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(Icon::new(icon).size_4().flex_none().text_color(colour))
                    .child(div().flex_1().min_w_0().font_medium().child(title))
                    .child(div().text_color(muted).child(count.to_string())),
            );
            for (&kind, group) in &report.groups {
                let (status, label, hint) = info(kind, l);
                if status != level {
                    continue;
                }
                findings = findings.child(
                    v_flex()
                        .w_full()
                        .py_1p5()
                        .gap_0p5()
                        .border_b_1()
                        .border_color(theme.border.opacity(0.6))
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .child(div().flex_1().min_w_0().truncate().child(label))
                                .child(div().text_color(muted).child(group.count.to_string())),
                        )
                        .when(!hint.is_empty(), |el| {
                            el.child(div().text_color(muted).child(hint))
                        })
                        // What works needs no examples.
                        .when(level != Level::Supported, |el| {
                            el.children(group.paths.iter().map(|path| {
                                div()
                                    .w_full()
                                    .truncate()
                                    .text_caption()
                                    .text_color(muted)
                                    .child(path.clone())
                            }))
                        }),
                );
            }
            list = list.child(findings);
        }
        if !report.enabled.is_empty() {
            list = list.child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(
                        div()
                            .font_medium()
                            .child(l.text("Enabled plugins", "Aktiverte programtillegg")),
                    )
                    .child(div().text_color(muted).child(l.text(
                        "Enabled does not imply use. Plugins stay outside Rísta.",
                        "Aktivering betyr ikke at tillegget er i bruk. Tillegg importeres ikke.",
                    )))
                    .child(report.enabled.join(", ")),
            );
        }
        list
    }

    /// The check as a part of the Maintenance page: no tabs, no footer.
    fn render_page(&self, cx: &mut Context<Self>) -> Div {
        let l = self.language;
        let ui = Metrics::get(cx);
        let busy = self.report.is_none();
        v_flex()
            .w_full()
            .gap(ui.inset)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap(ui.gap)
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(240.))
                            .text_label()
                            .text_color(cx.theme().muted_foreground)
                            .child(l.text(
                                "What this vault uses that Rísta shows differently, or not at all. The check only reads files, and gives up to five examples of each finding.",
                                "Hva dette hvelvet bruker som Rísta viser annerledes, eller ikke i det hele tatt. Sjekken leser bare filer, og gir opptil fem eksempler på hvert funn.",
                            )),
                    )
                    .child(
                        Button::new("repeat-scan")
                            .small()
                            .ghost()
                            .min_h(ui.target)
                            .icon(assets::IconName::RefreshCw)
                            .label(l.text("Check again", "Sjekk på nytt"))
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| this.check_again(cx))),
                    )
                    .child(
                        Button::new("import-vault-settings")
                            .small()
                            .ghost()
                            .min_h(ui.target)
                            .icon(assets::IconName::Download)
                            .label(l.text("Import vault settings…", "Importer hvelvinnstillinger…"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                let workspace = this.workspace.clone();
                                window.defer(cx, move |window, cx| {
                                    let _ = workspace.update(cx, |ws, cx| {
                                        ws.show_vault_settings_import(false, false, window, cx)
                                    });
                                });
                            })),
                    ),
            )
            .child(self.summary(cx))
    }
}

impl Render for Migration {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.page {
            return self.render_page(cx);
        }
        let l = self.language;
        let busy = self.checking && self.report.is_none();
        let name = self
            .plan
            .root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let selected = self.selected.iter().filter(|&&v| v).count();
        let content = if self.checking {
            self.summary(cx).into_any_element()
        } else {
            self.choices(cx).into_any_element()
        };
        let scope = if self.checking {
            l.text("Read-only check of files on disk. Counts show findings with up to five examples each.",
                "Leser filer på disken uten å endre dem. Viser opptil fem eksempler per funn.")
        } else if self.plan.bookmarks.is_empty() {
            l.text("Only this vault’s preferences and shortcuts change. Your files and app defaults stay untouched.",
                "Kun innstillinger og snarveier i dette hvelvet endres. Filer og appens standardvalg beholdes.")
        } else {
            l.text("Preferences and shortcuts affect only this vault. Selected bookmarks join the shared app list.",
                "Innstillinger og snarveier gjelder kun dette hvelvet. Valgte bokmerker legges til i appens felles liste.")
        };
        let height = (window.viewport_size().height - px(325.)).clamp(px(90.), px(345.));
        let theme = cx.theme();
        v_flex()
            .gap_3()
            .w_full()
            .text_label()
            .child(
                v_flex()
                    .gap_1()
                    .child(div().font_semibold().child(name.into_owned()))
                    .child({
                        let whole = self.plan.root.display().to_string();
                        div()
                            .id("import-root")
                            .role(Role::Label)
                            .aria_label(whole.clone())
                            .text_caption()
                            .text_color(theme.muted_foreground)
                            .child(crate::dialogs::shown_path(&self.plan.root, None))
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(whole.clone())
                                    .build(window, cx)
                            })
                    })
                    .child(scope),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("migration-settings")
                                    .small()
                                    .label(l.text("Settings", "Innstillinger"))
                                    .selected(!self.checking)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.checking = false;
                                        this.scroll = ScrollHandle::new();
                                        if this.report.is_none() {
                                            this.cancel.store(true, Ordering::Relaxed);
                                            this.cancel = Arc::new(AtomicBool::new(false));
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("migration-check")
                                    .small()
                                    .label(l.text("Check compatibility", "Sjekk kompatibilitet"))
                                    .selected(self.checking)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.report.is_some() {
                                            this.checking = true;
                                            this.scroll = ScrollHandle::new();
                                            cx.notify();
                                        } else if !this.checking {
                                            this.start(cx)
                                        }
                                    })),
                            ),
                    )
                    .when(self.checking && !busy, |el| {
                        el.child(
                            Button::new("repeat-scan")
                                .small()
                                .ghost()
                                .label(l.text("Check again", "Sjekk på nytt"))
                                .on_click(cx.listener(|this, _, _, cx| this.check_again(cx))),
                        )
                    }),
            )
            .child(
                div()
                    .id("vault-settings-import-preview")
                    .h(height)
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .pr_3()
                    .child(content)
                    .vertical_scrollbar(&self.scroll),
            )
            .child(
                h_flex()
                    .w_full()
                    .pt_2()
                    .gap_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .justify_end()
                    .child(
                        Button::new("cancel")
                            .label(l.text("Cancel", "Avbryt"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                window.close_dialog(cx);
                                this.dismiss(window, cx);
                            })),
                    )
                    .when(self.checking, |el| {
                        el.child(
                            Button::new("review-settings")
                                .primary()
                                .label(l.text("Review settings", "Se innstillinger"))
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.checking = false;
                                    this.scroll = ScrollHandle::new();
                                    cx.notify();
                                })),
                        )
                    })
                    .when(!self.checking, |el| {
                        el.child(
                            Button::new("import")
                                .primary()
                                .label(format!("{} ({selected})", l.text("Import", "Importer")))
                                .disabled(selected == 0)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if !this.selected.contains(&true) {
                                        return;
                                    }
                                    let plan = this.plan.selected(&this.selected);
                                    let workspace = this.workspace.clone();
                                    window.close_dialog(cx);
                                    window.defer(cx, move |window, cx| {
                                        let _ = workspace.update(cx, |ws, cx| {
                                            ws.apply_vault_import_plan(
                                                &plan, &plan.root, window, cx,
                                            )
                                        });
                                    });
                                })),
                        )
                    }),
            )
    }
}

#[derive(PartialEq, Eq, Copy, Clone)]
enum Level {
    Supported,
    Partial,
    Unsupported,
}

fn info(kind: Kind, l: Language) -> (Level, &'static str, &'static str) {
    use Kind::*;
    use Level::*;
    match kind {
        Links => (
            Supported,
            l.text("Local links and embeds", "Lokale lenker og innbygginger"),
            "",
        ),
        Template => (Supported, l.text("Template variables", "Malvariabler"), ""),
        Canvas => (Supported, "Canvas", ""),
        Base => (Supported, l.text("Base views", "Base-visninger"), ""),
        Query => (Supported, l.text("Queries", "Spørringer"), ""),
        Missing => (
            Partial,
            l.text("Missing targets", "Manglende mål"),
            l.text(
                "Check the path or restore the file.",
                "Sjekk banen eller gjenopprett filen.",
            ),
        ),
        Ambiguous => (
            Partial,
            l.text("Ambiguous names", "Tvetydige navn"),
            l.text("Use the full vault path.", "Bruk hele banen i hvelvet."),
        ),
        Classes => (
            Partial,
            l.text("Note classes", "Notatklasser"),
            l.text(
                "Match class names to Rísta style snippets.",
                "Knytt klassene til stilutdrag i Rísta.",
            ),
        ),
        Snippet => (
            Unsupported,
            l.text("CSS snippets", "CSS-utdrag"),
            l.text(
                "Recreate styles with local JSON snippets.",
                "Gjenskap stiler med lokale JSON-utdrag.",
            ),
        ),
        PartialCanvas => (
            Partial,
            l.text("Canvas features", "Canvas-funksjoner"),
            l.text(
                "Check card types and geometry in the original.",
                "Sjekk korttyper og plassering i originalen.",
            ),
        ),
        BaseIssue => (
            Partial,
            l.text("Base views and expressions", "Base-visninger og uttrykk"),
            l.text(
                "Review the view type, formulas and filters.",
                "Sjekk visningstype, formler og filtre.",
            ),
        ),
        Skipped => (
            Partial,
            l.text("Files skipped", "Utelatte filer"),
            l.text(
                "Check access, symbolic links, UTF-8 and the 4 MiB limit.",
                "Sjekk tilgang, symbolske lenker, UTF-8 og grensen på 4 MiB.",
            ),
        ),
        Script => (
            Unsupported,
            l.text(
                "Scripts or unknown template syntax",
                "Skript eller ukjent malsyntaks",
            ),
            l.text(
                "Use declarative templates. Scripts never run.",
                "Bruk deklarative maler. Skript kjøres aldri.",
            ),
        ),
        Plugin => (
            Unsupported,
            l.text("Plugin markup in notes", "Tilleggsformat i notater"),
            l.text(
                "Use native tasks or a Base view.",
                "Bruk innebygde oppgaver eller en Base-visning.",
            ),
        ),
        QueryIssue => (
            Unsupported,
            l.text("Unsupported queries", "Ustøttede spørringer"),
            l.text(
                "Use a query block or a Base view.",
                "Bruk en spørringsblokk eller en Base-visning.",
            ),
        ),
    }
}
