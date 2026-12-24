//! The file dialogs of the system. One that cannot be shown says so. Linux
//! has none of its own: the desktop shows them through a portal, and that can
//! be missing.
use crate::dialogs::{closing_footer, problem, DialogExt as _, DialogSize};
use crate::settings::Language;
use crate::windows::WindowManager;
use futures_channel::oneshot::Receiver;
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;

/// What the person chose. `None` when they cancelled, and when there was no
/// dialog to choose in, which the window in front says.
pub(crate) async fn chosen<T>(
    dialog: Receiver<anyhow::Result<Option<T>>>,
    cx: &mut AsyncApp,
) -> Option<T> {
    match dialog.await {
        Ok(Ok(choice)) => choice,
        Ok(Err(error)) => {
            cx.update(|cx| say(Some(error.to_string()), cx));
            None
        }
        Err(_) => {
            cx.update(|cx| say(None, cx));
            None
        }
    }
}

/// What went wrong, and what to do about it with the system's own reason.
fn words(reason: Option<String>, linux: bool, language: Language) -> (&'static str, String) {
    let portal = language.text(
        "It needs a file chooser for xdg-desktop-portal, such as the package xdg-desktop-portal-gtk.",
        "Den trenger en filvelger for xdg-desktop-portal, for eksempel pakken xdg-desktop-portal-gtk.",
    );
    let reason = reason.map(|reason| {
        let said = language.text("The system said:", "Systemet svarte:");
        format!("{said} {reason}")
    });
    let parts: Vec<_> = linux
        .then(|| portal.to_owned())
        .into_iter()
        .chain(reason)
        .collect();
    (
        language.text(
            "Rísta could not show the file dialog.",
            "Rísta kunne ikke vise fildialogen.",
        ),
        parts.join(" "),
    )
}

fn say(reason: Option<String>, cx: &mut App) {
    let manager = cx.global::<WindowManager>();
    let record = manager.active().or_else(|| manager.records.last().cloned());
    let window = cx
        .active_window()
        .or(record.as_ref().map(|record| record.window));
    let workspace = record.and_then(|record| record.workspace.upgrade());
    let language = workspace.as_ref().map_or(manager.settings.language, |ws| {
        ws.read(cx).settings().language
    });
    let linux = cfg!(any(target_os = "linux", target_os = "freebsd"));
    let (title, detail) = words(reason, linux, language);
    // A message in the workspace is out of sight behind a dialog that asked.
    let beside = window.is_some_and(|window| {
        let detail = detail.clone();
        let shown = window.update(cx, |_, window, cx| {
            let asked = window.has_active_dialog(cx);
            if asked {
                window.open_dialog(cx, move |dialog, _, cx| {
                    dialog
                        .named_dialog(title, DialogSize::Small, language, cx)
                        .child(problem("no-file-dialog", detail.clone(), cx))
                        .footer(closing_footer(language))
                });
            }
            asked
        });
        shown.unwrap_or(false)
    });
    if let Some(workspace) = workspace.filter(|_| !beside) {
        let message = format!("{title} {detail}");
        workspace.update(cx, |workspace, cx| {
            workspace.note_problem(message.trim_end().to_owned(), cx)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::words;
    use crate::settings::Language;

    #[test]
    fn a_missing_file_dialog_is_told_in_words_with_the_reason() {
        let reason = || Some("Couldn't open file picker".to_owned());
        let (title, detail) = words(reason(), true, Language::English);
        assert_eq!(title, "Rísta could not show the file dialog.");
        assert!(detail.contains("a file chooser for xdg-desktop-portal"));
        assert!(detail.ends_with("The system said: Couldn't open file picker"));
        // Only Linux has portals.
        let (title, detail) = words(reason(), false, Language::Norwegian);
        assert_eq!(title, "Rísta kunne ikke vise fildialogen.");
        assert_eq!(detail, "Systemet svarte: Couldn't open file picker");
        assert_eq!(words(None, false, Language::English).1, "");
    }
}
