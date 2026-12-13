//! Local, opt-in writing aids. All ranges refer to the original Markdown.
use crate::settings::Language;
use crate::spellcheck::{prose_spans, Analysis};
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Options {
    pub quotes: bool,
    pub dashes: bool,
    pub ellipses: bool,
    pub grammar: bool,
}

impl Options {
    pub fn handles(self, key: &str) -> bool {
        match key {
            "'" | "\"" => self.quotes,
            "-" => self.dashes,
            "." => self.ellipses,
            _ => false,
        }
    }
}

pub(crate) fn language_name(code: &str, ui: Language) -> String {
    let name = match language_prefix(code) {
        "en" => ui.text("English", "Engelsk"),
        "nb" | "no" => ui.text("Norwegian Bokmål", "Norsk bokmål"),
        "nn" => ui.text("Norwegian Nynorsk", "Norsk nynorsk"),
        _ => return code.to_string(),
    };
    format!("{name} ({code})")
}

fn language_prefix(code: &str) -> &str {
    code.split(['-', '_']).next().unwrap_or_default()
}

pub(crate) fn norwegian_quotes(languages: &[String], ui: Language) -> bool {
    languages.first().map_or(ui == Language::Norwegian, |code| {
        matches!(language_prefix(code), "no" | "nb" | "nn")
    })
}

/// Only called for a direct, unmodified key at a single caret. First test the
/// short trigger, then check the *resulting* source (even on an empty line).
pub(crate) fn trigger(
    source: &str,
    caret: usize,
    key: &str,
    norwegian: bool,
) -> Option<(Range<usize>, &'static str)> {
    let left = source.get(..caret)?;
    let right = &source[caret..];
    let (prefix, replacement) = match key {
        "-" | "." => {
            let prefix = if key == "-" { "-" } else { ".." };
            let before = left.strip_suffix(prefix)?;
            let line = before.rsplit('\n').next()?;
            if line.ends_with(['-', '.', '\\'])
                || !line.chars().any(char::is_alphabetic)
                || right.starts_with(key)
                || line.trim_end().ends_with(char::is_numeric)
            {
                return None;
            }
            (prefix, if key == "-" { "—" } else { "…" })
        }
        "\"" | "'" => {
            let prev = left.chars().next_back();
            if prev.is_some_and(|c| c == '\\' || c.is_numeric()) || right.starts_with(key) {
                return None;
            }
            let open = prev.is_none_or(|c| c.is_whitespace() || "([{<—–“«".contains(c));
            let quote = match (key, open, norwegian) {
                ("'", true, _) => "‘",
                ("'", false, _) => "’",
                (_, true, true) => "«",
                (_, false, true) => "»",
                (_, true, false) => "“",
                (_, false, false) => "”",
            };
            ("", quote)
        }
        _ => return None,
    };
    let range = caret - prefix.len()..caret + key.len();
    Some((range, replacement))
}

pub(crate) fn in_prose(literal: &str, range: &Range<usize>) -> bool {
    prose_spans(literal)
        .iter()
        .any(|span| span.start <= range.start && range.end <= span.end)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Finding {
    pub range: Range<usize>,
    /// None for native spelling. Ask for guesses only when showing that word.
    pub grammar: Option<String>,
}

/// Suggest, never silently fix. A repeated word can be quite intentional.
/// Restrict verb agreement to unambiguous pronouns in the selected languages.
pub(crate) fn grammar(analysis: &Analysis, languages: &[String]) -> Vec<Finding> {
    let english = languages.is_empty() || languages.iter().any(|l| language_prefix(l) == "en");
    let norwegian = languages.is_empty()
        || languages
            .iter()
            .any(|l| matches!(language_prefix(l), "nb" | "no" | "nn"));
    let text = &analysis.text;
    let mut findings = Vec::new();
    for pair in analysis.words.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if !text[a.end..b.start]
            .chars()
            .all(|c| matches!(c, ' ' | '\t'))
        {
            continue;
        }
        let first = &text[a.clone()];
        let second = &text[b.clone()];
        let replacement = match (first.to_lowercase().as_str(), second) {
            (a, b) if a == b.to_lowercase() => first.to_string(),
            ("i", "is" | "are") if english && first == "I" => "I am".into(),
            ("we" | "they" | "you", "is") if english => format!("{first} are"),
            ("he" | "she" | "it", "are") if english => format!("{first} is"),
            ("jeg" | "du" | "hun" | "han" | "vi" | "dere" | "de", "være") if norwegian => {
                format!("{first} er")
            }
            _ => continue,
        };
        findings.push(Finding {
            range: a.start..b.end,
            grammar: Some(replacement),
        });
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_key(input: &str, key: &str, norwegian: bool) -> Option<String> {
        let caret = input.find('|').unwrap();
        let mut source = input.replacen('|', "", 1);
        let (range, value) = trigger(&source, caret, key, norwegian)?;
        source.insert_str(caret, key);
        if !in_prose(&source, &range) {
            return None;
        }
        source.replace_range(range, value);
        Some(source)
    }

    #[test]
    fn punctuation_is_independent_and_off_by_default() {
        let old: crate::settings::Settings =
            serde_json::from_str(r#"{"spellcheck_languages":["nb_NO"]}"#).unwrap();
        assert_eq!(old.prose, Options::default());
        assert!(norwegian_quotes(&old.spellcheck_languages, old.language));
        let options = Options {
            quotes: true,
            ..Default::default()
        };
        assert!(options.handles("'"));
        assert!(!options.handles("-"));
        assert!(!options.handles("."));
        assert!(!options.handles("..."));
        assert_eq!(
            options,
            serde_json::from_str(&serde_json::to_string(&options).unwrap()).unwrap()
        );
    }

    #[test]
    fn quotes_contractions_and_nested_list_preserve_surroundings() {
        for (input, key, nb, expected) in [
            ("|Start", "\"", false, "“Start"),
            ("“Hi|", "\"", false, "“Hi”"),
            ("- Hei\n  - |", "\"", true, "- Hei\n  - «"),
            ("«Hei|", "\"", true, "«Hei»"),
            ("I can|t", "'", false, "I can’t"),
            ("Håper..|", ".", true, "Håper…"),
            ("> - wait -| more", "-", false, "> - wait — more"),
        ] {
            assert_eq!(
                type_key(input, key, nb).as_deref(),
                Some(expected),
                "{input}"
            );
        }
    }

    #[test]
    fn syntax_literal_and_incomplete_constructs_stay_exact() {
        for input in [
            "---\ntitle: hei-|\n---",
            "---\ntitle: hei-|",
            "`code-|`",
            "~~~md\nword-|\n~~~",
            "    word-|",
            "[link](else-|)",
            "[link](else-|",
            "[[note-|]]",
            "[[note-|",
            "www.example.com/a-|",
            "https://x/y(a)/b-|",
            "file:///docs/a-|",
            "tag #hello-|",
            "Use \\-|",
            "x $formula-|$",
            "word\n-|",
            "  -|",
            "- -|",
        ] {
            assert_eq!(type_key(input, "-", false), None, "{input}");
        }
        assert_eq!(type_key("He said \\|", "\"", false), None);
        assert_eq!(type_key("https://example.test/file..|", ".", false), None);
        assert_eq!(
            type_key("Open https://example.test/#here|", "'", false),
            None
        );
        assert_eq!(
            type_key("[doc](https://example.test/a(1)..|)", ".", false),
            None
        );
        assert_eq!(type_key("6|", "'", false), None);
        assert_eq!(type_key("See [x](url \"a|\")", "\"", true), None);
    }

    #[test]
    fn bilingual_grammar_stays_inside_one_prose_run() {
        let source = "---\ntitle: Bad bad\n---\n- You is here\n  - Jeg være her her\n\n`bad bad` [bad bad](target)\nword\nword\n\nWe **is** ready.\n";
        let analysis = Analysis::new(source.into());
        let collect = |langs: &[String]| {
            grammar(&analysis, langs)
                .into_iter()
                .map(|f| (&source[f.range], f.grammar.unwrap()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            collect(&["en_US".into(), "nb_NO".into()]),
            [
                ("You is", "You are".into()),
                ("Jeg være", "Jeg er".into()),
                ("her her", "her".into())
            ]
        );
        assert_eq!(collect(&["nb".into()]).len(), 2);
        assert_eq!(collect(&["en".into()]).len(), 2);
    }
}
