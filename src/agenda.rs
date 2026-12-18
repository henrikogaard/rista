//! Agenda dialogs read the vault's open-task index. Every mutation opens
//! the source and goes through its editor, including the inspector checkbox.
use super::*;
use crate::properties::VaultTask;
use crate::task_plan::{self, Filter, Plan, Priority, Repeat};
use chrono::{Local, Timelike};
use gpui_kit::component::input::InputEvent;

#[derive(Clone, Copy)]
enum TaskAction {
    Jump,
    Complete,
    Set(Option<Plan>),
}

async fn next_minute() {
    let seconds = 60 - Local::now().second();
    smol::Timer::after(std::time::Duration::from_secs(seconds.into())).await;
}

impl Workspace {
    pub(super) fn start_reminder_clock(cx: &mut Context<Self>) {
        cx.spawn(async move |this: WeakEntity<Self>, cx| loop {
            next_minute().await;
            if this
                .update(cx, |this, cx| this.refresh_reminders(cx))
                .is_err()
            {
                break;
            }
        })
        .detach();
    }

    pub(super) fn refresh_reminders(&mut self, cx: &mut Context<Self>) {
        let count =
            task_plan::reminder_count(&self.vault.read(cx).tasks, Local::now().naive_local());
        if count != self.reminders_due {
            self.reminders_due = count;
            cx.notify();
        }
    }

    pub(super) fn show_agenda(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_agenda(Filter::Today, window, cx);
    }

    pub(super) fn open_agenda(
        &mut self,
        filter: Filter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.vault.read(cx).root.is_none() {
            self.note_status(self.tr("Open a folder first", "Åpne en mappe først"), cx);
            return;
        }
        let language = self.settings.language;
        let workspace = cx.weak_entity();
        let vault = self.vault.clone();
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(search_label(language)));
        let body = cx.new(|cx: &mut Context<Agenda>| {
            let files = cx.subscribe(&vault, |_, _, event: &VaultEvent, cx| {
                if matches!(event, VaultEvent::Files { .. }) {
                    cx.notify();
                }
            });
            let search = cx.subscribe(&query, |this, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.page = 0;
                    cx.notify();
                }
            });
            cx.spawn(async move |this, cx| loop {
                next_minute().await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            })
            .detach();
            Agenda {
                workspace,
                vault,
                language,
                filter,
                query: query.clone(),
                page: 0,
                _subscriptions: [files, search],
            }
        });
        window.open_dialog(cx, move |dialog, _, cx| {
            dialog
                .named_dialog(
                    language.text("Task agenda", "Oppgaveagenda"),
                    DialogSize::Large,
                    language,
                    cx,
                )
                .on_ok(|_, _, _| false)
                .child(body.clone())
        });
        window.defer(cx, move |window, cx| {
            query.update(cx, |input, cx| input.focus(window, cx))
        });
    }

    pub(super) fn live_task_line(&self, cx: &App) -> Option<usize> {
        let live = self.docs.get(self.active?)?.live.as_ref()?;
        live.read(cx).active_task_line(cx)
    }

    pub(super) fn edit_task_date(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.active_doc().and_then(|entity| {
            let doc = entity.read(cx);
            let line = if self.settings.view_mode == ViewMode::Live {
                self.live_task_line(cx)?
            } else {
                doc.editor.read(cx).cursor_position().line as usize + 1
            };
            properties::open_task_lines(&doc.editor.read(cx).value())
                .into_iter()
                .find(|(n, _)| *n == line)
                .map(|(_, text)| VaultTask {
                    path: doc.path.clone(),
                    plan: task_plan::split(&text).1,
                    line,
                    text,
                })
        });
        if let Some(task) = task {
            self.show_plan_form(task, window, cx);
        } else {
            self.note_status(
                self.tr(
                    "Place the caret on an open task first.",
                    "Sett markøren på en åpen oppgave først.",
                ),
                cx,
            );
        }
    }

    pub(super) fn complete_task(
        &mut self,
        task: &VaultTask,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_task_action(task, TaskAction::Complete, window, cx);
    }

    fn apply_task_action(
        &mut self,
        task: &VaultTask,
        action: TaskAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stale = self.tr(
            "Task changed or unavailable. Reopen the agenda.",
            "Oppgaven er endret eller utilgjengelig. Åpne agendaen på nytt.",
        );
        if task.path.canonicalize().as_ref().ok() != Some(&task.path) {
            self.note_status(stale, cx);
            return;
        }
        self.open_document(task.path.clone(), window, cx);
        let Some(doc) = self
            .active_doc()
            .filter(|d| d.read(cx).path == task.path)
            .cloned()
        else {
            self.note_status(stale, cx);
            return;
        };
        let applied = doc.update(cx, |doc, cx| {
            if doc.conflict || doc.is_canvas || doc.is_read_only() || !doc.disk_matches_loaded() {
                return false;
            }
            let source = doc.editor.read(cx).value();
            match action {
                TaskAction::Set(plan) => {
                    let Some((range, replacement)) =
                        task_plan::plan_edit(&source, task.line, &task.text, plan)
                    else {
                        return false;
                    };
                    if source[range.clone()] != replacement {
                        doc.replace_range(range, replacement, window, cx);
                    }
                }
                TaskAction::Complete | TaskAction::Jump => {
                    if !task_plan::matches_task(&source, task.line, &task.text) {
                        return false;
                    }
                    if matches!(action, TaskAction::Complete)
                        && !doc.toggle_task(task.line, window, cx)
                    {
                        return false;
                    }
                }
            }
            doc.reveal_preview_line(task.line - 1, cx);
            true
        });
        if applied {
            self.pending_editor_focus = Some((doc, Some(task.line)));
            cx.notify();
        } else {
            self.note_status(stale, cx);
        }
    }

    fn show_plan_form(&mut self, task: VaultTask, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = cx.weak_entity();
        let language = self.settings.language;
        let (title, current) = task_plan::split(&task.text);
        let title = daily_carryover::display_text(title);
        let today = Local::now().date_naive();
        let due = cx.new(|cx| {
            let mut field = DateField::new(today, language, window, cx);
            field.set_date(current.map_or(today, |plan| plan.due), window, cx);
            field
        });
        let time = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder("HH:MM");
            if let Some(t) = current.and_then(|p| p.reminder) {
                input.set_value(t.format("%H:%M").to_string(), window, cx);
            }
            input
        });
        let body = cx.new(|_| PlanForm {
            language,
            title,
            due: due.clone(),
            time,
            priority: current.map(|p| p.priority).unwrap_or_default(),
            repeat: current.map(|p| p.repeat).unwrap_or_default(),
            error: None,
        });
        let apply = move |plan: Option<Plan>, window: &mut Window, cx: &mut App| {
            let task = task.clone();
            let workspace = workspace.clone();
            window.defer(cx, move |window, cx| {
                let _ = workspace.update(cx, |ws, cx| {
                    ws.apply_task_action(&task, TaskAction::Set(plan), window, cx)
                });
            });
        };
        let confirm: DialogConfirm = Rc::new({
            let body = body.clone();
            let apply = apply.clone();
            move |_, window, cx| {
                let Some(plan) = body.update(cx, |form, cx| form.validate(cx)) else {
                    return false;
                };
                apply(Some(plan), window, cx);
                true
            }
        });
        window.open_dialog(cx, move |dialog, _, cx| {
            let mut footer = dialog_footer(
                language.text("Cancel", "Avbryt"),
                ("save-task-date", language.text("Save", "Lagre")),
                confirm.clone(),
            );
            if current.is_some() {
                let clear = apply.clone();
                footer = footer.child(
                    Button::new("clear-task-plan")
                        .ghost()
                        .label(language.text("Remove due date", "Fjern fristen"))
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            clear(None, window, cx);
                        }),
                );
            }
            dialog
                .named_dialog(
                    language.text("Due date", "Frist"),
                    DialogSize::Medium,
                    language,
                    cx,
                )
                .child(body.clone())
                .footer(footer)
                .on_ok({
                    let confirm = confirm.clone();
                    move |event, window, cx| confirm(event, window, cx)
                })
        });
        window.defer(cx, move |window, cx| DateField::focus(&due, window, cx));
    }
}

struct PlanForm {
    language: Language,
    title: String,
    due: Entity<DateField>,
    time: Entity<InputState>,
    priority: Priority,
    repeat: Repeat,
    error: Option<&'static str>,
}

impl PlanForm {
    fn validate(&mut self, cx: &mut Context<Self>) -> Option<Plan> {
        let Some(due) = self.due.read(cx).resolve(cx) else {
            self.error = Some(self.language.text(
                "Click a day, or write a date such as next friday.",
                "Klikk på en dag, eller skriv en dato, for eksempel neste fredag.",
            ));
            cx.notify();
            return None;
        };
        let time = self.time.read(cx).value();
        let reminder = if time.trim().is_empty() {
            None
        } else {
            let Some(time) = task_plan::parse_time(time.trim()) else {
                self.error = Some(self.language.text(
                    "Use a 24-hour time (HH:MM).",
                    "Bruk 24-timers format (TT:MM).",
                ));
                cx.notify();
                return None;
            };
            Some(time)
        };
        Some(Plan {
            due,
            reminder,
            priority: self.priority,
            repeat: self.repeat,
        })
    }
}

fn priorities(language: Language) -> [(Priority, &'static str); 3] {
    [
        (Priority::Low, language.text("Low", "Lav")),
        (Priority::Normal, language.text("Normal", "Normal")),
        (Priority::High, language.text("High", "Høy")),
    ]
}

fn repeats(language: Language) -> [(Repeat, &'static str); 4] {
    [
        (Repeat::Once, language.text("Once", "Én gang")),
        (Repeat::Daily, language.text("Daily", "Daglig")),
        (Repeat::Weekly, language.text("Weekly", "Ukentlig")),
        (Repeat::Monthly, language.text("Monthly", "Månedlig")),
    ]
}

impl Render for PlanForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.language;
        let ui = Metrics::get(cx);
        let time = lang.text("Remind me at", "Påminn meg kl.");
        let group = |name: &'static str| {
            v_flex().w_full().gap_1p5().child(
                div()
                    .text_size(ui.label)
                    .text_color(cx.theme().muted_foreground)
                    .child(name),
            )
        };
        let priorities =
            h_flex()
                .flex_wrap()
                .gap_1()
                .children(priorities(lang).into_iter().enumerate().map(
                    |(index, (value, name))| {
                        ui.choice(
                            Button::new(("priority", index)).ghost().label(name),
                            self.priority == value,
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.priority = value;
                            cx.notify();
                        }))
                    },
                ));
        let repeats =
            h_flex()
                .flex_wrap()
                .gap_1()
                .children(
                    repeats(lang)
                        .into_iter()
                        .enumerate()
                        .map(|(index, (value, name))| {
                            ui.choice(
                                Button::new(("repeat", index)).ghost().label(name),
                                self.repeat == value,
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.repeat = value;
                                    cx.notify();
                                },
                            ))
                        }),
                );
        v_flex()
            .w_full()
            .gap_4()
            .child(
                div()
                    .text_size(ui.label + px(1.))
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(self.title.clone()),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_5()
                    .child(div().w(px(236.)).flex_none().child(self.due.clone()))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_4()
                            .child(
                                group(time).child(Input::new(&self.time).aria_label(time)),
                            )
                            .child(group(lang.text("Priority", "Prioritet")).child(priorities))
                            .child(group(lang.text("Repeat", "Gjenta")).child(repeats))
                            .child(
                                div()
                                    .text_size(ui.caption)
                                    .text_color(cx.theme().muted_foreground)
                                    .child(if self.repeat == Repeat::Once {
                                        lang.text(
                                            "Saved in the note as @due(…).",
                                            "Lagres i notatet som @due(…).",
                                        )
                                    } else {
                                        lang.text(
                                            "Saved in the note as @due(…). Completing the task moves it to its next date.",
                                            "Lagres i notatet som @due(…). Når du fullfører oppgaven, får den neste dato.",
                                        )
                                    }),
                            ),
                    ),
            )
            .when_some(self.error, |form, error| {
                form.child(
                    div()
                        .id("plan-error")
                        .role(Role::Alert)
                        .aria_label(error)
                        .text_size(ui.label)
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            })
    }
}

fn search_label(language: Language) -> &'static str {
    language.text(
        "Filter by task, note or priority…",
        "Filtrer etter oppgave, notat eller prioritet…",
    )
}

struct Agenda {
    workspace: WeakEntity<Workspace>,
    vault: Entity<Vault>,
    language: Language,
    filter: Filter,
    query: Entity<InputState>,
    page: usize,
    _subscriptions: [Subscription; 2],
}

impl Agenda {
    fn row(
        &self,
        index: usize,
        task: &VaultTask,
        plan: Option<Plan>,
        context: String,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let lang = self.language;
        let (title, _) = task_plan::split(&task.text);
        let mut title = daily_carryover::display_text(title);
        if title.is_empty() {
            title = lang.text("Empty task", "Tom oppgave").into();
        }
        let mut details = vec![context];
        if let Some(plan) = plan {
            if plan.priority != Priority::Normal {
                details.push(
                    priorities(lang)
                        .into_iter()
                        .find(|(p, _)| *p == plan.priority)
                        .unwrap()
                        .1
                        .into(),
                );
            }
            if plan.repeat != Repeat::Once {
                details.push(
                    repeats(lang)
                        .into_iter()
                        .find(|(r, _)| *r == plan.repeat)
                        .unwrap()
                        .1
                        .into(),
                );
            }
            if let Some(time) = plan.reminder {
                details.push(time.format("%H:%M").to_string());
            }
        }
        let details = details.join(" · ");
        let button = |id: &'static str, label: String, action: Option<TaskAction>| {
            let task = task.clone();
            let workspace = self.workspace.clone();
            Button::new((id, index))
                .small()
                .ghost()
                .accessibility_label(format!("{label} · {title} · {details}"))
                .label(label)
                .on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    let workspace = workspace.clone();
                    let task = task.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = workspace.update(cx, |ws, cx| match action {
                            Some(action) => ws.apply_task_action(&task, action, window, cx),
                            None => ws.show_plan_form(task, window, cx),
                        });
                    });
                })
        };
        let date = plan.map_or_else(
            || lang.text("Set date", "Sett frist").to_owned(),
            |p| p.due.to_string(),
        );
        let complete = if plan.is_some_and(|p| p.repeat != Repeat::Once) {
            lang.text("Complete & repeat", "Fullfør og gjenta")
        } else {
            lang.text("Complete", "Fullfør")
        };
        h_flex()
            .w_full()
            .gap_1()
            .py_1p5()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_label().truncate().child(title.clone()))
                    .child(
                        div()
                            .text_caption()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(details.clone()),
                    ),
            )
            .child(button(
                "agenda-open",
                lang.text("Open", "Åpne").into(),
                Some(TaskAction::Jump),
            ))
            .child(
                button("agenda-date", date, None)
                    .tooltip(lang.text("Edit due date in place", "Rediger fristen i notatet")),
            )
            .child(button(
                "agenda-done",
                complete.into(),
                Some(TaskAction::Complete),
            ))
    }
}

impl Render for Agenda {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const PAGE: usize = 20;
        let lang = self.language;
        let ui = Metrics::get(cx);
        let filters = [
            (Filter::Today, lang.text("Today", "I dag")),
            (Filter::Overdue, lang.text("Overdue", "Forfalt")),
            (Filter::Upcoming, lang.text("Upcoming", "Kommende")),
            (Filter::Reminders, lang.text("Reminders", "Påminnelser")),
            (Filter::All, lang.text("All", "Alle")),
        ];
        let now = Local::now().naive_local();
        let vault = self.vault.read(cx);
        let query = self.query.read(cx).value().trim().to_lowercase();
        let source = |task: &VaultTask| {
            let path = vault
                .root
                .as_ref()
                .and_then(|root| task.path.strip_prefix(root).ok())
                .unwrap_or(&task.path);
            format!("{} · {}", path.display(), task.line)
        };
        let mut tasks: Vec<_> = vault
            .tasks
            .iter()
            .filter_map(|task| {
                let plan = task.plan;
                if !self.filter.includes(plan, now) {
                    return None;
                }
                if !query.is_empty()
                    && !task.text.to_lowercase().contains(&query)
                    && !source(task).to_lowercase().contains(&query)
                    && !plan.is_some_and(|p| {
                        priorities(lang).into_iter().any(|(value, name)| {
                            p.priority == value && name.to_lowercase().contains(&query)
                        })
                    })
                {
                    return None;
                }
                Some((task, plan))
            })
            .collect();
        tasks.sort_by_key(|(_, plan)| {
            plan.map_or((NaiveDate::MAX, Priority::Normal), |p| (p.due, p.priority))
        });
        let total = tasks.len();
        self.page = self.page.min(total.saturating_sub(1) / PAGE);
        let start = self.page * PAGE;
        let mut rows = v_flex()
            .w_full()
            .max_h((window.viewport_size().height * 0.45).min(px(375.)));
        for (index, (task, plan)) in tasks.into_iter().skip(start).take(PAGE).enumerate() {
            rows = rows.child(self.row(index, task, plan, source(task), cx));
        }
        v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .children(
                        filters
                            .into_iter()
                            .enumerate()
                            .map(|(index, (filter, label))| {
                                Button::new(("agenda-filter", index))
                                    .small()
                                    .ghost()
                                    .label(label)
                                    .map(|b| ui.choice(b, filter == self.filter, cx))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.filter = filter;
                                        this.page = 0;
                                        cx.notify();
                                    }))
                            }),
                    ),
            )
            .child(
                Input::new(&self.query)
                    .small()
                    .aria_label(search_label(lang)),
            )
            .when(total > 0, |d| d.child(rows.overflow_y_scrollbar()))
            .when(total == 0, |d| {
                let empty = vault.tasks.is_empty();
                let message = if empty {
                    lang.text(
                        "No open tasks. Start a line with “- [ ] ” in a note.",
                        "Ingen åpne oppgaver. Start en linje med «- [ ] » i et notat.",
                    )
                } else if query.is_empty() && self.filter == Filter::Today {
                    lang.text("Nothing due today", "Ingen frister i dag")
                } else {
                    lang.text("No matching tasks", "Ingen oppgaver passer")
                };
                d.child(
                    h_flex()
                        .flex_wrap()
                        .py_3()
                        .gap_2()
                        .justify_between()
                        .text_label()
                        .child(message)
                        .when(!empty, |row| {
                            row.child(
                                Button::new("agenda-clear-filters")
                                    .small()
                                    .label(if query.is_empty() {
                                        lang.text("View all tasks", "Vis alle oppgaver")
                                    } else {
                                        lang.text("Clear filters", "Fjern filtre")
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.filter = Filter::All;
                                        this.page = 0;
                                        this.query.update(cx, |input, cx| {
                                            input.set_value("", window, cx);
                                            input.focus(window, cx);
                                        });
                                        cx.notify();
                                    })),
                            )
                        }),
                )
            })
            .when(total > PAGE, |d| {
                d.child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("agenda-previous")
                                .small()
                                .ghost()
                                .label(lang.text("Previous", "Forrige"))
                                .disabled(start == 0)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.page = this.page.saturating_sub(1);
                                    cx.notify();
                                })),
                        )
                        .child(format!(
                            "{}–{} / {total}",
                            start + 1,
                            (start + PAGE).min(total)
                        ))
                        .child(
                            Button::new("agenda-next")
                                .small()
                                .ghost()
                                .label(lang.text("Next", "Neste"))
                                .disabled(start + PAGE >= total)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.page += 1;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                div()
                    .when(total == 0, |d| d.hidden())
                    .text_caption()
                    .text_color(cx.theme().muted_foreground)
                    .child(if cfg!(target_os = "macos") {
                        lang.text(
                            "Select a date to edit it. Changes open the source note for Undo (⌘Z).",
                            "Velg en dato for å endre den. Angre endringer i kilden med ⌘Z.",
                        )
                    } else {
                        lang.text(
                            "Select a date to edit it. Changes open the source note for Undo (Ctrl+Z).",
                            "Velg en dato for å endre den. Angre endringer i kilden med Ctrl+Z.",
                        )
                    }),
            )
    }
}
