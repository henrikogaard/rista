//! Right-click menu for the source editor. GPUI builds it while the editor
//! entity is leased, so it takes plain values and never reads an entity.
use super::*;
use crate::document::{SourceMenuContext, SpellMenuContext};
use gpui_kit::component::native_menu::NativeMenu;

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
    menu = menu
        .menu(tr("Cut", "Klipp ut"), Box::new(input::Cut))
        .menu(tr("Copy", "Kopier"), Box::new(input::Copy))
        .menu(tr("Paste", "Lim inn"), Box::new(input::Paste))
        .menu(tr("Select all", "Merk alt"), Box::new(input::SelectAll))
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
    use super::color_name;
    use crate::{preview::HIGHLIGHT_COLORS, settings::Language};

    #[test]
    fn every_highlight_color_has_a_norwegian_name() {
        for (_, name) in HIGHLIGHT_COLORS {
            assert_ne!(color_name(name, Language::Norwegian), name);
            assert_eq!(color_name(name, Language::English), name);
        }
    }
}
