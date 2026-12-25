//! The agenda page reads the vault's open-task index. Every mutation opens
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

    /// The agenda as the reader left it: same scope, same filter text.
    pub(super) fn show_agenda(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_agenda(None, window, cx);
    }

    /// The agenda is a page. `scope` changes which tasks it lists.
    pub(super) fn open_agenda(
        &mut self,
        scope: Option<Filter>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.vault.read(cx).root.is_none() {
            self.note_status(self.tr("Open a folder first", "Åpne en mappe først"), cx);
            return;
        }
        let agenda = match &self.agenda {
            Some(agenda) => agenda.clone(),
            None => {
                let agenda = self.new_agenda(window, cx);
                self.agenda = Some(agenda.clone());
                agenda
            }
        };
        agenda.update(cx, |agenda, cx| {
            if let Some(scope) = scope {
                agenda.filter = scope;
                agenda.page = 0;
            }
            // A change the reader undid in the note shows again.
            agenda.changed.clear();
            cx.notify();
        });
        let focus = agenda.read(cx).focus.clone();
        self.open_tool_page(
            folder_dashboard::PageTool {
                kind: folder_dashboard::ToolKind::Agenda,
                view: agenda.into(),
                focus,
            },
            window,
            cx,
        );
    }

    fn new_agenda(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Agenda> {
        let language = self.settings.language;
        let workspace = cx.weak_entity();
        let vault = self.vault.clone();
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(search_label(language)));
        cx.new(|cx: &mut Context<Agenda>| {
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
                filter: Filter::Today,
                query,
                page: 0,
                changed: Vec::new(),
                focus: cx.focus_handle(),
                scroll: ScrollHandle::new(),
                _subscriptions: [files, search],
            }
        })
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
            "The task has changed in its note. Try again.",
            "Oppgaven er endret i notatet. Prøv igjen.",
        );
        if task.path.canonicalize().as_ref().ok() != Some(&task.path) {
            self.note_problem(stale, cx);
            return;
        }
        if let (TaskAction::Complete, Some(rule)) =
            (&action, task_plan::unsupported_rule(&task.text))
        {
            self.note_problem(self.stuck_task_message(rule), cx);
            return;
        }
        // A change made on the agenda page keeps the reader there. The note
        // still opens, behind the page, so the change can be undone in it.
        let agenda = self
            .folder
            .as_ref()
            .and_then(|page| page.tool.clone())
            .filter(|tool| {
                tool.kind == folder_dashboard::ToolKind::Agenda
                    && !matches!(action, TaskAction::Jump)
            });
        // The reader stays on the page, so the note is no step in the history.
        let quiet = agenda.is_some() && !self.nav_suppress;
        if quiet {
            self.nav_suppress = true;
        }
        self.open_document(task.path.clone(), window, cx);
        if quiet {
            self.nav_suppress = false;
        }
        let doc = self
            .active_doc()
            .filter(|d| d.read(cx).path == task.path)
            .cloned();
        // A tick leaves the caret where it was. The rest goes to the task.
        let line = (!matches!(action, TaskAction::Complete)).then_some(task.line);
        // `Some(true)` when the note's text changed, `None` when it could not.
        let edited = doc.as_ref().and_then(|doc| {
            doc.update(cx, |doc, cx| {
                if doc.conflict || doc.is_canvas || doc.is_read_only() || !doc.disk_matches_loaded()
                {
                    return None;
                }
                let source = doc.editor.read(cx).value();
                let mut edited = false;
                match action {
                    TaskAction::Set(plan) => {
                        let (range, replacement) =
                            task_plan::plan_edit(&source, task.line, &task.text, plan)?;
                        if source[range.clone()] != replacement {
                            doc.replace_range(range, replacement, window, cx);
                            edited = true;
                        }
                    }
                    TaskAction::Complete | TaskAction::Jump => {
                        if !task_plan::matches_task(&source, task.line, &task.text) {
                            return None;
                        }
                        if matches!(action, TaskAction::Complete) {
                            if !doc.toggle_task(task.line, window, cx) {
                                return None;
                            }
                            edited = true;
                        }
                    }
                }
                doc.reveal_preview_line(task.line - 1, cx);
                Some(edited)
            })
        });
        if let Some(tool) = agenda {
            if edited == Some(true) {
                if let Some(agenda) = &self.agenda {
                    agenda.update(cx, |agenda, _| agenda.changed.push(task.clone()));
                }
            }
            self.open_tool_page(tool, window, cx);
        } else if let (Some(doc), Some(_)) = (doc, edited) {
            self.pending_editor_focus = Some((doc, line));
            cx.notify();
        }
        if edited.is_none() {
            self.note_problem(stale, cx);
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
            self.error = crate::dialogs::refused(DateField::wanted(self.language), cx);
            cx.notify();
            return None;
        };
        let time = self.time.read(cx).value();
        let reminder = if time.trim().is_empty() {
            None
        } else {
            let Some(time) = task_plan::parse_time(time.trim()) else {
                self.error = crate::dialogs::refused(
                    self.language.text(
                        "Use a 24-hour time (HH:MM).",
                        "Bruk 24-timers format (TT:MM).",
                    ),
                    cx,
                );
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
                form.child(crate::dialogs::refusal("plan-error", error, cx))
            })
    }
}

fn search_label(language: Language) -> &'static str {
    language.text(
        "Filter by task, note or priority…",
        "Filtrer etter oppgave, notat eller prioritet…",
    )
}

/// The heading a task sits under: late ones together, then one per day.
fn day_heading(due: Option<NaiveDate>, today: NaiveDate, language: Language) -> String {
    match due {
        None => language.text("No date", "Uten frist").into(),
        Some(day) if day < today => language.text("Overdue", "Forfalt").into(),
        Some(day) if day == today || Some(day) == today.succ_opt() => {
            crate::workspace_design::day_label(day, today, language)
        }
        Some(day) => crate::date_phrase::label(day, language == Language::Norwegian),
    }
}

/// Where a task lives, as a reader says it: `Projects / Plan`.
fn note_label(path: &Path) -> String {
    path.with_extension("")
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" / ")
}

fn same(a: &VaultTask, b: &VaultTask) -> bool {
    a.line == b.line && a.path == b.path && a.text == b.text
}

/// The agenda page. The workspace keeps it, so its scope, filter text and
/// position are as the reader left them.
pub(super) struct Agenda {
    workspace: WeakEntity<Workspace>,
    vault: Entity<Vault>,
    language: Language,
    filter: Filter,
    query: Entity<InputState>,
    page: usize,
    /// Tasks changed from this page that the index still lists as they were.
    changed: Vec<VaultTask>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _subscriptions: [Subscription; 2],
}

impl Agenda {
    fn row(
        &self,
        index: usize,
        task: &VaultTask,
        plan: Option<Plan>,
        context: String,
        today: NaiveDate,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let lang = self.language;
        let ui = Metrics::get(cx);
        let theme = cx.theme();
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
        // A rule from the Tasks plugin that this app keeps but cannot move.
        if let Some(rule) = task_plan::unsupported_rule(&task.text) {
            details.push(rule.into());
        }
        let details = details.join(" · ");
        let act = |action: Option<TaskAction>| {
            let task = task.clone();
            let workspace = self.workspace.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let workspace = workspace.clone();
                let task = task.clone();
                window.defer(cx, move |window, cx| {
                    let _ = workspace.update(cx, |ws, cx| match action {
                        Some(action) => ws.apply_task_action(&task, action, window, cx),
                        None => ws.show_plan_form(task, window, cx),
                    });
                });
            }
        };
        let complete = if plan.is_some_and(|p| p.repeat != Repeat::Once) {
            lang.text("Complete and repeat", "Fullfør og gjenta")
        } else {
            lang.text("Complete task", "Fullfør oppgave")
        };
        let late = plan.is_some_and(|p| p.due < today);
        let date = plan.map_or_else(
            || lang.text("Set date", "Sett frist").to_owned(),
            |p| crate::workspace_design::day_label(p.due, today, lang),
        );
        h_flex()
            .w_full()
            .min_h(ui.row)
            .gap(ui.gap)
            .px_2()
            .py_1p5()
            .items_center()
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .hover(|row| row.bg(theme.muted.opacity(0.45)))
            .child(
                crate::workspace_design::task_checkbox(("agenda-done", index), false, true, cx)
                    .aria_label(format!("{complete} · {title}"))
                    .on_click(act(Some(TaskAction::Complete))),
            )
            .child(
                v_flex()
                    .id(("agenda-open", index))
                    .named_action(
                        format!("{} · {title} · {details}", lang.text("Open", "Åpne")),
                        theme.ring,
                    )
                    .flex_1()
                    .min_w_0()
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .child(div().w_full().truncate().child(title.clone()))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_label()
                            .text_color(theme.muted_foreground)
                            .child(details),
                    )
                    .on_click(act(Some(TaskAction::Jump))),
            )
            .child(
                Button::new(("agenda-date", index))
                    .ghost()
                    .small()
                    .min_h(ui.target)
                    .icon(assets::IconName::Calendar)
                    .label(date.clone())
                    .when(late, |button| button.text_color(theme.danger))
                    .accessibility_label(format!(
                        "{} · {date} · {title}",
                        lang.text("Change the due date", "Endre fristen")
                    ))
                    .tooltip(lang.text("Change the due date", "Endre fristen"))
                    .on_click(act(None)),
            )
    }
}

impl Render for Agenda {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const PAGE: usize = 50;
        if let Some(workspace) = self.workspace.upgrade() {
            self.language = workspace.read(cx).settings.language;
        }
        let lang = self.language;
        let ui = Metrics::get(cx);
        let muted = cx.theme().muted_foreground;
        let scopes = [
            (Filter::Today, lang.text("Today", "I dag")),
            (Filter::Overdue, lang.text("Overdue", "Forfalt")),
            (Filter::Upcoming, lang.text("Upcoming", "Kommende")),
            (Filter::Reminders, lang.text("Reminders", "Påminnelser")),
            (Filter::All, lang.text("All", "Alle")),
        ];
        let now = Local::now().naive_local();
        let today = now.date();
        let vault = self.vault.read(cx);
        // The index has caught up once it no longer lists the line as it was.
        self.changed
            .retain(|old| vault.tasks.iter().any(|task| same(task, old)));
        let query = self.query.read(cx).value().trim().to_lowercase();
        let relative = |task: &VaultTask| {
            vault
                .root
                .as_ref()
                .and_then(|root| task.path.strip_prefix(root).ok())
                .unwrap_or(&task.path)
                .to_path_buf()
        };
        let open: Vec<&VaultTask> = vault
            .tasks
            .iter()
            .filter(|task| !self.changed.iter().any(|old| same(task, old)))
            .collect();
        let counts = scopes.map(|(scope, _)| {
            open.iter()
                .filter(|task| scope.includes(task.plan, now))
                .count()
        });
        let mut tasks: Vec<_> = open
            .iter()
            .filter_map(|task| {
                let plan = task.plan;
                if !self.filter.includes(plan, now) {
                    return None;
                }
                if !query.is_empty()
                    && !task.text.to_lowercase().contains(&query)
                    && !crate::native_path::portable(&relative(task))
                        .to_lowercase()
                        .contains(&crate::native_path::portable(Path::new(&query)))
                    && !plan.is_some_and(|p| {
                        priorities(lang).into_iter().any(|(value, name)| {
                            p.priority == value && name.to_lowercase().contains(&query)
                        })
                    })
                {
                    return None;
                }
                Some((*task, plan))
            })
            .collect();
        tasks.sort_by_key(|(_, plan)| {
            plan.map_or((NaiveDate::MAX, Priority::Normal), |p| (p.due, p.priority))
        });
        let total = tasks.len();
        self.page = self.page.min(total.saturating_sub(1) / PAGE);
        let start = self.page * PAGE;
        let mut rows = v_flex().w_full();
        let mut heading = None;
        for (index, (task, plan)) in tasks.into_iter().skip(start).take(PAGE).enumerate() {
            let group = day_heading(plan.map(|p| p.due), today, lang);
            if heading.as_ref() != Some(&group) {
                rows = rows.child(
                    div()
                        .px_2()
                        .pt(if heading.is_some() { ui.inset } else { px(0.) })
                        .pb_1()
                        .child(ui.section(group.clone(), cx)),
                );
                heading = Some(group);
            }
            rows = rows.child(self.row(index, task, plan, note_label(&relative(task)), today, cx));
        }
        let none = vault.tasks.is_empty();
        let empty = (total == 0).then(|| {
            let (icon, title, hint) = if none {
                (
                    assets::IconName::ListTodo,
                    lang.text("No open tasks", "Ingen åpne oppgaver"),
                    lang.text(
                        "Start a line with “- [ ] ” in a note and it shows up here.",
                        "Start en linje med «- [ ] » i et notat, så dukker den opp her.",
                    ),
                )
            } else if query.is_empty() && self.filter == Filter::Today {
                (
                    assets::IconName::CircleCheck,
                    lang.text("Nothing due today", "Ingen frister i dag"),
                    lang.text(
                        "Later and undated tasks are under the other scopes.",
                        "Senere oppgaver og oppgaver uten frist ligger under de andre utvalgene.",
                    ),
                )
            } else {
                (
                    assets::IconName::Search,
                    lang.text("No matching tasks", "Ingen oppgaver passer"),
                    lang.text(
                        "Try another scope, or clear the filter.",
                        "Prøv et annet utvalg, eller fjern filteret.",
                    ),
                )
            };
            empty_state(icon, title, hint, cx).when(!none, |state| {
                state.child(
                    Button::new("agenda-clear-filters")
                        .small()
                        .min_h(ui.target)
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
                            });
                            cx.notify();
                        })),
                )
            })
        });
        let pages = (total > PAGE).then(|| {
            h_flex()
                .gap(ui.gap)
                .items_center()
                .text_label()
                .text_color(muted)
                .child(
                    Button::new("agenda-previous")
                        .small()
                        .ghost()
                        .min_h(ui.target)
                        .label(lang.text("Previous", "Forrige"))
                        .disabled(start == 0)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.page = this.page.saturating_sub(1);
                            this.scroll.set_offset(point(px(0.), px(0.)));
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
                        .min_h(ui.target)
                        .label(lang.text("Next", "Neste"))
                        .disabled(start + PAGE >= total)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.page += 1;
                            this.scroll.set_offset(point(px(0.), px(0.)));
                            cx.notify();
                        })),
                )
        });
        let open_count = open.len();
        let note = match open_count {
            0 => String::new(),
            count => format!("{count} {}", lang.text("open", "åpne")),
        };
        // Wider when larger text needs it for the hint, and no wider: it has the
        // choices beside it.
        let hint = search_label(lang);
        let run = window.text_style().to_run(hint.len());
        let rem = window.rem_size();
        let line = (window.text_system()).shape_line(hint.into(), rem * 0.875, &[run], None);
        // A border and 10 px at both ends, the icon and a gap.
        let field = px(280.).max(line.width + rem * 1.375 + px(22.));
        let column = ui
            .list_column()
            .child(ui.page_title(
                assets::IconName::ListTodo,
                lang.text("Tasks", "Oppgaver"),
                note,
                cx,
            ))
            .child(div().text_label().text_color(muted).child(lang.text(
                "Open tasks from every note. Tick one to complete it, or change its date. The change is made in the note, which opens in a tab so you can undo it there.",
                "Åpne oppgaver fra alle notater. Kryss av for å fullføre, eller endre fristen. Endringen gjøres i notatet, som åpnes i en fane slik at du kan angre den der.",
            )))
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap(ui.gap)
                    .items_center()
                    .child(h_flex().flex_wrap().gap_1().children(
                        scopes.into_iter().zip(counts).enumerate().map(
                            |(index, ((scope, label), count))| {
                                Button::new(("agenda-filter", index))
                                    .small()
                                    .ghost()
                                    .label(label)
                                    .accessibility_label(format!("{label} · {count}"))
                                    .child(
                                        div()
                                            .text_caption()
                                            .text_color(muted)
                                            .child(count.to_string()),
                                    )
                                    .map(|b| ui.choice(b, scope == self.filter, cx))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.filter = scope;
                                        this.page = 0;
                                        cx.notify();
                                    }))
                            },
                        ),
                    ))
                    .child(div().flex_1())
                    .child(
                        div()
                            .debug_selector(|| "agenda-search".into())
                            .w(field)
                            .max_w_full()
                            .child(
                                Input::new(&self.query)
                                    .small()
                                    .cleanable(true)
                                    .prefix(
                                        Icon::new(assets::IconName::Search)
                                            .size_3p5()
                                            .text_color(muted),
                                    )
                                    .aria_label(hint),
                            ),
                    ),
            )
            .when(total > 0, |column| column.child(rows))
            .children(empty)
            .children(pages);
        v_flex()
            .id("agenda")
            // It has the keyboard until Tab, and tells where that is.
            .role(Role::Group)
            .aria_label(lang.text("Tasks", "Oppgaver"))
            .size_full()
            .tab_group()
            .track_focus(&self.focus)
            .child(
                div()
                    .id("agenda-page")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(v_flex().w_full().items_center().child(column)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{day_heading, note_label};
    use crate::settings::Language;
    use chrono::NaiveDate;
    use std::path::Path;

    #[test]
    fn the_agenda_groups_late_tasks_and_names_the_days() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let today = day(18);
        let en = Language::English;
        assert_eq!(day_heading(Some(day(3)), today, en), "Overdue");
        assert_eq!(day_heading(Some(day(17)), today, en), "Overdue");
        assert_eq!(day_heading(Some(today), today, en), "Today");
        assert_eq!(day_heading(Some(day(19)), today, en), "Tomorrow");
        assert_eq!(
            day_heading(Some(day(21)), today, en),
            "Monday 21 December 2026"
        );
        assert_eq!(day_heading(None, today, en), "No date");
        let nb = Language::Norwegian;
        assert_eq!(day_heading(Some(day(19)), today, nb), "I morgen");
        assert_eq!(
            day_heading(Some(day(21)), today, nb),
            "mandag 21. desember 2026"
        );
        assert_eq!(day_heading(None, today, nb), "Uten frist");
    }

    #[test]
    fn a_task_names_its_note_without_the_file_ending() {
        assert_eq!(note_label(Path::new("Projects/Plan.md")), "Projects / Plan");
        assert_eq!(note_label(Path::new("Today.md")), "Today");
    }
}
