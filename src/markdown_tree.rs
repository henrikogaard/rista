//! Reads Markdown into a tree.
use markdown::{mdast::Node, Constructs, ParseOptions};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// `markdown::to_mdast`, but a text the parser panics on is an error. There
/// are a few, and a note must open whatever is in it.
///
/// Properties are read only when they end. Under a `---` that begins none the
/// parser would find no lists or quotes, and it can panic there. The text view
/// has the same rule.
pub(crate) fn to_mdast(text: &str, options: &ParseOptions) -> Result<Node, String> {
    let without = (options.constructs.frontmatter && !properties_end(text)).then(|| ParseOptions {
        constructs: Constructs {
            frontmatter: false,
            ..options.constructs.clone()
        },
        gfm_strikethrough_single_tilde: options.gfm_strikethrough_single_tilde,
        math_text_single_dollar: options.math_text_single_dollar,
        ..ParseOptions::default()
    });
    let read = || markdown::to_mdast(text, without.as_ref().unwrap_or(options));
    catch_unwind(AssertUnwindSafe(read))
        .map_err(|_| "the parser stopped".to_string())?
        .map_err(|error| error.to_string())
}

fn properties_end(text: &str) -> bool {
    // The parser skips a byte order mark too.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().map(str::trim_end);
    match lines.next() {
        Some(fence @ ("---" | "+++")) => lines.any(|line| line == fence),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::to_mdast;
    use markdown::{mdast::Node, Constructs, ParseOptions};

    fn options(frontmatter: bool) -> ParseOptions {
        ParseOptions {
            constructs: Constructs {
                frontmatter,
                math_flow: true,
                math_text: true,
                ..Constructs::gfm()
            },
            ..ParseOptions::gfm()
        }
    }

    #[test]
    fn a_text_the_parser_stumbles_on_does_not_stop_the_app() {
        for text in [
            "- ```\n1. x\n",
            "1. Change:\n   ```diff\n- old\n+ new\n   ```\n",
            "1. $$\n- x",
            "---\n\n- item",
            "---\n\n> 1. ```\nx",
            "---\n\n* ",
        ] {
            for frontmatter in [false, true] {
                let tree = to_mdast(text, &options(frontmatter));
                assert!(tree.is_ok(), "{text:?}: {tree:?}");
            }
        }
        // Whatever else there is, it is an error and no more.
        let rare = "[a]: /b\n- \n  ---> \n- \n";
        assert!(to_mdast(rare, &options(false)).is_err());
    }

    #[test]
    fn only_properties_that_end_are_properties() {
        let first_and_last = |text| {
            let tree = to_mdast(text, &options(true)).unwrap();
            let nodes = tree.children().unwrap();
            (nodes[0].clone(), nodes.last().unwrap().clone())
        };
        for text in ["---\n\n- [ ] a\n- b\n", "+++\r\n\r\n- b\r\n", "---\n\n- b"] {
            let (first, last) = first_and_last(text);
            assert!(!matches!(first, Node::Yaml(_) | Node::Toml(_)), "{text:?}");
            assert!(matches!(last, Node::List(_)), "{text:?}: {last:?}");
        }
        let (first, last) = first_and_last("--- \r\na: b\r\n---\r\n\r\n- b\r\n");
        assert!(matches!(first, Node::Yaml(_)), "{first:?}");
        assert!(matches!(last, Node::List(_)), "{last:?}");
        let (first, _) = first_and_last("\u{feff}---\na: b\n---\n\nText.");
        assert!(matches!(first, Node::Yaml(_)), "{first:?}");
    }
}
