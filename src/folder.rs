//! Read-only folder pages derived from the vault's ordinary files.

pub mod home;

use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

const PAGE_SIZE: usize = 120;

pub fn page_range(total: usize, page: usize) -> std::ops::Range<usize> {
    let last = total.saturating_sub(1) / PAGE_SIZE;
    let start = page.min(last) * PAGE_SIZE;
    start..start.saturating_add(PAGE_SIZE).min(total)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    List,
    #[default]
    Cards,
    Gallery,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Name,
    Modified,
    Type,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dashboard {
    pub layout: Layout,
    pub sort: Sort,
    pub pinned: Vec<String>,
    #[serde(deserialize_with = "bare_tag")]
    pub tag: String,
    pub status: String,
}

/// Earlier versions saved the tag of `tags: ["#work"]` with its sign.
fn bare_tag<'de, D: serde::Deserializer<'de>>(saved: D) -> Result<String, D::Error> {
    String::deserialize(saved).map(|tag| tag.trim_start_matches('#').to_owned())
}

#[derive(Clone, Default)]
pub struct Metadata {
    pub title: String,
    pub description: String,
    pub icon: Option<String>,
    pub tags: Vec<String>,
    pub status: String,
}

impl Metadata {
    pub fn parse(raw: &str, fallback: &str) -> Self {
        let props = crate::properties::properties(raw);
        let text = |key: &str| {
            props
                .iter()
                .find(|(k, _)| k == key)
                .and_then(|(_, v)| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        let body = body(raw);
        let heading = body.lines().find_map(|l| l.strip_prefix("# "));
        let title = text("title");
        let title = if title.is_empty() {
            heading.unwrap_or(fallback).to_string()
        } else {
            title
        };
        let mut icon = text("icon");
        let title = if let Some((len, _)) = crate::note_icons::shortcode(&title) {
            if icon.is_empty() {
                icon = title[..len].to_string();
            }
            title[len..].trim_start().to_string()
        } else {
            title
        };
        let description = text("description");
        let description = if description.is_empty() {
            excerpt(body)
        } else {
            description.chars().take(180).collect()
        };
        Self {
            title,
            description,
            icon: (!icon.is_empty()).then_some(icon),
            tags: crate::properties::property_tags(&props),
            status: text("status"),
        }
    }

    pub fn matches(&self, query: &str, config: &Dashboard) -> bool {
        let haystack = format!(
            "{} {} {} {}",
            self.title,
            self.description,
            self.tags.join(" "),
            self.status
        )
        .to_lowercase();
        haystack.contains(&query.to_lowercase())
            && (config.tag.is_empty() || self.tags.iter().any(|tag| tag == &config.tag))
            && (config.status.is_empty() || self.status == config.status)
    }
}

fn plain(node: &markdown::mdast::Node, out: &mut String) {
    match node {
        markdown::mdast::Node::Text(text) => append_labels(&text.value, out),
        markdown::mdast::Node::InlineCode(code) => out.push_str(&code.value),
        _ => {
            if let Some(children) = node.children() {
                for child in children {
                    plain(child, out);
                }
            }
        }
    }
}

// Only expand wiki links in ordinary text. Code spans stay literal.
fn append_labels(line: &str, unwrapped: &mut String) {
    let mut rest = line;
    while let Some(start) = rest.find("[[") {
        let Some(len) = rest[start + 2..].find("]]") else {
            break;
        };
        let inner = &rest[start + 2..start + 2 + len];
        unwrapped.push_str(&rest[..start]);
        unwrapped.push_str(inner.rsplit_once('|').map_or(inner, |(_, alias)| alias));
        rest = &rest[start + 2 + len + 2..];
    }
    unwrapped.push_str(rest);
}

/// One line of Markdown as the words a reader sees, without list markers,
/// emphasis or link destinations.
pub fn inline_plain_text(line: &str) -> String {
    let Ok(root) = crate::markdown_tree::to_mdast(line, &markdown::ParseOptions::gfm()) else {
        return line.to_string();
    };
    let mut text = String::new();
    plain(&root, &mut text);
    text
}

/// Keep the visible cells of a pipe row, after resolving wiki aliases.
pub fn reading_line(line: &str) -> String {
    let line = line.trim();
    let text = inline_plain_text(line);
    if line.starts_with('|') && line.ends_with('|') {
        text.split('|')
            .map(str::trim)
            .filter(|cell| !cell.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    } else {
        text.trim().to_owned()
    }
}

/// `text` without its `![[embeds]]`. A name can hold emphasis, so `open` is
/// where in `out` one began that may end in a later text.
fn append_unembedded(text: &str, open: &mut Option<usize>, out: &mut String) {
    let mut rest = text;
    loop {
        if let Some(start) = *open {
            let Some(end) = rest.find("]]") else { break };
            out.truncate(start);
            rest = &rest[end + 2..];
            *open = None;
        }
        let Some(start) = rest.find("![[") else { break };
        append_labels(&rest[..start], out);
        rest = &rest[start..];
        *open = Some(out.len());
    }
    append_labels(rest, out);
}

/// The words of a paragraph as a card shows them: no strike or highlight
/// marks, no formulas, no footnote numbers, no pictures and no embeds.
fn reading(node: &markdown::mdast::Node, embed: &mut Option<usize>, out: &mut String) {
    use markdown::mdast::Node;
    match node {
        Node::Text(text) => {
            // `==marked==` is not Markdown the parser knows. A lone `==`
            // is left alone: it is more likely a comparison.
            if text.value.matches("==").count() % 2 == 0 {
                append_unembedded(&text.value.replace("==", ""), embed, out)
            } else {
                append_unembedded(&text.value, embed, out)
            }
        }
        Node::InlineCode(code) => out.push_str(&code.value),
        Node::InlineMath(_)
        | Node::Math(_)
        | Node::FootnoteReference(_)
        | Node::Image(_)
        | Node::Html(_) => {}
        _ => {
            if let Some(children) = node.children() {
                for child in children {
                    reading(child, embed, out);
                }
            }
        }
    }
}

/// The first words of a note, without its marks: what a card shows.
fn excerpt(body: &str) -> String {
    let options = markdown::ParseOptions {
        constructs: markdown::Constructs {
            math_flow: true,
            math_text: true,
            ..markdown::Constructs::gfm()
        },
        ..markdown::ParseOptions::gfm()
    };
    let Ok(root) = crate::markdown_tree::to_mdast(body, &options) else {
        return String::new();
    };
    let mut text = String::new();
    let mut taken = 0;
    if let Some(children) = root.children() {
        for paragraph in children
            .iter()
            .filter(|n| matches!(n, markdown::mdast::Node::Paragraph(_)))
        {
            let mut words = String::new();
            reading(paragraph, &mut None, &mut words);
            // A paragraph that was only a formula or a picture says nothing.
            if words.trim().is_empty() {
                continue;
            }
            text.push_str(&words);
            text.push(' ');
            taken += 1;
            if taken == 2 {
                break;
            }
        }
    }
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(180)
        .collect()
}

pub fn body(raw: &str) -> &str {
    crate::properties::frontmatter_span(raw)
        .map(|span| &raw[span.end..])
        .unwrap_or(raw)
}

pub fn introduction_body<'a>(raw: &'a str, title: &str) -> &'a str {
    let body = body(raw).trim_start();
    let first = body.lines().next().unwrap_or("");
    if first.strip_prefix("# ").is_some_and(|h| {
        let h = crate::note_icons::shortcode(h)
            .map(|(len, _)| &h[len..])
            .unwrap_or(h);
        h.trim() == title.trim()
    }) {
        body.strip_prefix(first)
            .unwrap_or(body)
            .trim_start_matches(['\r', '\n'])
    } else {
        body
    }
}

pub fn dashboard(raw: &str) -> Dashboard {
    crate::properties::properties(raw)
        .into_iter()
        .find(|(k, _)| k == "dashboard")
        .and_then(|(_, v)| serde_yaml::from_value(v).ok())
        .unwrap_or_default()
}

/// Only shared actions come here. Preserve unknown dashboard fields and leave
/// implicit defaults implicit when changing one of the known fields.
pub fn shared_body(raw: &str, original: &Dashboard, config: &Dashboard) -> anyhow::Result<String> {
    use serde_yaml::{Mapping, Value};
    let mut frontmatter: Mapping = if raw.starts_with("---") {
        let yaml = crate::properties::frontmatter_yaml(raw)
            .ok_or_else(|| anyhow::anyhow!("invalid frontmatter"))?;
        serde_yaml::from_str(&yaml)?
    } else {
        Mapping::new()
    };
    let dashboard = frontmatter
        .entry("dashboard".into())
        .or_insert_with(|| Value::Mapping(Mapping::new()));
    let current: Dashboard = serde_yaml::from_value(dashboard.clone())?;
    anyhow::ensure!(&current == original, "dashboard changed");
    let fields = dashboard
        .as_mapping_mut()
        .ok_or_else(|| anyhow::anyhow!("invalid dashboard"))?;
    let before = serde_yaml::to_value(original)?;
    for (key, value) in serde_yaml::from_value::<Mapping>(serde_yaml::to_value(config)?)? {
        if before.get(&key) != Some(&value) {
            fields.insert(key, value);
        }
    }
    Ok(serde_yaml::to_string(&frontmatter)?)
}

pub fn summary(path: &Path) -> String {
    use std::io::Read;
    let mut raw = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = file.take(65536).read_to_end(&mut raw);
    }
    String::from_utf8_lossy(&raw).into_owned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Folder,
    Note,
    Database,
    Image,
    Other,
}

pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
}

pub struct Contents {
    pub entries: Vec<Entry>,
    pub introduction: Option<PathBuf>,
}

pub fn introduction_path(dir: &Path) -> PathBuf {
    dir.join(format!(
        "{}.md",
        dir.file_name().unwrap_or_default().to_string_lossy()
    ))
}

pub fn read(dir: &Path) -> io::Result<Contents> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if crate::vault::should_skip(&entry) || entry.file_type()?.is_symlink() {
            continue;
        }
        let path = entry.path();
        let kind = if entry.file_type()?.is_dir() {
            Kind::Folder
        } else {
            if !entry.file_type()?.is_file() {
                continue;
            }
            match path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase()
                .as_str()
            {
                "md" | "markdown" => Kind::Note,
                "base" => Kind::Database,
                ext if crate::vault::IMAGE_EXTS.contains(&ext) => Kind::Image,
                _ => Kind::Other,
            }
        };
        entries.push(Entry {
            path,
            name: entry.file_name().to_string_lossy().into_owned(),
            kind,
        });
    }
    entries.sort_by(|a, b| {
        (a.kind, a.name.to_lowercase(), &a.name).cmp(&(b.kind, b.name.to_lowercase(), &b.name))
    });
    let conventional = introduction_path(dir);
    let introduction = entries
        .iter()
        .find(|e| e.path == conventional)
        .or_else(|| {
            entries
                .iter()
                .find(|e| e.kind == Kind::Note && e.name.eq_ignore_ascii_case("README.md"))
        })
        .map(|e| e.path.clone());
    Ok(Contents {
        entries,
        introduction,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_plain_text_shows_what_the_reader_sees() {
        assert_eq!(
            inline_plain_text("Re-clad with **heartwood pine**"),
            "Re-clad with heartwood pine"
        );
        assert_eq!(
            inline_plain_text("Call [[Kari|Kari N.]] about [[Budget]] and `frames`"),
            "Call Kari N. about Budget and frames"
        );
        assert_eq!(
            inline_plain_text("See [docs](https://x.y) *now*"),
            "See docs now"
        );
        assert_eq!(inline_plain_text("[[unclosed"), "[[unclosed");
    }

    #[test]
    fn a_card_reads_the_words_of_a_note_without_its_marks() {
        let note = "A ~~struck~~ word[^1] and ==marked== text with `a == b`, \
                    [a link](https://x.y) and [[Target|an alias]].\n\n$$ x^2 $$\n\n\
                    ![](pier.png)\n\nThen 1 == 1 stays.\n\nA third paragraph.\n\n\
                    [^1]: A footnote.";
        assert_eq!(
            Metadata::parse(note, "fallback").description,
            "A struck word and marked text with a == b, a link and an alias. Then 1 == 1 stays."
        );
    }

    #[test]
    fn a_card_leaves_out_what_a_note_embeds() {
        for (body, words) in [
            ("![[broken.png|20]]\n\nWords.", "Words."),
            (
                "See ![[broken.png]] and ![[Other#Part|300x200]] here.",
                "See and here.",
            ),
            (
                "A ![[low *tide* _x_.png|The **old** pier]] b ![[_y_.png]] c",
                "A b c",
            ),
            (
                "![[a.png]] [[Port|Pier]] and `![[code.png|20]]`",
                "Pier and ![[code.png|20]]",
            ),
            ("Type ![[ and [[Port", "Type ![[ and [[Port"),
            ("Wow! [[Port]] ![](x.png) ![a](y.png)", "Wow! Port"),
        ] {
            assert_eq!(Metadata::parse(body, "").description, words, "{body}");
        }
    }

    #[test]
    fn snippets_hide_syntax_without_rewriting_code_or_literal_pipes() {
        assert_eq!(
            reading_line("- [X] [[Port|Pier]] and **sky**"),
            "Pier and sky"
        );
        assert_eq!(reading_line(r"| 01 | [[Logbook\|Log]] |"), "01 · Log");
        assert_eq!(reading_line("A | B"), "A | B");
        assert_eq!(reading_line("`[[Name|alias]]`"), "[[Name|alias]]");
    }

    #[test]
    fn folder_pages_cover_every_entry_and_clamp_after_filtering() {
        for total in [0usize, 1, 119, 120, 121, 10_000] {
            let pages = total.div_ceil(PAGE_SIZE);
            let actual: Vec<_> = (0..pages)
                .flat_map(|page| page_range(total, page))
                .collect();
            assert_eq!(actual, (0..total).collect::<Vec<_>>());
        }
        assert_eq!(page_range(0, usize::MAX), 0..0);
        assert_eq!(page_range(2, 50), 0..2);
        assert_eq!(page_range(10_000, usize::MAX), 9960..10_000);
        let last = page_range(usize::MAX, usize::MAX);
        assert_eq!(last.end, usize::MAX);
        assert!(last.len() <= PAGE_SIZE);
    }

    #[test]
    fn dashboard_metadata_and_filters_are_portable() {
        assert_eq!(
            Metadata::parse("# Title\n\n**October** · Read [this](note.md).", "fallback")
                .description,
            "October · Read this."
        );
        let raw = "---\ntitle: Home\nicon: LiHouse\ntags: [work, notes]\nstatus: Active\ndashboard:\n  layout: gallery\n  sort: modified\n  pinned: [Plan.md, Ideas.md]\n---\n# Home\n\nIntroduction\n";
        let metadata = Metadata::parse(raw, "fallback");
        assert_eq!(metadata.title, "Home");
        assert_eq!(metadata.icon.as_deref(), Some("LiHouse"));
        assert_eq!(introduction_body(raw, "Home"), "Introduction\n");
        assert!(introduction_body(raw, "Other").starts_with("# Home"));
        let mut config = dashboard(raw);
        assert_eq!(config.layout, Layout::Gallery);
        assert_eq!(config.sort, Sort::Modified);
        assert_eq!(config.pinned, ["Plan.md", "Ideas.md"]);
        assert!(metadata.matches("INTRO", &config));
        config.tag = "work".into();
        config.status = "Active".into();
        assert!(metadata.matches("", &config));
        config.status = "Done".into();
        assert!(!metadata.matches("", &config));
        assert_eq!(dashboard("# plain").layout, Layout::Cards);
    }

    #[test]
    fn a_filter_saved_with_the_sign_of_its_tag_still_finds_the_notes() {
        let raw = "---\ndashboard:\n  tag: '#work'\n---\n";
        let saved = dashboard(raw);
        let card = Metadata::parse("---\ntags: [\"#work\"]\n---\n", "Note");
        assert!(card.matches("", &saved));
        assert!(!Metadata::parse("Text.", "Note").matches("", &saved));
        // The page can still be sorted, and the filter taken off.
        let mut config = saved.clone();
        config.sort = Sort::Type;
        let yaml = shared_body(raw, &saved, &config).unwrap();
        assert_eq!(dashboard(&format!("---\n{yaml}---\n")), config);
        config.tag.clear();
        let yaml = shared_body(raw, &saved, &config).unwrap();
        assert_eq!(dashboard(&format!("---\n{yaml}---\n")), config);
    }

    #[test]
    fn shared_edits_preserve_custom_fields_and_reject_stale_or_invalid_metadata() {
        let raw = "---\ntitle: Studio\ndashboard: {layout: gallery, pinned: [Z.md, A.md], custom: [1, 2]}\n---\nBody";
        let before = dashboard(raw);
        let mut after = before.clone();
        after.sort = Sort::Type;
        let yaml = shared_body(raw, &before, &after).unwrap();
        let updated = crate::properties::splice_frontmatter(raw, Some(yaml.clone()));
        assert_eq!(dashboard(&updated), after);
        assert_eq!(body(&updated), "Body");
        let data = serde_yaml::from_str::<serde_yaml::Value>(&yaml).unwrap();
        assert_eq!(data["title"], "Studio");
        assert_eq!(data["dashboard"]["custom"][1], 2);
        assert!(data["dashboard"].get("status").is_none());
        assert!(shared_body(&updated, &before, &after).is_err());
        for broken in [
            "---\nfoo: x",
            "---\ndashboard: [bad]\n---",
            "---\ndashboard: {layout: invalid}\n---",
        ] {
            assert!(shared_body(broken, &Dashboard::default(), &after).is_err());
        }
    }

    #[test]
    fn folder_contents_are_direct_sorted_objects_and_keep_empty_folders() {
        let dir = std::env::temp_dir().join(format!("rista-folder-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Empty")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules")).unwrap();
        for name in [
            "z.md",
            "A.markdown",
            "Tasks.base",
            "cover.png",
            "details.txt",
            "README.md",
        ] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        let contents = read(&dir).unwrap();
        assert_eq!(
            contents
                .entries
                .iter()
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>(),
            [
                "Empty",
                "A.markdown",
                "README.md",
                "z.md",
                "Tasks.base",
                "cover.png",
                "details.txt"
            ]
        );
        assert_eq!(contents.introduction, Some(dir.join("README.md")));
        let intro = introduction_path(&dir);
        std::fs::write(&intro, "# Introduction").unwrap();
        assert_eq!(read(&dir).unwrap().introduction, Some(intro));
        assert!(read(&dir.join("missing")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
