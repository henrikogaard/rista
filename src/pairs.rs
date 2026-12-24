//! Which signs get their end by themselves in a note, and where. The editor
//! writes the end, steps over it and takes both with Backspace. A new line does
//! not get the indentation of the one below it.
use gpui_kit::component::input::{
    language_config::LanguageConfig, set_language_config, AutoClosingPair, EditorState,
    RopeExt as _,
};
use gpui_kit::{App, Entity, Window};

/// Not the signs that ordinary text also has alone: `50 %`, `x = 1`, `$5`,
/// `~5 km` and `'90s`.
const PAIRS: [(&str, &str); 5] = [("(", ")"), ("[", "]"), ("{", "}"), ("\"", "\""), ("`", "`")];

pub(crate) fn install(cx: &mut App) {
    // The editor in Live has no language.
    for language in ["markdown", ""] {
        let pairs = PAIRS.map(|(open, close)| AutoClosingPair::new(open, close));
        let config = LanguageConfig::default()
            .auto_closing_pairs(pairs)
            // Indentation has a meaning in a note.
            .follow_next_line_indent(false);
        set_language_config(language, config, cx);
    }
}

/// Keeps the pairs of `editor` on only where the caret stands at a place for
/// them.
pub(crate) fn follow(editor: &Entity<EditorState>, window: &mut Window, cx: &mut App) {
    let mut on = true;
    window
        .observe(editor, cx, move |editor, window, cx| {
            editor.update(cx, |editor, cx| {
                let caret = editor.text().offset_to_point(editor.cursor());
                let line = editor.text().slice_line(caret.row).to_string();
                let place = opens(&line, caret.column);
                if on != place {
                    on = place;
                    editor.set_auto_close(on, window, cx);
                }
            })
        })
        .detach();
}

/// Whether a sign typed at `caret` in `line` can open something and so get its
/// end. Not in `\(`, a face such as `:(`, the third sign of a fence, or behind
/// a quote or code that stands open. In front of an end that is there it can,
/// and typing the end steps over it.
fn opens(line: &str, caret: usize) -> bool {
    let (before, behind) = line.split_at(caret);
    let (open, inside) = stands_open(before);
    let escaped = before.bytes().rev().take_while(|c| *c == b'\\').count() % 2 == 1;
    match behind.chars().next() {
        _ if escaped => false,
        Some('"') => true,
        // It can also be where other code begins.
        Some('`') => stands_open(behind).0.starts_with('`'),
        Some(end @ (')' | ']' | '}')) => match (open, inside) {
            ("", _) | ("``", "") => true,
            ("'", _) => !inside.is_empty(),
            // An end around the quote or code stays there until that has its
            // own. Behind a letter no quote or code sign gets one.
            _ => {
                let begin = match end {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                before.ends_with(char::is_alphanumeric)
                    || inside.matches(begin).count() > inside.matches(end).count()
            }
        },
        _ => {
            let face = [':', ';', '-', '\'', '"', '`', '(', '[', '{'];
            matches!(open, "" | "'") && !before.ends_with(face)
        }
    }
}

/// The sign of the quote or code that stands open at the end of `text`, and
/// what is inside it so far. No other begins inside it, and code ends with as
/// many signs as it begins with. 5" is five inches and '"' is a letter. A `'`
/// can also be a letter, so it counts only when nothing else is open.
fn stands_open(text: &str) -> (&str, &str) {
    let (mut open, mut inside, mut single) = ("", "", None);
    let mut at = 0;
    while let Some(next) = text[at..].find(['"', '`', '\'', '\\']) {
        let (before, from) = text.split_at(at + next);
        let length = match from.as_bytes()[0] {
            b'`' => from.len() - from.trim_start_matches('`').len(),
            // It takes the next sign with it, but not in code.
            b'\\' if !open.starts_with('`') => from.chars().take(2).map(char::len_utf8).sum(),
            _ => 1,
        };
        let (sign, after) = from.split_at(length);
        at += next + length;
        if sign == open {
            open = "";
        } else if !open.is_empty() || sign.starts_with('\\') {
            continue;
        } else if sign == "'" {
            let begins = single.is_none() && !before.ends_with(char::is_alphanumeric);
            single = begins.then_some(after);
        } else if sign != "\""
            || !before.ends_with(char::is_numeric) && (single.is_none() || !after.starts_with('\''))
        {
            (open, inside) = (sign, after);
        }
    }
    match single {
        Some(inside) if open.is_empty() => ("'", inside),
        _ => (open, inside),
    }
}

/// Whether `sign`, typed right after `before`, ends what the same sign opened
/// on that line, as in `==word==`. In `a = b` and `a=b` it does not.
pub(crate) fn closes(before: &str, sign: char) -> bool {
    let line = before.rsplit('\n').next().unwrap_or_default();
    let words = line.trim_end_matches(sign);
    let opened = words.match_indices(sign).any(|(at, _)| {
        let first = words[at..].trim_start_matches(sign);
        let inside = words[..at].trim_end_matches(sign);
        // Two of them can also open in the middle of a word.
        let two = words.len() - first.len() - inside.len() > 1;
        !first.starts_with(char::is_whitespace) && (two || !inside.ends_with(char::is_alphanumeric))
    });
    opened && !words.ends_with(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::{closes, opens};

    #[test]
    fn a_sign_gets_an_end_where_no_quote_or_code_stands_open() {
        for (line, end) in [
            ("|", true),
            ("Word (|)", true),
            ("(``x`|)", false),
            ("(``x``|)", true),
            ("(me`|)", false),
            ("(me``|)", true),
            ("(it`s|)", true),
            ("f(r\"\\d+|)", false),
            ("f(r\"\\d+\"|)", true),
            ("f(g\"h(x.|))", true),
            ("(5\"|)", true),
            ("(\"C:\\\\|\")", true),
            ("(\"say \\|\")", false),
            // The quote ends on the line, or on the line above.
            ("\"See (|)\"", true),
            ("word|\"", true),
            ("word|`", true),
            ("|`code`", false),
            ("`code|` and `more`", true),
            ("split('|)", false),
            ("split('\"'|)", true),
            ("split(', '|)", true),
            ("f(\"'\", ', '|)", true),
            ("['\\''|]", true),
            ("(the '90s|)", true),
        ] {
            let caret = line.find('|').unwrap();
            assert_eq!(opens(&line.replace('|', ""), caret), end, "{line}");
        }
    }

    #[test]
    fn a_sign_closes_only_what_the_same_sign_opened() {
        for (before, sign, ends) in [
            ("A ==word", '=', true),
            ("A ==word=", '=', true),
            ("==a = b", '=', true),
            ("$x + y", '$', true),
            ("and 'borte", '\'', true),
            ("a ", '=', false),
            ("a =", '=', false),
            ("a = b ", '=', false),
            ("a=b", '=', false),
            ("un==believ", '=', true),
            ("un==believ=", '=', true),
            ("a==b ", '=', false),
            ("x == y", '=', false),
            ("100 ", '%', false),
            ("==one\ntwo", '=', false),
            ("don", '\'', false),
            ("", '~', false),
        ] {
            assert_eq!(closes(before, sign), ends, "{before}");
        }
    }
}
