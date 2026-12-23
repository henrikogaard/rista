//! One offline rendering pass for standalone HTML, macOS printing and editable Word documents.
mod assets;
mod docx;
mod summary;
pub(crate) use summary::export_summary;

use crate::{
    mermaid::DiagramTheme,
    publish::{AssetKind, Review},
    settings::Language,
    style_snippets::{ResolvedStyle, Typography},
};
use gpui_kit::{component::ActiveTheme, App, Hsla};
use markdown::mdast::Node;
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
#[path = "pdf_export_macos.rs"]
mod native;
#[cfg(target_os = "macos")]
pub use native::ExportJob;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Paper {
    #[default]
    A4,
    Letter,
}

impl Paper {
    pub fn points(self) -> (f64, f64) {
        match self {
            Self::A4 => (595.276, 841.89),
            Self::Letter => (612., 792.),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Html,
    Docx,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Html => "html",
            Self::Docx => "docx",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Options {
    pub format: Format,
    pub paper: Paper,
    pub margin_mm: f64,
    pub active_theme: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            format: Format::Pdf,
            paper: Paper::A4,
            margin_mm: 20.,
            active_theme: false,
        }
    }
}

impl Options {
    pub fn valid(self) -> bool {
        self.margin_mm.is_finite() && (5.0..=50.0).contains(&self.margin_mm)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportError {
    TooLarge,
    Invalid,
    PrivatePath,
    Exists,
    Unsupported,
    Render,
    Write,
}

impl ExportError {
    pub fn message(self, language: crate::settings::Language) -> &'static str {
        match self {
            Self::TooLarge => language.text(
                "This note or its images are too large to export.",
                "Notatet eller bildene er for store til å eksporteres.",
            ),
            Self::Invalid => language.text(
                "The note could not be prepared for export.",
                "Notatet kunne ikke klargjøres for eksport.",
            ),
            Self::PrivatePath => language.text(
                "A local path is visible in the text or code. Remove it and reopen the preview.",
                "En lokal sti er synlig i teksten eller koden. Fjern den og åpne forhåndsvisningen på nytt.",
            ),
            Self::Exists => language.text(
                "File already exists. Export again with a new name.",
                "Filen finnes allerede. Eksporter på nytt med et annet navn.",
            ),
            Self::Unsupported => language.text(
                "PDF export is currently available on macOS only.",
                "PDF-eksport er foreløpig bare tilgjengelig på macOS.",
            ),
            Self::Render => language.text(
                "PDF rendering failed or timed out. The destination was not changed.",
                "PDF-gjengivelsen mislyktes eller tok for lang tid. Målfilen ble ikke endret.",
            ),
            Self::Write => language.text(
                "The export could not be saved. Check the destination and permissions.",
                "Eksporten kunne ikke lagres. Kontroller målmappen og tilgangene.",
            ),
        }
    }
}

#[derive(Clone)]
pub struct Style {
    typography: Typography,
    diagram: DiagramTheme,
    language: Language,
    size: f32,
    foreground: Hsla,
    background: Hsla,
    muted: Hsla,
    border: Hsla,
    accent: Hsla,
}

impl Style {
    /// Use palette tokens, with no note-specific snippets or system font names.
    pub(crate) fn publication(language: Language, dark: bool, cx: &App) -> Self {
        let mut theme = cx.theme().clone();
        let config = if dark {
            theme.dark_theme.clone()
        } else {
            theme.light_theme.clone()
        };
        theme.apply_config(&config);
        Self {
            typography: Typography::default(),
            diagram: DiagramTheme::from_theme(&theme, dark),
            language,
            size: 16.,
            foreground: theme.foreground,
            background: theme.background,
            muted: theme.muted,
            border: theme.border,
            accent: theme.link,
        }
    }

    pub fn new(
        settings: &crate::settings::Settings,
        note: &ResolvedStyle,
        active: bool,
        cx: &App,
    ) -> Self {
        let mut theme = cx.theme().clone();
        if !active {
            theme.apply_config(&theme.light_theme.clone());
        }
        let color = |key: &str, default| {
            note.colors
                .get(key)
                .filter(|_| active)
                .copied()
                .unwrap_or(default)
        };
        Self {
            size: settings.note_metrics(&note.typography).size,
            typography: note.typography.clone(),
            language: settings.language,
            diagram: DiagramTheme::from_theme(&theme, active && theme.is_dark()),
            foreground: color("foreground", theme.foreground),
            background: color("background", theme.background),
            muted: color("muted.background", theme.muted),
            border: color("border", theme.border),
            accent: color("link", theme.link),
        }
    }

    fn heading(&self, level: usize) -> (f32, u16) {
        let t = &self.typography;
        let size = t
            .heading_sizes
            .as_ref()
            .and_then(|v| v.get(level - 1).copied().flatten());
        let weight = t
            .heading_weights
            .as_ref()
            .and_then(|v| v.get(level - 1).copied().flatten());
        (
            size.unwrap_or(self.size * [2., 1.5, 1.25, 1.1, 1., 0.9][level - 1]),
            weight.unwrap_or(600),
        )
    }
}

pub(crate) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn css_color(color: Hsla) -> String {
    let rgb = color.to_rgb();
    format!(
        "rgba({},{},{},{})",
        (rgb.r * 255.) as u8,
        (rgb.g * 255.) as u8,
        (rgb.b * 255.) as u8,
        rgb.a
    )
}

fn css_string(value: &str) -> String {
    value
        .chars()
        .map(|c| format!("\\{:x} ", c as u32))
        .collect()
}

pub fn save(path: &Path, bytes: &[u8]) -> Result<(), ExportError> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if bytes.len() > 128 * 1024 * 1024 {
        return Err(ExportError::TooLarge);
    }
    if !match crate::file_preview::extension(path).as_str() {
        "pdf" => bytes.starts_with(b"%PDF-"),
        "html" => bytes.starts_with(b"<!doctype html>"),
        "docx" => bytes.starts_with(b"PK\x03\x04"),
        _ => false,
    } {
        return Err(ExportError::Render);
    }
    let parent = path.parent().ok_or(ExportError::Write)?;
    let temporary = parent.join(format!(
        ".rista-export-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary).map_err(|_| ExportError::Write)?;
    // Publish only the finished file. A concurrent creator or dangling symlink wins.
    let result = file
        .write_all(bytes)
        .and_then(|_| file.sync_all())
        .and_then(|_| {
            drop(file);
            std::fs::hard_link(&temporary, path)
        });
    let _ = std::fs::remove_file(&temporary);
    result.map_err(|error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => ExportError::Exists,
        _ => ExportError::Write,
    })
}

#[derive(Debug, PartialEq)]
pub enum Output {
    Print(String),
    File(Vec<u8>),
}

pub fn prepare(
    text: &str,
    path: &Path,
    root: Option<&Path>,
    files: &[PathBuf],
    style: &Style,
    options: Options,
) -> Result<Output, ExportError> {
    prepare_inner(text, path, root, files, style, options, None)
}

const MAX_NOTE_BYTES: usize = 2 * 1024 * 1024;

fn parse_options(frontmatter: bool) -> markdown::ParseOptions {
    let mut parser = markdown::ParseOptions::gfm();
    parser.constructs.frontmatter = frontmatter;
    parser.constructs.math_flow = true;
    parser.constructs.math_text = true;
    parser
}

pub(crate) fn prepare_inner<'a>(
    text: &str,
    path: &'a Path,
    root: Option<&'a Path>,
    files: &'a [PathBuf],
    style: &'a Style,
    options: Options,
    mut review: Option<Review<'a>>,
) -> Result<Output, ExportError> {
    if !options.valid() {
        return Err(ExportError::Invalid);
    }
    if text.len() > MAX_NOTE_BYTES {
        return Err(ExportError::TooLarge);
    }
    let text = text.trim_start_matches('\u{feff}');
    let start = crate::properties::frontmatter_span(text).map_or(0, |span| span.end);
    if review.is_some() && start == 0 && text.lines().next().is_some_and(|l| l.trim() == "---") {
        // Never interpret an unfinished private metadata block as public prose.
        return Err(ExportError::Invalid);
    }
    let text = visible_text(&text[start..]);
    let parser = parse_options(start == 0);
    let mut ast =
        crate::markdown_tree::to_mdast(&text, &parser).map_err(|_| ExportError::Invalid)?;
    if let Some(review) = &mut review {
        if text.contains("[[") {
            let masked = review.mask_wiki(&text, &ast)?;
            ast = crate::markdown_tree::to_mdast(&masked, &parser)
                .map_err(|_| ExportError::Invalid)?;
        }
    }
    let mut renderer = Renderer {
        review,
        assets: assets::Assets::new(path, root, files),
        options,
        media: Vec::new(),
        style,
        bytes: 0,
        definitions: definitions(&ast)?,
        anchors: std::collections::HashMap::new(),
    };
    let body = renderer.node(&ast, 0)?;
    if options.format == Format::Docx {
        return docx::document(&body, renderer.media, style, options).map(Output::File);
    }
    let publication = renderer.review.is_some();
    let title = if let Some(review) = renderer.review {
        if review.page.title.is_empty() {
            review.page.title = style.language.text("Note", "Notat").into();
        }
        escape(&review.page.title)
    } else {
        escape(&path.file_stem().unwrap_or_default().to_string_lossy())
    };
    let t = &style.typography;
    let font = |value: Option<&str>| {
        value
            .filter(|v| !v.starts_with('.'))
            .map(|v| format!("'{}',", css_string(v)))
            .unwrap_or_default()
    };
    let headings: String = (1..=6)
        .map(|level| {
            let (size, weight) = style.heading(level);
            format!("h{level}{{font-size:{size}px;font-weight:{weight}}}")
        })
        .collect();
    let html = format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="referrer" content="no-referrer">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>{title}</title><style>
:root{{color-scheme:{scheme}}}*{{box-sizing:border-box}}
html,body{{margin:0;padding:0;background:{background};color:{foreground};-webkit-print-color-adjust:exact}}
body{{font-family:{font}system-ui,sans-serif;font-size:{size}px;line-height:{leading};letter-spacing:{tracking}px;overflow-wrap:anywhere}}
@media screen{{body{{max-width:48rem;margin:2rem auto;padding:0 1rem}}}}
h1,h2,h3,h4,h5,h6{{font-family:{heading}system-ui,sans-serif;line-height:1.2;break-after:avoid;page-break-after:avoid;margin:1.2em 0 .5em}}{headings}
p{{margin:{gap}px 0;orphans:3;widows:3}}pre{{white-space:pre-wrap;overflow-wrap:anywhere;background:{muted};padding:.8em;border-radius:4px}}
code{{font-family:{code}monospace;font-size:{code_size}px}}blockquote{{padding:.3em 1em;margin:1em 0}}blockquote:not(.callout){{border-left:3px solid {border}}}.callout{{background:{muted}}}
table,thead,tbody{{display:block}}table{{width:100%;margin:1em 0}}thead{{break-after:avoid;page-break-after:avoid}}
tr{{display:flex;break-inside:avoid;page-break-inside:avoid}}
th,td{{display:block;flex:1;min-width:0;border:1px solid {border};padding:.4em;text-align:left;overflow-wrap:anywhere}}th{{background:{muted}}}
img{{max-width:100%;height:auto;break-inside:avoid;page-break-inside:avoid}}.math{{vertical-align:middle}}.display-math{{text-align:center;margin:1em 0;break-inside:avoid}}
a{{color:{accent};text-decoration:underline}}hr{{border:0;border-top:1px solid {border}}}li{{margin:{list_gap}px 0}}li>p:first-child{{margin:0}}
</style></head><body>{body}</body></html>"#,
        scheme = if publication && style.background.l < 0.5 {
            "dark"
        } else {
            "light"
        },
        background = css_color(style.background),
        foreground = css_color(style.foreground),
        font = font(t.body_font.as_deref()),
        heading = font(t.heading_font.as_deref().or(t.body_font.as_deref())),
        leading = t.line_height.unwrap_or(1.5),
        tracking = t.letter_spacing.unwrap_or(0.),
        gap = t.paragraph_spacing.unwrap_or(style.size * 0.6),
        list_gap = t.list_spacing.unwrap_or(style.size * 0.2),
        code = font(t.code_font.as_deref()),
        code_size = t.code_size.unwrap_or(style.size),
        size = style.size,
        muted = css_color(style.muted),
        border = css_color(style.border),
        accent = css_color(style.accent)
    );
    Ok(if options.format == Format::Pdf {
        Output::Print(html)
    } else {
        Output::File(html.into_bytes())
    })
}

struct Renderer<'a> {
    review: Option<Review<'a>>,
    assets: assets::Assets<'a>,
    media: Vec<Vec<u8>>,
    options: Options,
    style: &'a Style,
    bytes: usize,
    definitions: std::collections::HashMap<String, String>,
    anchors: std::collections::HashMap<String, usize>,
}

fn visit(node: &Node, depth: usize, f: &mut impl FnMut(&Node)) -> Result<(), ExportError> {
    if depth > 128 {
        return Err(ExportError::TooLarge);
    }
    f(node);
    if let Some(children) = node.children() {
        for child in children {
            visit(child, depth + 1, f)?;
        }
    }
    Ok(())
}

fn definitions(root: &Node) -> Result<std::collections::HashMap<String, String>, ExportError> {
    let mut definitions = std::collections::HashMap::new();
    visit(root, 0, &mut |node| {
        if let Node::Definition(value) = node {
            definitions.insert(value.identifier.clone(), value.url.clone());
        }
    })?;
    Ok(definitions)
}

fn external_link(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https" | "mailto"))
}

impl Renderer<'_> {
    fn children(&mut self, node: &Node, depth: usize) -> Result<String, ExportError> {
        let mut out = String::new();
        if let Some(children) = node.children() {
            for child in children {
                out.push_str(&self.node(child, depth + 1)?);
                // A short link reference can repeat a long URL many times.
                if out.len() > 128 * 1024 * 1024 {
                    return Err(ExportError::TooLarge);
                }
            }
        }
        Ok(out)
    }

    fn node(&mut self, node: &Node, depth: usize) -> Result<String, ExportError> {
        if depth > 128 {
            return Err(ExportError::TooLarge);
        }
        if let Some(review) = &self.review {
            review.check_literal(node)?;
        }
        let wrap = |tag: &str, body: String| format!("<{tag}>{body}</{tag}>");
        Ok(match node {
            Node::Text(v) => self.wiki_text(&v.value)?,
            Node::InlineCode(v) => wrap("code", escape(&v.value)),
            Node::Code(v) => {
                if v.lang.as_deref() == Some("mermaid") {
                    if let Ok(diagram) = crate::mermaid::render(&v.value, &self.style.diagram, 2.) {
                        return self.picture(
                            diagram.image.bytes(),
                            &v.value,
                            diagram.width,
                            diagram.height,
                            AssetKind::Diagram,
                        );
                    }
                }
                if let Some(review) = &mut self.review {
                    if v.lang.as_deref().is_some_and(|lang| {
                        matches!(
                            lang.to_ascii_lowercase().as_str(),
                            "mermaid" | "query" | "dataview" | "dataviewjs" | "base" | "tasks"
                        )
                    }) {
                        return Ok(review.omitted_embed(self.style.language));
                    }
                }
                wrap("pre", wrap("code", escape(&v.value)))
            }
            Node::Html(v) if v.value.trim_start().starts_with("<!--") => String::new(),
            Node::Html(v) => match &mut self.review {
                Some(review) => review.omitted_embed(self.style.language),
                None => escape(&v.value),
            },
            Node::Yaml(_) | Node::Toml(_) | Node::Definition(_) => String::new(),
            Node::Heading(v) => {
                let body = self.children(node, depth)?;
                let id = self.heading_id(&body);
                format!(r#"<h{0} id="{id}">{body}</h{0}>"#, v.depth)
            }
            Node::Paragraph(_) => wrap("p", self.children(node, depth)?),
            Node::Emphasis(_) => wrap("em", self.children(node, depth)?),
            Node::Strong(_) => wrap("strong", self.children(node, depth)?),
            Node::Delete(_) => wrap("del", self.children(node, depth)?),
            Node::Break(_) => "<br/>".into(),
            Node::ThematicBreak(_) => "<hr/>".into(),
            Node::Blockquote(_) => {
                let mut body = self.children(node, depth)?;
                if let Some(rest) = body.strip_prefix("<p>[!") {
                    if let Some(end) = rest.find(']') {
                        let label = &rest[..end];
                        let tail = rest[end + 1..].trim_start_matches(['+', '-']);
                        body = format!("<p><strong>{label}</strong>{tail}");
                        format!("<blockquote class=\"callout\">{body}</blockquote>")
                    } else {
                        wrap("blockquote", body)
                    }
                } else {
                    wrap("blockquote", body)
                }
            }
            Node::List(v) => {
                if v.ordered {
                    format!(
                        "<ol start=\"{}\">{}</ol>",
                        v.start.unwrap_or(1),
                        self.children(node, depth)?
                    )
                } else {
                    wrap("ul", self.children(node, depth)?)
                }
            }
            Node::ListItem(v) => {
                let mark = v
                    .checked
                    .map(|checked| if checked { "☑ " } else { "☐ " })
                    .unwrap_or("");
                let mut body = self.children(node, depth)?;
                body.insert_str(if body.starts_with("<p>") { 3 } else { 0 }, mark);
                wrap("li", body)
            }
            Node::Table(v) => {
                let mut body = String::from("<table>");
                for (ix, row) in v.children.iter().enumerate() {
                    body.push_str(if ix == 0 { "<thead><tr>" } else { "<tr>" });
                    if let Some(cells) = row.children() {
                        for cell in cells {
                            body.push_str(&wrap(
                                if ix == 0 { "th" } else { "td" },
                                self.children(cell, depth + 1)?,
                            ));
                        }
                    }
                    body.push_str(if ix == 0 {
                        "</tr></thead><tbody>"
                    } else {
                        "</tr>"
                    });
                }
                body.push_str("</tbody></table>");
                body
            }
            Node::Image(v) => self.image(&v.url, &v.alt, false)?,
            Node::ImageReference(v) => {
                let url = self
                    .definitions
                    .get(&v.identifier)
                    .cloned()
                    .unwrap_or_default();
                self.image(&url, &v.alt, false)?
            }
            Node::Link(v) => self.markdown_link(&v.url, node, depth)?,
            Node::LinkReference(v) => {
                let url = self
                    .definitions
                    .get(&v.identifier)
                    .cloned()
                    .unwrap_or_default();
                self.markdown_link(&url, node, depth)?
            }
            Node::Math(v) => format!(
                "<div class=\"display-math\">{}</div>",
                self.math(&v.value, false)?
            ),
            Node::InlineMath(v) => self.math(&v.value, true)?,
            _ => self.children(node, depth)?,
        })
    }

    fn heading_id(&mut self, body: &str) -> String {
        // Link targets and embed paths are private even in a heading's fragment ID.
        let plain;
        let text = if body.contains(['<', '&']) {
            let xml = format!("<h>{body}</h>");
            plain = resvg::usvg::roxmltree::Document::parse(&xml)
                .map(|doc| {
                    doc.descendants()
                        .filter(|n| n.is_text())
                        .filter_map(|n| n.text())
                        .collect::<String>()
                })
                .unwrap_or_default();
            plain.as_str()
        } else {
            body
        };
        if let Some(review) = &mut self.review {
            if review.page.title.is_empty() {
                review.page.title = text.trim().to_owned();
            }
        }
        let base = anchor(text);
        let base = if base.is_empty() {
            "section".to_owned()
        } else {
            base
        };
        let mut id = base.clone();
        while self.anchors.contains_key(&id) {
            let index = self.anchors.get_mut(&base).unwrap();
            *index += 1;
            id = format!("{base}-{index}");
        }
        self.anchors.insert(id.clone(), 0);
        if let Some(review) = &mut self.review {
            review.page.anchors.push(id.clone());
        }
        id
    }

    fn omitted_link(&self) -> String {
        format!(
            "<em>[{}]</em>",
            self.style.language.text("Link omitted", "Lenke utelatt")
        )
    }

    fn markdown_link(
        &mut self,
        url: &str,
        node: &Node,
        depth: usize,
    ) -> Result<String, ExportError> {
        if let Some(review) = &mut self.review {
            let Some(href) = review.link(url, false)? else {
                return Ok(self.omitted_link());
            };
            let body = self.children(node, depth)?;
            return Ok(format!("<a href=\"{}\">{body}</a>", escape(&href)));
        }
        Ok(Self::link(url, self.children(node, depth)?))
    }

    fn link(url: &str, body: String) -> String {
        if let Some(fragment) = url.strip_prefix('#') {
            let fragment = crate::vault::percent_decode(fragment);
            format!("<a href=\"#{}\">{body}</a>", anchor(&fragment))
        } else if external_link(url) {
            format!("<a href=\"{}\">{body}</a>", escape(url))
        } else {
            body
        }
    }

    fn wiki_text(&mut self, text: &str) -> Result<String, ExportError> {
        let mut out = String::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once("[[") {
            let Some((inner, next)) = after.split_once("]]") else {
                break;
            };
            let original = self.review.as_ref().and_then(|review| {
                let index = inner.strip_prefix("rista-")?.parse::<usize>().ok()?;
                review.wiki.get(index).cloned()
            });
            let inner = original.as_deref().unwrap_or(inner);
            let (target, suffix) = inner.split_once('|').unwrap_or((inner, ""));
            let target = target.trim();
            if let Some(before) = before.strip_suffix('!') {
                out.push_str(&escape(before));
                out.push_str(&self.image(target, suffix.trim(), true)?);
            } else {
                out.push_str(&escape(before));
                let label = if suffix.is_empty() {
                    target.trim_start_matches('#')
                } else {
                    suffix.trim()
                };
                if let Some(review) = &mut self.review {
                    if let Some(href) = review.link(target, true)? {
                        let label = if suffix.is_empty() {
                            label.rsplit('/').next().unwrap_or(label)
                        } else {
                            label
                        };
                        out.push_str(&format!(
                            "<a href=\"{}\">{}</a>",
                            escape(&href),
                            escape(label)
                        ));
                    } else {
                        out.push_str(&self.omitted_link());
                    }
                } else {
                    out.push_str(&Self::link(
                        if target.starts_with('#') { target } else { "" },
                        escape(label),
                    ));
                }
            }
            rest = next;
        }
        out.push_str(&escape(rest));
        Ok(out)
    }
}

pub(crate) fn anchor(text: &str) -> String {
    text.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        .collect()
}

// Strip private %% regions before Markdown parsing, including commands or images inside them.
// Backticks and fences have the same literal treatment as in Preview.
fn visible_text(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("%%") {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut comment = false;
    let mut fence = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if !comment && (trimmed.starts_with("```") || trimmed.starts_with("~~~")) {
            let marker = &trimmed[..3];
            fence = match fence {
                None => Some(marker),
                Some(m) if m == marker => None,
                other => other,
            };
            out.push_str(line);
            continue;
        }
        if fence.is_some() {
            out.push_str(line);
            continue;
        }
        let mut inline = false;
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if !inline && c == '%' && chars.next_if_eq(&'%').is_some() {
                comment = !comment;
            } else if !comment {
                out.push(c);
                if c == '\\' {
                    out.extend(chars.next());
                } else if c == '`' {
                    inline = !inline;
                    while chars.next_if_eq(&'`').is_some() {
                        out.push(c)
                    }
                }
            }
        }
    }
    out.into()
}

#[cfg(test)]
mod reference;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    fn html(
        text: &str,
        path: &Path,
        root: Option<&Path>,
        files: &[PathBuf],
        style: &Style,
    ) -> Result<String, ExportError> {
        let Output::Print(html) = prepare(text, path, root, files, style, Options::default())?
        else {
            unreachable!()
        };
        Ok(html)
    }

    pub(crate) fn style() -> Style {
        Style {
            typography: Typography::default(),
            diagram: DiagramTheme::from_theme(&Default::default(), false),
            language: Language::English,
            size: 14.,
            foreground: gpui_kit::rgb(0x222222).into(),
            background: gpui_kit::rgb(0xffffff).into(),
            muted: gpui_kit::rgb(0xeeeeee).into(),
            border: gpui_kit::rgb(0x888888).into(),
            accent: gpui_kit::rgb(0x333333).into(),
        }
    }

    #[test]
    fn export_summary_counts_local_links_and_omissions_in_the_open_note() {
        let source = "\u{feff}---\nsource: '[[Hidden]]'\n...\n%% [[Secret]] %%\n\n[[A]] [[A|alias]] [B][b] [C](C.md)\n\n[b]: B.md\n";
        assert_eq!(
            export_summary(source, Language::English),
            "4 links become plain text. Properties and comments are omitted."
        );
        assert_eq!(
            export_summary("[[A]]", Language::Norwegian),
            "1 lenke blir ren tekst."
        );
    }

    #[test]
    fn export_summary_skips_code_anchors_external_links_and_image_targets() {
        let unchanged = "`[[Example]] %%` [[#Heading]] [Jump](#next) [Web](https://example.org)\n\n```\n[[A]]\n```";
        assert_eq!(export_summary(unchanged, Language::English), "");
        let media = "![[pic.jpg]] ![sea](coast.png) $a$\n\n<!-- draft -->";
        assert_eq!(
            export_summary(media, Language::English),
            "Comments are omitted. Embeds become images, source text or placeholders."
        );
    }

    #[test]
    fn pdf_export_preserves_structure_and_math_without_executing_html() {
        let source = "---\ntitle: private metadata\n---\n# Heading\n\n**Strong** and $x^2$.\n\n> [!NOTE] Callout\n> Body\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n\n<script>alert(1)</script>";
        let out = html(source, Path::new("/vault/Note.md"), None, &[], &style()).unwrap();
        for expected in [
            r#"<h1 id="heading">Heading</h1>"#,
            "<strong>Strong</strong>",
            "<table>",
            "<th>A</th>",
            "<pre><code>",
            "class=\"callout\"",
            "blockquote:not(.callout){border-left:",
            "data:image/png;base64,",
            "&lt;script&gt;",
            "default-src 'none'",
        ] {
            assert!(out.contains(expected), "{expected}");
        }
        assert!(!out.contains("private metadata"));
        assert!(!out.contains("<script>"));
    }
    #[test]
    fn pdf_export_rejects_remote_assets_and_invalid_margins() {
        let html = html(
            "![remote](https://example.org/image.png)",
            Path::new("/vault/Note.md"),
            None,
            &[],
            &style(),
        )
        .unwrap();
        assert!(html.contains("remote"));
        assert!(!html.contains("example.org") && !html.contains("<img"));
        for margin_mm in [f64::NAN, f64::INFINITY, 0., 51.] {
            assert!(!Options {
                margin_mm,
                ..Default::default()
            }
            .valid());
        }
        assert!(Options::default().valid());
        assert_eq!(Paper::Letter.points(), (612., 792.));
    }

    #[test]
    fn pdf_export_resolves_nested_unicode_image_basenames() {
        let dir =
            std::env::temp_dir().join(format!("rista-pdf-unicode-test-{}", std::process::id()));
        let assets = dir.join("Assets");
        std::fs::create_dir_all(&assets).unwrap();
        let image = assets.join("Bla\u{030a} chart 314.png");
        let png = crate::math::render("x", 14., 1., style().foreground, true).unwrap();
        std::fs::write(&image, png.image.bytes()).unwrap();
        let out = html(
            "![chart](<Assets/Bla\u{030a} chart 314.png>)\n\n![[Blå chart 314.png]]",
            &dir.join("Note.md"),
            Some(&dir),
            &[image],
            &style(),
        )
        .unwrap();
        assert_eq!(out.matches("src=\"data:image/png;base64,").count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pdf_export_embeds_local_images_and_preserves_destination_on_failure() {
        let dir =
            std::env::temp_dir().join(format!("rista-pdf-export-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let image = dir.join("Blå bilde.png");
        let png = crate::math::render("x", 14., 1., style().foreground, true).unwrap();
        std::fs::write(&image, png.image.bytes()).unwrap();
        let note = dir.join("Note.md");
        let out = html(
            "![[Blå bilde.png]]\n\n![alt](Bl%C3%A5%20bilde.png)",
            &note,
            None,
            &[],
            &style(),
        )
        .unwrap();
        assert_eq!(out.matches("src=\"data:image/png;base64,").count(), 2);
        let target = dir.join("Note.pdf");
        std::fs::write(&target, b"original").unwrap();
        assert_eq!(save(&target, b"not PDF"), Err(ExportError::Render));
        assert_eq!(std::fs::read(&target).unwrap(), b"original");
        assert!(save(&target, b"%PDF-test").is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"original");
        let target = dir.join("New.pdf");
        save(&target, b"%PDF-test").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"%PDF-test");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
