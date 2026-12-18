use super::{
    current, entries, files, hotkeys, missing_asset, review, selection, style_snippets, theme,
    Bindings, Language, Receipt, Row, Settings, Status, Value,
};
use crate::app::Workspace;
use crate::dialogs::{DialogExt, DialogSize};
use crate::style_snippets::StyleSnippetCatalog;
use crate::windows::{self, WindowManager};
use crate::workspace_design::TypeScale as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Sizable, WindowExt};
use gpui_kit::*;
use std::path::{Path, PathBuf};

fn snapshot(root: Option<&Path>, cx: &App) -> Value {
    current(
        &cx.global::<WindowManager>().settings,
        root,
        hotkeys::app_bindings(cx),
        &cx.global::<theme::ThemeCatalog>().sources,
        &cx.global::<StyleSnippetCatalog>().snapshot,
    )
}

impl Workspace {
    pub(in crate::app) fn transfer_preferences(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let l = self.settings.language;
        let root = self.vault.read(cx).root.clone();
        let owner = cx.weak_entity();
        let panel = cx.new(|cx| {
            let local = snapshot(root.as_deref(), cx);
            let rows = review(
                &local,
                &local,
                root.is_some(),
                &cx.text_system().all_font_names(),
                l,
                true,
            );
            Panel {
                owner: owner.clone(),
                root,
                l,
                local,
                rows,
                export: true,
                undo: None,
                message: None,
                conflict: None,
                page: 0,
            }
        });
        window.open_dialog(cx, move |dialog, _, cx| {
            let owner = owner.clone();
            dialog
                .named_dialog(
                    l.text("Transfer preferences", "Overfør innstillinger"),
                    DialogSize::Medium,
                    l,
                    cx,
                )
                // The panel is tall, so it starts near the top of a short window.
                .margin_top(px(20.))
                .child(panel.clone())
                .on_close(move |_, window, cx| {
                    let _ = owner.update(cx, |ws, cx| ws.focus_active_pane_after_mount(window, cx));
                })
        });
    }
}

struct Panel {
    owner: WeakEntity<Workspace>,
    root: Option<PathBuf>,
    l: Language,
    local: Value,
    rows: Vec<Row>,
    export: bool,
    undo: Option<Receipt>,
    message: Option<String>,
    conflict: Option<String>,
    page: usize,
}

impl Panel {
    fn preview(&mut self, input: Option<Value>, undo: Option<Receipt>, cx: &mut Context<Self>) {
        self.local = snapshot(self.root.as_deref(), cx);
        self.undo = undo;
        self.export = input.is_none() && self.undo.is_none();
        let profile = self
            .undo
            .as_ref()
            .map(|r| &r.after)
            .or(input.as_ref())
            .unwrap_or(&self.local);
        self.rows = review(
            profile,
            &self.local,
            self.root.is_some(),
            &cx.text_system().all_font_names(),
            self.l,
            self.export,
        );
        self.page = 0;
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.message = None;
        self.conflict = if self.export {
            None
        } else {
            self.prepare(cx).err()
        };
        cx.notify();
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                self.l
                    .text("Preview preferences", "Forhåndsvis innstillinger")
                    .into(),
            ),
        });
        cx.spawn(async move |view, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = smol::unblock(move || files::import(&path)).await;
            let _ = view.update(cx, |this, cx| match result {
                Ok(profile) => this.preview(Some(profile), None, cx),
                Err(_) => {
                    this.preview(None, None, cx);
                    this.message = Some(this.l.text(
                        "Choose a valid Rísta v1 profile up to 2 MiB and 512 items.",
                        "Velg en gyldig Rísta-profil i versjon 1 med inntil 2 MiB og 512 valg.",
                    ).into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn save_as(&mut self, cx: &mut Context<Self>) {
        let profile = selection(&self.rows);
        let home = directories::UserDirs::new()
            .map(|d| d.home_dir().to_owned())
            .unwrap_or_default();
        let receiver = cx.prompt_for_new_path(&home, Some("rista-preferences.json"));
        cx.spawn(async move |view, cx| {
            let Ok(Ok(Some(path))) = receiver.await else {
                return;
            };
            let result = smol::unblock(move || files::export(&path, &profile)).await;
            let _ = view.update(cx, |this, cx| {
                this.message = Some(
                    if result.is_ok() {
                        this.l
                            .text("Preferences exported.", "Innstillingene er eksportert.")
                    } else {
                        this.l.text(
                            "Use a new file and select up to 2 MiB of preferences.",
                            "Bruk en ny fil og velg inntil 2 MiB med innstillinger.",
                        )
                    }
                    .into(),
                );
                cx.notify();
            });
        })
        .detach();
    }

    fn prepare(&self, cx: &App) -> std::result::Result<(Receipt, Settings, Bindings), String> {
        let l = self.l;
        let root = self.root.as_deref();
        let receipt = if let Some(undo) = &self.undo {
            if !undo.matches(&self.local, root) {
                return Err(l
                    .text(
                        "Open the original vault. Edited choices cannot be restored.",
                        "Åpne det opprinnelige hvelvet. Endrede valg kan ikke gjenopprettes.",
                    )
                    .into());
            }
            undo.clone()
        } else {
            let selected = selection(&self.rows);
            if let Some(name) = missing_asset(&selected, &self.local) {
                return Err(format!(
                    "{} · {name}",
                    l.text(
                        "Select the matching file or keep your current setting",
                        "Velg den tilhørende filen eller behold gjeldende innstilling"
                    )
                ));
            }
            Receipt::new(&self.local, selected, root)
        };
        let mut settings = cx.global::<WindowManager>().settings.clone();
        let mut keys = hotkeys::app_bindings(cx).clone();
        receipt
            .patch(&mut settings, &mut keys, self.undo.is_some())
            .map_err(|_| l.text("Invalid selection.", "Ugyldig valg."))?;
        if entries(&receipt.after).any(|(group, _, _)| group.ends_with("shortcuts")) {
            hotkeys::validate_transfer(cx, &keys, &settings).map_err(|e| e.message(l))?;
        }
        Ok((receipt, settings, keys))
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        let l = self.l;
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let root = self.root.as_deref();
        if owner.read(cx).vault.read(cx).root.as_deref() != root || snapshot(root, cx) != self.local
        {
            self.message = Some(
                l.text(
                    "Preferences or vault changed. Review the file again.",
                    "Innstillingene eller hvelvet er endret. Se gjennom filen på nytt.",
                )
                .into(),
            );
        } else {
            let result = self.prepare(cx).and_then(|(receipt, settings, keys)| {
                files::commit(&crate::settings::config_dir(), &receipt, self.undo.is_some(), &keys,
                    || windows::save_preferences(settings, cx).map_err(Into::into))
                    .map_err(|_| l.text(
                        "Could not save. Check for changed files, name conflicts or a full snippets folder.",
                        "Kunne ikke lagre. Se etter endrede filer, navnekonflikter eller full mappe for stilutdrag.",
                    ).to_owned())?;
                if receipt.after.get("themes").is_some() { theme::install_themes(cx); }
                if receipt.after.get("snippets").is_some() {
                    let catalog = style_snippets::scan(&style_snippets::snippets_dir());
                    cx.global_mut::<StyleSnippetCatalog>().snapshot = std::sync::Arc::new(catalog);
                }
                if receipt.after.get("shortcuts").is_some() { hotkeys::reload(cx); }
                hotkeys::activate(root,cx);
                Ok(())
            });
            self.message = Some(match result {
                Err(e) => e,
                Ok(()) => {
                    let undo = self.undo.is_some();
                    self.preview(None, None, cx);
                    if undo {
                        l.text(
                            "Previous choices restored.",
                            "Tidligere valg er gjenopprettet.",
                        )
                    } else {
                        l.text(
                            "Applied. Restore is available until the next import.",
                            "Brukt. Du kan gjenopprette frem til neste import.",
                        )
                    }
                    .into()
                }
            });
        }
        cx.notify();
    }

    fn label(&self, row: &Row) -> String {
        let l = self.l;
        let group = match row.group.as_str() {
            "app" => "App",
            "vault" => l.text("Vault", "Hvelv"),
            "themes" => l.text("Palette", "Palett"),
            "snippets" => l.text("Style snippet", "Stilutdrag"),
            "shortcuts" => l.text("App shortcut", "Appsnarvei"),
            "vault_shortcuts" => l.text("Vault shortcut", "Hvelvsnarvei"),
            _ => l.text("Other", "Annet"),
        };
        let key = &row.name;
        let name = match row.group.as_str() {
            "shortcuts" | "vault_shortcuts" => hotkeys::command(key).map(|c| c.label(l)),
            "app" | "vault" if key == "language" => Some(l.text("Language", "Språk")),
            "app" | "vault" => crate::scoped_preferences::FIELDS
                .iter()
                .find(|(k, _, _)| *k == key.as_str())
                .map(|&(_, en, no)| l.text(en, no)),
            _ => None,
        }
        .unwrap_or(key);
        let mut label = format!("{group} · {}", name.chars().take(128).collect::<String>());
        if row.status != Status::Skip && !matches!(row.group.as_str(), "themes" | "snippets") {
            let default = hotkeys::command(key)
                .and_then(|c| c.default)
                .map(Value::from);
            let old = self.local[&row.group]
                .get(key)
                .or_else(|| match row.group.as_str() {
                    "vault" => self.local["app"].get(key),
                    "vault_shortcuts" => self.local["shortcuts"].get(key).or(default.as_ref()),
                    "shortcuts" => default.as_ref(),
                    _ => None,
                });
            let before = self.undo.as_ref().map(|r| r.before[&row.group].get(key));
            if matches!(row.status, Status::Conflict | Status::Add) || before.is_some() {
                label.push_str(&format!(" · {} → ", display(old, l)));
            } else {
                label.push_str(" · ");
            }
            label.push_str(&display(before.unwrap_or(Some(&row.value)), l));
        }
        if self.undo.is_none() {
            let status = match row.status {
                Status::Export => "",
                Status::Add => l.text("Add", "Legg til"),
                Status::Conflict => l.text("Conflict", "Konflikt"),
                Status::Same => l.text("Unchanged", "Uendret"),
                Status::Skip => l.text("Skipped", "Hoppes over"),
            };
            if !status.is_empty() {
                label.push_str(&format!(" · {status}"));
            }
        }
        if !row.note.is_empty() {
            label.push_str(&format!(" · {}", row.note));
        }
        label
    }
}

fn display(value: Option<&Value>, l: Language) -> String {
    match value {
        None => l.text("Inherit", "Arv").into(),
        Some(Value::Bool(true)) => l.text("On", "På").into(),
        Some(Value::Bool(false)) => l.text("Off", "Av").into(),
        Some(Value::String(name)) => match name.as_str() {
            "dark" => l.text("Dark", "Mørk"),
            "light" => l.text("Light", "Lys"),
            "system" => l.text("System", "System"),
            "norwegian" => l.text("Norwegian", "Norsk"),
            "english" => l.text("English", "Engelsk"),
            "compact" => l.text("Compact", "Kompakt"),
            "comfortable" => l.text("Comfortable", "Behagelig"),
            "spacious" => l.text("Spacious", "Romslig"),
            "gentle" => l.text("Gentle", "Svak"),
            "balanced" => l.text("Balanced", "Balansert"),
            "strong" => l.text("Strong", "Sterk"),
            "folder" => l.text("Folder", "Mappe"),
            "tag" => l.text("Tag", "Emneknagg"),
            "off" => l.text("Off", "Av"),
            "name" => l.text("Name", "Navn"),
            "modified" => l.text("Modified", "Endret"),
            "size" => l.text("Size", "Størrelse"),
            "shortest" => l.text("Shortest", "Korteste"),
            "relative" => l.text("Relative", "Relativ"),
            "absolute" => l.text("Absolute", "Absolutt"),
            _ => name,
        }
        .to_owned(),
        Some(Value::Object(obj)) => {
            let parts = obj
                .iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| format!("{k} {}", display(Some(v), l)))
                .collect::<Vec<_>>();
            if parts.is_empty() {
                l.text("Default", "Standard").into()
            } else {
                parts.join(", ")
            }
        }
        Some(Value::Null) => l.text("Unset", "Ikke angitt").into(),
        Some(v) => v.to_string(),
    }
    .chars()
    .take(220)
    .collect()
}

const PAGE: usize = 8;
impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.l;
        let undo = self.undo.is_some();
        let selected = self.rows.iter().filter(|r| r.selected).count();
        let total = self.rows.len();
        let controls = h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                Button::new("profile-export")
                    .small()
                    .label(l.text("Export choices", "Eksportvalg"))
                    .on_click(cx.listener(|this, _, _, cx| this.preview(None, None, cx))),
            )
            .child(
                Button::new("profile-import")
                    .small()
                    .label(l.text("Import file…", "Importer fil…"))
                    .on_click(cx.listener(|this, _, _, cx| this.choose(cx))),
            )
            .child(
                Button::new("profile-undo")
                    .small()
                    .label(l.text("Restore last import…", "Gjenopprett siste import…"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        match files::restore(&crate::settings::config_dir()) {
                            Ok(receipt) => this.preview(None, Some(receipt), cx),
                            Err(_) => {
                                this.preview(None, None, cx);
                                this.message = Some(
                                    l.text("No import to restore.", "Ingen import å gjenopprette.")
                                        .into(),
                                );
                                cx.notify();
                            }
                        }
                    })),
            );
        let hint = if undo {
            l.text(
                "Restore these choices and remove files added by this import.",
                "Gjenopprett disse valgene og fjern filene som importen la til.",
            )
        } else if self.export {
            l.text(
                "Choose what travels. Names are visible in the JSON file.",
                "Velg hva du vil ta med. Navn er synlige i JSON-filen.",
            )
        } else {
            l.text("Preview · Check a conflict to replace the local choice. App choices affect all inheriting vaults.","Forhåndsvisning · Merk en konflikt for å erstatte lokalt valg. Appvalg gjelder alle hvelv som arver dem.")
        };
        let mut list = v_flex().gap_2().w_full();
        let start = self.page * PAGE;
        for (i, row) in self.rows.iter().enumerate().skip(start).take(PAGE) {
            let label = self.label(row);
            list = list.child(
                div().flex_none().child(
                    Checkbox::new(("profile-row", i))
                        .label(label.clone())
                        .accessibility_label(label)
                        .checked(row.selected || undo)
                        .disabled(!row.enabled() || undo)
                        .on_click(cx.listener(move |this, on: &bool, _, cx| {
                            this.rows[i].selected = *on;
                            this.changed(cx);
                        })),
                ),
            );
        }
        let mut actions = h_flex().flex_wrap().gap_2();
        if !undo {
            for (on, title) in [
                (true, l.text("All", "Alle")),
                (false, l.text("None", "Ingen")),
            ] {
                actions = actions.child(Button::new(title).small().ghost().label(title).on_click(
                    cx.listener(move |this, _, _, cx| {
                        for row in &mut this.rows {
                            row.selected = on && row.enabled();
                        }
                        this.changed(cx);
                    }),
                ));
            }
        }
        let run = if undo {
            l.text("Restore", "Gjenopprett")
        } else if self.export {
            l.text("Save as…", "Lagre som…")
        } else {
            l.text("Apply", "Bruk")
        };
        let mut panel = v_flex().gap_2().text_label().child(controls).child(hint);
        if let Some(path) = &self.root {
            panel = panel.child(
                crate::accessibility::folder_label(l.text("Vault", "Hvelv"), path, false, cx)
                    .flex_none()
                    .text_caption()
                    .h(rems(1.35))
                    .line_height(rems(1.35)),
            );
        }
        if total > PAGE {
            actions = actions
                .child(
                    Button::new("profile-prev")
                        .small()
                        .label(l.text("Previous", "Forrige"))
                        .disabled(start == 0)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.page = this.page.saturating_sub(1);
                            cx.notify();
                        })),
                )
                .child(format!(
                    "{}–{} / {total}",
                    start + 1,
                    (start + PAGE).min(total)
                ))
                .child(
                    Button::new("profile-next")
                        .small()
                        .label(l.text("Next", "Neste"))
                        .disabled(start + PAGE >= total)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.page += 1;
                            cx.notify();
                        })),
                );
        }
        panel = panel.child(actions).child(
            list.max_h((window.viewport_size().height - px(330.)).clamp(px(90.), px(340.)))
                .overflow_y_scrollbar(),
        );
        if let Some(message) = self.message.as_ref().or(self.conflict.as_ref()) {
            panel = panel.child(
                div()
                    .id("profile-status")
                    .role(Role::Status)
                    .aria_label(message.clone())
                    .text_color(cx.theme().foreground)
                    .child(message.clone()),
            );
        }
        panel.child(
            h_flex()
                .gap_2()
                .justify_end()
                .child(
                    Button::new("profile-cancel")
                        .small()
                        .ghost()
                        .label(l.text("Close", "Lukk"))
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("profile-run")
                        .small()
                        .primary()
                        .disabled(
                            self.conflict.is_some()
                                || if undo { total == 0 } else { selected == 0 },
                        )
                        .label(format!("{run} ({})", if undo { total } else { selected }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.export {
                                this.save_as(cx)
                            } else {
                                this.apply(cx)
                            }
                        })),
                ),
        )
    }
}
