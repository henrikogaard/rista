//! Reads Markdown into a tree.
use markdown::{mdast::Node, ParseOptions};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// `markdown::to_mdast`, but a text the parser panics on is an error. There
/// are a few, and a note must open whatever is in it.
pub(crate) fn to_mdast(text: &str, options: &ParseOptions) -> Result<Node, String> {
    let ended = needs_end(text).then(|| format!("{text}\n"));
    let read = || markdown::to_mdast(ended.as_deref().unwrap_or(text), options);
    let mut tree = catch_unwind(AssertUnwindSafe(read))
        .map_err(|_| "the parser stopped".to_string())?
        .map_err(|error| error.to_string())?;
    if ended.is_some() {
        end_within(&mut tree, text.len());
    }
    Ok(tree)
}

/// A list under a line that looks like the start of properties stops the
/// parser while its last line is being written. With a line break after it,
/// all is well.
pub(crate) fn needs_end(text: &str) -> bool {
    (text.starts_with("---") || text.starts_with("+++")) && !text.ends_with('\n')
}

/// Nothing in the tree ends after the text, so a place in it can be sliced.
fn end_within(node: &mut Node, len: usize) {
    if let Some(position) = node.position_mut() {
        for point in [&mut position.start, &mut position.end] {
            point.offset = point.offset.min(len);
        }
    }
    for child in node.children_mut().into_iter().flatten() {
        end_within(child, len);
    }
}

#[cfg(test)]
mod tests {
    use super::to_mdast;
    use markdown::{mdast::Node, Constructs, ParseOptions};

    #[test]
    fn a_text_the_parser_stumbles_on_does_not_stop_the_app() {
        let options = |frontmatter| ParseOptions {
            constructs: Constructs {
                frontmatter,
                math_flow: true,
                math_text: true,
                ..Constructs::gfm()
            },
            ..ParseOptions::gfm()
        };
        fn ends_within(node: &Node, len: usize) -> bool {
            node.position().is_none_or(|at| at.end.offset <= len)
                && (node.children().into_iter().flatten()).all(|node| ends_within(node, len))
        }
        for text in [
            "- ```\n1. x\n",
            "1. Change:\n   ```diff\n- old\n+ new\n   ```\n",
            "1. $$\n- x",
            "---\n\n- item",
            "---\n\n> 1. ```\nx",
            "---\n\n* ",
        ] {
            for frontmatter in [false, true] {
                let tree = to_mdast(text, &options(frontmatter)).unwrap();
                assert!(ends_within(&tree, text.len()), "{text:?}: {tree:?}");
            }
        }
        // Whatever else there is, it is an error and no more.
        let rare = "[a]: /b\n- \n  ---> \n- \n";
        assert!(to_mdast(rare, &options(false)).is_err());
    }
}
