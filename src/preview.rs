//! Preview: the reference editor-flavored preprocessing before TextView's markdown parse,
//! plus a callout block plugin.
//!
//! Transforms:
//! - `[[Note]]` / `[[Note|alias]]` → `[label](wiki:Note)` — clicks handled by the
//!   workspace and resolved against the vault index.
//! - `![[img.png]]` → image embed resolved to a `file://` URI via the vault's
//!   image index; `![[img|300]]` / `![[img|300x200]]` carry an the reference editor size
//!   suffix through a `rista:` title marker that [`SizedImagePlugin`] renders
//!   at the requested dimensions. Unresolved embeds become wikilinks instead.
//! - `^block-id` markers → stripped (they are anchors, not content).
//! - `%%` comment regions → stripped (hidden markup, spans lines).
//! - `#tag` → `[#tag](tag:tag)` — clickable, opens project search.
//! - `> [!type]` the reference editor callouts → parsed by [`CalloutPlugin`] at render time.
//! - `banner:`/`cover:`/`banner_y`/`banner_icon` frontmatter → [`BannerSpec`],
//!   rendered by the workspace above the preview.

use crate::accessibility::{ActionExt, IconButtonExt as _};
use crate::settings::{NoteMetrics, DEFAULT_LINE_HEIGHT};
use crate::style_snippets::Typography;
use crate::workspace_design::TypeScale as _;
use gpui_kit::base::text::NestedMarkdown;
use gpui_kit::base::StyledExt;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode, MarkdownParseContext,
    MarkdownPlugin,
};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use markdown::mdast;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Live handles preview plugins need: the vault they query, the workspace
/// their links/rows open notes into, the per-document map of spec-hash →
/// base view entity (views survive re-renders), and the transclusion
/// recursion depth (capped so cyclic `![[a]]`/`![[b]]` embeds terminate).
#[derive(Clone)]
pub struct PreviewCtx {
    pub properties_visibility: crate::settings::PropertiesVisibility,
    pub language: crate::settings::Language,
    pub vault: Entity<crate::vault::Vault>,
    pub workspace: WeakEntity<crate::app::Workspace>,
    pub views: EmbedViews,
    pub query_views: QueryEmbedViews,
    pub pdf_views: PdfEmbedViews,
    pub(crate) images: Option<crate::image_resize::ImagePreview>,
    /// The note being rendered — bound as `this` in ```` ```base ````
    /// embeds. Transclusions re-bind it to the embedded file.
    pub doc_path: Option<PathBuf>,
    pub depth: usize,
    /// 0-based line offset added to parsed line numbers when rendering a
    /// sub-slice of a document (used by Live Preview blocks so clickable tasks
    /// and table edits still target exact canonical buffer lines).
    pub line_offset: usize,
    /// True when rendering inactive blocks inside Live Preview so nested
    /// `TextView` fragments disable drag-selection and let clicks enter editing.
    pub live_mode: bool,
    pub style: std::sync::Arc<crate::style_snippets::ResolvedStyle>,
    pub catalog: Option<std::sync::Arc<crate::style_snippets::Catalog>>,
    pub enabled_style_snippets: Vec<String>,
}

/// The per-document embed map shared with [`PreviewCtx::views`].
pub type EmbedViews = std::sync::Arc<
    std::sync::Mutex<std::collections::HashMap<u64, Entity<crate::bases::BaseView>>>,
>;
pub type QueryEmbedViews = std::sync::Arc<
    std::sync::Mutex<std::collections::HashMap<u64, Entity<crate::query_embed::QueryView>>>,
>;
pub type PdfEmbedViews =
    std::sync::Arc<std::sync::Mutex<std::collections::HashMap<u64, Entity<crate::pdf::PdfView>>>>;

fn resolved_color(ctx: &PreviewCtx, role: &str, fallback: Hsla) -> Hsla {
    ctx.style.colors.get(role).copied().unwrap_or(fallback)
}

/// Text outside a note, such as a folder introduction, follows the interface.
fn note_metrics(ctx: Option<&PreviewCtx>, cx: &App) -> NoteMetrics {
    let typography = ctx.map(|ctx| &ctx.style.typography);
    NoteMetrics {
        size: typography
            .and_then(|t| t.body_size)
            .unwrap_or(f32::from(cx.theme().font_size)),
        line_height: typography
            .and_then(|t| t.line_height)
            .unwrap_or(DEFAULT_LINE_HEIGHT),
    }
}

pub fn text_style(ctx: &PreviewCtx, cx: &App) -> gpui_kit::base::TextViewStyle {
    let theme = cx.theme();
    let radius = theme.semantic_tokens().radius.md;
    let mut table = StyleRefinement::default();
    table.corner_radii.top_left = Some(radius.into());
    table.corner_radii.top_right = Some(radius.into());
    table.corner_radii.bottom_left = Some(radius.into());
    table.corner_radii.bottom_right = Some(radius.into());
    let mut code_block = StyleRefinement {
        corner_radii: table.corner_radii.clone(),
        ..Default::default()
    };
    if let Some(color) = crate::theme::note_color("rista.code", cx) {
        code_block = code_block.bg(resolved_color(ctx, "muted.background", color));
    }
    let table_head_background = resolved_color(ctx, "table.head.background", theme.table_head);
    let table_head_foreground =
        resolved_color(ctx, "table.head.foreground", theme.table_head_foreground);
    let mut style = gpui_kit::base::TextViewStyle::default()
        .with_foreground(resolved_color(ctx, "foreground", theme.foreground))
        .with_muted_foreground(resolved_color(
            ctx,
            "muted.foreground",
            theme.muted_foreground,
        ))
        .with_link(resolved_color(ctx, "link", theme.link))
        .with_selection(resolved_color(ctx, "selection", theme.selection))
        .with_code_background(resolved_color(ctx, "muted.background", theme.muted))
        .with_border(resolved_color(ctx, "border", theme.border))
        .with_table(table)
        .with_table_head(
            StyleRefinement::default()
                .bg(table_head_background)
                .text_color(table_head_foreground),
        )
        .with_inline_code(gpui_kit::HighlightStyle {
            background_color: Some(resolved_color(ctx, "accent.background", theme.accent)),
            ..Default::default()
        })
        .with_dark(theme.is_dark());

    let typography = &ctx.style.typography;
    if typography.heading_sizes.is_some()
        || typography.heading_weights.is_some()
        || typography.heading_font.is_some()
    {
        let sizes = typography.heading_sizes.clone();
        let weights = typography.heading_weights.clone();
        let font = typography.heading_font.clone();
        style = style.with_heading(move |level| {
            let index = level.saturating_sub(1) as usize;
            let mut refinement = StyleRefinement::default();
            if let Some(size) = sizes
                .as_ref()
                .and_then(|sizes| sizes.get(index).and_then(|size| *size))
            {
                refinement = refinement.text_size(px(size));
            }
            if let Some(weight) = weights
                .as_ref()
                .and_then(|weights| weights.get(index).and_then(|weight| *weight))
            {
                refinement = refinement.font_weight(FontWeight(weight as f32));
            }
            if let Some(font) = font.as_ref() {
                refinement = refinement.font_family(font.clone());
            }
            refinement
        });
    }
    let gap = typography.paragraph_gap(note_metrics(Some(ctx), cx).size);
    style = style.with_paragraph_gap(rems(gap / f32::from(theme.font_size)));
    if let Some(family) = &typography.code_font {
        code_block = code_block.font_family(family.clone());
    }
    if let Some(size) = typography.code_size.or(typography.body_size) {
        code_block = code_block.text_size(px(size));
    }
    style.with_code_block(code_block.line_height(relative(typography.line_height.unwrap_or(1.5))))
}

/// A done task steps back so the open ones stand out.
pub(crate) fn done_style(ctx: &PreviewCtx, cx: &App) -> gpui_kit::base::TextViewStyle {
    let style = text_style(ctx, cx);
    let muted = style.muted_foreground();
    style.with_foreground(muted)
}

/// A link outside the paragraphs of a note, such as in a callout, a table, a
/// card or an answer, goes where the same link in a paragraph goes.
pub(crate) fn follow_link(
    workspace: &WeakEntity<crate::app::Workspace>,
) -> impl Fn(&SharedString, &ClickEvent, &mut Window, &mut App) + 'static {
    let workspace = workspace.clone();
    move |link, event, window, cx| {
        if !event.is_right_click() {
            crate::live_editor::LiveView::handle_link_click(
                workspace.clone(),
                link.clone(),
                window,
                cx,
            )
        }
    }
}

/// A click on a link does nothing else. The selection that the press began
/// ends here, since the view around it doesn't hear of the release.
pub(crate) fn keep_click(window: &mut Window, cx: &mut App) {
    gpui_kit::base::TextSelection::end(window, cx);
    cx.stop_propagation();
}

/// The Markdown inside a block. A screen reader has its text from the block's
/// plugin, as a part of the page.
pub fn styled_text_view(
    id: impl Into<ElementId>,
    markdown: impl Into<SharedString>,
    ctx: Option<&PreviewCtx>,
    cx: &App,
) -> gpui_kit::base::TextView {
    let view = gpui_kit::base::TextView::markdown(id, markdown).accessible(false);
    if let Some(ctx) = ctx {
        view.style(text_style(ctx, cx))
            .map(|view| ctx.style.typography.spaced(view))
            .selectable(!ctx.live_mode)
            .on_link_click(follow_link(&ctx.workspace))
            .when_some(ctx.style.typography.body_font.clone(), |view, font| {
                view.font_family(font)
            })
            .when_some(ctx.style.typography.body_size, |view, size| {
                view.text_size(px(size))
            })
            .when_some(ctx.style.typography.line_height, |view, line_height| {
                view.line_height(relative(line_height))
            })
    } else {
        view
    }
}

/// Where a custom block stands in its text. What is drawn inside it is named
/// by its place in the block, and a second block of the same kind would share
/// its state and be left out of what a screen reader is given.
fn own_id(node: &MarkdownNode) -> ElementId {
    let start = node.source_range().map_or(0, |range| range.start);
    ElementId::NamedInteger(node.name().to_owned().into(), start as u64)
}

/// Markdown extensions Rísta renders with. `doc_anchored` is true only
/// when the text being parsed is the document itself — nested fragment
/// renderers (callout/task/transclude bodies) pass false so plugins that
/// write back into the source (task checkboxes) stay doc-level only.
pub fn extensions(
    folds: &CalloutFolds,
    ctx: Option<&PreviewCtx>,
    doc_anchored: bool,
) -> MarkdownExtensions {
    let ext = MarkdownExtensions::default()
        .frontmatter()
        .plugin(PropertiesPlugin {
            folds: folds.clone(),
            ctx: ctx.cloned(),
        })
        .plugin(LocalImagePlugin {
            ctx: doc_anchored.then(|| ctx.cloned()).flatten(),
            language: ctx.map(|ctx| ctx.language).unwrap_or_default(),
        })
        .plugin(NoteIconPlugin)
        .plugin(CalloutPlugin::new(folds.clone(), ctx.cloned()))
        .plugin(LinkCardPlugin)
        .plugin(FootnoteRefPlugin { ctx: ctx.cloned() })
        .plugin(FootnoteDefPlugin {
            folds: folds.clone(),
            ctx: ctx.cloned(),
        });
    let ext = match ctx {
        Some(ctx) => ext
            .plugin(TagLinkPlugin { ctx: ctx.clone() })
            .plugin(WikiLinkPlugin { ctx: ctx.clone() })
            .plugin(BaseEmbedPlugin { ctx: ctx.clone() })
            .plugin(QueryEmbedPlugin { ctx: ctx.clone() })
            .plugin(PdfEmbedPlugin {
                ctx: ctx.clone(),
                block: true,
            })
            .plugin(PdfEmbedPlugin {
                ctx: ctx.clone(),
                block: false,
            })
            .plugin(CanvasEmbedPlugin {
                ctx: ctx.clone(),
                block: true,
            })
            .plugin(CanvasEmbedPlugin {
                ctx: ctx.clone(),
                block: false,
            })
            .plugin(MediaEmbedPlugin {
                ctx: ctx.clone(),
                block: true,
            })
            .plugin(MediaEmbedPlugin {
                ctx: ctx.clone(),
                block: false,
            })
            .plugin(ColumnBlockPlugin {
                ctx: ctx.clone(),
                folds: folds.clone(),
            })
            .plugin(TranscludePlugin {
                ctx: ctx.clone(),
                folds: folds.clone(),
                block: true,
            })
            .plugin(TranscludePlugin {
                ctx: ctx.clone(),
                folds: folds.clone(),
                block: false,
            })
            // Ordinary lists use our renderer only while a custom gap is set,
            // and hidden properties have no text.
            .parser_revision(
                u64::from(ctx.style.typography.list_spacing.is_some())
                    | u64::from(hides_properties(Some(ctx))) << 1,
            )
            .plugin(TaskListPlugin {
                ctx: Some(ctx.clone()),
                folds: folds.clone(),
                doc_anchored,
            }),
        None => ext,
    };
    // Cell-click editing writes back into the source document, so it
    // only intercepts tables at the top level — nested fragments keep
    // the built-in table rendering.
    let ext = match (doc_anchored, ctx) {
        (true, Some(ctx)) => ext.plugin(TablePlugin {
            ctx: ctx.clone(),
            folds: folds.clone(),
        }),
        _ => ext,
    };
    ext.plugin(MathPlugin)
        .plugin(MathBlockPlugin)
        .plugin(MermaidPlugin)
}

/// Preview byte offsets for reveal, and original source lines for the top-level rows of
/// the scrollable Preview. Derive both from the same Markdown parse.
#[derive(Default)]
pub struct Navigation {
    pub blocks: Vec<(usize, String)>,
    pub rows: Vec<usize>,
}

pub fn navigation_blocks(preview: &str, line_offsets: &[usize]) -> Navigation {
    fn collect(node: &markdown::mdast::Node, out: &mut Vec<(usize, String)>) {
        use markdown::mdast::Node;
        if matches!(node, Node::Heading(_) | Node::Paragraph(_) | Node::Code(_)) {
            if let Some(position) = node.position() {
                let text = node.to_string();
                if !text.trim().is_empty() {
                    out.push((position.start.offset, text));
                }
            }
        } else {
            for child in node.children().into_iter().flatten() {
                collect(child, out);
            }
        }
    }
    let mut options = markdown::ParseOptions::gfm();
    options.constructs.frontmatter = true;
    let mut out = Navigation::default();
    if let Ok(node) = crate::markdown_tree::to_mdast(preview, &options) {
        collect(&node, &mut out.blocks);
        out.rows = node
            .children()
            .into_iter()
            .flatten()
            // Removed comment lines can share an offset. The last matching
            // line is the one that contributed the visible block.
            .filter_map(|block| block.position())
            .map(|p| line_offsets.partition_point(|&offset| offset <= p.start.offset))
            .collect();
    }
    out
}

pub fn match_navigation_blocks(blocks: &[(usize, String)], rendered: &str) -> Vec<(usize, usize)> {
    let mut cursor = 0;
    blocks
        .iter()
        .filter_map(|(source, text)| {
            let start = rendered[cursor..].find(text.as_str())? + cursor;
            cursor = start + text.len();
            Some((*source, start))
        })
        .collect()
}

pub fn headings(source: &str) -> Vec<(usize, usize, String)> {
    fn collect(node: &markdown::mdast::Node, out: &mut Vec<(usize, usize, String)>) {
        if let markdown::mdast::Node::Heading(heading) = node {
            if let Some(position) = &heading.position {
                out.push((
                    position.start.line,
                    heading.depth as usize,
                    node.to_string(),
                ));
            }
        }
        for child in node.children().into_iter().flatten() {
            collect(child, out);
        }
    }
    let mut options = markdown::ParseOptions::gfm();
    options.constructs.frontmatter = true;
    let mut out = Vec::new();
    if let Ok(node) = crate::markdown_tree::to_mdast(source, &options) {
        collect(&node, &mut out);
    }
    out
}

/// Obsidian's highlight-color emoji, in menu order: `==🔴text==`.
pub const HIGHLIGHT_COLORS: [(&str, &str); 6] = [
    ("🔴", "Red"),
    ("🟠", "Orange"),
    ("🟡", "Yellow"),
    ("🟢", "Green"),
    ("🔵", "Blue"),
    ("🟣", "Purple"),
];

/// `<mark>` backgrounds as `#rrggbbaa` — theme colors, translucent so
/// the text stays readable: `plain` for `==text==` (the source view's
/// warning wash), `colors` for `HIGHLIGHT_COLORS`. Empty = the
/// renderer's own default.
#[derive(Clone, Default)]
pub struct MarkColors {
    plain: String,
    colors: [String; 6],
}

impl MarkColors {
    pub fn from_theme(theme: &gpui_kit::component::theme::ThemeColor) -> Self {
        let hex = |c: Hsla| {
            let c = c.to_rgb();
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            format!("#{:02x}{:02x}{:02x}59", byte(c.r), byte(c.g), byte(c.b))
        };
        Self {
            plain: hex(theme.warning),
            colors: highlight_palette(theme).map(hex),
        }
    }
}

/// The theme colors behind `HIGHLIGHT_COLORS`, opaque. There is no
/// orange token, so orange sits halfway between red and yellow.
pub fn highlight_palette(theme: &gpui_kit::component::theme::ThemeColor) -> [Hsla; 6] {
    let (red, yellow) = (theme.red.to_rgb(), theme.yellow.to_rgb());
    let orange = Rgba {
        r: (red.r + yellow.r) / 2.0,
        g: (red.g + yellow.g) / 2.0,
        b: (red.b + yellow.b) / 2.0,
        a: 1.0,
    };
    [
        theme.red,
        orange.into(),
        theme.yellow,
        theme.green,
        theme.blue,
        theme.magenta,
    ]
}

pub fn preprocess(
    source: &str,
    doc_path: &Path,
    vault_root: Option<&Path>,
    image_resolver: &dyn Fn(&str) -> Option<PathBuf>,
    marks: &MarkColors,
) -> String {
    preprocess_mapped(source, doc_path, vault_root, image_resolver, marks).0
}

pub fn preprocess_mapped(
    source: &str,
    doc_path: &Path,
    vault_root: Option<&Path>,
    image_resolver: &dyn Fn(&str) -> Option<PathBuf>,
    marks: &MarkColors,
) -> (String, Vec<usize>) {
    let (text, lines, _) =
        preprocess_with_images(source, doc_path, vault_root, image_resolver, marks);
    (text, lines)
}

pub(crate) fn preprocess_with_images(
    source: &str,
    doc_path: &Path,
    vault_root: Option<&Path>,
    image_resolver: &dyn Fn(&str) -> Option<PathBuf>,
    marks: &MarkColors,
) -> (String, Vec<usize>, Vec<crate::image_resize::SourceImage>) {
    use crate::document::{literal_lines, Literal};
    // A byte order mark is no text, and in front of properties it hides them.
    let text = source.strip_prefix('\u{feff}').unwrap_or(source);
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let literal = literal_lines(&lines);
    let mut out = String::with_capacity(source.len() + 128);
    let ends_properties = |line: &&str| matches!(line.trim_end(), "---" | "...");
    let has_properties = lines.iter().skip(1).any(ends_properties);
    let mut in_frontmatter = false;
    let mut in_comment = false;
    let mut in_columns = false;
    let mut line_offsets = Vec::new();
    let mut images = Vec::new();
    let mut source_offset = source.len() - text.len();

    for (index, line) in lines.into_iter().enumerate() {
        let in_formula = matches!(literal[index], Some(Literal::Formula(_)));
        let line_start = source_offset;
        source_offset += line.len();
        line_offsets.push(out.len());
        let trimmed = line.trim_start();
        // YAML frontmatter is untouched — wikilinks in `banner:` etc. are data.
        if index == 0 && line.trim_end() == "---" {
            in_frontmatter = has_properties;
        }
        if in_frontmatter {
            out.push_str(line);
            in_frontmatter = index == 0 || !ends_properties(&line);
            continue;
        }
        // Fenced code blocks are untouched.
        if matches!(literal[index], Some(Literal::Code(_))) {
            out.push_str(line);
            continue;
        }

        // `::: columns` fenced divs (the the reference editor Columns plugin's
        // syntax) → a `columns` code fence the ColumnBlockPlugin
        // splits into side-by-side nested markdown. `::: column`
        // lines are column separators; a bare `:::` closes.
        if in_columns {
            if trimmed.trim_end() == ":::" {
                in_columns = false;
                out.push_str("```\n");
            } else if colon_fence(trimmed).is_some_and(|n| n == "column") {
                out.push_str(":::colsep:::\n");
            } else {
                append_rewritten(
                    &mut out,
                    &mut images,
                    line_start,
                    rewrite_line(
                        line,
                        in_formula,
                        doc_path,
                        vault_root,
                        image_resolver,
                        marks,
                        &mut in_comment,
                    ),
                );
            }
            continue;
        }
        if colon_fence(trimmed).is_some_and(|n| n == "columns") {
            in_columns = true;
            out.push_str("```columns\n");
            continue;
        }

        let line = rewrite_line(
            line,
            in_formula,
            doc_path,
            vault_root,
            image_resolver,
            marks,
            &mut in_comment,
        );
        append_rewritten(&mut out, &mut images, line_start, line);
    }
    if in_columns {
        out.push_str("```\n");
    }
    line_offsets.push(out.len());
    (out, line_offsets, images)
}

fn append_rewritten(
    out: &mut String,
    images: &mut Vec<crate::image_resize::SourceImage>,
    source_start: usize,
    (text, spans): (String, Vec<crate::image_resize::SourceImage>),
) {
    images.extend(spans.into_iter().map(|mut span| {
        span.source = span.source.start + source_start..span.source.end + source_start;
        span.preview = span.preview.start + out.len()..span.preview.end + out.len();
        span
    }));
    out.push_str(&text);
}

/// `::: name` fence marker — accepts `::: columns`, `:::columns` and
/// Pandoc-style `::: {.columns}`. A bare `:::` yields `None`.
#[cfg(test)]
mod navigation_tests {
    use super::{
        headings, match_navigation_blocks, navigation_blocks, parse_tag_link, preprocess_mapped,
        slice_section, Transclude,
    };

    #[test]
    fn a_callout_and_the_properties_never_share_a_fold() {
        let folds = super::CalloutFolds::default();
        // Live renders each block on its own, so each callout starts at 0.
        let (first, second) = (folds.for_quote(0), folds.for_quote(1));
        first.toggle(0, false);
        assert!(first.is_folded(0, false));
        assert!(!second.is_folded(0, false));
        // Preview keys a callout by its offset in the note.
        assert!(!folds.is_folded(0, false));

        folds.open_properties();
        assert!(first.is_folded(0, false));
        assert!(!first.is_folded(super::PROPERTIES_FOLD, true));
        first.toggle(super::PROPERTIES_FOLD, true);
        assert!(folds.is_folded(super::PROPERTIES_FOLD, true));
    }

    #[test]
    fn a_picture_that_is_not_shown_says_why_with_its_name() {
        use crate::settings::Language::{English, Norwegian};
        for url in [
            "missing.png",
            "//192.0.2.1/x.png",
            "C:\\x.png",
            "a/b: c.png",
        ] {
            assert!(super::names_a_file(url), "{url}");
        }
        for url in [
            "",
            "data:image/png;base64,AA",
            "https://a.no/x.png",
            "wiki:x",
        ] {
            assert!(!super::names_a_file(url), "{url}");
        }
        let broken = std::env::temp_dir().join("Low tide.png");
        let broken = url::Url::from_file_path(broken).unwrap();
        for (url, english, norwegian) in [
            (
                "img/Low%20tide.png",
                "File not found: img/Low tide.png",
                "Fant ikke filen: img/Low tide.png",
            ),
            (
                "file://192.0.2.1/share/y.png",
                "File not found: file://192.0.2.1/share/y.png",
                "Fant ikke filen: file://192.0.2.1/share/y.png",
            ),
            (
                broken.as_str(),
                "Can't show this picture: Low tide.png",
                "Kan ikke vise bildet: Low tide.png",
            ),
            (
                "https://a.no/x.png",
                "Can't show this picture: https://a.no/x.png",
                "Kan ikke vise bildet: https://a.no/x.png",
            ),
            (
                "https://example.invalid/along-the-whole-coast/and-back-again/pier.png",
                "Can't show this picture: https://example.invalid/…and-back-again/pier.png",
                "Kan ikke vise bildet: https://example.invalid/…and-back-again/pier.png",
            ),
        ] {
            assert_eq!(super::image_problem(url, English), english);
            assert_eq!(super::image_problem(url, Norwegian), norwegian);
        }
    }

    #[test]
    fn folded_properties_show_values_and_skip_the_ones_seen_elsewhere() {
        let yaml = "title: The last ferry\ncover: coast.svg\nstatus: draft\ntags: [fieldwork, '#islands']\nrelated: ['[[Places/Herføl]]']\npinned: true\ndone: false\nrating: 4.50\nempty: ''\ndue: 2026-12-03\nsailed: 2025-06-14T07:40:00\nversion: 2026-12\n";
        let entries = super::prop_entries(yaml);
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let english = crate::settings::Language::English;
        let tags = super::property_tags(&entries, today, english, None);
        // A value says whose it is. A tag, a link and a ticked box do not need to.
        assert_eq!(
            tags.iter().map(|t| t.text()).collect::<Vec<_>>(),
            [
                "status draft",
                "fieldwork",
                "islands",
                "Herføl",
                "pinned",
                "rating 4.50",
                "due tomorrow",
                "sailed 14 Jun 2025 07:40",
                "version 2026-12",
            ]
        );
        assert_eq!(tags[3].link.as_deref(), Some("Places/Herføl"));
        assert_eq!(tags[0].edit, "draft");
        // The date is written for the reader. The box still edits what the note holds.
        assert_eq!(tags[6].label, "tomorrow");
        assert_eq!(tags[6].edit, "2026-12-03");
        assert_eq!(tags[6].written.as_deref(), Some("2026-12-03"));
        assert_eq!(tags[0].written, None);

        let norwegian = crate::settings::Language::Norwegian;
        let tags = super::property_tags(&entries, today, norwegian, None);
        assert_eq!(tags[6].text(), "due i morgen");
        assert_eq!(tags[7].text(), "sailed 14. jun 2025 07:40");
        // A daily note leaves out the day its name already says, and no other.
        let own = super::note_day(std::path::Path::new("Journal/2026-12-03.md"));
        assert_eq!(own, chrono::NaiveDate::from_ymd_opt(2026, 12, 3));
        let dated = |key: &str, day: &str| {
            (
                key.to_owned(),
                day.to_owned(),
                day.to_owned(),
                None::<Vec<String>>,
                super::assets::IconName::Calendar,
            )
        };
        let daily = [
            dated("date", "2026-12-03"),
            dated("due", "2026-12-03"),
            dated("Created", "2026-12-01"),
        ];
        let read = |own| {
            super::property_tags(&daily, today, english, own)
                .iter()
                .map(|tag| tag.text())
                .collect::<Vec<_>>()
        };
        assert_eq!(read(own), ["due tomorrow", "Created yesterday"]);
        // A tag has one line. The rest of the value is one hover away.
        let long = super::prop_entries("summary: |\n  First line\n\n  Second\tline\n");
        let tags = super::property_tags(&long, today, english, None);
        assert_eq!(tags[0].text(), "summary First line Second line");
        let whole = "First line\n\nSecond\tline\n";
        assert_eq!(tags[0].written.as_deref(), Some(whole));
        assert_eq!(tags[0].edit, whole);
        assert_eq!(read(None).len(), 3);
        assert_eq!(super::note_day(std::path::Path::new("Plan.md")), None);
        // A click on a tag looks for it in the index, which has the value.
        assert_eq!(super::prop_entries("tags: [1.10, sea]")[0].2, "1.1, sea");
        assert_eq!(super::prop_entries("list: [1.10, sea]")[0].2, "1.10, sea");
        // Nearly a day, and the last of its ten bytes is half a letter.
        assert_eq!(super::prop_entries("due: 2026-12-1å")[0].1, "2026-12-1å");
        // Thirteen is no month, so the value stays as written.
        assert_eq!(super::prop_date("2026-13-01", today, english), None);
        // What follows the day is a time, or the value is not only a date.
        let tomorrow = Some("tomorrow 07:40".to_owned());
        assert_eq!(
            super::prop_date("2026-12-03T07:40:12Z", today, english),
            tomorrow
        );
        assert_eq!(
            super::prop_date("2026-12-03 07:40+01:00", today, english),
            tomorrow
        );
        assert_eq!(
            super::prop_date("2026-12-03 to 2026-12-10", today, english),
            None
        );
        assert_eq!(
            super::prop_date("2026-12-03 (tentative)", today, english),
            None
        );
        assert_eq!(
            super::prop_date("2026-12-03 07:40 or later", today, english),
            None
        );
    }

    #[test]
    fn table_columns_fit_their_longest_cell_and_word() {
        let row = |cells: &[&str]| cells.iter().map(|c| c.to_string()).collect::<Vec<_>>();
        let prose = "Cross on the morning boat and follow the granite paths";
        let rows = [row(&["Day", "Plan"]), row(&["12", prose, "Skjærhalden"])];
        let columns: Vec<_> = super::table_columns(&rows)
            .iter()
            .map(|c| (c.share, c.word))
            .collect();
        assert_eq!(columns, [(8., 3.), (48., 7.), (11., 11.)]);
        assert!(super::table_columns(&[]).is_empty());
    }

    #[test]
    fn list_gap_preserves_relative_indentation_when_reparsing_items() {
        for (source, column, task, expected) in [
            ("- Parent\n    - Child", 0, false, "Parent\n  - Child"),
            (
                "10. Parent\n\n    next\n\n        code",
                0,
                false,
                "Parent\n\nnext\n\n    code",
            ),
            ("- [x] Done\n    - Child", 0, true, "Done\n  - Child"),
            ("+ A\r\n    B\r\nC", 2, false, "A\r\nB\r\nC"),
            ("* A\n\t- B", 0, false, "A\n  - B"),
            ("-     code\n      more", 0, false, "    code\n    more"),
        ] {
            let body = super::list_item_body(source, column, task).unwrap();
            assert_eq!(body, expected, "{source:?}");
        }
    }

    #[test]
    fn native_nested_image_embeds_round_trip_through_markdown() {
        let root = std::env::temp_dir().canonicalize().unwrap();
        let image = root.join("Vault #1").join("Bilder").join("Øya (1) 50%.png");
        let output = super::render_embed("Bilder/Øya (1) 50%.png|60", &root, &|_| {
            Some(image.clone())
        });
        let ast = markdown::to_mdast(&output, &markdown::ParseOptions::default()).unwrap();
        let markdown::mdast::Node::Image(node) = &ast.children().unwrap()[0].children().unwrap()[0]
        else {
            panic!("missing image in {output}");
        };
        assert_eq!(node.title.as_deref(), Some("rista:60"));
        assert_eq!(
            crate::cli::parse_file_url(&node.url).unwrap(),
            crate::native_path::desktop(&image)
        );
        assert!(!node.url.contains(['(', ')', '#', ' ', '\\']));
    }

    #[test]
    fn image_resize_source_map_tracks_duplicate_images_after_rewrites() {
        let source = "---\nbanner: '![[skip.png]]'\n---\n#tag ø ![[pic.png|60]] ![[pic.png|60]] ![alt|50](https://example.invalid/pic(1).png \"a ) title\")\n`![[code.png]]` \\![[escaped.png]] %% ![[hidden.png]] %%\n```\n![[fenced.png]]\n```\n";
        let marks = super::MarkColors {
            plain: String::new(),
            colors: std::array::from_fn(|_| String::new()),
        };
        let (rendered, _, spans) = super::preprocess_with_images(
            source,
            std::path::Path::new("/vault/note.md"),
            Some(std::path::Path::new("/vault")),
            &|name| Some(std::path::Path::new("/vault").join(name)),
            &marks,
        );
        assert_eq!(spans.len(), 3);
        assert_eq!(&source[spans[0].source.clone()], "![[pic.png|60]]");
        assert_eq!(&source[spans[1].source.clone()], "![[pic.png|60]]");
        assert!(spans[0].source.end <= spans[1].source.start);
        for span in &spans {
            assert_eq!(&rendered[span.preview.clone()], span.rendered);
        }
        fn collect(node: &markdown::mdast::Node, spans: &mut Vec<std::ops::Range<usize>>) {
            if let markdown::mdast::Node::Image(image) = node {
                let p = image.position.as_ref().unwrap();
                spans.push(p.start.offset..p.end.offset);
            }
            for child in node.children().into_iter().flatten() {
                collect(child, spans);
            }
        }
        let tree = markdown::to_mdast(&rendered, &markdown::ParseOptions::default()).unwrap();
        let mut parsed = Vec::new();
        collect(&tree, &mut parsed);
        assert_eq!(
            parsed,
            spans.iter().map(|s| s.preview.clone()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn boards_sounds_and_films_embed_through_views_of_their_own() {
        use super::{render_embed, FileEmbed};
        use std::path::{Path, PathBuf};
        let none = |_: &str| -> Option<PathBuf> { None };
        let dir = Path::new("/vault");
        let read = |inner: &str, scheme: &str| {
            let rendered = render_embed(inner, dir, &none);
            let tree = markdown::to_mdast(&rendered, &markdown::ParseOptions::default()).unwrap();
            let paragraph = tree.children().unwrap().first().unwrap();
            FileEmbed::parse(paragraph, scheme, true).map(|embed| (embed.target, embed.height))
        };
        assert_eq!(
            read("Boards/Sea plan.canvas|320", "rista-canvas"),
            Some(("Boards/Sea plan.canvas".to_string(), Some(320.)))
        );
        assert_eq!(
            read("tide.MP3", "rista-media"),
            Some(("tide.MP3".to_string(), None))
        );
        assert_eq!(
            read("crossing.mov|640x360", "rista-media"),
            Some(("crossing.mov".to_string(), Some(360.)))
        );
        assert_eq!(read("tide.mp3", "rista-canvas"), None);
        // A picture and a note are embedded as they were.
        assert_eq!(
            render_embed("chart.png", dir, &none),
            "[chart](missing:chart.png)"
        );
        assert_eq!(render_embed("Plan", dir, &none), "![](<transclude:Plan>)");
        // Windows would connect to the server to find these.
        #[cfg(windows)]
        for target in ["//server/share/chart.png", r"\\server\share\chart.png"] {
            let looked = |_: &str| -> Option<PathBuf> { panic!("looked for {target}") };
            let rendered = render_embed(target, dir, &looked);
            assert!(rendered.contains("missing:"), "{rendered}");
            assert!(super::resolve_banner_value(target, dir, &looked).is_none());
        }
    }

    #[test]
    fn a_bar_in_a_table_is_no_part_of_a_name() {
        let found = std::env::temp_dir().join("tide.png");
        let rendered = |embed: &str| {
            let look = |name: &str| (name == "tide.png").then(|| found.clone());
            super::render_embed(embed, std::path::Path::new("/vault"), &look)
        };
        for (cell, elsewhere) in [
            (r"tide.png\|60", "tide.png|60"),
            (r"tide.png\|The pier\|60x20", "tide.png|The pier|60x20"),
            (r"gone.png\|60", "gone.png|60"),
        ] {
            assert_eq!(rendered(cell), rendered(elsewhere), "{cell}");
        }
        let row = r"| [[Plan\|The plan]] | [[Plan#Next\|then]] |";
        let marks = Default::default();
        assert_eq!(
            super::preprocess(row, Path::new("/v/n.md"), None, &|_| None, &marks),
            "| [The plan](wiki:Plan) | [then](wiki:Plan#Next) |"
        );
        // The bar stays in the address of a note, where the table reads it.
        assert_eq!(rendered(r"Plan\|200"), r"![](<transclude:Plan\|200>)");
    }

    /// The link reads the name of the file and holds its address, whatever is
    /// in the name and whatever comes after it on the line.
    #[test]
    fn a_missing_file_is_a_link_whatever_its_name_holds() {
        use markdown::mdast::Node;
        let rendered = |embed: &str| {
            let dir = std::path::Path::new("/vault");
            super::render_embed(embed, dir, &|_| None)
        };
        let read = |embed: &str, constructs: markdown::Constructs| {
            let options = markdown::ParseOptions {
                constructs,
                ..markdown::ParseOptions::gfm()
            };
            let line = format!("See {} and `code` $x$ ] ) >", rendered(embed));
            let note = format!("{line}\n\n[b]: /url\n[^1]: Foot.\n");
            let tree = markdown::to_mdast(&note, &options).unwrap();
            let line = tree.children().unwrap()[0].children().unwrap();
            let Node::Link(link) = &line[1] else {
                panic!("{embed}: {line:?}");
            };
            (link.url.clone(), link.children.clone())
        };
        let math = || markdown::Constructs {
            math_text: true,
            ..markdown::Constructs::gfm()
        };
        for stem in [
            "chart",
            "not here",
            "a [b] c",
            "a ] b",
            "[^1]",
            "low (tide) )",
            "a<b>c",
            "<i>x",
            "50% off",
            "100%25",
            "v1.2 #3",
            "a\\_b\\c",
            "*sea* and _pier_",
            "R&amp;D & co",
            "one ` tick",
            "cost $5",
            "www.a.no",
            "~~kari@a.no~~",
            "Ålesund brygge ❄ 海",
        ] {
            for constructs in [markdown::Constructs::gfm(), math()] {
                let (url, label) = read(&format!("{stem}.png|300"), constructs);
                assert_eq!(url, format!("missing:{stem}.png"));
                // On Windows `\` ends a folder.
                let name = if cfg!(windows) {
                    stem.rsplit('\\').next().unwrap()
                } else {
                    stem
                };
                assert!(
                    matches!(&label[..], [Node::Text(text)] if text.value == name),
                    "{stem}: {label:?}"
                );
            }
        }
        // What read well is written as before.
        assert_eq!(rendered("tide_2.png"), "[tide_2](missing:tide_2.png)");
        // A caption keeps its emphasis, unless it breaks the link.
        assert_eq!(
            rendered("not here.png|The *old* `pier` [1]|20"),
            "[The *old* `pier` [1]](<missing:not here.png>)"
        );
        for caption in ["a ] *b*", r"to the end\"] {
            let (_, label) = read(&format!("x.png|{caption}"), math());
            assert!(matches!(&label[..], [Node::Text(text)] if text.value == caption));
        }
    }

    #[test]
    fn a_sound_beside_a_note_is_found_only_inside_the_vault() {
        use super::beside_in_vault;
        let top = std::env::temp_dir().join(format!("rista-beside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let vault = top.join("vault");
        std::fs::create_dir_all(vault.join("Notes")).unwrap();
        let note = vault.join("Notes/Log.md");
        for file in [
            note.clone(),
            vault.join("Notes/tide.mp3"),
            top.join("outside.mp3"),
        ] {
            std::fs::write(file, "x").unwrap();
        }
        let found = |target: &str| beside_in_vault(&vault, &note, target);
        assert_eq!(
            found("tide.mp3"),
            Some(vault.join("Notes/tide.mp3").canonicalize().unwrap())
        );
        assert_eq!(found("../Notes/tide.mp3"), found("tide.mp3"));
        // Neither `..`, a path from the root of the disk, a folder nor a
        // missing file names a sound.
        let outside = top.join("outside.mp3");
        assert_eq!(found("../../outside.mp3"), None);
        assert_eq!(found(outside.to_str().unwrap()), None);
        assert_eq!(found("../Notes"), None);
        assert_eq!(found("missing.mp3"), None);
        std::fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn block_embeds_resolve_inline_and_standalone_ids() {
        let text = "intro\n\npara one\npara two ^p1\n\n> quote a\n> quote b\n\n^q1\n\nafter";
        assert_eq!(
            slice_section(text, "^p1").as_deref(),
            Some("para one\npara two")
        );
        assert_eq!(
            slice_section(text, "^q1").as_deref(),
            Some("> quote a\n> quote b")
        );
        let tail = "| a |\n|---|\n| 1 |\n\n^t1";
        assert_eq!(
            slice_section(tail, "^t1").as_deref(),
            Some("| a |\n|---|\n| 1 |")
        );
    }

    #[test]
    fn a_block_id_is_hidden_only_where_a_link_can_name_it() {
        for (line, shown, id) in [
            ("Fotnote a ^x b og ^y^ slutt.", None, None),
            ("So (a + b)^2", None, None),
            ("| a ^x | b |", None, None),
            ("Text ^x.", None, None),
            ("Text ^id", Some("Text"), Some("id")),
            ("Text ^x b ^blå-1  ", Some("Text ^x b  "), Some("blå-1")),
            ("- [ ] Call ^my_id", Some("- [ ] Call"), Some("my_id")),
            ("\t^id", Some("\t"), Some("id")),
        ] {
            let marks = super::MarkColors::default();
            let rendered = super::preprocess(line, Path::new("/v/n.md"), None, &|_| None, &marks);
            assert_eq!(rendered, shown.unwrap_or(line));
            // What a link finds, and what the note says it has.
            for name in ["x", "y", "2", "id", "blå-1", "my_id"] {
                let found = super::block_lines(&[line], name).is_some();
                assert_eq!(found, id == Some(name), "{line:?} {name}");
            }
            let block = crate::document::block_candidates(line).remove(0);
            assert_eq!(block.id.as_deref(), id, "{line:?}");
        }
    }

    #[test]
    fn a_formula_over_several_lines_keeps_its_exponents() {
        let shown = |note: &str| {
            let marks = super::MarkColors::default();
            super::preprocess(note, Path::new("/v/n.md"), None, &|_| None, &marks)
        };
        for formula in [
            "$$\nx ^2\n$$",
            "$$\n- x ^2\n\n+ y ^2\n$$",
            "$$ a ^2\n+ b ^2\n$$",
            "$$\\begin{aligned}\na ^2\n\\end{aligned}$$",
            "> $$\n> x ^2\n> $$",
            "1. $$\n   x ^2\n   $$",
        ] {
            assert_eq!(shown(formula), formula);
            // The text after it still has its ids, and so has the formula.
            let note = format!("{formula}\n\nText ^id\n\n{formula} ^two\n");
            assert_eq!(shown(&note), format!("{formula}\n\nText\n\n{formula}\n"));
            let lines: Vec<&str> = note.lines().collect();
            let at = formula.lines().count() + 1;
            assert_eq!(super::block_lines(&lines, "id"), Some((at, at)));
            let last = lines.len() - 1;
            assert_eq!(super::block_lines(&lines, "two"), Some((at + 2, last)));
        }
        // One `$$` too many, or one in code, is no formula.
        for text in [
            "> $$\n\n$$\nx ^2\n$$\n\nText",
            "> ```\n\n$$\nx ^2\n$$\n\nText",
            "It costs $$\n\nText",
            "$$ or so\n\nText",
            "- ```\n  $$\n  ```\n- Text",
        ] {
            assert_eq!(shown(&format!("{text} ^id")), text);
        }
        // Code between two of them is still code.
        let code = "$$ or so\n\n```\n[[x]]\n```\n\n$$\n";
        assert_eq!(shown(code), code);
    }

    #[test]
    fn the_text_after_code_keeps_its_links_and_its_id() {
        for code in [
            "```md\n> ```js\n> x\n> ```\n```",
            "- ``` starts code",
            "- ```\n  x\n- next",
            "1. Text\n\n   ~~~\n   x",
            "Text\n\n    ```\n    x\n    ```",
            "> - ```\n>   x",
            "[^1]: ```\n    x",
            "---\nabout: |\n  ```\n---",
        ] {
            let marks = super::MarkColors::default();
            let note = format!("{code}\n\nSee [[Other]] and #tag ^p\n");
            assert_eq!(
                super::preprocess(&note, Path::new("/v/n.md"), None, &|_| None, &marks),
                format!("{code}\n\nSee [Other](wiki:Other) and [#tag](tag:tag)\n")
            );
            let lines: Vec<&str> = note.lines().collect();
            let last = lines.len() - 1;
            assert_eq!(
                super::block_lines(&lines, "p"),
                Some((last, last)),
                "{code}"
            );
        }
    }

    #[test]
    fn a_link_finds_a_block_before_a_sign_in_code_or_a_formula() {
        let lines = ["```", "a ^2", "```", "", "$$", "b ^2", "$$", "", "Area ^2"];
        assert_eq!(super::block_lines(&lines, "2"), Some((8, 8)));
        // With nothing else to find it goes where it went before.
        assert_eq!(super::block_lines(&lines[..4], "2"), Some((0, 2)));
    }

    #[test]
    fn custom_tag_link_label_is_separate_from_search_target() {
        let source = "[Important](tag:work)";
        let ast = markdown::to_mdast(source, &markdown::ParseOptions::gfm()).unwrap();
        let link = &ast.children().unwrap()[0].children().unwrap()[0];
        let tag = parse_tag_link(link, 0).unwrap();

        assert_eq!(tag.label, "Important");
        assert_eq!(tag.tag, "work");
    }

    #[test]
    fn standalone_transclusions_use_block_layout_without_consuming_neighbors() {
        let ast = markdown::to_mdast(
            "![Child](transclude:Child#heading)",
            &markdown::ParseOptions::gfm(),
        )
        .unwrap();
        let paragraph = &ast.children().unwrap()[0];
        let embed = Transclude::parse(paragraph, true).unwrap();
        assert_eq!(embed.target, "Child#heading");
        assert!(embed.height.is_none());

        let ast = markdown::to_mdast(
            "Before ![Child](transclude:Child) after",
            &markdown::ParseOptions::gfm(),
        )
        .unwrap();
        let paragraph = &ast.children().unwrap()[0];
        assert!(Transclude::parse(paragraph, true).is_none());
        let inline = &paragraph.children().unwrap()[1];
        assert_eq!(Transclude::parse(inline, false).unwrap().target, "Child");

        let ast = markdown::to_mdast(
            "![Picture](file:///picture.png)",
            &markdown::ParseOptions::gfm(),
        )
        .unwrap();
        assert!(Transclude::parse(&ast.children().unwrap()[0], true).is_none());
    }

    use std::path::Path;

    #[test]
    fn pdf_standalone_embeds_use_block_layout_without_consuming_inline_text() {
        let source = "![](<rista-pdf:embed?target=Small.pdf>)\n\nBefore ![](<rista-pdf:embed?target=Small.pdf>) after\n\n![image](image.png)";
        let ast = markdown::to_mdast(source, &markdown::ParseOptions::default()).unwrap();
        let paragraphs = ast.children().unwrap();
        let block = super::PdfEmbed::parse_block(&paragraphs[0], 100).unwrap();
        assert_eq!(
            block,
            super::PdfEmbed::parse(&paragraphs[0].children().unwrap()[0], 100).unwrap()
        );
        assert!(super::PdfEmbed::parse_block(&paragraphs[1], 0).is_none());
        assert!(super::PdfEmbed::parse_block(&paragraphs[2], 0).is_none());
    }

    #[test]
    fn pdf_repeated_embeds_have_distinct_stable_occurrence_keys() {
        let source =
            "![](<rista-pdf:embed?target=Small.pdf>)\n\n![](<rista-pdf:embed?target=Small.pdf>)";
        let ast = markdown::to_mdast(source, &markdown::ParseOptions::default()).unwrap();
        let images = ast
            .children()
            .unwrap()
            .iter()
            .flat_map(|node| node.children().into_iter().flatten())
            .collect::<Vec<_>>();
        let first = super::PdfEmbed::parse(images[0], 0).unwrap();
        let repeated = super::PdfEmbed::parse(images[1], 0).unwrap();
        assert_eq!(first.target, repeated.target);
        assert_ne!(first, repeated);
        assert_eq!(first, super::PdfEmbed::parse(images[0], 0).unwrap());
        assert_ne!(first, super::PdfEmbed::parse(images[0], 100).unwrap());
    }

    #[test]
    fn pdf_embeds_keep_unicode_paths_and_page_options_outside_code() {
        let source = "![[attachments/Årsrapport 2026.pdf#page=3&height=400]]\n\n`![[ignored.pdf]]`\n\n```text\n![[ignored.pdf]]\n```\n";
        let (rendered, _) = preprocess_mapped(
            source,
            Path::new("/vault/Note.md"),
            Some(Path::new("/vault")),
            &|_| None,
            &super::MarkColors::default(),
        );
        let raw = rendered
            .split("![](<")
            .nth(1)
            .unwrap()
            .split(">)")
            .next()
            .unwrap();
        let url = url::Url::parse(raw).unwrap();
        assert_eq!(url.scheme(), "rista-pdf");
        assert_eq!(
            url.query_pairs()
                .find(|(key, _)| key == "target")
                .unwrap()
                .1,
            "attachments/Årsrapport 2026.pdf#page=3&height=400"
        );
        assert_eq!(rendered.matches("rista-pdf:").count(), 1);
        assert!(rendered.contains("`![[ignored.pdf]]`"));
    }

    #[test]
    fn source_blocks_map_to_rendered_text_not_markdown_offsets() {
        let source = "# Øgård\n\n**Bold** and [a link](note.md).\n\n## Øgård\n";
        let rendered = "Øgård\nBold and a link.\nØgård\n";
        let (text, offsets) = preprocess_mapped(
            source,
            Path::new("/vault/note.md"),
            None,
            &|_| None,
            &Default::default(),
        );
        let mapped = match_navigation_blocks(&navigation_blocks(&text, &offsets).blocks, rendered);
        assert_eq!(
            mapped,
            vec![
                (0, 0),
                (
                    source.find("**Bold").unwrap(),
                    rendered.find("Bold").unwrap()
                ),
                (
                    source.rfind("##").unwrap(),
                    rendered.rfind("Øgård").unwrap()
                )
            ]
        );
    }

    #[test]
    fn heading_outline_handles_setext_fences_and_frontmatter() {
        assert_eq!(
            headings("---\nlabel: x\n---\nTitle\n=====\n~~~\n# Not a heading\n~~~\n## Real"),
            vec![(4, 1, "Title".into()), (9, 2, "Real".into())]
        );
    }

    #[test]
    fn a_line_on_top_is_no_properties_when_none_end() {
        let note = Path::new("/vault/note.md");
        let shown = |source| super::preprocess(source, note, None, &|_| None, &Default::default());
        assert!(shown("---\n[[Other]]\n---\n").contains("[[Other]]"));
        assert!(!shown("---\n\n[[Other]]\n").contains("[[Other]]"));
        assert!(!shown("---\n\n[[Other]]\n\n- So:\n\n  ---\n").contains("[[Other]]"));
        assert!(!shown(" ---\n\n[[Other]]\n\n---\n").contains("[[Other]]"));
    }

    #[test]
    fn preview_rows_follow_source_lines_after_multiline_comments() {
        let source = "# Først\n\n%% hidden\nmore\nend %%\n\n## Neste\n\nText";
        let (text, offsets) = preprocess_mapped(
            source,
            Path::new("/vault/note.md"),
            None,
            &|_| None,
            &Default::default(),
        );
        assert!(text[offsets[6]..].starts_with("## Neste"));
        assert_eq!(navigation_blocks(&text, &offsets).rows, [1, 7, 9]);
    }

    #[test]
    fn preview_offsets_survive_expansion_hidden_comments_and_unicode() {
        let (text, offsets) = preprocess_mapped(
            "[[a|A]]\n%% hidden %%\n## Øgård\n",
            Path::new("/vault/note.md"),
            Some(Path::new("/vault")),
            &|_| None,
            &Default::default(),
        );
        assert!(text[offsets[2]..].starts_with("## Øgård"));
        assert_eq!(offsets[3], text.len());
        assert!(offsets.iter().all(|&at| text.is_char_boundary(at)));
    }

    #[test]
    fn colored_highlights_use_the_theme_color_and_hide_the_emoji() {
        let mut theme = gpui_kit::component::theme::ThemeColor::default();
        theme.red = gpui_kit::rgb(0xff0000).into();
        theme.yellow = gpui_kit::rgb(0xffff00).into();
        theme.warning = gpui_kit::rgb(0x00ff00).into();
        let marks = super::MarkColors::from_theme(&theme);
        let render =
            |src: &str| super::preprocess(src, Path::new("/v/n.md"), None, &|_| None, &marks);
        assert_eq!(
            render("a ==🔴hot== b"),
            "a <mark color=\"#ff000059\">hot</mark> b"
        );
        assert_eq!(render("==🟠mid=="), "<mark color=\"#ff800059\">mid</mark>");
        assert_eq!(
            render("==plain=="),
            "<mark color=\"#00ff0059\">plain</mark>"
        );
        let unthemed = super::preprocess(
            "==🟣idea==",
            Path::new("/v/n.md"),
            None,
            &|_| None,
            &Default::default(),
        );
        assert_eq!(unthemed, "<mark>idea</mark>");
    }
}

fn colon_fence(line: &str) -> Option<String> {
    let rest = line.trim_end().strip_prefix(":::")?;
    let name = rest
        .trim()
        .trim_start_matches('{')
        .trim_start_matches('.')
        .trim_end_matches('}')
        .trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn rewrite_line(
    line: &str,
    in_formula: bool,
    doc_path: &Path,
    vault_root: Option<&Path>,
    image_resolver: &dyn Fn(&str) -> Option<PathBuf>,
    marks: &MarkColors,
    in_comment: &mut bool,
) -> (String, Vec<crate::image_resize::SourceImage>) {
    let doc_dir = doc_path.parent().unwrap_or(Path::new(""));
    let mut out = String::with_capacity(line.len() + 32);
    let mut images = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut in_code = false;

    while i < bytes.len() {
        let ch = line[i..].chars().next().unwrap();
        // `%%` comment regions — the hidden markup. An open
        // comment swallows everything up to the next `%%`, even across
        // lines; `%%` inside inline code is literal.
        if *in_comment {
            if line[i..].starts_with("%%") {
                *in_comment = false;
                i += 2;
            } else {
                i += ch.len_utf8();
            }
            continue;
        }
        if ch == '\\' {
            out.push(ch);
            i += 1;
            if let Some(next) = line[i..].chars().next() {
                out.push(next);
                i += next.len_utf8();
            }
            continue;
        }
        if ch == '`' {
            let run = line[i..].chars().take_while(|&c| c == '`').count();
            out.push_str(&line[i..i + run]);
            i += run;
            in_code = !in_code;
            continue;
        }
        if in_code {
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if line[i..].starts_with("%%") {
            *in_comment = true;
            i += 2;
            continue;
        }

        if ch == ':' && (i == 0 || bytes[i - 1] != b'\\') {
            if let Some((len, path)) = crate::note_icons::shortcode(&line[i..]) {
                out.push_str(&format!("![{}](rista-icon:{path})", &line[i..i + len]));
                i += len;
                continue;
            }
        }

        if line[i..].starts_with("![[") {
            if let Some(end) = line[i..].find("]]") {
                let inner = &line[i + 3..i + end];
                let rendered = render_embed(inner, doc_dir, image_resolver);
                images.push(crate::image_resize::SourceImage {
                    source: i..i + end + 2,
                    preview: out.len()..out.len() + rendered.len(),
                    rendered: rendered.clone(),
                });
                out.push_str(&rendered);
                i += end + 2;
                continue;
            }
        } else if line[i..].starts_with("![") {
            if let Some(syntax) = crate::image_resize::ImageSyntax::parse(&line[i..]) {
                let token = &line[i..i + syntax.len];
                if let Some(rendered) = render_markdown_image(token, doc_dir, doc_path, vault_root)
                {
                    images.push(crate::image_resize::SourceImage {
                        source: i..i + syntax.len,
                        preview: out.len()..out.len() + rendered.len(),
                        rendered: rendered.clone(),
                    });
                    out.push_str(&rendered);
                    i += syntax.len;
                    continue;
                }
            }
        } else if line[i..].starts_with("[[") {
            if let Some(end) = line[i..].find("]]") {
                let inner = line[i + 2..i + end].trim();
                let (target, label) = match inner.split_once('|') {
                    // In a table the bar is written `\|`.
                    Some((t, l)) => (t.strip_suffix('\\').unwrap_or(t).trim(), l.trim()),
                    None => (inner, inner),
                };
                // `#anchor` stays on the target so the click can jump to
                // the heading; the label shows just the note name — or
                // the anchor itself for same-note `[[#heading]]` links.
                let label = label.split('#').next().unwrap_or(label);
                let label = if label.is_empty() {
                    inner.trim_start_matches('#')
                } else {
                    label
                };
                // `#` anchors can carry spaces — a bare URL with a
                // space isn't a valid link destination, so wrap in <>.
                if target.contains(' ') {
                    out.push_str(&format!("[{}](<wiki:{}>)", label, target));
                } else {
                    out.push_str(&format!("[{}](wiki:{})", label, target));
                }
                i += end + 2;
                continue;
            }
        } else if ch == '#' {
            // `#tag` → `[#tag](tag:tag)` — clickable, opens project
            // search for the tag. Tag chars: word chars, `-`, `/`
            // (nested); the first must be a letter or `_` (`#123` and
            // `## headings` aren't tags). Needs whitespace or start
            // before it.
            let prev_ok = i == 0
                || bytes[i - 1].is_ascii_whitespace()
                || (bytes[i - 1].is_ascii_punctuation() && bytes[i - 1] != b'#');
            let rest = &line[i + 1..];
            let first = rest.chars().next().unwrap_or(' ');
            let tag_len: usize = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_' || *c == '/')
                .map(char::len_utf8)
                .sum();
            if prev_ok && tag_len > 0 && (first.is_alphabetic() || first == '_') {
                let tag = &rest[..tag_len];
                // A tag ending in `/` (`#a/`) isn't a tag.
                if !tag.ends_with('/') {
                    out.push_str(&format!("[#{tag}](tag:{tag})"));
                    i += 1 + tag_len;
                    continue;
                }
            }
        } else if ch == '^' && !in_formula {
            // `^block-id` — only one that a link can name. Elsewhere it is text.
            let id = crate::document::trailing_block_id(line);
            if let Some(id) = id.filter(|id| i + 1 + id.len() == line.trim_end().len()) {
                // Drop the marker; also eat a trailing space before it.
                if out.ends_with(' ') {
                    out.pop();
                }
                i += 1 + id.len();
                continue;
            }
        } else if ch == '[' {
            // `[label](target)` / `![label](target)` — the reference editor treats
            // document-relative destinations as vault paths. `.md`/
            // `.base`/extensionless targets become `wiki:` note links
            // (create-on-click like `[[…]]`), other existing files
            // become `file://` links, `![](a.md)` transcludes the note,
            // and a bare `(#anchor)` jumps to a heading in this note.
            let image = i > 0 && bytes[i - 1] == b'!';
            if let Some(end) = line[i..].find("](") {
                let label = &line[i + 1..i + end];
                if let Some((url, tail, used)) =
                    rewrite_link_dest(&line[i + end + 2..], image, doc_dir, doc_path, vault_root)
                {
                    out.push_str(&format!("[{label}]({url}{tail})"));
                    i += end + 2 + used;
                    continue;
                }
            }
        } else if line[i..].starts_with("==") {
            // `==highlight==` — the mark syntax; renders through
            // the inline-HTML path as <mark>. The content must be
            // non-empty and not start with `=` (keeps `===` and `====`
            // runs literal). A leading color emoji (`==🔴text==`) picks
            // the theme color and is hidden.
            if let Some(end) = line[i + 2..].find("==") {
                let inner = &line[i + 2..i + 2 + end];
                if !inner.trim().is_empty() && !inner.starts_with('=') {
                    let (color, text) = HIGHLIGHT_COLORS
                        .iter()
                        .enumerate()
                        .find_map(|(ix, (emoji, _))| {
                            Some((&marks.colors[ix], inner.strip_prefix(emoji)?))
                        })
                        .unwrap_or((&marks.plain, inner));
                    if color.is_empty() {
                        out.push_str(&format!("<mark>{text}</mark>"));
                    } else {
                        out.push_str(&format!("<mark color=\"{color}\">{text}</mark>"));
                    }
                    i += 2 + end + 2;
                    continue;
                }
            }
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    (out, images)
}

fn render_markdown_image(
    token: &str,
    doc_dir: &Path,
    doc_path: &Path,
    vault_root: Option<&Path>,
) -> Option<String> {
    let tree = crate::markdown_tree::to_mdast(token, &markdown::ParseOptions::default()).ok()?;
    let image = tree.children()?.first()?.children()?.first()?;
    let mdast::Node::Image(image) = image else {
        return None;
    };
    let position = image.position.as_ref()?;
    if position.start.offset != 0 || position.end.offset != token.len() {
        return None;
    }
    let dest = format!("<{}>)", image.url.replace('>', "%3E"));
    let Some((url, _, _)) = rewrite_link_dest(&dest, true, doc_dir, doc_path, vault_root) else {
        return Some(token.to_string());
    };
    let syntax = crate::image_resize::ImageSyntax::parse(token)?;
    let alt = syntax.label(token)?;
    let title = image
        .title
        .as_ref()
        .map(|title| format!(" \"{}\"", title.replace('\\', "\\\\").replace('"', "\\\"")))
        .unwrap_or_default();
    Some(format!("![{alt}]({url}{title})"))
}

fn render_embed(
    inner: &str,
    doc_dir: &Path,
    image_resolver: &dyn Fn(&str) -> Option<PathBuf>,
) -> String {
    let inner = inner.trim();
    let (target, suffix) = match inner.split_once('|') {
        Some((t, s)) => (t.trim(), s.trim()),
        None => (inner, ""),
    };
    if crate::pdf::PdfTarget::parse(target).is_some() {
        let mut url = url::Url::parse("rista-pdf:embed").expect("static PDF scheme");
        url.query_pairs_mut().append_pair("target", target);
        return format!("![](<{url}>)");
    }
    // `.md`/`.base`, or no extension at all — the reference editor wiki targets
    // are extensionless note names. The `#anchor`/`#View` suffix is
    // stripped first so `![[db.base#Board]]` still reads as a note.
    let file_part = target.split('#').next().unwrap_or(target);
    // A board, a sound or a film has a view of its own, which finds the file.
    let scheme = if file_part.to_ascii_lowercase().ends_with(".canvas") {
        Some("rista-canvas")
    } else {
        crate::media::kind(file_part).map(|_| "rista-media")
    };
    if let Some(scheme) = scheme {
        let mut url = url::Url::parse(&format!("{scheme}:embed")).expect("static embed scheme");
        url.query_pairs_mut().append_pair("target", file_part);
        if let Some((width, height)) = parse_size_suffix(suffix) {
            let height = height.unwrap_or(width) as u32;
            url.query_pairs_mut()
                .append_pair("height", &height.to_string());
        }
        return format!("![](<{url}>)");
    }
    let looks_like_note = file_part
        .rsplit('.')
        .next()
        .map(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("base"))
        .unwrap_or_default()
        || !file_part.contains('.');
    if looks_like_note {
        // Note transclusion — TranscludePlugin renders the note inline.
        // `<>`-wrapped so targets with spaces stay a single URL. A
        // numeric `|height` suffix rides along
        // on the target for `.base` embeds.
        let height = parse_size_suffix(suffix)
            .map(|(w, h)| format!("|{}", h.unwrap_or(w) as u32))
            .unwrap_or_default();
        return format!("![](<transclude:{target}{height}>)");
    }
    // In a table the bar is written `\|`.
    let before_bar = |text| str::strip_suffix(text, '\\').unwrap_or(text);
    let target = match suffix {
        "" => target,
        _ => before_bar(target),
    };
    // `![[img|300]]` width, `![[img|300x200]]` w×h; anything else is a caption.
    let (caption, size) = match suffix.rsplit_once('|') {
        Some((caption, size)) if parse_size_suffix(size).is_some() => {
            (before_bar(caption), parse_size_suffix(size))
        }
        _ => (suffix, parse_size_suffix(suffix)),
    };
    let alt = if caption.is_empty() || parse_size_suffix(caption).is_some() {
        file_stem(target)
    } else {
        caption.to_string()
    };
    let resolved = if crate::native_path::names_a_server(target) {
        None
    } else {
        image_resolver(target).or_else(|| {
            // Try a path relative to the document before giving up.
            let local = doc_dir.join(target);
            local.exists().then_some(local)
        })
    };
    match resolved {
        Some(path) => {
            // The size rides on the title so SizedImagePlugin can pick it up
            // after the markdown parse.
            let marker = match size {
                Some((w, Some(h))) => format!(" \"rista:{w}x{h}\""),
                Some((w, None)) => format!(" \"rista:{w}\""),
                None => String::new(),
            };
            format!("![{}]({}{})", alt, file_url(&path), marker)
        }
        // Unresolved embeds aren't note links — a distinct scheme keeps a
        // click from creating `img.png.md` in `open_wikilink`.
        None => missing_link(&alt, alt == caption, target),
    }
}

/// The link in place of a file that was not found. Signs in its name that
/// Markdown would read are escaped, and the parser takes the escapes away.
/// A caption is Markdown already, and stays so while the link around it holds.
fn missing_link(label: &str, caption: bool, target: &str) -> String {
    let escaped = |text: &str, signs: &str| {
        let escape = |c: char| signs.contains(c).then_some('\\');
        let chars = text.chars().flat_map(|c| escape(c).into_iter().chain([c]));
        chars.collect::<String>()
    };
    let address = if target.contains(|c: char| c.is_whitespace() || r"()<>\&".contains(c)) {
        format!("<missing:{}>", escaped(target, r"<>\&"))
    } else {
        format!("missing:{target}")
    };
    let link = |label: &str| format!("[{label}]({address})");
    let mut options = markdown::ParseOptions::gfm();
    options.constructs.math_text = true;
    // Code or a formula that begins in the label may end later on the line.
    let tree = crate::markdown_tree::to_mdast(&(link(label) + "`$"), &options).ok();
    let read = tree
        .as_ref()
        .and_then(|tree| tree.children()?.first()?.children()?.first());
    // `[a]` and `[^1]` may be defined elsewhere in the note.
    let named = |link: &[mdast::Node]| {
        !label.contains(['[', '^'])
            && matches!(link, [mdast::Node::Text(text)] if text.value == label)
    };
    match read {
        Some(mdast::Node::Link(read)) if caption || named(&read.children) => link(label),
        _ => link(&escaped(label, r"\`*_~$[]<>&^!|:.@")),
    }
}

fn file_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string()
}

/// `300` → width only, `300x200` → width × height.
fn parse_size_suffix(s: &str) -> Option<(f32, Option<f32>)> {
    crate::image_resize::parse_size(s)
}

/// Percent-encode just enough of a path for a well-formed `file://` URI.
fn file_url(path: &Path) -> String {
    // A canonical Windows drive path begins with a verbatim prefix. Only
    // the URL conversion knows which colon and separators are structural.
    #[cfg(windows)]
    if let Ok(url) = url::Url::from_file_path(path) {
        return url.as_str().replace('(', "%28").replace(')', "%29");
    }
    let mut out = String::from("file://");
    for byte in path.to_string_lossy().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Split the `(...)` destination of a `[label](…)` link/image into
/// (raw target, tail like ` "title"`, bytes consumed through `)`).
/// Handles `<>`-wrapped targets and quoted titles.
pub(crate) fn split_link_dest(s: &str) -> Option<(&str, &str, usize)> {
    let lead = s.len() - s.trim_start().len();
    let s = &s[lead..];
    if let Some(a) = s.strip_prefix('<') {
        let gt = a.find('>')?;
        let after = &a[gt + 1..];
        let close = after.find(')')?;
        let tail = &after[..close];
        let t = tail.trim();
        if t.is_empty() || t.starts_with('"') || t.starts_with('\'') {
            return Some((&a[..gt], tail, lead + 1 + gt + 1 + close + 1));
        }
        return None;
    }
    let paren = s.find(')')?;
    let inner = &s[..paren];
    let w = inner.find(char::is_whitespace).unwrap_or(inner.len());
    let (raw, tail) = (&inner[..w], &inner[w..]);
    let t = tail.trim();
    if t.is_empty() || t.starts_with('"') || t.starts_with('\'') {
        Some((raw, tail, lead + paren + 1))
    } else {
        None
    }
}

/// Resolve `.`/`..` components without touching the filesystem.
fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// Vault-root-relative path as a forward-slash string.
fn vault_rel(path: &Path, root: &Path) -> Option<String> {
    path.strip_prefix(root).ok().map(|p| {
        p.components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    })
}

/// `<>`-wrap a rewritten destination when it can't be a bare URL.
fn wrap_dest(url: String) -> String {
    if url
        .chars()
        .any(|c| c.is_whitespace() || c == '(' || c == ')')
    {
        format!("<{url}>")
    } else {
        url
    }
}

/// Rewrite a relative markdown link/image destination the way the reference editor
/// resolves it: note-ish targets (`.md`, `.base`, extensionless) become
/// `wiki:` links against the vault, `![](note.md)` becomes a
/// transclusion, other existing files become `file://` links, and a
/// bare `#anchor` links to a heading in this note. Returns
/// (new destination, preserved title tail, bytes consumed).
fn rewrite_link_dest<'a>(
    s: &'a str,
    image: bool,
    doc_dir: &Path,
    doc_path: &Path,
    vault_root: Option<&Path>,
) -> Option<(String, &'a str, usize)> {
    let (raw, tail, used) = split_link_dest(s)?;
    if raw.is_empty() {
        return None;
    }
    // `scheme:`/`//host`/`/abs` destinations are untouched.
    let head = raw.split(['/', '#', '?']).next().unwrap_or(raw);
    if raw.contains("://") || head.contains(':') || raw.starts_with(['/', '\\']) {
        return None;
    }
    let (target, anchor) = match raw.split_once('#') {
        Some((t, a)) => (t, Some(percent_decode(a))),
        None => (raw, None),
    };
    let decoded = percent_decode(target.split('?').next()?);
    if crate::native_path::names_a_server(&decoded) {
        return None;
    }
    // `[x](#heading)` — same-document heading link.
    if target.is_empty() {
        let anchor = anchor.as_deref().filter(|a| !a.is_empty())?;
        let stem = doc_path.file_stem()?.to_str()?;
        return Some((wrap_dest(format!("wiki:{stem}#{anchor}")), tail, used));
    }
    let ext = decoded
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let is_note = ext == "md" || ext == "base" || !decoded.contains('.');
    let joined = crate::vault::markdown_target(vault_root, doc_dir, raw)
        .unwrap_or_else(|| normalize_path(&doc_dir.join(&decoded)));
    let rel = vault_root.and_then(|r| vault_rel(&joined, r));
    if image {
        if is_note {
            let mut url = format!("transclude:{}", rel?);
            if let Some(a) = anchor {
                url.push('#');
                url.push_str(&a);
            }
            return Some((wrap_dest(url), tail, used));
        }
        return joined.exists().then(|| (file_url(&joined), tail, used));
    }
    if let Some(rel) = rel.filter(|_| is_note) {
        let mut url = format!("wiki:{rel}");
        if let Some(a) = anchor {
            url.push('#');
            url.push_str(&a);
        }
        return Some((wrap_dest(url), tail, used));
    }
    joined.exists().then(|| (file_url(&joined), tail, used))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(value) = u8::from_str_radix(hex, 16) {
                    out.push(value);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ------------------------------------------------------------------
// Local images: gpui's default image node only loads http(s) URIs, so every
// `file://` image is rendered here via `Resource::Path`. A `rista:` title
// marker (from `![[img|300]]` / `|300x200` embeds) sets explicit dimensions.
// A file that was not found keeps the address it has in the note.
// ------------------------------------------------------------------

struct LocalImage {
    url: String,
    /// `(width, height)` from the `rista:` marker, when present.
    size: Option<(f32, Option<f32>)>,
}

pub struct LocalImagePlugin {
    ctx: Option<PreviewCtx>,
    language: crate::settings::Language,
}

fn on_the_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// Whether a picture's address names a file. A longer word than the `C` of a
/// disk before the colon is a scheme, such as `data:` or one of our own.
fn names_a_file(url: &str) -> bool {
    let head = url.split(['/', '\\', '?', '#']).next().unwrap_or(url);
    url.starts_with("file://") || !url.is_empty() && head.find(':').is_none_or(|at| at == 1)
}

/// The file a picture is read from. Never one on a server.
fn image_file(url: &str) -> Option<PathBuf> {
    crate::native_path::local_file(&url::Url::parse(url).ok()?)
}

/// Why a picture is not on the page.
fn image_problem(url: &str, language: crate::settings::Language) -> String {
    let (problem, name) = match image_file(url) {
        Some(file) => (
            language.text("Can't show this picture", "Kan ikke vise bildet"),
            crate::native_path::name(&file),
        ),
        None if on_the_web(url) => (
            language.text("Can't show this picture", "Kan ikke vise bildet"),
            short_address(url),
        ),
        None => (
            language.text("File not found", "Fant ikke filen"),
            percent_decode(url),
        ),
    };
    format!("{problem}: {name}")
}

/// A long address loses its middle. The site and the file are at the ends.
fn short_address(url: &str) -> String {
    let count = url.chars().count();
    if count <= 48 {
        return url.to_owned();
    }
    let (start, end) = (url.chars().take(24), url.chars().skip(count - 23));
    start.chain(['…']).chain(end).collect()
}

/// The quiet line in place of a picture that was not found, or can't be read
/// as one.
pub(crate) fn image_note(
    url: &str,
    language: crate::settings::Language,
    cx: &App,
) -> impl Fn() -> Div + 'static {
    let (text, color) = (image_problem(url, language), cx.theme().muted_foreground);
    move || {
        div()
            .debug_selector(|| "image-note".into())
            .max_w(px(480.))
            .text_label()
            .text_color(color)
            .child(text.clone())
    }
}

/// A picture with a line of text to show if it can't be read. One on the web
/// may only be out of reach for now, and stays empty.
pub(crate) fn with_image_note(
    image: Img,
    url: &str,
    language: crate::settings::Language,
    cx: &App,
) -> Img {
    if on_the_web(url) {
        return image;
    }
    let note = image_note(url, language, cx);
    image.with_fallback(move || note().px_2().py_1().line_clamp(2).into_any_element())
}

struct NoteIconPlugin;

impl MarkdownPlugin for NoteIconPlugin {
    fn name(&self) -> &str {
        "note-icon"
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::Image(image) = node else {
            return None;
        };
        let path = image.url.strip_prefix("rista-icon:")?;
        let expected = crate::note_icons::shortcode(&image.alt)?.1;
        (path == expected).then(|| MarkdownNode::new("note-icon", expected).text(image.alt.clone()))
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        context: &InlineRenderContext,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Option<InlineElement> {
        let path = node.data::<String>()?;
        Some(
            InlineElement::new(
                svg()
                    .path(path.clone())
                    .size(context.font_size())
                    .text_color(context.text_style().color),
            )
            .with_baseline(context.font_size() * 0.85),
        )
    }
}

/// What a picture is called where it cannot be seen: its own words, without a
/// size written after them, or the name of its file.
fn picture_name(alt: &str, url: &str) -> String {
    let words = match alt.rsplit_once('|') {
        Some((words, size)) if parse_size_suffix(size).is_some() => words,
        _ if parse_size_suffix(alt).is_some() => "",
        _ => alt,
    };
    if words.trim().is_empty() {
        let name = image_file(url).map(|path| crate::native_path::name(&path));
        return name.unwrap_or_else(|| url.to_owned());
    }
    words.trim().to_owned()
}

impl MarkdownPlugin for LocalImagePlugin {
    fn name(&self) -> &str {
        "local-image"
    }

    fn parse(
        &self,
        node: &mdast::Node,
        context: &MarkdownParseContext<'_>,
    ) -> Option<MarkdownNode> {
        let mdast::Node::Image(image) = node else {
            return None;
        };
        let size = image
            .title
            .as_deref()
            .and_then(|t| t.strip_prefix("rista:"))
            .and_then(parse_size_suffix)
            .or_else(|| {
                let source = context.node_source(node)?;
                crate::image_resize::ImageSyntax::parse(source)?.size(source)
            });
        if !on_the_web(&image.url) && !names_a_file(&image.url) {
            return None;
        }
        Some(
            MarkdownNode::new(
                "local-image",
                LocalImage {
                    url: image.url.clone(),
                    size,
                },
            )
            .text(picture_name(&image.alt, &image.url))
            .markdown(context.node_source(node).unwrap_or_default().to_string()),
        )
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        _context: &InlineRenderContext,
        _window: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let image = node.data::<LocalImage>()?;
        // Inline content is measured without the column, so a share of its
        // width means nothing here. The view gives the width it has.
        let column = self
            .ctx
            .as_ref()
            .and_then(|context| context.images.as_ref()?.max_width());
        if !on_the_web(&image.url) && image_file(&image.url).is_none() {
            let note = image_note(&image.url, self.language, cx)();
            return Some(InlineElement::new(
                note.when_some(column, |note, width| note.max_w(width)),
            ));
        }
        if let Some(context) = self.ctx.as_ref() {
            if let Some(view) = context.images.as_ref().and_then(|images| {
                let anchor = images.anchor(node.source_range()?, node.as_markdown())?;
                images.view(anchor, image.url.clone(), image.size, context, cx)
            }) {
                return Some(InlineElement::new(view));
            }
        }
        let element = img(image_source(&image.url));
        let element = with_image_note(element, &image.url, self.language, cx)
            .max_w_full()
            // The border takes a pixel on each side.
            .when_some(column, |image, width| image.max_w(width - px(2.)))
            .when_some(image.size, |image, (width, height)| {
                image.w(px(width)).when_some(height, |image, height| {
                    image
                        .h(px(height))
                        .aspect_ratio(width / height)
                        .object_fit(ObjectFit::Cover)
                })
            });
        Some(InlineElement::new(
            div()
                .debug_selector(|| "local-image".into())
                .rounded(px(8.))
                .border_1()
                .border_color(cx.theme().border.opacity(0.45))
                .overflow_hidden()
                .child(element),
        ))
    }
}

pub(crate) fn image_source(url: &str) -> ImageSource {
    if url.starts_with("file://") {
        return image_file(url).unwrap_or_default().into();
    }
    if on_the_web(url) {
        return url.to_string().into();
    }
    PathBuf::from(url).into()
}

// ------------------------------------------------------------------
// Banner: `banner:`/`cover:`/`banner_y:`/`banner_icon:` frontmatter keys,
// the convention shared by the banner/cover plugins.
// ------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct BannerSpec {
    pub source: BannerSource,
    /// Vertical focal point, 0.0 top – 1.0 bottom. `banner_y` accepts both the
    /// 0–1 and 0–100 conventions.
    pub y: Option<f32>,
    pub icon: Option<String>,
}

#[derive(Debug, Clone)]
pub enum BannerSource {
    File(PathBuf),
    Remote(String),
}

pub fn banner_spec(
    source: &str,
    doc_dir: &Path,
    image_resolver: &dyn Fn(&str) -> Option<PathBuf>,
) -> Option<BannerSpec> {
    let props = frontmatter_pairs(source);
    let value = props
        .iter()
        .find(|(key, _)| key == "banner" || key == "cover")
        .map(|(_, value)| value)?;
    let source = resolve_banner_value(value, doc_dir, image_resolver)?;
    let y = props
        .iter()
        .find(|(key, _)| key == "banner_y")
        .and_then(|(_, value)| value.parse::<f32>().ok())
        .map(|v| if v > 1.0 { v / 100.0 } else { v }.clamp(0.0, 1.0));
    let icon = props
        .iter()
        .find(|(key, _)| key == "banner_icon")
        .map(|(_, value)| value.clone());
    Some(BannerSpec { source, y, icon })
}

/// Top-level `key: value` scalars from the YAML frontmatter block.
fn frontmatter_pairs(source: &str) -> Vec<(String, String)> {
    let mut lines = source.lines();
    if lines.next().map(|line| line.trim()) != Some("---") {
        return Vec::new();
    }
    let mut pairs = Vec::new();
    for line in lines {
        let trimmed = line.trim_end();
        if trimmed == "---" || trimmed == "..." {
            break;
        }
        // Nested YAML (lists, maps) is skipped — banners are scalars.
        if line.starts_with(char::is_whitespace) {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() || value.is_empty() {
            continue;
        }
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
            .unwrap_or(value);
        pairs.push((key.to_string(), value.to_string()));
    }
    pairs
}

fn resolve_banner_value(
    value: &str,
    doc_dir: &Path,
    image_resolver: &dyn Fn(&str) -> Option<PathBuf>,
) -> Option<BannerSource> {
    let value = value.trim();
    if value.starts_with("http://") || value.starts_with("https://") {
        return Some(BannerSource::Remote(value.to_string()));
    }
    // Accept `![[img.png]]`, `[[img.png]]`, or a bare relative path.
    let name = value
        .strip_prefix("![[")
        .and_then(|v| v.strip_suffix("]]"))
        .or_else(|| value.strip_prefix("[[").and_then(|v| v.strip_suffix("]]")))
        .unwrap_or(value)
        .split('|')
        .next()
        .unwrap_or(value)
        .trim();
    if name.is_empty() || crate::native_path::names_a_server(name) {
        return None;
    }
    image_resolver(name)
        .or_else(|| {
            let local = doc_dir.join(name);
            local.exists().then_some(local)
        })
        .map(BannerSource::File)
}

// ------------------------------------------------------------------
// Callouts: `> [!note]` / `> [!warning]-` admonitions.
// ------------------------------------------------------------------

/// Fold state for collapsible callouts, keyed by source offset so it
/// survives preview re-syncs. Shared between the document, the plugin
/// instance and the rendered chevron's click handler.
#[derive(Clone, Default)]
pub struct CalloutFolds {
    state: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<usize, bool>>>,
    /// Added to every key. Live renders one block at a time, and each block
    /// counts its offsets from zero.
    base: usize,
}

/// The fold key of a note's own properties. A note has one such block, and
/// no callout can start at this offset.
const PROPERTIES_FOLD: usize = usize::MAX;

/// Where the keys of Live's quotes begin, clear of the offsets Preview uses,
/// and the room each quote has for the callouts nested in it.
const LIVE_FOLDS: usize = usize::MAX / 2;
const LIVE_QUOTE: usize = 1 << 20;

impl CalloutFolds {
    /// The same folds for the quote that is number `ordinal` among a note's
    /// quotes. Each gets keys of its own, and typing elsewhere in the note
    /// does not move them the way an offset would.
    pub(crate) fn for_quote(&self, ordinal: usize) -> Self {
        Self {
            state: self.state.clone(),
            base: LIVE_FOLDS.saturating_add(ordinal.saturating_mul(LIVE_QUOTE)),
        }
    }

    fn key(&self, key: usize) -> usize {
        if key == PROPERTIES_FOLD {
            key
        } else {
            self.base.saturating_add(key).min(PROPERTIES_FOLD - 1)
        }
    }

    fn is_folded(&self, key: usize, default: bool) -> bool {
        self.state
            .lock()
            .ok()
            .and_then(|m| m.get(&self.key(key)).copied())
            .unwrap_or(default)
    }

    fn toggle(&self, key: usize, default: bool) {
        let key = self.key(key);
        if let Ok(mut map) = self.state.lock() {
            let current = map.get(&key).copied().unwrap_or(default);
            map.insert(key, !current);
        }
    }

    /// Open the note's own properties, whatever the default is.
    pub(crate) fn open_properties(&self) {
        if let Ok(mut map) = self.state.lock() {
            map.insert(PROPERTIES_FOLD, false);
        }
    }
}

/// Width of the name column in the open properties, and the size of the
/// values beside it.
const PROPERTY_KEY: f32 = 132.;
const PROPERTY_TEXT: f32 = 13.;

/// Key, editable text, display text, link targets and type glyph.
type PropEntry = (
    String,
    String,
    String,
    Option<Vec<String>>,
    assets::IconName,
);

fn prop_entries(yaml: &str) -> Vec<PropEntry> {
    crate::properties::written_yaml(yaml)
        .into_iter()
        .map(|(key, v)| {
            let links = prop_links(&v.value);
            let kind = prop_kind(&key, &v.value, links.is_some());
            // A click on a tag searches for it, and the index has the value.
            let shown = if key == "tags" { &v.value } else { v.shown() };
            let shown = prop_display(shown);
            (key, prop_edit_text(&v), shown, links, kind)
        })
        .collect()
}

/// Frontmatter rendered the reference-editor style: a compact, collapsible
/// "Properties" strip instead of a raw YAML table. Properties are the
/// data behind bases, so they stay visible — just not noisy.
struct PropertiesPlugin {
    folds: CalloutFolds,
    ctx: Option<PreviewCtx>,
}

fn hides_properties(ctx: Option<&PreviewCtx>) -> bool {
    ctx.is_some_and(|ctx| {
        ctx.properties_visibility == crate::settings::PropertiesVisibility::Hidden
    })
}

impl MarkdownPlugin for PropertiesPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "properties"
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::Yaml(yaml) = node else {
            return None;
        };
        let entries = prop_entries(&yaml.value);
        // What a screen reader reads, and a selection copies.
        let text = if hides_properties(self.ctx.as_ref()) {
            String::new()
        } else {
            let lines = entries.iter().map(|(k, _, v, ..)| format!("{k}: {v}"));
            lines.collect::<Vec<_>>().join("\n")
        };
        Some(
            MarkdownNode::new("properties", (entries, PROPERTIES_FOLD))
                .text(text)
                .markdown(yaml.value.clone()),
        )
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (entries, key) = node
            .data::<(Vec<PropEntry>, usize)>()
            .expect("properties node data");
        let ui = crate::workspace_design::Metrics::get(cx);
        let theme = cx.theme();
        if entries.is_empty() {
            return div().into_any_element();
        }
        let visibility = self
            .ctx
            .as_ref()
            .map(|ctx| ctx.properties_visibility)
            .unwrap_or_default();
        let language = self
            .ctx
            .as_ref()
            .map(|ctx| ctx.language)
            .unwrap_or_default();
        if visibility == crate::settings::PropertiesVisibility::Hidden {
            return div().into_any_element();
        }
        let default_folded = visibility == crate::settings::PropertiesVisibility::Collapsed;
        let folded = self.folds.is_folded(*key, default_folded);
        let tag_role = self
            .ctx
            .as_ref()
            .and_then(|ctx| ctx.style.tag_token.as_deref())
            .unwrap_or("link");
        let tag_color = semantic_color(tag_role, self.ctx.as_ref(), cx);
        let folds = self.folds.clone();
        let key = *key;
        // Rows open the property-edit dialog only on the document's own
        // strip — transcluded/fragment renders have no write target.
        let edit_ctx = self
            .ctx
            .as_ref()
            .filter(|ctx| ctx.depth == 0)
            .map(|ctx| ctx.workspace.clone());
        if folded {
            let toggle = move |window: &mut Window| {
                folds.toggle(key, default_folded);
                window.refresh();
            };
            return self
                .tags(entries, edit_ctx, tag_color, toggle, key, cx)
                .into_any_element();
        }
        let mut rows = v_flex().w_full();
        {
            for (ix, (k, edit, v, links, kind)) in entries.iter().enumerate() {
                let mut key_cell = h_flex()
                    .id(("property-key", ix))
                    .w(px(PROPERTY_KEY))
                    .flex_none()
                    .gap_1()
                    .items_center()
                    .text_size(ui.label)
                    .text_color(theme.muted_foreground)
                    .truncate()
                    // A mark centred on the line sits above the lower-case
                    // letters beside it. Two pixels of lead bring it level.
                    .child(div().flex_none().pt(px(2.)).child({
                        // The type mark opens the types beside it. Its click
                        // stays there, so the row keeps its own.
                        let mark = Icon::new(*kind)
                            .size(px(13.))
                            .text_color(theme.muted_foreground);
                        match edit_ctx.clone() {
                            Some(workspace) => {
                                let (k, kind) = (k.clone(), *kind);
                                Button::new(("property-type", ix))
                                    .ghost()
                                    .xsmall()
                                    .icon(mark)
                                    .named_icon(format!(
                                        "{} {k}",
                                        language.text("Change type for", "Endre type for")
                                    ))
                                    .dropdown_menu(move |menu, _, _| {
                                        crate::app::Workspace::property_type_menu(
                                            menu, &workspace, &k, kind, language,
                                        )
                                    })
                                    .into_any_element()
                            }
                            None => div().child(mark).into_any_element(),
                        }
                    }))
                    .child(k.clone());
                let mut value_cell = div().flex_1().text_size(px(PROPERTY_TEXT)).truncate();
                match links {
                    // All-link values render as accent chips that open
                    // the note — the key cell keeps the edit click.
                    Some(targets) => {
                        let workspace = edit_ctx.clone();
                        let mut chips = h_flex().w_full().flex_wrap().gap_1().items_center();
                        for (jx, target) in targets.iter().enumerate() {
                            let label = target.rsplit('/').next().unwrap_or(target).to_string();
                            let mut chip = div()
                                .id(("property-link", ix * 100 + jx))
                                .debug_selector(|| format!("property-link-{jx}"))
                                .text_color(theme.info)
                                .child(label);
                            if let Some(workspace) = workspace.clone() {
                                let target = target.clone();
                                chip = chip
                                    .named_action(target.clone(), theme.ring)
                                    // Around the name, which has no room for
                                    // it inside and stays where it is.
                                    .focus_visible(|s| {
                                        s.border_2()
                                            .border_color(theme.ring)
                                            .m(px(-2.))
                                            .min_h(px(28.))
                                    })
                                    .role(Role::Link)
                                    .cursor_pointer()
                                    .hover(|c| c.underline())
                                    .on_click({
                                        let workspace = workspace.clone();
                                        let target = target.clone();
                                        move |ev, window, cx| {
                                            let Some(workspace) = workspace.upgrade() else {
                                                return;
                                            };
                                            workspace.update(cx, |workspace, cx| {
                                                if ev.modifiers().secondary(cx) {
                                                    workspace
                                                        .open_wikilink_new_tab(&target, window, cx);
                                                } else {
                                                    workspace.open_wikilink(&target, window, cx);
                                                }
                                            });
                                        }
                                    })
                                    // Same page-preview hover as body wikilinks.
                                    .on_mouse_move({
                                        let workspace = workspace.clone();
                                        let target = target.clone();
                                        move |ev: &gpui::MouseMoveEvent, _window, cx| {
                                            let Some(ws) = workspace.upgrade() else {
                                                return;
                                            };
                                            ws.update(cx, |ws, cx| {
                                                if let Some(path) = ws
                                                    .vault_entity()
                                                    .read(cx)
                                                    .resolve_wikilink(&target)
                                                {
                                                    ws.peek_at(
                                                        crate::app::PeekKind::Note(path),
                                                        ev,
                                                        cx,
                                                    );
                                                }
                                            });
                                        }
                                    })
                                    .on_hover({
                                        let target = target.clone();
                                        move |hovered: &bool, _window, cx| {
                                            if *hovered {
                                                return;
                                            }
                                            let Some(ws) = workspace.upgrade() else {
                                                return;
                                            };
                                            ws.update(cx, |ws, cx| {
                                                if let Some(path) = ws
                                                    .vault_entity()
                                                    .read(cx)
                                                    .resolve_wikilink(&target)
                                                {
                                                    ws.hide_peek(
                                                        &crate::app::PeekKind::Note(path.clone()),
                                                        cx,
                                                    );
                                                }
                                            });
                                        }
                                    });
                            }
                            // The comma stands close to the link before it.
                            let comma = (jx + 1 < targets.len())
                                .then(|| div().text_color(theme.muted_foreground).child(","))
                                .map(|comma| comma.debug_selector(|| "property-comma".into()));
                            chips = chips.child(
                                h_flex()
                                    .max_w_full()
                                    .child(chip.min_w_0().truncate())
                                    .children(comma),
                            );
                        }
                        value_cell = div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(PROPERTY_TEXT))
                            .child(chips);
                        if let Some(workspace) = edit_ctx.clone() {
                            let k = k.clone();
                            let edit = edit.clone();
                            key_cell = key_cell
                                .named_action(
                                    format!("{} {k}", language.text("Edit", "Rediger")),
                                    theme.ring,
                                )
                                .ring_inside(theme.ring)
                                .aria_value(v.clone())
                                .cursor_pointer()
                                .hover(|c| c.underline())
                                .on_click(move |_, window, cx| {
                                    let Some(workspace) = workspace.upgrade() else {
                                        return;
                                    };
                                    workspace.update(cx, |workspace, cx| {
                                        workspace.edit_active_property(
                                            k.clone(),
                                            edit.clone(),
                                            window,
                                            cx,
                                        );
                                    });
                                });
                        }
                    }
                    None => {
                        if k == "tags" {
                            // Tag values render as `#x` chips — a click
                            // opens project search, like inline tags.
                            let mut chips = h_flex().flex_1().flex_wrap().gap_1().items_center();
                            for (jx, tag) in v
                                .split(',')
                                .map(|t| t.trim().trim_start_matches('#'))
                                .filter(|t| !t.is_empty())
                                .enumerate()
                            {
                                let mut chip = div()
                                    .id(("property-tag", ix * 100 + jx))
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(4.))
                                    .bg(tag_color.opacity(0.12))
                                    .text_color(tag_color)
                                    .child(format!("#{tag}"));
                                if let Some(workspace) = edit_ctx.clone() {
                                    let tag = tag.to_string();
                                    chip = chip
                                        .named_action(format!("#{tag}"), theme.ring)
                                        .ring_inside(theme.ring)
                                        .role(Role::Link)
                                        .cursor_pointer()
                                        .hover(|c| c.underline())
                                        .on_click(move |_, window, cx| {
                                            // Don't bubble into the row's
                                            // property-edit click.
                                            cx.stop_propagation();
                                            let Some(ws) = workspace.upgrade() else {
                                                return;
                                            };
                                            crate::search::open_project_search_for(
                                                ws.clone(),
                                                Some(&format!("#{tag}")),
                                                window,
                                                cx,
                                            );
                                        });
                                }
                                chips = chips.child(chip);
                            }
                            value_cell = div().flex_1().text_size(px(PROPERTY_TEXT)).child(chips);
                        } else if *kind == assets::IconName::SquareCheck {
                            // Bool props get the ☐/☑ glyph .base cells use —
                            // the row's toggle-on-click stays the same.
                            value_cell = value_cell
                                .text_color(theme.foreground)
                                .child(if v == "true" { "☑" } else { "☐" });
                        } else {
                            value_cell = value_cell.text_color(theme.foreground).child(v.clone());
                        }
                    }
                }
                let mut row = h_flex()
                    .id(("property-row", ix))
                    .debug_selector(|| format!("property-row-{ix}"))
                    .w_full()
                    .px(ui.inset)
                    .min_h(ui.target)
                    .py_1()
                    .gap(ui.gap)
                    .border_t_1()
                    .border_color(theme.border.opacity(0.5))
                    .child(key_cell)
                    .child(value_cell.debug_selector(|| format!("property-value-{ix}")));
                if links.is_none() {
                    if let Some(workspace) = edit_ctx.clone() {
                        let k = k.clone();
                        let edit = edit.clone();
                        row = row
                            .named_action(k.clone(), theme.ring)
                            .ring_inside(theme.ring)
                            .map(|row| {
                                if *kind == assets::IconName::SquareCheck {
                                    row.role(Role::CheckBox).aria_toggled((v == "true").into())
                                } else {
                                    row.aria_value(v.clone())
                                }
                            })
                            .cursor_pointer()
                            .hover(|row| row.bg(theme.accent.opacity(0.4)))
                            .on_click(move |_, window, cx| {
                                let Some(workspace) = workspace.upgrade() else {
                                    return;
                                };
                                workspace.update(cx, |workspace, cx| {
                                    workspace.edit_active_property(
                                        k.clone(),
                                        edit.clone(),
                                        window,
                                        cx,
                                    );
                                });
                            });
                    }
                }
                rows = rows.child(row);
            }
            if let Some(workspace) = edit_ctx.clone() {
                rows = rows.child(
                    div()
                        .id("property-add")
                        .named_action(
                            language.text("Add property", "Legg til egenskap"),
                            theme.ring,
                        )
                        .ring_inside(theme.ring)
                        .debug_selector(|| "property-add".into())
                        .w_full()
                        .px(ui.inset)
                        .min_h(ui.target)
                        .py_1()
                        .border_t_1()
                        .border_color(theme.border.opacity(0.5))
                        .cursor_pointer()
                        .hover(|row| row.bg(theme.accent.opacity(0.4)))
                        .child(
                            h_flex()
                                .gap_1()
                                .items_center()
                                .text_size(ui.label)
                                .text_color(theme.muted_foreground)
                                // As wide as a type mark, so the words line
                                // up with the names above.
                                .child(
                                    h_flex()
                                        .w(ui.target)
                                        .justify_center()
                                        .child(Icon::new(assets::IconName::Plus).size(px(13.))),
                                )
                                .child(language.text("Add property", "Legg til egenskap")),
                        )
                        .on_click(move |_, window, cx| {
                            let Some(workspace) = workspace.upgrade() else {
                                return;
                            };
                            workspace.update(cx, |workspace, cx| {
                                workspace.show_add_property_dialog(window, cx);
                            });
                        }),
                );
            }
        }
        v_flex()
            .w_full()
            .border_b_1()
            .border_color(theme.border.opacity(0.65))
            .overflow_hidden()
            .child(
                h_flex()
                    .id(("properties-header", key))
                    .debug_selector(|| "properties-header".into())
                    .named_fold(language.text("Properties", "Egenskaper"), true, cx)
                    .ring_inside(theme.ring)
                    .aria_value(entries.len().to_string())
                    .w_full()
                    .min_h(ui.row)
                    .py_1()
                    .gap(ui.gap / 2.)
                    .rounded(theme.radius)
                    .hover(|s| s.bg(theme.muted.opacity(0.55)))
                    .items_center()
                    .cursor_pointer()
                    .on_click(move |_, window, _cx| {
                        folds.toggle(key, default_folded);
                        window.refresh();
                    })
                    .child(
                        Icon::new(gpui_kit::component::IconName::ChevronDown)
                            .size_4()
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .text_size(ui.label)
                            .font_medium()
                            .text_color(theme.muted_foreground)
                            .child(language.text("Properties", "Egenskaper")),
                    )
                    .child(
                        div()
                            .text_size(ui.label)
                            .text_color(theme.muted_foreground)
                            .child(format!("{}", entries.len())),
                    ),
            )
            .child(rows)
            .into_any_element()
    }
}

/// A property on one line: its key, its value and how to act on it.
#[derive(Debug, PartialEq)]
struct PropTag {
    key: String,
    edit: String,
    label: String,
    link: Option<String>,
    /// The tag says the property's name before its value. A tag, a link
    /// and a ticked box already say what they are.
    named: bool,
    /// The value as the note holds it, when the tag words it differently.
    written: Option<String>,
}

#[cfg(test)]
impl PropTag {
    /// The tag as it reads on the page.
    fn text(&self) -> String {
        if self.named {
            format!("{} {}", self.key, self.label)
        } else {
            self.label.clone()
        }
    }
}

/// Keys that already show elsewhere on the page, or only style it.
const QUIET_PROPERTIES: &[&str] = &[
    "title",
    "aliases",
    "alias",
    "cssclasses",
    "cssclass",
    "cover",
    "banner",
    "banner_y",
    "banner_icon",
    "icon",
];

/// Keys a daily note keeps its own day under.
const OWN_DAY_PROPERTIES: &[&str] = &["date", "day", "created"];

/// A date as the reader's language writes it, keeping a time of day.
/// `None` when the value only looked like a date.
fn prop_date(
    value: &str,
    today: chrono::NaiveDate,
    language: crate::settings::Language,
) -> Option<String> {
    let value = value.trim();
    let day = chrono::NaiveDate::parse_from_str(value.get(..10)?, "%Y-%m-%d").ok()?;
    let label = crate::workspace_design::day_in_phrase(day, today, language);
    let rest = value[10..].trim_start_matches(['T', 't', ' ']);
    if rest.is_empty() {
        return Some(label);
    }
    // After the day comes a time of day, with seconds and a zone or without.
    // Words there, as in a range of days, are part of the value.
    let time = rest
        .get(..5)
        .filter(|time| chrono::NaiveTime::parse_from_str(time, "%H:%M").is_ok())?;
    rest[5..]
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, ':' | '.' | '+' | '-' | 'Z' | 'z'))
        .then(|| format!("{label} {time}"))
}

/// The day a daily note is named for, as `2026-12-18.md`.
fn note_day(path: &Path) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(path.file_stem()?.to_str()?, "%Y-%m-%d").ok()
}

fn property_tags(
    entries: &[PropEntry],
    today: chrono::NaiveDate,
    language: crate::settings::Language,
    own_day: Option<chrono::NaiveDate>,
) -> Vec<PropTag> {
    use assets::IconName as Kind;
    let mut tags = Vec::new();
    for (key, edit, value, links, kind) in entries {
        if QUIET_PROPERTIES.contains(&key.to_lowercase().as_str()) {
            continue;
        }
        // A daily note says its day in its name, in its tab and in its path.
        // What is due or done that day is still worth a tag.
        if *kind == Kind::Calendar
            && OWN_DAY_PROPERTIES.contains(&key.to_lowercase().as_str())
            && own_day.is_some_and(|day| {
                chrono::NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok() == Some(day)
            })
        {
            continue;
        }
        let mut push = |label: String, link: Option<String>, named: bool| {
            // A tag is one line high.
            let label = crate::properties::one_line(&label);
            if !label.is_empty() {
                tags.push(PropTag {
                    key: key.clone(),
                    edit: edit.clone(),
                    written: (named && label != *value).then(|| value.clone()),
                    label,
                    link,
                    named,
                });
            }
        };
        if let Some(links) = links {
            for target in links {
                let label = target.rsplit('/').next().unwrap_or(target);
                push(label.to_owned(), Some(target.clone()), false);
            }
        } else if key == "tags" {
            for tag in value.split(',') {
                push(tag.trim().trim_start_matches('#').to_owned(), None, false);
            }
        } else if *kind == Kind::SquareCheck {
            // A bare "true" says nothing without its name.
            if value == "true" {
                push(key.clone(), None, false);
            }
        } else if matches!(kind, Kind::Calendar | Kind::Clock) {
            let date = prop_date(value, today, language);
            push(date.unwrap_or_else(|| value.clone()), None, true);
        } else {
            push(value.clone(), None, true);
        }
    }
    tags
}

impl PropertiesPlugin {
    /// The folded card: one line of small tags that open, search or edit.
    fn tags(
        &self,
        entries: &[PropEntry],
        workspace: Option<WeakEntity<crate::app::Workspace>>,
        tag_color: Hsla,
        toggle: impl Fn(&mut Window) + 'static,
        key: usize,
        cx: &App,
    ) -> Div {
        const SHOWN: usize = 8;
        let ui = crate::workspace_design::Metrics::get(cx);
        let theme = cx.theme().colors;
        let language = self
            .ctx
            .as_ref()
            .map(|ctx| ctx.language)
            .unwrap_or_default();
        let today = chrono::Local::now().date_naive();
        let own_day = self
            .ctx
            .as_ref()
            .and_then(|ctx| ctx.doc_path.as_deref())
            .and_then(note_day);
        let tags = property_tags(entries, today, language, own_day);
        let hidden = tags.len().saturating_sub(SHOWN);
        // A theme or snippet can give tags their own colour.
        let own_tag_color = self
            .ctx
            .as_ref()
            .is_some_and(|ctx| ctx.style.tag_token.is_some())
            || crate::theme::note_color("rista.tag", cx).is_some();
        let label = language.text("Properties", "Egenskaper");
        let mut chips: Vec<_> = tags
            .into_iter()
            .take(SHOWN)
            .enumerate()
            .map(|(ix, tag)| {
                let is_tag = tag.key == "tags";
                let (fill, text) = if tag.key.eq_ignore_ascii_case("status") {
                    (
                        theme.primary.opacity(crate::workspace_design::TINT),
                        theme.foreground,
                    )
                } else if is_tag && own_tag_color {
                    (tag_color.opacity(0.12), tag_color)
                } else {
                    (theme.muted, theme.secondary_foreground)
                };
                let chip = div()
                    .id(("property-tag", ix))
                    .debug_selector(|| format!("property-tag-{ix}"))
                    .max_w(px(240.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .px_2()
                    .rounded(px(6.))
                    .bg(fill)
                    .text_color(text)
                    .gap(px(5.))
                    .when(tag.named, |chip| {
                        chip.child(
                            div()
                                .flex_none()
                                .max_w(px(96.))
                                .truncate()
                                .text_color(theme.muted_foreground)
                                .child(tag.key.clone()),
                        )
                    })
                    .child(div().min_w_0().truncate().child(tag.label.clone()));
                let Some(workspace) = workspace.clone() else {
                    return chip;
                };
                let action = if is_tag {
                    format!("#{}", tag.label)
                } else {
                    tag.key.clone()
                };
                // "due tomorrow" keeps its date one hover away.
                let written = tag.written.as_deref().unwrap_or(&tag.label);
                let tip: SharedString = format!("{}: {written}", tag.key).into();
                chip.named_action(action, theme.ring)
                    .ring_inside(theme.ring)
                    .aria_value(tag.label.clone())
                    .when(is_tag || tag.link.is_some(), |chip| chip.role(Role::Link))
                    .tooltip(move |window, cx| {
                        // A quick click opens the dialog before this is due,
                        // and the pointer is still over the tag behind it.
                        if gpui_kit::component::WindowExt::has_active_dialog(window, cx) {
                            return cx.new(|_| EmptyView).into();
                        }
                        let tip = tip.clone();
                        gpui_kit::component::tooltip::Tooltip::element(move |_, _| {
                            div()
                                .debug_selector(|| "property-tip".into())
                                .child(tip.clone())
                        })
                        .build(window, cx)
                    })
                    .cursor_pointer()
                    .hover(|chip| chip.underline())
                    .on_click(move |event, window, cx| {
                        cx.stop_propagation();
                        let Some(ws) = workspace.upgrade() else {
                            return;
                        };
                        if let Some(target) = &tag.link {
                            ws.update(cx, |ws, cx| {
                                if event.modifiers().secondary(cx) {
                                    ws.open_wikilink_new_tab(target, window, cx);
                                } else {
                                    ws.open_wikilink(target, window, cx);
                                }
                            });
                        } else if is_tag {
                            let query = format!("#{}", tag.label);
                            crate::search::open_project_search_for(ws, Some(&query), window, cx);
                        } else {
                            ws.update(cx, |ws, cx| {
                                ws.edit_active_property(
                                    tag.key.clone(),
                                    tag.edit.clone(),
                                    window,
                                    cx,
                                );
                            });
                        }
                    })
            })
            .collect();
        // The last tag and the button that opens the rest wrap as one, so
        // a narrow pane never leaves the button on a line of its own.
        let last = chips.pop().map(|chip| chip.min_w_0().flex_shrink_1());
        let tail = h_flex().max_w_full().min_w_0().gap(px(6.)).children(last);
        h_flex()
            .w_full()
            .min_h(ui.row)
            .flex_wrap()
            .gap(px(6.))
            .items_center()
            .text_size(ui.label)
            .children(chips)
            .child(
                tail.child(
                    h_flex()
                        // The expanded card's header, so keyboard focus survives.
                        .id(("properties-header", key))
                        .debug_selector(|| "properties-header".into())
                        .named_fold(label, false, cx)
                        .ring_inside(theme.ring)
                        .aria_value(entries.len().to_string())
                        .min_w(px(24.))
                        .flex_none()
                        .px_1()
                        .gap_0p5()
                        .justify_center()
                        .items_center()
                        .rounded(cx.theme().radius)
                        .text_color(theme.muted_foreground)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.muted).text_color(theme.foreground))
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx)
                        })
                        .when(hidden > 0, |more| more.child(format!("+{hidden}")))
                        .child(Icon::new(gpui_kit::component::IconName::ChevronDown).size_3p5())
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            toggle(window);
                        }),
                ),
            )
    }
}

/// Edit-box text for a frontmatter property — scalars as-is, lists in
/// YAML flow form (`[a, b]`) so committing parses back to a sequence.
pub(crate) fn prop_edit_text(v: &crate::properties::Written) -> String {
    match v.shown() {
        serde_yaml::Value::String(s) => s.clone(),
        serde_yaml::Value::Sequence(shown) => {
            let items = v.value.as_sequence().into_iter().flatten();
            let items = items
                .zip(shown)
                .map(|(item, shown)| match (item, shown) {
                    (serde_yaml::Value::String(s), _)
                        if s.contains([',', '[', ']', '{', '}'])
                            || serde_yaml::from_str(s).ok().as_ref() != Some(item) =>
                    {
                        serde_json::to_string(s).unwrap_or_default()
                    }
                    (_, shown) => prop_edit_text(&shown.clone().into()),
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("[{items}]")
        }
        other => serde_yaml::to_string(other)
            .map(|s| s.trim().to_string())
            .unwrap_or_default(),
    }
}

/// `[[wikilink]]` targets when EVERY scalar in the value is a link —
/// `related: "[[a]]"` or a list of links renders as clickable chips;
/// a mixed `["[[a]]", "plain text"]` stays plain text.
fn prop_links(v: &serde_yaml::Value) -> Option<Vec<String>> {
    fn target(s: &str) -> Option<String> {
        s.trim()
            .strip_prefix("![[")
            .or_else(|| s.trim().strip_prefix("[["))
            .and_then(|s| s.strip_suffix("]]"))
            .map(|t| t.split('|').next().unwrap_or(t).trim().to_string())
            .filter(|t| !t.is_empty())
    }
    match v {
        serde_yaml::Value::String(s) => target(s).map(|t| vec![t]),
        serde_yaml::Value::Sequence(items) if !items.is_empty() => {
            items.iter().map(|i| i.as_str().and_then(target)).collect()
        }
        _ => None,
    }
}

/// Lucide icon for a property's YAML type — the Properties
/// panel marks each row with its type glyph.
fn prop_kind(key: &str, v: &serde_yaml::Value, has_links: bool) -> assets::IconName {
    use assets::IconName as I;
    if key == "tags" {
        return I::Tags;
    }
    if has_links {
        return I::Link;
    }
    match v {
        serde_yaml::Value::Bool(_) => I::SquareCheck,
        serde_yaml::Value::Number(_) => I::Hash,
        serde_yaml::Value::Sequence(_) => I::List,
        serde_yaml::Value::String(s) => {
            let s = s.trim();
            // `YYYY-MM-DD` alone → calendar; a datetime tail → clock.
            let b = s.as_bytes();
            let date = s.len() >= 10
                && b[4] == b'-'
                && b[7] == b'-'
                && [&b[..4], &b[5..7], &b[8..10]]
                    .into_iter()
                    .all(|digits| digits.iter().all(u8::is_ascii_digit));
            if !date {
                I::Type
            } else if s.len() == 10 {
                I::Calendar
            } else {
                I::Clock
            }
        }
        _ => I::Type,
    }
}

/// Display value for a frontmatter property — scalars as-is, lists
/// joined, `[[wikilinks]]`/`![[embeds]]` unwrapped to their targets.
fn prop_display(v: &serde_yaml::Value) -> String {
    fn unwrap_link(s: &str) -> String {
        let inner = s
            .trim()
            .strip_prefix("![[")
            .or_else(|| s.trim().strip_prefix("[["))
            .and_then(|s| s.strip_suffix("]]"));
        inner
            .map(|t| {
                t.split('|')
                    .next()
                    .unwrap_or("")
                    .split('#')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string()
            })
            .unwrap_or_else(|| s.to_string())
    }
    match v {
        serde_yaml::Value::String(s) => unwrap_link(s),
        serde_yaml::Value::Number(n) => n.to_string(),
        serde_yaml::Value::Bool(b) => b.to_string(),
        serde_yaml::Value::Sequence(items) => items
            .iter()
            .map(prop_display)
            .collect::<Vec<_>>()
            .join(", "),
        serde_yaml::Value::Null => String::new(),
        other => serde_yaml::to_string(other)
            .map(|s| s.trim().to_string())
            .unwrap_or_default(),
    }
}

#[derive(Debug, Clone)]
struct Callout {
    kind: String,
    title: String,
    /// Inner markdown, `>` markers already stripped.
    body: String,
    body_text: NestedMarkdown,
    /// Source offset — fold-state key.
    key: usize,
    /// `+`/`-` marker present (`> [!note]-`): the callout is collapsible.
    /// Value is the default fold when the user hasn't toggled it.
    foldable: Option<bool>,
}

/// Parses `> [!type]` blockquotes into a custom node; other blockquotes pass
/// through to the default renderer.
pub struct CalloutPlugin {
    folds: CalloutFolds,
    ctx: Option<PreviewCtx>,
}

impl CalloutPlugin {
    pub fn new(folds: CalloutFolds, ctx: Option<PreviewCtx>) -> Self {
        Self { folds, ctx }
    }

    fn is_folded(&self, callout: &Callout) -> bool {
        callout
            .foldable
            .is_some_and(|default| self.folds.is_folded(callout.key, default))
    }
}

impl MarkdownPlugin for CalloutPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "callout"
    }

    fn parse(&self, node: &mdast::Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        if !matches!(node, mdast::Node::Blockquote(_)) {
            return None;
        }
        let source = cx.node_source(node)?;
        let mut callout = parse_callout(source)?;
        callout.key = node
            .position()
            .map(|position| position.start.offset)
            .unwrap_or_default();
        let text = if callout.title == titleize(&callout.kind) {
            callout.title.clone()
        } else {
            format!("{} — {}", callout.kind, callout.title)
        };
        Some(
            MarkdownNode::new("callout", callout)
                .text(text)
                .markdown(source.to_string()),
        )
    }

    fn accessible_text(
        &self,
        node: &MarkdownNode,
        extensions: &MarkdownExtensions,
        cx: &App,
    ) -> Option<SharedString> {
        let callout = node.data::<Callout>()?;
        let mut text = node.as_text().to_owned();
        if !self.is_folded(callout) {
            text.push('\n');
            text.push_str(&callout.body_text.read(&callout.body, extensions, cx));
        }
        Some(text.into())
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let callout = node.data::<Callout>().expect("callout node data");
        let accent = callout_accent(&callout.kind, self.ctx.as_ref(), cx);
        let foreground = semantic_color("foreground", self.ctx.as_ref(), cx);
        let body_size = note_metrics(self.ctx.as_ref(), cx).size;
        let folded = self.is_folded(callout);

        let folds = self.folds.clone();
        let key = callout.key;
        let default_fold = callout.foldable.unwrap_or_default();
        let mut header = h_flex()
            .id(("callout-header", key))
            .debug_selector(|| "callout-header".into())
            .w_full()
            .px_4()
            .pt_3()
            .map(|header| {
                if folded || callout.body.trim().is_empty() {
                    header.pb_3()
                } else {
                    header.pb_1()
                }
            })
            .gap_2()
            .items_center();
        if callout.foldable.is_some() {
            header = header
                .cursor_pointer()
                .on_click(move |_, window, _cx| {
                    folds.toggle(key, default_fold);
                    window.refresh();
                })
                .child(
                    Icon::new(if folded {
                        gpui_kit::component::IconName::ChevronRight
                    } else {
                        gpui_kit::component::IconName::ChevronDown
                    })
                    .size_3p5()
                    .text_color(accent),
                );
        }
        let header = header
            .child(
                Icon::new(callout_icon(&callout.kind))
                    .size_4()
                    .text_color(accent),
            )
            .child(
                div()
                    .text_size(px(body_size * 0.875))
                    .font_semibold()
                    .text_color(accent)
                    .child(callout.title.clone()),
            );

        v_flex()
            .id(own_id(node))
            .w_full()
            .rounded(px(8.))
            .bg(callout_fill(accent, cx))
            .overflow_hidden()
            .child(header)
            .when(!folded && !callout.body.trim().is_empty(), |this| {
                this.child(
                    div()
                        .w_full()
                        .px_4()
                        .pb_3()
                        .text_size(px(body_size))
                        .text_color(foreground)
                        .child(
                            styled_text_view(
                                "callout-body",
                                callout.body.clone(),
                                self.ctx.as_ref(),
                                cx,
                            )
                            .markdown_extensions(extensions(
                                &self.folds,
                                self.ctx.as_ref(),
                                false,
                            )),
                        ),
                )
            })
    }
}

/// Strip `>` quote markers and pull `[!type]`, optional `+`/`-` fold sign and
/// title off the first line.
fn parse_callout(source: &str) -> Option<Callout> {
    let mut inner = String::new();
    for line in source.lines() {
        let stripped = line
            .trim_start()
            .strip_prefix('>')
            .map(|s| s.strip_prefix(' ').unwrap_or(s));
        {
            let s = stripped?;
            inner.push_str(s);
            inner.push('\n');
        }
    }
    let mut lines = inner.lines();
    let first = lines.next()?.trim();
    let rest = first.strip_prefix("[!")?;
    let end = rest.find(']')?;
    let mut kind = rest[..end].to_lowercase();
    let mut tail = rest[end + 1..].trim_start();
    // the reference editor fold markers: `[!type]-` starts folded, `[!type]+` starts
    // expanded; without a marker the callout is not collapsible.
    let mut foldable = None;
    if let Some(stripped) = tail.strip_prefix('-') {
        foldable = Some(true);
        tail = stripped.trim_start();
    } else if let Some(stripped) = tail.strip_prefix('+') {
        foldable = Some(false);
        tail = stripped.trim_start();
    }
    // Marker on the kind token itself (`[!note-]`).
    if let Some(stripped) = kind.strip_suffix('-') {
        foldable = Some(true);
        kind = stripped.to_string();
    } else if let Some(stripped) = kind.strip_suffix('+') {
        foldable = Some(false);
        kind = stripped.to_string();
    }
    if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let title = if tail.is_empty() {
        titleize(&kind)
    } else {
        tail.to_string()
    };
    let body = lines.collect::<Vec<_>>().join("\n");
    Some(Callout {
        kind,
        title,
        body,
        body_text: NestedMarkdown::default(),
        key: 0,
        foldable,
    })
}

fn titleize(kind: &str) -> String {
    let mut chars = kind.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn callout_icon(kind: &str) -> gpui_kit::component::IconName {
    use gpui_kit::component::IconName::*;
    match kind {
        "note" => Info,
        "abstract" | "summary" | "tldr" => BookOpen,
        "info" => Info,
        "todo" => Check,
        "tip" | "hint" | "important" => Star,
        "success" | "check" | "done" => Check,
        "question" | "help" | "faq" => Info,
        "warning" | "caution" | "attention" => TriangleAlert,
        "failure" | "fail" | "missing" => TriangleAlert,
        "danger" | "error" | "bug" => TriangleAlert,
        "example" => BookOpen,
        "quote" | "cite" => BookOpen,
        _ => Info,
    }
}

/// Callouts are a flat tint. Their icon and title carry the stronger colour.
pub(crate) fn callout_fill(accent: Hsla, cx: &App) -> Hsla {
    accent.opacity(if cx.theme().is_dark() { 0.11 } else { 0.08 })
}

fn callout_accent(kind: &str, ctx: Option<&PreviewCtx>, cx: &App) -> gpui_kit::Hsla {
    let custom_role = ctx
        .and_then(|ctx| ctx.style.callout_tokens.get(kind))
        .map(String::as_str);
    let role = custom_role.unwrap_or(match kind {
        "warning" | "caution" | "attention" => "warning",
        "failure" | "fail" | "missing" | "danger" | "error" | "bug" => "danger",
        "success" | "check" | "done" | "tip" | "hint" | "important" => "success",
        _ => "info.background",
    });
    if custom_role == Some("link") {
        return ctx.map_or(cx.theme().link, |ctx| {
            resolved_color(ctx, "link", cx.theme().link)
        });
    }
    let color = semantic_color(role, ctx, cx);
    let has_snippet_color = ctx.is_some_and(|ctx| {
        let token = crate::style_snippets::color_token_for_role(role);
        ctx.style.colors.contains_key(token)
    });
    let chroma = (1.0 - (2.0 * color.l - 1.0).abs()) * color.s;
    if custom_role.is_none() && !has_snippet_color && role == "info.background" {
        if let Some(accent) = crate::theme::note_color("rista.callout", cx) {
            return accent;
        }
        if chroma < 0.08 {
            return cx.theme().blue;
        }
    }
    color
}

pub(crate) fn semantic_color(role: &str, ctx: Option<&PreviewCtx>, cx: &App) -> Hsla {
    let theme = cx.theme();
    let color_token = crate::style_snippets::color_token_for_role(role);
    ctx.and_then(|ctx| ctx.style.colors.get(color_token).copied())
        .unwrap_or_else(|| match role {
            "foreground" => theme.foreground,
            "muted.foreground" => theme.muted_foreground,
            // An unstyled tag inherits the link colour. Explicit snippet roles
            // and Markdown links keep their own colour.
            "link" if !ctx.is_some_and(|ctx| ctx.style.tag_token.is_some()) => {
                crate::theme::note_color("rista.tag", cx).unwrap_or(theme.link)
            }
            "link" => theme.link,
            "info.background" => theme.info,
            "warning" => theme.warning,
            "danger" => theme.danger,
            "success" => theme.success,
            "accent.background" => theme.accent,
            "background" => theme.background,
            "border" => theme.border,
            _ => theme.info,
        })
}

// ── Link preview cards ──────────────────────────────────────────────
//
// A paragraph that is exactly one bare `https://…` link renders as a
// bookmark card (rich ) once its OpenGraph metadata has loaded.

/// Fetch state for a card, keyed by URL — global since the same link
/// shows the same card in every note.
enum CardFetch {
    Pending,
    Done(Option<LinkCard>),
}

#[derive(Clone, Debug)]
struct LinkCard {
    title: String,
    description: String,
    image: Option<String>,
    site: String,
}

static LINK_CARDS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, CardFetch>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

#[derive(Debug, Clone)]
struct BareLink {
    url: String,
}

struct LinkCardPlugin;

impl MarkdownPlugin for LinkCardPlugin {
    fn name(&self) -> &str {
        "link-card"
    }

    fn is_block(&self) -> bool {
        true
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::Paragraph(paragraph) = node else {
            return None;
        };
        let url = match paragraph.children.as_slice() {
            // A bare URL GFM-autolinked into a Link — visible text must be
            // the URL itself so `[title](url)` stays an inline link.
            [mdast::Node::Link(link)] => match link.children.as_slice() {
                [mdast::Node::Text(text)] if text.value.trim() == link.url.trim() => {
                    link.url.trim()
                }
                _ => return None,
            },
            // Autolink off: the paragraph is one plain-text URL.
            [mdast::Node::Text(text)] => {
                let value = text.value.trim();
                if value.chars().any(char::is_whitespace) {
                    return None;
                }
                value
            }
            _ => return None,
        };
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return None;
        }
        Some(
            MarkdownNode::new(
                "link-card",
                BareLink {
                    url: url.to_string(),
                },
            )
            .text(url.to_string()),
        )
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let link = node.data::<BareLink>().expect("link card data");
        let url = link.url.clone();

        enum Show {
            Loading,
            Card(Box<LinkCard>),
            Fallback,
        }
        let show = match LINK_CARDS.lock().ok().as_deref() {
            Some(map) => match map.get(&url) {
                Some(CardFetch::Pending) => Show::Loading,
                Some(CardFetch::Done(Some(card))) => Show::Card(Box::new(card.clone())),
                Some(CardFetch::Done(None)) => Show::Fallback,
                None => Show::Loading,
            },
            None => Show::Fallback,
        };
        if matches!(show, Show::Loading) {
            let unseen = LINK_CARDS
                .lock()
                .ok()
                .is_some_and(|m| !m.contains_key(&url));
            if unseen {
                if let Ok(mut map) = LINK_CARDS.lock() {
                    map.insert(url.clone(), CardFetch::Pending);
                }
                queue_card_fetch(&url, cx);
            }
        }
        let theme = cx.theme();

        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&url, &mut hasher);
        let key = std::hash::Hasher::finish(&hasher) as usize;
        let open = url.clone();

        match show {
            Show::Loading | Show::Fallback => h_flex()
                .id(("linkcard-pending", key))
                .w_full()
                .px_3()
                .py_2()
                .gap_2()
                .items_center()
                .rounded(theme.radius)
                .border_1()
                .border_color(theme.border)
                .cursor_pointer()
                .on_click(move |_, _window, cx| cx.open_url(&open))
                .child(
                    Icon::new(gpui_kit::component::IconName::Globe)
                        .size_4()
                        .text_color(theme.muted_foreground),
                )
                .child(
                    div()
                        .text_label()
                        .text_color(theme.muted_foreground)
                        .child(url),
                )
                .into_any_element(),
            Show::Card(card) => {
                let title = if card.title.is_empty() {
                    url.clone()
                } else {
                    card.title.clone()
                };
                let mut card_body = h_flex()
                    .id(("linkcard", key))
                    .w_full()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_click(move |_, _window, cx| cx.open_url(&open))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .px_3()
                            .py_2()
                            .gap_1()
                            .child(div().text_label().font_semibold().child(title))
                            .when(!card.description.is_empty(), |this| {
                                this.child(
                                    div()
                                        .text_caption()
                                        .text_color(theme.muted_foreground)
                                        .child(card.description.clone()),
                                )
                            })
                            .child(
                                div()
                                    .text_caption()
                                    .text_color(theme.muted_foreground)
                                    .child(card.site.clone()),
                            ),
                    );
                if let Some(image) = card.image.clone() {
                    card_body = card_body.child(
                        gpui::img(image)
                            .w(px(112.))
                            .h_full()
                            .object_fit(gpui::ObjectFit::Cover),
                    );
                }
                card_body.into_any_element()
            }
        }
    }
}

fn queue_card_fetch(url: &str, cx: &mut App) {
    let url = url.to_string();
    cx.spawn(async move |cx| {
        let data = cx
            .background_executor()
            .spawn({
                let url = url.clone();
                async move { fetch_link_card(&url) }
            })
            .await;
        if let Ok(mut map) = LINK_CARDS.lock() {
            map.insert(url, CardFetch::Done(data));
        }
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// Fetch `url` and scrape OpenGraph + `<title>` metadata. Blocking —
/// must run on the background executor.
fn fetch_link_card(url: &str) -> Option<LinkCard> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(8)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut response = agent.get(url).call().ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response.body_mut().read_to_vec().ok()?;
    let html = String::from_utf8_lossy(&bytes[..bytes.len().min(512 * 1024)]);
    let head = &html[..html.find("</head>").unwrap_or(html.len())];

    let mut title = None;
    let mut description = None;
    let mut image = None;
    let mut site = None;
    for tag in head.match_indices("<meta") {
        let rest = &head[tag.0..];
        let end = rest.find('>').map(|e| e + 1).unwrap_or(rest.len());
        let tag = &rest[..end];
        let Some(content) = tag_attr(tag, "content") else {
            continue;
        };
        match tag_attr(tag, "property")
            .or_else(|| tag_attr(tag, "name"))
            .as_deref()
        {
            Some("og:title") => {
                title.get_or_insert(decode_entities(&content));
            }
            Some("og:description") | Some("description") | Some("twitter:description") => {
                description.get_or_insert(decode_entities(&content));
            }
            Some("og:image") | Some("twitter:image") => {
                image.get_or_insert(absolute_url(url, &content));
            }
            Some("og:site_name") => {
                site.get_or_insert(decode_entities(&content));
            }
            _ => {}
        }
    }
    if title.is_none() {
        if let Some(start) = head.find("<title") {
            if let Some(open_end) = head[start..].find('>').map(|e| start + e + 1) {
                if let Some(close) = head[open_end..].find("</title>") {
                    title = Some(decode_entities(head[open_end..open_end + close].trim()));
                }
            }
        }
    }
    let site = site.unwrap_or_else(|| host_of(url));
    let mut description = description.unwrap_or_default();
    if description.len() > 200 {
        description.truncate(197);
        description.push('…');
    }
    Some(LinkCard {
        title: title.unwrap_or_else(|| host_of(url)),
        description,
        image,
        site,
    })
}

fn tag_attr(tag: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{name}={quote}");
        if let Some(start) = tag.find(&needle) {
            let rest = &tag[start + needle.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

fn host_of(url: &str) -> String {
    url.split('/')
        .nth(2)
        .unwrap_or(url)
        .trim_start_matches("www.")
        .to_string()
}

/// Resolve a possibly-relative og:image against the page URL.
fn absolute_url(base: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        href.to_string()
    } else if let Some(rest) = href.strip_prefix("//") {
        format!("https:{rest}")
    } else if href.starts_with('/') {
        let host = base.split('/').take(3).collect::<Vec<_>>().join("/");
        format!("{host}{href}")
    } else {
        let base_dir = base.rsplit_once('/').map(|(dir, _)| dir).unwrap_or(base);
        format!("{base_dir}/{href}")
    }
}

fn decode_entities(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&amp;", "&")
        .trim()
        .to_string()
}

// ------------------------------------------------------------------
// Inline ```` ```base ```` embeds — a vault database inside a note.
// ------------------------------------------------------------------

struct BaseEmbed {
    language: String,
    spec: String,
}

struct BaseEmbedPlugin {
    ctx: PreviewCtx,
}

impl MarkdownPlugin for BaseEmbedPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "base-embed"
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::Code(code) = node else {
            return None;
        };
        let language = code.lang.as_deref()?.to_ascii_lowercase();
        if !matches!(language.as_str(), "base" | "dataview" | "dataviewjs") {
            return None;
        }
        Some(
            MarkdownNode::new(
                "base-embed",
                BaseEmbed {
                    language,
                    spec: code.value.clone(),
                },
            )
            .accessibility_label("Database"),
        )
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let embed = node.data::<BaseEmbed>().expect("base-embed node data");
        let key = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            embed.language.hash(&mut hasher);
            embed.spec.hash(&mut hasher);
            // `this` differs per host — identical specs in different
            // notes must not share the cached view entity.
            self.ctx.doc_path.hash(&mut hasher);
            hasher.finish()
        };
        let view = {
            let mut views = self.ctx.views.lock().expect("embed views");
            match views.get(&key) {
                Some(view) => view.clone(),
                None => {
                    let view = cx.new(|cx| {
                        crate::bases::BaseView::for_inline(
                            crate::bases::SpecSrc::fence(&embed.language, embed.spec.clone()),
                            self.ctx.vault.clone(),
                            self.ctx.workspace.clone(),
                            self.ctx.doc_path.clone(),
                            window,
                            cx,
                        )
                    });
                    views.insert(key, view.clone());
                    view
                }
            }
        };
        div()
            .w_full()
            .when(embed.language == "base", |d| d.h(px(320.)))
            .my_2()
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius)
            .overflow_hidden()
            .child(view)
    }
}

#[derive(Debug, PartialEq, Eq, Hash)]
struct PdfEmbed {
    target: crate::pdf::PdfTarget,
    offset: usize,
}

impl PdfEmbed {
    fn parse_block(node: &mdast::Node, offset: usize) -> Option<Self> {
        let mdast::Node::Paragraph(paragraph) = node else {
            return None;
        };
        let [image] = paragraph.children.as_slice() else {
            return None;
        };
        Self::parse(image, offset)
    }

    fn parse(node: &mdast::Node, offset: usize) -> Option<Self> {
        let mdast::Node::Image(image) = node else {
            return None;
        };
        let url = url::Url::parse(&image.url).ok()?;
        if url.scheme() != "rista-pdf" {
            return None;
        }
        let (_, target) = url.query_pairs().find(|(name, _)| name == "target")?;
        Some(Self {
            target: crate::pdf::PdfTarget::parse(&target)?,
            offset: offset + node.position()?.start.offset,
        })
    }
}

struct PdfEmbedPlugin {
    ctx: PreviewCtx,
    block: bool,
}

impl MarkdownPlugin for PdfEmbedPlugin {
    fn is_block(&self) -> bool {
        self.block
    }

    fn name(&self) -> &str {
        if self.block {
            "pdf-embed-block"
        } else {
            "pdf-embed"
        }
    }

    fn parse(&self, node: &mdast::Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let embed = if self.block {
            PdfEmbed::parse_block(node, cx.offset())?
        } else {
            PdfEmbed::parse(node, cx.offset())?
        };
        let name = embed.target.file.clone();
        Some(MarkdownNode::new(self.name(), embed).accessibility_label(name))
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use std::hash::{Hash, Hasher};
        let embed = node.data::<PdfEmbed>().expect("PDF embed target");
        let target = &embed.target;
        let vault = self.ctx.vault.read(cx);
        let path = target.resolve(
            self.ctx.doc_path.as_deref(),
            vault.root.as_deref(),
            &vault.explorer_path_snapshot(),
        );
        let Some(path) = path else {
            return div()
                .my_2()
                .text_label()
                .text_color(cx.theme().muted_foreground)
                .child(format!(
                    "{}: {}",
                    self.ctx
                        .language
                        .text("PDF not found", "Fant ikke PDF-filen"),
                    target.file
                ))
                .into_any_element();
        };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        path.hash(&mut hasher);
        embed.hash(&mut hasher);
        self.ctx.doc_path.hash(&mut hasher);
        let key = hasher.finish();
        let mut views = self.ctx.pdf_views.lock().expect("PDF embed views");
        let view = if let Some(view) = views.get(&key) {
            view.clone()
        } else {
            if views.len() >= 16 {
                return div()
                    .my_2()
                    .text_label()
                    .child(self.ctx.language.text(
                        "Too many PDF embeds in one note. Open the PDF in a tab.",
                        "For mange PDF-innbygginger i ett notat. Åpne PDF-filen i en fane.",
                    ))
                    .into_any_element();
            }
            let view = cx.new(|cx| {
                crate::pdf::PdfView::new(path, target.page, self.ctx.language, window, cx)
            });
            views.insert(key, view.clone());
            view
        };
        view.update(cx, |view, cx| {
            view.set_language(self.ctx.language, window, cx)
        });
        div()
            .w_full()
            .h(px(target.height as f32))
            .my_2()
            .overflow_hidden()
            .border_1()
            .border_color(cx.theme().border)
            .child(view)
            .into_any_element()
    }
}

/// `![[Board.canvas]]` and `![[tide.mp3]]` reach the parser as images with a
/// scheme of their own.
struct FileEmbed {
    target: String,
    /// `|300` after the name: the height of the frame.
    height: Option<f32>,
}

impl FileEmbed {
    fn parse(node: &mdast::Node, scheme: &str, block: bool) -> Option<Self> {
        let node = if block {
            let mdast::Node::Paragraph(paragraph) = node else {
                return None;
            };
            let [image] = paragraph.children.as_slice() else {
                return None;
            };
            image
        } else {
            node
        };
        let mdast::Node::Image(image) = node else {
            return None;
        };
        let url = url::Url::parse(&image.url).ok()?;
        if url.scheme() != scheme {
            return None;
        }
        let value = |name: &str| {
            url.query_pairs()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
        };
        Some(Self {
            target: value("target")?,
            height: value("height").and_then(|height| height.parse().ok()),
        })
    }

    /// One line in place of a file that cannot be shown.
    fn note(text: String, cx: &App) -> AnyElement {
        div()
            .my_2()
            .text_label()
            .text_color(cx.theme().muted_foreground)
            .child(text)
            .into_any_element()
    }
}

/// The board an embed names: by its path in the vault, else by its name.
fn resolve_canvas(
    vault: &crate::vault::Vault,
    target: &str,
    source: Option<&Path>,
) -> Option<PathBuf> {
    source
        .and_then(|source| vault.resolve_wikilink_from(target, source))
        .or_else(|| vault.resolve_wikilink(target))
        .filter(|path| crate::canvas::is_canvas(path))
        .or_else(|| {
            let name = Path::new(target).file_name()?.to_str()?.to_lowercase();
            vault
                .notes
                .iter()
                .find(|path| {
                    path.file_name()
                        .and_then(|file| file.to_str())
                        .is_some_and(|file| file.to_lowercase() == name)
                })
                .cloned()
        })
}

struct CanvasEmbedPlugin {
    ctx: PreviewCtx,
    block: bool,
}

impl MarkdownPlugin for CanvasEmbedPlugin {
    fn is_block(&self) -> bool {
        self.block
    }

    fn name(&self) -> &str {
        if self.block {
            "canvas-embed-block"
        } else {
            "canvas-embed"
        }
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let embed = FileEmbed::parse(node, "rista-canvas", self.block)?;
        let name = embed.target.clone();
        Some(MarkdownNode::new(self.name(), embed).accessibility_label(name))
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let embed = node.data::<FileEmbed>().expect("canvas embed target");
        let language = self.ctx.language;
        let path = resolve_canvas(
            self.ctx.vault.read(cx),
            &embed.target,
            self.ctx.doc_path.as_deref(),
        );
        let Some(path) = path else {
            return FileEmbed::note(
                format!(
                    "{}: {}",
                    language.text("Canvas not found", "Fant ikke lerretet"),
                    embed.target
                ),
                cx,
            );
        };
        let Some(sketch) = crate::canvas_view::BoardSketch::of(&path, cx) else {
            return FileEmbed::note(
                format!(
                    "{}: {}",
                    language.text(
                        "This canvas cannot be drawn here",
                        "Lerretet kan ikke tegnes her"
                    ),
                    embed.target
                ),
                cx,
            );
        };
        let name = file_stem(&embed.target);
        let cards = match (sketch.cards(), language) {
            (0, _) => language.text("Empty canvas", "Tomt lerret").to_owned(),
            (1, crate::settings::Language::English) => "1 card".to_owned(),
            (count, crate::settings::Language::English) => format!("{count} cards"),
            (count, crate::settings::Language::Norwegian) => format!("{count} kort"),
        };
        let label = format!(
            "{} {name} · {cards}",
            language.text("Open canvas", "Åpne lerretet")
        );
        let theme = cx.theme();
        let workspace = self.ctx.workspace.clone();
        div()
            .id(SharedString::from(format!(
                "canvas-embed-{}",
                path.display()
            )))
            .named_action(label.clone(), theme.ring)
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .w_full()
            .h(px(embed.height.unwrap_or(260.).clamp(120., 2000.)))
            .my_2()
            .relative()
            .overflow_hidden()
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .bg(theme.background)
            .cursor_pointer()
            .child(sketch.element(cx))
            .child(
                h_flex()
                    .absolute()
                    .left(px(8.))
                    .bottom(px(6.))
                    .gap_1p5()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.))
                    .bg(theme.background.opacity(0.86))
                    .text_caption()
                    .child(div().font_semibold().child(name))
                    .child(div().text_color(theme.muted_foreground).child(cards)),
            )
            .on_click(move |_, window, cx| {
                // In Live the row would take the click to edit the line.
                cx.stop_propagation();
                let path = path.clone();
                let _ = workspace.update(cx, |ws, cx| ws.open_document(path, window, cx));
            })
            .into_any_element()
    }
}

struct MediaEmbedPlugin {
    ctx: PreviewCtx,
    block: bool,
}

/// The file at `target` as a path from the note's folder, as an image may
/// be written. A target that leaves the vault, by `..`, from the root of the
/// disk or through a link, names nothing.
fn beside_in_vault(root: &Path, note: &Path, target: &str) -> Option<PathBuf> {
    if crate::native_path::names_a_server(target) {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let file = note.parent()?.join(target).canonicalize().ok()?;
    (file.starts_with(&root) && file.is_file()).then_some(file)
}

impl MarkdownPlugin for MediaEmbedPlugin {
    fn is_block(&self) -> bool {
        self.block
    }

    fn name(&self) -> &str {
        if self.block {
            "media-embed-block"
        } else {
            "media-embed"
        }
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let embed = FileEmbed::parse(node, "rista-media", self.block)?;
        let name = embed.target.clone();
        Some(MarkdownNode::new(self.name(), embed).accessibility_label(name))
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let embed = node.data::<FileEmbed>().expect("media embed target");
        let language = self.ctx.language;
        let path = self
            .ctx
            .vault
            .read(cx)
            .resolve_link_target(&embed.target)
            .or_else(|| {
                let root = self.ctx.vault.read(cx).root.clone()?;
                beside_in_vault(&root, self.ctx.doc_path.as_deref()?, &embed.target)
            });
        let Some(path) = path else {
            return FileEmbed::note(
                format!(
                    "{}: {}",
                    language.text("File not found", "Fant ikke filen"),
                    embed.target
                ),
                cx,
            );
        };
        if crate::media::kind(&embed.target) == Some(crate::media::Kind::Audio) {
            return crate::media::player(&path, language, cx).into_any_element();
        }
        // A film is not played inside the note. It opens in the system's player.
        let theme = cx.theme();
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        let open = language.text("Open in default app", "Åpne i standardappen");
        h_flex()
            .w_full()
            .max_w(px(520.))
            .my_2()
            .px_2()
            .py_1p5()
            .gap_2()
            .items_center()
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .bg(theme.group_box)
            .child(
                Icon::new(assets::IconName::Film)
                    .size_4()
                    .text_color(theme.muted_foreground),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_label()
                    .child(name.clone()),
            )
            .child(
                Button::new(SharedString::from(format!("open-film-{}", path.display())))
                    .xsmall()
                    .label(open)
                    .accessibility_label(format!("{open} · {name}"))
                    .on_click(move |_, _, cx| {
                        // In Live the row would take the click to edit the line.
                        cx.stop_propagation();
                        crate::native_path::open_in_default_app(&path, cx);
                    }),
            )
            .into_any_element()
    }
}

struct QueryEmbed {
    query: String,
}

struct QueryEmbedPlugin {
    ctx: PreviewCtx,
}

impl MarkdownPlugin for QueryEmbedPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "query-embed"
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::Code(code) = node else {
            return None;
        };
        if code.lang.as_deref() != Some("query") {
            return None;
        }
        let query = code.value.clone();
        let name = format!("{}: {query}", self.ctx.language.text("query", "spørring"));
        Some(MarkdownNode::new("query-embed", QueryEmbed { query }).accessibility_label(name))
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let embed = node.data::<QueryEmbed>().expect("query-embed node data");
        let key = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            embed.query.hash(&mut hasher);
            self.ctx.doc_path.hash(&mut hasher);
            hasher.finish()
        };
        let view = {
            let mut views = self.ctx.query_views.lock().expect("query embed views");
            match views.get(&key) {
                Some(view) => view.clone(),
                None => {
                    let query = embed.query.clone();
                    let vault = self.ctx.vault.clone();
                    let workspace = self.ctx.workspace.clone();
                    let view = cx
                        .new(|cx| crate::query_embed::QueryView::new(query, vault, workspace, cx));
                    view.update(cx, |view, cx| view.start(cx));
                    views.insert(key, view.clone());
                    view
                }
            }
        };
        div().w_full().my_2().child(view)
    }
}

// ------------------------------------------------------------------
// `::: columns` fenced layout — `preprocess` rewrites the container
// into a `columns` code fence whose `:::colsep:::` lines split the
// columns. Each column renders nested markdown side-by-side.
// ------------------------------------------------------------------

struct ColumnBlock {
    columns: Vec<(String, NestedMarkdown)>,
}

struct ColumnBlockPlugin {
    ctx: PreviewCtx,
    folds: CalloutFolds,
}

impl MarkdownPlugin for ColumnBlockPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "column-block"
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::Code(code) = node else {
            return None;
        };
        if code.lang.as_deref() != Some("columns") {
            return None;
        }
        let columns = code.value.split(":::colsep:::");
        let columns = columns
            .map(|column| (column.trim_matches('\n').to_owned(), Default::default()))
            .collect();
        Some(MarkdownNode::new("column-block", ColumnBlock { columns }))
    }

    fn accessible_text(
        &self,
        node: &MarkdownNode,
        extensions: &MarkdownExtensions,
        cx: &App,
    ) -> Option<SharedString> {
        let block = node.data::<ColumnBlock>()?;
        let columns = block.columns.iter();
        let columns = columns.map(|(column, text)| text.read(column, extensions, cx));
        Some(columns.collect::<Vec<_>>().join("\n").into())
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let block = node.data::<ColumnBlock>().expect("column-block node data");
        let mut row = h_flex()
            .id(own_id(node))
            .w_full()
            .items_start()
            .gap_4()
            .my_2();
        for (ix, (segment, _)) in block.columns.iter().enumerate() {
            let nested = self.ctx.clone();
            row = row.child(
                div().flex_1().min_w_0().child(
                    styled_text_view(
                        SharedString::from(format!("column-{ix}")),
                        segment.clone(),
                        Some(&nested),
                        cx,
                    )
                    .markdown_extensions(extensions(
                        &self.folds,
                        Some(&nested),
                        false,
                    )),
                ),
            );
        }
        row.into_any_element()
    }
}

// ------------------------------------------------------------------
// Editable tables — doc-level tables render with per-cell click
// targets; a click opens the cell dialog and splices the row's pipe
// segment back into source via `Document::set_table_cell`. Nested
// fragments (columns, callouts, transclusions) keep the built-in
// table: writes must land in the document being previewed, so the
// plugin registers only when `doc_anchored`.
// ------------------------------------------------------------------

struct EditableCell {
    /// Transformed source of the cell's content — nested-rendered.
    display: String,
    text: NestedMarkdown,
    /// 1-based source line of the cell's row.
    line: usize,
    /// Cell index within its row.
    col: usize,
}

struct EditableTable {
    /// `rows[0]` is the header row; the rest are body rows.
    rows: Vec<Vec<EditableCell>>,
    /// 1-based source line of the header row (the GFM `---` separator
    /// is always `start + 1`).
    start: usize,
    /// 1-based source line of the last row.
    end: usize,
    /// Column count (header cells).
    cols: usize,
    /// The header row as plain text, which names the cells under it.
    headings: Vec<String>,
    /// GFM column alignment from the `---` separator row.
    align: Vec<mdast::AlignKind>,
    columns: Vec<TableColumn>,
}

impl EditableTable {
    /// What a cell is called while it is a field. Rows count as their
    /// handles do, with the headings as the first.
    fn cell_name(&self, row: usize, col: usize, language: crate::settings::Language) -> String {
        let heading = self.headings.get(col).map(|text| text.trim());
        let heading = heading
            .filter(|text| !text.is_empty())
            .unwrap_or(language.text("Cell", "Celle"));
        let row = row + 1;
        language.pick(
            format!("{heading}, row {row}"),
            format!("{heading}, rad {row}"),
        )
    }
}

/// Sizes in characters. Short columns such as dates and counts give their
/// room to the prose, but no column gets narrower than its longest word.
#[derive(Debug, PartialEq)]
struct TableColumn {
    share: f32,
    word: f32,
}

fn table_columns(rows: &[Vec<String>]) -> Vec<TableColumn> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    (0..cols)
        .map(|col| {
            let cells = || rows.iter().filter_map(|row| row.get(col));
            let longest = cells().map(|cell| cell.chars().count()).max();
            let word = cells()
                .flat_map(|cell| cell.split_whitespace())
                .map(|word| word.chars().count())
                .max();
            TableColumn {
                share: longest.unwrap_or(0).clamp(8, 48) as f32,
                word: word.unwrap_or(0).min(20) as f32,
            }
        })
        .collect()
}

const TABLE_GROUP: &str = "note-table";

struct TablePlugin {
    ctx: PreviewCtx,
    folds: CalloutFolds,
}

impl MarkdownPlugin for TablePlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "editable-table"
    }

    fn parse(&self, node: &mdast::Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::Table(table) = node else {
            return None;
        };
        let rows = table
            .children
            .iter()
            .map(|row| {
                let mdast::Node::TableRow(row) = row else {
                    return Vec::new();
                };
                row.children
                    .iter()
                    .enumerate()
                    .filter_map(|(col, cell)| {
                        let line = cell.position()?.start.line;
                        // mdast-gfm's cell span reaches back to the
                        // preceding `|`, and the last cell in a row
                        // swallows the row's trailing pipe too.
                        let raw = cx
                            .node_source(cell)
                            .unwrap_or_default()
                            .trim()
                            .trim_start_matches('|');
                        let display = raw
                            .strip_suffix('|')
                            .filter(|_| !raw.ends_with("\\|"))
                            .unwrap_or(raw)
                            .trim()
                            .to_string();
                        Some(EditableCell {
                            display,
                            text: NestedMarkdown::default(),
                            line,
                            col,
                        })
                    })
                    .collect()
            })
            .collect::<Vec<Vec<EditableCell>>>();
        let text: Vec<Vec<String>> = table
            .children
            .iter()
            .map(|row| {
                row.children()
                    .into_iter()
                    .flatten()
                    .map(mdast_plain_text)
                    .collect()
            })
            .collect();
        let start = rows
            .first()
            .and_then(|r| r.first())
            .map(|c| c.line)
            .unwrap_or(0);
        let end = rows
            .last()
            .and_then(|r| r.first())
            .map(|c| c.line)
            .unwrap_or(start);
        let cols = rows.first().map(|r| r.len()).unwrap_or(0);
        Some(MarkdownNode::new(
            "editable-table",
            EditableTable {
                rows,
                start,
                end,
                cols,
                align: table.align.clone(),
                columns: table_columns(&text),
                headings: text.into_iter().next().unwrap_or_default(),
            },
        ))
    }

    fn accessible_text(
        &self,
        node: &MarkdownNode,
        extensions: &MarkdownExtensions,
        cx: &App,
    ) -> Option<SharedString> {
        let table = node.data::<EditableTable>()?;
        let mut text = String::new();
        for cell in table.rows.iter().flatten() {
            let _ = writeln!(text, "{}", cell.text.read(&cell.display, extensions, cx));
        }
        Some(text.into())
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::app::{TableCell, TableEditing};
        use crate::table_edit::Step;
        use gpui_kit::component::input::{self, Input};

        let table = node.data::<EditableTable>().expect("editable-table data");
        let theme = cx.theme();
        let table_head_background =
            resolved_color(&self.ctx, "table.head.background", theme.table_head);
        let table_head_foreground = resolved_color(
            &self.ctx,
            "table.head.foreground",
            theme.table_head_foreground,
        );
        let metrics = note_metrics(Some(&self.ctx), cx);
        let em = metrics.size;
        // A row of empty cells is still a row to click in: one line high.
        let line_height = px(em * metrics.line_height);
        let row_height = line_height + px(16.);
        let row_border = theme.border.opacity(0.5);
        let language = self.ctx.language;
        let (start, end, cols) = (
            table.start + self.ctx.line_offset,
            table.end + self.ctx.line_offset,
            table.cols,
        );
        // A table shown from another note is that note's to change.
        let editable = self.ctx.depth == 0;
        let cell_at = |row: usize, col: usize| TableCell {
            path: self.ctx.doc_path.clone(),
            start,
            end,
            cols,
            row,
            col,
            live: self.ctx.live_mode,
        };
        // The cell that is a field right now, and the field. The same note
        // in Preview beside Live shows the cell as it was.
        let live = self.ctx.live_mode;
        let edited = TableEditing::in_window(window, self.ctx.doc_path.as_deref(), cx)
            .filter(|editing| editable && editing.cell.start == start && editing.cell.live == live)
            .map(|editing| (editing.cell.row, editing.cell.col, editing.field.clone()));
        // Preview reads the note a moment after it changes. A row Tab has just
        // added is written in before that, so it is drawn blank until then.
        let blank: Vec<EditableCell> = (0..cols)
            .map(|col| EditableCell {
                display: String::new(),
                text: NestedMarkdown::default(),
                line: 0,
                col,
            })
            .collect();
        let row = edited.as_ref().map_or(0, |(row, ..)| *row);
        let last = row.max(table.rows.len().saturating_sub(1));
        // Header words are bold, so allow for wide letters.
        let width = |ix: usize| {
            table
                .columns
                .get(ix)
                .map_or(0., |col| col.word * em * 0.62 + 24.)
        };
        // A row's handle lies in the first cell's margin and a column's
        // above its heading, clear of the handle that adds a column; each
        // shows with the pointer on its own row or heading, and opens the
        // menu of rows and columns.
        let grip = |id: ElementId, label: String, icon: assets::IconName, at: TableCell| {
            let workspace = self.ctx.workspace.clone();
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                // A stop for Tab, so the menu can be had without a pointer:
                // Return opens it under the handle.
                .tab_index(0)
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.))
                .border_1()
                .border_color(gpui::transparent_black())
                .text_color(theme.muted_foreground)
                .cursor_pointer()
                .opacity(0.)
                .hover(|s| s.opacity(1.).text_color(theme.foreground).bg(theme.muted))
                .focus_visible(|s| {
                    s.opacity(1.)
                        .text_color(theme.foreground)
                        .border_color(theme.ring)
                })
                .child(Icon::new(icon).size(px(11.)))
                .on_click(move |click, window, cx| {
                    cx.stop_propagation();
                    let _ = workspace.update(cx, |ws, cx| {
                        ws.show_table_menu(at.clone(), click.position(), window, cx)
                    });
                })
        };
        let mut tbl = v_flex()
            .w_full()
            .min_w(px((0..table.columns.len()).map(width).sum::<f32>() + 2.))
            .border_1()
            .border_color(row_border)
            .rounded(theme.radius)
            .overflow_hidden();
        for rix in 0..=last {
            let row = table.rows.get(rix).unwrap_or(&blank);
            let row_group = SharedString::from(format!("note-table-row-{start}-{rix}"));
            let mut r = h_flex().w_full().items_stretch().group(row_group.clone());
            if rix == 0 {
                r = r.bg(table_head_background);
            }
            if rix < last {
                r = r.border_b_1().border_color(row_border);
            }
            for (cix, cell) in row.iter().enumerate() {
                let at = cell_at(rix, cell.col);
                let col_group = SharedString::from(format!("note-table-col-{start}-{cix}"));
                // Header cells render their raw text bolded through the
                // nested markdown; `**` only when there is content.
                let display = if rix == 0 && !cell.display.is_empty() {
                    format!("**{}**", cell.display)
                } else {
                    cell.display.clone()
                };
                let field = edited
                    .as_ref()
                    .filter(|(row, col, _)| *row == rix && *col == cell.col)
                    .map(|(_, _, field)| field.clone());
                r = r.child(
                    div()
                        .id(("table-cell", rix * 4096 + cix))
                        .debug_selector(|| format!("note-table-cell-{rix}-{cix}"))
                        .relative()
                        .flex_basis(px(0.))
                        .flex_grow(table.columns.get(cix).map_or(8., |col| col.share))
                        .min_w(px(width(cix)))
                        .min_h(row_height)
                        .px_3()
                        .py_2()
                        .map(|cell| match table.align.get(cix) {
                            Some(mdast::AlignKind::Right) => cell.text_right(),
                            Some(mdast::AlignKind::Center) => cell.text_center(),
                            _ => cell,
                        })
                        .when(rix == 0, |cell| cell.group(col_group.clone()))
                        .when(editable, |cell| {
                            let workspace = self.ctx.workspace.clone();
                            let menu_workspace = self.ctx.workspace.clone();
                            let (begin, menu) = (at.clone(), at.clone());
                            cell.cursor_pointer()
                                .hover(|s| s.bg(theme.muted.opacity(0.35)))
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    let _ = workspace.update(cx, |ws, cx| {
                                        ws.begin_table_cell(begin.clone(), window, cx)
                                    });
                                })
                                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                    let _ = menu_workspace.update(cx, |ws, cx| {
                                        ws.show_table_menu(menu.clone(), event.position, window, cx)
                                    });
                                })
                        })
                        .child({
                            let mut view = styled_text_view(
                                SharedString::from(format!("table-cell-{rix}-{cix}")),
                                display,
                                Some(&self.ctx),
                                cx,
                            );
                            if rix == 0 {
                                view = view.style(
                                    text_style(&self.ctx, cx)
                                        .with_foreground(table_head_foreground),
                                );
                            }
                            view.markdown_extensions(extensions(
                                &self.folds,
                                Some(&self.ctx),
                                false,
                            ))
                        })
                        .when(editable && cix == 0 && field.is_none(), |cell| {
                            cell.child(
                                grip(
                                    ("table-row-grip", rix).into(),
                                    language.pick(
                                        format!("Row {} actions", rix + 1),
                                        format!("Handlinger for rad {}", rix + 1),
                                    ),
                                    assets::IconName::GripVertical,
                                    at.clone(),
                                )
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left_0()
                                .w(px(12.))
                                .group_hover(row_group.clone(), |s| s.opacity(1.)),
                            )
                        })
                        .when(editable && rix == 0 && field.is_none(), |cell| {
                            cell.child(
                                h_flex()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .right_0()
                                    .justify_center()
                                    .child(
                                        grip(
                                            ("table-col-grip", cix).into(),
                                            language.pick(
                                                format!("Column {} actions", cix + 1),
                                                format!("Handlinger for kolonne {}", cix + 1),
                                            ),
                                            assets::IconName::GripHorizontal,
                                            at.clone(),
                                        )
                                        .w(px(28.))
                                        .h(px(12.))
                                        .group_hover(col_group.clone(), |s| s.opacity(1.)),
                                    ),
                            )
                        })
                        // The cell as a field: it lies over the cell, so the
                        // row keeps its height, and the keys move on from it.
                        .when_some(field, |cell, field| {
                            let leave = |step: Step| {
                                let workspace = self.ctx.workspace.clone();
                                move |window: &mut Window, cx: &mut App| {
                                    cx.stop_propagation();
                                    let _ = workspace
                                        .update(cx, |ws, cx| ws.leave_table_cell(step, window, cx));
                                }
                            };
                            let (down, up) = (leave(Step::Down), leave(Step::Up));
                            let (right, left) = (leave(Step::Right), leave(Step::Left));
                            let workspace = self.ctx.workspace.clone();
                            cell.child(
                                h_flex()
                                    .id("table-cell-field")
                                    .debug_selector(|| "table-cell-field".into())
                                    // In Live a click that began here and ended
                                    // beside it opens the table's text.
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .map(|field| {
                                        crate::app::away_from_caret(field, &self.ctx.workspace)
                                    })
                                    .absolute()
                                    .inset(px(2.))
                                    .items_center()
                                    .px(px(6.))
                                    .rounded(px(4.))
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.ring)
                                    .capture_action::<input::Enter>(move |enter, window, cx| {
                                        if enter.shift {
                                            up(window, cx)
                                        } else {
                                            down(window, cx)
                                        }
                                    })
                                    .capture_action::<input::IndentInline>(move |_, window, cx| {
                                        right(window, cx)
                                    })
                                    .capture_action::<input::OutdentInline>(move |_, window, cx| {
                                        left(window, cx)
                                    })
                                    .capture_action::<input::Escape>(move |_, window, cx| {
                                        cx.stop_propagation();
                                        let _ = workspace
                                            .update(cx, |ws, cx| ws.cancel_table_cell(window, cx));
                                    })
                                    // A click in the field is not a click on
                                    // the cell under it.
                                    .on_click(|_, _, cx| cx.stop_propagation())
                                    .child(
                                        Input::new(&field)
                                            .aria_label(table.cell_name(rix, cix, language))
                                            .xsmall()
                                            .text_size(px(em))
                                            // The field's own line is as high
                                            // as the interface's text.
                                            .line_height(line_height)
                                            .h(line_height)
                                            .appearance(false)
                                            .bordered(false)
                                            .focus_bordered(false)
                                            .flex_1()
                                            .min_w_0(),
                                    ),
                            )
                        }),
                );
            }
            tbl = tbl.child(r);
        }
        let end = cell_at(0, 0).last_line();
        // The two handles sit on the frame and appear with the pointer or
        // keyboard focus, so a table at rest holds only the note's own rows.
        let handle = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .debug_selector(|| id.into())
                .named_action(label, theme.ring)
                .absolute()
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme.popover)
                .border_1()
                .border_color(theme.border)
                .text_color(theme.muted_foreground)
                .cursor_pointer()
                .opacity(0.)
                .group_hover(TABLE_GROUP, |s| s.opacity(1.))
                .focus_visible(|s| s.opacity(1.).border_2().border_color(theme.ring))
                .hover(|s| s.opacity(1.).text_color(theme.foreground))
                .child(Icon::new(assets::IconName::Plus).size(px(12.)))
        };
        let add_col = {
            let workspace = self.ctx.workspace.clone();
            handle(
                "table-add-col",
                language.text("Add column", "Legg til kolonne"),
            )
            .top(px(8.))
            .right(px(-8.))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                let _ = workspace.update(cx, |ws, cx| ws.add_table_col(start, end, window, cx));
            })
        };
        let add_row = {
            let workspace = self.ctx.workspace.clone();
            handle("table-add-row", language.text("Add row", "Legg til rad"))
                .bottom(px(-12.))
                .left(px(12.))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    let _ = workspace.update(cx, |ws, cx| ws.add_table_row(end, cols, window, cx));
                })
        };
        div()
            .id(own_id(node))
            .relative()
            .w_full()
            .group(TABLE_GROUP)
            .child(
                // Columns that cannot fit the page scroll instead of vanishing.
                div()
                    .id(("table-scroll", start))
                    .w_full()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .child(tbl),
            )
            .when(editable, |table| table.child(add_col).child(add_row))
            .into_any_element()
    }
}

// ------------------------------------------------------------------
// `![[note]]` transclusion — note content rendered inline.
// ------------------------------------------------------------------

/// Deeper nesting than this renders as a link — cyclic embeds terminate.
const TRANSCLUDE_MAX_DEPTH: usize = 2;

/// Section slice for `![[note#heading]]` / `![[note#^block]]` embeds:
/// heading anchors return the heading through the line before the next
/// heading of equal-or-higher level; `^block` anchors return the block
/// paragraph with the `^id` marker stripped. Fenced code can't spoof
/// a heading. `None` when the anchor isn't in the text.
/// First and last line of the block a `^id` marker names: the
/// contiguous non-blank lines around a trailing ` ^id`, or — for a lone
/// `^id` line set off by a blank line, the structured-block convention
/// for quotes, tables, and code fences — the block above it. A marker in
/// code or a formula counts only when no other line has it.
pub(crate) fn block_lines(lines: &[&str], id: &str) -> Option<(usize, usize)> {
    let marker = format!("^{id}");
    let literal = crate::document::literal_lines(lines);
    let at = (0..lines.len())
        .filter(|&ix| {
            let t = lines[ix].trim_end();
            t.trim_start() == marker || t.ends_with(&format!(" {marker}"))
        })
        .min_by_key(|&ix| literal[ix].is_some())?;
    let blank = |i: usize| literal[i].is_none() && lines[i].trim().is_empty();
    let mut e = at;
    if lines[at].trim() == marker && at > 0 && blank(at - 1) {
        e = (0..at).rev().find(|&i| !blank(i))?;
    } else {
        while e + 1 < lines.len() && !blank(e + 1) {
            e += 1;
        }
    }
    let mut s = e.min(at);
    while s > 0 && !blank(s - 1) {
        s -= 1;
    }
    Some((s, e))
}

fn slice_section(text: &str, anchor: &str) -> Option<String> {
    let anchor = anchor.trim();
    if anchor.is_empty() {
        return None;
    }
    let lines: Vec<&str> = text.split('\n').collect();
    fn heading_at(l: &str, in_fence: bool) -> Option<(usize, &str)> {
        if in_fence {
            return None;
        }
        let t = l.trim_start();
        let level = t.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&level) && t.chars().nth(level) == Some(' ') {
            Some((level, t[level + 1..].trim()))
        } else {
            None
        }
    }

    // `^block-id` — the block the marker names.
    if let Some(id) = anchor.strip_prefix('^') {
        let marker = format!("^{id}");
        let (s, e) = block_lines(&lines, id)?;
        let mut block = lines[s..=e].to_vec();
        let last = block.len() - 1;
        block[last] = block[last]
            .trim_end()
            .strip_suffix(&marker)
            .map(|s| s.trim_end())
            .unwrap_or(block[last]);
        return Some(block.join("\n"));
    }

    // `#heading` — from the heading through the line before the next
    // heading at the same or shallower level.
    let mut in_fence = false;
    let mut start: Option<(usize, usize)> = None;
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        if t.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if let Some((level, title)) = heading_at(l, in_fence) {
            if title.eq_ignore_ascii_case(anchor) {
                start = Some((i, level));
                break;
            }
        }
    }
    let (i, level) = start?;
    let mut end = lines.len();
    in_fence = false;
    for (j, l) in lines.iter().enumerate().skip(i + 1) {
        let t = l.trim_start();
        if t.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if let Some((l2, _)) = heading_at(l, in_fence) {
            if l2 <= level {
                end = j;
                break;
            }
        }
    }
    Some(lines[i..end].join("\n"))
}

struct Transclude {
    target: String,
    /// `|height` suffix on `.base` embeds — pixel height of the frame.
    height: Option<f32>,
    read: std::sync::Mutex<Option<ReadEmbed>>,
}

/// What a screen reader has read of an embed, kept until its file is another.
struct ReadEmbed {
    /// The index of the vault when the file was last looked at.
    epoch: u64,
    file: Option<(PathBuf, crate::vault::ContentStamp)>,
    text: EmbedText,
}

enum EmbedText {
    Name(SharedString),
    Note {
        content: String,
        text: NestedMarkdown,
        /// Made once for a note, and not for each frame.
        extensions: Box<MarkdownExtensions>,
    },
}

impl Transclude {
    fn parse(node: &mdast::Node, block: bool) -> Option<Self> {
        let node = if block {
            let mdast::Node::Paragraph(paragraph) = node else {
                return None;
            };
            let [image] = paragraph.children.as_slice() else {
                return None;
            };
            image
        } else {
            node
        };
        let mdast::Node::Image(image) = node else {
            return None;
        };
        let target = image.url.strip_prefix("transclude:")?;
        // `![[db.base|400]]` — a trailing `|N` is the embed height.
        let (target, height) = match target.rsplit_once('|') {
            Some((t, h)) => (t.to_string(), h.parse::<f32>().ok()),
            None => (target.to_string(), None),
        };
        Some(Self {
            target,
            height,
            read: Default::default(),
        })
    }

    /// The part of a note that the link names: a section, a block, or all of
    /// it without its properties.
    fn content(&self, note: &str) -> Option<String> {
        let start = crate::properties::frontmatter_span(note).map_or(0, |span| span.end);
        let text = &note[start..];
        match self.target.split_once('#') {
            // A missing anchor renders the link fallback rather than the
            // whole note.
            Some((_, anchor)) => slice_section(text, anchor),
            None => Some(text.to_owned()),
        }
    }
}

struct TranscludePlugin {
    ctx: PreviewCtx,
    folds: CalloutFolds,
    block: bool,
}

impl TranscludePlugin {
    fn resolve(&self, target: &str, cx: &App) -> Option<PathBuf> {
        let vault = self.ctx.vault.read(cx);
        let source = self.ctx.doc_path.as_deref();
        source
            .and_then(|source| vault.resolve_wikilink_from(target, source))
            .or_else(|| vault.resolve_wikilink(target))
    }

    /// The context of a note embedded in this one. `this` inside its own
    /// embeds is the embedded file, not the page hosting it.
    fn inside(&self, path: Option<PathBuf>) -> PreviewCtx {
        PreviewCtx {
            depth: self.ctx.depth + 1,
            line_offset: 0,
            doc_path: path,
            ..self.ctx.clone()
        }
    }

    /// The text of an embed whose file is at `path`.
    fn read(&self, embed: &Transclude, path: Option<&Path>) -> EmbedText {
        let note = match path {
            Some(path) if crate::app::is_base(path) => {
                let name = format!("Database: {}", crate::native_path::name(path));
                return EmbedText::Name(name.into());
            }
            Some(path) if self.ctx.depth < TRANSCLUDE_MAX_DEPTH => {
                std::fs::read_to_string(path).ok()
            }
            _ => None,
        };
        // Else the link is shown.
        let Some(content) = note.and_then(|note| embed.content(&note)) else {
            return EmbedText::Name(embed.target.clone().into());
        };
        let inside = self.inside(path.map(Path::to_owned));
        EmbedText::Note {
            content,
            text: NestedMarkdown::default(),
            extensions: Box::new(extensions(&self.folds, Some(&inside), false)),
        }
    }

    fn names_a_lost_picture(&self, target: &str, cx: &App) -> bool {
        let (note, section) = target.split_once('#').unwrap_or_default();
        let file = target.rsplit('/').next().unwrap_or(target);
        !note.is_empty()
            && !note.contains('.')
            && crate::vault::is_image_file(Path::new(section))
            && self.ctx.vault.read(cx).image_resolver()(file).is_none()
    }
}

impl MarkdownPlugin for TranscludePlugin {
    fn is_block(&self) -> bool {
        self.block
    }

    fn name(&self) -> &str {
        if self.block {
            "transclude-block"
        } else {
            "transclude"
        }
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        Some(MarkdownNode::new(
            self.name(),
            Transclude::parse(node, self.block)?,
        ))
    }

    fn accessible_text(
        &self,
        node: &MarkdownNode,
        _extensions: &MarkdownExtensions,
        cx: &App,
    ) -> Option<SharedString> {
        let embed = node.data::<Transclude>()?;
        let epoch = self.ctx.vault.read(cx).index_epoch();
        let mut kept = embed.read.lock().ok()?;
        // Also an embed out of sight is read for each frame. Its file is only
        // looked for again when the vault has heard of a change.
        if kept.as_ref().is_none_or(|kept| kept.epoch != epoch) {
            let file = self
                .resolve(&embed.target, cx)
                .and_then(|path| crate::vault::content_stamp(&path).map(|stamp| (path, stamp)));
            let text = match kept.take() {
                Some(kept) if kept.file == file => kept.text,
                _ => self.read(embed, file.as_ref().map(|(path, _)| path.as_path())),
            };
            *kept = Some(ReadEmbed { epoch, file, text });
        }
        match &kept.as_ref()?.text {
            EmbedText::Name(name) => Some(name.clone()),
            EmbedText::Note {
                content,
                text,
                extensions,
            } => Some(text.read(content, extensions, cx)),
        }
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let embed = node.data::<Transclude>().expect("transclude node data");
        let theme = cx.theme().clone();
        let resolved = self.resolve(&embed.target, cx);
        let anchor = embed.target.split_once('#').map(|(_, a)| a.to_string());
        // `![[db.base]]` embeds the live base view —
        // key by target (including the anchor) so equal YAML in different files stays independent.
        if let Some(path) = resolved.as_ref().filter(|p| crate::app::is_base(p)) {
            if let Ok(spec) = std::fs::read_to_string(path) {
                let key = {
                    use std::hash::{Hash, Hasher};
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    "transclude".hash(&mut hasher);
                    embed.target.hash(&mut hasher);
                    self.ctx.doc_path.hash(&mut hasher);
                    hasher.finish()
                };
                let view = {
                    let mut views = self.ctx.views.lock().expect("embed views");
                    match views.get(&key) {
                        Some(view) if view.read(cx).matches_transclusion(&spec) => view.clone(),
                        _ => {
                            let view = cx.new(|cx| {
                                let mut view = crate::bases::BaseView::for_inline(
                                    crate::bases::SpecSrc::Transclusion {
                                        target: embed.target.clone(),
                                        spec,
                                    },
                                    self.ctx.vault.clone(),
                                    self.ctx.workspace.clone(),
                                    self.ctx.doc_path.clone(),
                                    window,
                                    cx,
                                );
                                // Apply the initial anchor only once, preserving later tab choices.
                                if let Some(anchor) = anchor.as_deref() {
                                    view.select_view_by_name(anchor, cx);
                                }
                                view
                            });
                            views.insert(key, view.clone());
                            view
                        }
                    }
                };
                return div()
                    .id(own_id(node))
                    .w_full()
                    .h(px(embed.height.unwrap_or(320.).clamp(80., 4000.)))
                    .my_2()
                    .border_1()
                    .border_color(theme.border)
                    .rounded(theme.radius)
                    .overflow_hidden()
                    .child(view)
                    .into_any_element();
            }
        }
        let source = resolved
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok());
        let embedded_classes = source
            .as_deref()
            .map(crate::properties::frontmatter_cssclasses)
            .unwrap_or_default();
        let content = source.and_then(|note| embed.content(&note));

        match (self.ctx.depth < TRANSCLUDE_MAX_DEPTH, content) {
            (true, Some(content)) => {
                let mut nested = self.inside(resolved.clone());
                let (size, leading) = (
                    self.ctx.style.typography.body_size,
                    self.ctx.style.typography.line_height,
                );
                if let Some(catalog) = &nested.catalog {
                    nested.style = std::sync::Arc::new(crate::typography::note(
                        crate::style_snippets::resolve(
                            catalog,
                            &nested.enabled_style_snippets,
                            &embedded_classes,
                            cx.theme().is_dark(),
                        ),
                        cx,
                    ));
                }
                // The embed's prose inherits the page's size and leading, so
                // its lists and callouts have to measure with them too.
                let typography = &mut std::sync::Arc::make_mut(&mut nested.style).typography;
                typography.body_size = typography.body_size.or(size);
                typography.line_height = typography.line_height.or(leading);
                div()
                    .id(own_id(node))
                    .w_full()
                    .my_2()
                    .border_l_2() // Markdown content rule for an embedded quotation.
                    .border_color(theme.border)
                    .pl_3()
                    .child(
                        styled_text_view("transclude", content, Some(&nested), cx)
                            .markdown_extensions(extensions(&self.folds, Some(&nested), false)),
                    )
                    .into_any_element()
            }
            // A `#` may also be part of a picture's name. When there is no such
            // note, it is the picture that was not found.
            _ if resolved.is_none() && self.names_a_lost_picture(&embed.target, cx) => {
                let link = missing_link(&file_stem(&embed.target), false, &embed.target);
                styled_text_view(own_id(node), link, Some(&self.ctx), cx).into_any_element()
            }
            _ => {
                // Unresolved, empty, or too deep — fall back to the link form.
                let workspace = self.ctx.workspace.clone();
                let target = embed.target.clone();
                div()
                    .id(SharedString::from(format!("transclude-{target}")))
                    .text_label()
                    .text_color(semantic_color("info.background", Some(&self.ctx), cx))
                    .cursor_pointer()
                    .child(embed.target.clone())
                    .on_click(move |ev, window, cx| {
                        keep_click(window, cx);
                        let target = target.clone();
                        let _ = workspace.update(cx, |ws, cx| {
                            if ev.modifiers().secondary(cx) {
                                ws.open_wikilink_new_tab(&target, window, cx)
                            } else {
                                ws.open_wikilink(&target, window, cx)
                            }
                        });
                    })
                    .into_any_element()
            }
        }
    }
}

// ------------------------------------------------------------------
// Tags — `[#tag](tag:tag)` links created by preprocessing keep the note-local
// semantic role while routing to the existing project search.
// ------------------------------------------------------------------

struct TagLink {
    tag: String,
    label: String,
    source_offset: usize,
}

struct TagLinkPlugin {
    ctx: PreviewCtx,
}

impl MarkdownPlugin for TagLinkPlugin {
    fn name(&self) -> &str {
        "tag-link"
    }

    fn parse(&self, node: &mdast::Node, parse: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let link = parse_tag_link(node, parse.offset())?;
        if link.tag.is_empty() {
            return None;
        }
        let label = link.label.clone();
        let mut markdown_node = MarkdownNode::new("tag-link", link)
            .text(label.clone())
            .accessibility_label(label);
        if let Some(source) = parse.node_source(node) {
            markdown_node = markdown_node.markdown(source.to_string());
        }
        Some(markdown_node)
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tag_link = node.data::<TagLink>().expect("tag-link data");
        let tag = tag_link.tag.clone();
        let role = self.ctx.style.tag_token.as_deref().unwrap_or("link");
        let color = semantic_color(role, Some(&self.ctx), cx);
        let query = format!("#{tag}");
        let label = tag_link.label.clone();
        let key = tag_link.source_offset;
        let workspace = self.ctx.workspace.clone();
        div()
            .id(("tag-link", key))
            .text_color(color)
            .cursor_pointer()
            .hover(|element| element.underline())
            .child(label)
            .on_click(move |_, window, cx| {
                // Or the cell or callout around it would open to be edited.
                keep_click(window, cx);
                if let Some(workspace) = workspace.upgrade() {
                    crate::search::open_project_search_for(workspace, Some(&query), window, cx);
                }
            })
    }
}

fn parse_tag_link(node: &mdast::Node, offset: usize) -> Option<TagLink> {
    let mdast::Node::Link(link) = node else {
        return None;
    };
    let tag = link.url.strip_prefix("tag:")?.to_string();
    let label = link
        .children
        .iter()
        .map(mdast_plain_text)
        .collect::<String>();
    let label = if label.is_empty() {
        format!("#{tag}")
    } else {
        label
    };
    let source_offset = offset.saturating_add(
        node.position()
            .map(|position| position.start.offset)
            .unwrap_or_default(),
    );
    Some(TagLink {
        tag,
        label,
        source_offset,
    })
}

// ------------------------------------------------------------------
// Wikilinks — `[label](wiki:target)` rewritten by `preprocess`. Accent
// when the target resolves, dimmed when it doesn't (the "unresolved" styling); clicks flow through `open_wikilink`, which
// creates the note when it's missing.
// ------------------------------------------------------------------

#[derive(Debug, Clone)]
struct WikiLink {
    target: String,
    label: String,
}

struct WikiLinkPlugin {
    ctx: PreviewCtx,
}

impl PreviewCtx {
    pub(crate) fn wiki_path(&self, target: &str, cx: &App) -> Option<PathBuf> {
        let vault = self.vault.read(cx);
        self.doc_path
            .as_deref()
            .and_then(|source| vault.resolve_wikilink_from(target, source))
            .or_else(|| vault.resolve_wikilink(target))
    }
}

/// Visible text of an mdast node — wiki labels are plain text almost
/// always, but `[[x| *emphatic* ]]` nests inline children.
fn mdast_plain_text(node: &mdast::Node) -> String {
    match node {
        mdast::Node::Text(t) => t.value.clone(),
        mdast::Node::InlineCode(c) => c.value.clone(),
        _ => node
            .children()
            .map(|cs| cs.iter().map(mdast_plain_text).collect::<String>())
            .unwrap_or_default(),
    }
}

impl MarkdownPlugin for WikiLinkPlugin {
    fn name(&self) -> &str {
        "wiki-link"
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::Link(link) = node else {
            return None;
        };
        let target = link.url.strip_prefix("wiki:")?.to_string();
        let label = link
            .children
            .iter()
            .map(mdast_plain_text)
            .collect::<String>();
        let label = if label.is_empty() {
            target.clone()
        } else {
            label
        };
        Some(
            MarkdownNode::new(
                "wiki-link",
                WikiLink {
                    target,
                    label: label.clone(),
                },
            )
            .text(label),
        )
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let link = node.data::<WikiLink>().expect("wiki-link node data");
        let resolved_path = self.ctx.wiki_path(&link.target, cx);
        let resolved = resolved_path.is_some();
        let workspace = self.ctx.workspace.clone();
        let target = link.target.clone();
        let source_path = self.ctx.doc_path.clone();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&link.target, &mut hasher);
        let key = std::hash::Hasher::finish(&hasher) as usize;

        // Same size as the surrounding text so the link keeps its line's
        // baseline; a faint underline marks it even in monochrome palettes.
        let color = semantic_color("info.background", Some(&self.ctx), cx);
        let color = if resolved { color } else { color.opacity(0.45) };
        let mut el = div()
            .id(("wiki-link", key))
            .debug_selector(|| "wiki-link".into())
            .text_color(color)
            .underline()
            .text_decoration_color(color.opacity(0.35))
            .cursor_pointer()
            .hover(move |d| d.text_decoration_color(color))
            .child(link.label.clone())
            .on_click(move |ev, window, cx| {
                keep_click(window, cx);
                let target = target.clone();
                let source_path = source_path.clone();
                let _ = workspace.update(cx, |ws, cx| {
                    ws.open_wikilink_from(
                        &target,
                        source_path.as_deref(),
                        ev.modifiers().secondary(cx),
                        window,
                        cx,
                    );
                });
            });
        // Resolved links get the page-preview hover: the card
        // anchors where the cursor first crossed the link and clears
        // on hover-out (or on navigation).
        if let Some(path) = resolved_path {
            el = el
                .on_mouse_move({
                    let workspace = self.ctx.workspace.clone();
                    let path = path.clone();
                    move |ev: &gpui::MouseMoveEvent, _window, cx| {
                        let _ =
                            workspace.update(cx, |ws, cx| ws.peek_wikilink(path.clone(), ev, cx));
                    }
                })
                .on_hover({
                    let workspace = self.ctx.workspace.clone();
                    move |hovered: &bool, _window, cx| {
                        if !*hovered {
                            let path = path.clone();
                            let _ = workspace.update(cx, |ws, cx| {
                                ws.hide_peek(&crate::app::PeekKind::Wikilink(path.clone()), cx)
                            });
                        }
                    }
                });
        }
        el
    }
}

// ------------------------------------------------------------------
// Mermaid — ```` ```mermaid ```` blocks drawn as diagrams in the theme's
// colors (`crate::mermaid`). The source shows while the diagram renders
// and, with the error, when it can't be parsed.
// ------------------------------------------------------------------

struct Mermaid {
    source: String,
}

struct MermaidPlugin;

impl MarkdownPlugin for MermaidPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "mermaid"
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::Code(code) = node else {
            return None;
        };
        if code.lang.as_deref() != Some("mermaid") {
            return None;
        }
        Some(
            MarkdownNode::new(
                "mermaid",
                Mermaid {
                    source: code.value.clone(),
                },
            )
            .accessibility_label(code.value.clone()),
        )
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mermaid = node.data::<Mermaid>().expect("mermaid node data");
        let dark = cx.theme().is_dark();
        let diagram_theme = crate::mermaid::DiagramTheme::from_theme(cx.theme(), dark);
        let diagram =
            crate::mermaid::diagram(&mermaid.source, &diagram_theme, window.scale_factor(), cx);
        let theme = cx.theme();
        let source = |note: Option<(String, Hsla)>| {
            v_flex()
                .w_full()
                .gap_1()
                .p_3()
                .rounded(theme.radius)
                .bg(theme.secondary)
                .child(
                    div()
                        .text_caption()
                        .font_family(theme.mono_font_family.clone())
                        .text_color(theme.muted_foreground)
                        .child(mermaid.source.trim_end().to_string()),
                )
                .when_some(note, |this, (note, color)| {
                    this.child(div().text_caption().text_color(color).child(note))
                })
                .into_any_element()
        };
        let body = match diagram {
            crate::mermaid::Diagram::Ready(image) => div()
                .flex()
                .justify_center()
                .child(
                    img(image.image.clone())
                        .w(px(image.width))
                        .h(px(image.height))
                        .max_w_full()
                        .object_fit(ObjectFit::Contain),
                )
                .into_any_element(),
            crate::mermaid::Diagram::Pending => {
                source(Some(("Drawing diagram…".into(), theme.muted_foreground)))
            }
            crate::mermaid::Diagram::Failed(error) => source(Some((error, theme.danger))),
        };
        div().w_full().my_2().child(body)
    }
}

// ------------------------------------------------------------------
// Math — `$$...$$` blocks and `$...$` inline, typeset by RaTeX
// (`crate::math`) in the theme's text color. Anything it can't parse
// falls back to a Unicode approximation of the source.
// ------------------------------------------------------------------

struct Math {
    source: String,
}

struct MathPlugin;

impl MarkdownPlugin for MathPlugin {
    fn name(&self) -> &str {
        "math"
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        match node {
            mdast::Node::InlineMath(math) => Some(
                MarkdownNode::new(
                    "math",
                    Math {
                        source: math.value.clone(),
                    },
                )
                .text(tex_to_unicode(&math.value)),
            ),
            _ => None,
        }
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        context: &InlineRenderContext,
        window: &mut Window,
        _cx: &mut App,
    ) -> Option<InlineElement> {
        let math = node.data::<Math>()?;
        let image = crate::math::render(
            &math.source,
            f32::from(context.font_size()) * crate::math::SCALE,
            window.scale_factor(),
            context.text_style().color,
            true,
        )
        .ok()?;
        Some(
            InlineElement::new(
                img(image.image.clone())
                    .w(px(image.width))
                    .h(px(image.height)),
            )
            .with_baseline(px(image.baseline)),
        )
    }
}

/// Block math — `$$...$$` rendered as a centered display line.
struct MathBlockPlugin;

impl MarkdownPlugin for MathBlockPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "math-block"
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::Math(math) = node else {
            return None;
        };
        Some(
            MarkdownNode::new(
                "math-block",
                Math {
                    source: math.value.clone(),
                },
            )
            .text(tex_to_unicode(&math.value)),
        )
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let math = node.data::<Math>().expect("math node data");
        let theme = cx.theme();
        let rendered = crate::math::render(
            &math.source,
            f32::from(window.rem_size()) * crate::math::SCALE,
            window.scale_factor(),
            theme.foreground,
            false,
        );
        let body = match rendered {
            Ok(image) => img(image.image.clone())
                .w(px(image.width))
                .h(px(image.height))
                .into_any_element(),
            // Unparseable TeX: the Unicode approximation, plus why.
            Err(error) => v_flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .text_base()
                        .italic()
                        .text_color(theme.foreground)
                        .child(tex_to_unicode(&math.source)),
                )
                .child(div().text_caption().text_color(theme.danger).child(error))
                .into_any_element(),
        };
        div()
            .w_full()
            .py_2()
            .px_4()
            .my_1()
            .flex()
            .justify_center()
            .child(body)
    }
}

/// Render a TeX-ish expression to Unicode. Anything we don't recognize is
/// passed through raw — the result degrades gracefully rather than hiding.
fn tex_to_unicode(src: &str) -> String {
    const MACROS: &[(&str, &str)] = &[
        ("alpha", "α"),
        ("beta", "β"),
        ("gamma", "γ"),
        ("delta", "δ"),
        ("epsilon", "ε"),
        ("zeta", "ζ"),
        ("eta", "η"),
        ("theta", "θ"),
        ("iota", "ι"),
        ("kappa", "κ"),
        ("lambda", "λ"),
        ("mu", "μ"),
        ("nu", "ν"),
        ("xi", "ξ"),
        ("pi", "π"),
        ("rho", "ρ"),
        ("sigma", "σ"),
        ("tau", "τ"),
        ("phi", "φ"),
        ("chi", "χ"),
        ("psi", "ψ"),
        ("omega", "ω"),
        ("Gamma", "Γ"),
        ("Delta", "Δ"),
        ("Theta", "Θ"),
        ("Lambda", "Λ"),
        ("Xi", "Ξ"),
        ("Pi", "Π"),
        ("Sigma", "Σ"),
        ("Phi", "Φ"),
        ("Psi", "Ψ"),
        ("Omega", "Ω"),
        ("infty", "∞"),
        ("partial", "∂"),
        ("nabla", "∇"),
        ("pm", "±"),
        ("mp", "∓"),
        ("times", "×"),
        ("div", "÷"),
        ("cdot", "·"),
        ("ast", "∗"),
        ("circ", "∘"),
        ("bullet", "•"),
        ("le", "≤"),
        ("leq", "≤"),
        ("ge", "≥"),
        ("geq", "≥"),
        ("ne", "≠"),
        ("neq", "≠"),
        ("approx", "≈"),
        ("equiv", "≡"),
        ("sim", "∼"),
        ("simeq", "≃"),
        ("propto", "∝"),
        ("ll", "≪"),
        ("gg", "≫"),
        ("in", "∈"),
        ("notin", "∉"),
        ("ni", "∋"),
        ("subset", "⊂"),
        ("supset", "⊃"),
        ("subseteq", "⊆"),
        ("supseteq", "⊇"),
        ("cup", "∪"),
        ("cap", "∩"),
        ("setminus", "∖"),
        ("emptyset", "∅"),
        ("forall", "∀"),
        ("exists", "∃"),
        ("nexists", "∄"),
        ("land", "∧"),
        ("wedge", "∧"),
        ("lor", "∨"),
        ("vee", "∨"),
        ("lnot", "¬"),
        ("neg", "¬"),
        ("oplus", "⊕"),
        ("otimes", "⊗"),
        ("perp", "⊥"),
        ("parallel", "∥"),
        ("angle", "∠"),
        ("to", "→"),
        ("rightarrow", "→"),
        ("gets", "←"),
        ("leftarrow", "←"),
        ("Rightarrow", "⇒"),
        ("Leftarrow", "⇐"),
        ("Leftrightarrow", "⇔"),
        ("mapsto", "↦"),
        ("implies", "⟹"),
        ("iff", "⟺"),
        ("uparrow", "↑"),
        ("downarrow", "↓"),
        ("sum", "∑"),
        ("prod", "∏"),
        ("int", "∫"),
        ("iint", "∬"),
        ("oint", "∮"),
        ("lim", "lim"),
        ("log", "log"),
        ("ln", "ln"),
        ("exp", "exp"),
        ("sin", "sin"),
        ("cos", "cos"),
        ("tan", "tan"),
        ("min", "min"),
        ("max", "max"),
        ("sup", "sup"),
        ("inf", "inf"),
        ("det", "det"),
        ("arg", "arg"),
        ("deg", "deg"),
        ("dim", "dim"),
        ("ker", "ker"),
        ("gcd", "gcd"),
        ("Pr", "Pr"),
        ("ell", "ℓ"),
        ("hbar", "ℏ"),
        ("hslash", "ℏ"),
        ("Re", "ℜ"),
        ("Im", "ℑ"),
        ("aleph", "ℵ"),
        ("wp", "℘"),
        ("prime", "′"),
        ("degree", "°"),
        ("angle", "∠"),
        ("ldots", "…"),
        ("cdots", "⋯"),
        ("dots", "…"),
        ("vdots", "⋮"),
        ("ddots", "⋱"),
        ("quad", "  "),
        ("qquad", "    "),
        (",", " "),
        (";", " "),
        ("!", ""),
        (" ", " "),
        ("left", ""),
        ("right", ""),
        ("big", ""),
        ("Big", ""),
        ("displaystyle", ""),
        ("limits", ""),
        ("mathop", ""),
    ];
    const SUPERS: &[(&str, &str)] = &[
        ("0", "⁰"),
        ("1", "¹"),
        ("2", "²"),
        ("3", "³"),
        ("4", "⁴"),
        ("5", "⁵"),
        ("6", "⁶"),
        ("7", "⁷"),
        ("8", "⁸"),
        ("9", "⁹"),
        ("+", "⁺"),
        ("-", "⁻"),
        ("=", "⁼"),
        ("(", "⁽"),
        (")", "⁾"),
        ("n", "ⁿ"),
        ("i", "ⁱ"),
        ("x", "ˣ"),
        ("T", "ᵀ"),
    ];
    const SUBS: &[(&str, &str)] = &[
        ("0", "₀"),
        ("1", "₁"),
        ("2", "₂"),
        ("3", "₃"),
        ("4", "₄"),
        ("5", "₅"),
        ("6", "₆"),
        ("7", "₇"),
        ("8", "₈"),
        ("9", "₉"),
        ("+", "₊"),
        ("-", "₋"),
        ("=", "₌"),
        ("(", "₍"),
        (")", "₎"),
        ("a", "ₐ"),
        ("e", "ₑ"),
        ("o", "ₒ"),
        ("x", "ₓ"),
        ("i", "ᵢ"),
        ("r", "ᵣ"),
        ("u", "ᵤ"),
        ("v", "ᵥ"),
        ("n", "ₙ"),
        ("k", "ₖ"),
        ("j", "ⱼ"),
        ("t", "ₜ"),
        ("p", "ₚ"),
        ("s", "ₛ"),
    ];

    fn group(src: &str, i: &mut usize) -> String {
        // `{...}` or the next single token.
        let rest = &src[*i..];
        if rest.starts_with('{') {
            *i += 1;
            let mut depth = 1;
            let start = *i;
            while *i < src.len() {
                match src[*i..].chars().next() {
                    Some('{') => depth += 1,
                    Some('}') => {
                        depth -= 1;
                        if depth == 0 {
                            let inner = &src[start..*i];
                            *i += 1;
                            return inner.to_string();
                        }
                    }
                    _ => {}
                }
                *i += src[*i..].chars().next().map(char::len_utf8).unwrap_or(1);
            }
            return src[start..].to_string();
        }
        let ch_len = rest.chars().next().map(char::len_utf8).unwrap_or(0);
        *i += ch_len;
        rest[..ch_len].to_string()
    }

    fn script(inner: &str, table: &[(&str, &str)]) -> String {
        let mut out = String::with_capacity(inner.len());
        for c in inner.chars() {
            let mut buf = [0; 4];
            let key = c.encode_utf8(&mut buf) as &str;
            match table.iter().find(|(k, _)| k == &key) {
                Some((_, v)) => out.push_str(v),
                None => out.push(c),
            }
        }
        out
    }

    fn render(src: &str) -> String {
        let mut out = String::with_capacity(src.len() * 2);
        let mut i = 0;
        while i < src.len() {
            let rest = &src[i..];
            if let Some(rest) = rest.strip_prefix('\\') {
                // Longest macro name wins; \frac/\sqrt take arguments.
                let name_end = rest
                    .find(|c: char| !c.is_ascii_alphabetic() && c != '*')
                    .map(|p| p + 1)
                    .unwrap_or(rest.len() + 1);
                let name = &rest[..(name_end - 1).min(rest.len())];
                let name = if name.is_empty() {
                    &rest[..1.min(rest.len())]
                } else {
                    name
                };
                i += name.len() + 1;
                match name {
                    "frac" | "dfrac" | "tfrac" | "cfrac" => {
                        while src[i..].starts_with(' ') {
                            i += 1;
                        }
                        let num = group(src, &mut i);
                        while src[i..].starts_with(' ') {
                            i += 1;
                        }
                        let den = group(src, &mut i);
                        out.push_str(&render(&num));
                        out.push('⁄');
                        out.push_str(&render(&den));
                    }
                    "sqrt" => {
                        while src[i..].starts_with(' ') {
                            i += 1;
                        }
                        // Optional root index [n] — only simple digits map.
                        if src[i..].starts_with('[') {
                            if let Some(close) = src[i..].find(']') {
                                let idx = &src[i + 1..i + close];
                                out.push_str(&script(idx, SUPERS));
                                i += close + 1;
                            }
                        }
                        while src[i..].starts_with(' ') {
                            i += 1;
                        }
                        let inner = group(src, &mut i);
                        out.push('√');
                        out.push('(');
                        out.push_str(&render(&inner));
                        out.push(')');
                    }
                    "text" | "mathrm" | "mathbf" | "mathit" | "mathsf" | "operatorname"
                    | "boldsymbol" | "emph" => {
                        while src[i..].starts_with(' ') {
                            i += 1;
                        }
                        let inner = group(src, &mut i);
                        out.push_str(&inner);
                    }
                    "mathbb" | "mathcal" | "mathfrak" => {
                        while src[i..].starts_with(' ') {
                            i += 1;
                        }
                        let inner = group(src, &mut i);
                        const DOUBLE: &[(&str, &str)] = &[
                            ("R", "ℝ"),
                            ("N", "ℕ"),
                            ("Z", "ℤ"),
                            ("Q", "ℚ"),
                            ("C", "ℂ"),
                            ("H", "ℍ"),
                            ("P", "ℙ"),
                            ("D", "𝔻"),
                        ];
                        let mapped: String = inner
                            .chars()
                            .map(|c| {
                                DOUBLE
                                    .iter()
                                    .find(|(k, _)| k == &c.to_string().as_str())
                                    .map(|(_, v)| v.to_string())
                                    .unwrap_or_else(|| c.to_string())
                            })
                            .collect();
                        out.push_str(&mapped);
                    }
                    "hat" | "bar" | "vec" | "dot" | "ddot" | "tilde" => {
                        while src[i..].starts_with(' ') {
                            i += 1;
                        }
                        let inner = render(&group(src, &mut i));
                        let mark = match name {
                            "hat" => '̂',
                            "bar" => '̄',
                            "vec" => '⃗',
                            "dot" => '̇',
                            "ddot" => '̈',
                            _ => '̃',
                        };
                        out.push_str(&inner);
                        out.push(mark);
                    }
                    "overline" => {
                        while src[i..].starts_with(' ') {
                            i += 1;
                        }
                        let inner = render(&group(src, &mut i));
                        out.push_str(&inner);
                        out.push('‾');
                    }
                    "underline" => {
                        while src[i..].starts_with(' ') {
                            i += 1;
                        }
                        let inner = render(&group(src, &mut i));
                        out.push_str(&inner);
                        out.push('̲');
                    }
                    _ => {
                        match MACROS.iter().find(|(k, _)| *k == name) {
                            Some((_, v)) => out.push_str(v),
                            None => {
                                // Unknown macro — drop the backslash, keep the name.
                                out.push_str(name);
                            }
                        }
                    }
                }
                continue;
            }
            match rest.chars().next() {
                Some('^') => {
                    i += 1;
                    let inner = group(src, &mut i);
                    out.push_str(&script(&inner, SUPERS));
                }
                Some('_') => {
                    i += 1;
                    let inner = group(src, &mut i);
                    out.push_str(&script(&inner, SUBS));
                }
                Some('{') => {
                    let inner = group(src, &mut i);
                    out.push_str(&render(&inner));
                }
                Some(c) => {
                    i += c.len_utf8();
                    out.push(c);
                }
                None => break,
            }
        }
        out
    }

    render(src.trim())
}

// ------------------------------------------------------------------
// Task lists — `- [ ]`/`- [x]` items render interactive checkboxes
// that splice the marker back into the document. The whole list is
// claimed (mixed task/plain items render together, nested lists flow
// through each item's body TextView).
// ------------------------------------------------------------------

#[derive(Clone)]
struct TaskItem {
    checked: Option<bool>,
    /// 1-based source line of the `- [ ]` marker — write-back anchor.
    /// Lines survive `preprocess` untouched, unlike byte offsets.
    line: usize,
    /// Item body markdown — list marker and `[ ]` stripped.
    body: String,
    text: NestedMarkdown,
    /// How much of `body` is above the lists and other blocks under it.
    own: usize,
    name: NestedMarkdown,
}

struct TaskList {
    start: u32,
    ordered: bool,
    items: Vec<TaskItem>,
}

impl TaskList {
    /// The bullet or number of an item without a checkbox.
    fn marker(&self, ix: usize) -> String {
        let number = self.ordered.then_some(self.start as u64 + ix as u64);
        Typography::list_marker(number, 0)
    }
}

// node_source starts at the marker. Subsequent lines still include the
// original indentation, so remove the item's prefix before reparsing.
fn list_item_body(src: &str, column: usize, task: bool) -> Option<String> {
    let digits = src.trim_start_matches(|c: char| c.is_ascii_digit());
    let rest = if digits.len() == src.len() {
        src.strip_prefix(['-', '*', '+'])?
    } else {
        digits.strip_prefix(['.', ')'])?
    };
    let marker_end = column + src.len() - rest.len();
    let mut padding = 0;
    for byte in rest.bytes() {
        match byte {
            b' ' => padding += 1,
            b'\t' => padding += 4 - (marker_end + padding) % 4,
            _ => break,
        }
    }
    // CommonMark treats five or more spaces as one space and indented code.
    let padding = if (1..=4).contains(&padding) {
        padding
    } else {
        1
    };
    let mut body = String::with_capacity(rest.len());
    for (i, line) in rest.split_inclusive('\n').enumerate() {
        let mut pos = if i == 0 { marker_end } else { 0 };
        let mut text = line;
        while pos < marker_end + padding {
            match text.as_bytes().first() {
                Some(b' ') => pos += 1,
                Some(b'\t') => pos += 4 - pos % 4,
                _ => break,
            }
            text = &text[1..];
        }
        if i == 0 && task {
            // A checkbox is content, not part of the continuation indent.
            text = text.split_once(']')?.1.trim_start_matches([' ', '\t']);
        }
        body.extend(std::iter::repeat_n(
            ' ',
            pos.saturating_sub(marker_end + padding),
        ));
        body.push_str(text);
    }
    Some(body)
}

/// What a task is called that does not say anything itself.
pub(crate) fn task_on_line(line: usize, language: crate::settings::Language) -> String {
    let task = language.text("Task on line", "Oppgave på linje");
    format!("{task} {line}")
}

struct TaskListPlugin {
    ctx: Option<PreviewCtx>,
    folds: CalloutFolds,
    /// True only when parsing the document itself (not a nested fragment).
    doc_anchored: bool,
}

impl MarkdownPlugin for TaskListPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "task-list"
    }

    fn parse(&self, node: &mdast::Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::List(list) = node else {
            return None;
        };
        if self
            .ctx
            .as_ref()
            .and_then(|ctx| ctx.style.typography.list_spacing)
            .is_none()
            && !list
                .children
                .iter()
                .any(|c| matches!(c, mdast::Node::ListItem(i) if i.checked.is_some()))
        {
            return None;
        }
        let mut items = Vec::new();
        for child in &list.children {
            let mdast::Node::ListItem(item) = child else {
                continue;
            };
            let src = cx.node_source(child)?;
            let start = &child.position()?.start;
            let line = start.line;
            let body = list_item_body(src, start.column - 1, item.checked.is_some())?;
            let under = item.children.get(1).and_then(|under| under.position());
            let own = under.map_or(body.len(), |under| {
                let own = body.split_inclusive('\n').take(under.start.line - line);
                own.map(str::len).sum()
            });
            items.push(TaskItem {
                checked: item.checked,
                line,
                body,
                text: NestedMarkdown::default(),
                own,
                name: NestedMarkdown::default(),
            });
        }
        Some(
            MarkdownNode::new(
                "task-list",
                TaskList {
                    start: list.start.unwrap_or(1),
                    ordered: list.ordered,
                    items,
                },
            )
            .markdown(cx.node_source(node).unwrap_or_default().to_string()),
        )
    }

    fn accessible_text(
        &self,
        node: &MarkdownNode,
        extensions: &MarkdownExtensions,
        cx: &App,
    ) -> Option<SharedString> {
        let list = node.data::<TaskList>()?;
        let mut text = String::new();
        for (ix, item) in list.items.iter().enumerate() {
            let mark = match item.checked {
                Some(true) => "☑".to_owned(),
                Some(false) => "☐".to_owned(),
                None => list.marker(ix),
            };
            let item = item.text.read(&item.body, extensions, cx);
            let _ = writeln!(text, "{mark} {item}");
        }
        Some(text.into())
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let list = node.data::<TaskList>().expect("task-list node data");
        let theme = cx.theme();
        let typography = self
            .ctx
            .as_ref()
            .map(|ctx| ctx.style.typography.clone())
            .unwrap_or_default();
        let metrics = note_metrics(self.ctx.as_ref(), cx);
        let mut rows = v_flex()
            .id(own_id(node))
            .w_full()
            .gap(px(typography.item_gap(metrics.size)));
        for (ix, item) in list.items.iter().enumerate() {
            let extensions = extensions(&self.folds, self.ctx.as_ref(), false);
            let marker_el = match item.checked {
                Some(checked) => {
                    let ctx = self.doc_anchored.then(|| self.ctx.clone()).flatten();
                    let line = item.line;
                    let mut cb = crate::workspace_design::task_checkbox(
                        ("task-checkbox", line),
                        checked,
                        ctx.is_some(),
                        cx,
                    )
                    .when(window.is_a11y_active(), |cb| {
                        // What is under the task is not a part of its name.
                        let text = item.name.read(&item.body[..item.own], &extensions, cx);
                        let text = text.lines().next().unwrap_or_default();
                        let language = self
                            .ctx
                            .as_ref()
                            .map_or_else(Default::default, |ctx| ctx.language);
                        cb.aria_label(match &ctx {
                            _ if !text.trim().is_empty() => text.to_owned(),
                            Some(ctx) => task_on_line(line + ctx.line_offset, language),
                            // The line in the note is not known here.
                            None => language.text("Task", "Oppgave").to_owned(),
                        })
                    });
                    if let Some(ctx) = ctx {
                        let actual_line = line + ctx.line_offset;
                        cb = cb.on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            let _ = ctx
                                .workspace
                                .update(cx, |ws, cx| ws.toggle_task_pub(actual_line, window, cx));
                        });
                    }
                    Typography::item_check(metrics, cb)
                }
                None => {
                    Typography::item_marker(metrics.size, list.marker(ix), theme.muted_foreground)
                }
            };
            rows = rows.child(
                h_flex().w_full().items_start().child(marker_el).child(
                    div().flex_1().min_w_0().child(
                        styled_text_view(
                            ("task-item", ix),
                            item.body.clone(),
                            self.ctx.as_ref(),
                            cx,
                        )
                        .when_some(self.ctx.as_ref(), |view, ctx| {
                            let mut style = if item.checked == Some(true) {
                                done_style(ctx, cx)
                            } else {
                                text_style(ctx, cx)
                            };
                            // A nested list follows its parent like any other
                            // item, unless blank lines set paragraphs apart.
                            if !item.body.contains("\n\n") {
                                let gap = typography.item_gap(metrics.size);
                                style = style
                                    .with_paragraph_gap(rems(gap / f32::from(theme.font_size)));
                            }
                            view.style(style)
                        })
                        .markdown_extensions(extensions),
                    ),
                ),
            );
        }
        rows
    }
}

// ------------------------------------------------------------------
// Footnotes — `[^label]` refs render as a small accent marker, and
// `[^label]:` definitions render as a muted labelled block in place.
// ------------------------------------------------------------------

struct FootnoteRefPlugin {
    ctx: Option<PreviewCtx>,
}

impl MarkdownPlugin for FootnoteRefPlugin {
    fn name(&self) -> &str {
        "footnote-ref"
    }

    fn parse(&self, node: &mdast::Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::FootnoteReference(r) = node else {
            return None;
        };
        // Offset keeps element ids unique when the same label is
        // referenced twice.
        let offset = node.position().map(|p| p.start.offset).unwrap_or(0);
        let label = r.label.clone().unwrap_or_else(|| r.identifier.clone());
        let name = format!("[{label}]");
        Some(MarkdownNode::new("footnote-ref", (label, offset)).accessibility_label(name))
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (label, offset) = node
            .data::<(String, usize)>()
            .expect("footnote-ref data")
            .clone();
        let workspace = self.ctx.as_ref().map(|ctx| ctx.workspace.clone());
        div()
            .id(format!("fnref-{offset}"))
            .text_caption()
            .text_color(cx.theme().info)
            .child(format!("[{label}]"))
            .when_some(workspace, |this, workspace| {
                this.on_mouse_move({
                    let label = label.clone();
                    let workspace = workspace.clone();
                    move |ev, _window, cx| {
                        if let Some(ws) = workspace.upgrade() {
                            ws.update(cx, |ws, cx| {
                                ws.peek_footnote(label.clone(), ev, cx);
                            });
                        }
                    }
                })
                .on_hover({
                    let label = label.clone();
                    move |hovered: &bool, _window, cx| {
                        if *hovered {
                            return;
                        }
                        if let Some(ws) = workspace.upgrade() {
                            ws.update(cx, |ws, cx| {
                                ws.hide_footnote_peek(&label, cx);
                            });
                        }
                    }
                })
            })
    }
}

struct FootnoteDefPlugin {
    ctx: Option<PreviewCtx>,
    folds: CalloutFolds,
}

impl MarkdownPlugin for FootnoteDefPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "footnote-def"
    }

    fn parse(&self, node: &mdast::Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let mdast::Node::FootnoteDefinition(d) = node else {
            return None;
        };
        let label = d.label.clone().unwrap_or_else(|| d.identifier.clone());
        // Body = the definition's source minus its `[^label]:` marker —
        // only the first line carries it; continuations stay verbatim.
        let src = cx.node_source(node).unwrap_or_default();
        let body = src
            .find(']')
            .map(|i| {
                src[i + 1..]
                    .trim_start_matches(':')
                    .trim_start()
                    .to_string()
            })
            .unwrap_or_else(|| src.to_string());
        Some(MarkdownNode::new(
            "footnote-def",
            (label, body, NestedMarkdown::default()),
        ))
    }

    fn accessible_text(
        &self,
        node: &MarkdownNode,
        extensions: &MarkdownExtensions,
        cx: &App,
    ) -> Option<SharedString> {
        let (label, body, text) = node.data::<(String, String, NestedMarkdown)>()?;
        Some(format!("[{label}] {}", text.read(body, extensions, cx)).into())
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (label, body, _) = node
            .data::<(String, String, NestedMarkdown)>()
            .expect("footnote-def data");
        let theme = cx.theme();
        let nested = self.ctx.clone();
        let selector = format!("footnote-{label}");
        h_flex()
            .debug_selector(move || selector)
            .w_full()
            .items_start()
            .my_0p5()
            .child(
                div()
                    .w(px(30.))
                    .flex_none()
                    .pt(px(2.))
                    .text_caption()
                    .text_color(theme.info)
                    .child(format!("[{label}]")),
            )
            .child(
                div().flex_1().min_w_0().text_caption().child(
                    styled_text_view(
                        SharedString::from(format!("footnote-{label}")),
                        body.clone(),
                        self.ctx.as_ref(),
                        cx,
                    )
                    .markdown_extensions(extensions(
                        &self.folds,
                        nested.as_ref(),
                        false,
                    )),
                ),
            )
    }
}
