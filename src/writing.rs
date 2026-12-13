//! Writing goals are local. Document targets follow saved paths, session
//! baselines belong to the open tab and never enter settings or Markdown.

use gpui_kit::component::input::EditorState;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(crate) type Goals = BTreeMap<PathBuf, usize>;

pub(crate) fn read_goals<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Goals, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(path, target)| {
            let words = usize::try_from(target.as_u64()?).ok()?;
            (!path.is_empty() && words > 0).then(|| (PathBuf::from(path), words))
        })
        .collect())
}

pub(crate) fn repoint_goals(goals: &mut Goals, source: &Path, destination: &Path) {
    let moved: Vec<_> = goals
        .keys()
        .filter(|p| p.starts_with(source))
        .cloned()
        .collect();
    for mut path in moved {
        if let Some(target) = goals.remove(&path) {
            crate::explorer::repoint_path(&mut path, source, destination);
            goals.insert(path, target);
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SessionGoal {
    start: usize,
    pub target: usize,
}

impl SessionGoal {
    pub fn update(current: Option<Self>, target: Option<usize>, words: usize) -> Option<Self> {
        target.map(|target| Self {
            start: current.map_or(words, |goal| goal.start),
            target,
        })
    }

    pub fn progress(self, words: usize) -> usize {
        words.saturating_sub(self.start)
    }
}

pub(crate) fn word_stats(text: &str) -> (usize, usize) {
    (text.split_whitespace().count(), text.chars().count())
}

pub(crate) fn selection_stats(editor: &EditorState) -> Option<(usize, usize)> {
    let selected = editor.selected_range();
    (!selected.is_empty()).then(|| word_stats(&editor.text().slice(selected).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn counts_source_including_non_prose_and_multilingual_selections() {
        let text =
            "---\ntitle: Én\n---\n# Ære være 世界\n[en lenke](url)\n```rs\nlet x = 1;\n```\n";
        assert_eq!(word_stats(text), (16, text.chars().count()));
        assert_eq!(word_stats("Ære være 世界"), (3, 11));
        assert_eq!(word_stats("e\u{301}\u{2003}🐈"), (2, 4));
        assert_eq!(word_stats(""), (0, 0));
    }

    #[test]
    fn session_tracks_net_edits_and_undo_until_cleared() {
        let session = SessionGoal::update(None, Some(2), 7).unwrap();
        assert_eq!(session.progress(10), 3);
        assert_eq!(session.progress(7), 0);
        assert_eq!(session.progress(5), 0);
        let changed = SessionGoal::update(Some(session), Some(6), 10).unwrap();
        assert_eq!(changed.progress(10), 3);
        assert_eq!(changed.target, 6);
        assert!(SessionGoal::update(Some(changed), None, 12).is_none());
        assert_eq!(
            SessionGoal::update(None, Some(2), 12).unwrap().progress(12),
            0
        );
    }

    #[test]
    fn saved_goals_follow_folder_moves_and_ignore_invalid_entries() {
        let mut settings: Settings = serde_json::from_str(
            r#"{"daily_format":"DD","writing_goals":{"/a/n.md":120,"/b/n.md":150,"/x":0,"/y":"bad","":56}}"#
        ).unwrap();
        assert_eq!(settings.daily_format, "DD");
        assert_eq!(settings.writing_goals.len(), 2);
        repoint_goals(
            &mut settings.writing_goals,
            Path::new("/a"),
            Path::new("/c"),
        );
        let reopened: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(reopened.writing_goals[Path::new("/c/n.md")], 120);
        assert_eq!(reopened.writing_goals[Path::new("/b/n.md")], 150);
        assert!(!reopened.writing_goals.contains_key(Path::new("/a/n.md")));
    }
}
