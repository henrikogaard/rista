use super::{classes, reset, Overrides};
use crate::accessibility::ActionExt as _;
use crate::app::Workspace;
use crate::document::Document;
use crate::properties::frontmatter_cssclasses;
use crate::settings::{Language, Settings};
use crate::settings_panel::{field_page, Category, Target};
use crate::style_snippets::StyleSnippetCatalog;
use crate::windows::{save_preferences, workspace_window, WindowManager};
use crate::workspace_design::TypeScale as _;
use gpui_kit::base::StyledExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme, Disableable, Icon, IconName, Selectable, Sizable,
};
use gpui_kit::prelude::FluentBuilder;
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
    expanded: bool,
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

/// Every choice of the vault at a glance, as a page of the settings window.
pub(crate) fn panel(workspace: WeakEntity<Workspace>, cx: &mut App) -> AnyView {
    cx.new(|cx| Panel::new(workspace, cx)).into()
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
        let show_app = workspace
            .upgrade()
            .is_some_and(|ws| ws.read(cx).editing_app_defaults(cx));
        Self {
            workspace,
            show_app,
            expanded: false,
            root,
            document,
            selected: original.clone(),
            original,
            options,
            error: None,
        }
    }

    fn save_style(&mut self, cx: &mut Context<Self>) {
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
        // The note is in the other window, and an edit there is made with it.
        let edited = edit.zip(workspace_window(&self.workspace, cx)).is_some_and(
            |((range, replacement), window)| {
                window
                    .update(cx, |_, window, cx| {
                        editor.update(cx, |editor, cx| {
                            editor.set_selected_range(range, cx);
                            editor.replace(replacement, window, cx);
                        })
                    })
                    .is_ok()
            },
        );
        if edited {
            // The page stays open and now matches the note.
            self.original = self.selected.clone();
            self.error = None;
            cx.notify();
        } else {
            self.error = Some(message);
            cx.notify();
        }
    }

    /// The page that changes a group of rows. This page gives way to it.
    fn open_page(&self, page: Category, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        window.defer(cx, move |window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.open_settings_at(Some(page.link()), window, cx)
            });
        });
    }

    /// Rows under the page that changes them, pages in the order of the
    /// list beside this one. What no page changes comes last.
    fn grouped(
        mut rows: Vec<(Option<Category>, Div)>,
        section: &'static str,
        settings: &Settings,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let language = settings.language;
        let theme = cx.theme();
        let (muted, foreground, ring, radius) = (
            theme.muted_foreground,
            theme.foreground,
            theme.ring,
            theme.radius,
        );
        // A stable sort, so rows keep their order within a page.
        rows.sort_by_key(|(page, _)| page.map_or(usize::MAX, |page| page as usize));
        let mut grouped = Vec::new();
        let mut last = None;
        for (page, row) in rows {
            if last != Some(page) {
                last = Some(page);
                let caption = h_flex().flex_none().pt_1().text_caption().text_color(muted);
                let caption = match page {
                    Some(page) if Target::Category(page).available(settings) => {
                        let name = page.label(language);
                        let open = format!(
                            "{} · {name}",
                            language.text("Open settings page", "Åpne innstillingssiden")
                        );
                        let tip: SharedString = open.clone().into();
                        caption.child(
                            h_flex()
                                .id((section, page as usize))
                                .named_action(open, ring)
                                .gap_0p5()
                                .rounded(radius)
                                .cursor_pointer()
                                .hover(move |link| link.text_color(foreground))
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                        .build(window, cx)
                                })
                                .child(name)
                                .child(Icon::new(IconName::ChevronRight).size_3())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_page(page, window, cx)
                                })),
                        )
                    }
                    Some(page) => caption.child(page.label(language)),
                    None => caption.child(language.text(
                        "Set from menus and commands",
                        "Settes fra menyer og kommandoer",
                    )),
                };
                grouped.push(caption.into_any_element());
            }
            grouped.push(row.into_any_element());
        }
        grouped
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
                h_flex()
                    .gap_2()
                    .child(heading(
                        "note-style",
                        language.text("Note style", "Notatstil"),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                doc.path
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned(),
                            ),
                    ),
            )
            .child(
                div()
                    .text_caption()
                    .text_color(cx.theme().muted_foreground)
                    .child(source),
            )
            .child(choices)
            .child(
                h_flex()
                    .flex_wrap()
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
                            .on_click(cx.listener(|this, _, _, cx| this.save_style(cx))),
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
        Value::Object(map) if map.len() == 1 => language.text("1 entry", "1 oppføring").into(),
        Value::Object(map) => format!("{} {}", map.len(), language.text("entries", "oppføringer")),
    }
}

/// What the graph leaves out, in words: the stored value is three switches.
fn hidden_label(value: &serde_json::Value, l: Language) -> String {
    let parts: Vec<&str> = [
        (
            "orphans",
            l.text("notes without links", "notater uten lenker"),
        ),
        (
            "unresolved",
            l.text("notes not written yet", "notater som ikke er skrevet"),
        ),
        ("attachments", l.text("images", "bilder")),
    ]
    .into_iter()
    .filter(|(key, _)| value[key] == true)
    .map(|(_, name)| name)
    .collect();
    if parts.is_empty() {
        l.text("Shows everything", "Viser alt").into()
    } else {
        format!("{} {}", l.text("Hides", "Skjuler"), parts.join(", "))
    }
}

fn choice_label(row: &Row, l: Language) -> String {
    if row.key == "graph_hidden" {
        return hidden_label(&row.value, l);
    }
    match (row.key, row.value.as_str().unwrap_or_default()) {
        ("appearance", "dark") => l.text("Dark", "Mørk"),
        ("appearance", "light") => l.text("Light", "Lys"),
        ("appearance", "system") => l.text("System", "System"),
        ("density", "compact") => l.text("Compact", "Kompakt"),
        ("density", "comfortable") => l.text("Comfortable", "Komfortabel"),
        ("density", "spacious") => l.text("Spacious", "Romslig"),
        ("focus_dimming", "balanced") => l.text("Balanced", "Balansert"),
        ("focus_dimming", "gentle") => l.text("Gentle", "Svak"),
        ("focus_dimming", "strong") => l.text("Strong", "Sterk"),
        ("properties_visibility", "expanded") => l.text("Expanded", "Utvidet"),
        ("properties_visibility", "collapsed") => l.text("Collapsed", "Sammentrukket"),
        ("properties_visibility", "hidden") => l.text("Hidden", "Skjult"),
        ("tree_sort", "modified") => l.text("Modified", "Endret"),
        ("tree_sort", "name") => l.text("Name", "Navn"),
        ("tree_sort", "type") => l.text("Type", "Type"),
        ("tree_sort", "size") => l.text("Size", "Størrelse"),
        ("graph_colors", "off") => l.text("Off", "Av"),
        ("graph_colors", "folder") => l.text("Folder", "Mappe"),
        ("graph_colors", "tag") => l.text("Tag", "Tagg"),
        ("link_format", "shortest") => l.text("Shortest", "Kortest"),
        ("link_format", "relative") => l.text("Relative", "Relativ"),
        ("link_format", "absolute") => l.text("Absolute", "Absolutt"),
        _ => return value_label(&row.value, l),
    }
    .to_owned()
}

fn typography_label(key: &str, l: Language) -> &'static str {
    match key {
        "body_font" => l.text("Body", "Brødtekst"),
        "editor_font" => l.text("Source", "Kilde"),
        "code_font" => l.text("Code", "Kode"),
        "heading_font" => l.text("Headings", "Overskrifter"),
        "ui_font" => l.text("Interface", "Grensesnitt"),
        "body_fallback" => l.text("Body fallback", "Brødtekstreserve"),
        "heading_fallback" => l.text("Heading fallback", "Overskriftsreserve"),
        "code_fallback" => l.text("Code fallback", "Kodereserve"),
        "editor_fallback" => l.text("Source fallback", "Kildereserve"),
        "ui_fallback" => l.text("Interface fallback", "Grensesnittreserve"),
        "ui_size" => l.text("Interface size", "Grensesnittstørrelse"),
        "editor_size" => l.text("Source size", "Kildestørrelse"),
        "code_size" => l.text("Code size", "Kodestørrelse"),
        "letter_spacing" => l.text("Letter spacing", "Tegnavstand"),
        "paragraph_spacing" => l.text("Paragraph spacing", "Avsnittsavstand"),
        "list_spacing" => l.text("List spacing", "Listeavstand"),
        "page_margin" => l.text("Margin", "Marg"),
        "align_left" => l.text("Left aligned", "Venstrestilt"),
        "body_size" => l.text("Body size", "Tekststørrelse"),
        "line_height" => l.text("Line height", "Linjehøyde"),
        "heading_sizes" => l.text("Heading sizes", "Overskriftstørrelser"),
        "heading_weights" => l.text("Heading weights", "Skriftvekter"),
        _ => l.text("Typography", "Typografi"),
    }
}

fn typography_changes<'a>(
    value: &'a serde_json::Value,
    base: &'a serde_json::Value,
) -> impl Iterator<Item = (&'a String, &'a serde_json::Value)> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .filter(move |(k, v)| base.get(k.as_str()) != Some(*v))
}

fn typography_summary(
    value: &serde_json::Value,
    base: &serde_json::Value,
    language: Language,
) -> String {
    match typography_changes(value, base).count() {
        0 => language.text("Automatic", "Automatisk").into(),
        1 => language.text("1 change", "1 tilpasning").into(),
        n => format!("{n} {}", language.text("changes", "tilpasninger")),
    }
}

fn heading(id: &'static str, label: &'static str) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Heading)
        .aria_label(label)
        .flex_none()
        .font_semibold()
        .child(label)
}

impl Render for Panel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app = &cx.global::<WindowManager>().settings;
        let language = app.language;
        let mut view = v_flex().gap_3().flex_none().text_label();
        if root(&self.workspace, cx) != self.root {
            return view.child(language.text(
                "Vault changed. Reopen preferences.",
                "Hvelvet er endret. Åpne innstillingene på nytt.",
            ));
        }
        let target = if self.show_app {
            None
        } else {
            self.root.as_deref()
        };
        let mut vault_rows = Vec::new();
        let mut app_rows = Vec::new();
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
            let reset_label = if self.show_app {
                language.text("Restore default", "Til standard")
            } else {
                language.text("Use app value", "Bruk appverdi")
            };
            let enabled = if self.show_app {
                row.value != default.value
            } else {
                row.overridden
            };
            let key = row.key;
            // Vault patches are sparse. A deliberate override can even be the factory value.
            let (changed, base) = match overrides.values.get(key) {
                Some(patch) => (patch, &serde_json::Value::Null),
                None => (&row.value, &default.value),
            };
            let value = if key == "typography" {
                typography_summary(changed, base, language)
            } else {
                choice_label(&row, language)
            };
            let name = format!("{reset_label} {} · {source} · {value}", row.label);
            let page = field_page(key);
            let rows = if row.overridden {
                &mut vault_rows
            } else {
                &mut app_rows
            };
            rows.push((
                page,
                h_flex()
                    .gap_2()
                    .flex_none()
                    .w_full()
                    .items_center()
                    .min_h(px(26.))
                    .child(div().w(px(200.)).flex_none().child(row.label))
                    .child(div().flex_1().min_w_0().child(
                        if key == "typography"
                            && enabled
                            && typography_changes(changed, base).next().is_some()
                        {
                            Button::new("typography-changes")
                                .ghost()
                                .small()
                                .label(value)
                                .icon(if self.expanded {
                                    gpui_kit::assets::IconName::ChevronDown
                                } else {
                                    gpui_kit::assets::IconName::ChevronRight
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.expanded = !this.expanded;
                                    cx.notify();
                                }))
                                .into_any_element()
                        } else {
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child(value)
                                .into_any_element()
                        },
                    ))
                    .when(enabled, |line| {
                        line.child(
                            Button::new(format!("reset-{key}"))
                                .label(reset_label)
                                .accessibility_label(name)
                                .small()
                                .ghost()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    window.focus_next(cx);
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
                        )
                    }),
            ));
            if key == "typography" && self.expanded && enabled {
                for (key, value) in typography_changes(changed, base) {
                    rows.push((
                        page,
                        h_flex()
                            .pl_3()
                            .gap_2()
                            .text_caption()
                            .child(div().w(px(112.)).child(typography_label(key, language)))
                            .child(div().flex_1().min_w_0().child(value_label(value, language))),
                    ));
                }
            }
        }
        if let Some(error) = self.error {
            view = view.child(div().text_color(cx.theme().danger).child(error));
        }
        let section = || {
            v_flex()
                .gap_1()
                .w_full()
                .flex_none()
                .border_t_1()
                .border_color(cx.theme().border)
                .pt_3()
        };
        if !vault_rows.is_empty() {
            view = view.child(
                section()
                    .child(heading(
                        "vault-overrides",
                        language.text("Vault overrides", "Egne valg for hvelvet"),
                    ))
                    .children(Self::grouped(vault_rows, "vault-page", app, cx)),
            );
        }
        if !self.show_app || self.root.is_none() {
            if let Some(doc) = &self.document {
                view = view.child(section().child(self.style_section(doc.read(cx), language, cx)));
            }
        }
        if !app_rows.is_empty() {
            let label = if target.is_some() {
                language.text("From app defaults", "Fra standardvalgene i appen")
            } else {
                language.text("App defaults", "Standardvalg")
            };
            view = view.child(
                section()
                    .when(target.is_some() || self.root.is_none(), |section| {
                        section.child(heading("app-defaults", label))
                    })
                    .children(Self::grouped(app_rows, "app-page", app, cx)),
            );
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::{typography_summary, value_label, Language, Panel};
    use crate::headless::{open_note, open_settings, start};
    use crate::settings::Settings;
    use gpui_kit::{AppContext, TestAppContext};
    use serde_json::json;

    #[gpui_kit::test]
    fn a_note_gets_its_classes_from_the_page_in_settings(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::write(root.join("Note.md"), "One line.\n").unwrap();
        start(&Settings::default(), cx);
        let record = open_note(&root, "Note.md", cx);
        let settings = open_settings(record.id, cx);
        let ws = record.workspace.upgrade().unwrap();
        let doc = ws.read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
        let text = |cx: &TestAppContext| {
            doc.read_with(cx, |doc, cx| doc.editor.read(cx).value().to_string())
        };
        let page = cx
            .update_window(settings, |_, _, cx| {
                cx.new(|cx| Panel::new(ws.downgrade(), cx))
            })
            .unwrap();
        let save = |classes: &[&str], cx: &mut TestAppContext| {
            cx.update_window(settings, |_, _, cx| {
                page.update(cx, |page, cx| {
                    page.selected = classes.iter().map(|class| class.to_string()).collect();
                    page.save_style(cx);
                    page.error
                })
            })
            .unwrap()
        };
        assert_eq!(save(&["wide"], cx), None);
        cx.run_until_parked();
        assert!(text(cx).starts_with("---\n") && text(cx).contains("wide"));
        assert!(text(cx).ends_with("One line.\n"));
        assert!(doc.read_with(cx, |doc, _| doc.dirty));

        // Classes typed in the note since then are not written over.
        cx.update_window(record.window, |_, window, cx| {
            let editor = doc.read(cx).editor.clone();
            editor.update(cx, |editor, cx| {
                let wide = editor.value().find("wide").unwrap();
                editor.set_selected_range(wide..wide + 4, cx);
                editor.replace("narrow", window, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        let typed = text(cx);
        assert!(save(&["readable"], cx).is_some());
        assert_eq!(text(cx), typed);
    }

    #[test]
    fn preferences_describe_inheritance_without_dumping_internal_keys() {
        let defaults = json!({"body_font": null,"heading_weights":[600,500]});
        assert_eq!(
            typography_summary(
                &json!({"body_font":null}),
                &serde_json::Value::Null,
                Language::English
            ),
            "1 change"
        );
        let custom = json!({"body_font":"Inter","heading_weights":[600,500]});
        assert_eq!(value_label(&defaults, Language::English), "2 entries");
        assert_eq!(
            typography_summary(&defaults, &defaults, Language::English),
            "Automatic"
        );
        assert_eq!(
            typography_summary(&custom, &defaults, Language::Norwegian),
            "1 tilpasning"
        );
        assert_eq!(
            typography_summary(&custom, &defaults, Language::English),
            "1 change"
        );
    }
}
