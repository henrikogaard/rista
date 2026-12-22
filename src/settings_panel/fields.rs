//! Settings that are typed. They are saved when Enter is pressed or the field
//! is left, and by whatever takes the field away before that.
use super::{valid_folder, SettingsView};
use crate::settings::{Period, Settings};
use gpui_kit::component::input::InputState;
use gpui_kit::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    TerminalFont,
    TerminalSize,
    TerminalShell,
    Attachments,
    Templates,
    DailyFolder,
    DailyFormat,
    UniqueFolder,
    UniqueFormat,
    PeriodFolder(Period),
    PeriodFormat(Period),
}

impl Field {
    pub(super) fn text(self, settings: &Settings) -> String {
        match self {
            Self::TerminalFont => settings.terminal_font.clone(),
            Self::TerminalSize => settings.terminal_font_size.to_string(),
            Self::TerminalShell => settings.terminal_shell.clone(),
            Self::Attachments => settings.attachments_dir.clone(),
            Self::Templates => settings.templates_dir.clone(),
            Self::DailyFolder => settings.daily_dir.clone(),
            Self::DailyFormat => settings.daily_format.clone(),
            Self::UniqueFolder => settings.unique_note_dir.clone(),
            Self::UniqueFormat => settings.unique_note_format.clone(),
            Self::PeriodFolder(period) => settings.period(period).0.to_owned(),
            Self::PeriodFormat(period) => settings.period(period).1.to_owned(),
        }
    }

    /// `settings` with `text` in this field, or `None` when that changes
    /// nothing or the text cannot be used.
    pub(crate) fn edit(self, settings: &Settings, text: &str) -> Option<Settings> {
        let before = self.text(settings);
        if text == before {
            return None;
        }
        let mut edited = settings.clone();
        self.set(&mut edited, text.trim());
        (self.text(&edited) != before).then_some(edited)
    }

    fn set(self, settings: &mut Settings, text: &str) {
        // Vault-relative only: no absolute paths or traversal.
        let usable = match self {
            Self::TerminalFont | Self::TerminalSize | Self::TerminalShell => true,
            Self::Attachments | Self::Templates => valid_folder(text, true),
            Self::DailyFolder | Self::UniqueFolder | Self::PeriodFolder(_) => {
                valid_folder(text, false)
            }
            Self::DailyFormat | Self::UniqueFormat | Self::PeriodFormat(_) => !text.is_empty(),
        };
        if !usable {
            return;
        }
        let value = match self {
            Self::TerminalSize => {
                if let Some(size) = text.parse::<f32>().ok().filter(|size| size.is_finite()) {
                    settings.terminal_font_size = size.clamp(10., 24.);
                }
                return;
            }
            Self::TerminalFont if text.is_empty() => {
                settings.terminal_font = Settings::default().terminal_font;
                return;
            }
            Self::TerminalFont => &mut settings.terminal_font,
            Self::TerminalShell => &mut settings.terminal_shell,
            Self::Attachments => &mut settings.attachments_dir,
            Self::Templates => &mut settings.templates_dir,
            Self::DailyFolder => &mut settings.daily_dir,
            Self::DailyFormat => &mut settings.daily_format,
            Self::UniqueFolder => &mut settings.unique_note_dir,
            Self::UniqueFormat => &mut settings.unique_note_format,
            Self::PeriodFolder(period) => settings.period_mut(period).0,
            Self::PeriodFormat(period) => settings.period_mut(period).1,
        };
        let folder = matches!(
            self,
            Self::Attachments
                | Self::Templates
                | Self::DailyFolder
                | Self::UniqueFolder
                | Self::PeriodFolder(_)
        );
        *value = if folder {
            crate::native_path::portable(std::path::Path::new(text))
        } else {
            text.to_owned()
        };
    }
}

impl SettingsView {
    pub(super) fn fields(&self) -> impl Iterator<Item = (Field, &Entity<InputState>)> {
        [
            (Field::TerminalFont, &self.terminal_font_input),
            (Field::TerminalSize, &self.terminal_size_input),
            (Field::TerminalShell, &self.terminal_shell_input),
            (Field::Attachments, &self.attachments_input),
            (Field::Templates, &self.templates_input),
            (Field::DailyFolder, &self.daily_dir_input),
            (Field::DailyFormat, &self.daily_format_input),
            (Field::UniqueFolder, &self.unique_dir_input),
            (Field::UniqueFormat, &self.unique_format_input),
        ]
        .into_iter()
        .chain(
            self.periodic_inputs
                .iter()
                .flat_map(|(period, dir, format)| {
                    [
                        (Field::PeriodFolder(*period), dir),
                        (Field::PeriodFormat(*period), format),
                    ]
                }),
        )
    }

    /// The field with the keyboard and what is in it now.
    pub(crate) fn typed(&self, window: &Window, cx: &App) -> Option<(Field, SharedString)> {
        self.fields()
            .find(|(_, input)| input.focus_handle(cx).is_focused(window))
            .map(|(field, input)| (field, input.read(cx).value()))
    }

    /// Save what is typed where the keyboard is. Moving it away does that
    /// too, but not before the next frame.
    pub(super) fn commit_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((field, text)) = self.typed(window, cx) {
            self.commit(field, &text, window, cx);
        }
    }

    pub(super) fn commit(
        &mut self,
        field: Field,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let values = self.control_values(workspace.read(cx).settings(), cx);
        if let Some(edited) = field.edit(&values, text) {
            self.update_setting(cx, |settings| *settings = edited, window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Field, Period, Settings};

    #[test]
    fn typed_text_changes_its_own_setting_or_nothing() {
        let settings = Settings {
            attachments_dir: "Files".into(),
            daily_dir: "Days".into(),
            terminal_font: "Menlo".into(),
            terminal_font_size: 13.,
            ..Settings::default()
        };
        let edit = |field: Field, text: &str| {
            let edited = field.edit(&settings, text)?;
            let [before, after] = [&settings, &edited].map(|s| serde_json::to_value(s).unwrap());
            let after = after.as_object().unwrap();
            let changed = after.iter().filter(|(key, value)| before[*key] != **value);
            assert_eq!(changed.count(), 1, "{field:?}");
            Some(field.text(&edited))
        };
        let folders = [Field::Attachments, Field::Templates, Field::DailyFolder]
            .into_iter()
            .chain([Field::UniqueFolder, Field::PeriodFolder(Period::Week)]);
        for field in folders {
            assert_eq!(edit(field, " Notes/New ").as_deref(), Some("Notes/New"));
            // Vault paths use `/`, also when a folder is typed the Windows way.
            #[cfg(windows)]
            assert_eq!(edit(field, r"Notes\New").as_deref(), Some("Notes/New"));
            for outside in ["/tmp", "..", "Notes/../..", "C:\\Notes"] {
                assert_eq!(edit(field, outside), None, "{field:?} {outside}");
            }
        }
        let formats = [Field::DailyFormat, Field::UniqueFormat];
        for field in formats
            .into_iter()
            .chain([Field::PeriodFormat(Period::Year)])
        {
            assert_eq!(edit(field, "[Note] YYYY").as_deref(), Some("[Note] YYYY"));
            assert_eq!(edit(field, "  "), None);
        }
        // The vault root is a place for notes, not for what they use.
        assert_eq!(edit(Field::DailyFolder, "").as_deref(), Some(""));
        assert_eq!(edit(Field::Attachments, ""), None);

        assert_eq!(edit(Field::TerminalSize, "99").as_deref(), Some("24"));
        assert_eq!(edit(Field::TerminalSize, "13.0"), None);
        assert_eq!(edit(Field::TerminalSize, "large"), None);
        assert_eq!(edit(Field::TerminalSize, "NaN"), None);
        assert_eq!(edit(Field::TerminalShell, " zsh").as_deref(), Some("zsh"));
        assert_eq!(edit(Field::Attachments, " Files "), None);
    }

    #[test]
    fn a_field_that_was_only_visited_keeps_a_value_it_would_not_accept() {
        let settings = Settings {
            terminal_font_size: 40.,
            attachments_dir: String::new(),
            ..Settings::default()
        };
        assert!(Field::TerminalSize.edit(&settings, "40").is_none());
        assert!(Field::Attachments.edit(&settings, "").is_none());
    }

    #[test]
    fn an_empty_terminal_font_is_the_default_one() {
        let settings = Settings {
            terminal_font: "Courier".into(),
            ..Settings::default()
        };
        let edited = Field::TerminalFont.edit(&settings, "").unwrap();
        assert_eq!(edited.terminal_font, Settings::default().terminal_font);
    }
}
