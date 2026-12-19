//! Settings save immediately across windows. Cancel only our visual edits
//! while they are still current, never restoring an entire stale profile.
use super::{Appearance, GraphColors, PropertiesVisibility, Settings, ViewMode};
use crate::scoped_preferences::Overrides;
use crate::settings::GraphHidden;
use crate::workspace_design::Density;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

struct OverrideChange {
    original: Option<Value>,
    last: Option<Value>,
}

macro_rules! visual_changes {
    ($($field:ident: $ty:ty),+ $(,)?) => {
        #[derive(Default)]
        pub(super) struct Preview {
            $($field: Option<($ty, $ty)>,)+
            vault: BTreeMap<&'static str, OverrideChange>,
        }

        impl Preview {
            pub(super) fn record(&mut self, before: &Settings, after: &Settings) {
                $(if before.$field != after.$field {
                    let original = self.$field.take()
                        .filter(|(_, last)| *last == before.$field)
                        .map_or_else(|| before.$field.clone(), |(original, _)| original);
                    if original != after.$field {
                        self.$field = Some((original, after.$field.clone()));
                    }
                })+
            }

            pub(super) fn reconcile(&mut self, current: &Settings) {
                $(if self.$field.as_ref().is_some_and(|(_, last)| *last != current.$field) {
                    self.$field = None;
                })+
            }

            // Save sparse overrides themselves, including absence. Restoring
            // yesterday's effective value could pin it over a new app default.
            pub(super) fn record_vault(&mut self, before: Option<&Overrides>, after: Option<&Overrides>) {
                $({
                    let key = stringify!($field);
                    let old = before.and_then(|prefs| prefs.values.get(key));
                    let new = after.and_then(|prefs| prefs.values.get(key));
                    if old != new && key != "properties_visibility" {
                        self.$field = None;
                        let original = self.vault.remove(key)
                            .filter(|change| change.last.as_ref() == old)
                            .map_or_else(|| old.cloned(), |change| change.original);
                        if original.as_ref() != new {
                            self.vault.insert(key, OverrideChange { original, last: new.cloned() });
                        }
                    }
                })+
            }

            pub(super) fn active(&self) -> bool {
                !self.vault.is_empty() $(|| self.$field.is_some())+
            }

            pub(super) fn restore(self, current: &mut Settings) {
                $(if let Some((original, last)) = self.$field {
                    if current.$field == last {
                        current.$field = original;
                    }
                })+
            }
        }
    };
}

visual_changes! {
    appearance: Appearance,
    dark_theme: String,
    light_theme: String,
    density: Density,
    toolbar_layout: crate::toolbar_layout::ToolbarLayout,
    editor_font_family: String,
    editor_font_size: f32,
    ui_font_size: f32,
    soft_wrap: bool,
    show_line_numbers: bool,
    tab_size: usize,
    properties_visibility: PropertiesVisibility,
    view_mode: ViewMode,
    enabled_style_snippets: Vec<String>,
    graph_colors: GraphColors,
    local_graph_depth: usize,
    graph_hidden: GraphHidden,
    terminal_font: String,
    terminal_font_size: f32,
}

impl Preview {
    pub(super) fn reconcile_vault(&mut self, current: Option<&Overrides>) {
        self.vault.retain(|key, change| {
            current.and_then(|prefs| prefs.values.get(*key)) == change.last.as_ref()
        });
    }

    pub(super) fn restore_vault(&mut self, app: &mut Settings, root: &Path) -> bool {
        self.reconcile_vault(app.vault_preferences.get(root));
        if self.vault.is_empty() {
            return false;
        }
        for (&key, change) in &self.vault {
            if let Some(original) = &change.original {
                app.vault_preferences
                    .entry(root.to_owned())
                    .or_default()
                    .values
                    .insert(key.to_owned(), original.clone());
            } else {
                crate::scoped_preferences::reset(app, Some(root), key);
            }
        }
        true
    }
}

// Leave unfinished input alone during ordinary edits and external updates.
// Reset and Cancel preview replace the text in the fields they restore.
#[derive(Clone, Copy)]
pub(super) enum Refresh {
    Update,
    Reset,
    Scope,
}

impl Refresh {
    pub(super) fn sync_text(self, old: &str, new: &str, input: &str) -> bool {
        input != new
            && match self {
                Self::Scope => true,
                Self::Reset => old != new,
                Self::Update => input == old,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_replaces_noncanonical_text_and_preserves_unrelated_edits() {
        assert!(Refresh::Reset.sync_text("18", "13", "18.0"));
        assert!(Refresh::Reset.sync_text("Notes", "", " Notes "));
        assert!(!Refresh::Reset.sync_text("Notes", "Notes", "unfinished"));
        assert!(Refresh::Scope.sync_text("Notes", "Notes", "unfinished"));
        assert!(!Refresh::Update.sync_text("18", "13", "18.0"));
        assert!(!Refresh::Update.sync_text("13", "10", "1"));
        assert!(Refresh::Update.sync_text("18", "13", "18"));
    }

    #[test]
    fn cancelling_vault_edits_follows_new_defaults_and_preserves_other_edits() {
        let root = Path::new("Work");
        let mut app = Settings::default();
        let mut preview = Preview::default();
        let before = app.clone().for_vault(Some(root));
        let mut edited = before.clone();
        edited.editor_font_size = 22.;
        (app, _) = crate::windows::merge_preferences(
            &before,
            &edited,
            &app,
            Some(crate::scoped_preferences::Change::Edit(root)),
        );
        preview.record(&before, &edited);
        preview.record_vault(None, app.vault_preferences.get(root));
        app.editor_font_size = 17.;
        app.vault_preferences
            .get_mut(root)
            .unwrap()
            .values
            .insert("daily_dir".into(), "Notes".into());
        assert!(preview.restore_vault(&mut app, root));
        let mut restored = app.for_vault(Some(root));
        preview.restore(&mut restored);
        assert_eq!(restored.editor_font_size, 17.);
        assert_eq!(restored.daily_dir, "Notes");
    }

    #[test]
    fn cancelled_reset_restores_explicit_equal_value_unless_replaced_elsewhere() {
        let root = Path::new("Work");
        let mut app = Settings::default();
        let mut explicit = Overrides::default();
        explicit.values.insert("appearance".into(), "dark".into());
        let mut preview = Preview::default();
        preview.record_vault(Some(&explicit), None);
        assert!(preview.restore_vault(&mut app, root));
        assert_eq!(app.vault_preferences[root], explicit);
        app.appearance = Appearance::Light;
        assert_eq!(
            app.clone().for_vault(Some(root)).appearance,
            Appearance::Dark
        );
        assert!(!preview.restore_vault(&mut app, root));
    }

    #[test]
    fn cancel_restores_only_our_live_changes_and_respects_other_windows() {
        let mut preview = Preview::default();
        let mut current = Settings {
            editor_font_size: 18.,
            ..Settings::default()
        };
        for size in [16., 22., 14.] {
            let before = current.clone();
            current.editor_font_size = size;
            current.appearance = Appearance::Light;
            preview.record(&before, &current);
        }
        assert!(preview.active());
        current.appearance = Appearance::System;
        preview.reconcile(&current);
        // A different window then deliberately chose our last preview again.
        current.appearance = Appearance::Light;
        current.dark_theme = "Custom".into();
        current.vim_mode = true;
        preview.restore(&mut current);
        assert_eq!(current.editor_font_size, 18.);
        assert_eq!(current.appearance, Appearance::Light);
        assert_eq!(current.dark_theme, "Custom");
        assert!(current.vim_mode);
    }

    #[test]
    fn returning_to_original_ends_preview_and_external_changes_restart_it() {
        let mut preview = Preview::default();
        let original = Settings::default();
        let mut edited = original.clone();
        edited.soft_wrap = false;
        preview.record(&original, &edited);
        preview.record(&edited, &original);
        assert!(!preview.active());
        preview.record(&original, &edited);
        edited.editor_font_size = 18.;
        let mut current = edited.clone();
        current.editor_font_size = 22.;
        preview.record(&edited, &current);
        preview.restore(&mut current);
        assert_eq!(current.editor_font_size, 18.);
        assert!(current.soft_wrap);
    }
}
