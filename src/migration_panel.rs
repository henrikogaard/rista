//! The Compatibility part of Maintenance: a read-only check of the vault, and
//! an explicit, vault-scoped import of the settings it brought along.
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
    report: Option<Report>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Migration {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Workspace {
    /// The Compatibility part of Maintenance. It checks the vault as it is made.
    pub(super) fn new_migration(
        &self,
        plan: ImportPlan,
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
                report: None,
                cancel: Arc::new(AtomicBool::new(false)),
            };
            view.start(cx);
            view
        })
    }
}

/// Which rows of a new plan are ticked: a row the reader already saw keeps
/// its answer, and a new one starts ticked.
fn carried_choices<T: PartialEq>(old: &[T], chosen: &[bool], new: &[T]) -> Vec<bool> {
    new.iter()
        .map(|row| {
            old.iter()
                .position(|seen| seen == row)
                .and_then(|at| chosen.get(at).copied())
                .unwrap_or(true)
        })
        .collect()
}

impl Migration {
    pub(super) fn set_language(&mut self, language: Language) {
        self.language = language;
    }

    /// The settings may have changed since the page was made. Show what an
    /// import would change now.
    pub(super) fn set_plan(&mut self, plan: ImportPlan, cx: &mut Context<Self>) {
        self.selected = carried_choices(&self.plan.preview, &self.selected, &plan.preview);
        self.plan = plan;
        cx.notify();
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
        self.report = None;
        let root = self.plan.root.clone();
        let enabled = self.plan.unsupported_plugins.clone();
        // A check still running answers to the token it was started with.
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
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

    /// Bring the ticked settings in, then show what is left to import.
    fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.contains(&true) {
            return;
        }
        let plan = self.plan.selected(&self.selected);
        let workspace = self.workspace.clone();
        let panel = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            let fresh = workspace
                .update(cx, |ws, cx| {
                    ws.apply_vault_import_plan(&plan, &plan.root, window, cx);
                    // The window takes the saved settings in when this update
                    // ends, so plan from where the import left them.
                    let saved = cx
                        .global::<crate::windows::WindowManager>()
                        .settings
                        .clone()
                        .for_vault(Some(plan.root.as_path()));
                    crate::vault_settings_import::plan_import(&plan.root, &saved)
                        .ok()
                        .map(|mut fresh| {
                            fresh.hotkey_baseline = crate::hotkeys::imported_bindings_snapshot(
                                cx,
                                &fresh.root,
                                &fresh.hotkeys,
                            );
                            fresh
                        })
                })
                .ok()
                .flatten();
            if let Some(fresh) = fresh {
                let _ = panel.update(cx, |panel, cx| panel.set_plan(fresh, cx));
            }
        });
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
                    hotkeys::parse_keystroke(s)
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

    /// One tick per setting, then what the vault has that cannot come along.
    fn choices(&self, cx: &Context<Self>) -> Div {
        let l = self.language;
        let mut list = v_flex().w_full().gap_2();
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
                        .when(!self.plan.preview.is_empty(), |heading| heading.mt_2())
                        .font_medium()
                        .child(l.text("Left out of the import", "Utelatt fra importen")),
                )
                .children(details.into_iter().map(|s| {
                    div()
                        .flex_none()
                        .text_color(cx.theme().muted_foreground)
                        .child(s)
                }));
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

    /// What the vault's own settings would change here, chosen row by row.
    fn import_section(&self, cx: &Context<Self>) -> Div {
        let l = self.language;
        let ui = Metrics::get(cx);
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let chosen = self.selected.iter().filter(|&&v| v).count();
        let title = l.text(
            "Settings from this vault",
            "Innstillinger fra dette hvelvet",
        );
        let nothing = self.plan.preview.is_empty();
        let scope = if nothing {
            l.text(
                "No settings to bring in from this vault.",
                "Ingen innstillinger å hente fra dette hvelvet.",
            )
        } else if self.plan.bookmarks.is_empty() {
            l.text(
                "Only this vault’s preferences and shortcuts change. Your files and app defaults stay untouched.",
                "Kun innstillinger og snarveier i dette hvelvet endres. Filer og appens standardvalg beholdes.",
            )
        } else {
            l.text(
                "Preferences and shortcuts affect only this vault. Selected bookmarks join the shared app list.",
                "Innstillinger og snarveier gjelder kun dette hvelvet. Valgte bokmerker legges til i appens felles liste.",
            )
        };
        let choices = self.choices(cx);
        let listed = !nothing
            || !self.plan.warnings.is_empty()
            || self.plan.bookmarks_skipped > 0
            || !self.plan.unsupported_plugins.is_empty();
        v_flex()
            .w_full()
            .gap_2()
            .p_3()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .text_label()
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap(ui.gap)
                    .items_center()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(240.))
                            .gap_0p5()
                            .child(
                                div()
                                    .id("import-heading")
                                    .role(Role::Heading)
                                    .aria_label(title)
                                    .font_medium()
                                    .child(title),
                            )
                            .child(div().text_color(muted).child(scope)),
                    )
                    .when(!nothing, |row| {
                        row.child(
                            Button::new("import")
                                .small()
                                .primary()
                                .min_h(ui.target)
                                .label(format!("{} ({chosen})", l.text("Import", "Importer")))
                                .disabled(chosen == 0)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.import(window, cx)),
                                ),
                        )
                    }),
            )
            .when(listed, |section| section.child(choices))
    }
}

impl Render for Migration {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.language;
        let ui = Metrics::get(cx);
        let busy = self.report.is_none();
        // Settings to bring in are what the reader came for when the vault
        // offered them, so they stand above the findings. With none, the
        // line that says so goes last.
        let offered = !self.plan.preview.is_empty();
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
                    ),
            )
            .when(offered, |page| page.child(self.import_section(cx)))
            .child(self.summary(cx))
            .when(!offered, |page| page.child(self.import_section(cx)))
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

#[cfg(test)]
mod tests {
    use super::carried_choices;

    #[test]
    fn a_new_plan_keeps_the_answers_already_given() {
        let old = ["daily folder", "daily format", "templates"];
        let chosen = [false, true, false];
        // A row seen before keeps its answer wherever it now sits, and a row
        // never seen starts ticked.
        assert_eq!(
            carried_choices(&old, &chosen, &["templates", "links", "daily folder"]),
            [false, true, false]
        );
        assert_eq!(carried_choices(&old, &chosen, &old), chosen);
        assert_eq!(carried_choices(&[], &[], &old), [true, true, true]);
        assert!(carried_choices(&old, &chosen, &[]).is_empty());
    }
}
