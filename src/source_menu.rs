//! Right-click menus where a note is written. The kit's own menu has rows for
//! code, which mean nothing in a note, and no Norwegian names.
use super::*;
use crate::document::{SourceMenuContext, SpellMenuContext};
use gpui_kit::component::input::EditorState;
use gpui_kit::component::native_menu::NativeMenu;

type Row = (&'static str, bool, Box<dyn Action>);

/// What every text can do. Each row says whether it is dimmed.
fn text_rows(selected: bool, editable: bool, language: Language) -> [Row; 4] {
    let tr = |english, norwegian| language.text(english, norwegian);
    [
        (
            tr("Cut", "Klipp ut"),
            !(selected && editable),
            Box::new(input::Cut),
        ),
        (tr("Copy", "Kopier"), !selected, Box::new(input::Copy)),
        (tr("Paste", "Lim inn"), !editable, Box::new(input::Paste)),
        (
            tr("Select all", "Merk alt"),
            false,
            Box::new(input::SelectAll),
        ),
    ]
}

fn with_rows(menu: NativeMenu, rows: [Row; 4]) -> NativeMenu {
    rows.into_iter()
        .fold(menu, |menu, (label, dimmed, action)| {
            menu.menu_with_disabled(label, dimmed, action)
        })
}

/// The menu of a paragraph in Live and of the text on a card.
pub(crate) fn text(menu: NativeMenu, editor: &EditorState, language: Language) -> NativeMenu {
    let can = editor.context_menu_capabilities();
    let editable = !can.is_disabled() && !can.is_readonly();
    with_rows(menu, text_rows(can.is_copyable(), editable, language))
}

pub(super) fn build(
    menu: NativeMenu,
    context: SourceMenuContext,
    document_id: u64,
    language: Language,
) -> NativeMenu {
    let tr = |english, norwegian| language.text(english, norwegian);
    let mut menu = menu;
    if let Some(context) = context.spelling {
        menu = menu.submenu(
            tr("Spelling", "Stavekontroll"),
            spelling(context, document_id, language),
        );
    }
    let colors = preview::HIGHLIGHT_COLORS
        .iter()
        .fold(NativeMenu::new(), |menu, (emoji, name)| {
            menu.menu(
                format!("{emoji} {}", color_name(name, language)),
                Box::new(SetHighlightColor { emoji }),
            )
        })
        .separator()
        .menu(
            tr("No colour", "Ingen farge"),
            Box::new(SetHighlightColor { emoji: "" }),
        );
    menu = with_rows(menu, text_rows(true, true, language))
        .separator()
        .menu(tr("Italic", "Kursiv"), Box::new(ToggleItalic))
        .submenu(tr("Highlight colour", "Uthevingsfarge"), colors)
        .menu(
            tr("Task checkbox", "Avkrysningsboks"),
            Box::new(ToggleCheckbox),
        );
    if context.on_task {
        menu = menu
            .menu(
                tr("Edit task due date…", "Rediger frist for oppgave…"),
                Box::new(EditTaskDate),
            )
            .menu(
                tr(
                    "Move to daily or weekly note…",
                    "Flytt til dags- eller ukenotat…",
                ),
                Box::new(ScheduleTask),
            );
    }
    menu.menu(
        tr("Toggle comment", "Kommentar av/på"),
        Box::new(ToggleComment),
    )
    .separator()
    .menu(tr("Move line up", "Flytt linjen opp"), Box::new(MoveLineUp))
    .menu(
        tr("Move line down", "Flytt linjen ned"),
        Box::new(MoveLineDown),
    )
    .menu(
        tr("Duplicate line", "Dupliser linjen"),
        Box::new(DuplicateBlock),
    )
    .menu(tr("Delete line", "Slett linjen"), Box::new(DeleteLine))
    .separator()
    .menu(
        tr("Open link under cursor", "Åpne lenken ved markøren"),
        Box::new(FollowLink),
    )
    .menu(
        tr("Copy link to block", "Kopier lenke til blokk"),
        Box::new(CopyBlockLink),
    )
    .menu(
        tr("Copy embed to block", "Kopier innbygging av blokk"),
        Box::new(CopyBlockEmbed),
    )
}

fn spelling(context: SpellMenuContext, document_id: u64, language: Language) -> NativeMenu {
    let SpellMenuContext {
        revision,
        range,
        word,
        suggestions,
    } = context;
    let mut menu = NativeMenu::new();
    if suggestions.is_empty() {
        menu = menu.menu(
            language.text("No suggestions", "Ingen forslag"),
            Box::new(SpellNoSuggestions),
        );
    }
    for suggestion in suggestions {
        menu = menu.menu(
            suggestion.clone(),
            Box::new(SpellCorrection {
                document_id,
                revision,
                start: range.start,
                end: range.end,
                original: word.clone(),
                replacement: suggestion,
            }),
        );
    }
    menu.separator()
        .menu(
            language.text("Add to dictionary", "Legg til i ordliste"),
            Box::new(SpellLearn {
                document_id,
                revision,
                start: range.start,
                end: range.end,
                original: word.clone(),
            }),
        )
        .menu(
            language.text("Ignore", "Ignorer"),
            Box::new(SpellIgnore {
                document_id,
                revision,
                start: range.start,
                end: range.end,
                original: word,
            }),
        )
}

fn color_name(english: &'static str, language: Language) -> &'static str {
    let norwegian = match english {
        "Red" => "Rød",
        "Orange" => "Oransje",
        "Yellow" => "Gul",
        "Green" => "Grønn",
        "Blue" => "Blå",
        "Purple" => "Lilla",
        _ => english,
    };
    language.text(english, norwegian)
}

#[cfg(test)]
mod tests {
    use super::{color_name, text_rows};
    use crate::{preview::HIGHLIGHT_COLORS, settings::Language};

    #[test]
    fn the_menu_of_a_text_has_its_own_names_and_nothing_for_code() {
        let shown = |selected, editable, language| {
            text_rows(selected, editable, language).map(|(label, dimmed, action)| {
                let name = action.name().rsplit("::").next().unwrap();
                (label, name.to_owned(), dimmed)
            })
        };
        let named = |rows: [(&'static str, String, bool); 4]| rows.map(|(label, ..)| label);
        assert_eq!(
            named(shown(true, true, Language::English)),
            ["Cut", "Copy", "Paste", "Select all"]
        );
        assert_eq!(
            named(shown(true, true, Language::Norwegian)),
            ["Klipp ut", "Kopier", "Lim inn", "Merk alt"]
        );
        for (selected, editable, dimmed) in [
            (true, true, [false; 4]),
            (false, true, [true, true, false, false]),
            (true, false, [true, false, true, false]),
        ] {
            let rows = shown(selected, editable, Language::English);
            assert_eq!(rows.clone().map(|(_, _, dimmed)| dimmed), dimmed);
            assert_eq!(
                rows.map(|(_, action, _)| action),
                ["Cut", "Copy", "Paste", "SelectAll"]
            );
        }
    }

    #[test]
    fn every_highlight_color_has_a_norwegian_name() {
        for (_, name) in HIGHLIGHT_COLORS {
            assert_ne!(color_name(name, Language::Norwegian), name);
            assert_eq!(color_name(name, Language::English), name);
        }
    }
}
