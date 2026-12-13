//! Window-local Zen and app-wide writing preferences.
use super::*;
use crate::sentence_focus::Dimming;

pub(super) struct Origin {
    tab: Option<TabToken>,
    mode: ViewMode,
    focus: Option<FocusHandle>,
    position: Option<(u64, Range<usize>, Point<Pixels>)>,
}

impl Workspace {
    fn writing_origin(&self, window: &Window, cx: &App) -> Origin {
        let mode = self.settings.view_mode;
        let position = self.active.and_then(|ix| {
            let tab = self.docs.get(ix)?;
            let doc = tab.entity.read(cx);
            let editor = doc.editor.read(cx);
            let offset = match mode {
                ViewMode::Live => tab.live.as_ref()?.read(cx).scroll_handle().offset(),
                ViewMode::Source | ViewMode::Split => editor.scroll_offset(),
                ViewMode::Preview => return None,
            };
            Some((doc.content_revision, editor.selected_range(), offset))
        });
        Origin {
            tab: self.active.and_then(|ix| self.doc_tokens.get(ix).copied()),
            mode,
            focus: window.focused(cx),
            position,
        }
    }

    fn restore_writing_origin(&self, origin: Origin, window: &mut Window, cx: &mut Context<Self>) {
        if origin.tab != self.active.and_then(|ix| self.doc_tokens.get(ix).copied())
            || origin.mode != self.settings.view_mode
        {
            return;
        }
        if let Some(focus) = origin.focus {
            focus.focus(window, cx);
        }
        // Never pull the writer back to a stale position after editing or
        // navigating. Otherwise undo any centering or viewport clamping.
        let Some((revision, selection, offset)) = origin.position else {
            return;
        };
        let Some(tab) = self.active.and_then(|ix| self.docs.get(ix)) else {
            return;
        };
        let doc = tab.entity.read(cx);
        if doc.content_revision != revision || doc.editor.read(cx).selected_range() != selection {
            return;
        }
        if origin.mode == ViewMode::Live {
            if let Some(live) = &tab.live {
                live.read(cx).scroll_handle().set_offset(offset);
            }
        } else {
            let editor = doc.editor.clone();
            editor.update(cx, |editor, cx| editor.set_scroll_offset(offset, cx));
        }
    }

    pub(super) fn on_toggle_zen(
        &mut self,
        _: &ToggleZen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.zen = !self.zen;
        if self.zen {
            self.zen_origin = Some(self.writing_origin(window, cx));
            self.refocus(window, cx);
        } else if let Some(origin) = self.zen_origin.take() {
            self.restore_writing_origin(origin, window, cx);
        }
        cx.notify();
    }

    pub(super) fn apply_writing_modes(&self, window: &mut Window, cx: &mut Context<Self>) {
        for tab in &self.docs {
            tab.entity
                .update(cx, |doc, cx| doc.set_writing_modes(&self.settings, cx));
            if let Some(live) = &tab.live {
                live.update(cx, |live, cx| live.writing_modes_changed(window, cx));
            }
        }
    }

    fn save_writing_modes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_writing_modes(window, cx);
        self.persist_settings(cx);
        cx.notify();
    }

    pub(super) fn on_toggle_focus(
        &mut self,
        _: &ToggleSentenceFocus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.focus_mode = !self.settings.focus_mode;
        self.save_writing_modes(window, cx);
        let message = if self.settings.focus_mode {
            self.tr("Sentence focus on", "Setningsfokus på")
        } else {
            self.tr("Sentence focus off", "Setningsfokus av")
        };
        self.note_status(message, cx);
    }

    pub(super) fn on_toggle_typewriter(
        &mut self,
        _: &ToggleTypewriter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.typewriter_mode = !self.settings.typewriter_mode;
        let message = if self.settings.typewriter_mode {
            self.typewriter_origin = Some(self.writing_origin(window, cx));
            self.tr("Typewriter mode on", "Skrivemaskinmodus på")
        } else {
            if let Some(origin) = self.typewriter_origin.take() {
                self.restore_writing_origin(origin, window, cx);
            }
            self.tr("Typewriter mode off", "Skrivemaskinmodus av")
        };
        self.save_writing_modes(window, cx);
        self.note_status(message, cx);
    }

    pub(super) fn on_writing_focus(
        &mut self,
        _: &WritingFocus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_file_menu();
        let view = cx.entity();
        let context = window
            .focused(cx)
            .unwrap_or_else(|| self.focus_handle.clone());
        let menu = PopupMenu::build(window, cx, |menu, _, _| {
            let mut menu = menu
                .action_context(context)
                .menu_with_check(
                    self.tr("Zen mode", "Zen-modus"),
                    self.zen,
                    Box::new(ToggleZen),
                )
                .menu_with_check(
                    self.tr("Typewriter mode", "Skrivemaskinmodus"),
                    self.settings.typewriter_mode,
                    Box::new(ToggleTypewriter),
                )
                .menu_with_check(
                    self.tr("Sentence focus", "Setningsfokus"),
                    self.settings.focus_mode,
                    Box::new(ToggleSentenceFocus),
                )
                .separator()
                .label(self.tr("Sentence dimming", "Demping av andre setninger"));
            for (level, label) in [
                (Dimming::Gentle, self.tr("Gentle", "Lett")),
                (Dimming::Balanced, self.tr("Balanced", "Balansert")),
                (Dimming::Strong, self.tr("Strong", "Sterk")),
            ] {
                let view = view.clone();
                menu = menu.item(
                    PopupMenuItem::new(label)
                        .checked(level == self.settings.focus_dimming)
                        .on_click(move |_, window, cx| {
                            view.update(cx, |this, cx| {
                                this.settings.focus_dimming = level;
                                this.save_writing_modes(window, cx);
                            });
                        }),
                );
            }
            menu
        });
        menu.focus_handle(cx).focus(window, cx);
        self.file_menu_sub = Some(cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.clear_file_menu();
            cx.notify();
        }));
        let size = window.viewport_size();
        let pos = point(size.width * 0.5 - px(120.), size.height * 0.5 - px(110.));
        self.file_menu = Some((menu, pos));
        cx.notify();
    }
}
