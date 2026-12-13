use super::{classes, reset, Overrides};
use crate::app::Workspace;
use crate::document::Document;
use crate::properties::frontmatter_cssclasses;
use crate::settings::{Language, Settings};
use crate::style_snippets::StyleSnippetCatalog;
use crate::windows::{save_preferences, WindowManager};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme, Disableable, Selectable, Sizable, WindowExt,
};
use gpui_kit::*;
use std::path::PathBuf;

pub(super) struct Row {
    pub key: &'static str,
    pub label: &'static str,
    pub value: serde_json::Value,
    pub overridden: bool,
}

struct Panel {
    workspace: WeakEntity<Workspace>,
    root: Option<PathBuf>,
    document: Option<Entity<Document>>,
    original: Vec<String>,
    selected: Vec<String>,
    options: Vec<String>,
    show_app: bool,
    error: Option<&'static str>,
}

fn root(workspace: &WeakEntity<Workspace>, cx: &App) -> Option<PathBuf> {
    workspace
        .upgrade()?
        .read(cx)
        .vault_entity()
        .read(cx)
        .root
        .clone()
}

pub(crate) fn button(workspace: WeakEntity<Workspace>, language: Language, cx: &App) -> Button {
    let label = match root(&workspace, cx) {
        Some(path) => format!(
            "{} · {}",
            language.text("Vault preferences", "Hvelvinnstillinger"),
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
        ),
        None => language
            .text("App defaults and note style", "Standardvalg og notatstil")
            .to_string(),
    };
    Button::new("vault-preferences")
        .small()
        .label(label)
        .on_click(move |_, window, cx| {
            let panel = cx.new(|cx| Panel::new(workspace.clone(), cx));
            window.open_dialog(cx, move |dialog, _, _| {
                dialog
                    .title(
                        language.text("Preferences and note style", "Innstillinger og notatstil"),
                    )
                    .w(px(560.))
                    .child(panel.clone())
            });
        })
}

impl Panel {
    fn new(workspace: WeakEntity<Workspace>, cx: &mut Context<Self>) -> Self {
        let root = root(&workspace, cx);
        let document = workspace
            .upgrade()
            .and_then(|ws| ws.read(cx).active_doc().cloned())
            .filter(|doc| {
                let doc = doc.read(cx);
                matches!(
                    crate::file_preview::extension(&doc.path).as_str(),
                    "md" | "markdown"
                ) && !doc.is_read_only()
                    && !doc.conflict
            });
        let original = document
            .as_ref()
            .map(|doc| frontmatter_cssclasses(doc.read(cx).editor.read(cx).value().as_ref()))
            .unwrap_or_default();
        let mut options = vec!["wide".into(), "narrow".into(), "readable".into()];
        options.extend(
            cx.global::<StyleSnippetCatalog>()
                .snapshot
                .entries()
                .keys()
                .filter(|s| !s.contains([',', '\n']) && !s.contains(char::is_whitespace))
                .cloned(),
        );
        Self {
            workspace,
            show_app: root.is_none(),
            root,
            document,
            selected: original.clone(),
            original,
            options,
            error: None,
        }
    }

    fn save_style(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = &self.document else { return };
        let Some(ws) = self.workspace.upgrade() else {
            return;
        };
        let message = ws.read(cx).language().text(
            "Cannot safely edit this note. Check the frontmatter and reopen preferences.",
            "Kan ikke endre notatet trygt. Sjekk metadataene og åpne innstillingene på nytt.",
        );
        let editor = doc.read(cx).editor.clone();
        let text = editor.read(cx).value();
        let edit = classes::edit(&text, &self.selected).filter(|_| {
            ws.read(cx).active_doc() == Some(doc)
                && !doc.read(cx).conflict
                && !doc.read(cx).is_read_only()
                && self.original == frontmatter_cssclasses(&text)
        });
        if let Some((range, replacement)) = edit {
            editor.update(cx, |editor, cx| {
                editor.set_selected_range(range, cx);
                editor.replace(replacement, window, cx);
            });
            window.close_dialog(cx);
        } else {
            self.error = Some(message);
            cx.notify();
        }
    }

    fn style_section(&self, doc: &Document, language: Language, cx: &Context<Self>) -> Div {
        let mut choices = h_flex().gap_1().flex_wrap();
        for (index, name) in self.options.iter().enumerate() {
            let selected = self.selected.contains(name);
            let label = if selected {
                format!("✓ {name}")
            } else {
                name.clone()
            };
            choices = choices.child(
                Button::new(("note-class", index))
                    .small()
                    .label(label)
                    .selected(selected)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        classes::toggle(&mut this.selected, &this.options[index]);
                        cx.notify();
                    })),
            );
        }
        let source = if self.original.is_empty() {
            language
                .text("Inherits workspace style", "Arver arbeidsområdets stil")
                .to_string()
        } else {
            format!(
                "{} · {}",
                language.text("In note", "I notatet"),
                self.original.join(", ")
            )
        };
        v_flex()
            .gap_2()
            .flex_none()
            .child(
                div().text_sm().truncate().child(
                    doc.path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(source),
            )
            .child(choices)
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("reset-note-style")
                            .small()
                            .ghost()
                            .label(language.text("Reset note style", "Tilbakestill notatstil"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.selected.retain(|c| !this.options.contains(c));
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("save-note-style")
                            .small()
                            .primary()
                            .disabled(self.selected == self.original)
                            .label(language.text("Save classes to note", "Lagre klasser i notatet"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_style(window, cx)),
                            ),
                    ),
            )
    }
}

fn value_label(value: &serde_json::Value, language: Language) -> String {
    use serde_json::Value;
    match value {
        Value::Null => language.text("Automatic", "Automatisk").into(),
        Value::Number(n) => n
            .as_f64()
            .map(|v| v.to_string())
            .unwrap_or_else(|| n.to_string()),
        Value::Bool(true) => language.text("On", "På").into(),
        Value::Bool(false) => language.text("Off", "Av").into(),
        Value::String(s) if s.is_empty() => language.text("Vault root", "Hvelvrot").into(),
        Value::String(s) => s.to_owned(),
        Value::Array(items) if items.is_empty() => language.text("None", "Ingen").into(),
        Value::Object(map) if map.is_empty() => language.text("None", "Ingen").into(),
        Value::Array(items) => items
            .iter()
            .map(|item| value_label(item, language))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| format!("{k} → {}", value_label(v, language)))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app = &cx.global::<WindowManager>().settings;
        let language = app.language;
        let mut view = v_flex().gap_3().text_sm();
        if root(&self.workspace, cx) != self.root {
            return view.child(language.text(
                "Vault changed. Reopen preferences.",
                "Hvelvet er endret. Åpne innstillingene på nytt.",
            ));
        }
        let mut list = v_flex().gap_2().w_full();
        if let Some(path) = &self.root {
            let vault = language.text("This vault", "Dette hvelvet");
            view = view.child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("show-vault")
                            .small()
                            .label(vault)
                            .selected(!self.show_app)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_app = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("show-defaults")
                            .small()
                            .label(language.text("App defaults", "Standardvalg"))
                            .selected(self.show_app)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_app = true;
                                cx.notify();
                            })),
                    ),
            );
            if !self.show_app {
                view = view.child(div().truncate().text_xs().child(path.display().to_string()));
            }
        }
        if !self.show_app || self.root.is_none() {
            if let Some(doc) = &self.document {
                list = list.child(self.style_section(doc.read(cx), language, cx));
            }
        }
        let target = if self.show_app {
            None
        } else {
            self.root.as_deref()
        };
        let hint = if target.is_some() {
            language.text("These settings and shortcuts apply to this vault. Reset to inherit the app value.",
                "Disse innstillingene og snarveier gjelder dette hvelvet. Tilbakestill for å arve fra appen.")
        } else {
            language.text("App defaults apply wherever a vault inherits them. Edit in Settings with no vault open.",
                "Standardvalg gjelder der hvelvet arver dem. Endre i innstillingene uten åpent hvelv.")
        };
        list = list.child(
            div()
                .flex_none()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(hint),
        );
        let overrides = target
            .and_then(|p| app.vault_preferences.get(p))
            .cloned()
            .unwrap_or_default();
        let effective = app.clone().for_vault(target);
        let defaults = Overrides::default().rows(&Settings::default(), language);
        for (row, default) in overrides
            .rows(&effective, language)
            .into_iter()
            .zip(defaults)
        {
            let source = if row.overridden {
                language.text("Vault", "Hvelv")
            } else {
                "App"
            };
            let reset_label = language.text("Reset", "Tilbakestill");
            let enabled = if self.show_app {
                row.value != default.value
            } else {
                row.overridden
            };
            let value = value_label(&row.value, language);
            let key = row.key;
            let name = format!("{reset_label} {} · {source} · {value}", row.label);
            list = list.child(
                h_flex()
                    .gap_2()
                    .flex_none()
                    .w_full()
                    .items_center()
                    .child(div().w(px(130.)).child(row.label))
                    .child(div().flex_1().min_w_0().child(value))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(source),
                    )
                    .child(
                        Button::new(format!("reset-{key}"))
                            .label(reset_label)
                            .accessibility_label(name)
                            .small()
                            .ghost()
                            .disabled(!enabled)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let mut app = cx.global::<WindowManager>().settings.clone();
                                let target = if this.show_app {
                                    None
                                } else {
                                    this.root.as_deref()
                                };
                                reset(&mut app, target, key);
                                if save_preferences(app, cx).is_err() {
                                    this.error = Some(language.text(
                                        "Could not save preferences.",
                                        "Kunne ikke lagre innstillingene.",
                                    ));
                                }
                                cx.notify();
                            })),
                    ),
            );
        }
        if let Some(error) = self.error {
            view = view.child(div().text_color(cx.theme().danger).child(error));
        }
        view.child(
            list.max_h((window.viewport_size().height - px(235.)).clamp(px(165.), px(485.)))
                .overflow_y_scrollbar(),
        )
    }
}
