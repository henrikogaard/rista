use super::{
    current, entries, files, hotkeys, missing_asset, review, selection, style_snippets, theme,
    Bindings, Language, Receipt, Row, Settings, Status, Value,
};
use crate::accessibility::KeyboardStopExt as _;
use crate::app::Workspace;
use crate::style_snippets::StyleSnippetCatalog;
use crate::windows::{self, WindowManager};
use crate::workspace_design::TypeScale as _;
use gpui_kit::base::StyledExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Sizable};
use gpui_kit::prelude::FluentBuilder;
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
    /// Export and import sit on a page of the settings window.
    pub(crate) fn transfer_page(&mut self, cx: &mut Context<Self>) -> AnyView {
        let l = self.settings.language;
        let root = self.vault.read(cx).root.clone();
        let owner = cx.weak_entity();
        cx.new(|cx| {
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
                owner,
                root,
                l,
                local,
                rows,
                export: true,
                undo: None,
                message: None,
                conflict: None,
                _settings: cx.observe_global::<WindowManager>(Panel::follow),
            }
        })
        .into()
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
    /// What the last action did, or why it did nothing.
    message: Option<std::result::Result<String, String>>,
    conflict: Option<String>,
    _settings: Subscription,
}

impl Panel {
    /// The workspace is in use beside this page. An export keeps up with what
    /// is chosen there. A file under review stays, and `apply` checks it again.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let language = cx.global::<WindowManager>().settings.language;
        if !self.export || (self.l == language && self.local == snapshot(self.root.as_deref(), cx))
        {
            return;
        }
        self.l = language;
        let chosen = std::mem::take(&mut self.rows);
        self.preview(None, None, cx);
        for old in chosen.iter().filter(|row| row.selected) {
            let same = |row: &&mut Row| row.group == old.group && row.name == old.name;
            if let Some(row) = self.rows.iter_mut().find(same) {
                row.selected = row.enabled();
            }
        }
    }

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
            let Some(paths) = crate::file_dialog::chosen(receiver, cx).await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = smol::unblock(move || files::import(&path)).await;
            let _ =
                view.update(cx, |this, cx| match result {
                    Ok(profile) => this.preview(Some(profile), None, cx),
                    Err(_) => {
                        this.preview(None, None, cx);
                        this.message = Some(Err(this.l.text(
                        "Choose a valid Rísta v1 profile up to 2 MiB and 512 items.",
                        "Velg en gyldig Rísta-profil i versjon 1 med inntil 2 MiB og 512 valg.",
                    ).into()));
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
            let Some(path) = crate::file_dialog::chosen(receiver, cx).await else {
                return;
            };
            let result = smol::unblock(move || files::export(&path, &profile)).await;
            let _ = view.update(cx, |this, cx| {
                let l = this.l;
                this.message = Some(match result {
                    Ok(_) => Ok(l
                        .text("Preferences exported.", "Innstillingene er eksportert.")
                        .into()),
                    Err(_) => Err(l
                        .text(
                            "Use a new file and select up to 2 MiB of preferences.",
                            "Bruk en ny fil og velg inntil 2 MiB med innstillinger.",
                        )
                        .into()),
                });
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
            self.message = Some(Err(l
                .text(
                    "Preferences or vault changed. Review the file again.",
                    "Innstillingene eller hvelvet er endret. Se gjennom filen på nytt.",
                )
                .into()));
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
            self.message = Some(result.map(|()| {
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
            }));
        }
        cx.notify();
    }

    /// The heading a row sits under.
    fn group(&self, row: &Row) -> &'static str {
        let l = self.l;
        match row.group.as_str() {
            "app" => l.text("App", "App"),
            "vault" => l.text("This vault", "Dette hvelvet"),
            "themes" => l.text("Palettes", "Paletter"),
            "snippets" => l.text("Style snippets", "Stilutdrag"),
            "shortcuts" => l.text("App shortcuts", "Appsnarveier"),
            "vault_shortcuts" => l.text("Vault shortcuts", "Hvelvsnarveier"),
            _ => l.text("Other", "Annet"),
        }
    }

    /// A row's name, then what will happen to its value.
    fn describe(&self, row: &Row) -> (String, String) {
        let l = self.l;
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
        .unwrap_or(key)
        .chars()
        .take(128)
        .collect::<String>();
        let mut detail = Vec::new();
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
            let value = display(row, before.unwrap_or(Some(&row.value)), l);
            detail.push(
                if matches!(row.status, Status::Conflict | Status::Add) || before.is_some() {
                    format!("{} → {value}", display(row, old, l))
                } else {
                    value
                },
            );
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
                detail.push(status.to_owned());
            }
        }
        if !row.note.is_empty() {
            detail.push(row.note.clone());
        }
        (name, detail.join(" · "))
    }
}

/// A value in words, or the keys of a shortcut as they are shown.
fn display(row: &Row, value: Option<&Value>, l: Language) -> String {
    match value {
        None => l.text("Inherit", "Arv").into(),
        Some(value) if matches!(row.group.as_str(), "app" | "vault") => {
            crate::scoped_preferences::preference_label(&row.name, value, l)
        }
        Some(value) => match value.as_str() {
            Some(keys) => crate::settings_panel::key_label(keys),
            None => l.text("Unset", "Ikke angitt").into(),
        },
    }
    .chars()
    .take(220)
    .collect()
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.l;
        let ui = crate::workspace_design::Metrics::get(cx);
        let muted = cx.theme().muted_foreground;
        let undo = self.undo.is_some();
        let selected = self.rows.iter().filter(|r| r.selected).count();
        let total = self.rows.len();
        // What the list shows: this computer's choices, a file, or the last import.
        let mode = if undo { 2 } else { usize::from(!self.export) };
        let controls = h_flex()
            .flex_wrap()
            .gap_1()
            .child(
                ui.choice(
                    Button::new("profile-export")
                        .small()
                        .ghost()
                        .label(l.text("Export", "Eksporter")),
                    mode == 0,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.preview(None, None, cx))),
            )
            .child(
                ui.choice(
                    Button::new("profile-import")
                        .small()
                        .ghost()
                        .label(l.text("Import file…", "Importer fil…")),
                    mode == 1,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.choose(cx))),
            )
            .child(
                ui.choice(
                    Button::new("profile-undo")
                        .small()
                        .ghost()
                        .label(l.text("Restore last import…", "Gjenopprett siste import…")),
                    mode == 2,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    match files::restore(&crate::settings::config_dir()) {
                        Ok(receipt) => this.preview(None, Some(receipt), cx),
                        Err(_) => {
                            this.preview(None, None, cx);
                            this.message = Some(Err(l
                                .text("No import to restore.", "Ingen import å gjenopprette.")
                                .into()));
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
            l.text("Check a conflict to replace the local choice. App choices affect all inheriting vaults.","Merk en konflikt for å erstatte lokalt valg. Appvalg gjelder alle hvelv som arver dem.")
        };
        let mut list = v_flex().w_full();
        let mut previous = None;
        for (i, row) in self.rows.iter().enumerate() {
            let group = self.group(row);
            if previous != Some(group) {
                list = list.child(
                    ui.section(group, cx)
                        .id(("profile-group", i))
                        .role(Role::Heading)
                        .aria_label(group)
                        .when(previous.is_some(), |heading| heading.mt_3())
                        .pb_1()
                        .font_semibold()
                        .text_color(cx.theme().foreground),
                );
                previous = Some(group);
            }
            let (name, detail) = self.describe(row);
            let label = if detail.is_empty() {
                format!("{group} · {name}")
            } else {
                format!("{group} · {name} · {detail}")
            };
            list = list.child(
                h_flex()
                    .debug_selector(|| label.clone())
                    .w_full()
                    .min_h(px(24.))
                    .gap_3()
                    .items_center()
                    .child(
                        div().flex_none().max_w(px(300.)).child(
                            Checkbox::new(("profile-row", i))
                                .label(name)
                                .accessibility_label(label)
                                .checked(row.selected || undo)
                                .disabled(!row.enabled() || undo)
                                .on_click(cx.listener(move |this, on: &bool, _, cx| {
                                    this.rows[i].selected = *on;
                                    this.changed(cx);
                                })),
                        ),
                    )
                    .child(
                        div()
                            .debug_selector(|| format!("value:{detail}"))
                            .flex_1()
                            .min_w_0()
                            .text_right()
                            .text_caption()
                            .text_color(muted)
                            .child(detail),
                    )
                    .keyboard_stop(),
            );
        }
        let run = if undo {
            l.text("Restore", "Gjenopprett")
        } else if self.export {
            l.text("Save as…", "Lagre som…")
        } else {
            l.text("Apply", "Bruk")
        };
        let mut actions = h_flex().w_full().flex_wrap().gap_2().items_center();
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
        actions = actions.child(div().flex_1()).child(
            Button::new("profile-run")
                .small()
                .primary()
                .disabled(self.conflict.is_some() || if undo { total == 0 } else { selected == 0 })
                .label(format!("{run} ({})", if undo { total } else { selected }))
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.export {
                        this.save_as(cx)
                    } else {
                        this.apply(cx)
                    }
                })),
        );
        let mut panel = v_flex()
            .w_full()
            .gap_3()
            .text_label()
            .child(controls.keyboard_stop())
            .child(div().text_color(muted).child(hint));
        if let Some(path) = &self.root {
            panel = panel.child(
                crate::accessibility::folder_label(l.text("Vault", "Hvelv"), path, false, cx)
                    .flex_none()
                    .text_caption()
                    .h(rems(1.35))
                    .line_height(rems(1.35)),
            );
        }
        panel = panel.child(actions.keyboard_stop());
        let conflict = self.conflict.clone().map(Err);
        if let Some(message) = self.message.clone().or(conflict) {
            let problem = message.is_err();
            let text = message.unwrap_or_else(|text| text);
            let status = LiveRegion::new("profile-status", text).text_color(cx.theme().foreground);
            panel = panel.child(if problem { status.assertive() } else { status });
        }
        panel.child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{display, selection, Language, Panel, Row, Status};
    use crate::headless::{open_note, open_settings, start};
    use crate::settings::Settings;
    use crate::windows::{save_preferences, WindowManager};
    use gpui_kit::{AppContext, TestAppContext};
    use serde_json::{json, Value};

    #[gpui_kit::test]
    fn an_export_follows_choices_made_beside_it(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::write(root.join("Note.md"), "One line.\n").unwrap();
        start(&Settings::default(), cx);
        let record = open_note(&root, "Note.md", cx);
        let settings = open_settings(record.id, cx);
        let ws = record.workspace.upgrade().unwrap();
        let page = cx
            .update_window(settings, |_, _, cx| {
                ws.update(cx, |ws, cx| ws.transfer_page(cx))
            })
            .unwrap()
            .downcast::<Panel>()
            .unwrap();
        page.update(cx, |page, _| {
            let mut rows = page.rows.iter_mut();
            let row = rows.find(|row| row.name == "ui_font_size").unwrap();
            row.selected = true;
        });
        cx.update(|cx| {
            let mut chosen = cx.global::<WindowManager>().settings.clone();
            chosen.ui_font_size = 15.;
            chosen.tab_size = 8;
            chosen.language = Language::Norwegian;
            save_preferences(chosen, cx)
        })
        .unwrap();
        cx.run_until_parked();
        page.update(cx, |page, _| {
            let export = selection(&page.rows);
            assert_eq!(export["app"]["ui_font_size"], 15.);
            assert!(export["app"].get("tab_size").is_none(), "not chosen");
            assert_eq!(page.l, Language::Norwegian);
        });
    }

    fn shown(group: &str, name: &str, value: Option<Value>, l: Language) -> String {
        let row = Row {
            group: group.into(),
            name: name.into(),
            value: Value::Null,
            status: Status::Same,
            note: String::new(),
            selected: false,
        };
        display(&row, value.as_ref(), l)
    }

    #[test]
    fn values_read_as_words_never_as_raw_json() {
        let app = |name, value| shown("app", name, Some(value), Language::English);
        let snippets = "enabled_style_snippets";
        assert_eq!(app(snippets, json!([])), "None");
        assert_eq!(app(snippets, json!(["a.css", "b.css"])), "a.css, b.css");
        assert_eq!(app("appearance", json!("dark")), "Dark");
        assert_eq!(app("language", json!("norwegian")), "Norwegian");
        assert_eq!(app("soft_wrap", json!(false)), "Off");
        assert_eq!(app("ui_font_size", json!(15.0)), "15");
        assert_eq!(app("column_width", Value::Null), "Automatic");
        let mut typography = crate::style_snippets::Typography::default();
        assert_eq!(app("typography", json!(typography)), "Automatic");
        typography.ui_size = Some(15.);
        typography.align_left = Some(true);
        assert_eq!(
            app("typography", json!(typography)),
            "Interface size 15, Left aligned On"
        );
        let nb = Language::Norwegian;
        assert_eq!(shown("vault", snippets, Some(json!([])), nb), "Ingen");
        assert_eq!(shown("vault", "appearance", None, nb), "Arv");
        assert_eq!(
            shown("vault", "density", Some(json!("comfortable")), nb),
            "Behagelig"
        );
    }

    #[test]
    fn what_the_graph_shows_is_said_as_on_the_workspace_page() {
        let shown = |value, l| shown("app", "graph_hidden", Some(value), l);
        let (en, nb) = (Language::English, Language::Norwegian);
        let all = json!({"orphans": false, "unresolved": false, "attachments": false});
        assert_eq!(shown(all.clone(), en), "Everything");
        assert_eq!(shown(all, nb), "Alt");
        let some = json!({"orphans": true, "unresolved": false, "attachments": true});
        assert_eq!(
            shown(some.clone(), en),
            "Everything except notes without links, images"
        );
        assert_eq!(shown(some, nb), "Alt unntatt notater uten lenker, bilder");
        // A vault keeps only the switches it has chosen.
        let on = json!({"unresolved": false});
        assert_eq!(shown(on.clone(), en), "Notes not written yet On");
        assert_eq!(shown(on, nb), "Notater som ikke er skrevet På");
    }

    #[test]
    fn a_shortcut_is_shown_with_the_keys_of_this_computer() {
        let l = Language::English;
        let keys = crate::settings_panel::key_label("secondary-n");
        assert!(!keys.contains("secondary"));
        let row = |value| shown("shortcuts", "new_file", Some(value), l);
        assert_eq!(row(json!("secondary-n")), keys);
        assert_eq!(row(Value::Null), "Unset");
    }

    /// Every value of a full export, in both languages.
    #[test]
    fn no_exported_preference_shows_a_stored_key() {
        let mut settings = Settings::default();
        settings.graph_hidden.orphans = true;
        let typography = &mut settings.typography;
        typography.body_font = Some("Georgia".into());
        typography.heading_sizes = Some(vec![None, Some(24.)]);
        typography.align_left = Some(true);
        let values = super::super::app_values(&settings);
        for l in [Language::English, Language::Norwegian] {
            for (name, value) in values.as_object().unwrap() {
                let text = shown("app", name, Some(value.clone()), l);
                assert!(!text.contains(['_', '{', '[', '"']), "{name}: {text}");
            }
        }
    }
}
