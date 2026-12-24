use super::*;
use crate::agent::{self, AgentProcess, PlanEntry, TranscriptItem, UpdateState};
use crate::extensions::{self, Agent};
use gpui_kit::assets;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{self, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon, Sizable};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone)]
struct AgentChoice {
    manifest_id: Option<String>,
    agent: Agent,
}

impl AgentChoice {
    fn same_agent(&self, other: &AgentChoice) -> bool {
        self.agent.id == other.agent.id && self.manifest_id == other.manifest_id
    }

    // Every built-in preset launches its agent binary directly, so it is
    // installed when that binary resolves on the agent PATH: Vibe needs
    // `vibe-acp`, Codex `codex-acp` (not `codex`), Claude `claude-agent-acp`
    // (not `claude`), and OpenCode and Grok `opencode`. Grok's xAI access is
    // checked later through the session's `xai/` models. A custom agent is
    // installed when its `program` resolves.
    fn is_installed(&self, search_path: &std::ffi::OsStr) -> bool {
        if self.manifest_id.is_some() {
            agent::resolve_program(&self.agent.program, search_path).is_some()
        } else {
            agent::preset_installed(&self.agent.program, search_path)
        }
    }
}

#[derive(Default)]
struct AgentDiscovery {
    installed: Vec<AgentChoice>,
    missing: Vec<AgentChoice>,
    errors: Vec<String>,
}

fn switch_draft(
    drafts: &mut HashMap<Option<PathBuf>, String>,
    previous: Option<PathBuf>,
    next: Option<PathBuf>,
    draft: String,
) -> String {
    if !draft.is_empty() {
        drafts.insert(previous, draft);
    }
    drafts.remove(&next).unwrap_or_default()
}

fn excerpt_insertion(lead: &str, excerpt: &str, draft: &str, cursor: usize) -> String {
    let quote = excerpt.replace('\n', "\n> ");
    if draft.trim().is_empty() {
        return format!("{lead}\n\n> {quote}\n\n");
    }
    let prefix = &draft[..cursor];
    let gap = if prefix.is_empty() || prefix.ends_with("\n\n") {
        ""
    } else if prefix.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    format!("{gap}> {quote}\n\n")
}

fn context_label(root: Option<&Path>, path: &Path) -> String {
    root.and_then(|root| path.strip_prefix(root).ok())
        .filter(|relative| !relative.as_os_str().is_empty())
        .or_else(|| path.file_name().map(Path::new))
        .unwrap_or(path)
        .display()
        .to_string()
}

fn normalize_context_path(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn merge_active_context(
    context: &mut Vec<PathBuf>,
    previous: Option<&Path>,
    next: Option<&Path>,
    explicit: &HashSet<PathBuf>,
    dismissed: &HashSet<PathBuf>,
) {
    if let Some(previous) = previous {
        if !explicit.contains(previous) {
            context.retain(|path| path != previous);
        }
    }
    if let Some(next) = next {
        if !dismissed.contains(next) && !context.iter().any(|path| path == next) {
            context.insert(0, next.to_path_buf());
        }
    }
}

fn review_notice(language: crate::settings::Language) -> &'static str {
    language.text(
        "You review writes requested through ACP. The agent and its tools can also change files directly.",
        "Du godkjenner filendringer via ACP. Agenten og verktøyene kan også endre filer direkte."
    )
}

fn markdown_style(cx: &App) -> gpui_kit::base::TextViewStyle {
    let theme = cx.theme();
    gpui_kit::base::TextViewStyle::default()
        .with_foreground(theme.foreground)
        .with_muted_foreground(theme.muted_foreground)
        .with_link(theme.link)
        .with_selection(theme.selection)
        .with_code_background(theme.muted)
        .with_inline_code(gpui_kit::HighlightStyle {
            background_color: Some(theme.muted),
            ..Default::default()
        })
        .with_border(theme.border)
        .with_dark(theme.is_dark())
}

fn setup_help_text(choice: &AgentChoice, language: crate::settings::Language) -> String {
    if let Some(help) = extensions::builtin_setup_help(&choice.agent.id) {
        return help.text(language).to_string();
    }
    language
        .text(
            "Custom agents must be installed separately. Set `program` to an executable name on the app PATH or an absolute executable path; Rísta does not install or authenticate tools.",
            "Egendefinerte agenter må installeres separat. Sett `program` til et program i appens PATH eller en absolutt filbane; Rísta installerer ikke verktøy eller logger inn.",
        )
        .to_string()
}

#[derive(Clone)]
struct PermissionOption {
    id: String,
    name: String,
    kind: String,
}

struct PendingPermission {
    id: Value,
    title: String,
    options: Vec<PermissionOption>,
}

struct PendingWrite {
    id: Value,
    path: PathBuf,
    before: String,
    after: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AgentStatus {
    Idle,
    Connecting,
    Ready,
    Working,
    Stopping,
    Error,
}

impl AgentStatus {
    // A prompt can finish before the last permission or file request is answered.
    fn after_reply(self, prompt: Option<u64>, permissions: usize, writes: usize) -> Self {
        if self == Self::Working && prompt.is_none() && permissions == 0 && writes == 0 {
            Self::Ready
        } else {
            self
        }
    }

    fn label(self, language: Language, permissions: usize, writes: usize) -> &'static str {
        match self {
            Self::Idle => language.text("Not connected", "Ikke tilkoblet"),
            Self::Connecting => language.text("Connecting…", "Kobler til…"),
            Self::Ready => language.text("Ready", "Klar"),
            Self::Working if permissions > 0 => language.text("Review request", "Se forespørsel"),
            Self::Working if writes > 1 => language.text("Review changes", "Se endringer"),
            Self::Working if writes == 1 => language.text("Review change", "Se endring"),
            Self::Working => language.text("Working…", "Arbeider…"),
            Self::Stopping => language.text("Stopping…", "Stopper…"),
            Self::Error => language.text("Error", "Feil"),
        }
    }
}

pub(super) struct AgentPanel {
    workspace: WeakEntity<Workspace>,
    composer: Entity<TextareaState>,
    /// Unsent text stays in this window, keyed by its vault. Never persist it.
    drafts: HashMap<Option<PathBuf>, String>,
    _composer_sub: Subscription,
    focus_handle: FocusHandle,
    selected: Option<AgentChoice>,
    picker_open: bool,
    /// The message `refresh_agents` set for a missing selected agent.
    missing_notice: Option<String>,
    discovery: Option<AgentDiscovery>,
    model_selection: agent::ModelSelection,
    model_selector_open: bool,
    model_error: Option<String>,
    context: Vec<PathBuf>,
    explicit_context: HashSet<PathBuf>,
    dismissed_context: HashSet<PathBuf>,
    active_context: Option<PathBuf>,
    conversation_root: Option<PathBuf>,
    process: Option<Arc<AgentProcess>>,
    session_id: Option<String>,
    initialize_id: Option<u64>,
    session_id_request: Option<u64>,
    prompt_id: Option<u64>,
    stopping: bool,
    status: AgentStatus,
    error: Option<String>,
    /// Raw stderr or protocol text behind the short `error` line.
    error_details: Option<String>,
    details_open: bool,
    /// Writes accepted since the last prompt; undone together.
    applied: Vec<agent::AppliedChange>,
    review_notice: Option<String>,
    update: UpdateState,
    pending_permissions: Vec<PendingPermission>,
    pending_writes: Vec<PendingWrite>,
    expanded_tools: HashSet<String>,
    expanded_thoughts: HashSet<usize>,
    transcript_scroll: ScrollHandle,
    /// The agent shown in Agent setup, for as long as that dialog is open.
    setup: RefCell<std::rc::Weak<std::cell::Cell<usize>>>,
}

impl AgentPanel {
    pub(super) fn new(
        workspace: WeakEntity<Workspace>,
        language: crate::settings::Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 7)
                .submit_on_enter(true)
                .placeholder(language.text("Ask the agent…", "Spør agenten…"))
        });
        let composer_sub = cx.subscribe(&composer, |_, _, _: &input::InputEvent, cx| {
            cx.notify();
        });
        Self {
            workspace,
            composer,
            drafts: HashMap::new(),
            _composer_sub: composer_sub,
            focus_handle: cx.focus_handle(),
            selected: None,
            picker_open: false,
            missing_notice: None,
            discovery: None,
            model_selection: agent::ModelSelection::default(),
            model_selector_open: false,
            model_error: None,
            context: Vec::new(),
            explicit_context: HashSet::new(),
            dismissed_context: HashSet::new(),
            active_context: None,
            conversation_root: None,
            process: None,
            session_id: None,
            initialize_id: None,
            session_id_request: None,
            prompt_id: None,
            stopping: false,
            status: AgentStatus::Idle,
            error: None,
            error_details: None,
            details_open: false,
            applied: Vec::new(),
            review_notice: None,
            update: UpdateState::default(),
            pending_permissions: Vec::new(),
            pending_writes: Vec::new(),
            expanded_tools: HashSet::new(),
            expanded_thoughts: HashSet::new(),
            transcript_scroll: ScrollHandle::new(),
            setup: Default::default(),
        }
    }

    fn language(&self, cx: &App) -> crate::settings::Language {
        self.workspace
            .upgrade()
            .map(|workspace| workspace.read(cx).settings.language)
            .unwrap_or_default()
    }

    fn tr(&self, cx: &App, en: &'static str, nb: &'static str) -> &'static str {
        self.language(cx).text(en, nb)
    }

    fn allowed_models(&self) -> Vec<agent::ModelChoice> {
        let xai_only = self
            .selected
            .as_ref()
            .is_some_and(|choice| extensions::is_grok_agent(&choice.agent.id));
        agent::allowed_model_choices(&self.model_selection.state, xai_only)
    }

    fn can_prompt(&self, prompt: &str) -> bool {
        let is_grok = self
            .selected
            .as_ref()
            .is_some_and(|choice| extensions::is_grok_agent(&choice.agent.id));
        let has_usable_model = agent::has_usable_model(&self.model_selection.state, is_grok);
        agent::can_prompt(
            self.status == AgentStatus::Ready,
            self.process.is_some(),
            self.session_id.is_some(),
            self.stopping,
            self.model_selection.pending.is_some(),
            has_usable_model,
            prompt,
        )
    }

    fn transcript_at_bottom(&self) -> bool {
        let max = self.transcript_scroll.max_offset().y;
        max + self.transcript_scroll.offset().y <= px(24.)
    }

    fn show_composer(&self, cx: &App) -> bool {
        self.selected.is_some()
            || !self.composer.read(cx).value().is_empty()
            || !self.explicit_context.is_empty()
    }

    fn needs_setup(&self, cx: &App) -> bool {
        self.selected.is_none()
            && self.process.is_none()
            && self
                .discovery
                .as_ref()
                .is_some_and(|d| d.installed.is_empty())
            && self.update.transcript.is_empty()
            && self.pending_permissions.is_empty()
            && self.pending_writes.is_empty()
            && self.error.is_none()
            && self.explicit_context.is_empty()
            && self.composer.read(cx).value().is_empty()
    }

    pub(super) fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Discovery reads the Workspace. Wait until its opening update finishes.
        let panel = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            let _ = panel.update(cx, |panel, cx| {
                panel.refresh_agents(cx);
                if !panel.show_composer(cx) {
                    panel.focus_handle.focus(window, cx);
                } else {
                    panel
                        .composer
                        .update(cx, |composer, cx| composer.focus(window, cx));
                }
                cx.notify();
            });
        });
    }

    pub(super) fn prefill_prompt(
        &mut self,
        lead: &str,
        excerpt: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composer.update(cx, |composer, cx| {
            // Keep an existing draft and make inserting the excerpt undoable.
            let prompt = excerpt_insertion(lead, excerpt, &composer.value(), composer.cursor());
            composer.insert(prompt, window, cx);
            composer.focus(window, cx);
        });
        self.focus_composer(window, cx);
        cx.notify();
    }

    pub(super) fn sync_active_path(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        let next = path.map(|path| normalize_context_path(&path));
        if self.active_context == next {
            return;
        }
        merge_active_context(
            &mut self.context,
            self.active_context.as_deref(),
            next.as_deref(),
            &self.explicit_context,
            &self.dismissed_context,
        );
        self.active_context = next;
        cx.notify();
    }

    pub(super) fn add_context(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let path = normalize_context_path(&path);
        if self.is_vault_path(&path, cx) {
            self.dismissed_context.remove(&path);
            self.explicit_context.insert(path.clone());
            if !self.context.contains(&path) {
                self.context.push(path);
                cx.notify();
            }
        }
    }

    fn remove_context(&mut self, index: usize) {
        if index >= self.context.len() {
            return;
        }
        let path = self.context.remove(index);
        self.explicit_context.remove(&path);
        if self.active_context.as_ref() == Some(&path) {
            self.dismissed_context.insert(path);
        }
    }

    pub(super) fn vault_changed(
        &mut self,
        previous: Option<PathBuf>,
        next: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.disconnect(cx);
        let draft = self.composer.read(cx).value().to_string();
        let restored = switch_draft(&mut self.drafts, previous, next, draft);
        self.composer
            .update(cx, |input, cx| input.set_value(restored, window, cx));
        self.conversation_root = None;
        self.update = UpdateState::default();
        self.expanded_tools.clear();
        self.expanded_thoughts.clear();
        self.missing_notice = None;
        self.error_details = None;
        self.details_open = false;
        self.applied.clear();
        self.review_notice = None;
        self.context.clear();
        self.explicit_context.clear();
        self.dismissed_context.clear();
        self.active_context = None;
        self.selected = None;
        self.discovery = None;
        self.model_selection.reset();
        self.model_selector_open = false;
        self.model_error = None;
        cx.notify();
    }

    fn is_vault_path(&self, path: &Path, cx: &App) -> bool {
        self.workspace
            .upgrade()
            .and_then(|workspace| workspace.read(cx).vault.read(cx).root.clone())
            .is_some_and(|root| agent::guard_vault_path(&root, path).is_ok())
    }

    /// Reloads agent manifests and sorts agents into installed and missing.
    /// Detection uses stat calls only, so it can run each time the panel or
    /// picker opens. A selected agent that is gone is marked unavailable.
    fn refresh_agents(&mut self, cx: &App) {
        let root = self
            .workspace
            .upgrade()
            .and_then(|workspace| workspace.read(cx).vault.read(cx).root.clone());
        let registry = extensions::Registry::load(&extensions::user_dir(), root.as_deref());
        let search_path = agent::agent_search_path();
        let mut discovery = AgentDiscovery {
            errors: registry
                .errors
                .iter()
                .map(|error| error.text(self.language(cx)))
                .collect(),
            ..Default::default()
        };
        for (manifest_id, agent) in extensions::registered_agents(registry.plugins) {
            let choice = AgentChoice { manifest_id, agent };
            if choice.is_installed(&search_path) {
                discovery.installed.push(choice);
            } else {
                discovery.missing.push(choice);
            }
        }
        self.discovery = Some(discovery);
        if let Some(choice) = self
            .selected
            .as_ref()
            .filter(|_| self.selected_unavailable())
        {
            let name = choice.agent.name.text(self.language(cx)).to_string();
            let notice = format!(
                "{name} {}",
                self.tr(
                    cx,
                    "is not installed. Choose another agent, or open Setup for install steps.",
                    "er ikke installert. Velg en annen agent, eller åpne Oppsett for installasjonstrinn.",
                )
            );
            self.status = AgentStatus::Error;
            self.error = Some(notice.clone());
            self.missing_notice = Some(notice);
            self.picker_open = true;
        } else {
            clear_missing_notice(
                &mut self.missing_notice,
                &mut self.status,
                &mut self.error,
                &mut self.picker_open,
            );
        }
    }

    fn selected_unavailable(&self) -> bool {
        self.process.is_none()
            && self.selected.as_ref().is_some_and(|selected| {
                self.discovery.as_ref().is_some_and(|discovery| {
                    !discovery
                        .installed
                        .iter()
                        .any(|choice| choice.same_agent(selected))
                })
            })
    }

    fn extensions_button(&self, cx: &Context<Self>) -> Button {
        let dir = self
            .workspace
            .upgrade()
            .and_then(|workspace| workspace.read(cx).vault.read(cx).root.clone())
            .map(|root| root.join(".rista/plugins"))
            .unwrap_or_else(extensions::user_dir);
        Button::new("agent-open-extensions")
            .ghost()
            .small()
            .self_start()
            .icon(assets::IconName::FolderOpen)
            .label(self.tr(cx, "Open extensions folder", "Åpne utvidelsesmappen"))
            .on_click(move |_, _, cx| {
                if std::fs::create_dir_all(&dir).is_ok() {
                    cx.reveal_path(crate::native_path::desktop(&dir));
                }
            })
    }

    fn show_setup(&self, choices: &[AgentChoice], window: &mut Window, cx: &mut Context<Self>) {
        // The button in Settings stays in reach while the dialog is open here.
        if self.setup.borrow().upgrade().is_some() {
            return;
        }
        let selected = Rc::new(std::cell::Cell::new(
            self.selected
                .as_ref()
                .and_then(|current| choices.iter().position(|choice| choice.same_agent(current)))
                .unwrap_or(0),
        ));
        self.setup.replace(Rc::downgrade(&selected));
        let language = self.language(cx);
        let choices = choices
            .iter()
            .map(|choice| {
                (
                    choice.agent.name.text(language).to_string(),
                    setup_help_text(choice, language),
                )
            })
            .collect::<Vec<_>>();
        window.open_dialog(cx, move |dialog, _, cx| {
            let ui = Metrics::get(cx);
            let index = selected.get();
            let mut body = v_flex().w_full().gap_3();
            if choices.len() > 1 {
                body = body.child(h_flex().w_full().flex_wrap().gap_1().children(
                    choices.iter().enumerate().map(|(ix, (name, _))| {
                        let selected = selected.clone();
                        ui.choice(
                            Button::new(("setup-provider", ix))
                                .ghost()
                                .small()
                                .max_w_full()
                                .label(name.clone()),
                            index == ix,
                            cx,
                        )
                        .on_click(move |_, window, _| {
                            selected.set(ix);
                            window.refresh();
                        })
                    }),
                ));
            }
            if let Some((name, text)) = choices.get(index) {
                body = body
                    .when(choices.len() == 1, |body| {
                        body.child(div().text_label().font_semibold().child(name.clone()))
                    })
                    .child(
                        gpui_kit::base::TextView::markdown(("agent-help", index), text.clone())
                            .style(markdown_style(cx))
                            .text_label()
                            .selectable(true),
                    );
            }
            dialog
                .named_dialog(language.text("Agent setup", "Agentoppsett"), DialogSize::Medium, language, cx)
                .child(body.max_h(px(360.)).overflow_y_scrollbar())
                .child(div().text_caption().text_color(cx.theme().muted_foreground).child(language.text(
                    "Sign in with the tool itself. Rísta does not store your credentials.",
                    "Logg inn i selve verktøyet. Rísta lagrer ikke påloggingsopplysningene dine.",
                )))
        });
    }

    fn show_missing_setup(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(discovery) = &self.discovery {
            let choices = if discovery.missing.is_empty() {
                &discovery.installed
            } else {
                &discovery.missing
            };
            self.show_setup(choices, window, cx);
        }
    }

    fn confirm_launch(
        &mut self,
        choice: AgentChoice,
        root: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = self.language(cx);
        let name = choice.agent.name.text(language).to_string();
        let command = crate::dialogs::command_line(
            std::iter::once(choice.agent.program.as_str())
                .chain(choice.agent.args.iter().map(String::as_str)),
        );
        let view = cx.entity();
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let view = view.clone();
            let choice = choice.clone();
            let root = root.clone();
            dialog
                .question(
                    match language {
                        Language::English => format!("Start {name}?"),
                        Language::Norwegian => format!("Starte {name}?"),
                    },
                    language.text("Start agent", "Start agenten"),
                    ButtonVariant::Primary,
                    language,
                    cx,
                )
                .description(format!(
                    "{} {}",
                    language.text(
                        "It can read and change files and use the network, just like you can.",
                        "Den kan lese og endre filer og bruke nettverket, akkurat som deg.",
                    ),
                    review_notice(language)
                ))
                .child(crate::dialogs::facts(
                    [
                        (language.text("Command", "Kommando"), command.clone()),
                        (
                            language.text("Starts in", "Starter i"),
                            crate::dialogs::home_path(&root),
                        ),
                    ],
                    cx,
                ))
                .on_ok(move |_, window, cx| {
                    window.close_dialog(cx);
                    view.update(cx, |panel, cx| {
                        if !matches!(panel.status, AgentStatus::Working | AgentStatus::Stopping) {
                            panel.start(choice.clone(), root.clone(), window, cx)
                        }
                    });
                    false
                })
        });
    }

    fn start(
        &mut self,
        choice: AgentChoice,
        root: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.status, AgentStatus::Working | AgentStatus::Stopping) {
            return;
        }
        self.disconnect(cx);
        self.selected = Some(choice.clone());
        self.picker_open = false;
        self.expanded_tools.clear();
        self.expanded_thoughts.clear();
        self.model_selection.reset();
        self.model_selector_open = false;
        self.model_error = None;
        self.conversation_root = Some(root.clone());
        self.session_id = None;
        self.stopping = false;
        self.update = UpdateState::default();
        self.pending_permissions.clear();
        self.pending_writes.clear();
        self.applied.clear();
        self.review_notice = None;
        self.error = None;
        self.status = AgentStatus::Connecting;
        let process = match AgentProcess::spawn(&choice.agent.program, &choice.agent.args, &root) {
            Ok(process) => process,
            Err(error) => {
                let detail = extensions::launch_error_text(
                    &choice.agent.id,
                    &choice.agent.program,
                    error.kind(),
                    &error.to_string(),
                    self.language(cx),
                    choice.manifest_id.is_some(),
                );
                self.set_process_error(detail, cx);
                return;
            }
        };
        let id = process.next_id();
        self.initialize_id = Some(id);
        if let Err(error) = process.send(agent::rpc_request(
            id,
            "initialize",
            agent::initialize_params(),
        )) {
            self.set_process_error(error, cx);
            process.stop();
            return;
        }
        self.process = Some(process.clone());
        self.composer
            .update(cx, |input, cx| input.focus(window, cx));
        let entity = cx.entity().downgrade();
        cx.spawn(async move |_, cx| loop {
            smol::Timer::after(Duration::from_millis(16)).await;
            let keep_polling = entity
                .update(&mut *cx, |panel, cx| panel.poll(&process, cx))
                .unwrap_or(false);
            if !keep_polling {
                break;
            }
        })
        .detach();
        cx.notify();
    }

    fn poll(&mut self, process: &Arc<AgentProcess>, cx: &mut Context<Self>) -> bool {
        if !self
            .process
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, process))
        {
            return false;
        }
        // Drain everything the agent has sent, but yield before a flood can
        // stall a frame; the rest is picked up on the next tick.
        let follow = self.transcript_at_bottom();
        let deadline = Instant::now() + Duration::from_millis(8);
        let mut received = false;
        while Instant::now() < deadline {
            match process.try_recv() {
                Ok(Some(message)) => {
                    received = true;
                    self.handle_message(message, cx);
                }
                Ok(None) => break,
                Err(error) => {
                    let connecting = self.status == AgentStatus::Connecting;
                    self.set_failure(connecting, error, cx);
                    self.detach_process();
                    let process = process.clone();
                    std::thread::spawn(move || process.stop());
                    return false;
                }
            }
        }
        if received && follow {
            self.transcript_scroll.scroll_to_bottom();
        }
        match process.try_wait() {
            Ok(Some(status)) => {
                if self.stopping {
                    self.finish_stop(cx);
                } else if self.status != AgentStatus::Idle && self.status != AgentStatus::Error {
                    let text = self.tr(cx, "Agent exited with", "Agenten avsluttet med");
                    self.set_failure(false, format!("{text} {status}"), cx);
                }
                self.detach_process();
                cx.notify();
                false
            }
            Err(error) => {
                self.set_process_error(error.to_string(), cx);
                self.detach_process();
                let process = process.clone();
                std::thread::spawn(move || process.stop());
                false
            }
            Ok(None) => true,
        }
    }

    fn handle_message(&mut self, message: Value, cx: &mut Context<Self>) {
        if let Some(method) = message.get("method").and_then(Value::as_str) {
            if method == "session/update" {
                let Some(params) = message.get("params") else {
                    return;
                };
                let Some(update) =
                    agent::session_update(params, self.session_id.as_deref().unwrap_or_default())
                else {
                    return;
                };
                if let Some(options) = agent::config_options_update(update) {
                    self.model_selection.state =
                        agent::model_state_from_session(&json!({"configOptions": options}));
                    self.model_error = None;
                }
                agent::reduce_update(&mut self.update, update);
                cx.notify();
                return;
            }
            let Some(id) = message.get("id").cloned() else {
                return;
            };
            self.handle_request(
                &id,
                method,
                message.get("params").unwrap_or(&Value::Null),
                cx,
            );
            return;
        }

        let Some(id) = message.get("id").and_then(Value::as_u64) else {
            return;
        };
        if self.initialize_id == Some(id) {
            self.initialize_id = None;
            if let Some(error) = message.get("error") {
                self.set_protocol_error(error, true, cx);
                return;
            }
            let version = message
                .get("result")
                .and_then(|result| result.get("protocolVersion"))
                .and_then(Value::as_u64);
            if version != Some(1) {
                self.set_failure(
                    true,
                    self.tr(
                        cx,
                        "The agent does not support ACP protocol version 1.",
                        "Agenten støtter ikke ACP-protokollversjon 1.",
                    )
                    .to_string(),
                    cx,
                );
                if let Some(process) = self.process.clone() {
                    std::thread::spawn(move || process.stop());
                }
                return;
            }
            self.create_session(cx);
        } else if let Some(pending) = self
            .model_selection
            .pending
            .clone()
            .filter(|pending| pending.request_id == id)
        {
            if let Some(error) = message.get("error") {
                self.model_selection.fail(id);
                let unknown_error = self.tr(cx, "Unknown model error", "Ukjent modellfeil");
                let detail = error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| error.as_str().unwrap_or(unknown_error));
                self.model_error = Some(format!(
                    "{}: {detail}",
                    self.tr(cx, "Could not change model", "Kunne ikke endre modell")
                ));
            } else {
                let confirmed_by_update = self.model_selection.state.selected.as_deref()
                    == Some(pending.requested_model_id.as_str());
                let result = message.get("result").unwrap_or(&Value::Null);
                if pending.config_id.is_some() {
                    if let Some(options) = result.get("configOptions").and_then(Value::as_array) {
                        self.model_selection.state =
                            agent::model_state_from_session(&json!({"configOptions": options}));
                    }
                }
                let selected = if let Some(config_id) = pending.config_id.as_deref() {
                    agent::config_result_model_value(result, config_id)
                } else {
                    Some(pending.requested_model_id)
                };
                let missing_confirmation = selected.is_none() && !confirmed_by_update;
                self.model_selection.complete(id, selected);
                self.model_error = if missing_confirmation {
                    Some(
                        self.tr(
                            cx,
                            "The agent did not confirm the selected model.",
                            "Agenten bekreftet ikke den valgte modellen.",
                        )
                        .to_string(),
                    )
                } else {
                    None
                };
            }
            cx.notify();
        } else if self.session_id_request == Some(id) {
            self.session_id_request = None;
            if let Some(error) = message.get("error") {
                self.set_protocol_error(error, true, cx);
                return;
            }
            let result = message.get("result").unwrap_or(&Value::Null);
            self.model_selection.state = agent::model_state_from_session(result);
            self.model_error = None;
            self.session_id = result
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if self.session_id.is_some() {
                self.status = AgentStatus::Ready;
                self.error = None;
                cx.notify();
            } else {
                self.set_error(
                    self.tr(
                        cx,
                        "The agent did not return a session ID.",
                        "Agenten returnerte ingen økt-ID.",
                    )
                    .to_string(),
                    cx,
                );
            }
        } else if self.prompt_id == Some(id) {
            self.prompt_id = None;
            if self.stopping {
                self.finish_cancel(cx);
            } else if let Some(error) = message.get("error") {
                self.set_protocol_error(error, false, cx);
            } else {
                self.finish_reply(cx);
            }
        }
    }

    fn create_session(&mut self, cx: &mut Context<Self>) {
        let (Some(process), Some(root)) = (&self.process, &self.conversation_root) else {
            return;
        };
        let id = process.next_id();
        self.session_id_request = Some(id);
        if let Err(error) = process.send(agent::rpc_request(
            id,
            "session/new",
            agent::session_new_params(root),
        )) {
            self.set_process_error(error, cx);
        }
    }

    fn handle_request(&mut self, id: &Value, method: &str, params: &Value, cx: &mut Context<Self>) {
        match method {
            "session/request_permission" => {
                if self.stopping {
                    self.respond_result(id, json!({"outcome":{"outcome":"cancelled"}}));
                    return;
                }
                let options = params
                    .get("options")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|option| {
                        Some(PermissionOption {
                            id: option.get("optionId")?.as_str()?.to_string(),
                            name: option.get("name")?.as_str()?.to_string(),
                            kind: option.get("kind")?.as_str()?.to_string(),
                        })
                    })
                    .collect::<Vec<_>>();
                if options.is_empty() {
                    self.respond_result(id, json!({"outcome":{"outcome":"cancelled"}}));
                    return;
                }
                let title = params
                    .get("toolCall")
                    .and_then(|tool| tool.get("title"))
                    .and_then(Value::as_str)
                    .or_else(|| {
                        let id = params
                            .get("toolCall")
                            .and_then(|tool| tool.get("toolCallId"))
                            .and_then(Value::as_str)?;
                        Some(
                            self.update
                                .tools
                                .iter()
                                .find(|tool| tool.id == id && !tool.title.is_empty())
                                .map_or(id, |tool| tool.title.as_str()),
                        )
                    })
                    .unwrap_or(self.tr(
                        cx,
                        "Agent requests permission",
                        "Agenten ber om tillatelse",
                    ))
                    .to_string();
                self.pending_permissions.push(PendingPermission {
                    id: id.clone(),
                    title,
                    options,
                });
                self.status = AgentStatus::Working;
                cx.notify();
            }
            "fs/read_text_file" => {
                let Some(path) = params
                    .get("path")
                    .and_then(Value::as_str)
                    .map(PathBuf::from)
                else {
                    self.respond_error(id, -32602, "Missing file path");
                    return;
                };
                let start = params
                    .get("line")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize);
                let limit = params
                    .get("limit")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize);
                match self.read_file(&path, start, limit, cx) {
                    Ok(content) => self.respond_result(id, json!({"content":content})),
                    Err(error) => self.respond_error(id, -32000, &error),
                }
            }
            "fs/write_text_file" => {
                if self.stopping {
                    self.respond_error(id, -32800, "Request cancelled");
                    return;
                }
                let Some(path) = params
                    .get("path")
                    .and_then(Value::as_str)
                    .map(PathBuf::from)
                else {
                    self.respond_error(id, -32602, "Missing file path");
                    return;
                };
                let Some(content) = params.get("content").and_then(Value::as_str) else {
                    self.respond_error(id, -32602, "Missing file content");
                    return;
                };
                match self.propose_write(id.clone(), path, content.to_string(), cx) {
                    Ok(()) => cx.notify(),
                    Err(error) => self.respond_error(id, -32000, &error),
                }
            }
            _ => self.respond_error(id, -32601, "Method not found"),
        }
    }

    fn read_file(
        &self,
        path: &Path,
        line: Option<usize>,
        limit: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        let workspace = self.workspace.upgrade().ok_or("Workspace is unavailable")?;
        workspace.update(cx, |workspace, cx| {
            let root = workspace
                .vault
                .read(cx)
                .root
                .clone()
                .ok_or_else(|| "No vault is open".to_string())?;
            let guarded =
                agent::guard_vault_path(&root, path).map_err(|error| error.to_string())?;
            let open_buffers = workspace
                .docs
                .iter()
                .map(|doc| {
                    let doc = doc.entity.read(cx);
                    let path = doc.path.canonicalize().unwrap_or_else(|_| doc.path.clone());
                    (path, doc.editor.read(cx).value().to_string())
                })
                .collect();
            agent::read_text_file(&root, &guarded, line, limit, &open_buffers)
                .map_err(|error| error.to_string())
        })
    }

    fn propose_write(
        &mut self,
        id: Value,
        path: PathBuf,
        content: String,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let workspace = self.workspace.upgrade().ok_or("Workspace is unavailable")?;
        let (root, guarded, before) = workspace.update(cx, |workspace, cx| {
            let root = workspace
                .vault
                .read(cx)
                .root
                .clone()
                .ok_or_else(|| "No vault is open".to_string())?;
            let guarded =
                agent::guard_vault_path(&root, &path).map_err(|error| error.to_string())?;
            let open = workspace.docs.iter().find_map(|doc| {
                let doc = doc.entity.read(cx);
                let current = doc.path.canonicalize().unwrap_or_else(|_| doc.path.clone());
                (current == guarded).then(|| doc.editor.read(cx).value().to_string())
            });
            let before = match open {
                Some(content) => content,
                None => match std::fs::read_to_string(&guarded) {
                    Ok(content) => content,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
                    Err(error) => return Err(error.to_string()),
                },
            };
            Ok::<_, String>((root, guarded, before))
        })?;
        if !guarded.starts_with(&root) {
            return Err("File path is outside the vault".into());
        }
        self.pending_writes.push(PendingWrite {
            id,
            path: guarded,
            before,
            after: content,
        });
        self.status = AgentStatus::Working;
        Ok(())
    }

    fn respond_result(&self, id: &Value, result: Value) {
        if let Some(process) = &self.process {
            let _ = process.send(agent::rpc_result(id.clone(), result));
        }
    }

    fn respond_error(&self, id: &Value, code: i64, message: &str) {
        if let Some(process) = &self.process {
            let _ = process.send(agent::rpc_error(id.clone(), code, message));
        }
    }

    fn set_protocol_error(&mut self, error: &Value, handshake: bool, cx: &mut Context<Self>) {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or(self.tr(cx, "Agent setup failed", "Agentoppsettet mislyktes"))
            .to_string();
        self.set_failure(handshake, message, cx);
    }

    /// Shows one short line with the fix for a known failure and keeps the
    /// raw message and stderr tail behind "Details". Unknown failures keep
    /// the raw text as the line.
    fn set_failure(&mut self, handshake: bool, raw: String, cx: &mut Context<Self>) {
        let tail = self
            .process
            .as_ref()
            .map(|process| process.stderr_tail())
            .unwrap_or_default();
        let connecting = self.status == AgentStatus::Connecting;
        let hints = format!("{raw}\n{tail}");
        match agent::classify_failure(connecting, handshake, &hints) {
            Some(kind) => {
                let details = if tail.is_empty() {
                    raw
                } else {
                    format!("{raw}\n{tail}")
                };
                self.set_error(kind.text(self.language(cx)).to_string(), cx);
                self.error_details = Some(details);
            }
            None if tail.is_empty() => self.set_process_error(raw, cx),
            None => {
                self.set_process_error(raw, cx);
                self.error_details = Some(tail);
            }
        }
    }

    fn set_process_error(&mut self, detail: String, cx: &mut Context<Self>) {
        let prefix = self.tr(cx, "Agent error:", "Agentfeil:");
        self.set_error(format!("{prefix} {detail}"), cx);
    }

    fn set_error(&mut self, error: String, cx: &mut Context<Self>) {
        self.status = AgentStatus::Error;
        self.error = Some(error);
        self.error_details = None;
        self.details_open = false;
        cx.notify();
    }

    fn select_model(&mut self, model_id: String, cx: &mut Context<Self>) {
        if self.status != AgentStatus::Ready
            || self.prompt_id.is_some()
            || self.model_selection.pending.is_some()
        {
            return;
        }
        let Some(choice) = self.selected.as_ref() else {
            return;
        };
        let xai_only = extensions::is_grok_agent(&choice.agent.id);
        if !self.allowed_models().iter().any(|choice| {
            choice.value == model_id && (!xai_only || choice.value.starts_with("xai/"))
        }) || self.model_selection.state.selected.as_deref() == Some(&model_id)
        {
            return;
        }
        let (Some(process), Some(session_id)) = (&self.process, &self.session_id) else {
            return;
        };
        let request_id = process.next_id();
        if !self.model_selection.begin(request_id, model_id.clone()) {
            return;
        }
        let config_id = self.model_selection.state.config_id.clone();
        self.model_selector_open = false;
        self.model_error = None;
        if let Err(error) = process.send(agent::model_switch_request(
            request_id,
            session_id,
            config_id.as_deref(),
            &model_id,
        )) {
            self.model_selection.fail(request_id);
            self.model_error = Some(format!(
                "{}: {error}",
                self.tr(cx, "Could not change model", "Kunne ikke endre modell")
            ));
        }
        cx.notify();
    }

    fn send_from_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = self.composer.read(cx).value().to_string();
        let prompt = prompt.trim();
        if !self.can_prompt(prompt) {
            return;
        }
        let (Some(process), Some(session_id)) = (&self.process, &self.session_id) else {
            return;
        };
        let context = self.context.clone();
        let id = process.next_id();
        if let Err(error) = process.send(agent::rpc_request(
            id,
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": agent::prompt_content(prompt, &context)
            }),
        )) {
            self.set_process_error(error, cx);
            return;
        }
        // Preserve a draft if the agent disconnected before accepting it.
        self.composer.update(cx, |composer, cx| {
            composer.set_value(String::new(), window, cx)
        });
        self.prompt_id = Some(id);
        self.applied.clear();
        self.review_notice = None;
        self.update
            .transcript
            .push(TranscriptItem::User(prompt.to_string()));
        self.transcript_scroll.scroll_to_bottom();
        self.status = AgentStatus::Working;
        self.error = None;
        cx.notify();
    }

    fn finish_reply(&mut self, cx: &mut Context<Self>) {
        self.status = self.status.after_reply(
            self.prompt_id,
            self.pending_permissions.len(),
            self.pending_writes.len(),
        );
        cx.notify();
    }

    fn answer_permission(&mut self, request: &Value, option: Option<&str>, cx: &mut Context<Self>) {
        let Some(index) = self
            .pending_permissions
            .iter()
            .position(|pending| &pending.id == request)
        else {
            return;
        };
        let pending = self.pending_permissions.remove(index);
        let outcome = match option {
            Some(option_id) => json!({"outcome":"selected","optionId":option_id}),
            None => json!({"outcome":"cancelled"}),
        };
        self.respond_result(&pending.id, json!({"outcome":outcome}));
        self.finish_reply(cx);
    }

    fn answer_write(
        &mut self,
        request: &Value,
        accept: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .pending_writes
            .iter()
            .position(|pending| &pending.id == request)
        else {
            return;
        };
        let pending = self.pending_writes.remove(index);
        self.resolve_write(pending, accept, window, cx);
        self.finish_reply(cx);
    }

    /// Accepts or rejects every pending file in order. Each accepted file
    /// goes through the same guarded write as a single Accept.
    fn answer_all_writes(&mut self, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        for pending in std::mem::take(&mut self.pending_writes) {
            self.resolve_write(pending, accept, window, cx);
        }
        self.finish_reply(cx);
    }

    fn resolve_write(
        &mut self,
        pending: PendingWrite,
        accept: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !accept {
            self.respond_error(&pending.id, -32800, "Proposed change rejected");
        } else if let Some(workspace) = self.workspace.upgrade() {
            let result = workspace.update(cx, |workspace, cx| {
                workspace.apply_agent_write(
                    &pending.path,
                    &pending.before,
                    &pending.after,
                    window,
                    cx,
                )
            });
            match result {
                Ok(change) => {
                    self.applied.push(change);
                    self.review_notice = None;
                    self.respond_result(&pending.id, Value::Null);
                }
                Err(error) => self.respond_error(&pending.id, -32000, &error),
            }
        } else {
            self.respond_error(&pending.id, -32000, "Workspace is unavailable");
        }
    }

    /// Reverts every file accepted since the last prompt, or refuses and
    /// says why when a file changed since.
    fn undo_agent_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let changes = self.applied.clone();
        let result = workspace.update(cx, |workspace, cx| {
            workspace.undo_agent_changes(&changes, window, cx)
        });
        let language = self.language(cx);
        self.review_notice = Some(match result {
            Ok(()) => {
                self.applied.clear();
                language
                    .text("Agent changes undone.", "Agentens endringer er angret.")
                    .to_string()
            }
            Err(files) => format!("{} {}", language.text("Not undone:", "Ikke angret:"), files),
        });
        cx.notify();
    }

    pub(super) fn stop(&mut self, cx: &mut Context<Self>) {
        let Some(process) = self.process.clone() else {
            self.finish_stop(cx);
            return;
        };
        for pending in self.pending_permissions.drain(..) {
            let _ = process.send(agent::rpc_result(
                pending.id,
                json!({"outcome":{"outcome":"cancelled"}}),
            ));
        }
        for pending in self.pending_writes.drain(..) {
            let _ = process.send(agent::rpc_error(pending.id, -32800, "Request cancelled"));
        }
        for tool in &mut self.update.tools {
            if !matches!(tool.status.as_str(), "completed" | "failed" | "cancelled") {
                tool.status = "cancelled".into();
            }
        }
        if let Some(session_id) = &self.session_id {
            let _ = process.send(agent::rpc_notification(
                "session/cancel",
                json!({"sessionId":session_id}),
            ));
        }

        if self.prompt_id.is_some() {
            self.stopping = true;
            self.status = AgentStatus::Stopping;
            self.error = None;
            let entity = cx.entity().downgrade();
            cx.spawn(async move |_, cx| {
                smol::Timer::after(Duration::from_secs(2)).await;
                let should_kill = entity
                    .update(&mut *cx, |panel, cx| {
                        let same_process = panel
                            .process
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &process));
                        if !same_process {
                            return true;
                        }
                        if panel.stopping {
                            panel.finish_stop(cx);
                            return true;
                        }
                        false
                    })
                    .unwrap_or(true);
                if should_kill {
                    std::thread::spawn(move || process.stop());
                }
            })
            .detach();
        } else {
            self.finish_stop(cx);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(80));
                process.stop();
            });
        }
    }

    // Stop during a turn normally keeps the session for follow-up prompts.
    // A vault change or a fresh session must also detach the old receiver
    // immediately, before it can deliver late messages to the new chat.
    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.stop(cx);
        if self.stopping {
            self.finish_stop(cx);
        }
    }

    // A failed adapter can no longer answer requests or handle reviews.
    // Leave the failure and transcript visible while allowing a new choice.
    fn detach_process(&mut self) {
        self.process = None;
        self.pending_permissions.clear();
        self.pending_writes.clear();
        self.session_id = None;
        self.initialize_id = None;
        self.session_id_request = None;
        self.prompt_id = None;
        self.stopping = false;
        self.model_selection.reset();
        self.model_selector_open = false;
        self.model_error = None;
    }

    fn finish_stop(&mut self, cx: &mut Context<Self>) {
        self.detach_process();
        self.status = AgentStatus::Idle;
        self.error = None;
        cx.notify();
    }

    fn finish_cancel(&mut self, cx: &mut Context<Self>) {
        self.stopping = false;
        self.status = AgentStatus::Ready;
        self.error = None;
        cx.notify();
    }

    fn start_new_conversation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.status, AgentStatus::Working | AgentStatus::Stopping) {
            return;
        }
        self.refresh_agents(cx);
        let Some(choice) = self
            .selected
            .clone()
            .filter(|_| !self.selected_unavailable())
        else {
            self.picker_open = true;
            cx.notify();
            return;
        };
        let Some(root) = self
            .workspace
            .upgrade()
            .and_then(|workspace| workspace.read(cx).vault.read(cx).root.clone())
        else {
            self.set_error(
                self.tr(
                    cx,
                    "Open a vault before starting an agent.",
                    "Åpne et hvelv før du starter en agent.",
                )
                .to_string(),
                cx,
            );
            return;
        };
        self.confirm_launch(choice, root, window, cx);
    }

    fn add_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some(
                self.tr(cx, "Add context files", "Legg til kontekstfiler")
                    .into(),
            ),
        });
        let panel = cx.entity();
        cx.spawn_in(window, async move |_, window| {
            if let Some(paths) = crate::file_dialog::chosen(receiver, window).await {
                let _ = window.update(|_, cx| {
                    panel.update(cx, |panel, cx| {
                        for path in paths {
                            panel.add_context(path, cx);
                        }
                    });
                });
            }
        })
        .detach();
    }
}

impl Workspace {
    pub(crate) fn show_agent_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let panel = self.agent_panel.clone();
        window.defer(cx, move |window, cx| {
            panel.update(cx, |panel, cx| {
                panel.refresh_agents(cx);
                if let Some(discovery) = &panel.discovery {
                    let choices = discovery
                        .installed
                        .iter()
                        .chain(&discovery.missing)
                        .cloned()
                        .collect::<Vec<_>>();
                    panel.show_setup(&choices, window, cx);
                }
            });
        });
    }

    pub(crate) fn stop_agent_process(&mut self, cx: &mut Context<Self>) {
        self.agent_panel.update(cx, |panel, cx| panel.stop(cx));
    }

    fn apply_agent_write(
        &mut self,
        path: &Path,
        before: &str,
        content: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<agent::AppliedChange, String> {
        let root = self
            .vault
            .read(cx)
            .root
            .clone()
            .ok_or_else(|| "No vault is open".to_string())?;
        let guarded = agent::guard_vault_path(&root, path).map_err(|error| error.to_string())?;
        let mut created = false;
        if let Some(doc) = self.open_doc_at(&guarded, cx) {
            if doc.entity.read(cx).is_read_only() {
                return Err("The open file is read-only".into());
            }
            if doc.entity.read(cx).conflict {
                return Err("The open file has a save conflict".into());
            }
            if doc.entity.read(cx).editor.read(cx).value() != before {
                return Err("The open file changed after the proposed edit".into());
            }
            doc.entity.update(cx, |doc, cx| {
                doc.restore_text(content.to_string(), window, cx);
                doc.save(cx).map_err(|error| error.to_string())
            })?;
        } else {
            match std::fs::read_to_string(&guarded) {
                Ok(current) if current != before => {
                    return Err("The file changed after the proposed edit".into())
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound && before.is_empty() => {
                    created = true;
                }
                Err(error) => return Err(error.to_string()),
            }
            std::fs::write(&guarded, content).map_err(|error| error.to_string())?;
            self.vault.update(cx, |vault, cx| vault.refresh(cx));
        }
        Ok(agent::AppliedChange {
            path: guarded,
            before: (!created).then(|| before.as_bytes().to_vec()),
            after: content.as_bytes().to_vec(),
        })
    }

    fn open_doc_at(&self, guarded: &Path, cx: &App) -> Option<&OpenDoc> {
        self.docs.iter().find(|doc| {
            let path = &doc.entity.read(cx).path;
            path.canonicalize().unwrap_or_else(|_| path.clone()) == guarded
        })
    }

    /// Reverts one agent turn. Nothing is written unless every file still
    /// holds what the agent wrote; otherwise the error names the files that
    /// changed. Open notes go through the editor and its guarded save;
    /// created files move to the vault trash.
    fn undo_agent_changes(
        &mut self,
        changes: &[agent::AppliedChange],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let root = self
            .vault
            .read(cx)
            .root
            .clone()
            .ok_or_else(|| "No vault is open".to_string())?;
        let name = |path: &Path| {
            path.strip_prefix(&root)
                .unwrap_or(path)
                .display()
                .to_string()
        };
        if let Err(path) = agent::guard_undo_paths(&root, changes) {
            return Err(format!("{}: outside the vault", name(&path)));
        }
        let current = |path: &Path| match self.open_doc_at(path, cx) {
            Some(doc) => Some(
                doc.entity
                    .read(cx)
                    .editor
                    .read(cx)
                    .value()
                    .as_bytes()
                    .to_vec(),
            ),
            None => std::fs::read(path).ok(),
        };
        let language = self.settings.language;
        let order = agent::plan_undo(changes, current).map_err(|files| {
            let files = files
                .iter()
                .map(|path| name(path))
                .collect::<Vec<_>>()
                .join(", ");
            let changed = language.text("changed since:", "endret siden:");
            format!("{changed} {files}")
        })?;
        // Refuse before the first write, so a refusal never leaves a partial undo.
        for change in changes {
            if let Some(doc) = self.open_doc_at(&change.path, cx) {
                let doc = doc.entity.read(cx);
                if doc.is_read_only() || doc.conflict || !doc.disk_matches_loaded() {
                    let stale = language.text("changed on disk", "endret på disk");
                    return Err(format!("{}: {stale}", name(&change.path)));
                }
            }
            if change.before.is_none() && self.open_doc_at(&change.path, cx).is_some() {
                let close = language.text("close the note first", "lukk notatet først");
                return Err(format!("{}: {close}", name(&change.path)));
            }
        }
        for index in order {
            let change = &changes[index];
            let failed = |error: String| format!("{}: {error}", name(&change.path));
            let open = self
                .open_doc_at(&change.path, cx)
                .map(|doc| doc.entity.clone());
            match (&change.before, open) {
                (Some(before), Some(doc)) => {
                    let text =
                        String::from_utf8(before.clone()).map_err(|e| failed(e.to_string()))?;
                    doc.update(cx, |doc, cx| {
                        doc.restore_text(text, window, cx);
                        doc.save(cx)
                    })
                    .map_err(|error| failed(error.to_string()))?;
                }
                (None, Some(_)) => unreachable!("checked before the first write"),
                (Some(before), None) => {
                    crate::document::guarded_write(&change.path, &change.after, before)
                        .map_err(|error| failed(error.to_string()))?;
                }
                (None, None) => {
                    crate::history::move_to_trash(&root, &change.path)
                        .map_err(|error| failed(error.to_string()))?;
                }
            }
        }
        self.vault.update(cx, |vault, cx| vault.refresh(cx));
        Ok(())
    }
}

impl Render for AgentPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vault_root = self
            .workspace
            .upgrade()
            .and_then(|workspace| workspace.read(cx).vault.read(cx).root.clone());
        let language = self.language(cx);
        // Detection reads manifests and stats files, so it runs when the
        // panel or picker opens, not on every streamed frame.
        let show_picker = self.picker_open || self.selected.is_none();
        if show_picker && self.discovery.is_none() {
            self.refresh_agents(cx);
        }
        let discovery = self.discovery.as_ref();
        let installed = discovery.map_or(&[][..], |discovery| &discovery.installed);
        let has_missing = discovery.is_some_and(|discovery| !discovery.missing.is_empty());
        let errors = discovery.map_or(&[][..], |discovery| &discovery.errors);
        let has_configured_agents = discovery.is_some_and(|discovery| {
            discovery
                .installed
                .iter()
                .chain(&discovery.missing)
                .any(|choice| choice.manifest_id.is_some())
        });
        let current_choice = self.selected.as_ref();
        let current_name = current_choice
            .map(|choice| choice.agent.name.text(language))
            .unwrap_or(self.tr(cx, "Choose an agent", "Velg en agent"));
        let can_send = self.can_prompt(self.composer.read(cx).value().as_ref());

        let is_grok =
            current_choice.is_some_and(|choice| extensions::is_grok_agent(&choice.agent.id));
        let model_choices = self.allowed_models();
        let selected_model_name = agent::selected_model_name(&self.model_selection.state, is_grok)
            .map(str::to_owned)
            .unwrap_or_else(|| self.tr(cx, "Choose model", "Velg modell").to_string());
        let show_model_picker = self.session_id.is_some()
            && (is_grok || !self.model_selection.state.choices.is_empty());
        let can_select_model = self.status == AgentStatus::Ready
            && self.prompt_id.is_none()
            && self.model_selection.pending.is_none();
        let grok_model_selected = agent::has_usable_model(&self.model_selection.state, is_grok);
        let show_empty_state = !show_picker
            && self.update.transcript.is_empty()
            && self.pending_permissions.is_empty()
            && self.pending_writes.is_empty()
            && self.error.is_none();
        // Shown while the agent thinks or runs tools, so a quiet stretch
        // does not look like a stall.
        let status_label = self.status.label(
            language,
            self.pending_permissions.len(),
            self.pending_writes.len(),
        );
        let show_working = self.status == AgentStatus::Working
            && self.pending_permissions.is_empty()
            && self.pending_writes.is_empty()
            && !matches!(
                self.update.transcript.last(),
                Some(TranscriptItem::Message(_))
            );

        let theme = cx.theme().colors;
        let show_setup = self.needs_setup(cx) && errors.is_empty();
        let picker_drawer = (show_picker && !show_setup).then(|| {
            let mut content = v_flex()
                .gap_1p5()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme.border.opacity(0.55))
                .when(installed.is_empty(), |content| {
                    content.child(
                        div()
                            .text_caption()
                            .text_color(theme.muted_foreground)
                            .child(self.tr(
                                cx,
                                "No installed agents found.",
                                "Fant ingen installerte agenter.",
                            )),
                    )
                })
                .when(!installed.is_empty(), |content| {
                    content.child(
                        v_flex()
                            .gap_0p5()
                            .max_h(px(150.))
                            .overflow_y_scrollbar()
                            .children(installed.iter().enumerate().map(|(index, choice)| {
                                let source = choice
                                    .manifest_id
                                    .as_deref()
                                    .unwrap_or(self.tr(cx, "Built-in", "Innebygd"));
                                // Found on this computer. Whether it is signed
                                // in is known only once it has started.
                                let state = format!(
                                    "{source} · {}",
                                    self.tr(cx, "Installed", "Installert")
                                );
                                let name = choice.agent.name.text(language).to_string();
                                let is_selected = current_choice
                                    .is_some_and(|selected| selected.same_agent(choice));
                                Button::new(("agent-choice", index))
                                    .ghost()
                                    .xsmall()
                                    .w_full()
                                    .min_h(px(28.))
                                    .accessibility_label(format!("{name} · {state}"))
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .justify_between()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_label()
                                                    .child(name),
                                            )
                                            .child(
                                                div()
                                                    .text_caption()
                                                    .text_color(theme.muted_foreground)
                                                    .truncate()
                                                    .child(state),
                                            )
                                            .when(is_selected, |row| {
                                                row.child(
                                                    Icon::new(assets::IconName::Check)
                                                        .size_3()
                                                        .text_color(theme.muted_foreground),
                                                )
                                            }),
                                    )
                                    .tooltip(format!("{source} · {}", choice.agent.id))
                                    .disabled(self.process.is_some())
                                    .on_click(cx.listener({
                                        let choice = choice.clone();
                                        move |this, _, window, cx| {
                                            if agent::can_select_agent(this.process.is_some()) {
                                                this.status = AgentStatus::Idle;
                                                this.error = None;
                                                this.error_details = None;
                                                this.missing_notice = None;
                                                this.selected = Some(choice.clone());
                                                this.model_selection.reset();
                                                this.model_selector_open = false;
                                                this.model_error = None;
                                                this.picker_open = false;
                                                this.composer.update(cx, |input, cx| {
                                                    input.focus(window, cx)
                                                });
                                                cx.notify();
                                            }
                                        }
                                    }))
                            })),
                    )
                })
                // An agent that is not on this computer is listed too, and
                // its row opens how to install it.
                .when(has_missing, |content| {
                    let missing = discovery.map_or(&[][..], |discovery| &discovery.missing);
                    let state = language.text("Not installed", "Ikke installert");
                    content.child(v_flex().gap_0p5().children(missing.iter().enumerate().map(
                        |(index, choice)| {
                            let name = choice.agent.name.text(language).to_string();
                            Button::new(("agent-missing", index))
                                .ghost()
                                .xsmall()
                                .w_full()
                                .min_h(px(28.))
                                .accessibility_label(format!("{name} · {state}"))
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .justify_between()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_label()
                                                .text_color(theme.muted_foreground)
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .text_caption()
                                                .text_color(theme.muted_foreground)
                                                .truncate()
                                                .child(state),
                                        ),
                                )
                                .tooltip(
                                    language.text(
                                        "View setup instructions",
                                        "Vis installasjonsveiledning",
                                    ),
                                )
                                .on_click(cx.listener({
                                    let choice = choice.clone();
                                    move |this, _, window, cx| {
                                        this.show_setup(std::slice::from_ref(&choice), window, cx)
                                    }
                                }))
                        },
                    )))
                });
            for error in errors.iter().take(6) {
                content = content.child(
                    div()
                        .text_caption()
                        .text_color(theme.warning)
                        .child(error.clone()),
                );
            }
            if !has_configured_agents {
                content = content.child(self.extensions_button(cx));
            }
            content
        });

        let model_drawer = (show_model_picker && (self.model_selector_open || self.model_error.is_some() || (is_grok && (!grok_model_selected || model_choices.is_empty())))).then(|| {
            v_flex()
                .gap_1()
                .px_3()
                .pt_2()
                .when(self.model_selector_open, |selector| {
                    selector.child(
                        v_flex()
                            .gap_0p5()
                            .max_h(px(140.))
                            .overflow_y_scrollbar()

                            .children(model_choices.iter().enumerate().map(|(index, choice)| {
                                let value = choice.value.clone();
                                Button::new(("agent-model-choice", index))
                                    .ghost()
                                    .xsmall()
                                    .w_full()
                                    .justify_start()
                                    .accessibility_label(choice.name.clone())
                                    .tooltip(choice.name.clone())
                                    .child(div().min_w_0().truncate().child(choice.name.clone()))
                                    .disabled(!can_select_model)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_model(value.clone(), cx);
                                    }))
                            })),
                    )
                })
                .when(is_grok && model_choices.is_empty(), |model_ui| {
                    model_ui.child(
                        div()
                            .text_caption()
                            .text_color(theme.muted_foreground)
                            .child(self.tr(
                                cx,
                                "No xAI models available. Configure xAI in OpenCode and restart the conversation.",
                                "Ingen xAI-modeller er tilgjengelige. Konfigurer xAI i OpenCode og start samtalen på nytt.",
                            )),
                    )
                })
                .when(
                    is_grok && !model_choices.is_empty() && !grok_model_selected,
                    |model_ui| {
                        model_ui.child(
                            div()
                                .text_caption()
                                .text_color(theme.muted_foreground)
                                .child(self.tr(
                                    cx,
                                    "Choose an available xAI model to continue; the current model is from another provider.",
                                    "Velg en tilgjengelig xAI-modell for å fortsette; den gjeldende modellen kommer fra en annen leverandør.",
                                )),
                        )
                    },
                )
                .when(self.model_error.is_some(), |model_ui| {
                    model_ui.child(
                        div()
                            .text_caption()
                            .text_color(theme.warning)
                            .child(self.model_error.clone().unwrap_or_default()),
                    )
                })
        });

        let panel = v_flex()
            .size_full()
            .min_h(px(220.))
            .bg(theme.group_box)
            .track_focus(&self.focus_handle)
            .key_context("RistaAgent")
            .child(
                h_flex()
                    .min_h(px(34.))
                    .flex_none()
                    .px_1()
                    .gap_1()
                    .items_center()
                    .child(div().flex_1().min_w_0().child(
                        if self.process.is_some() || self.selected.is_none() {
                            div()
                                .pl_2()
                                .text_label()
                                .font_semibold()
                                .truncate()
                                .child(
                                    if show_setup {
                                        language.text("Agent setup", "Agentoppsett")
                                    } else {
                                        current_name
                                    }
                                    .to_owned(),
                                )
                                .into_any_element()
                        } else {
                            Button::new("agent-picker")
                                .ghost()
                                .small()
                                .accessibility_label(format!(
                                    "{} · {current_name}",
                                    language.text("Choose an agent", "Velg en agent")
                                ))
                                .tooltip(language.text("Choose an agent", "Velg en agent"))
                                .w_full()
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .font_semibold()
                                                .child(current_name.to_string()),
                                        )
                                        .child(
                                            Icon::new(assets::IconName::ChevronDown)
                                                .size_3()
                                                .flex_none(),
                                        ),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.picker_open = !this.picker_open;
                                    if this.picker_open {
                                        this.refresh_agents(cx);
                                    }
                                    cx.notify();
                                }))
                                .into_any_element()
                        },
                    ))
                    .when(
                        self.status != AgentStatus::Idle && !show_working,
                        |header| {
                            header.child(
                                div()
                                    .id("agent-status")
                                    .role(Role::Status)
                                    .text_caption()
                                    .text_color(theme.muted_foreground)
                                    .child(status_label),
                            )
                        },
                    )
                    .when(self.process.is_some(), |header| {
                        header
                            .when(self.status == AgentStatus::Ready, |h| {
                                h.child(
                                    Button::new("agent-new-conversation")
                                        .ghost()
                                        .xsmall()
                                        .icon(assets::IconName::Plus)
                                        .named_icon(language.text("New conversation", "Ny samtale"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.start_new_conversation(window, cx)
                                        })),
                                )
                            })
                            .child(
                                Button::new("agent-stop")
                                    .ghost()
                                    .xsmall()
                                    .icon(assets::IconName::Square)
                                    .named_icon(language.text("Stop agent", "Stopp agent"))
                                    .disabled(self.stopping)
                                    .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                            )
                    })
                    .child(
                        Button::new("agent-hide-panel")
                            .ghost()
                            .xsmall()
                            .icon(assets::IconName::Close)
                            .named_icon(language.text("Hide agent panel", "Skjul agentpanel"))
                            .on_click({
                                let workspace = self.workspace.clone();
                                move |_, _, cx| {
                                    let _ = workspace.update(cx, |workspace, cx| {
                                        workspace.hide_panel(Panel::Agent, cx)
                                    });
                                }
                            }),
                    ),
            )
            .when_some(picker_drawer, |panel, drawer| panel.child(drawer));
        if show_setup {
            // Every agent Rísta knows about leads straight to its instructions.
            let known = discovery.map_or(&[][..], |discovery| &discovery.missing);
            return panel
                .child(
                    v_flex()
                        .id("agent-setup-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px_3()
                        .pb_3()
                        .gap_3()
                        .child(crate::dialogs::empty_state(
                            assets::IconName::MessageSquareQuote,
                            language.text("No agent installed yet", "Ingen agent installert ennå"),
                            language.text(
                                "Choose one to see how to install it, then check again.",
                                "Velg en for å se hvordan du installerer den, og søk på nytt.",
                            ),
                            cx,
                        ))
                        .child(
                            v_flex()
                                .w_full()
                                .gap_0p5()
                                .children(known.iter().enumerate().map(|(index, choice)| {
                                    let choice = choice.clone();
                                    crate::dialogs::picker_row(
                                        ("agent-setup", index),
                                        Some(assets::IconName::Terminal),
                                        choice.agent.name.text(language).to_string(),
                                        Some(
                                            language
                                                .text("How to install", "Slik installerer du")
                                                .into(),
                                        ),
                                        false,
                                        cx,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.show_setup(
                                                std::slice::from_ref(&choice),
                                                window,
                                                cx,
                                            )
                                        },
                                    ))
                                })),
                        )
                        .child(
                            Button::new("agent-refresh")
                                .w_full()
                                .icon(assets::IconName::RefreshCw)
                                .label(language.text("Check again", "Søk på nytt"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.refresh_agents(cx);
                                    cx.notify();
                                })),
                        )
                        .child(self.extensions_button(cx).self_center()),
                )
                .into_any_element();
        }
        panel
            .capture_action::<input::Enter>(cx.listener(
                |this, enter: &input::Enter, window, cx| {
                    if !enter.shift && this.composer.read(cx).focus_handle(cx).is_focused(window) {
                        this.send_from_composer(window, cx);
                        cx.stop_propagation();
                    }
                },
            ))
            // ── Transcript ──
            .child(
                div()
                    .id("agent-transcript")
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_y_scroll()
                    .track_scroll(&self.transcript_scroll)
                    .child(
                        v_flex()
                            .w_full()
                            .min_h_full()
                            .px_3()
                            .py_3()
                            .gap_3()
                            .when(show_empty_state, |transcript| {
                                transcript.child(self.render_empty_state(cx))
                            })
                            .children(self.update.transcript.iter().enumerate().map(
                                |(ix, item)| {
                                    match item {
                                        TranscriptItem::User(text) => div()
                                            .self_flex_end()
                                            .max_w(relative(0.94))
                                            .px_3()
                                            .py_2()
                                            .bg(theme.muted.opacity(0.7))
                                            .rounded(cx.theme().radius_lg)
                                            .text_label()
                                            .text_color(theme.foreground)
                                            .child(text.clone())
                                            .into_any_element(),
                                        TranscriptItem::Message(text) => {
                                            let copy_text = text.clone();
                                            // The answer is what is read. The steps
                                            // and tools around it stay small and quiet.
                                            let md_style = markdown_style(cx);
                                            v_flex()
                                                .w_full()
                                                .gap_1()
                                                .child(
                                                    div().w_full().child(
                                                        gpui_kit::base::TextView::markdown(
                                                            ("agent-msg", ix),
                                                            text.clone(),
                                                        )
                                                        .style(md_style)
                                                        .on_link_click(crate::preview::follow_link(
                                                            &self.workspace,
                                                        ))
                                                        .text_prose()
                                                        .line_height(relative(1.5))
                                                        .selectable(true),
                                                    ),
                                                )
                                                .child(
                                                    h_flex().items_center().child(
                                                        Button::new(("agent-copy-msg", ix))
                                                            .ghost()
                                                            .xsmall()
                                                            .icon(assets::IconName::Copy)
                                                            .named_icon(self.tr(
                                                                cx,
                                                                "Copy response",
                                                                "Kopier svar",
                                                            ))
                                                            .on_click(move |_, _, cx| {
                                                                cx.write_to_clipboard(
                                                                    ClipboardItem::new_string(
                                                                        copy_text.clone(),
                                                                    ),
                                                                );
                                                            }),
                                                    ),
                                                )
                                                .into_any_element()
                                        }
                                        TranscriptItem::Thought(text) => {
                                            let expanded = self.expanded_thoughts.contains(&ix);
                                            let label = if expanded {
                                                language.text("Hide thinking", "Skjul tenking")
                                            } else {
                                                language.text("Thought process", "Tankeprosess")
                                            };
                                            v_flex()
                                                .w_full()
                                                .gap_1()
                                                .child(
                                                    Button::new(("agent-thought", ix))
                                                        .ghost()
                                                        .small()
                                                        .min_h(px(24.))
                                                        .self_start()
                                                        .icon(if expanded {
                                                            assets::IconName::ChevronDown
                                                        } else {
                                                            assets::IconName::ChevronRight
                                                        })
                                                        .label(label)
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                if !this
                                                                    .expanded_thoughts
                                                                    .remove(&ix)
                                                                {
                                                                    this.expanded_thoughts
                                                                        .insert(ix);
                                                                }
                                                                cx.notify();
                                                            },
                                                        )),
                                                )
                                                .when(expanded, |card| {
                                                    card.child(
                                                        div()
                                                            .px_2p5()
                                                            .py_1p5()
                                                            .rounded(px(6.))
                                                            .bg(theme.group_box.opacity(0.4))
                                                            .text_caption()
                                                            .text_color(theme.muted_foreground)
                                                            .child(text.clone()),
                                                    )
                                                })
                                                .into_any_element()
                                        }
                                        TranscriptItem::Tool(id) => self.render_tool(id, cx),
                                        TranscriptItem::Plan => {
                                            self.render_plan(cx).into_any_element()
                                        }
                                    }
                                },
                            ))
                            .children(self.pending_permissions.iter().enumerate().map(
                                |(request_index, pending)| {
                                    let request_id = pending.id.clone();
                                    let options = pending.options.clone();
                                    v_flex()
                                        .w_full()
                                        .gap_2()
                                        .p_3()
                                        .bg(theme.group_box)
                                        .rounded(px(8.))
                                        .border_1()
                                        .border_color(theme.border.opacity(0.7))
                                        .child(
                                            div()
                                                .text_label()
                                                .font_medium()
                                                .child(pending.title.clone()),
                                        )
                                        .child(h_flex().flex_wrap().gap_1p5().children(
                                            options.into_iter().enumerate().map(
                                                |(option_index, option)| {
                                                    let request_id = request_id.clone();
                                                    let option_id = option.id.clone();
                                                    let button_id = ((request_index as u64) << 32)
                                                        | option_index as u64;
                                                    let label = if option.name.is_empty() {
                                                        match option.kind.as_str() {
                                                            "allow_once" => self.tr(
                                                                cx,
                                                                "Allow once",
                                                                "Tillat én gang",
                                                            ),
                                                            "reject_once" => {
                                                                self.tr(cx, "Reject", "Avvis")
                                                            }
                                                            "allow_always" => self.tr(
                                                                cx,
                                                                "Always allow",
                                                                "Tillat alltid",
                                                            ),
                                                            "reject_always" => self.tr(
                                                                cx,
                                                                "Always reject",
                                                                "Avvis alltid",
                                                            ),
                                                            _ => self.tr(cx, "Choose", "Velg"),
                                                        }
                                                        .to_string()
                                                    } else {
                                                        option.name
                                                    };
                                                    Button::new(("agent-permission", button_id))
                                                        .ghost()
                                                        .small()
                                                        .label(label)
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.answer_permission(
                                                                    &request_id,
                                                                    Some(&option_id),
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                },
                                            ),
                                        ))
                                },
                            ))
                            .when(self.pending_writes.len() > 1, |content| {
                                content.child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(
                                            Button::new("agent-write-accept-all")
                                                .primary()
                                                .small()
                                                .label(self.tr(cx, "Accept all", "Godta alle"))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.answer_all_writes(true, window, cx)
                                                })),
                                        )
                                        .child(
                                            Button::new("agent-write-reject-all")
                                                .ghost()
                                                .small()
                                                .label(self.tr(cx, "Reject all", "Avvis alle"))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.answer_all_writes(false, window, cx)
                                                })),
                                        ),
                                )
                            })
                            .children(self.pending_writes.iter().enumerate().map(
                                |(index, pending)| {
                                    let request_id = pending.id.clone();
                                    let path = pending.path.clone();
                                    let before = pending.before.clone();
                                    let after = pending.after.clone();
                                    v_flex()
                                        .w_full()
                                        .gap_2()
                                        .pt_3()
                                        .border_t_1()
                                        .border_color(theme.border)
                                        .child(div().text_caption().font_semibold().child(self.tr(
                                            cx,
                                            "Proposed file change",
                                            "Foreslått filendring",
                                        )))
                                        .child(
                                            div()
                                                .text_caption()
                                                .text_color(theme.muted_foreground)
                                                // The file an approval writes to: every
                                                // folder shows, on as many lines as it takes.
                                                .child(crate::dialogs::whole_path(
                                                    &path,
                                                    self.conversation_root
                                                        .as_deref()
                                                        .or(vault_root.as_deref()),
                                                )),
                                        )
                                        .child(
                                            div()
                                                .max_h(px(150.))
                                                .overflow_y_scrollbar()
                                                .child(self.render_diff(&before, &after, cx)),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .child(
                                                    Button::new(("agent-write-accept", index))
                                                        .primary()
                                                        .small()
                                                        .label(self.tr(cx, "Accept", "Godta"))
                                                        .on_click(cx.listener({
                                                            let request_id = request_id.clone();
                                                            move |this, _, window, cx| {
                                                                this.answer_write(
                                                                    &request_id,
                                                                    true,
                                                                    window,
                                                                    cx,
                                                                )
                                                            }
                                                        })),
                                                )
                                                .child(
                                                    Button::new(("agent-write-reject", index))
                                                        .ghost()
                                                        .small()
                                                        .label(self.tr(cx, "Reject", "Avvis"))
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.answer_write(
                                                                    &request_id,
                                                                    false,
                                                                    window,
                                                                    cx,
                                                                )
                                                            },
                                                        )),
                                                ),
                                        )
                                },
                            ))
                            .when(!self.applied.is_empty(), |content| {
                                content.child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(
                                            Button::new("agent-undo-changes")
                                                .ghost()
                                                .small()
                                                .label(self.tr(
                                                    cx,
                                                    "Undo agent changes",
                                                    "Angre agentens endringer",
                                                ))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.undo_agent_changes(window, cx)
                                                })),
                                        )
                                        .child(
                                            div()
                                                .text_caption()
                                                .text_color(theme.muted_foreground)
                                                .child(format!("{}", self.applied.len())),
                                        ),
                                )
                            })
                            .when_some(self.review_notice.clone(), |content, notice| {
                                content.child(
                                    div()
                                        .text_caption()
                                        .text_color(theme.muted_foreground)
                                        .child(notice),
                                )
                            })
                            .when_some(self.error.clone(), |content, error| {
                                content.child(v_flex().gap_1().text_label().child(error).when_some(
                                    self.error_details.clone(),
                                    |this, details| {
                                        this.child(
                                            Button::new("agent-error-details")
                                                .ghost()
                                                .small()
                                                .self_start()
                                                .icon(if self.details_open {
                                                    assets::IconName::ChevronDown
                                                } else {
                                                    assets::IconName::ChevronRight
                                                })
                                                .label(self.tr(cx, "Details", "Detaljer"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.details_open = !this.details_open;
                                                    cx.notify();
                                                })),
                                        )
                                        .when(
                                            self.details_open,
                                            |this| {
                                                this.child(
                                                    div()
                                                        .text_color(theme.muted_foreground)
                                                        .child(details),
                                                )
                                            },
                                        )
                                    },
                                ))
                            })
                            .when(show_working, |content| {
                                content.child(
                                    h_flex()
                                        .px_2p5()
                                        .py_1p5()
                                        .gap_1p5()
                                        .items_center()
                                        .child(
                                            Icon::new(assets::IconName::Loader)
                                                .size_3()
                                                .text_color(theme.muted_foreground),
                                        )
                                        .child(
                                            div()
                                                .text_caption()
                                                .text_color(theme.muted_foreground)
                                                .child(status_label),
                                        ),
                                )
                            }),
                    )
                    .vertical_scrollbar(&self.transcript_scroll),
            )
            // ── Model Selector Drawer (when open) ──
            .when_some(model_drawer, |panel, drawer| panel.child(drawer))
            .when(self.show_composer(cx), |panel| {
                panel.child(self.render_composer(
                    window,
                    cx,
                    show_model_picker.then_some(selected_model_name),
                    can_select_model,
                    can_send,
                ))
            })
            .into_any_element()
    }
}

impl AgentPanel {
    fn render_composer(
        &self,
        window: &Window,
        cx: &Context<Self>,
        model: Option<String>,
        can_select_model: bool,
        can_send: bool,
    ) -> impl IntoElement {
        let language = self.language(cx);
        let theme = cx.theme().colors;
        let context_root = self
            .workspace
            .upgrade()
            .and_then(|workspace| workspace.read(cx).vault.read(cx).root.clone());
        let can_add_current_note = self
            .active_context
            .as_ref()
            .filter(|active| !self.context.contains(*active))
            .cloned();

        let focused = self.composer.read(cx).focus_handle(cx).is_focused(window);
        let start = self.process.is_none() || self.status == AgentStatus::Error;
        let label = if self.status == AgentStatus::Error {
            language.text("Try again", "Prøv igjen")
        } else {
            language.text("Start chat", "Start samtale")
        };
        let context = v_flex().w_full().flex_none().px_2().pb_2().gap_1().when(
            !self.context.is_empty() || can_add_current_note.is_some(),
            |area| {
                area.child(
                    v_flex()
                        .w_full()
                        .max_h(px(78.))
                        .overflow_y_scrollbar()
                        .children(self.context.iter().enumerate().map(|(index, path)| {
                            let label = context_label(context_root.as_deref(), path);
                            let size = std::fs::metadata(path)
                                .ok()
                                .filter(|m| m.is_file())
                                .map(|m| agent::format_size(m.len()));
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_1p5()
                                .pl_1()
                                .text_caption()
                                .text_color(theme.muted_foreground)
                                .child(Icon::new(assets::IconName::FileText).size_3().flex_none())
                                .child(
                                    div()
                                        .id(("agent-file", index))
                                        .flex_1()
                                        .truncate()
                                        .min_w_0()
                                        .tooltip({
                                            let label = label.clone();
                                            move |window, cx| {
                                                gpui_kit::component::tooltip::Tooltip::new(
                                                    label.clone(),
                                                )
                                                .build(window, cx)
                                            }
                                        })
                                        .child(label.clone()),
                                )
                                .when_some(size, |row, size| {
                                    row.child(div().flex_none().child(size))
                                })
                                .child(
                                    Button::new(("remove-agent-context", index))
                                        .ghost()
                                        .xsmall()
                                        .icon(assets::IconName::Close)
                                        .named_icon(format!(
                                            "{} · {label}",
                                            language
                                                .text("Remove from context", "Fjern fra kontekst")
                                        ))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.remove_context(index);
                                            cx.notify();
                                        })),
                                )
                        }))
                        .when_some(can_add_current_note, |area, path| {
                            area.child(
                                Button::new("agent-add-current-note")
                                    .ghost()
                                    .small()
                                    .self_start()
                                    .min_h(px(24.))
                                    .icon(assets::IconName::FilePlus)
                                    .label(
                                        language
                                            .text("Attach current note", "Legg ved aktivt notat"),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.add_context(path.clone(), cx)
                                    })),
                            )
                        }),
                )
            },
        );
        let input = v_flex()
            .w_full()
            .p_1()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(if focused { theme.ring } else { theme.border })
            .bg(theme.background)
            .child(
                Textarea::new(&self.composer)
                    .aria_label(language.text("Message to agent", "Melding til agenten"))
                    .appearance(false)
                    .bordered(false),
            );
        let show_model_picker = model.is_some();
        let controls = h_flex()
            .w_full()
            .items_center()
            .gap_1()
            .child(
                Button::new("agent-add-context")
                    .ghost()
                    .xsmall()
                    .icon(assets::IconName::Plus)
                    .named_icon(language.text("Add context files", "Legg til kontekstfiler"))
                    .on_click(cx.listener(|this, _, window, cx| this.add_files(window, cx))),
            )
            .when_some(model, |row, selected_model_name| {
                row.child(
                    Button::new("agent-model-picker")
                        .ghost()
                        .xsmall()
                        .min_h(px(24.))
                        .min_w_0()
                        .flex_1()
                        .justify_start()
                        .accessibility_label(format!(
                            "{} · {selected_model_name}",
                            language.text("Choose model", "Velg modell")
                        ))
                        .tooltip(selected_model_name.clone())
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(div().min_w_0().truncate().child(selected_model_name))
                                .child(
                                    Icon::new(assets::IconName::ChevronDown)
                                        .size_3()
                                        .flex_none(),
                                ),
                        )
                        .disabled(!can_select_model)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.model_selector_open = !this.model_selector_open;
                            cx.notify();
                        })),
                )
            })
            .when(!show_model_picker, |row| {
                row.child(
                    h_flex().flex_1().min_w_0().child(
                        Button::new("agent-setup")
                            .ghost()
                            .small()
                            .min_h(px(24.))
                            .label(language.text("Setup", "Oppsett"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(selected) = &this.selected {
                                    this.show_setup(std::slice::from_ref(selected), window, cx);
                                } else {
                                    this.show_missing_setup(window, cx);
                                }
                            })),
                    ),
                )
            })
            .when(start, |row| {
                row.child(
                    Button::new("agent-start")
                        .primary()
                        .small()
                        .label(label)
                        .disabled(self.selected.is_none() || self.selected_unavailable())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.start_new_conversation(window, cx)
                        })),
                )
            })
            .when(!start, |row| {
                row.child(
                    Button::new("agent-send")
                        .primary()
                        .xsmall()
                        .icon(assets::IconName::ArrowUp)
                        .named_icon(language.text("Send message (Enter)", "Send melding (Enter)"))
                        .disabled(!can_send)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.send_from_composer(window, cx)),
                        ),
                )
            });
        context.child(input.child(controls))
    }

    fn render_empty_state(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let language = self.language(cx);
        let message = match self.status {
            AgentStatus::Idle => language.text(
                "Start a chat to send messages. You can draft one first.",
                "Start en samtale for å sende meldinger. Du kan skrive et utkast først.",
            ),
            AgentStatus::Ready if self.context.is_empty() => language.text(
                "Ask a question or attach a note with +.",
                "Still et spørsmål eller legg ved et notat med +.",
            ),
            AgentStatus::Ready => language.text(
                "Your next message includes links to the files below.",
                "Neste melding får lenker til filene nedenfor.",
            ),
            _ => "",
        };
        div()
            .w_full()
            .text_label()
            .text_color(cx.theme().muted_foreground)
            .child(message)
    }

    fn render_diff(&self, before: &str, after: &str, cx: &Context<Self>) -> impl IntoElement {
        let diff = agent::simple_diff("", before, after);
        let theme = cx.theme().colors;
        v_flex()
            .w_full()
            .text_label()
            .when(diff.is_empty(), |view| {
                view.text_color(theme.muted_foreground)
                    .child(if before == after {
                        self.tr(cx, "No text changes", "Ingen tekstendringer")
                    } else {
                        self.tr(cx, "Only line endings changed", "Bare linjeskift er endret")
                    })
            })
            // The path is already above the diff. Skip only the three header lines.
            // A deleted or inserted line can itself begin with --- or +++.
            .children(diff.lines().skip(3).map(|line| {
                let (sign, content) = line.split_at(1);
                let color = match sign {
                    "+" => theme.success,
                    "-" => theme.danger,
                    // The lines between two places are the same in both.
                    _ => return div().px_1().text_color(theme.muted_foreground).child("…"),
                };
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_1()
                    .p_1()
                    .bg(color.opacity(0.1))
                    .child(div().flex_none().font_semibold().child(sign.to_owned()))
                    .child(div().min_w_0().flex_1().child(content.to_owned()))
            }))
    }

    fn render_tool(&self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some((tool_index, tool)) = self
            .update
            .tools
            .iter()
            .enumerate()
            .find(|(_, tool)| tool.id == id)
        else {
            return div().into_any_element();
        };
        let expanded = self.expanded_tools.contains(id);
        let tool = tool.clone();
        let (status_icon, status_label) = match tool.status.as_str() {
            "in_progress" => (assets::IconName::Loader, self.tr(cx, "Running", "Kjører")),
            "completed" => (assets::IconName::Check, self.tr(cx, "Done", "Ferdig")),
            "cancelled" => (assets::IconName::X, self.tr(cx, "Cancelled", "Avbrutt")),
            "failed" => (assets::IconName::X, self.tr(cx, "Failed", "Feilet")),
            _ => (assets::IconName::Circle, self.tr(cx, "Pending", "Venter")),
        };
        let theme = cx.theme();
        v_flex()
            .w_full()
            .gap_1()
            .child(
                h_flex()
                    .w_full()
                    .px_2()
                    .py_1()
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new(("agent-tool", tool_index))
                            .ghost()
                            .xsmall()
                            .flex_1()
                            .min_w_0()
                            .justify_start()
                            .icon(if expanded {
                                assets::IconName::ChevronDown
                            } else {
                                assets::IconName::ChevronRight
                            })
                            .accessibility_label(format!("{} · {status_label}", tool.title))
                            .tooltip(tool.title.clone())
                            .text_color(theme.muted_foreground)
                            .child(div().flex_1().min_w_0().truncate().child(tool.title))
                            .on_click(cx.listener({
                                let id = id.to_string();
                                move |this, _, _, cx| {
                                    if !this.expanded_tools.insert(id.clone()) {
                                        this.expanded_tools.remove(&id);
                                    }
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Icon::new(status_icon)
                            .size_3()
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_caption()
                            .text_color(theme.muted_foreground)
                            .child(status_label),
                    ),
            )
            .when(expanded, |details| {
                details.children(tool.content.iter().map(|content| {
                    if let Some((path, old, new)) = &content.diff {
                        v_flex()
                            .gap_1()
                            .p_2()
                            .bg(cx.theme().group_box)
                            .rounded(cx.theme().radius)
                            .child(div().text_caption().child(path.clone()))
                            .child(self.render_diff(old, new, cx))
                            .into_any_element()
                    } else {
                        div()
                            .p_2()
                            .text_caption()
                            .child(content.text.clone())
                            .into_any_element()
                    }
                }))
            })
            .into_any_element()
    }

    fn render_plan(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let plan: Vec<PlanEntry> = self.update.plan.clone();
        v_flex()
            .gap_1()
            .p_2()
            .bg(cx.theme().group_box)
            .rounded(cx.theme().radius)
            .children(plan.into_iter().map(|entry| {
                // Only the step in hand reads at full strength.
                let ink = if entry.status == "in_progress" {
                    cx.theme().foreground
                } else {
                    cx.theme().muted_foreground
                };
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(
                        Icon::new(match entry.status.as_str() {
                            "completed" => assets::IconName::Check,
                            "in_progress" => assets::IconName::Loader,
                            _ => assets::IconName::Circle,
                        })
                        .size_3p5()
                        .text_color(cx.theme().muted_foreground),
                    )
                    .child(div().text_caption().text_color(ink).child(entry.content))
            }))
    }
}

impl Focusable for AgentPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Undoes what `refresh_agents` set for a missing agent once it is available
/// again. A later error, such as a failed session, replaced the notice and
/// stays.
fn clear_missing_notice(
    notice: &mut Option<String>,
    status: &mut AgentStatus,
    error: &mut Option<String>,
    picker_open: &mut bool,
) {
    if let Some(notice) = notice.take() {
        if error.as_ref() == Some(&notice) {
            *status = AgentStatus::Idle;
            *error = None;
            *picker_open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        clear_missing_notice, context_label, excerpt_insertion, merge_active_context,
        review_notice, switch_draft, AgentStatus,
    };
    use crate::settings::Language;
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};

    #[test]
    fn file_review_waits_for_both_prompt_and_decision_in_either_order() {
        use AgentStatus::*;
        assert!(Working.after_reply(Some(1), 0, 0) == Working);
        assert!(Working.after_reply(None, 0, 1) == Working);
        assert!(Working.after_reply(None, 1, 0) == Working);
        assert!(Working.after_reply(None, 0, 0) == Ready);
        assert!(Stopping.after_reply(None, 0, 0) == Stopping);
        assert!(Error.after_reply(None, 0, 0) == Error);
    }

    #[test]
    fn file_review_status_tracks_the_next_decision_and_resumes_work() {
        use AgentStatus::*;
        use Language::*;
        assert_eq!(Working.label(English, 1, 1), "Review request");
        assert_eq!(Working.label(English, 0, 2), "Review changes");
        assert_eq!(Working.label(English, 0, 1), "Review change");
        assert_eq!(Working.label(Norwegian, 0, 1), "Se endring");
        assert_eq!(Working.label(Norwegian, 1, 0), "Se forespørsel");
        assert_eq!(Working.label(English, 0, 0), "Working…");
        assert_eq!(Stopping.label(English, 1, 0), "Stopping…");
        assert_eq!(Error.label(English, 0, 1), "Error");
    }

    #[test]
    fn available_agent_clears_only_its_missing_notice() {
        let notice = "Codex is not installed.".to_string();
        let mut missing = Some(notice.clone());
        let mut status = AgentStatus::Error;
        let mut error = Some(notice);
        let mut picker_open = true;
        clear_missing_notice(&mut missing, &mut status, &mut error, &mut picker_open);
        assert!(missing.is_none());
        assert!(status == AgentStatus::Idle);
        assert!(error.is_none());
        assert!(!picker_open);

        let mut missing = Some("Codex is not installed.".to_string());
        let mut status = AgentStatus::Error;
        let mut error = Some("Agent error: session failed".to_string());
        let mut picker_open = true;
        clear_missing_notice(&mut missing, &mut status, &mut error, &mut picker_open);
        assert!(missing.is_none());
        assert!(status == AgentStatus::Error);
        assert_eq!(error.as_deref(), Some("Agent error: session failed"));
        assert!(picker_open);
    }

    #[test]
    fn only_protocol_mediated_writes_are_described_as_reviewed() {
        let notice = review_notice(Language::English);
        assert!(notice.contains("requested through ACP"));
        assert!(notice.contains("directly"));
        assert!(review_notice(Language::Norwegian).contains("direkte"));
    }

    #[test]
    fn changing_vaults_keeps_drafts_separate_and_does_not_restore_sent_text() {
        let mut drafts = Default::default();
        let a = Some(PathBuf::from("Private"));
        let b = Some(PathBuf::from("Work"));
        assert_eq!(
            switch_draft(&mut drafts, a.clone(), b.clone(), "Private note".into()),
            ""
        );
        assert_eq!(
            switch_draft(&mut drafts, b.clone(), a.clone(), "Work note".into()),
            "Private note"
        );
        assert_eq!(
            switch_draft(&mut drafts, a.clone(), b.clone(), String::new()),
            "Work note"
        );
        assert_eq!(switch_draft(&mut drafts, b, a, String::new()), "");
        assert!(drafts.is_empty());
    }

    #[test]
    fn excerpt_keeps_the_existing_question_separate_from_the_quote() {
        assert_eq!(
            excerpt_insertion("Help", "one\ntwo", "", 0),
            "Help\n\n> one\n> two\n\n"
        );
        assert_eq!(
            excerpt_insertion("Help", "one", "intro", 5),
            "\n\n> one\n\n"
        );
        assert_eq!(
            excerpt_insertion("Help", "one", "intro\n", 6),
            "\n> one\n\n"
        );
        assert_eq!(excerpt_insertion("Help", "one", "intro", 0), "> one\n\n");
    }

    #[test]
    fn context_disambiguates_files_and_preserves_extensions() {
        let root = Path::new("/test");
        assert_eq!(
            context_label(Some(root), &root.join("A").join("Map.md")),
            "A/Map.md".replace('/', std::path::MAIN_SEPARATOR_STR)
        );
        assert_eq!(
            context_label(Some(root), &root.join("B").join("Map.svg")),
            "B/Map.svg".replace('/', std::path::MAIN_SEPARATOR_STR)
        );
        assert_eq!(context_label(None, &root.join("Draft.md")), "Draft.md");
    }

    #[test]
    fn active_context_follows_tabs_and_keeps_dismissed_notes_removed() {
        let opening = PathBuf::from("/vault/Opening.md");
        let neighbor = PathBuf::from("/vault/Neighbor.md");
        let extra = PathBuf::from("/vault/Extra.md");
        let explicit = HashSet::from([extra.clone()]);
        let dismissed = HashSet::from([opening.clone()]);
        let mut context = vec![opening.clone(), extra.clone()];

        merge_active_context(
            &mut context,
            Some(Path::new(&opening)),
            Some(Path::new(&neighbor)),
            &explicit,
            &dismissed,
        );
        assert_eq!(context, vec![neighbor.clone(), extra.clone()]);

        merge_active_context(
            &mut context,
            Some(Path::new(&neighbor)),
            Some(Path::new(&opening)),
            &explicit,
            &dismissed,
        );
        assert_eq!(context, vec![extra.clone()]);

        merge_active_context(
            &mut context,
            Some(Path::new(&opening)),
            Some(Path::new(&neighbor)),
            &explicit,
            &dismissed,
        );
        assert_eq!(context, vec![neighbor, extra]);
    }
}
