use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

pub const MAX_FRAME_BYTES: usize = 1024 * 1024;
const STDERR_TAIL_BYTES: usize = 8 * 1024;
pub const MAX_MODEL_CHOICES: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelChoice {
    pub value: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelState {
    pub config_id: Option<String>,
    pub choices: Vec<ModelChoice>,
    pub selected: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingModelSwitch {
    pub request_id: u64,
    pub requested_model_id: String,
    pub config_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelSelection {
    pub state: ModelState,
    pub pending: Option<PendingModelSwitch>,
}

impl ModelSelection {
    pub fn begin(&mut self, request_id: u64, requested_model_id: String) -> bool {
        if self.pending.is_some() {
            return false;
        }
        self.pending = Some(PendingModelSwitch {
            request_id,
            requested_model_id,
            config_id: self.state.config_id.clone(),
        });
        true
    }

    pub fn complete(&mut self, request_id: u64, selected: Option<String>) -> bool {
        let Some(pending) = self.pending.as_ref() else {
            return false;
        };
        if pending.request_id != request_id {
            return false;
        }
        self.pending = None;
        if let Some(selected) = selected {
            self.state.selected = Some(selected);
        }
        true
    }

    pub fn fail(&mut self, request_id: u64) -> bool {
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.request_id == request_id)
        {
            self.pending = None;
            true
        } else {
            false
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

pub fn can_prompt(
    ready: bool,
    has_process: bool,
    has_session: bool,
    stopping: bool,
    model_switch_pending: bool,
    has_usable_model: bool,
    prompt: &str,
) -> bool {
    ready
        && has_process
        && has_session
        && !stopping
        && !model_switch_pending
        && has_usable_model
        && !prompt.trim().is_empty()
}

pub fn can_select_agent(has_process: bool) -> bool {
    !has_process
}

pub fn model_state_from_session(result: &Value) -> ModelState {
    if let Some(options) = result.get("configOptions").and_then(Value::as_array) {
        if let Some(state) = model_state_from_config_options(options) {
            return state;
        }
    }
    let Some(models) = result.get("models") else {
        return ModelState::default();
    };
    let Some(available) = models.get("availableModels").and_then(Value::as_array) else {
        return ModelState::default();
    };
    let mut choices = Vec::new();
    let mut seen = HashSet::new();
    for model in available {
        let (Some(value), Some(name)) = (
            model.get("modelId").and_then(Value::as_str),
            model.get("name").and_then(Value::as_str),
        ) else {
            continue;
        };
        push_model_choice(&mut choices, &mut seen, value, name);
    }
    ModelState {
        config_id: None,
        choices,
        selected: models
            .get("currentModelId")
            .and_then(Value::as_str)
            .map(str::to_owned),
    }
}

pub fn model_state_from_config_options(options: &[Value]) -> Option<ModelState> {
    let config = options.iter().find(|option| {
        option.get("type").and_then(Value::as_str) == Some("select")
            && (option.get("category").and_then(Value::as_str) == Some("model")
                || option.get("id").and_then(Value::as_str) == Some("model"))
    })?;
    let config_id = config.get("id").and_then(Value::as_str)?.to_owned();
    let mut choices = Vec::new();
    let mut seen = HashSet::new();
    if let Some(options) = config.get("options").and_then(Value::as_array) {
        flatten_model_options(options, &mut choices, &mut seen);
    }
    Some(ModelState {
        config_id: Some(config_id),
        choices,
        selected: config
            .get("currentValue")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

fn flatten_model_options(
    options: &[Value],
    choices: &mut Vec<ModelChoice>,
    seen: &mut HashSet<String>,
) {
    for option in options {
        if let (Some(value), Some(name)) = (
            option.get("value").and_then(Value::as_str),
            option.get("name").and_then(Value::as_str),
        ) {
            push_model_choice(choices, seen, value, name);
        } else if let Some(grouped) = option.get("options").and_then(Value::as_array) {
            flatten_model_options(grouped, choices, seen);
        }
    }
}

fn push_model_choice(
    choices: &mut Vec<ModelChoice>,
    seen: &mut HashSet<String>,
    value: &str,
    name: &str,
) {
    if !value.is_empty() && !name.is_empty() && seen.insert(value.to_owned()) {
        choices.push(ModelChoice {
            value: value.to_owned(),
            name: name.to_owned(),
        });
    }
}

pub fn allowed_model_choices(state: &ModelState, xai_only: bool) -> Vec<ModelChoice> {
    state
        .choices
        .iter()
        .filter(|choice| !xai_only || choice.value.starts_with("xai/"))
        .take(MAX_MODEL_CHOICES)
        .cloned()
        .collect()
}

pub fn has_usable_model(state: &ModelState, xai_only: bool) -> bool {
    !xai_only
        || state.selected.as_ref().is_some_and(|selected| {
            state.choices.iter().any(|choice| {
                choice.value.as_str() == selected.as_str() && choice.value.starts_with("xai/")
            })
        })
}

pub fn selected_model_name(state: &ModelState, xai_only: bool) -> Option<&str> {
    let selected = state.selected.as_deref()?;
    state
        .choices
        .iter()
        .find(|choice| choice.value == selected && (!xai_only || choice.value.starts_with("xai/")))
        .map(|choice| choice.name.as_str())
}

pub fn model_switch_request(
    request_id: u64,
    session_id: &str,
    config_id: Option<&str>,
    model_id: &str,
) -> Value {
    match config_id {
        Some(config_id) => rpc_request(
            request_id,
            "session/set_config_option",
            json!({"sessionId":session_id,"configId":config_id,"value":model_id}),
        ),
        None => rpc_request(
            request_id,
            "session/set_model",
            json!({"sessionId":session_id,"modelId":model_id}),
        ),
    }
}

pub fn config_result_model_value(result: &Value, config_id: &str) -> Option<String> {
    let option = result
        .get("configOptions")
        .and_then(Value::as_array)
        .and_then(|options| {
            options
                .iter()
                .find(|option| option.get("id").and_then(Value::as_str) == Some(config_id))
        })
        .or_else(|| {
            result
                .get("configOption")
                .filter(|option| option.get("id").and_then(Value::as_str) == Some(config_id))
        })
        .or_else(|| {
            (result.get("id").and_then(Value::as_str) == Some(config_id)).then_some(result)
        })?;
    option
        .get("currentValue")
        .or_else(|| option.get("value"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

pub fn session_update<'a>(params: &'a Value, session_id: &str) -> Option<&'a Value> {
    if params.get("sessionId").and_then(Value::as_str) != Some(session_id) {
        return None;
    }
    params.get("update")
}

pub fn config_options_update(update: &Value) -> Option<&[Value]> {
    (update.get("sessionUpdate").and_then(Value::as_str) == Some("config_option_update"))
        .then(|| {
            update
                .get("configOptions")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
        })
        .flatten()
}

pub struct AgentProcess {
    child: Mutex<Child>,
    outgoing: SyncSender<String>,
    incoming: Mutex<Receiver<Result<Value, String>>>,
    next_id: AtomicU64,
    stderr: Arc<Mutex<VecDeque<u8>>>,
    stopped: AtomicBool,
}

impl AgentProcess {
    pub fn spawn(program: &str, args: &[String], cwd: &Path) -> io::Result<Arc<Self>> {
        let mut child = agent_command(program, args, cwd, Some(agent_search_path()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("agent stdin was not piped"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("agent stdout was not piped"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("agent stderr was not piped"))?;
        let (out_tx, out_rx) = mpsc::sync_channel::<String>(64);
        let (in_tx, in_rx) = mpsc::sync_channel::<Result<Value, String>>(256);
        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_TAIL_BYTES)));

        thread::spawn(move || {
            let mut stdin = stdin;
            while let Ok(line) = out_rx.recv() {
                if stdin.write_all(line.as_bytes()).is_err()
                    || stdin.write_all(b"\n").is_err()
                    || stdin.flush().is_err()
                {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = Vec::new();
            loop {
                line.clear();
                match reader
                    .by_ref()
                    .take((MAX_FRAME_BYTES + 1) as u64)
                    .read_until(b'\n', &mut line)
                {
                    Ok(0) => break,
                    Ok(_) if line.len() > MAX_FRAME_BYTES => {
                        let _ = in_tx.send(Err(format!(
                            "agent message exceeds the {MAX_FRAME_BYTES}-byte limit"
                        )));
                        break;
                    }
                    Ok(_) => {
                        while matches!(line.last(), Some(b'\n' | b'\r')) {
                            line.pop();
                        }
                        if line.is_empty() {
                            continue;
                        }
                        let parsed = serde_json::from_slice(&line)
                            .map_err(|error| format!("invalid agent JSON-RPC message: {error}"));
                        if in_tx.send(parsed).is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = in_tx.send(Err(format!("could not read agent output: {error}")));
                        break;
                    }
                }
            }
        });
        let stderr_writer = stderr_tail.clone();
        thread::spawn(move || {
            let mut stderr = stderr;
            let mut buffer = [0; 1024];
            loop {
                match stderr.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        if let Ok(mut tail) = stderr_writer.lock() {
                            for byte in &buffer[..count] {
                                if tail.len() == STDERR_TAIL_BYTES {
                                    tail.pop_front();
                                }
                                tail.push_back(*byte);
                            }
                        }
                    }
                }
            }
        });

        Ok(Arc::new(Self {
            child: Mutex::new(child),
            outgoing: out_tx,
            incoming: Mutex::new(in_rx),
            next_id: AtomicU64::new(1),
            stderr: stderr_tail,
            stopped: AtomicBool::new(false),
        }))
    }

    pub fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn send(&self, message: Value) -> Result<(), String> {
        let line = serde_json::to_string(&message).map_err(|error| error.to_string())?;
        if line.len() > MAX_FRAME_BYTES {
            return Err(format!(
                "outgoing agent message exceeds the {MAX_FRAME_BYTES}-byte limit"
            ));
        }
        self.outgoing
            .try_send(line)
            .map_err(|error| format!("could not send message to agent: {error}"))
    }

    pub fn try_recv(&self) -> Result<Option<Value>, String> {
        let receiver = self
            .incoming
            .lock()
            .map_err(|_| "agent message queue was poisoned".to_string())?;
        match receiver.try_recv() {
            Ok(message) => message.map(Some),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Ok(None),
        }
    }

    pub fn stderr_tail(&self) -> String {
        self.stderr
            .lock()
            .map(|tail| {
                String::from_utf8_lossy(&tail.iter().copied().collect::<Vec<_>>())
                    .trim()
                    .to_string()
            })
            .unwrap_or_default()
    }

    pub fn try_wait(&self) -> io::Result<Option<std::process::ExitStatus>> {
        self.child
            .lock()
            .map_err(|_| io::Error::other("agent process lock was poisoned"))?
            .try_wait()
    }

    pub fn stop(&self) {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// PATH that agent processes run with. Spawning and install detection both
/// use it, so an agent shown as installed is one that spawning can find.
pub fn agent_search_path() -> OsString {
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        if let Some(path) =
            crate::terminal_session::build_macos_path(&inherited, &home, Path::is_dir)
        {
            return path;
        }
    }
    inherited
}

/// Programs that fetch and run any package on demand, so finding one says
/// nothing about whether a particular agent is installed.
const LAUNCHERS: &[&str] = &["npx", "bunx", "pnpx", "uvx"];

/// Finds `program` with stat calls only: an absolute path must be an
/// executable file, and a bare name must be one in a `search_path` directory.
pub fn resolve_program(program: &str, search_path: &std::ffi::OsStr) -> Option<PathBuf> {
    // A manifest that came with the vault is looked up before anyone chooses it.
    if crate::native_path::names_a_server(program) {
        return None;
    }
    let program_path = Path::new(program);
    if program_path.is_absolute() {
        return is_executable_file(program_path).then(|| program_path.to_path_buf());
    }
    if program_path.components().count() != 1 {
        return None;
    }
    // Windows runs `name.exe`, or the `name.cmd` that npm installs. The file
    // beside it without an ending is for other shells.
    let endings: &[&str] = if cfg!(windows) && program_path.extension().is_none() {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    std::env::split_paths(search_path)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| {
            endings
                .iter()
                .map(move |ending| dir.join(format!("{program}{ending}")))
        })
        .find(|candidate| is_executable_file(candidate))
}

/// A built-in preset is installed when its own CLI or ACP adapter resolves.
/// A launcher never counts on its own.
pub fn preset_installed(program: &str, search_path: &std::ffi::OsStr) -> bool {
    !LAUNCHERS.contains(&program) && resolve_program(program, search_path).is_some()
}

/// An execute bit is not enough: it may belong to another user or be denied
/// by an ACL, so ask the kernel whether this process may execute the file.
#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    path.metadata().is_ok_and(|metadata| metadata.is_file())
        && std::ffi::CString::new(path.as_os_str().as_bytes())
            .is_ok_and(|path| unsafe { libc::access(path.as_ptr(), libc::X_OK) } == 0)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file() || path.with_extension("exe").is_file()
}

fn agent_command(program: &str, args: &[String], cwd: &Path, path: Option<OsString>) -> Command {
    // By name alone Windows finds only .exe files.
    #[cfg(windows)]
    let found = path
        .as_deref()
        .and_then(|path| resolve_program(program, path));
    #[cfg(windows)]
    let program = found.as_deref().unwrap_or(Path::new(program));
    let mut command = Command::new(program);
    command.args(args).current_dir(cwd);
    // Windows opens a console window for each agent when the app has none.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
    if let Some(path) = path {
        command.env("PATH", path);
    }
    command
}

impl Drop for AgentProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
pub fn parse_frame(frame: &[u8]) -> Result<Value, serde_json::Error> {
    serde_json::from_slice(frame)
}

#[cfg(test)]
pub fn encode_frame(message: &Value) -> Result<Vec<u8>, serde_json::Error> {
    let mut frame = serde_json::to_vec(message)?;
    frame.push(b'\n');
    Ok(frame)
}

pub fn rpc_request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}

pub fn rpc_notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","method":method,"params":params})
}

pub fn rpc_result(id: Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

pub fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

pub fn initialize_params() -> Value {
    json!({
        "protocolVersion": 1,
        "clientInfo": {"name": "Rista", "version": env!("CARGO_PKG_VERSION")},
        "clientCapabilities": {
            "fs": {"readTextFile": true, "writeTextFile": true},
            "terminal": false
        }
    })
}

pub fn session_new_params(cwd: &Path) -> Value {
    json!({"cwd":crate::native_path::desktop(cwd),"mcpServers":[]})
}

pub fn prompt_content(text: &str, paths: &[PathBuf]) -> Vec<Value> {
    let mut content = vec![json!({"type":"text","text":text})];
    for path in paths {
        let Ok(url) = url::Url::from_file_path(path) else {
            continue;
        };
        content.push(json!({
            "type": "resource_link",
            "uri": url.as_str(),
            "name": path.file_name().unwrap_or_default().to_string_lossy(),
            "mimeType": mime_type(path)
        }));
    }
    content
}

fn mime_type(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("md" | "markdown") => "text/markdown",
        Some("txt") => "text/plain",
        Some("json") => "application/json",
        Some("rs") => "text/x-rust",
        Some("py") => "text/x-python",
        _ => "text/plain",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCallContent {
    pub text: String,
    pub diff: Option<(String, String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub title: String,
    pub status: String,
    pub content: Vec<ToolCallContent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanEntry {
    pub content: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscriptItem {
    User(String),
    Message(String),
    Thought(String),
    Tool(String),
    Plan,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateState {
    pub transcript: Vec<TranscriptItem>,
    pub tools: Vec<ToolCall>,
    pub plan: Vec<PlanEntry>,
}

pub fn reduce_update(state: &mut UpdateState, update: &Value) {
    let Some(kind) = update.get("sessionUpdate").and_then(Value::as_str) else {
        return;
    };
    match kind {
        "agent_message_chunk" => {
            let text = content_text(update.get("content"));
            if text.is_empty() {
                return;
            }
            match state.transcript.last_mut() {
                Some(TranscriptItem::Message(existing)) => existing.push_str(&text),
                _ => state.transcript.push(TranscriptItem::Message(text)),
            }
        }
        "agent_thought_chunk" => {
            let text = content_text(update.get("content"));
            if text.is_empty() {
                return;
            }
            match state.transcript.last_mut() {
                Some(TranscriptItem::Thought(existing)) => existing.push_str(&text),
                _ => state.transcript.push(TranscriptItem::Thought(text)),
            }
        }
        "tool_call" | "tool_call_update" => {
            let id_field = "toolCallId";
            let Some(id) = update.get(id_field).and_then(Value::as_str) else {
                return;
            };
            let index = state.tools.iter().position(|call| call.id == id);
            let new_call = ToolCall {
                id: id.to_string(),
                title: update
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("Tool")
                    .to_string(),
                status: update
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("pending")
                    .to_string(),
                content: tool_contents(update.get("content")),
            };
            if let Some(index) = index {
                let existing = &mut state.tools[index];
                if update.get("title").is_some() {
                    existing.title = new_call.title;
                }
                if update.get("status").is_some() {
                    existing.status = new_call.status;
                }
                if update.get("content").is_some() {
                    existing.content = new_call.content;
                }
            } else {
                state.tools.push(new_call);
                state.transcript.push(TranscriptItem::Tool(id.to_string()));
            }
        }
        "plan" => {
            state.plan = update
                .get("entries")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|entry| {
                    Some(PlanEntry {
                        content: entry.get("content")?.as_str()?.to_string(),
                        status: entry
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or("pending")
                            .to_string(),
                    })
                })
                .collect();
            if !state
                .transcript
                .iter()
                .any(|item| matches!(item, TranscriptItem::Plan))
            {
                state.transcript.push(TranscriptItem::Plan);
            }
        }
        _ => {}
    }
}

fn content_text(content: Option<&Value>) -> String {
    content
        .and_then(|content| content.get("text"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn tool_contents(content: Option<&Value>) -> Vec<ToolCallContent> {
    content
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|item| {
            let diff = item
                .get("diff")
                .or_else(|| (item.get("type")?.as_str()? == "diff").then_some(item));
            if let Some(diff) = diff {
                ToolCallContent {
                    text: String::new(),
                    diff: Some((
                        diff.get("path")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        diff.get("oldText")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        diff.get("newText")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )),
                }
            } else {
                ToolCallContent {
                    text: item
                        .get("content")
                        .and_then(|content| content.get("text"))
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    diff: None,
                }
            }
        })
        .collect()
}

/// One file an accepted agent write changed. `before` is `None` when the
/// write created the file; `after` is the exact bytes written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedChange {
    pub path: PathBuf,
    pub before: Option<Vec<u8>>,
    pub after: Vec<u8>,
}

/// Re-checks, at undo time, that every recorded path still resolves to
/// itself inside the vault. A file or parent folder swapped for a symlink
/// since the edit was accepted fails here, before any write.
pub fn guard_undo_paths(root: &Path, changes: &[AppliedChange]) -> Result<(), PathBuf> {
    for change in changes {
        match guard_vault_path(root, &change.path) {
            Ok(resolved) if resolved == change.path => {}
            _ => return Err(change.path.clone()),
        }
    }
    Ok(())
}

/// Checks that every change of one agent turn can be undone. Changes are
/// replayed newest first against the current content of each file (`current`
/// returns `None` for a missing file). On success the result is the undo
/// order; otherwise it lists the files that changed since, so nothing is
/// clobbered.
pub fn plan_undo(
    changes: &[AppliedChange],
    current: impl Fn(&Path) -> Option<Vec<u8>>,
) -> Result<Vec<usize>, Vec<PathBuf>> {
    let mut simulated: std::collections::HashMap<&Path, Option<Vec<u8>>> = Default::default();
    let mut blocked: Vec<PathBuf> = Vec::new();
    let mut order = Vec::new();
    for (index, change) in changes.iter().enumerate().rev() {
        let state = simulated
            .entry(change.path.as_path())
            .or_insert_with(|| current(&change.path));
        if state.as_deref() != Some(change.after.as_slice()) && !blocked.contains(&change.path) {
            blocked.push(change.path.clone());
        }
        *state = change.before.clone();
        order.push(index);
    }
    if blocked.is_empty() {
        Ok(order)
    } else {
        Err(blocked)
    }
}

/// `812 B`, `3.4 KB`, `1.2 MB`: a rough size for an attached file.
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / KB)
    } else {
        format!("{:.1} MB", bytes as f64 / (KB * KB))
    }
}

/// The common ways an agent fails to start, each with one short bilingual
/// line that names the fix. The raw stderr or protocol message stays in
/// the details.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    Exited,
    Auth,
    Handshake,
}

impl FailureKind {
    pub fn text(self, language: crate::settings::Language) -> &'static str {
        match self {
            Self::Exited => language.text(
                "The agent closed right away. Check that it is installed, then sign in to it.",
                "Agenten stoppet med en gang. Sjekk at den er installert, og logg inn i den.",
            ),
            Self::Auth => language.text(
                "The agent needs you to sign in. Log in from a terminal, then start a new conversation.",
                "Agenten krever innlogging. Logg inn i et terminalvindu, og start en ny samtale.",
            ),
            Self::Handshake => language.text(
                "Could not connect to the agent. Update it, and check that it speaks ACP.",
                "Kunne ikke koble til agenten. Oppdater den, og sjekk at den støtter ACP.",
            ),
        }
    }
}

/// True when `text` hints that the agent wants a login.
pub fn looks_like_auth(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    [
        "login",
        "log in",
        "log-in",
        "sign in",
        "sign-in",
        "authenticat",
        "unauthorized",
        "auth required",
        "auth_required",
    ]
    .iter()
    .any(|hint| text.contains(hint))
}

/// Picks the failure kind for a process that exited, or a handshake that
/// failed. `connecting` is true until the session exists. Returns `None`
/// for failures with no friendly line.
pub fn classify_failure(connecting: bool, handshake: bool, raw: &str) -> Option<FailureKind> {
    if looks_like_auth(raw) {
        Some(FailureKind::Auth)
    } else if handshake {
        Some(FailureKind::Handshake)
    } else if connecting {
        Some(FailureKind::Exited)
    } else {
        None
    }
}

pub fn guard_vault_path(root: &Path, candidate: &Path) -> io::Result<PathBuf> {
    if !candidate.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "agent file paths must be absolute",
        ));
    }
    let root = root.canonicalize()?;
    let resolved = match candidate.canonicalize() {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let parent = candidate.parent().ok_or_else(|| {
                io::Error::new(io::ErrorKind::PermissionDenied, "file path has no parent")
            })?;
            let name = candidate.file_name().ok_or_else(|| {
                io::Error::new(io::ErrorKind::PermissionDenied, "file path has no filename")
            })?;
            parent.canonicalize()?.join(name)
        }
        Err(error) => return Err(error),
    };
    if !resolved.starts_with(&root) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "agent file path escapes the vault",
        ));
    }
    Ok(resolved)
}

pub fn read_text_file(
    root: &Path,
    candidate: &Path,
    line: Option<usize>,
    limit: Option<usize>,
    open_buffers: &HashMap<PathBuf, String>,
) -> io::Result<String> {
    let path = guard_vault_path(root, candidate)?;
    let text = if let Some(text) = open_buffers.get(&path) {
        text.clone()
    } else {
        std::fs::read_to_string(path)?
    };
    Ok(slice_lines(&text, line, limit))
}

pub fn slice_lines(text: &str, line: Option<usize>, limit: Option<usize>) -> String {
    let lines = text.lines().collect::<Vec<_>>();
    let start = line.unwrap_or(1).max(1).saturating_sub(1).min(lines.len());
    let end = limit
        .map(|limit| start.saturating_add(limit))
        .unwrap_or(lines.len())
        .min(lines.len());
    let mut result = lines[start..end].join("\n");
    if end == lines.len() && text.ends_with('\n') && !result.is_empty() {
        result.push('\n');
    }
    result
}

/// The lines that differ, as a patch without the lines around them. Below its
/// first three lines, a line that begins with `@@` leads to the next place.
pub fn simple_diff(path: &str, old_text: &str, new_text: &str) -> String {
    let old = old_text.lines().collect::<Vec<_>>();
    let new = new_text.lines().collect::<Vec<_>>();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    if prefix == old.len() && prefix == new.len() {
        return String::new();
    }
    let old = &old[..old.len() - suffix];
    let new = &new[..new.len() - suffix];
    let places = changed_places(&old[prefix..], &new[prefix..])
        .unwrap_or_else(|| vec![(0..old.len() - prefix, 0..new.len() - prefix)]);
    let mut diff = format!("--- {path}\n+++ {path}\n");
    for (removed, added) in places {
        let removed = prefix + removed.start..prefix + removed.end;
        let added = prefix + added.start..prefix + added.end;
        // Where a side has no line, the number is that of the line above.
        diff.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            removed.start + usize::from(!removed.is_empty()),
            removed.len(),
            added.start + usize::from(!added.is_empty()),
            added.len()
        ));
        for (sign, lines) in [('-', &old[removed]), ('+', &new[added])] {
            for line in lines {
                diff.push(sign);
                diff.push_str(line);
                diff.push('\n');
            }
        }
    }
    diff
}

/// How many steps `changed_places` may take, which is some ten milliseconds.
/// They are enough for about 2800 removed and added lines, however long the
/// note is.
const DIFF_STEPS: usize = 4_000_000;

/// The places where lines of `old` were removed and lines of `new` added, as
/// few lines as can be. `None` when it takes too long to find them.
fn changed_places(old: &[&str], new: &[&str]) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    // Myers' algorithm. `rounds[d][i]` is the furthest line of `old` that can be
    // reached with `d` changes when `i` of them are removals. At line `x` of
    // `old` one is then at line `x + d - 2 * i` of `new`.
    let mut rounds: Vec<Vec<usize>> = Vec::new();
    // Where one more change leads from the round before, and whether it is an
    // added line. The other choice is a removed one.
    let change = |before: &[usize], i: usize| {
        let added = before.get(i).copied();
        let removed = i.checked_sub(1).map(|i| before[i] + 1);
        (added.max(removed).unwrap_or(0), added >= removed)
    };
    let mut steps = 0;
    'search: loop {
        let d = rounds.len();
        let mut round = Vec::with_capacity(d + 1);
        for i in 0..=d {
            let mut x = rounds.last().map_or(0, |before| change(before, i).0);
            let mut y = x + d - 2 * i;
            while x < old.len() && y < new.len() && old[x] == new[y] {
                (x, y) = (x + 1, y + 1);
                steps += 1;
            }
            if x >= old.len() && y >= new.len() {
                break 'search;
            }
            steps += 1;
            if steps > DIFF_STEPS {
                return None;
            }
            round.push(x);
        }
        rounds.push(round);
    }
    // The way back, one change at a time.
    let mut places: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let (mut x, mut y) = (old.len(), new.len());
    for (d, before) in rounds.iter().enumerate().rev() {
        let d = d + 1;
        let i = (x + d - y) / 2;
        let (after, added) = change(before, i);
        let after = (after, after + d - 2 * i);
        (x, y) = match added {
            true => (after.0, after.1 - 1),
            false => (after.0 - 1, after.1),
        };
        match places.last_mut() {
            // Nothing stayed between this change and the one below it.
            Some((old, new)) if (old.start, new.start) == after => (old.start, new.start) = (x, y),
            _ => places.push((x..after.0, y..after.1)),
        }
    }
    places.reverse();
    Some(places)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "rista-agent-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).expect("create temporary test directory");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn frames_round_trip_as_json_lines() {
        let message = rpc_request(7, "session/prompt", json!({"text":"hello"}));
        let frame = encode_frame(&message).expect("encode frame");
        assert!(frame.ends_with(b"\n"));
        assert_eq!(parse_frame(&frame).expect("parse frame"), message);
    }

    #[test]
    fn builds_acp_initialization_session_and_resource_link_prompts() {
        let temp = TempDir::new();
        let path = temp.0.join("note.md");
        let init = initialize_params();
        assert_eq!(init["protocolVersion"], 1);
        assert_eq!(init["clientCapabilities"]["fs"]["readTextFile"], true);
        assert_eq!(init["clientCapabilities"]["terminal"], false);
        assert_eq!(
            session_new_params(&temp.0)["cwd"],
            temp.0.to_string_lossy().as_ref()
        );
        let prompt = prompt_content("Review this", std::slice::from_ref(&path));
        assert_eq!(prompt[0]["type"], "text");
        assert_eq!(prompt[1]["type"], "resource_link");
        assert!(prompt[1]["uri"].as_str().unwrap().starts_with("file:"));
    }

    #[test]
    fn discovers_config_and_legacy_models_without_inventing_choices() {
        let config = model_state_from_session(&json!({
            "configOptions": [
                {"id":"reasoning","type":"select","options":[{"name":"Fast","value":"fast"}]},
                {
                    "id":"model","category":"model","type":"select","currentValue":"vendor/a",
                    "options":[
                        {"name":"Vendor A","value":"vendor/a"},
                        {"groupName":"Other","options":[
                            {"name":"Vendor B","value":"vendor/b"},
                            {"name":"Duplicate vendor A","value":"vendor/a"},
                            {"name":"Malformed","id":"missing-value"},
                            {"name":"Vendor C","value":"vendor/c"}
                        ]}
                    ]
                }
            ]
        }));
        assert_eq!(config.config_id.as_deref(), Some("model"));
        assert_eq!(config.selected.as_deref(), Some("vendor/a"));
        assert_eq!(
            config
                .choices
                .iter()
                .map(|choice| choice.value.as_str())
                .collect::<Vec<_>>(),
            ["vendor/a", "vendor/b", "vendor/c"]
        );

        let legacy = model_state_from_session(&json!({
            "models": {
                "availableModels": [
                    {"modelId":"legacy/a","name":"Legacy A"},
                    {"modelId":"legacy/a","name":"Duplicate legacy A"},
                    {"name":"Malformed"}
                ],
                "currentModelId":"legacy/a"
            }
        }));
        assert_eq!(legacy.config_id, None);
        assert_eq!(legacy.choices.len(), 1);
        assert_eq!(legacy.choices[0].value, "legacy/a");
        assert_eq!(legacy.choices[0].name, "Legacy A");
        assert_eq!(legacy.selected.as_deref(), Some("legacy/a"));
        assert_eq!(
            model_state_from_session(&json!({"models":{"other":true}})),
            ModelState::default()
        );
        assert_eq!(
            model_state_from_session(&json!({"configOptions":[{"id":"unknown","type":"select"}]})),
            ModelState::default()
        );
    }

    #[test]
    fn grok_model_filter_requires_an_advertised_xai_selection() {
        let state = model_state_from_session(&json!({
            "models":{
                "availableModels":[
                    {"modelId":"openai/gpt-4o","name":"Other provider"},
                    {"modelId":"xai/grok-3","name":"Grok 3"}
                ],
                "currentModelId":"openai/gpt-4o"
            }
        }));
        let choices = allowed_model_choices(&state, true);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].value, "xai/grok-3");
        assert!(!choices.iter().any(|choice| choice.value == "openai/gpt-4o"));
        assert!(allowed_model_choices(&ModelState::default(), true).is_empty());
        assert!(!has_usable_model(&state, true));
        assert!(!has_usable_model(&ModelState::default(), true));
        let no_xai = model_state_from_session(&json!({
            "models":{"availableModels":[{"modelId":"openai/gpt-4o","name":"Other"}],
                "currentModelId":"openai/gpt-4o"}
        }));
        assert!(allowed_model_choices(&no_xai, true).is_empty());
        assert!(!has_usable_model(&no_xai, true));
        assert!(has_usable_model(&ModelState::default(), false));
        let mut selected_xai = state.clone();
        selected_xai.selected = Some("xai/grok-3".into());
        assert!(has_usable_model(&selected_xai, true));
        assert_eq!(allowed_model_choices(&state, false).len(), 2);
    }

    #[test]
    fn xai_filter_precedes_display_cap_and_keeps_full_selection_validation() {
        let many: Vec<_> = (0..70)
            .map(
                |index| json!({"modelId":format!("other/{index}"),"name":format!("Other {index}")}),
            )
            .chain(std::iter::once(json!({"modelId":"xai/last","name":"Grok"})))
            .collect();
        let state = model_state_from_session(&json!({
            "models":{"availableModels":many,"currentModelId":"xai/last"}
        }));
        assert_eq!(allowed_model_choices(&state, true).len(), 1);
        assert!(has_usable_model(&state, true));
        let grouped: Vec<_> = (0..70)
            .map(|index| json!({"name":format!("Other {index}"),"value":format!("other/{index}")}))
            .chain(std::iter::once(json!({"name":"Grok","value":"xai/last"})))
            .collect();
        let config = model_state_from_config_options(&[json!({
            "id":"model","type":"select","category":"model","currentValue":"xai/last",
            "options":[{"name":"Providers","options":grouped}]
        })])
        .unwrap();
        assert_eq!(allowed_model_choices(&config, true).len(), 1);
        let many_xai = ModelState {
            choices: (0..70)
                .map(|index| ModelChoice {
                    value: format!("xai/{index}"),
                    name: format!("Grok {index}"),
                })
                .collect(),
            selected: Some("xai/69".into()),
            ..ModelState::default()
        };
        assert_eq!(
            allowed_model_choices(&many_xai, true).len(),
            MAX_MODEL_CHOICES
        );
        assert!(has_usable_model(&many_xai, true));
        assert_eq!(selected_model_name(&many_xai, true), Some("Grok 69"));
    }

    #[test]
    fn config_option_update_uses_documented_session_update_envelope() {
        let params = json!({
            "sessionId":"active",
            "update":{"sessionUpdate":"config_option_update","configOptions":[
                {"id":"model","type":"select","category":"model","currentValue":"xai/grok",
                 "options":[{"name":"Grok","value":"xai/grok"}]}
            ]}
        });
        let update = session_update(&params, "active").unwrap();
        let options = config_options_update(update).unwrap();
        let replacement = model_state_from_config_options(options).unwrap();
        assert_eq!(replacement.selected.as_deref(), Some("xai/grok"));
        assert!(session_update(&params, "other").is_none());
        let stream = json!({"sessionId":"active","update":{
            "sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hello"}
        }});
        let stream_update = session_update(&stream, "active").unwrap();
        assert!(config_options_update(stream_update).is_none());
        let mut stream_state = UpdateState::default();
        reduce_update(&mut stream_state, stream_update);
        assert_eq!(
            stream_state.transcript,
            vec![TranscriptItem::Message("hello".into())]
        );
    }

    #[test]
    fn model_switch_requests_and_selection_state_are_safe() {
        assert_eq!(
            model_switch_request(4, "session", Some("model"), "xai/grok-3"),
            rpc_request(
                4,
                "session/set_config_option",
                json!({"sessionId":"session","configId":"model","value":"xai/grok-3"})
            )
        );
        assert_eq!(
            model_switch_request(5, "session", None, "legacy/model"),
            rpc_request(
                5,
                "session/set_model",
                json!({"sessionId":"session","modelId":"legacy/model"})
            )
        );
        let mut selection = ModelSelection {
            state: ModelState {
                config_id: Some("model".into()),
                choices: Vec::new(),
                selected: Some("previous".into()),
            },
            pending: None,
        };
        assert!(selection.begin(8, "requested".into()));
        assert!(!selection.begin(9, "other".into()));
        assert!(!selection.complete(9, Some("wrong".into())));
        assert!(selection.fail(8));
        assert_eq!(selection.state.selected.as_deref(), Some("previous"));
        assert!(selection.begin(10, "requested".into()));
        assert_eq!(selection.state.selected.as_deref(), Some("previous"));
        assert!(selection.complete(10, Some("agent-selected".into())));
        assert_eq!(selection.state.selected.as_deref(), Some("agent-selected"));
        assert!(selection.begin(11, "requested".into()));
        selection.reset();
        assert!(selection.pending.is_none());
    }

    #[test]
    fn prompt_gate_blocks_unready_switching_and_missing_models() {
        let can_send = |ready, pending, model| {
            can_prompt(ready, true, true, false, pending, model, "keep this prompt")
        };
        assert!(can_send(true, false, true));
        assert!(!can_send(false, false, true));
        assert!(!can_send(true, true, true));
        assert!(!can_send(true, false, false));
        assert!(!can_prompt(true, true, true, false, false, true, " \n"));
    }

    #[test]
    fn agent_selection_is_blocked_while_a_process_exists() {
        assert!(can_select_agent(false));
        assert!(!can_select_agent(true));
    }

    #[test]
    fn config_option_response_supplies_the_selected_model() {
        let mut old_state = model_state_from_session(&json!({
            "configOptions":[{"id":"model","type":"select","category":"model","currentValue":"old/model",
                "options":[{"name":"Old model","value":"old/model"},{"name":"Removed model","value":"removed/model"}]}]
        }));
        assert_eq!(old_state.choices.len(), 2);
        let result = json!({
            "configOptions": [
                {"id":"other","currentValue":"unrelated"},
                {"id":"model","category":"model","type":"select","currentValue":"xai/grok-3",
                 "options":[{"name":"Grok 3","value":"xai/grok-3"}]}
            ]
        });
        old_state = model_state_from_session(&result);
        assert_eq!(old_state.choices.len(), 1);
        assert_eq!(old_state.choices[0].value, "xai/grok-3");
        assert!(!old_state
            .choices
            .iter()
            .any(|choice| choice.value == "removed/model"));
        assert_eq!(
            config_result_model_value(&result, "model").as_deref(),
            Some("xai/grok-3")
        );
        assert_eq!(
            config_result_model_value(&result, "other").as_deref(),
            Some("unrelated")
        );
        assert_eq!(config_result_model_value(&result, "missing"), None);
    }

    #[cfg(unix)]
    #[test]
    fn agent_command_keeps_literal_args_and_explicit_path() {
        use std::os::unix::fs::PermissionsExt;

        let temp = TempDir::new();
        let executable = temp.0.join("agent executable with spaces");
        fs::write(
            &executable,
            "#!/bin/sh\nprintf '%s\\n' \"$PATH\" \"$1\" \"$2\"\n",
        )
        .expect("write executable");
        let mut permissions = fs::metadata(&executable).expect("metadata").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&executable, permissions).expect("make executable");
        let child_path = OsString::from("/tmp/path with spaces");
        let output = agent_command(
            executable.to_str().expect("UTF-8 test path"),
            &["argument with spaces".into(), "$(not-shell)".into()],
            &temp.0,
            Some(child_path.clone()),
        )
        .output()
        .expect("spawn executable");
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).expect("UTF-8 output"),
            format!(
                "{}\nargument with spaces\n$(not-shell)\n",
                child_path.to_string_lossy()
            )
        );
    }

    /// npm puts a script for other shells beside the .cmd file Windows runs.
    #[cfg(windows)]
    #[test]
    fn an_agent_installed_with_npm_starts() {
        let temp = TempDir::new();
        fs::write(temp.0.join("coast-acp"), "#!/bin/sh\n").unwrap();
        let search_path = std::env::join_paths([&temp.0]).unwrap();
        assert!(!preset_installed("coast-acp", &search_path));

        fs::write(temp.0.join("coast-acp.cmd"), "@echo %~1\r\n@cd\r\n").unwrap();
        assert!(preset_installed("coast-acp", &search_path));
        let folder = temp.0.canonicalize().unwrap();
        let output = agent_command(
            "coast-acp",
            &["two words".into()],
            &folder,
            Some(search_path),
        )
        .output()
        .unwrap();
        let output = String::from_utf8(output.stdout).unwrap();
        let mut lines = output.lines();
        assert_eq!(lines.next(), Some("two words"));
        let started_in = Path::new(lines.next().unwrap());
        assert_eq!(started_in.canonicalize().unwrap(), folder);
    }

    #[cfg(unix)]
    fn write_program(dir: &Path, name: &str, mode: u32) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;

        let path = dir.join(name);
        fs::write(&path, "#!/bin/sh\n").expect("write program");
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("set mode");
        path
    }

    #[cfg(unix)]
    #[test]
    fn resolve_program_finds_only_executable_files() {
        let temp = TempDir::new();
        let bin = temp.0.join("bin");
        fs::create_dir(&bin).expect("create bin");
        let agent = write_program(&bin, "agent-acp", 0o755);
        write_program(&bin, "plain-file", 0o644);
        let search_path = std::env::join_paths([Path::new("/nonexistent"), &bin]).expect("join");

        assert_eq!(
            resolve_program("agent-acp", &search_path).as_deref(),
            Some(agent.as_path())
        );
        assert_eq!(resolve_program("plain-file", &search_path), None);
        assert_eq!(resolve_program("missing-acp", &search_path), None);
        assert_eq!(
            resolve_program(
                agent.to_str().expect("UTF-8 path"),
                std::ffi::OsStr::new("")
            )
            .as_deref(),
            Some(agent.as_path())
        );
        let missing = bin.join("missing-acp");
        assert_eq!(
            resolve_program(missing.to_str().expect("UTF-8 path"), &search_path),
            None
        );
        assert_eq!(resolve_program("bin/agent-acp", &search_path), None);
    }

    #[cfg(unix)]
    #[test]
    fn resolve_program_skips_files_the_owner_cannot_execute() {
        // Root may execute any file with an execute bit.
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let temp = TempDir::new();
        let other_only = write_program(&temp.0, "other-acp", 0o001);
        let search_path = temp.0.clone().into_os_string();

        assert_eq!(resolve_program("other-acp", &search_path), None);
        assert_eq!(
            resolve_program(other_only.to_str().expect("UTF-8 path"), &search_path),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn preset_needs_its_adapter_not_just_a_launcher() {
        let temp = TempDir::new();
        write_program(&temp.0, "npx", 0o755);
        write_program(&temp.0, "codex", 0o755);
        let search_path = temp.0.clone().into_os_string();

        assert!(!preset_installed("npx", &search_path));
        assert!(!preset_installed("codex-acp", &search_path));
        write_program(&temp.0, "codex-acp", 0o755);
        assert!(preset_installed("codex-acp", &search_path));
    }

    #[test]
    fn reducer_appends_chunks_merges_tool_updates_and_ignores_unknown_updates() {
        let mut state = UpdateState::default();
        reduce_update(
            &mut state,
            &json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hello "}}),
        );
        reduce_update(
            &mut state,
            &json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"world"}}),
        );
        reduce_update(
            &mut state,
            &json!({"sessionUpdate":"tool_call","toolCallId":"t1","title":"Read","status":"in_progress"}),
        );
        reduce_update(
            &mut state,
            &json!({"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"done"}}]}),
        );
        reduce_update(&mut state, &json!({"sessionUpdate":"future_update"}));

        assert_eq!(
            state.transcript,
            vec![
                TranscriptItem::Message("hello world".into()),
                TranscriptItem::Tool("t1".into())
            ]
        );
        assert_eq!(state.tools.len(), 1);
        assert_eq!(state.tools[0].title, "Read");
        assert_eq!(state.tools[0].status, "completed");
        assert_eq!(state.tools[0].content[0].text, "done");
    }

    #[test]
    fn reducer_preserves_protocol_diff_content() {
        let mut state = UpdateState::default();
        reduce_update(
            &mut state,
            &json!({
                "sessionUpdate":"tool_call",
                "toolCallId":"edit-1",
                "content":[{
                    "type":"diff",
                    "path":"note.md",
                    "oldText":"before\n",
                    "newText":"after\n"
                }]
            }),
        );
        assert_eq!(
            state.tools[0].content[0].diff,
            Some(("note.md".into(), "before\n".into(), "after\n".into()))
        );
    }

    #[test]
    fn guards_vault_paths_and_prefers_open_buffer_text() {
        let temp = TempDir::new();
        let root = temp.0.join("vault");
        fs::create_dir_all(&root).expect("create vault");
        let note = root.join("note.md");
        fs::write(&note, "disk\ntext\n").expect("write note");
        let canonical_note = note.canonicalize().expect("canonicalize note");
        let buffers = HashMap::from([(canonical_note, "unsaved\nbuffer\n".to_string())]);

        assert_eq!(
            read_text_file(&root, &note, Some(2), Some(1), &buffers).expect("read buffer"),
            "buffer\n"
        );
        assert_eq!(
            guard_vault_path(&root, &temp.0.join("outside.md"))
                .expect_err("reject outside path")
                .kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn guards_symlink_escapes_and_slices_one_based_ranges() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let temp = TempDir::new();
            let root = temp.0.join("vault");
            fs::create_dir_all(&root).expect("create vault");
            let outside = temp.0.join("outside.md");
            fs::write(&outside, "secret").expect("write outside file");
            let link = root.join("linked.md");
            symlink(&outside, &link).expect("create escape symlink");
            assert_eq!(
                guard_vault_path(&root, &link)
                    .expect_err("reject symlink escape")
                    .kind(),
                io::ErrorKind::PermissionDenied
            );
        }
        assert_eq!(slice_lines("a\nb\nc\n", Some(2), Some(1)), "b");
        assert_eq!(slice_lines("a\nb\nc\n", Some(4), None), "");
    }

    #[test]
    fn computes_a_small_reviewable_diff() {
        assert_eq!(
            simple_diff("note.md", "before\nkeep\n", "after\nkeep\n"),
            "--- note.md\n+++ note.md\n@@ -1,1 +1,1 @@\n-before\n+after\n"
        );
    }

    #[test]
    fn a_diff_leaves_out_the_lines_between_two_changes() {
        let disk = "# Rows\n\n| A | B |\n| --- | --- |\n| one | 1 |\n| two | 2 |\n| three | 3 |\n";
        let local = disk
            .replace("| 1 |", "| 1own |")
            .replace("| three | 3 |\n", "");
        assert_eq!(
            simple_diff("a.md", disk, &format!("New.\n{local}")),
            "--- a.md\n+++ a.md\n@@ -0,0 +1,1 @@\n+New.\n\
             @@ -5,1 +6,1 @@\n-| one | 1 |\n+| one | 1own |\n\
             @@ -7,1 +7,0 @@\n-| three | 3 |\n"
        );
    }

    /// `old` with the patch applied, as another program reads it.
    fn patched(old: &str, patch: &str) -> String {
        let mut old = old.lines();
        let (mut read, mut new) = (0, Vec::new());
        let mut left = [0; 2];
        for line in patch.lines().skip(2) {
            if left == [0; 2] {
                let sides = line.strip_prefix("@@ -").unwrap().strip_suffix(" @@");
                let (from, to) = sides.unwrap().split_once(" +").unwrap();
                let [from, to] = [from, to].map(|side| {
                    let (line, count) = side.split_once(',').unwrap();
                    let count = count.parse::<usize>().unwrap();
                    let above = line.parse::<usize>().unwrap() - usize::from(count > 0);
                    (above, count)
                });
                new.extend(old.by_ref().take(from.0 - read));
                assert_eq!(new.len(), to.0, "{patch}");
                read = from.0 + from.1;
                left = [from.1, to.1];
            } else if let Some(removed) = line.strip_prefix('-') {
                assert_eq!(old.next(), Some(removed));
                left[0] -= 1;
            } else {
                new.push(line.strip_prefix('+').unwrap());
                left[1] -= 1;
            }
        }
        assert_eq!(left, [0; 2]);
        new.extend(old);
        new.iter().map(|line| format!("{line}\n")).collect()
    }

    #[test]
    fn a_diff_is_right_and_as_short_as_can_be() {
        // Every pair of notes with up to five lines of two kinds.
        let notes: Vec<Vec<&str>> = (0..6)
            .flat_map(|lines| (0..1 << lines).map(move |bits| (lines, bits)))
            .map(|(lines, bits)| (0..lines).map(|i| ["- a", "+ b"][bits >> i & 1]).collect())
            .collect();
        let text = |note: &[&str]| {
            note.iter()
                .map(|line| format!("{line}\n"))
                .collect::<String>()
        };
        for old in &notes {
            for new in &notes {
                let patch = simple_diff("n.md", &text(old), &text(new));
                assert_eq!(patched(&text(old), &patch), text(new), "{patch}");
                // The longest run of lines that both have, in order.
                let mut same = vec![vec![0; new.len() + 1]; old.len() + 1];
                for (i, a) in old.iter().enumerate() {
                    for (j, b) in new.iter().enumerate() {
                        same[i + 1][j + 1] = match a == b {
                            true => same[i][j] + 1,
                            false => same[i][j + 1].max(same[i + 1][j]),
                        };
                    }
                }
                let differ = old.len() + new.len() - 2 * same[old.len()][new.len()];
                let shown = patch.lines().skip(2).filter(|line| !line.starts_with('@'));
                assert_eq!(shown.count(), differ, "{patch}");
            }
        }
    }

    #[test]
    fn a_long_note_is_compared_and_one_that_is_all_new_is_shown_whole() {
        let line = |i: usize| format!("Line {i}.\n");
        let old: String = (0..100_000).map(line).collect();
        let new = old
            .replace("Line 7.\n", "")
            .replace("Line 99990.\n", "Mine.\n");
        assert_eq!(
            simple_diff("n.md", &old, &new),
            "--- n.md\n+++ n.md\n@@ -8,1 +7,0 @@\n-Line 7.\n\
             @@ -99991,1 +99990,1 @@\n-Line 99990.\n+Mine.\n"
        );
        // A long text is pasted near the top, and a line further down is new.
        let old: String = (0..5_000).map(line).collect();
        let pasted: String = (10_000..11_500).map(line).collect();
        let new = old
            .replace("Line 100.\n", &format!("{pasted}Line 100.\n"))
            .replace("Line 4900.\n", "Mine.\n");
        let patch = simple_diff("n.md", &old, &new);
        let places: Vec<_> = patch.lines().filter(|line| line.starts_with('@')).collect();
        assert_eq!(places, ["@@ -100,0 +101,1500 @@", "@@ -4901,1 +6401,1 @@"]);
        // One line of many is the same, which is not looked for.
        let old: String = (0..20_000).map(line).collect();
        let new: String = (0..20_000)
            .map(|i| line(if i == 9_000 { i } else { i + 50_000 }))
            .collect();
        let patch = simple_diff("n.md", &old, &new);
        assert_eq!(patch.lines().nth(2), Some("@@ -1,20000 +1,20000 @@"));
        assert_eq!(patch.lines().count(), 3 + 40_000);
    }

    #[cfg(unix)]
    #[test]
    fn undo_refuses_paths_swapped_for_symlinks() {
        use std::os::unix::fs::symlink;
        let temp = TempDir::new();
        let root = temp.0.join("vault");
        fs::create_dir_all(root.join("dir")).expect("create vault");
        let root = root.canonicalize().expect("canonical root");
        let outside = temp.0.join("outside");
        fs::create_dir_all(&outside).expect("create outside");
        fs::write(outside.join("n.md"), "after").expect("write outside");
        let note = root.join("dir").join("n.md");
        fs::write(&note, "after").expect("write note");
        let changes = [AppliedChange {
            path: note.clone(),
            before: Some(b"before".to_vec()),
            after: b"after".to_vec(),
        }];
        assert_eq!(guard_undo_paths(&root, &changes), Ok(()));
        fs::remove_dir_all(root.join("dir")).expect("remove dir");
        symlink(&outside, root.join("dir")).expect("symlink parent");
        assert_eq!(guard_undo_paths(&root, &changes), Err(note));
    }

    #[test]
    fn undo_plan_replays_newest_first_and_refuses_changed_files() {
        let a = PathBuf::from("a.md");
        let b = PathBuf::from("b.md");
        let change = |path: &PathBuf, before: Option<&[u8]>, after: &[u8]| AppliedChange {
            path: path.clone(),
            before: before.map(<[u8]>::to_vec),
            after: after.to_vec(),
        };
        let changes = vec![
            change(&a, Some(b"1"), b"2"),
            change(&b, None, b"new"),
            change(&a, Some(b"2"), b"3"),
        ];
        let files = |a_text: &'static [u8]| {
            let (a, b) = (a.clone(), b.clone());
            move |path: &Path| {
                if path == a {
                    Some(a_text.to_vec())
                } else if path == b {
                    Some(b"new".to_vec())
                } else {
                    None
                }
            }
        };
        assert_eq!(plan_undo(&changes, files(b"3")), Ok(vec![2, 1, 0]));
        assert_eq!(plan_undo(&changes, files(b"edited")), Err(vec![a.clone()]));
        assert_eq!(plan_undo(&changes, |_| None), Err(vec![a, b]));
    }

    #[test]
    fn formats_sizes_roughly() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(812), "812 B");
        assert_eq!(format_size(3482), "3.4 KB");
        assert_eq!(format_size(1_300_000), "1.2 MB");
    }

    #[test]
    fn classifies_start_up_failures() {
        use FailureKind::*;
        assert_eq!(
            classify_failure(true, false, "Please run `codex login`"),
            Some(Auth)
        );
        assert_eq!(
            classify_failure(false, true, "Not authenticated"),
            Some(Auth)
        );
        assert_eq!(classify_failure(true, true, "bad version"), Some(Handshake));
        assert_eq!(classify_failure(true, false, "boom"), Some(Exited));
        assert_eq!(classify_failure(true, false, ""), Some(Exited));
        assert_eq!(classify_failure(false, false, "boom"), None);
        let nb = crate::settings::Language::Norwegian;
        assert!(Auth.text(nb).contains("innlogging"));
    }
}
