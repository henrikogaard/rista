//! Menus of a database view: what a view tab, a column heading and the
//! toolbar buttons offer. A choice is a row of a menu beside the control that
//! opened it. Only a typed value asks in a prompt.
use super::{BaseView, SpecSrc};
use crate::dialogs::Prompt;
use crate::document::Document;
use crate::settings::Language;
use gpui_kit::assets::IconName;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::Icon;
use gpui_kit::*;
use std::rc::Rc;

/// Tall lists scroll inside the menu instead of leaving the window.
const MENU_HEIGHT: f32 = 360.;

/// The kinds of view: English name, Norwegian name, and the word in the file.
const VIEW_KINDS: [(&str, &str, &str); 6] = [
    ("Table", "Tabell", "table"),
    ("Cards", "Kort", "cards"),
    ("Board", "Tavle", "board"),
    ("List", "Liste", "list"),
    ("Calendar", "Kalender", "calendar"),
    ("Timeline", "Tidslinje", "timeline"),
];

pub(super) fn view_icon(kind: Option<&str>) -> IconName {
    match kind {
        Some("cards") | Some("gallery") => IconName::GalleryVerticalEnd,
        Some("kanban") | Some("board") => IconName::SquareKanban,
        Some("calendar") => IconName::Calendar,
        Some("timeline") => IconName::ChartGantt,
        Some("list") => IconName::List,
        _ => IconName::Table,
    }
}

/// What a file knows about itself, in the order people look for it.
const FILE_FIELDS: [(&str, &str, &str); 14] = [
    ("file.name", "Name", "Navn"),
    ("file.basename", "Name", "Navn"),
    ("file.folder", "Folder", "Mappe"),
    ("file.path", "Path", "Sti"),
    ("file.tags", "Tags", "Emneknagger"),
    ("file.ctime", "Created", "Opprettet"),
    ("file.mtime", "Modified", "Endret"),
    ("file.day", "Date", "Dato"),
    ("file.size", "Size", "Størrelse"),
    ("file.ext", "File type", "Filtype"),
    ("file.starred", "Starred", "Favoritt"),
    ("file.links", "Links", "Lenker"),
    ("file.backlinks", "Backlinks", "Tilbakelenker"),
    ("file.embeds", "Embeds", "Innebygginger"),
];

/// The words for a file field, in English and Norwegian.
pub(super) fn file_field(column: &str) -> Option<(&'static str, &'static str)> {
    FILE_FIELDS
        .iter()
        .find(|(field, ..)| *field == column)
        .map(|&(_, en, nb)| (en, nb))
}

/// The name people read for a column. A file field gets a word, `note.` and
/// `formula.` lose their prefix, and a property keeps the name it was given.
pub(super) fn prop_label(column: &str, lang: Language) -> String {
    if let Some((en, nb)) = file_field(column) {
        return lang.text(en, nb).to_string();
    }
    column
        .strip_prefix("note.")
        .or_else(|| column.strip_prefix("formula."))
        .unwrap_or(column)
        .to_string()
}

/// Columns under three headings: the vault's own properties, then what the
/// file knows, then formulas.
pub(super) fn column_groups(
    columns: &[String],
    lang: Language,
) -> [(&'static str, Vec<&String>); 3] {
    let mut own = Vec::new();
    let mut file = Vec::new();
    let mut formulas = Vec::new();
    for column in columns {
        if column.starts_with("file.") {
            file.push(column);
        } else if column.starts_with("formula.") {
            formulas.push(column);
        } else {
            own.push(column);
        }
    }
    let rank = |column: &String| {
        FILE_FIELDS
            .iter()
            .position(|(field, ..)| *field == column.as_str())
            .unwrap_or(FILE_FIELDS.len())
    };
    file.sort_by_key(|column| rank(column));
    [
        (lang.text("Properties", "Egenskaper"), own),
        (lang.text("File", "Fil"), file),
        (lang.text("Formulas", "Formler"), formulas),
    ]
}

/// A filter as a sentence when it has a shape this app writes. Anything else
/// stays the expression from the file.
pub(super) fn filter_phrase(term: &str, lang: Language) -> String {
    let (lead, body) = match term.split_once(' ') {
        Some(("or", rest)) => (lang.text("or ", "eller "), rest),
        Some(("not", rest)) => (lang.text("not ", "ikke "), rest),
        _ => ("", term),
    };
    let body = body.trim();
    let name = |prop: &str| {
        let prop = prop.trim();
        let plain = !prop.is_empty()
            && prop
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '.');
        plain.then(|| prop_label(prop, lang))
    };
    // A value as this app writes one: a number, true or false, or one
    // quoted text.
    let value = |literal: &str| {
        let literal = literal.trim();
        match literal
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
        {
            Some(text) => (!text.contains('"')).then(|| text.to_string()),
            None => (!literal.is_empty() && !literal.contains(['"', '(', ')', ' ']))
                .then(|| literal.to_string()),
        }
    };
    let phrase = || {
        // Several tests in one term are not a sentence.
        if body.contains("&&") || body.contains("||") {
            return None;
        }
        let (negated, rest) = match body.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, body),
        };
        if let Some(prop) = rest.strip_suffix(".isEmpty()") {
            let words = if negated {
                lang.text("is not empty", "er ikke tom")
            } else {
                lang.text("is empty", "er tom")
            };
            return Some(format!("{} {words}", name(prop)?));
        }
        if let Some((prop, argument)) = rest.split_once(".contains(") {
            let words = if negated {
                lang.text("does not contain", "inneholder ikke")
            } else {
                lang.text("contains", "inneholder")
            };
            let argument = argument.strip_suffix(')')?;
            return Some(format!("{} {words} {}", name(prop)?, value(argument)?));
        }
        if negated {
            return None;
        }
        COMPARISONS.iter().find_map(|&(op, en, nb)| {
            let (prop, literal) = rest.split_once(&format!(" {op} "))?;
            Some(format!(
                "{} {} {}",
                name(prop)?,
                lang.text(en, nb),
                value(literal)?
            ))
        })
    };
    format!("{lead}{}", phrase().unwrap_or_else(|| body.to_string()))
}

/// Comparisons as they stand in an expression, and as people say them.
const COMPARISONS: [(&str, &str, &str); 6] = [
    ("==", "is", "er"),
    ("!=", "is not", "er ikke"),
    (">=", "is at least", "er minst"),
    ("<=", "is at most", "er høyst"),
    (">", "is more than", "er mer enn"),
    ("<", "is less than", "er mindre enn"),
];

/// The ways to filter on a property: the word the file's writer knows, then
/// how the menu says it.
pub(super) const FILTER_OPS: [(&str, &str, &str); 10] = [
    ("is", "is", "er"),
    ("is not", "is not", "er ikke"),
    ("contains", "contains", "inneholder"),
    ("does not contain", "does not contain", "inneholder ikke"),
    (">", "is more than", "er mer enn"),
    ("<", "is less than", "er mindre enn"),
    (">=", "is at least", "er minst"),
    ("<=", "is at most", "er høyst"),
    ("is empty", "is empty", "er tom"),
    ("is not empty", "is not empty", "er ikke tom"),
];

/// What a column can be summed up as under a table.
const SUMMARIES: [(&str, &str, &str); 14] = [
    ("sum", "Sum", "Sum"),
    ("average", "Average", "Gjennomsnitt"),
    ("median", "Median", "Median"),
    ("min", "Smallest", "Minste"),
    ("max", "Largest", "Største"),
    ("range", "Range", "Spenn"),
    ("count", "Count", "Antall"),
    ("unique", "Unique values", "Unike verdier"),
    ("filled", "Filled", "Utfylt"),
    ("empty", "Empty", "Tomme"),
    ("checked", "Ticked", "Avkrysset"),
    ("unchecked", "Not ticked", "Ikke avkrysset"),
    ("earliest", "Earliest", "Tidligst"),
    ("latest", "Latest", "Senest"),
];

/// The name of a summary under a table column. One the file defines itself
/// keeps its name.
pub(super) fn summary_label(name: &str, lang: Language) -> String {
    SUMMARIES
        .iter()
        .find(|(value, ..)| value.eq_ignore_ascii_case(name))
        .map_or_else(
            || name.to_string(),
            |&(_, en, nb)| lang.text(en, nb).to_string(),
        )
}

/// A row of a list of choices.
#[derive(Clone)]
enum Row {
    Heading(&'static str),
    /// The name, the value it stands for, and whether it is the current one.
    Choice(String, Option<String>, bool),
}

/// Columns as choices under their headings. `choice` gives the value a
/// column stands for and whether it is the current one.
fn column_choices(
    columns: &[String],
    lang: Language,
    choice: impl Fn(&String) -> (Option<String>, bool),
) -> Vec<Row> {
    let mut rows = Vec::new();
    for (heading, columns) in column_groups(columns, lang) {
        if columns.is_empty() {
            continue;
        }
        rows.push(Row::Heading(heading));
        for column in columns {
            let (value, checked) = choice(column);
            rows.push(Row::Choice(prop_label(column, lang), value, checked));
        }
    }
    rows
}

/// Rows that hand their value to `pick` on the view.
fn choices(
    menu: PopupMenu,
    rows: &[Row],
    this: &Entity<BaseView>,
    pick: impl Fn(&mut BaseView, Option<&str>, &mut Window, &mut Context<BaseView>) + 'static,
) -> PopupMenu {
    let pick = Rc::new(pick);
    let menu = menu.scrollable(true).max_h(px(MENU_HEIGHT));
    rows.iter().fold(menu, |menu, row| match row {
        Row::Heading(text) => menu.item(PopupMenuItem::label(*text)),
        Row::Choice(label, value, checked) => {
            let (this, pick, value) = (this.clone(), pick.clone(), value.clone());
            menu.item(
                PopupMenuItem::new(label.clone())
                    .checked(*checked)
                    .on_click(move |_, window, cx| {
                        this.update(cx, |view, cx| pick(view, value.as_deref(), window, cx));
                    }),
            )
        }
    })
}

/// What a typed value is for.
pub(super) struct Ask {
    pub title: SharedString,
    pub field: &'static str,
    pub start: String,
    pub hint: Option<&'static str>,
    pub action: &'static str,
}

/// Ask for one value once the menu has closed and given the keyboard back.
/// `apply` gets the trimmed text and says why it refuses it.
pub(super) fn ask(
    this: &Entity<BaseView>,
    ask: Ask,
    lang: Language,
    window: &mut Window,
    apply: impl Fn(&mut BaseView, &str, &mut Window, &mut Context<BaseView>) -> Result<(), SharedString>
        + 'static,
) {
    let this = this.clone();
    window.on_next_frame(move |window, cx| {
        let input = this.read(cx).rename_input.clone();
        input.update(cx, |input, cx| {
            input.set_value(ask.start.clone(), window, cx)
        });
        Prompt {
            title: ask.title,
            fields: vec![(ask.field, input.clone())],
            hint: ask.hint,
            action: ask.action,
            language: lang,
        }
        .open(window, cx, move |window, cx| {
            let text = input.read(cx).value().trim().to_string();
            this.update(cx, |view, cx| apply(view, &text, window, cx))
        });
    });
}

impl BaseView {
    /// Remember what the file was when a menu opened on it.
    pub(super) fn menu_opened(&mut self, cx: &App) {
        self.menu_revision = match &self.spec_src {
            SpecSrc::Doc(doc) => Some(doc.read(cx).content_revision),
            _ => None,
        };
    }

    /// Change the `.base` source behind this view and show the result.
    pub(super) fn edit_spec(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Document, &mut Context<Document>) -> bool,
    ) -> bool {
        let opened = self.menu_revision.take();
        let changed = match &self.spec_src {
            SpecSrc::Doc(doc) if opened.is_some_and(|at| at != doc.read(cx).content_revision) => {
                if let Some(workspace) = self.workspace.upgrade() {
                    workspace.update(cx, |ws, cx| {
                        let text = ws.language().text(
                            "The database changed. Try again.",
                            "Databasen ble endret. Prøv igjen.",
                        );
                        ws.note_problem(text, cx);
                    });
                }
                false
            }
            SpecSrc::Doc(doc) => doc.clone().update(cx, edit),
            _ => false,
        };
        self.doc_epoch += 1;
        cx.notify();
        changed
    }

    fn set_view_key(
        &mut self,
        ix: usize,
        key: &str,
        value: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_spec(cx, |doc, cx| {
            doc.set_base_view_key(ix, key, value, window, cx)
        });
    }

    /// Bring the last column into view. A table wider than its pane would
    /// otherwise add a column where nobody sees it. The offset is cut down
    /// to what the table has once it is laid out again.
    fn show_last_column(&self) {
        self.table_scroll.set_offset(point(px(-1e6), px(0.)));
    }

    /// Show a view and remember it for this file.
    pub(super) fn select_view(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.view_ix = ix;
        self.sort = None;
        if let SpecSrc::Doc(doc) = &self.spec_src {
            let key = doc.read(cx).path.to_string_lossy().to_string();
            if let Some(workspace) = self.workspace.upgrade() {
                workspace.update(cx, |workspace, cx| {
                    workspace.remember_base_view(key, ix, cx)
                });
            }
        }
        cx.notify();
    }
}

/// A name nothing in `taken` has: the wanted one, or it with a number.
fn free_name(wanted: &str, taken: &[String]) -> String {
    let mut name = wanted.to_string();
    let mut number = 2;
    while taken.contains(&name) {
        name = format!("{wanted} {number}");
        number += 1;
    }
    name
}

/// One row per kind of view. The new view is named after its kind.
pub(super) fn add_view_menu(
    menu: PopupMenu,
    this: &Entity<BaseView>,
    taken: &[String],
    lang: Language,
) -> PopupMenu {
    let menu = menu.accessibility_label(lang.text("Add view", "Legg til visning"));
    VIEW_KINDS.iter().fold(menu, |menu, &(en, nb, kind)| {
        let this = this.clone();
        let taken = taken.to_vec();
        let label = lang.text(en, nb);
        menu.item(
            PopupMenuItem::new(label)
                .icon(view_icon(Some(kind)))
                .on_click(move |_, window, cx| {
                    this.update(cx, |view, cx| {
                        let name = free_name(label, &taken);
                        if view.edit_spec(cx, |doc, cx| doc.add_base_view(&name, kind, window, cx))
                        {
                            view.select_view(taken.len(), cx);
                        }
                    });
                }),
        )
    })
}

/// Properties, each with the ways to compare it. A comparison that needs a
/// value asks for it.
pub(super) fn filter_menu(
    menu: PopupMenu,
    this: &Entity<BaseView>,
    view_ix: usize,
    columns: &[String],
    lang: Language,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let mut menu = menu.scrollable(true).max_h(px(MENU_HEIGHT));
    for (heading, columns) in column_groups(columns, lang) {
        if columns.is_empty() {
            continue;
        }
        menu = menu.item(PopupMenuItem::label(heading));
        for column in columns {
            let name = prop_label(column, lang);
            let this = this.clone();
            let column = column.clone();
            menu = menu.submenu(name.clone(), window, cx, move |menu, _, _| {
                FILTER_OPS.iter().fold(menu, |menu, &(op, en, nb)| {
                    let words = lang.text(en, nb);
                    let (this, column, name) = (this.clone(), column.clone(), name.clone());
                    menu.item(PopupMenuItem::new(words).on_click(move |_, window, cx| {
                        // An empty test needs no value. Write it now.
                        if op.ends_with("empty") {
                            this.update(cx, |view, cx| {
                                view.edit_spec(cx, |doc, cx| {
                                    doc.add_base_view_filter(view_ix, &column, op, "", window, cx)
                                });
                            });
                            return;
                        }
                        let column = column.clone();
                        ask(
                            &this,
                            Ask {
                                title: format!("{name} {words}").into(),
                                field: lang.text("Value", "Verdi"),
                                start: String::new(),
                                hint: None,
                                action: lang.text("Add filter", "Legg til filter"),
                            },
                            lang,
                            window,
                            move |view, text, window, cx| {
                                view.edit_spec(cx, |doc, cx| {
                                    doc.add_base_view_filter(view_ix, &column, op, text, window, cx)
                                });
                                Ok(())
                            },
                        );
                    }))
                })
            });
        }
    }
    menu
}

/// What the menu of a view tab needs to know about its view.
pub(super) struct ViewMenu {
    pub ix: usize,
    pub names: Vec<String>,
    pub kind: String,
    /// Every column a view can use.
    pub columns: Vec<String>,
    /// The columns this view shows.
    pub shown: Vec<String>,
    /// Whether this is the view on show. Only that view has its grouping
    /// and its sort worked out, so only it ticks its current choices.
    pub current: bool,
    pub group: Option<String>,
    pub sort: Option<(String, bool)>,
    /// The view's filters as they stand in the file.
    pub filters: Vec<String>,
    /// Whether the view has a `filters:` key at all, readable or not.
    pub filtered: bool,
}

impl ViewMenu {
    pub(super) fn build(
        &self,
        menu: PopupMenu,
        this: &Entity<BaseView>,
        lang: Language,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let ix = self.ix;
        let name = self.names.get(ix).cloned().unwrap_or_default();
        // A submenu whose rows each write one key of the view.
        let key_menu = |menu: PopupMenu,
                        (icon, label): (IconName, &'static str),
                        key: &'static str,
                        rows: Vec<Row>,
                        window: &mut Window,
                        cx: &mut Context<PopupMenu>| {
            let this = this.clone();
            menu.submenu_with_icon(
                Some(Icon::new(icon)),
                label,
                window,
                cx,
                move |menu, _, _| {
                    choices(menu, &rows, &this, move |view, value, window, cx| {
                        view.set_view_key(ix, key, value, window, cx)
                    })
                },
            )
        };
        let with_none = |none: &'static str, chosen: bool, mut rows: Vec<Row>| {
            rows.insert(0, Row::Choice(none.into(), None, self.current && !chosen));
            rows
        };

        let menu = menu
            .accessibility_label(name.clone())
            .item(
                PopupMenuItem::new(lang.text("Rename view…", "Gi visningen nytt navn…"))
                    .icon(IconName::SquarePen)
                    .on_click({
                        let this = this.clone();
                        let name = name.clone();
                        move |_, window, _| {
                            ask(
                                &this,
                                Ask {
                                    title: lang
                                        .text("Rename view", "Gi visningen nytt navn")
                                        .into(),
                                    field: lang.text("Name", "Navn"),
                                    start: name.clone(),
                                    hint: None,
                                    action: lang.text("Rename", "Gi nytt navn"),
                                },
                                lang,
                                window,
                                move |view, text, window, cx| {
                                    if text.is_empty() {
                                        return Err(lang
                                            .text("Give the view a name.", "Gi visningen et navn.")
                                            .into());
                                    }
                                    view.edit_spec(cx, |doc, cx| {
                                        doc.rename_base_view(ix, text, window, cx)
                                    });
                                    Ok(())
                                },
                            );
                        }
                    }),
            )
            .item(
                PopupMenuItem::new(lang.text("Duplicate view", "Dupliser visning"))
                    .icon(IconName::Copy)
                    .on_click({
                        let this = this.clone();
                        let names = self.names.clone();
                        move |_, window, cx| {
                            let copy = match lang {
                                Language::English => format!("{name} copy"),
                                Language::Norwegian => format!("{name} kopi"),
                            };
                            let copy = free_name(&copy, &names);
                            this.update(cx, |view, cx| {
                                // The copy lands right after its source.
                                if view.edit_spec(cx, |doc, cx| {
                                    doc.duplicate_base_view(ix, &copy, window, cx)
                                }) {
                                    view.select_view(ix + 1, cx);
                                }
                            });
                        }
                    }),
            )
            .separator();

        let menu = key_menu(
            menu,
            (IconName::Group, lang.text("Group by", "Grupper etter")),
            "group_by",
            with_none(
                lang.text("No grouping", "Ingen gruppering"),
                self.group.is_some(),
                column_choices(&self.columns, lang, |column| {
                    let grouped = self
                        .group
                        .as_ref()
                        .is_some_and(|group| same_column(group, column));
                    (Some(column.clone()), grouped)
                }),
            ),
            window,
            cx,
        );
        // Choosing the property the view already sorts on turns it around.
        let sort = self.sort.clone();
        let menu = key_menu(
            menu,
            (IconName::ArrowDownAZ, lang.text("Sort by", "Sorter etter")),
            "sort",
            with_none(
                lang.text("No sorting", "Ingen sortering"),
                sort.is_some(),
                column_choices(&self.columns, lang, |column| match &sort {
                    Some((current, false)) if same_column(current, column) => {
                        (Some(format!("-{column}")), true)
                    }
                    Some((current, true)) if same_column(current, column) => {
                        (Some(column.clone()), true)
                    }
                    _ => (Some(column.clone()), false),
                }),
            ),
            window,
            cx,
        );
        let menu = {
            let this = this.clone();
            let shown = self.shown.clone();
            let columns: Vec<String> = self
                .columns
                .iter()
                .filter(|column| column.as_str() != "file.name")
                .cloned()
                .collect();
            let rows = column_choices(&columns, lang, |column| {
                (Some(column.clone()), shown_as(&shown, column).is_some())
            });
            menu.submenu_with_icon(
                Some(Icon::new(IconName::Table2)),
                lang.text("Columns", "Kolonner"),
                window,
                cx,
                move |menu, _, _| {
                    let shown = shown.clone();
                    choices(menu, &rows, &this, move |view, column, window, cx| {
                        let Some(column) = column else {
                            return;
                        };
                        view.edit_spec(cx, |doc, cx| match shown_as(&shown, column) {
                            Some(written) => {
                                doc.remove_base_column(ix, written, &shown, window, cx)
                            }
                            None => doc.add_base_column(ix, column, window, cx),
                        });
                    })
                },
            )
        };
        let menu = if matches!(self.kind.as_str(), "calendar" | "timeline") {
            key_menu(
                menu,
                (IconName::Calendar, lang.text("Date from", "Dato fra")),
                "date",
                column_choices(&self.columns, lang, |column| (Some(column.clone()), false)),
                window,
                cx,
            )
        } else {
            menu
        };
        let menu = if matches!(self.kind.as_str(), "cards" | "gallery" | "kanban" | "board") {
            // "Automatic" clears the key, so cover, banner and image apply again.
            let mut pictures =
                column_choices(&self.columns, lang, |column| (Some(column.clone()), false));
            pictures.insert(
                0,
                Row::Choice(lang.text("Automatic", "Automatisk").into(), None, false),
            );
            let menu = key_menu(
                menu,
                (IconName::Image, lang.text("Picture from", "Bilde fra")),
                "image",
                pictures,
                window,
                cx,
            );
            let fit = |label: &'static str, value: Option<&str>| {
                Row::Choice(label.into(), value.map(str::to_string), false)
            };
            let menu = key_menu(
                menu,
                (
                    IconName::Images,
                    lang.text("Picture fit", "Bildetilpasning"),
                ),
                "imageFit",
                vec![
                    // Written out, so it also wins over an `image_fit:` line.
                    fit(lang.text("Fill the frame", "Fyll rammen"), Some("cover")),
                    fit(
                        lang.text("Show the whole picture", "Vis hele bildet"),
                        Some("contain"),
                    ),
                ],
                window,
                cx,
            );
            menu.item(
                PopupMenuItem::new(lang.text("Picture shape…", "Bildeform…"))
                    .icon(IconName::Image)
                    .on_click({
                        let this = this.clone();
                        move |_, window, _| {
                            ask(
                                &this,
                                Ask {
                                    title: lang.text("Picture shape", "Bildeform").into(),
                                    field: lang.text("Width to height", "Bredde til høyde"),
                                    start: String::new(),
                                    hint: Some(lang.text(
                                        "Write 16:9 or 1.5. Leave it empty for the usual shape.",
                                        "Skriv 16:9 eller 1.5. La feltet stå tomt for vanlig form.",
                                    )),
                                    action: lang.text("Save", "Lagre"),
                                },
                                lang,
                                window,
                                move |view, text, window, cx| {
                                    let ratio = match aspect_ratio(text) {
                                        Ok(ratio) => ratio,
                                        Err(()) => {
                                            return Err(lang
                                                .text(
                                                    "Write two numbers such as 16:9, or one such as 1.5.",
                                                    "Skriv to tall som 16:9, eller ett som 1.5.",
                                                )
                                                .into())
                                        }
                                    };
                                    view.set_view_key(
                                        ix,
                                        "imageAspectRatio",
                                        ratio.as_deref(),
                                        window,
                                        cx,
                                    );
                                    Ok(())
                                },
                            );
                        }
                    }),
            )
        } else {
            menu
        };

        let menu = menu.separator();
        let menu = {
            let this = this.clone();
            let columns = self.columns.clone();
            menu.submenu_with_icon(
                Some(Icon::new(IconName::Funnel)),
                lang.text("Filter by", "Filtrer etter"),
                window,
                cx,
                move |menu, window, cx| filter_menu(menu, &this, ix, &columns, lang, window, cx),
            )
        };
        let menu = if self.filters.is_empty() {
            menu
        } else {
            let this = this.clone();
            let rows: Vec<Row> = self
                .filters
                .iter()
                .enumerate()
                .map(|(term_ix, term)| {
                    Row::Choice(filter_phrase(term, lang), Some(term_ix.to_string()), false)
                })
                .collect();
            menu.submenu_with_icon(
                Some(Icon::new(IconName::FunnelX)),
                lang.text("Remove filter", "Fjern filter"),
                window,
                cx,
                move |menu, _, _| {
                    choices(menu, &rows, &this, move |view, term, window, cx| {
                        let Some(term_ix) = term.and_then(|term| term.parse().ok()) else {
                            return;
                        };
                        view.edit_spec(cx, |doc, cx| {
                            doc.remove_base_view_filter(ix, term_ix, window, cx)
                        });
                    })
                },
            )
        };
        let menu = if self.filtered {
            let this = this.clone();
            menu.item(
                PopupMenuItem::new(lang.text("Remove all filters", "Fjern alle filtre"))
                    .icon(IconName::FunnelX)
                    .on_click(move |_, window, cx| {
                        this.update(cx, |view, cx| {
                            view.set_view_key(ix, "filters", None, window, cx)
                        });
                    }),
            )
        } else {
            menu
        };
        let menu = menu.item(
            PopupMenuItem::new(lang.text("Row limit…", "Radgrense…"))
                .icon(IconName::ArrowDownWideNarrow)
                .on_click({
                    let this = this.clone();
                    move |_, window, _| {
                        ask(
                            &this,
                            Ask {
                                title: lang.text("Row limit", "Radgrense").into(),
                                field: lang.text("Rows", "Rader"),
                                start: String::new(),
                                hint: Some(lang.text(
                                    "Leave it empty to show every row.",
                                    "La feltet stå tomt for å vise alle radene.",
                                )),
                                action: lang.text("Save", "Lagre"),
                            },
                            lang,
                            window,
                            move |view, text, window, cx| {
                                if !text.is_empty() && text.parse::<usize>().is_err() {
                                    return Err(lang
                                        .text("Write a whole number.", "Skriv et heltall.")
                                        .into());
                                }
                                let limit = (!text.is_empty()).then_some(text);
                                view.set_view_key(ix, "limit", limit, window, cx);
                                Ok(())
                            },
                        );
                    }
                }),
        );
        if self.names.len() < 2 {
            return menu;
        }
        let this = this.clone();
        menu.separator().item(
            PopupMenuItem::new(lang.text("Delete view", "Slett visning"))
                .icon(IconName::Delete)
                .on_click(move |_, window, cx| {
                    this.update(cx, |view, cx| {
                        if !view.edit_spec(cx, |doc, cx| doc.remove_base_view(ix, window, cx)) {
                            return;
                        }
                        // Keep the selection on a view that is still there.
                        if ix < view.view_ix {
                            view.view_ix -= 1;
                        } else if ix == view.view_ix {
                            view.view_ix = ix.saturating_sub(1);
                        }
                    });
                }),
        )
    }
}

/// Whether a column the file writes is this property: as it is, or behind
/// `note.`.
fn same_column(written: &str, column: &str) -> bool {
    written == column || written.strip_prefix("note.") == Some(column)
}

/// How a view writes a property it shows.
fn shown_as<'a>(shown: &'a [String], column: &str) -> Option<&'a String> {
    shown.iter().find(|written| same_column(written, column))
}

/// `16:9` or `1.5` as the width over the height. Empty text clears it.
fn aspect_ratio(text: &str) -> Result<Option<String>, ()> {
    if text.is_empty() {
        return Ok(None);
    }
    let mut parts = text.split(':').map(|part| part.trim().parse::<f32>());
    let ratio = match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(width)), Some(Ok(height)), None) => width / height,
        (Some(Ok(ratio)), None, None) => ratio,
        _ => return Err(()),
    };
    if ratio.is_finite() && ratio > 0. {
        Ok(Some(format!("{ratio:.2}")))
    } else {
        Err(())
    }
}

/// What the menu of a column heading needs to know about its column.
pub(super) struct ColumnMenu {
    pub ix: usize,
    /// The column as the file writes it, such as `status` or `file.mtime`.
    pub column: String,
    /// The heading the file gives it, which a saved sort is kept under.
    pub header: String,
    /// The heading on screen, which may be this app's word for a file field.
    pub heading: String,
    pub writable: bool,
    /// Columns that are not on show.
    pub available: Vec<String>,
    /// The source of the formula behind a `formula.` column.
    pub formula: Option<String>,
    /// The summary under this column, if it has one.
    pub summary: Option<String>,
}

impl ColumnMenu {
    pub(super) fn build(
        &self,
        menu: PopupMenu,
        this: &Entity<BaseView>,
        lang: Language,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let ix = self.ix;
        let shown = prop_label(&self.column, lang);
        let sort = |label: &'static str, icon: IconName, descending: bool| {
            let this = this.clone();
            let header = self.header.clone();
            PopupMenuItem::new(label)
                .icon(icon)
                .on_click(move |_, _, cx| {
                    this.update(cx, |view, cx| {
                        view.apply_header_sort(ix, Some(descending), header.clone(), cx)
                    });
                })
        };
        let menu = menu
            .accessibility_label(self.heading.clone())
            .item(sort(
                lang.text("Sort ascending", "Sorter stigende"),
                IconName::ArrowDownAZ,
                false,
            ))
            .item(sort(
                lang.text("Sort descending", "Sorter synkende"),
                IconName::ArrowDownWideNarrow,
                true,
            ));
        if !self.writable {
            return menu;
        }
        // The heading is kept at the root of the file, so it also applies to
        // the name column.
        let menu = menu.item(
            PopupMenuItem::new(lang.text("Rename column…", "Gi kolonnen nytt navn…"))
                .icon(IconName::SquarePen)
                .on_click({
                    let this = this.clone();
                    let column = self.column.clone();
                    let heading = self.heading.clone();
                    move |_, window, _| {
                        let (column, unchanged) = (column.clone(), heading.clone());
                        ask(
                            &this,
                            Ask {
                                title: lang.text("Rename column", "Gi kolonnen nytt navn").into(),
                                field: lang.text("Heading", "Overskrift"),
                                start: heading.clone(),
                                hint: Some(lang.text(
                                    "Leave it empty to use the property's own name.",
                                    "La feltet stå tomt for å bruke egenskapens eget navn.",
                                )),
                                action: lang.text("Rename", "Gi nytt navn"),
                            },
                            lang,
                            window,
                            move |view, text, window, cx| {
                                // Nothing typed: the file keeps what it says,
                                // and a file field keeps following the language.
                                if text == unchanged {
                                    return Ok(());
                                }
                                let heading = (!text.is_empty()).then_some(text);
                                view.edit_spec(cx, |doc, cx| {
                                    doc.set_base_display_name(&column, heading, window, cx)
                                });
                                Ok(())
                            },
                        );
                    }
                }),
        );
        if self.column == "file.name" {
            return menu;
        }
        let insert = |menu: PopupMenu,
                      label: &'static str,
                      after: bool,
                      window: &mut Window,
                      cx: &mut Context<PopupMenu>| {
            let this = this.clone();
            let anchor = self.column.clone();
            let rows = column_choices(&self.available, lang, |column| {
                (Some(column.clone()), false)
            });
            menu.submenu_with_icon(
                Some(Icon::new(IconName::Plus)),
                label,
                window,
                cx,
                move |menu, _, _| {
                    let anchor = anchor.clone();
                    choices(menu, &rows, &this, move |view, column, window, cx| {
                        let (Some(column), view_ix) = (column, view.view_ix) else {
                            return;
                        };
                        view.edit_spec(cx, |doc, cx| {
                            doc.insert_base_column(view_ix, column, &anchor, after, window, cx)
                        });
                    })
                },
            )
        };
        let menu = menu.separator();
        let menu = insert(
            menu,
            lang.text("Insert column to the left", "Sett inn kolonne til venstre"),
            false,
            window,
            cx,
        );
        let menu = insert(
            menu,
            lang.text("Insert column to the right", "Sett inn kolonne til høyre"),
            true,
            window,
            cx,
        );
        let menu = {
            let this = this.clone();
            let column = self.column.clone();
            let current = self.summary.clone();
            let mut rows = vec![Row::Choice(
                lang.text("No summary", "Ingen oppsummering").into(),
                None,
                current.is_none(),
            )];
            rows.extend(SUMMARIES.iter().map(|&(value, en, nb)| {
                Row::Choice(
                    lang.text(en, nb).into(),
                    Some(value.to_string()),
                    current
                        .as_deref()
                        .is_some_and(|current| current.eq_ignore_ascii_case(value)),
                )
            }));
            menu.submenu_with_icon(
                Some(Icon::new(IconName::Sigma)),
                lang.text("Summarise", "Oppsummer"),
                window,
                cx,
                move |menu, _, _| {
                    let column = column.clone();
                    choices(menu, &rows, &this, move |view, summary, window, cx| {
                        let view_ix = view.view_ix;
                        view.edit_spec(cx, |doc, cx| {
                            doc.set_base_view_map_entry(
                                view_ix,
                                "summaries",
                                &column,
                                summary,
                                window,
                                cx,
                            )
                        });
                    })
                },
            )
        };
        let menu = match (self.column.strip_prefix("formula."), &self.formula) {
            (Some(formula), source) => {
                let this = this.clone();
                let formula = formula.to_string();
                let source = source.clone().unwrap_or_default();
                menu.item(
                    PopupMenuItem::new(lang.text("Edit formula…", "Rediger formel…"))
                        .icon(IconName::SquareFunction)
                        .on_click(move |_, window, _| {
                            let formula = formula.clone();
                            ask(
                                &this,
                                Ask {
                                    title: format!("{} {formula}", lang.text("Formula", "Formel"))
                                        .into(),
                                    field: lang.text("Expression", "Uttrykk"),
                                    start: source.clone(),
                                    hint: Some(lang.text(
                                        "Leave it empty to delete the formula. Functions: if(test, then, else), round, floor, ceil, abs, sum, avg, min, max, count, today(), now(), date, dateAdd, format, link. Text has .contains(), .lower(), .upper(), .replace() and .split(). A list has .contains(), .join(), .slice(), .sort() and .unique().",
                                        "La feltet stå tomt for å slette formelen. Funksjoner: if(test, så, ellers), round, floor, ceil, abs, sum, avg, min, max, count, today(), now(), date, dateAdd, format, link. Tekst har .contains(), .lower(), .upper(), .replace() og .split(). En liste har .contains(), .join(), .slice(), .sort() og .unique().",
                                    )),
                                    action: lang.text("Save", "Lagre"),
                                },
                                lang,
                                window,
                                move |view, text, window, cx| {
                                    let expression = (!text.is_empty()).then_some(text);
                                    view.edit_spec(cx, |doc, cx| {
                                        doc.set_base_formula(&formula, expression, window, cx)
                                    });
                                    Ok(())
                                },
                            );
                        }),
                )
            }
            _ => menu,
        };
        let menu = menu.item(
            PopupMenuItem::new(lang.text("Column width…", "Kolonnebredde…"))
                .icon(IconName::MoveHorizontal)
                .on_click({
                    let this = this.clone();
                    let column = self.column.clone();
                    let shown = shown.clone();
                    move |_, window, _| {
                        let column = column.clone();
                        ask(
                            &this,
                            Ask {
                                title: format!("{} {shown}", lang.text("Width of", "Bredde på"))
                                    .into(),
                                field: lang.text("Points", "Punkter"),
                                start: String::new(),
                                hint: Some(lang.text(
                                    "Leave it empty for the usual width.",
                                    "La feltet stå tomt for vanlig bredde.",
                                )),
                                action: lang.text("Save", "Lagre"),
                            },
                            lang,
                            window,
                            move |view, text, window, cx| {
                                if !text.is_empty() && text.parse::<f64>().is_err() {
                                    return Err(lang
                                        .text("Write a number.", "Skriv et tall.")
                                        .into());
                                }
                                let width = (!text.is_empty()).then_some(text);
                                let view_ix = view.view_ix;
                                view.edit_spec(cx, |doc, cx| {
                                    doc.set_base_view_map_entry(
                                        view_ix,
                                        "columnSize",
                                        &column,
                                        width,
                                        window,
                                        cx,
                                    )
                                });
                                Ok(())
                            },
                        );
                    }
                }),
        );
        let this = this.clone();
        let column = self.column.clone();
        menu.item(
            PopupMenuItem::new(lang.text("Hide column", "Skjul kolonne"))
                .icon(IconName::EyeOff)
                .on_click(move |_, window, cx| {
                    this.update(cx, |view, cx| {
                        let columns = view.computed(cx).columns.clone();
                        let view_ix = view.view_ix;
                        view.edit_spec(cx, |doc, cx| {
                            doc.remove_base_column(view_ix, &column, &columns, window, cx)
                        });
                    });
                }),
        )
    }
}

/// The columns that are not on show, and a formula to write.
pub(super) fn add_column_menu(
    menu: PopupMenu,
    this: &Entity<BaseView>,
    available: &[String],
    lang: Language,
) -> PopupMenu {
    let rows = column_choices(available, lang, |column| (Some(column.clone()), false));
    let menu = menu
        .accessibility_label(lang.text("Add column", "Legg til kolonne"))
        .item(
            PopupMenuItem::new(lang.text("New formula…", "Ny formel…"))
                .icon(IconName::SquareFunction)
                .on_click({
                    let this = this.clone();
                    move |_, window, _| new_formula(&this, lang, window)
                }),
        )
        .separator();
    choices(menu, &rows, this, |view, column, window, cx| {
        let (Some(column), view_ix) = (column, view.view_ix) else {
            return;
        };
        if view.edit_spec(cx, |doc, cx| {
            doc.add_base_column(view_ix, column, window, cx)
        }) {
            view.show_last_column();
        }
    })
}

/// Name a formula and write it in one prompt, then show it as a column.
fn new_formula(this: &Entity<BaseView>, lang: Language, window: &mut Window) {
    let this = this.clone();
    window.on_next_frame(move |window, cx| {
        let (name, expression) = {
            let view = this.read(cx);
            (view.rename_input.clone(), view.formula_input.clone())
        };
        for input in [&name, &expression] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        Prompt {
            title: lang.text("New formula", "Ny formel").into(),
            fields: vec![
                (lang.text("Name", "Navn"), name.clone()),
                (lang.text("Expression", "Uttrykk"), expression.clone()),
            ],
            hint: Some(lang.text(
                "An expression uses properties, such as price * 2. Functions: if(test, then, else), round, floor, ceil, abs, sum, avg, min, max, count, today(), now(), date, dateAdd, format, link. Text has .contains(), .lower(), .upper(), .replace() and .split(). A list has .contains(), .join(), .slice(), .sort() and .unique().",
                "Et uttrykk bruker egenskaper, for eksempel pris * 2. Funksjoner: if(test, så, ellers), round, floor, ceil, abs, sum, avg, min, max, count, today(), now(), date, dateAdd, format, link. Tekst har .contains(), .lower(), .upper(), .replace() og .split(). En liste har .contains(), .join(), .slice(), .sort() og .unique().",
            )),
            action: lang.text("Add column", "Legg til kolonne"),
            language: lang,
        }
        .open(window, cx, move |window, cx| {
            let name = name.read(cx).value().trim().to_string();
            let expression = expression.read(cx).value().trim().to_string();
            let named = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '-');
            if !named {
                return Err(lang
                    .text(
                        "Name it with letters, digits, - or _.",
                        "Bruk bokstaver, tall, - eller _ i navnet.",
                    )
                    .into());
            }
            if expression.is_empty() {
                return Err(lang
                    .text("Write the expression.", "Skriv uttrykket.")
                    .into());
            }
            this.update(cx, |view, cx| {
                let view_ix = view.view_ix;
                if view.edit_spec(cx, |doc, cx| {
                    doc.set_base_formula(&name, Some(&expression), window, cx);
                    doc.add_base_column(view_ix, &format!("formula.{name}"), window, cx)
                }) {
                    view.show_last_column();
                }
            });
            Ok(())
        });
    });
}

#[cfg(test)]
mod tests {
    use super::{
        aspect_ratio, column_groups, filter_phrase, free_name, prop_label, shown_as, summary_label,
    };
    use crate::settings::Language;

    #[test]
    fn columns_read_as_words_in_both_languages() {
        assert_eq!(prop_label("file.mtime", Language::English), "Modified");
        assert_eq!(prop_label("file.mtime", Language::Norwegian), "Endret");
        assert_eq!(prop_label("file.name", Language::Norwegian), "Navn");
        assert_eq!(prop_label("note.status", Language::English), "status");
        assert_eq!(prop_label("formula.total", Language::English), "total");
        assert_eq!(prop_label("Due date", Language::Norwegian), "Due date");
    }

    #[test]
    fn column_lists_put_own_properties_before_file_fields_and_formulas() {
        let columns: Vec<String> = [
            "file.mtime",
            "formula.total",
            "status",
            "file.name",
            "due",
            "file.unknown",
        ]
        .map(String::from)
        .to_vec();
        let groups = column_groups(&columns, Language::English);
        assert_eq!(groups[0].0, "Properties");
        assert_eq!(groups[0].1, ["status", "due"]);
        assert_eq!(groups[1].1, ["file.name", "file.mtime", "file.unknown"]);
        assert_eq!(groups[2].1, ["formula.total"]);
    }

    #[test]
    fn filters_this_app_writes_read_as_sentences() {
        let en = |term| filter_phrase(term, Language::English);
        assert_eq!(en(r#"status == "Done""#), "status is Done");
        assert_eq!(en("priority >= 2"), "priority is at least 2");
        assert_eq!(en("priority > 2"), "priority is more than 2");
        assert_eq!(en(r#"tags.contains("coast")"#), "tags contains coast");
        assert_eq!(
            en(r#"!tags.contains("coast")"#),
            "tags does not contain coast"
        );
        assert_eq!(en("due.isEmpty()"), "due is empty");
        assert_eq!(en("!due.isEmpty()"), "due is not empty");
        assert_eq!(
            en(r#"file.folder != "templates""#),
            "Folder is not templates"
        );
        assert_eq!(
            filter_phrase(r#"or status != "Done""#, Language::Norwegian),
            "eller status er ikke Done"
        );
    }

    #[test]
    fn other_filters_stay_as_written() {
        for term in [
            r#"file.hasTag("coast")"#,
            "price * 2 > 10 && done",
            r#"!(status == "Done")"#,
            "a - b == 3",
            r#"tags.contains("a") && tags.contains("b")"#,
            r#"tags.contains("a").isEmpty()"#,
            r#"due == date("2026-12-18")"#,
            r#"status == "Done" || done"#,
        ] {
            assert_eq!(filter_phrase(term, Language::English), term);
        }
        assert_eq!(
            filter_phrase(r#"not file.hasTag("x")"#, Language::English),
            r#"not file.hasTag("x")"#
        );
    }

    #[test]
    fn a_shown_property_is_found_with_or_without_its_prefix() {
        let shown = ["file.name".to_string(), "note.status".to_string()];
        assert_eq!(shown_as(&shown, "status"), Some(&shown[1]));
        assert_eq!(shown_as(&shown, "file.name"), Some(&shown[0]));
        assert_eq!(shown_as(&shown, "due"), None);
    }

    #[test]
    fn summaries_are_named_in_both_languages_and_custom_ones_keep_their_name() {
        assert_eq!(
            summary_label("average", Language::Norwegian),
            "Gjennomsnitt"
        );
        assert_eq!(summary_label("Sum", Language::English), "Sum");
        assert_eq!(summary_label("weighted", Language::Norwegian), "weighted");
    }

    #[test]
    fn new_names_take_the_first_free_number() {
        let taken = ["Table".to_string(), "Table 2".to_string()];
        assert_eq!(free_name("Table", &taken), "Table 3");
        assert_eq!(free_name("Cards", &taken), "Cards");
    }

    #[test]
    fn picture_shapes_accept_a_ratio_or_a_number() {
        assert_eq!(aspect_ratio(""), Ok(None));
        assert_eq!(aspect_ratio("16:9"), Ok(Some("1.78".into())));
        assert_eq!(aspect_ratio("1.5"), Ok(Some("1.50".into())));
        for refused in ["wide", "16:0", "0", "1:2:3", "-2"] {
            assert_eq!(aspect_ratio(refused), Err(()), "{refused}");
        }
    }

    #[gpui_kit::test]
    fn a_menu_never_deletes_a_view_it_was_not_opened_on(cx: &mut gpui_kit::TestAppContext) {
        use super::super::BaseView;
        use gpui_kit::AppContext as _;
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let file = root.join("Boats.base");
        std::fs::write(
            &file,
            "views:\n  - type: table\n    name: A\n  - type: table\n    name: B\n",
        )
        .unwrap();
        crate::headless::start(&crate::settings::Settings::default(), cx);
        let record = crate::headless::open_note(&root, "Boats.base", cx);
        let workspace = record.workspace.upgrade().unwrap();
        let doc = workspace.read_with(cx, |ws, _| ws.active_doc().unwrap().clone());
        let now = "views:\n  - type: table\n    name: New\n  - type: table\n    name: A\n  - type: table\n    name: B\n";
        cx.update_window(record.window, |_, window, cx| {
            let vault = cx.new(|cx| crate::vault::Vault::new(cx));
            let view = cx.new(|cx| {
                BaseView::new(
                    doc.clone(),
                    vault,
                    workspace.downgrade(),
                    0,
                    Vec::new(),
                    window,
                    cx,
                )
            });
            view.update(cx, |view, cx| view.menu_opened(cx));
            std::fs::write(&file, now).unwrap();
            doc.update(cx, |doc, cx| {
                doc.invalidate_disk_stamp();
                doc.check_external(window, cx);
            });
            view.update(cx, |view, cx| {
                assert!(!view.edit_spec(cx, |doc, cx| doc.remove_base_view(0, window, cx)));
            });
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            doc.read_with(cx, |doc, cx| doc.editor.read(cx).value().to_string()),
            now
        );
    }
}
