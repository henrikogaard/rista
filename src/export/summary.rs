//! Explain changes to the editor snapshot without opening linked files or rendering images.
use super::{
    definitions, external_link, parse_options, visible_text, visit, Language, Node, MAX_NOTE_BYTES,
};

pub(crate) fn export_summary(source: &str, language: Language) -> String {
    let unavailable = language.text("Summary unavailable.", "Sammendraget er utilgjengelig.");
    if source.len() > MAX_NOTE_BYTES {
        return language
            .text("This note exceeds 2 MiB.", "Notatet er større enn 2 MiB.")
            .into();
    }
    let source = source.trim_start_matches('\u{feff}');
    let start = crate::properties::frontmatter_span(source).map_or(0, |span| span.end);
    let body = &source[start..];
    let visible = visible_text(body);
    let mut comments = visible.len() != body.len();
    let mut properties = start > 0;
    let mut links = 0;
    let mut media = false;
    let Ok(ast) = crate::markdown_tree::to_mdast(&visible, &parse_options(!properties)) else {
        return unavailable.into();
    };
    let Ok(defs) = definitions(&ast) else {
        return unavailable.into();
    };
    // The definitions pass has already checked the depth of this tree.
    let _ = visit(&ast, 0, &mut |node| match node {
        Node::Link(link) => {
            if !link.url.starts_with('#') && !external_link(&link.url) {
                links += 1;
            }
        }
        Node::LinkReference(link) => {
            if defs
                .get(&link.identifier)
                .is_some_and(|url| !url.starts_with('#') && !external_link(url))
            {
                links += 1;
            }
        }
        Node::Text(text) => {
            let mut rest = text.value.as_str();
            while let Some((before, tail)) = rest.split_once("[[") {
                let Some((inner, next)) = tail.split_once("]]") else {
                    break;
                };
                if before.ends_with('!') {
                    media = true;
                } else if !inner.trim_start().starts_with('#') {
                    links += 1;
                }
                rest = next;
            }
        }
        Node::Yaml(_) | Node::Toml(_) => properties = true,
        Node::Html(html) if html.value.trim_start().starts_with("<!--") => comments = true,
        Node::Image(_) | Node::ImageReference(_) | Node::Math(_) | Node::InlineMath(_) => {
            media = true
        }
        Node::Code(code) if code.lang.as_deref() == Some("mermaid") => media = true,
        _ => {}
    });
    let mut changes = Vec::new();
    if links == 1 {
        changes.push(
            language
                .text("1 link becomes plain text.", "1 lenke blir ren tekst.")
                .to_owned(),
        );
    } else if links > 1 {
        changes.push(format!(
            "{links} {}",
            language.text("links become plain text.", "lenker blir ren tekst.")
        ));
    }
    match (properties, comments) {
        (true, true) => changes.push(
            language
                .text(
                    "Properties and comments are omitted.",
                    "Egenskaper og kommentarer utelates.",
                )
                .into(),
        ),
        (true, false) => changes.push(
            language
                .text("Properties are omitted.", "Egenskaper utelates.")
                .into(),
        ),
        (false, true) => changes.push(
            language
                .text("Comments are omitted.", "Kommentarer utelates.")
                .into(),
        ),
        _ => {}
    }
    if media {
        changes.push(
            language
                .text(
                    "Embeds become images, source text or placeholders.",
                    "Innebygd innhold blir bilder, kildetekst eller plassholdere.",
                )
                .into(),
        );
    }
    changes.join(" ")
}
