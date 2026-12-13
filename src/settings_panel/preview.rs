//! Settings save immediately across windows. Cancel only our visual edits
//! while they are still current, never restoring an entire stale profile.
use super::{Appearance, GraphColors, PropertiesVisibility, Settings, ViewMode};
use crate::workspace_design::Density;

macro_rules! visual_changes {
    ($($field:ident: $ty:ty),+ $(,)?) => {
        #[derive(Default)]
        pub(super) struct Preview {
            $($field: Option<($ty, $ty)>,)+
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

            pub(super) fn active(&self) -> bool {
                false $(|| self.$field.is_some())+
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
    terminal_font: String,
    terminal_font_size: f32,
}

// Leave unfinished input alone during ordinary edits and external updates.
// Reset and Cancel preview replace the text in the fields they restore.
pub(super) fn sync_text(old: &str, new: &str, input: &str, preserve_edits: bool) -> bool {
    old != new && input != new && (!preserve_edits || input == old)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_replaces_noncanonical_text_and_preserves_unrelated_edits() {
        assert!(sync_text("18", "13", "18.0", false));
        assert!(sync_text("Notes", "", " Notes ", false));
        assert!(!sync_text("Notes", "Notes", "unfinished", false));
        assert!(!sync_text("18", "13", "18.0", true));
        assert!(!sync_text("13", "10", "1", true));
        assert!(sync_text("18", "13", "18", true));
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
