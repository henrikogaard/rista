//! Editor completion: `/` at the start of a line opens markdown block
//! templates — rich , plain markdown out. `[[` / `![[` anywhere
//! completes vault notes (and vault images for embeds).

use gpui_kit::component::input::{CompletionProvider, Rope, RopeExt};
use gpui_kit::{App, Entity, Task, Window};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    Range, TextEdit,
};

use crate::settings::Language;
use crate::vault::Vault;

struct SlashItem {
    label: &'static str,
    norwegian: &'static str,
    /// What the block is, in words: English, then Norwegian.
    about: (&'static str, &'static str),
    keywords: &'static str,
    text: &'static str,
}

const ITEMS: &[SlashItem] = &[
    SlashItem {
        label: "Heading 1",
        norwegian: "Overskrift 1",
        about: ("Large section title", "Stor overskrift"),
        keywords: "h1 title",
        text: "# ",
    },
    SlashItem {
        label: "Heading 2",
        norwegian: "Overskrift 2",
        about: ("Medium section title", "Mellomstor overskrift"),
        keywords: "h2 section",
        text: "## ",
    },
    SlashItem {
        label: "Heading 3",
        norwegian: "Overskrift 3",
        about: ("Small section title", "Liten overskrift"),
        keywords: "h3 subsection",
        text: "### ",
    },
    SlashItem {
        label: "Bulleted list",
        norwegian: "Punktliste",
        about: ("A simple list", "En enkel liste"),
        keywords: "ul unordered",
        text: "- ",
    },
    SlashItem {
        label: "Numbered list",
        norwegian: "Nummerert liste",
        about: ("A list in order", "En liste i rekkefølge"),
        keywords: "ol ordered",
        text: "1. ",
    },
    SlashItem {
        label: "To-do",
        norwegian: "Oppgave",
        about: ("A task with a checkbox", "En oppgave med avkrysning"),
        keywords: "task checkbox check",
        text: "- [ ] ",
    },
    SlashItem {
        label: "Quote",
        norwegian: "Sitat",
        about: ("A quoted passage", "Et sitat"),
        keywords: "blockquote",
        text: "> ",
    },
    SlashItem {
        label: "Callout",
        norwegian: "Merknad",
        about: ("A highlighted note", "En fremhevet merknad"),
        keywords: "note warning tip",
        text: "> [!note] Title\n> ",
    },
    SlashItem {
        label: "Divider",
        norwegian: "Skillelinje",
        about: ("A line between sections", "En linje mellom avsnitt"),
        keywords: "hr rule line",
        text: "---\n",
    },
    SlashItem {
        label: "Code block",
        norwegian: "Kodeblokk",
        about: ("Code with colours", "Kode med farger"),
        keywords: "fence pre",
        text: "```\n\n```\n",
    },
    SlashItem {
        label: "Table",
        norwegian: "Tabell",
        about: ("Rows and columns", "Rader og kolonner"),
        keywords: "grid columns",
        text: "| Column 1 | Column 2 |\n| --- | --- |\n|  |  |\n",
    },
    SlashItem {
        label: "Image",
        norwegian: "Bilde",
        about: ("A picture from the vault", "Et bilde fra hvelvet"),
        keywords: "picture photo embed",
        text: "![[]]",
    },
    SlashItem {
        label: "Wiki link",
        norwegian: "Wikilenke",
        about: ("A link to another note", "En lenke til et annet notat"),
        keywords: "link internal",
        text: "[[]]",
    },
    SlashItem {
        label: "Math block",
        norwegian: "Formelblokk",
        about: ("A formula in LaTeX", "En formel i LaTeX"),
        keywords: "latex equation tex",
        text: "$$\n\n$$\n",
    },
    SlashItem {
        label: "Base",
        norwegian: "Database",
        about: ("A database view of notes", "En databasevisning av notater"),
        keywords: "database query table cards",
        text: "```base\nfilters:\n  and:\n    - 'file.ext == \"md\"'\nviews:\n  - type: table\n    name: Table\n```\n",
    },
];

/// Completion provider installed on every document editor. The menu opens on
/// `/` (block templates, only when the line so far is exactly `/query`) and
/// on `[[` / `![[` (note/image links resolved against the live vault).
pub struct VaultCompletions {
    vault: Option<Entity<Vault>>,
    path: std::rc::Rc<std::cell::RefCell<std::path::PathBuf>>,
    /// The note's title, for `{{title}}` in template items.
    title: std::rc::Rc<std::cell::RefCell<String>>,
}

impl VaultCompletions {
    pub fn new(
        vault: Option<Entity<Vault>>,
        title: std::rc::Rc<std::cell::RefCell<String>>,
        path: std::rc::Rc<std::cell::RefCell<std::path::PathBuf>>,
    ) -> Self {
        Self { vault, title, path }
    }
}

impl CompletionProvider for VaultCompletions {
    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        // `completions` decides for real — be permissive here so the query
        // keeps updating as the user types `/word` or `[[wor`. `[` is
        // allowed so a batched insert like `[[s` still triggers.
        new_text.chars().all(|c| {
            c.is_alphanumeric()
                || matches!(c, '-' | '_' | ' ' | '/' | '[' | '!' | '.' | '#' | '^' | ':')
        })
    }

    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _trigger: CompletionContext,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<CompletionResponse>> {
        let language = cx
            .global::<crate::windows::WindowManager>()
            .settings
            .language;
        if let Some(resp) = wiki_items(text, offset, self.vault.as_ref(), &self.path, language, cx)
        {
            return Task::ready(Ok(resp));
        }
        if let Some(resp) = tag_items(text, offset, self.vault.as_ref(), language, cx) {
            return Task::ready(Ok(resp));
        }
        if let Some(resp) = highlight_color_items(text, offset) {
            return Task::ready(Ok(resp));
        }
        if let Some(resp) = emoji_items(text, offset) {
            return Task::ready(Ok(resp));
        }
        let templates = || {
            let Some(vault) = self.vault.as_ref() else {
                return Vec::new();
            };
            let vault = vault.read(cx);
            let Some(root) = vault.root.as_ref() else {
                return Vec::new();
            };
            let title = self.title.borrow();
            let now = chrono::Local::now().naive_local();
            crate::app::template_files(root, &vault.templates_dir)
                .into_iter()
                .filter_map(|path| {
                    let name = path.file_stem()?.to_string_lossy().to_string();
                    let text = crate::app::template_snippet(root, &path, &title, now)?;
                    Some((name, text))
                })
                .collect()
        };
        Task::ready(Ok(slash_items(text, offset, language, templates)))
    }
}

/// Order the rows and mark what the query matched.
///
/// gpui-component 0.7.1 lists the rows as given, and paints the first
/// `filter_text.len()` bytes of each label as the match. Left unset it
/// paints the length of everything typed since the trigger, `[[` included,
/// so every row would start with two coloured letters before any query.
fn finish(mut items: Vec<CompletionItem>, query: &str) -> CompletionResponse {
    if items.iter().any(|item| item.sort_text.is_some()) {
        items.sort_by(|a, b| a.sort_text.cmp(&b.sort_text));
    }
    for item in &mut items {
        if item.filter_text.is_none() {
            item.filter_text = Some(matched_prefix(&item.label, query).to_owned());
        }
        // The menu gives a row with a detail more height than one without.
        // An empty detail keeps every row the same height.
        item.detail.get_or_insert_with(|| BLANK.to_owned());
    }
    CompletionResponse::Array(items)
}

/// A detail that shows nothing: a no-break space, which the menu still lays out.
const BLANK: &str = "\u{a0}";

/// The start of `label` that `query` spells, ignoring case. Empty when the
/// query matched somewhere else: the menu can only mark a prefix.
fn matched_prefix<'a>(label: &'a str, query: &str) -> &'a str {
    let mut end = 0;
    let mut chars = label.char_indices();
    for wanted in query.chars() {
        match chars.next() {
            Some((ix, ch)) if ch.to_lowercase().eq(wanted.to_lowercase()) => {
                end = ix + ch.len_utf8();
            }
            _ => return "",
        }
    }
    &label[..end]
}

/// `[[query` / `![[query` completions against the live vault index.
/// Notes insert as `[[stem]]` (or `[[dir/stem]]` when the stem isn't
/// unique); images insert their basename, matching how `preprocess`
/// resolves them vault-wide.
fn wiki_items(
    text: &Rope,
    offset: usize,
    vault: Option<&Entity<Vault>>,
    source_path: &std::rc::Rc<std::cell::RefCell<std::path::PathBuf>>,
    language: Language,
    cx: &mut App,
) -> Option<CompletionResponse> {
    let vault = vault?;
    let point = text.offset_to_point(offset);
    let line = text.slice_line(point.row).to_string();
    let line_start = text.line_start_offset(point.row);
    let prefix = line.get(..point.column.min(line.len())).unwrap_or_default();

    // Rightmost `[[` before the cursor; `![[` is `[[` preceded by `!`
    // (the `!` stays outside the replaced range either way).
    let brackets = prefix.rfind("[[").map(|i| i + 2)?;
    let query = &prefix[brackets..];
    // Inside a closed link, or the opener is really a single `[` (rfind
    // can't see a second `[` — `[[[` still counts).
    if query.contains(']') || prefix[..brackets - 2].ends_with('[') {
        return None;
    }
    let embed = prefix[..brackets - 2].ends_with('!');
    let q = query.to_lowercase();

    // Swallow a `]]` the user already typed so `[[a]]` doesn't become
    // `[[note]]]]`.
    let suffix = line.get(point.column.min(line.len())..).unwrap_or_default();
    let extra = if suffix.starts_with("]]") { 2 } else { 0 };

    let range = Range {
        start: text.offset_to_position(line_start + brackets),
        end: text.offset_to_position(offset + extra),
    };

    let vault = vault.read(cx);
    let source_path = source_path.borrow().clone();

    // `[[note#…` — heading anchors. The note part resolves the same way
    // the link itself does; an empty part (`[[#`) completes headings in
    // the note being edited, matching the reference editor.
    if let Some(hash) = query.find('#') {
        let note_part = &query[..hash];
        let head_q = query[hash + 1..].to_lowercase();
        let src = if note_part.is_empty() {
            Some(text.to_string())
        } else {
            vault
                .resolve_wikilink_from(note_part, &source_path)
                .and_then(|note| std::fs::read_to_string(note).ok())
        };
        let mut items: Vec<CompletionItem> = Vec::new();
        // Where the row points, in words: "Heading in this note".
        let place = |en: &'static str, nb: &'static str| {
            if note_part.is_empty() {
                language.pick(
                    format!("{en} in this note"),
                    format!("{nb} i dette notatet"),
                )
            } else {
                language.pick(
                    format!("{en} in {note_part}"),
                    format!("{nb} i {note_part}"),
                )
            }
        };
        let mut matched = head_q.clone();
        if let Some(src) = src {
            if let Some(bid_q) = head_q.strip_prefix('^') {
                // `[[note#^…` — block-id anchors: lines carrying a
                // trailing ` ^id` marker (or a lone `^id` line), same
                // convention `slice_section` resolves.
                let bid_q = bid_q.to_lowercase();
                matched = bid_q.clone();
                let mut in_fence = false;
                for (ix, line) in src.lines().enumerate() {
                    let t = line.trim_end();
                    if t.starts_with("```") || t.starts_with("~~~") {
                        in_fence = !in_fence;
                        continue;
                    }
                    if in_fence {
                        continue;
                    }
                    let Some(pos) = t.rfind('^') else {
                        continue;
                    };
                    let id = &t[pos + 1..];
                    if id.is_empty()
                        || !id
                            .chars()
                            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
                        || !(pos == 0 || t.as_bytes()[pos - 1] == b' ')
                    {
                        continue;
                    }
                    if !bid_q.is_empty() && !id.to_lowercase().contains(&bid_q) {
                        continue;
                    }
                    let label = format!("^{id}");
                    items.push(CompletionItem {
                        // The label carries the caret, which the query for
                        // the other rows here does not.
                        filter_text: Some(matched_prefix(&label, &head_q).to_owned()),
                        label,
                        detail: Some(place("Block", "Blokk")),
                        kind: Some(CompletionItemKind::REFERENCE),
                        sort_text: Some(format!("{:08}", ix)),
                        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                            range,
                            new_text: format!("{note_part}#^{id}]]"),
                        })),
                        ..Default::default()
                    });
                }
                // Blocks without an id yet: link a content-derived id; the
                // next save writes it into the target (Workspace::
                // add_linked_block_ids).
                for (ix, block) in crate::document::block_candidates(&src)
                    .into_iter()
                    .filter(|b| b.id.is_none())
                    .enumerate()
                {
                    if !bid_q.is_empty() && !block.first_line.to_lowercase().contains(&bid_q) {
                        continue;
                    }
                    let id = block.hash_id;
                    let label: String = block.first_line.chars().take(60).collect();
                    items.push(CompletionItem {
                        label,
                        detail: Some(
                            language
                                .text("Gives the block an id", "Gir blokken en ID")
                                .to_owned(),
                        ),
                        kind: Some(CompletionItemKind::REFERENCE),
                        sort_text: Some(format!("z{:08}", ix)),
                        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                            range,
                            new_text: format!("{note_part}#^{id}]]"),
                        })),
                        ..Default::default()
                    });
                }
            } else {
                let mut in_fence = false;
                for (ix, line) in src.lines().enumerate() {
                    let t = line.trim_start();
                    if t.starts_with("```") || t.starts_with("~~~") {
                        in_fence = !in_fence;
                        continue;
                    }
                    if in_fence || !t.starts_with('#') {
                        continue;
                    }
                    let marks = t.chars().take_while(|c| *c == '#').count();
                    if marks > 6 {
                        continue;
                    }
                    let heading = t[marks..].trim_start();
                    if heading.is_empty()
                        || (!head_q.is_empty() && !heading.to_lowercase().contains(&head_q))
                    {
                        continue;
                    }
                    items.push(CompletionItem {
                        label: heading.to_string(),
                        detail: Some(place("Heading", "Overskrift")),
                        kind: Some(CompletionItemKind::REFERENCE),
                        sort_text: Some(format!("{:08}", ix)),
                        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                            range,
                            new_text: format!("{note_part}#{heading}]]"),
                        })),
                        ..Default::default()
                    });
                }
            }
        }
        return Some(finish(items, &matched));
    }

    let root = vault.root.clone().unwrap_or_default();

    // Name, folder and the text to insert. The folder alone tells two notes
    // with one name apart; the whole path would repeat the name on every row.
    let mut note_rows: Vec<(String, Option<String>, String)> = Vec::new();
    for note in &vault.notes {
        let Some(stem) = note.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let rel = note
            .strip_prefix(&root)
            .unwrap_or(note)
            .with_extension("")
            .to_string_lossy()
            .replace('\\', "/");
        let insert = vault
            .link_target_for(note, &source_path)
            .unwrap_or(rel.clone());
        let folder = rel.rsplit_once('/').map(|(folder, _)| folder.to_owned());
        note_rows.push((stem.to_string(), folder, insert));
    }

    let mut image_rows: Vec<String> = vault.images.borrow().keys().cloned().collect();
    image_rows.sort();

    let mut items: Vec<CompletionItem> = Vec::new();
    // Names that start with the query come first. Within each, the kind the
    // opener asked for leads: notes after `[[`, images after `![[`.
    let mut push = |label: String, detail: Option<String>, insert: String, kind, group: u8| {
        let hay = label.to_lowercase();
        if !q.is_empty() && !hay.contains(q.as_str()) {
            return;
        }
        items.push(CompletionItem {
            label,
            detail,
            kind: Some(kind),
            sort_text: Some(if hay.starts_with(q.as_str()) {
                format!("0{group}{hay}")
            } else {
                format!("1{group}{hay}")
            }),
            text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                range,
                new_text: format!("{insert}]]"),
            })),
            ..Default::default()
        });
    };

    let image = language.text("Image", "Bilde");
    for name in &image_rows {
        push(
            name.clone(),
            Some(image.to_owned()),
            name.clone(),
            CompletionItemKind::FILE,
            u8::from(!embed),
        );
    }
    for (label, folder, insert) in &note_rows {
        push(
            label.clone(),
            folder.clone(),
            insert.clone(),
            CompletionItemKind::REFERENCE,
            u8::from(embed),
        );
    }
    Some(finish(items, &q))
}

/// `#tag` completion from the vault tag index. A `#` only counts as a
/// tag opener at a word boundary (start of line or after whitespace) —
/// `##` stays a heading marker.
fn tag_items(
    text: &Rope,
    offset: usize,
    vault: Option<&Entity<Vault>>,
    language: Language,
    cx: &mut App,
) -> Option<CompletionResponse> {
    let vault = vault?;
    let point = text.offset_to_point(offset);
    let line = text.slice_line(point.row).to_string();
    let line_start = text.line_start_offset(point.row);
    let prefix = line.get(..point.column.min(line.len())).unwrap_or_default();

    // Rightmost `#` whose query so far is tag-shaped.
    let hash = prefix.rfind('#')?;
    if hash > 0 {
        let before = prefix[..hash].chars().last()?;
        if !before.is_whitespace() {
            return None;
        }
    }
    let query = &prefix[hash + 1..];
    if !query
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '/')
    {
        return None;
    }
    let q = query.to_lowercase();
    let range = Range {
        start: text.offset_to_position(line_start + hash + 1),
        end: text.offset_to_position(offset),
    };

    let items: Vec<CompletionItem> = vault
        .read(cx)
        .tags
        .clone()
        .into_iter()
        .filter(|(tag, _)| q.is_empty() || tag.to_lowercase().contains(q.as_str()))
        .map(|(tag, count)| CompletionItem {
            label: tag.clone(),
            detail: Some(language.pick(
                format!("{count} note{}", if count == 1 { "" } else { "s" }),
                format!("{count} notat{}", if count == 1 { "" } else { "er" }),
            )),
            kind: Some(CompletionItemKind::KEYWORD),
            sort_text: Some(if tag.to_lowercase().starts_with(q.as_str()) {
                format!("0{}", tag.to_lowercase())
            } else {
                format!("1{}", tag.to_lowercase())
            }),
            text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                range,
                new_text: tag,
            })),
            ..Default::default()
        })
        .collect();
    if items.is_empty() {
        None
    } else {
        Some(finish(items, &q))
    }
}

/// `:query` → emoji — the emoji-picker core plugin. The `:`
/// must start a token (whitespace or line start before it) so `https:`
/// and `::` never fire; needs ≥2 query chars to keep the popup quiet.
/// `==r…` right after an opening `==` — the highlight colors whose
/// name starts with the typed letters (Obsidian's `==` suggestions).
/// Accepting swaps the letters for the color emoji: `==🔴`.
fn highlight_color_items(text: &Rope, offset: usize) -> Option<CompletionResponse> {
    let point = text.offset_to_point(offset);
    let line = text.slice_line(point.row).to_string();
    let line_start = text.line_start_offset(point.row);
    let prefix = line.get(..point.column.min(line.len()))?;
    let marks = crate::document::highlight_delimiters(prefix);
    if marks.len().is_multiple_of(2) {
        return None;
    }
    let open = *marks.last()? + 2;
    let query = prefix[open..].to_lowercase();
    if query.is_empty() || query.len() > 6 || !query.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let range = Range {
        start: text.offset_to_position(line_start + open),
        end: text.offset_to_position(offset),
    };
    let items: Vec<CompletionItem> = crate::preview::HIGHLIGHT_COLORS
        .iter()
        .filter(|(_, name)| name.to_lowercase().starts_with(&query))
        .map(|(emoji, name)| CompletionItem {
            label: format!("{emoji} {name} highlight"),
            kind: Some(CompletionItemKind::COLOR),
            text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                range,
                new_text: emoji.to_string(),
            })),
            ..Default::default()
        })
        .collect();
    (!items.is_empty()).then(|| finish(items, &query))
}

fn emoji_items(text: &Rope, offset: usize) -> Option<CompletionResponse> {
    let point = text.offset_to_point(offset);
    let line = text.slice_line(point.row).to_string();
    let line_start = text.line_start_offset(point.row);
    let prefix = line.get(..point.column.min(line.len())).unwrap_or_default();

    let colon = prefix.rfind(':')?;
    if prefix[..colon]
        .chars()
        .last()
        .is_some_and(|c| !c.is_whitespace())
    {
        return None;
    }
    let query = &prefix[colon + 1..];
    if query.len() < 2
        || !query
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    let q = query.to_lowercase();
    let range = Range {
        start: text.offset_to_position(line_start + colon),
        end: text.offset_to_position(offset),
    };

    let mut hits: Vec<&(&str, &str)> = crate::emoji::EMOJI
        .iter()
        .filter(|(name, _)| name.contains(q.as_str()))
        .collect();
    // Prefix matches float to the top; keep the menu short.
    hits.sort_by(|(a, _), (b, _)| {
        (!a.starts_with(q.as_str()), *a).cmp(&(!b.starts_with(q.as_str()), *b))
    });
    let items: Vec<CompletionItem> = hits
        .into_iter()
        .take(24)
        .map(|(name, ch)| CompletionItem {
            label: format!("{ch} :{name}:"),
            detail: Some(name.replace('_', " ")),
            kind: Some(CompletionItemKind::TEXT),
            sort_text: Some(format!("{}{name}", u8::from(!name.starts_with(q.as_str())))),
            text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                range,
                new_text: (*ch).to_string(),
            })),
            ..Default::default()
        })
        .collect();
    if items.is_empty() {
        None
    } else {
        Some(finish(items, &q))
    }
}

/// `/query` at line start: the built-in blocks, then the vault's
/// templates (`templates` is only called once the line qualifies).
fn slash_items(
    text: &Rope,
    offset: usize,
    language: Language,
    templates: impl FnOnce() -> Vec<(String, String)>,
) -> CompletionResponse {
    let point = text.offset_to_point(offset);
    let line = text.slice_line(point.row).to_string();
    let line_start = text.line_start_offset(point.row);
    let prefix = line.get(..point.column.min(line.len())).unwrap_or_default();

    let Some(query) = prefix.strip_prefix('/') else {
        return CompletionResponse::Array(vec![]);
    };
    if !query
        .chars()
        .all(|c| c.is_alphanumeric() || c == '-' || c == '_' || c == ' ')
    {
        return CompletionResponse::Array(vec![]);
    }
    let q = query.to_lowercase();
    let range = Range {
        start: text.offset_to_position(line_start),
        end: text.offset_to_position(offset),
    };

    finish(
        ITEMS
            .iter()
            .filter(|item| {
                q.is_empty()
                    || item.label.to_lowercase().contains(&q)
                    || (language == Language::Norwegian
                        && item.norwegian.to_lowercase().contains(&q))
                    || item.keywords.contains(q.as_str())
            })
            .map(|item| CompletionItem {
                label: language.text(item.label, item.norwegian).to_owned(),
                detail: Some(language.text(item.about.0, item.about.1).to_owned()),
                kind: Some(CompletionItemKind::SNIPPET),
                text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                    range,
                    new_text: item.text.to_string(),
                })),
                ..Default::default()
            })
            .chain(
                templates()
                    .into_iter()
                    .filter(|(name, _)| {
                        q.is_empty()
                            || name.to_lowercase().contains(&q)
                            || "template".contains(q.as_str())
                            || (language == Language::Norwegian && "mal".contains(q.as_str()))
                    })
                    .map(|(name, text)| CompletionItem {
                        label: name,
                        detail: Some(language.text("Template", "Mal").to_owned()),
                        kind: Some(CompletionItemKind::FILE),
                        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                            range,
                            new_text: text,
                        })),
                        ..Default::default()
                    }),
            )
            .collect(),
        &q,
    )
}

#[cfg(test)]
mod tests {
    use super::{finish, highlight_color_items, matched_prefix};
    use gpui_kit::component::input::Rope;
    use lsp_types::{CompletionItem, CompletionResponse};

    fn slash(query: &str, language: super::Language) -> Vec<CompletionItem> {
        let CompletionResponse::Array(items) =
            super::slash_items(&Rope::from(query), query.len(), language, Vec::new)
        else {
            panic!("expected slash menu")
        };
        items
    }

    #[test]
    fn localized_slash_menu_keeps_english_aliases_and_markdown_edits() {
        for query in ["/overskrift", "/h1", "/heading"] {
            let items = slash(query, super::Language::Norwegian);
            assert_eq!(items[0].label, "Overskrift 1");
            let Some(lsp_types::CompletionTextEdit::Edit(edit)) = &items[0].text_edit else {
                panic!("expected edit")
            };
            assert_eq!(edit.new_text, "# ");
        }
    }

    #[test]
    fn slash_rows_describe_the_block_in_words() {
        let english = slash("/", super::Language::English);
        let norwegian = slash("/", super::Language::Norwegian);
        assert_eq!(english.len(), super::ITEMS.len());
        assert_eq!(english[0].detail.as_deref(), Some("Large section title"));
        assert_eq!(norwegian[0].detail.as_deref(), Some("Stor overskrift"));
        for item in english.iter().chain(&norwegian) {
            let about = item.detail.as_deref().unwrap();
            assert!(
                about.chars().next().is_some_and(char::is_alphabetic),
                "{about} reads as Markdown, not as a description"
            );
            // Nothing is typed after the slash, so nothing may be marked.
            assert_eq!(item.filter_text.as_deref(), Some(""));
        }
    }

    #[test]
    fn only_the_typed_start_of_a_row_is_marked() {
        assert_eq!(matched_prefix("Heading 1", "he"), "He");
        assert_eq!(matched_prefix("Heading 1", ""), "");
        assert_eq!(matched_prefix("Heading 1", "ading"), "");
        assert_eq!(matched_prefix("Øgård", "øg"), "Øg");
        assert_eq!(matched_prefix("日本語", "日"), "日");
        assert_eq!(matched_prefix("🔴 Red highlight", "r"), "");
        assert_eq!(matched_prefix("Ab", "abc"), "");

        let items = slash("/he", super::Language::English);
        assert_eq!(items[0].label, "Heading 1");
        assert_eq!(items[0].filter_text.as_deref(), Some("He"));
        // "Math block" matches on a keyword, so no part of its name is marked.
        let items = slash("/latex", super::Language::English);
        assert_eq!(items[0].label, "Math block");
        assert_eq!(items[0].filter_text.as_deref(), Some(""));
    }

    #[test]
    fn rows_come_in_their_sort_order() {
        let row = |label: &str, sort: &str| CompletionItem {
            label: label.into(),
            sort_text: Some(sort.into()),
            ..Default::default()
        };
        let CompletionResponse::Array(items) = finish(
            vec![
                row("Tide table", "1tide"),
                row("Index", "0index"),
                row("Inbox", "0inbox"),
            ],
            "in",
        ) else {
            unreachable!()
        };
        let labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
        assert_eq!(labels, ["Inbox", "Index", "Tide table"]);
        assert_eq!(items[0].filter_text.as_deref(), Some("In"));
        assert_eq!(items[2].filter_text.as_deref(), Some(""));
    }

    fn labels(text: &str) -> Vec<String> {
        match highlight_color_items(&Rope::from(text), text.len()) {
            Some(CompletionResponse::Array(items)) => items.into_iter().map(|i| i.label).collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn highlight_colors_follow_an_opening_delimiter() {
        assert_eq!(labels("note ==r"), ["🔴 Red highlight"]);
        assert_eq!(labels("==B"), ["🔵 Blue highlight"]);
        assert!(labels("==rea").is_empty());
        assert!(labels("==done== r").is_empty());
        assert!(labels("`==` r").is_empty());
        assert!(labels("==").is_empty());
    }

    #[test]
    fn completion_label_decoration_never_splits_unicode() {
        for query in ["==r", "==o", "==y", "==g", "==b", "==p"] {
            let response = highlight_color_items(&Rope::from(query), query.len()).unwrap();
            let CompletionResponse::Array(items) = response else {
                panic!("expected completion items");
            };
            for item in items {
                let end = item.filter_text.as_ref().unwrap().len();
                assert!(item.label.is_char_boundary(end));
                assert!(item.text_edit.is_some());
            }
        }
        let CompletionResponse::Array(items) = finish(
            ["🔴 :red:", "Øgård", "日本語", "ASCII"]
                .into_iter()
                .map(|label| CompletionItem {
                    label: label.into(),
                    ..Default::default()
                })
                .collect(),
            "øg",
        ) else {
            unreachable!();
        };
        for item in &items {
            let end = item.filter_text.as_ref().unwrap().len();
            assert!(item.label.is_char_boundary(end));
        }
        assert_eq!(items[1].filter_text.as_deref(), Some("Øg"));
    }
}
