use super::{classes, reset, Overrides};
use crate::accessibility::{ActionExt as _, KeyboardStopExt as _};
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
use std::ops::Range;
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
    note_message: Option<NoteMessage>,
    show_app: bool,
    expanded: bool,
    error: Option<&'static str>,
    _workspace: Option<Subscription>,
    _document: Option<Subscription>,
}

/// How saving classes went, by the name of the note.
#[derive(Clone, Debug, PartialEq)]
enum NoteMessage {
    Saved(String),
    Changed(String),
    Unsafe(String),
}

impl NoteMessage {
    fn text(&self, language: Language) -> String {
        match self {
            Self::Saved(note) => {
                language.pick(format!("Saved in {note}."), format!("Lagret i {note}."))
            }
            Self::Changed(note) => language.pick(
                format!("The classes in {note} have changed. Check them and save again."),
                format!("Klassene i {note} er endret. Se over og lagre på nytt."),
            ),
            Self::Unsafe(note) => language.pick(
                format!("Cannot safely edit {note}. Check its frontmatter and any conflict."),
                format!("Kan ikke endre {note} trygt. Sjekk metadataene og eventuelle konflikter."),
            ),
        }
    }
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

/// The note in front, when its classes can be changed.
fn note_in_front(workspace: &Workspace, cx: &App) -> Option<Entity<Document>> {
    workspace
        .active_doc()
        .filter(|doc| {
            let doc = doc.read(cx);
            matches!(
                crate::file_preview::extension(&doc.path).as_str(),
                "md" | "markdown"
            ) && !doc.is_read_only()
                && !doc.conflict
        })
        .cloned()
}

fn note_name(doc: &Document) -> String {
    let name = doc.path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Where an offset in the note ends up once `edited` holds `len` bytes.
fn shifted(at: usize, edited: &Range<usize>, len: usize) -> usize {
    if at < edited.start {
        at
    } else if at >= edited.end {
        at - edited.len() + len
    } else {
        at.min(edited.start + len)
    }
}

impl Panel {
    fn new(workspace: WeakEntity<Workspace>, cx: &mut Context<Self>) -> Self {
        let root = root(&workspace, cx);
        let mut options = vec!["wide".into(), "narrow".into(), "readable".into()];
        options.extend(
            cx.global::<StyleSnippetCatalog>()
                .snapshot
                .entries()
                .keys()
                .filter(|s| !s.contains([',', '\n']) && !s.contains(char::is_whitespace))
                .cloned(),
        );
        let owner = workspace.upgrade();
        let show_app = owner
            .as_ref()
            .is_some_and(|ws| ws.read(cx).editing_app_defaults(cx));
        let mut panel = Self {
            _workspace: owner.map(|ws| cx.observe(&ws, |this, _, cx| this.follow(cx))),
            _document: None,
            workspace,
            show_app,
            expanded: false,
            root,
            document: None,
            selected: Vec::new(),
            original: Vec::new(),
            options,
            note_message: None,
            error: None,
        };
        panel.follow(cx);
        panel
    }

    /// Classes chosen here and not saved in the note.
    fn staged(&self) -> bool {
        self.selected.len() != self.original.len()
            || self.selected.iter().any(|c| !self.original.contains(c))
    }

    fn note_is_open(&self, cx: &App) -> bool {
        let workspace = self.workspace.upgrade();
        self.document
            .as_ref()
            .zip(workspace.as_ref())
            .is_some_and(|(note, ws)| ws.read(cx).open_docs().any(|doc| doc == note))
    }

    /// Show the note in front. Staged classes stay with the note they were
    /// chosen for, also when it is closed and opened again.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let workspace = workspace.read(cx);
        let staged = self.staged();
        let next = match self.document.as_ref().filter(|_| staged) {
            Some(note) if workspace.open_docs().any(|doc| doc == note) => return,
            Some(note) => {
                let path = &note.read(cx).path;
                let again = workspace
                    .open_docs()
                    .find(|doc| doc.read(cx).path == *path)
                    .cloned();
                if again.is_none() {
                    return cx.notify();
                }
                again
            }
            None => note_in_front(workspace, cx),
        };
        if next == self.document {
            return;
        }
        self._document = next.as_ref().map(|doc| {
            cx.observe(doc, |this, _, cx| {
                this.follow(cx);
                this.read_classes(cx);
            })
        });
        self.document = next;
        if !staged {
            self.note_message = None;
            self.read_classes(cx);
        }
        cx.notify();
    }

    /// Keep up with classes written in the note until some are staged here.
    fn read_classes(&mut self, cx: &mut Context<Self>) {
        if self.staged() {
            return;
        }
        let classes = self.document.as_ref().map(|doc| {
            let text = doc.read(cx).editor.read(cx).value();
            frontmatter_cssclasses(&text)
        });
        let classes = classes.unwrap_or_default();
        if classes != self.original || classes != self.selected {
            self.selected = classes.clone();
            self.original = classes;
            cx.notify();
        }
    }

    fn stage(&mut self, change: impl FnOnce(&mut Self), cx: &mut Context<Self>) {
        change(self);
        self.note_message = None;
        // Nothing is staged when the last choice is taken back.
        self.follow(cx);
        cx.notify();
    }

    fn save_style(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.document.clone().filter(|_| self.note_is_open(cx)) else {
            return;
        };
        let name = note_name(doc.read(cx));
        let editor = doc.read(cx).editor.clone();
        let text = editor.read(cx).value();
        let edit = classes::edit(&text, &self.selected)
            .filter(|_| !doc.read(cx).conflict && !doc.read(cx).is_read_only());
        let Some((range, replacement)) = edit else {
            self.note_message = Some(NoteMessage::Unsafe(name));
            return cx.notify();
        };
        let written = frontmatter_cssclasses(&text);
        if written != self.original {
            self.selected = classes::rebase(&self.original, &self.selected, &written);
            self.original = written;
            // The same classes may have been written there in the meantime.
            self.follow(cx);
            self.note_message = self.staged().then_some(NoteMessage::Changed(name));
            return cx.notify();
        }
        // The note is in the other window, and an edit there is made with it.
        let edited = workspace_window(&self.workspace, cx).is_some_and(|window| {
            window
                .update(cx, |_, window, cx| {
                    editor.update(cx, |editor, cx| {
                        let selection = editor.selected_range();
                        let moved = |at| shifted(at, &range, replacement.len());
                        let selection = moved(selection.start)..moved(selection.end);
                        editor.set_selected_range(range.clone(), cx);
                        editor.replace(replacement, window, cx);
                        // Writing goes on where it was, not in the metadata.
                        editor.set_selected_range(selection, cx);
                    })
                })
                .is_ok()
        });
        if !edited {
            self.note_message = Some(NoteMessage::Unsafe(name));
            return cx.notify();
        }
        // The page stays open and now matches the note.
        self.original = self.selected.clone();
        self.note_message = None;
        self.follow(cx);
        if self.document.as_ref() != Some(&doc) {
            self.note_message = Some(NoteMessage::Saved(name));
        }
        cx.notify();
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
                grouped.push(caption.keyboard_stop().into_any_element());
            }
            grouped.push(row.keyboard_stop().into_any_element());
        }
        grouped
    }

    fn style_section(&self, doc: &Document, language: Language, cx: &Context<Self>) -> Div {
        let open = self.note_is_open(cx);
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
                        this.stage(
                            |this| classes::toggle(&mut this.selected, &this.options[index]),
                            cx,
                        )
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
                            .child(note_name(doc)),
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
                                this.stage(
                                    |this| this.selected.retain(|c| !this.options.contains(c)),
                                    cx,
                                )
                            })),
                    )
                    .child(
                        Button::new("save-note-style")
                            .small()
                            .primary()
                            .disabled(!self.staged() || !open)
                            .label(language.text("Save classes to note", "Lagre klasser i notatet"))
                            .on_click(cx.listener(|this, _, _, cx| this.save_style(cx))),
                    ),
            )
            .when(!open, |section| {
                let note = note_name(doc);
                let text = language.pick(
                    format!("Open {note} again to save its classes."),
                    format!("Åpne {note} igjen for å lagre klassene."),
                );
                section.child(
                    div()
                        .id("note-closed")
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .child(text),
                )
            })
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

/// What the graph shows, in the words of its three switches. They are stored
/// as what to hide. A vault keeps only those it has chosen, and only they are
/// named.
fn shown_label(value: &serde_json::Value, l: Language) -> String {
    let switches = [
        (
            "orphans",
            l.text("Notes without links", "Notater uten lenker"),
        ),
        (
            "unresolved",
            l.text("Notes not written yet", "Notater som ikke er skrevet"),
        ),
        ("attachments", l.text("Images", "Bilder")),
    ];
    let whole = switches.iter().all(|(key, _)| value[*key].is_boolean());
    let named = switches.into_iter().filter_map(|(key, name)| {
        let hidden = value[key].as_bool()?;
        if whole {
            return hidden.then(|| name.to_lowercase());
        }
        Some(format!("{name} {}", value_label(&(!hidden).into(), l)))
    });
    let named = named.collect::<Vec<_>>().join(", ");
    match named.is_empty() {
        true => l.text("Everything", "Alt").into(),
        false if whole => format!("{} {named}", l.text("Everything except", "Alt unntatt")),
        false => named,
    }
}

/// The value of a preference, in the words of the page that changes it.
pub(crate) fn preference_label(key: &str, value: &serde_json::Value, l: Language) -> String {
    if key == "graph_hidden" {
        return shown_label(value, l);
    }
    if key == "typography" {
        // A vault keeps only what it has chosen, and "automatic" is a choice.
        // A whole value has every key, and those not set go without saying.
        let unset = serde_json::json!(crate::style_snippets::Typography::default());
        let keys = |value: &serde_json::Value| value.as_object().map(serde_json::Map::len);
        let base = if keys(value) == keys(&unset) {
            &unset
        } else {
            &serde_json::Value::Null
        };
        let chosen = typography_changes(value, base)
            .map(|(key, value)| format!("{} {}", typography_label(key, l), value_label(value, l)))
            .collect::<Vec<_>>();
        if chosen.is_empty() {
            return l.text("Automatic", "Automatisk").into();
        }
        return chosen.join(", ");
    }
    match (key, value.as_str().unwrap_or_default()) {
        ("language", "english") => l.text("English", "Engelsk"),
        ("language", "norwegian") => l.text("Norwegian", "Norsk"),
        ("appearance", "dark") => l.text("Dark", "Mørk"),
        ("appearance", "light") => l.text("Light", "Lys"),
        ("appearance", "system") => l.text("System", "System"),
        ("density", "compact") => l.text("Compact", "Kompakt"),
        ("density", "comfortable") => l.text("Comfortable", "Behagelig"),
        ("density", "spacious") => l.text("Spacious", "Romslig"),
        ("focus_dimming", "balanced") => l.text("Balanced", "Balansert"),
        ("focus_dimming", "gentle") => l.text("Gentle", "Svak"),
        ("focus_dimming", "strong") => l.text("Strong", "Sterk"),
        ("properties_visibility", "expanded") => l.text("Expanded", "Utvidet"),
        ("properties_visibility", "collapsed") => l.text("Collapsed", "Sammenfoldet"),
        ("properties_visibility", "hidden") => l.text("Hidden", "Skjult"),
        ("tree_sort", "modified") => l.text("Modified", "Endret"),
        ("tree_sort", "name") => l.text("Name", "Navn"),
        ("tree_sort", "type") => l.text("Type", "Type"),
        ("tree_sort", "size") => l.text("Size", "Størrelse"),
        ("graph_colors", "off") => l.text("Off", "Av"),
        ("graph_colors", "folder") => l.text("Folder", "Mappe"),
        ("graph_colors", "tag") => l.text("Tag", "Tagg"),
        ("link_format", "shortest") => l.text("Shortest", "Korteste"),
        ("link_format", "relative") => l.text("Relative", "Relativ"),
        ("link_format", "absolute") => l.text("Absolute", "Absolutt"),
        _ => return value_label(value, l),
    }
    .to_owned()
}

fn typography_label(key: &str, l: Language) -> &'static str {
    match key {
        "body_font" => l.text("Prose", "Brødtekst"),
        "editor_font" => l.text("Source", "Kilde"),
        "code_font" => l.text("Code", "Kode"),
        "heading_font" => l.text("Headings", "Overskrifter"),
        "ui_font" => l.text("Interface", "Grensesnitt"),
        "body_fallback" => l.text("Prose fallback", "Brødtekstreserve"),
        "heading_fallback" => l.text("Heading fallback", "Overskriftsreserve"),
        "code_fallback" => l.text("Code fallback", "Kodereserve"),
        "editor_fallback" => l.text("Source fallback", "Kildereserve"),
        "ui_fallback" => l.text("Interface fallback", "Grensesnittreserve"),
        "ui_size" => l.text("Interface size", "Størrelse på grensesnitt"),
        "editor_size" => l.text("Source size", "Kildestørrelse"),
        "code_size" => l.text("Code size", "Kodestørrelse"),
        "letter_spacing" => l.text("Letter spacing", "Bokstavavstand"),
        "paragraph_spacing" => l.text("Paragraph gap", "Avsnittsavstand"),
        "list_spacing" => l.text("List gap", "Listeavstand"),
        "page_margin" => l.text("Page margins", "Sidemarger"),
        "align_left" => l.text("Left aligned", "Venstrestilt"),
        "body_size" => l.text("Prose size", "Brødtekststørrelse"),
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
            // Settings make the page again for the new vault.
            return view;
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
            let value = match key {
                "typography" => typography_summary(changed, base, language),
                "graph_hidden" => preference_label(key, changed, language),
                _ => preference_label(key, &row.value, language),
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
                    .flex_wrap()
                    .w_full()
                    .items_center()
                    .min_h(px(26.))
                    .child(div().w(px(200.)).flex_none().child(row.label))
                    // Room for a few words. A button without room moves below.
                    .child(div().flex_1().min_w(rems(7.)).child(
                        if key == "typography"
                            && enabled
                            && typography_changes(changed, base).next().is_some()
                        {
                            Button::new("typography-changes")
                                .debug_selector(|| "typography-changes".into())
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
                                .debug_selector(|| format!("{} · {value}", row.label))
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
                    let name = typography_label(key, language);
                    rows.push((
                        page,
                        h_flex()
                            .pl_3()
                            .gap_2()
                            .text_caption()
                            .child(
                                div()
                                    .debug_selector(|| format!("row:{name}"))
                                    .w(px(188.))
                                    .child(name),
                            )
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
        let note = self.document.as_ref();
        let message = self.note_message.as_ref();
        if (note.is_some() || message.is_some()) && (!self.show_app || self.root.is_none()) {
            view = view.child(
                section()
                    .children(note.map(|doc| {
                        self.style_section(doc.read(cx), language, cx)
                            .keyboard_stop()
                    }))
                    .children(message.map(|message| {
                        let text = message.text(language);
                        div()
                            .id("note-style-message")
                            .role(Role::Status)
                            .aria_label(text.clone())
                            .when(!matches!(message, NoteMessage::Saved(_)), |line| {
                                line.text_color(cx.theme().danger)
                            })
                            .child(text)
                    })),
            );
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
    use super::{classes, note_name, shifted, typography_summary, value_label};
    use super::{Language, NoteMessage, Panel};
    use crate::actions::CloseTab;
    use crate::app::Workspace;
    use crate::document::Document;
    use crate::headless::{open_note, open_settings, start};
    use crate::settings::Settings;
    use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext};
    use serde_json::json;
    use std::path::PathBuf;

    /// The page in Settings, beside a vault with two notes and `Note.md` in front.
    struct Beside {
        folder: tempfile::TempDir,
        root: PathBuf,
        window: AnyWindowHandle,
        workspace: Entity<Workspace>,
        settings: AnyWindowHandle,
        page: Entity<Panel>,
    }

    impl Beside {
        fn new(note: &str, cx: &mut TestAppContext) -> Self {
            let folder = tempfile::tempdir().unwrap();
            let root = folder.path().canonicalize().unwrap();
            std::fs::write(root.join("Note.md"), note).unwrap();
            let other = "---\ncssclasses: [narrow]\n---\nTwo.\n";
            std::fs::write(root.join("Other.md"), other).unwrap();
            start(&Settings::default(), cx);
            let record = open_note(&root, "Note.md", cx);
            let settings = open_settings(record.id, cx);
            let workspace = record.workspace.upgrade().unwrap();
            let page = cx
                .update_window(settings, |_, _, cx| {
                    cx.new(|cx| Panel::new(workspace.downgrade(), cx))
                })
                .unwrap();
            Self {
                folder,
                root,
                window: record.window,
                workspace,
                settings,
                page,
            }
        }

        /// Bring a note to the front.
        fn front(&self, note: &str, cx: &mut TestAppContext) -> Entity<Document> {
            let path = self.root.join(note);
            cx.update_window(self.window, |_, window, cx| {
                self.workspace
                    .update(cx, |ws, cx| ws.open_document_pub(path, window, cx))
            })
            .unwrap();
            cx.run_until_parked();
            self.note(cx)
        }

        fn note(&self, cx: &TestAppContext) -> Entity<Document> {
            self.workspace
                .read_with(cx, |ws, _| ws.active_doc().unwrap().clone())
        }

        fn write(&self, note: &Entity<Document>, text: &str, new: &str, cx: &mut TestAppContext) {
            cx.update_window(self.window, |_, window, cx| {
                let editor = note.read(cx).editor.clone();
                editor.update(cx, |editor, cx| {
                    let start = editor.value().find(text).unwrap();
                    editor.set_selected_range(start..start + text.len(), cx);
                    editor.replace(new.to_owned(), window, cx);
                });
            })
            .unwrap();
            cx.run_until_parked();
        }

        fn choose(&self, class: &str, cx: &mut TestAppContext) {
            self.page.update(cx, |page, cx| {
                page.stage(|page| classes::toggle(&mut page.selected, class), cx)
            });
            cx.run_until_parked();
        }

        fn save(&self, cx: &mut TestAppContext) -> Option<NoteMessage> {
            cx.update_window(self.settings, |_, _, cx| {
                self.page.update(cx, |page, cx| page.save_style(cx))
            })
            .unwrap();
            cx.run_until_parked();
            self.page.read_with(cx, |page, _| page.note_message.clone())
        }

        /// The note the page is about, what it holds and what is chosen.
        fn shown(&self, cx: &TestAppContext) -> (String, Vec<String>, Vec<String>) {
            self.page.read_with(cx, |page, cx| {
                let note = page.document.as_ref().map(|doc| note_name(doc.read(cx)));
                (
                    note.unwrap_or_default(),
                    page.original.clone(),
                    page.selected.clone(),
                )
            })
        }
    }

    fn text(note: &Entity<Document>, cx: &TestAppContext) -> String {
        note.read_with(cx, |doc, cx| doc.editor.read(cx).value().to_string())
    }

    fn of(note: &str, original: &[&str], selected: &[&str]) -> (String, Vec<String>, Vec<String>) {
        let list = |classes: &[&str]| classes.iter().map(|class| class.to_string()).collect();
        (note.to_owned(), list(original), list(selected))
    }

    #[gpui_kit::test]
    fn a_note_gets_its_classes_from_the_page_in_settings(cx: &mut TestAppContext) {
        let beside = Beside::new("One line.\n", cx);
        let note = beside.note(cx);
        beside.choose("wide", cx);
        assert_eq!(beside.save(cx), None);
        assert!(text(&note, cx).starts_with("---\n") && text(&note, cx).contains("wide"));
        assert!(text(&note, cx).ends_with("One line.\n"));
        assert!(note.read_with(cx, |doc, _| doc.dirty));
        assert_eq!(beside.shown(cx), of("Note.md", &["wide"], &["wide"]));
    }

    #[gpui_kit::test]
    fn note_style_follows_the_note_in_front(cx: &mut TestAppContext) {
        let beside = Beside::new("One line.\n", cx);
        assert_eq!(beside.shown(cx), of("Note.md", &[], &[]));
        let other = beside.front("Other.md", cx);
        assert_eq!(beside.shown(cx), of("Other.md", &["narrow"], &["narrow"]));
        // Classes written in the note show here too.
        beside.write(&other, "narrow", "readable", cx);
        assert_eq!(
            beside.shown(cx),
            of("Other.md", &["readable"], &["readable"])
        );
        // A choice taken back leaves nothing to keep.
        beside.choose("wide", cx);
        beside.choose("readable", cx);
        beside.front("Note.md", cx);
        assert_eq!(beside.shown(cx), of("Note.md", &[], &[]));
        cx.dispatch_action(beside.window, CloseTab);
        cx.run_until_parked();
        assert_eq!(beside.shown(cx).0, "Other.md");
    }

    #[gpui_kit::test]
    fn staged_classes_stay_with_their_note(cx: &mut TestAppContext) {
        let beside = Beside::new("One line.\n", cx);
        let note = beside.note(cx);
        beside.choose("wide", cx);
        let other = beside.front("Other.md", cx);
        let before = text(&other, cx);
        assert_eq!(beside.shown(cx), of("Note.md", &[], &["wide"]));

        // The note is open behind the other one, and gets its classes there.
        assert_eq!(beside.save(cx), Some(NoteMessage::Saved("Note.md".into())));
        assert!(text(&note, cx).contains("cssclasses: [\"wide\"]"));
        assert_eq!(text(&other, cx), before);
        assert_eq!(beside.note(cx), other);
        assert_eq!(beside.shown(cx), of("Other.md", &["narrow"], &["narrow"]));
    }

    #[gpui_kit::test]
    fn staged_classes_wait_for_a_closed_note(cx: &mut TestAppContext) {
        let beside = Beside::new("One line.\n", cx);
        beside.front("Other.md", cx);
        beside.front("Note.md", cx);
        beside.choose("wide", cx);
        cx.dispatch_action(beside.window, CloseTab);
        cx.run_until_parked();
        assert_eq!(beside.shown(cx), of("Note.md", &[], &["wide"]));
        assert!(!beside.page.read_with(cx, |page, cx| page.note_is_open(cx)));
        beside.save(cx);
        let file = beside.folder.path().join("Note.md");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "One line.\n");
        assert_eq!(beside.shown(cx), of("Note.md", &[], &["wide"]));

        let again = beside.front("Note.md", cx);
        assert!(beside.page.read_with(cx, |page, cx| page.note_is_open(cx)));
        assert_eq!(beside.save(cx), None);
        assert!(text(&again, cx).contains("wide"));
    }

    #[gpui_kit::test]
    fn classes_written_in_the_note_are_not_written_over(cx: &mut TestAppContext) {
        let beside = Beside::new("---\ncssclasses: [wide, paper]\n---\nOne line.\n", cx);
        let note = beside.note(cx);
        beside.choose("readable", cx);
        beside.write(&note, "[wide, paper]", "[narrow, paper, ink]", cx);
        let written = text(&note, cx);
        assert_eq!(
            beside.save(cx),
            Some(NoteMessage::Changed("Note.md".into()))
        );
        assert_eq!(text(&note, cx), written);
        // The choice stands, on top of what the note holds now.
        assert_eq!(
            beside.shown(cx),
            of(
                "Note.md",
                &["narrow", "paper", "ink"],
                &["paper", "ink", "readable"]
            )
        );
        assert_eq!(beside.save(cx), None);
        assert!(text(&note, cx).contains("[\"paper\",\"ink\",\"readable\"]"));

        // Written by hand and chosen here come to the same.
        beside.choose("mark", cx);
        beside.write(&note, "\"readable\"]", "\"readable\",\"mark\"]", cx);
        let written = text(&note, cx);
        assert_eq!(beside.save(cx), None);
        assert_eq!(text(&note, cx), written);

        // Metadata that cannot be read is left alone.
        beside.choose("wide", cx);
        beside.write(&note, "---\ncss", "---\n: [\ncss", cx);
        let broken = text(&note, cx);
        assert_eq!(beside.save(cx), Some(NoteMessage::Unsafe("Note.md".into())));
        assert_eq!(text(&note, cx), broken);
    }

    #[gpui_kit::test]
    fn writing_goes_on_where_it_was_after_classes_are_saved(cx: &mut TestAppContext) {
        let beside = Beside::new("One line.\n", cx);
        let note = beside.note(cx);
        beside.write(&note, "line", "row", cx);
        let editor = note.read_with(cx, |doc, _| doc.editor.clone());
        cx.update_window(beside.window, |_, _, cx| {
            editor.update(cx, |editor, cx| editor.set_selected_range(4..7, cx))
        })
        .unwrap();
        for class in ["wide", "readable"] {
            beside.choose(class, cx);
            assert_eq!(beside.save(cx), None);
            let selection = editor.read_with(cx, |editor, _| editor.selected_range());
            assert_eq!(&text(&note, cx)[selection], "row");
        }
        assert_eq!(shifted(2, &(4..9), 3), 2);
        assert_eq!(shifted(8, &(4..9), 3), 7);
        assert_eq!(shifted(9, &(4..9), 3), 7);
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
