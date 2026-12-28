//! A language server as a [`LanguageService`]: its process, its states and its documents. Section 3 of
//! `docs/specs/language-server.md`.
//!
//! One supervisor thread per service starts, ends and watches the process. The thread of the caller only
//! changes the state and queues messages.

use std::{
    collections::{HashMap, VecDeque},
    ffi::OsString,
    fmt::{self, Write as _},
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    mem,
    ops::Range,
    path::{Path, PathBuf},
    process::{ChildStderr, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex, MutexGuard, Weak, mpsc},
    thread,
    time::{Duration, Instant},
};

use futures::{
    FutureExt,
    channel::{mpsc as channel, oneshot},
    future::{self, BoxFuture},
};
use gen_lsp_types::{
    ChangeAnnotationsSupportOptions, ClientCapabilities, ClientCodeActionKindOptions,
    ClientCodeActionLiteralOptions, ClientCodeActionResolveOptions,
    ClientCompletionItemInsertTextModeOptions, ClientCompletionItemOptions,
    ClientCompletionItemResolveOptions, ClientDiagnosticsTagOptions, ClientInfo,
    ClientSignatureInformationOptions, ClientSignatureParameterInformationOptions,
    CodeActionClientCapabilities, CodeActionKind, CompletionClientCapabilities, CompletionContext,
    CompletionItemTag, CompletionItemTagOptions, CompletionParams, CompletionTriggerKind,
    ConfigurationParams, DefinitionClientCapabilities, DiagnosticClientCapabilities, DiagnosticTag,
    DiagnosticWorkspaceClientCapabilities, DiagnosticsCapabilities,
    DidChangeWatchedFilesClientCapabilities, DidSaveTextDocumentParams,
    DocumentHighlightClientCapabilities, FailureHandlingKind, GeneralClientCapabilities,
    HoverClientCapabilities, HoverParams, ImplementationClientCapabilities, InitializeParams,
    InitializeResult, InitializedParams, InsertTextMode, LogMessageParams, MarkupContent,
    MarkupKind, MessageType, PositionEncodingKind, PublishDiagnosticsClientCapabilities,
    ReferenceClientCapabilities, ReferenceContext, ReferenceParams, RenameClientCapabilities,
    ResourceOperationKind, ShowMessageParams, SignatureHelpClientCapabilities, SignatureHelpParams,
    TextDocumentClientCapabilities, TextDocumentIdentifier, TextDocumentSyncClientCapabilities,
    TypeDefinitionClientCapabilities, WindowClientCapabilities, WorkspaceClientCapabilities,
    WorkspaceEditClientCapabilities, WorkspaceFolder, WorkspaceFoldersInitializeParams,
};
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use verstack_language::{
    Access, Ask, Can, Change, CompletionItem, ContextAction, Diagnostics, Documentation, Edited,
    End, FileDiagnostics, Formatted, Health, LanguageService, Level, Message, Missing, Origin,
    Place, Progress, Question, RenameTarget, Signature, State, Status, Targets, Token, Trigger,
    Unavailable,
};
use verstack_text::Snapshot;

use crate::{
    client::{Connection, Handler},
    find::{self, Found},
    origin::Folders,
    process::{Launcher, Process},
    sync::{self, Encoding, Text},
};

mod completion;
pub(crate) mod diagnostics;
mod edit;
mod format;
mod questions;

use diagnostics::Event;

const TICK: Duration = Duration::from_millis(500);
/// A message waits this long for the server to read it: the server does not respond.
const WRITE_HANG: Duration = Duration::from_secs(10);
/// A request has no answer for this long, and the server sent nothing in this time: it does not respond.
const ANSWER_HANG: Duration = Duration::from_secs(30);
const CRASHES: usize = 3;
const CRASH_WINDOW: Duration = Duration::from_secs(180);
/// After the last reload from disk, the server checks the code again once.
const RELOAD_CHECK: Duration = Duration::from_millis(500);
const LOG_LIMIT: u64 = 10 << 20;
/// One rustup of Verstack at a time on this Mac: it holds a lock on this file in the log folder until it ends, also
/// after Verstack quits. The file has the path of the log that gets the output of that rustup.
const INSTALL_LOCK: &str = "rustup.lock";
/// The longest text of one event in the log. A message of the server can have 256 MB.
const EVENT_LIMIT: usize = 64 << 10;
/// The questions of Verstack, with the capability of the server that each one needs.
const QUESTIONS: [(Question, &str); 11] = [
    (Question::Diagnostics, "diagnosticProvider"),
    (Question::Documentation, "hoverProvider"),
    (Question::Declaration, "definitionProvider"),
    (Question::TypeDeclaration, "typeDefinitionProvider"),
    (Question::Implementation, "implementationProvider"),
    (Question::Usages, "referencesProvider"),
    (Question::HighlightUsages, "documentHighlightProvider"),
    (Question::Completion, "completionProvider"),
    (Question::ParameterInfo, "signatureHelpProvider"),
    (Question::ContextActions, "codeActionProvider"),
    (Question::Rename, "renameProvider"),
];
/// A request that no server knows. LSP requires an error for a request that starts with `$/`, so a server that
/// reads its input answers at once. Only the answer matters: it shows that the server responds.
const PING: &str = "$/verstack/ping";

/// How to start a server, and what it gets.
pub struct Config {
    /// For the status bar and the log, for example "rust-analyzer".
    pub name: String,
    pub program: Program,
    pub args: Vec<OsString>,
    /// The real path of the project folder.
    pub root: PathBuf,
    /// All the environment of the server and of rustup. Nothing of the environment of Verstack is added.
    pub env: Vec<(OsString, OsString)>,
    /// The initialization options, and the answer to `workspace/configuration`.
    pub settings: Value,
    /// For example "rust".
    pub language_id: String,
    /// The extensions of the files that the server gets, without the dot.
    pub extensions: Vec<String>,
    pub log: PathBuf,
    pub timeouts: Timeouts,
}

pub enum Program {
    Path(PathBuf),
    /// Find rust-analyzer at each start, as section 2 of the specification says.
    RustAnalyzer,
}

/// How long the end of a server can take.
#[derive(Clone, Copy, Debug)]
pub struct Timeouts {
    /// For the answer to `shutdown` when the window closes.
    pub shutdown: Duration,
    /// For the end of the process after `exit` when the window closes.
    pub exit: Duration,
    /// For the end of the process after `exit` when Verstack quits.
    pub quit: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            shutdown: Duration::from_secs(2),
            exit: Duration::from_secs(1),
            quit: Duration::from_millis(100),
        }
    }
}

/// rust-analyzer for a project. `env` is the environment of a terminal in the project.
pub fn rust_analyzer(root: PathBuf, env: Vec<(OsString, OsString)>, log: PathBuf) -> Config {
    Config {
        name: "rust-analyzer".into(),
        program: Program::RustAnalyzer,
        args: Vec::new(),
        root,
        env,
        // The check gets its own target folder, so it never waits for a build of the person, or the reverse.
        settings: json!({
            "cargo": { "targetDir": true },
            "checkOnSave": true,
            "check": { "command": "check" },
            "files": { "watcher": "server" },
            // Section 6.5 of diagnostics.md: a wrong name shows before a save.
            "diagnostics": { "experimental": { "enable": true } },
            // Section 5.2 of completion.md: `name()` with the caret inside, not argument names.
            "completion": { "callable": { "snippets": "add_parentheses" } },
        }),
        language_id: "rust".into(),
        extensions: vec!["rs".into()],
        log,
        timeouts: Timeouts::default(),
    }
}

pub struct Server {
    inner: Arc<Inner>,
}

struct Inner {
    config: Config,
    launcher: Launcher,
    log: Arc<Log>,
    orders: mpsc::Sender<Order>,
    diagnostics: mpsc::Sender<Event>,
    state: Mutex<Locked>,
}

struct Locked {
    phase: Phase,
    hung: bool,
    health: Option<ServerStatus>,
    /// Open tasks of the server, the newest last.
    progress: Vec<(String, Progress)>,
    /// The newest snapshot of each open document.
    documents: HashMap<PathBuf, Snapshot>,
    /// The changes of open documents that wait until the server has loaded. Section 4: each change starts the
    /// indexing of rust-analyzer again.
    held: HashMap<PathBuf, Vec<Text>>,
    /// The connection that gets the messages of documents.
    live: Option<Live>,
    status: Status,
    watchers: Vec<channel::Sender<()>>,
    messages: Vec<Message>,
    reload_check: Option<Instant>,
    /// Known after the first look for rust-analyzer.
    folders: Option<Folders>,
    /// The new sets of problems since the last `take_diagnostics`.
    sets: HashMap<PathBuf, FileDiagnostics>,
    checked: bool,
}

struct Live {
    generation: u64,
    connection: Connection,
    /// The server answered `initialize` and has the documents.
    ready: bool,
    encoding: Encoding,
    /// The questions that the server can answer.
    questions: Vec<Question>,
    /// The characters after which the server gives completion items.
    triggers: Vec<char>,
}

#[derive(Clone)]
enum Phase {
    NotInstalled(Missing),
    /// With the last line of the output of rustup.
    Installing(Option<String>),
    Starting,
    Running,
    Failed(String),
    Stopped,
}

/// `experimental/serverStatus` of rust-analyzer.
#[derive(Deserialize)]
struct ServerStatus {
    health: HealthName,
    quiescent: bool,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum HealthName {
    Ok,
    Warning,
    Error,
}

#[derive(Deserialize)]
struct ProgressParams {
    token: Value,
    value: ProgressValue,
}

#[derive(Deserialize)]
struct ProgressValue {
    kind: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    percentage: Option<u32>,
}

enum Order {
    Start,
    Install,
    Restart,
    Stop,
    ShutDown(End, oneshot::Sender<()>),
    Ended { generation: u64, reason: String },
    InitializeFailed { generation: u64, reason: String },
}

impl Locked {
    fn new() -> Self {
        let mut locked = Self {
            phase: Phase::Stopped,
            hung: false,
            health: None,
            progress: Vec::new(),
            documents: HashMap::new(),
            held: HashMap::new(),
            live: None,
            status: Status {
                state: State::Stopped,
                progress: None,
                message: None,
            },
            watchers: Vec::new(),
            messages: Vec::new(),
            reload_check: None,
            folders: None,
            sets: HashMap::new(),
            checked: false,
        };
        locked.status = locked.derive();
        locked
    }

    fn derive(&self) -> Status {
        let state = match &self.phase {
            Phase::NotInstalled(missing) => State::NotInstalled(missing.clone()),
            Phase::Installing(_) => State::Installing,
            Phase::Failed(reason) => State::Failed {
                reason: reason.clone(),
            },
            Phase::Stopped => State::Stopped,
            Phase::Starting | Phase::Running if self.hung => State::NotResponding,
            Phase::Starting => State::Starting,
            Phase::Running => match &self.health {
                Some(status) if status.quiescent => State::Ready(match status.health {
                    HealthName::Ok => Health::Ok,
                    HealthName::Warning => Health::Warning,
                    HealthName::Error => Health::Error,
                }),
                _ => State::Loading,
            },
        };
        let running = matches!(self.phase, Phase::Starting | Phase::Running);
        Status {
            state,
            progress: running
                .then(|| self.progress.last().map(|(_, p)| p.clone()))
                .flatten(),
            message: match &self.phase {
                Phase::Installing(line) => line.clone(),
                _ => running
                    .then(|| self.health.as_ref().and_then(|s| s.message.clone()))
                    .flatten(),
            },
        }
    }

    /// Takes the new status and wakes the subscribers if it changed.
    fn refresh(&mut self) {
        let status = self.derive();
        if status != self.status {
            self.status = status;
            self.wake();
        }
    }

    fn wake(&mut self) {
        self.watchers.retain_mut(
            |watcher| !matches!(watcher.try_send(()), Err(error) if error.is_disconnected()),
        );
    }

    /// The server is ready for documents and said that it loads the project. A server that never says how it is
    /// gets each change at once.
    fn loading(&self) -> bool {
        self.ready().is_some()
            && matches!(self.phase, Phase::Running)
            && self.health.as_ref().is_some_and(|status| !status.quiescent)
    }

    /// The held changes go when loading ends, one `didChange` for each document. After the end of the process
    /// they go away: the next process gets the current texts with `didOpen`. Gives the number of documents whose
    /// changes went.
    fn release(&mut self) -> usize {
        if self.held.is_empty() || self.loading() {
            return 0;
        }
        let held = mem::take(&mut self.held);
        let Some(connection) = self.ready() else {
            return 0;
        };
        let documents = held.len();
        for (path, texts) in held {
            let uri: Arc<str> = sync::uri(&path).into();
            for text in texts {
                connection.change(uri.clone(), text);
            }
        }
        documents
    }

    /// rust-analyzer gives true problems only when it does not load (section 6.2 of diagnostics.md).
    fn pullable(&self) -> bool {
        self.ready().is_some()
            && matches!(self.phase, Phase::Running)
            && self.health.as_ref().is_some_and(|status| status.quiescent)
    }

    /// The problems of the service go: a restart and a crash keep them.
    fn gone(&self) -> bool {
        matches!(
            self.phase,
            Phase::Stopped | Phase::Failed(_) | Phase::NotInstalled(_)
        )
    }

    fn ready(&self) -> Option<&Connection> {
        self.live
            .as_ref()
            .filter(|live| live.ready)
            .map(|live| &live.connection)
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Locked> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn update<R>(&self, change: impl FnOnce(&mut Locked) -> R) -> R {
        let mut locked = self.lock();
        let (pullable, gone) = (locked.pullable(), locked.gone());
        let result = change(&mut locked);
        let released = locked.release();
        if released > 0 {
            (self.log).event(format_args!(
                "Loading ended: held changes go now (documents: {released})"
            ));
        }
        // Under the lock, so that the problems see the changes of the state and of the documents in their order.
        if locked.pullable() != pullable {
            self.tell(Event::Pullable {
                pullable: !pullable,
                generation: locked.live.as_ref().map_or(0, |live| live.generation),
            });
        }
        if locked.gone() && !gone {
            self.tell(Event::Gone);
        }
        locked.refresh();
        result
    }

    fn tell(&self, event: Event) {
        let _ = self.diagnostics.send(event);
    }

    /// Changes the state only if the message came from the current process.
    fn update_live(&self, generation: u64, change: impl FnOnce(&mut Locked)) {
        self.update(|locked| {
            if locked
                .live
                .as_ref()
                .is_some_and(|live| live.generation == generation)
            {
                change(locked);
            }
        });
    }

    fn send(&self, order: Order) {
        let _ = self.orders.send(order);
    }

    /// The answer to `initialize`. It comes on the reader thread.
    fn initialized(&self, generation: u64, answer: Result<&RawValue, Unavailable>) {
        let result = match answer {
            Err(Unavailable::Stopped) => return,
            Err(Unavailable::Failed(message)) => Err(message),
            Err(other) => Err(format!("{other:?}")),
            Ok(raw) => serde_json::from_str::<InitializeResult>(raw.get())
                .map_err(|error| format!("a broken answer to initialize: {error}")),
        };
        let result = match result {
            Ok(result) => result,
            Err(reason) => {
                let reason = format!("{} did not start: {reason}", self.config.name);
                return self.send(Order::InitializeFailed { generation, reason });
            }
        };
        let encoding = match result.capabilities.position_encoding {
            Some(PositionEncodingKind::UTF8) => Encoding::Utf8,
            _ => Encoding::Utf16,
        };
        let capabilities = serde_json::to_value(&result.capabilities).unwrap_or_default();
        let questions: Vec<Question> = (QUESTIONS.iter())
            .filter(|(_, name)| {
                !matches!(
                    capabilities.get(name),
                    None | Some(Value::Null | Value::Bool(false))
                )
            })
            .map(|(question, _)| *question)
            .collect();
        let triggers: Vec<char> = (result.capabilities.completion_provider.iter())
            .flat_map(|options| options.trigger_characters.iter().flatten())
            .filter_map(|text| text.chars().next().filter(|_| text.chars().count() == 1))
            .collect();
        let server = result.server_info.map_or_else(String::new, |info| {
            format!("{} {}", info.name, info.version.unwrap_or_default())
        });
        self.log.event(format_args!(
            "Initialized {server}, positions in {encoding:?}"
        ));
        self.update(|locked| {
            let Locked {
                live: Some(live),
                documents,
                phase,
                ..
            } = locked
            else {
                return;
            };
            if live.generation != generation {
                return;
            }
            live.connection
                .set_language(&self.config.language_id, encoding);
            live.encoding = encoding;
            live.questions = questions;
            live.triggers = triggers;
            live.connection
                .notify("initialized", Some(InitializedParams {}));
            for (path, snapshot) in documents.iter() {
                live.connection
                    .open(sync::uri(path).into(), snapshot.clone());
            }
            live.ready = true;
            *phase = Phase::Running;
        });
    }
}

/// The messages of the server for one process.
struct Events {
    inner: Weak<Inner>,
    generation: u64,
}

impl Handler for Events {
    fn request(&self, method: &str, params: Option<&RawValue>) -> Result<Value, (i64, String)> {
        let Some(inner) = self.inner.upgrade() else {
            return Ok(Value::Null);
        };
        if method == "window/showMessageRequest" {
            inner
                .log
                .event(format_args!("{method}: {}", params.map_or("", |p| p.get())));
        }
        if method == "workspace/diagnostic/refresh" {
            inner.update_live(self.generation, |_| inner.tell(Event::Refresh));
        }
        answer(&inner.config.settings, method, params)
    }

    fn notification(&self, method: &str, params: Option<&RawValue>) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let raw = params;
        let params = params.map_or("null", |p| p.get());
        let generation = self.generation;
        match method {
            "textDocument/publishDiagnostics" => {
                let Some(raw) = raw else {
                    return;
                };
                // A push can have megabytes: the copy is not made under the lock.
                let params = raw.to_owned();
                inner.update_live(generation, |locked| {
                    let encoding = locked.live.as_ref().map_or(Encoding::Utf16, |l| l.encoding);
                    inner.tell(Event::Push {
                        generation,
                        encoding,
                        params,
                    });
                });
            }
            "$/progress" => {
                let Ok(ProgressParams { token, value }) = serde_json::from_str(params) else {
                    return;
                };
                let check = token
                    .as_str()
                    .is_some_and(|token| token.starts_with(diagnostics::FLYCHECK));
                let token = token.to_string();
                inner.update_live(generation, |locked| {
                    match value.kind.as_str() {
                        "begin" if check => inner.tell(Event::CheckBegin { generation }),
                        "end" if check => inner.tell(Event::CheckEnd { generation }),
                        _ => {}
                    }
                    let progress = &mut locked.progress;
                    let open = progress.iter().position(|(t, _)| *t == token);
                    match (value.kind.as_str(), open) {
                        ("begin", _) => {
                            progress.retain(|(t, _)| *t != token);
                            let title = value.title.unwrap_or_default();
                            let percent = value.percentage.map(|p| p.min(100) as u8);
                            progress.push((
                                token,
                                Progress {
                                    title,
                                    message: value.message,
                                    percent,
                                },
                            ));
                        }
                        ("report", Some(i)) => {
                            let task = &mut progress[i].1;
                            task.message = value.message.or(task.message.take());
                            task.percent =
                                value.percentage.map(|p| p.min(100) as u8).or(task.percent);
                        }
                        ("end", Some(i)) => {
                            progress.remove(i);
                        }
                        _ => {}
                    }
                });
            }
            "experimental/serverStatus" => {
                if let Ok(status) = serde_json::from_str::<ServerStatus>(params) {
                    if let Some(message) = &status.message {
                        inner.log.event(format_args!("Status: {message}"));
                    }
                    inner.update_live(self.generation, |locked| locked.health = Some(status));
                }
            }
            "window/showMessage" => {
                let Ok(message) = serde_json::from_str::<ShowMessageParams>(params) else {
                    return;
                };
                inner
                    .log
                    .event(format_args!("Message: {}", message.message));
                let level = match message.kind {
                    MessageType::Error => Level::Error,
                    MessageType::Warning => Level::Warning,
                    _ => return,
                };
                let mut locked = inner.lock();
                locked.messages.push(Message {
                    level,
                    text: message.message,
                });
                locked.wake();
            }
            "window/logMessage" => {
                if let Ok(message) = serde_json::from_str::<LogMessageParams>(params) {
                    inner.log.event(&message.message);
                }
            }
            _ => {}
        }
    }

    fn ended(&self, reason: &str) {
        if let Some(inner) = self.inner.upgrade() {
            inner.send(Order::Ended {
                generation: self.generation,
                reason: reason.to_owned(),
            });
        }
    }
}

/// The answer to a request of the server. Each request needs one, or the server can wait for it.
pub(crate) fn answer(
    settings: &Value,
    method: &str,
    params: Option<&RawValue>,
) -> Result<Value, (i64, String)> {
    match method {
        "workspace/configuration" => {
            let items = params
                .and_then(|params| serde_json::from_str::<ConfigurationParams>(params.get()).ok())
                .map_or(0, |params| params.items.len());
            Ok(Value::Array(vec![settings.clone(); items]))
        }
        "window/workDoneProgress/create"
        | "client/registerCapability"
        | "client/unregisterCapability"
        | "window/showMessageRequest" => Ok(Value::Null),
        _ if method.ends_with("/refresh") => Ok(Value::Null),
        "workspace/applyEdit" => Ok(json!({
            "applied": false,
            "failureReason": "Verstack applies only edits that the person asked for",
        })),
        // MethodNotFound
        _ => Err((-32601, format!("Verstack does not support {method}"))),
    }
}

/// Counts the crashes of a server.
#[derive(Default)]
struct Crashes(VecDeque<Instant>);

impl Crashes {
    /// Counts a crash at `now`. `true`: it is the third crash within 3 minutes, so do not start again.
    fn crashed(&mut self, now: Instant) -> bool {
        self.0
            .retain(|&time| now.saturating_duration_since(time) < CRASH_WINDOW);
        self.0.push_back(now);
        self.0.len() >= CRASHES
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}

struct Running {
    generation: u64,
    process: Process,
    connection: Connection,
    launch: Launch,
}

/// What a start after a crash uses again.
struct Launch {
    program: PathBuf,
    env: Vec<(OsString, OsString)>,
}

fn path_first(env: &mut Vec<(OsString, OsString)>, dir: &Path) {
    let mut path = dir.as_os_str().to_owned();
    match env.iter_mut().find(|(key, _)| key == "PATH") {
        Some((_, value)) => {
            path.push(":");
            path.push(&*value);
            *value = path;
        }
        None => env.push(("PATH".into(), path)),
    }
}

/// A rustup that installs what the server needs.
enum Install {
    /// Started by this service.
    Mine(Process),
    /// Started by another window or by an earlier run of Verstack.
    Other,
}

enum Lock {
    /// This process has the lock while the file is open.
    Taken(File),
    /// Another rustup has it, with the output in this log.
    Held(PathBuf),
    /// No lock file: an install goes on without it.
    Failed,
}

fn lock_install(log: &Path) -> Lock {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(log.with_file_name(INSTALL_LOCK));
    let Ok(mut file) = file else {
        return Lock::Failed;
    };
    match file.try_lock() {
        Ok(()) => Lock::Taken(file),
        Err(fs::TryLockError::WouldBlock) => {
            let mut other = String::new();
            let _ = file.read_to_string(&mut other);
            Lock::Held(other.into())
        }
        Err(fs::TryLockError::Error(_)) => Lock::Failed,
    }
}

/// The log of a rustup that another process started, while it runs. The lock of this process ends here: a lock
/// that lives on would look like the one of another process to the next check.
fn other_install(log: &Path) -> Option<PathBuf> {
    match lock_install(log) {
        Lock::Held(other) => Some(other),
        Lock::Taken(_) | Lock::Failed => None,
    }
}

/// The last line that rustup wrote to a log. rustup draws its progress with `\r`.
fn last_line(log: &Path) -> Option<String> {
    let mut file = File::open(log).ok()?;
    let length = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(4096)))
        .ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let line = text
        .split(['\n', '\r'])
        .map(str::trim)
        .rfind(|line| !line.is_empty() && !line.starts_with("[verstack"))?;
    Some(line.chars().take(200).collect())
}

struct Supervisor {
    inner: Arc<Inner>,
    orders: mpsc::Receiver<Order>,
    generation: u64,
    running: Option<Running>,
    install: Option<Install>,
    crashes: Crashes,
    missing: Option<Missing>,
    /// A toolchain install ended well. If the next look misses only the server, it installs that without a
    /// question: the person agreed to install what the server needs. rustup ignores `--component` when the
    /// toolchain comes from `rust-toolchain.toml`.
    component_next: bool,
}

impl Supervisor {
    fn run(mut self) {
        let mut next_tick = Instant::now();
        loop {
            let busy = self.running.is_some() || self.install.is_some();
            let order = if busy {
                match self
                    .orders
                    .recv_timeout(next_tick.saturating_duration_since(Instant::now()))
                {
                    Ok(order) => Some(order),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match self.orders.recv() {
                    Ok(order) => Some(order),
                    Err(_) => break,
                }
            };
            match order {
                Some(Order::ShutDown(end, done)) => {
                    self.end_all(end);
                    let _ = done.send(());
                    return;
                }
                Some(order) => self.handle(order),
                None => {}
            }
            let now = Instant::now();
            if now >= next_tick {
                self.tick(now);
                next_tick = now + TICK;
            }
        }
        self.end_all(End::Quit);
    }

    fn handle(&mut self, order: Order) {
        match order {
            Order::Start => {
                self.crashes.clear();
                self.start();
            }
            Order::Restart => {
                self.crashes.clear();
                let hung = self.inner.lock().hung;
                self.end_running(if hung { End::Quit } else { End::Close }, Phase::Starting);
                self.start();
            }
            Order::Stop => {
                self.end_running(End::Close, Phase::Stopped);
                self.leave_install();
            }
            Order::Install => self.install(),
            Order::Ended { generation, reason } => {
                if self
                    .running
                    .as_ref()
                    .is_some_and(|r| r.generation == generation)
                {
                    self.crashed(&reason);
                }
            }
            Order::InitializeFailed { generation, reason } => {
                if self
                    .running
                    .as_ref()
                    .is_some_and(|r| r.generation == generation)
                {
                    self.inner.log.event(&reason);
                    self.end_running(End::Quit, Phase::Failed(reason));
                }
            }
            Order::ShutDown(..) => unreachable!("the loop ends with it"),
        }
    }

    fn set_phase(&self, phase: Phase) {
        self.inner.update(|locked| locked.phase = phase);
    }

    fn start(&mut self) {
        if self.running.is_some() || self.install.is_some() {
            return;
        }
        // The look for the server after a toolchain install is still a part of the install.
        let component_next = mem::take(&mut self.component_next);
        if !component_next {
            self.set_phase(Phase::Starting);
        }
        let inner = self.inner.clone();
        let config = &inner.config;
        let mut env = config.env.clone();
        let program = match &config.program {
            Program::Path(path) => path.clone(),
            // Until it ends, the toolchain can lack its compiler.
            Program::RustAnalyzer if let Some(other) = other_install(&config.log) => {
                return self.wait_for(&other);
            }
            Program::RustAnalyzer => match find::rust_analyzer(&inner.launcher, &config.root, &env)
            {
                Found::Program(path) => {
                    inner.lock().folders = Some(Folders::new(None, &config.root, &env));
                    path
                }
                Found::Toolchain(path) => {
                    inner.lock().folders = Some(Folders::new(Some(&path), &config.root, &env));
                    // rust-analyzer runs the first `cargo` in `PATH`. Outside a project that mise configures for
                    // Rust, that can be a shim of mise that fails, so the toolchain of the server goes first.
                    if let Some(dir) = path.parent() {
                        path_first(&mut env, dir);
                    }
                    path
                }
                Found::Missing(missing) => {
                    inner.log.event(format_args!("Not installed: {missing:?}"));
                    self.missing = Some(missing.clone());
                    if component_next && matches!(missing, Missing::Component { .. }) {
                        return self.install();
                    }
                    return self.set_phase(Phase::NotInstalled(missing));
                }
                Found::Failed(reason) => {
                    inner.log.event(&reason);
                    return self.set_phase(Phase::Failed(reason));
                }
            },
        };
        self.set_phase(Phase::Starting);
        self.spawn(Launch { program, env });
    }

    fn spawn(&mut self, launch: Launch) {
        let inner = self.inner.clone();
        let config = &inner.config;
        let program = &launch.program;
        let mut command = Command::new(program);
        command
            .args(&config.args)
            .current_dir(&config.root)
            .env_clear()
            .envs(launch.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // The launcher gives the server its own session. The end kills its group: the server and the programs
        // that it starts. ⌃C in a terminal does not reach it.
        let mut child = match inner.launcher.spawn(command) {
            Ok(child) => child,
            Err(error) => {
                let reason = format!("Cannot start {}: {error}", program.display());
                inner.log.event(&reason);
                return self.set_phase(Phase::Failed(reason));
            }
        };
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            unreachable!("all three are pipes");
        };
        self.generation += 1;
        let generation = self.generation;
        inner.log.event(format_args!(
            "Started {} (process {})",
            program.display(),
            child.id()
        ));
        let log = inner.log.clone();
        thread::Builder::new()
            .name("lsp stderr".into())
            .spawn(move || drain(stderr, &log))
            .expect("a thread for the standard error");
        let events = Arc::new(Events {
            inner: Arc::downgrade(&inner),
            generation,
        });
        let connection = Connection::new(stdout, stdin, events);
        inner.update(|locked| {
            locked.live = Some(Live {
                generation,
                connection: connection.clone(),
                ready: false,
                encoding: Encoding::Utf16,
                questions: Vec::new(),
                triggers: Vec::new(),
            });
            locked.phase = Phase::Starting;
            locked.hung = false;
            locked.health = None;
            locked.progress.clear();
        });
        let weak = Arc::downgrade(&inner);
        connection.request(
            "initialize",
            Some(initialize_params(config)),
            move |answer| {
                if let Some(inner) = weak.upgrade() {
                    inner.initialized(generation, answer);
                }
            },
        );
        self.running = Some(Running {
            generation,
            process: Process::new(child),
            connection,
            launch,
        });
    }

    /// The process ended, or its output broke, and nobody asked for it.
    fn crashed(&mut self, reason: &str) {
        let Some(running) = self.running.take() else {
            return;
        };
        self.inner.update(|locked| locked.live = None);
        running.connection.end("the server stopped");
        let status = running.process.kill();
        let name = &self.inner.config.name;
        self.inner.log.event(format_args!(
            "{name} stopped: {reason} ({})",
            describe(status)
        ));
        if self.crashes.crashed(Instant::now()) {
            let reason =
                format!("{name} stopped {CRASHES} times in 3 minutes. The log has the reason.");
            self.set_phase(Phase::Failed(reason));
        } else {
            self.inner.log.event("Starting again");
            self.spawn(running.launch);
        }
    }

    /// Ends the process as section 3 says. The phase changes in the same step as the end of the live process:
    /// an answer to `initialize` that comes between them would make the phase Running without a process.
    fn end_running(&mut self, end: End, phase: Phase) {
        self.inner.update(|locked| {
            locked.live = None;
            locked.hung = false;
            locked.phase = phase;
        });
        let Some(Running {
            process,
            connection,
            ..
        }) = self.running.take()
        else {
            return;
        };
        let timeouts = self.inner.config.timeouts;
        let pid = process.id();
        let status = match end {
            End::Close => {
                let (sender, answered) = mpsc::channel();
                connection.request("shutdown", None::<()>, move |_| {
                    let _ = sender.send(());
                });
                let _ = answered.recv_timeout(timeouts.shutdown);
                connection.notify("exit", None::<()>);
                connection.finish();
                process.end_within(timeouts.exit)
            }
            End::Quit => {
                connection.notify("exit", None::<()>);
                connection.finish();
                process.end_within(timeouts.quit)
            }
        };
        connection.end("the server was stopped");
        self.inner
            .log
            .event(format_args!("Process {pid} ended ({})", describe(status)));
    }

    fn end_all(&mut self, end: End) {
        self.end_running(end, Phase::Stopped);
        self.leave_install();
    }

    /// A killed rustup leaves a toolchain without some of its programs, so it goes on alone. Nobody waits for
    /// it: its output goes to the log file, and it holds the lock until it ends.
    fn leave_install(&mut self) {
        if let Some(Install::Mine(process)) = self.install.take() {
            self.inner
                .log
                .event(format_args!("rustup {} goes on alone", process.id()));
            process.leave();
        }
    }

    fn install(&mut self) {
        if self.running.is_some() || self.install.is_some() {
            return;
        }
        let inner = self.inner.clone();
        let config = &inner.config;
        let Some(mut command) = (self.missing.as_ref())
            .and_then(|missing| find::install(&config.root, &config.env, missing))
        else {
            return;
        };
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        // The lock goes to rustup as its standard input, so it lasts as long as rustup.
        let stdin = match lock_install(&config.log) {
            Lock::Held(other) => return self.wait_for(&other),
            Lock::Taken(mut lock) => {
                let log = config.log.as_os_str().as_encoded_bytes();
                let _ = lock.set_len(0).and_then(|()| lock.write_all(log));
                Stdio::from(lock)
            }
            Lock::Failed => Stdio::null(),
        };
        inner
            .log
            .event(format_args!("Running rustup {}", args.join(" ")));
        let output = || inner.log.file().map_or_else(Stdio::null, Stdio::from);
        command.stdin(stdin).stdout(output()).stderr(output());
        match inner.launcher.spawn(command) {
            Ok(child) => {
                self.install = Some(Install::Mine(Process::new(child)));
                self.set_phase(Phase::Installing(None));
            }
            Err(error) => self.set_phase(Phase::Failed(format!("Cannot run rustup: {error}"))),
        }
    }

    /// Show Log opens the log of this service, so it tells where the output of the other rustup goes.
    fn wait_for(&mut self, other: &Path) {
        (self.inner.log).event(format_args!(
            "Another rustup installs. Its output goes to {}",
            other.display()
        ));
        self.install = Some(Install::Other);
        self.set_phase(Phase::Installing(last_line(other)));
    }

    fn tick(&mut self, now: Instant) {
        let inner = self.inner.clone();
        let log = &inner.config.log;
        match self.install.take() {
            Some(Install::Mine(process)) if process.ended() => {
                let status = process.kill();
                self.inner
                    .log
                    .event(format_args!("rustup ended ({})", describe(status)));
                if status.is_some_and(|status| status.success()) {
                    self.component_next =
                        matches!(self.missing.take(), Some(Missing::Toolchain { .. }));
                    self.start();
                } else {
                    self.set_phase(Phase::Failed(format!(
                        "rustup failed ({}). The log has its output.",
                        describe(status)
                    )));
                }
            }
            Some(Install::Mine(process)) => {
                self.install = Some(Install::Mine(process));
                self.set_phase(Phase::Installing(last_line(log)));
            }
            Some(Install::Other) => match other_install(log) {
                Some(other) => {
                    self.install = Some(Install::Other);
                    self.set_phase(Phase::Installing(last_line(&other)));
                }
                None => self.start(),
            },
            None => {}
        }
        let Some(running) = &self.running else {
            return;
        };
        let hung = running.connection.hung(now, WRITE_HANG, ANSWER_HANG);
        let log = &self.inner.log;
        self.inner.update(|locked| {
            if locked.hung != hung {
                log.event(if hung {
                    "Not responding"
                } else {
                    "Responds again"
                });
                locked.hung = hung;
            }
            if locked.reload_check.is_some_and(|time| now >= time)
                && let Some(connection) = locked.ready()
            {
                connection.notify(
                    "rust-analyzer/runFlycheck",
                    Some(json!({ "textDocument": null })),
                );
                locked.reload_check = None;
            }
        });
    }
}

fn describe(status: Option<ExitStatus>) -> String {
    status.map_or_else(|| "not reaped".into(), |status| status.to_string())
}

fn drain(mut stderr: ChildStderr, log: &Log) {
    let mut buffer = [0; 8192];
    while let Ok(n @ 1..) = stderr.read(&mut buffer) {
        log.write(&buffer[..n]);
    }
}

#[expect(deprecated, reason = "servers still read rootUri")]
fn initialize_params(config: &Config) -> InitializeParams {
    let root = sync::uri(&config.root);
    let diagnostics = DiagnosticsCapabilities {
        related_information: Some(true),
        tag_support: Some(ClientDiagnosticsTagOptions {
            value_set: vec![DiagnosticTag::Unnecessary, DiagnosticTag::Deprecated],
        }),
        code_description_support: Some(true),
        data_support: Some(true),
    };
    let name = config
        .root
        .file_name()
        .map_or_else(|| root.clone(), |name| name.to_string_lossy().into_owned());
    InitializeParams {
        process_id: Some(std::process::id() as i32),
        client_info: Some(ClientInfo {
            name: "Verstack".into(),
            version: Some(env!("CARGO_PKG_VERSION").into()),
        }),
        root_uri: Some(root.clone().into()),
        initialization_options: Some(config.settings.clone()),
        capabilities: ClientCapabilities {
            general: Some(GeneralClientCapabilities {
                position_encodings: Some(vec![
                    PositionEncodingKind::UTF8,
                    PositionEncodingKind::UTF16,
                ]),
                ..Default::default()
            }),
            text_document: Some(TextDocumentClientCapabilities {
                synchronization: Some(TextDocumentSyncClientCapabilities {
                    did_save: Some(true),
                    ..Default::default()
                }),
                // With pull, rust-analyzer pushes only the problems of cargo.
                diagnostic: Some(DiagnosticClientCapabilities {
                    diagnostics_capabilities: diagnostics.clone(),
                    ..Default::default()
                }),
                publish_diagnostics: Some(PublishDiagnosticsClientCapabilities {
                    diagnostics_capabilities: diagnostics,
                    ..Default::default()
                }),
                hover: Some(HoverClientCapabilities {
                    content_format: Some(vec![MarkupKind::Markdown]),
                    ..Default::default()
                }),
                // Links give the asked word, for the underline.
                definition: Some(DefinitionClientCapabilities {
                    link_support: Some(true),
                    ..Default::default()
                }),
                type_definition: Some(TypeDefinitionClientCapabilities {
                    link_support: Some(true),
                    ..Default::default()
                }),
                implementation: Some(ImplementationClientCapabilities {
                    link_support: Some(true),
                    ..Default::default()
                }),
                references: Some(ReferenceClientCapabilities::default()),
                document_highlight: Some(DocumentHighlightClientCapabilities::default()),
                completion: Some(CompletionClientCapabilities {
                    completion_item: Some(ClientCompletionItemOptions {
                        snippet_support: Some(true),
                        insert_replace_support: Some(true),
                        label_details_support: Some(true),
                        deprecated_support: Some(true),
                        tag_support: Some(CompletionItemTagOptions {
                            value_set: vec![CompletionItemTag::Deprecated],
                        }),
                        // The imports come only from a resolve. The documentation and the detail are not shown
                        // yet; as resolvable fields they stay out of the list, which is then smaller.
                        resolve_support: Some(ClientCompletionItemResolveOptions {
                            properties: ["additionalTextEdits", "documentation", "detail"]
                                .map(String::from)
                                .into(),
                        }),
                        insert_text_mode_support: Some(ClientCompletionItemInsertTextModeOptions {
                            value_set: vec![
                                InsertTextMode::AsIs,
                                InsertTextMode::AdjustIndentation,
                            ],
                        }),
                        documentation_format: Some(vec![MarkupKind::Markdown]),
                        ..Default::default()
                    }),
                    insert_text_mode: Some(InsertTextMode::AdjustIndentation),
                    context_support: Some(true),
                    ..Default::default()
                }),
                signature_help: Some(SignatureHelpClientCapabilities {
                    signature_information: Some(ClientSignatureInformationOptions {
                        documentation_format: Some(vec![MarkupKind::Markdown]),
                        parameter_information: Some(ClientSignatureParameterInformationOptions {
                            label_offset_support: Some(true),
                        }),
                        active_parameter_support: Some(true),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                // Without the literals rust-analyzer gives no actions.
                code_action: Some(CodeActionClientCapabilities {
                    code_action_literal_support: Some(ClientCodeActionLiteralOptions {
                        code_action_kind: ClientCodeActionKindOptions {
                            value_set: vec![
                                CodeActionKind::Empty,
                                CodeActionKind::QuickFix,
                                CodeActionKind::Refactor,
                                CodeActionKind::RefactorExtract,
                                CodeActionKind::RefactorInline,
                                CodeActionKind::RefactorMove,
                                CodeActionKind::RefactorRewrite,
                            ],
                        },
                    }),
                    data_support: Some(true),
                    resolve_support: Some(ClientCodeActionResolveOptions {
                        properties: vec!["edit".into()],
                    }),
                    honors_change_annotations: Some(true),
                    ..Default::default()
                }),
                rename: Some(RenameClientCapabilities {
                    prepare_support: Some(true),
                    honors_change_annotations: Some(true),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            window: Some(WindowClientCapabilities {
                work_done_progress: Some(true),
                ..Default::default()
            }),
            workspace: Some(WorkspaceClientCapabilities {
                configuration: Some(true),
                did_change_watched_files: Some(DidChangeWatchedFilesClientCapabilities {
                    dynamic_registration: Some(false),
                    ..Default::default()
                }),
                diagnostics: Some(DiagnosticWorkspaceClientCapabilities {
                    refresh_support: Some(true),
                }),
                // No `fileOperations.willRename`: with it rust-analyzer leaves the edits of a module rename out of
                // the answer to Rename.
                workspace_edit: Some(WorkspaceEditClientCapabilities {
                    document_changes: Some(true),
                    resource_operations: Some(vec![
                        ResourceOperationKind::Create,
                        ResourceOperationKind::Rename,
                    ]),
                    failure_handling: Some(FailureHandlingKind::Undo),
                    change_annotation_support: Some(ChangeAnnotationsSupportOptions {
                        groups_on_label: Some(false),
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            experimental: Some(json!({
                "serverStatusNotification": true,
                "snippetTextEdit": true,
                "codeActionGroup": true,
                "commands": { "commands": [completion::PARAMETER_HINTS, edit::RENAME] },
            })),
            ..Default::default()
        },
        workspace_folders_initialize_params: WorkspaceFoldersInitializeParams {
            workspace_folders: Some(
                vec![WorkspaceFolder {
                    uri: root.into(),
                    name,
                }]
                .into(),
            ),
        },
        ..Default::default()
    }
}

/// The log file of one server: its standard error and the events of Verstack.
struct Log {
    file: Mutex<Option<(File, u64)>>,
    start: Instant,
}

impl Log {
    fn open(path: &Path) -> Self {
        let file = path
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| OpenOptions::new().create(true).append(true).open(path))
            .inspect_err(|error| log::warn!("cannot open the log {}: {error}", path.display()))
            .ok()
            .map(|file| {
                let length = file.metadata().map_or(0, |metadata| metadata.len());
                (file, length)
            });
        Self {
            file: Mutex::new(file),
            start: Instant::now(),
        }
    }

    fn event(&self, text: impl fmt::Display) {
        let mut line = Capped(String::new());
        let _ = write!(
            line,
            "[verstack {:.3}] {text}",
            self.start.elapsed().as_secs_f64()
        );
        let mut line = line.0;
        if line.len() >= EVENT_LIMIT {
            line.push_str(" [cut at 64 KB]");
        }
        line.push('\n');
        self.write(line.as_bytes());
    }

    fn write(&self, bytes: &[u8]) {
        let mut file = self
            .file
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some((file, length)) = file.as_mut() else {
            return;
        };
        if *length + bytes.len() as u64 > LOG_LIMIT {
            let note = b"[verstack] The log was cut at 10 MB.\n";
            if file.set_len(0).is_ok() && file.write_all(note).is_ok() {
                *length = note.len() as u64;
            }
        }
        if file.write_all(bytes).is_ok() {
            *length += bytes.len() as u64;
        }
    }

    /// For the output of a program that writes to the log itself.
    fn file(&self) -> Option<File> {
        let file = self
            .file
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        file.as_ref().and_then(|(file, _)| file.try_clone().ok())
    }
}

/// A text that takes at most [`EVENT_LIMIT`] bytes and drops the rest.
struct Capped(String);

impl fmt::Write for Capped {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let mut end = text.len().min(EVENT_LIMIT.saturating_sub(self.0.len()));
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        self.0.push_str(&text[..end]);
        Ok(())
    }
}

impl Server {
    /// Does not start the server: call [`LanguageService::start`].
    pub fn new(launcher: Launcher, config: Config) -> Self {
        let (orders, receiver) = mpsc::channel();
        let (diagnostics, events) = mpsc::channel();
        let log = Arc::new(Log::open(&config.log));
        let root = config.root.clone();
        let inner = Arc::new(Inner {
            config,
            launcher,
            log,
            orders,
            diagnostics,
            state: Mutex::new(Locked::new()),
        });
        let weak = Arc::downgrade(&inner);
        thread::Builder::new()
            .name("lsp diagnostics".into())
            .spawn(move || diagnostics::run(weak, events, root))
            .expect("a thread for the problems");
        let supervisor = Supervisor {
            inner: inner.clone(),
            orders: receiver,
            generation: 0,
            running: None,
            install: None,
            crashes: Crashes::default(),
            missing: None,
            component_next: false,
        };
        thread::Builder::new()
            .name("lsp supervisor".into())
            .spawn(move || supervisor.run())
            .expect("a thread for the supervisor");
        Self { inner }
    }

    /// The files of the Rust server get rustfmt.
    fn formats(&self) -> bool {
        self.inner.config.language_id == "rust"
    }

    pub fn log_path(&self) -> &Path {
        &self.inner.config.log
    }

    /// The text of a document as rust-analyzer has it, to find a desync.
    pub fn server_text(&self, path: &Path) -> BoxFuture<'static, Result<String, Unavailable>> {
        let mut locked = self.inner.lock();
        let held = locked.held.remove(path).unwrap_or_default();
        let Some(connection) = locked.ready() else {
            return future::ready(Err(Unavailable::NotReady)).boxed();
        };
        let uri: Arc<str> = sync::uri(path).into();
        // The answer must have the current text, also while the server loads.
        for text in held {
            connection.change(uri.clone(), text);
        }
        let params = TextDocumentIdentifier { uri: (*uri).into() };
        connection
            .ask::<String>("rust-analyzer/viewFileText", params)
            .boxed()
    }
}

/// An answer to `textDocument/hover`. The capabilities ask for Markdown, so the older forms of the protocol do not
/// come.
#[derive(Deserialize)]
struct Hover {
    contents: MarkupContent,
    range: Option<gen_lsp_types::Range>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let (done, _) = oneshot::channel();
        self.inner.send(Order::ShutDown(End::Quit, done));
    }
}

impl LanguageService for Server {
    fn name(&self) -> &str {
        &self.inner.config.name
    }

    fn handles(&self, path: &Path) -> bool {
        let extension = path.extension().and_then(|extension| extension.to_str());
        extension
            .is_some_and(|extension| self.inner.config.extensions.iter().any(|e| e == extension))
    }

    fn status(&self) -> Status {
        self.inner.lock().status.clone()
    }

    fn subscribe(&self) -> channel::Receiver<()> {
        let (sender, receiver) = channel::channel(1);
        self.inner.lock().watchers.push(sender);
        receiver
    }

    fn take_messages(&self) -> Vec<Message> {
        mem::take(&mut self.inner.lock().messages)
    }

    fn take_diagnostics(&self) -> Diagnostics {
        let mut locked = self.inner.lock();
        Diagnostics {
            files: mem::take(&mut locked.sets).into_values().collect(),
            checked: locked.checked,
        }
    }

    fn origin(&self, path: &Path) -> Origin {
        let locked = self.inner.lock();
        (locked.folders.as_ref()).map_or(Origin::Other, |folders| folders.origin(path))
    }

    fn can(&self, question: Question) -> Can {
        if question == Question::Format {
            return if self.formats() { Can::Yes } else { Can::No };
        }
        let locked = self.inner.lock();
        match locked.live.as_ref().filter(|live| live.ready) {
            None => Can::NotReady,
            Some(live) if live.questions.contains(&question) => Can::Yes,
            Some(_) => Can::No,
        }
    }

    fn documentation(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
    ) -> Ask<Option<Documentation>> {
        let params = |position, _: &_| HoverParams {
            text_document_position_params: position,
            work_done_progress_params: Default::default(),
        };
        let convert = |hover: Option<Hover>, texts: &questions::Texts| {
            let value = hover.map(|hover| Documentation {
                range: (hover.range).map_or(texts.offset..texts.offset, |range| texts.asked(range)),
                markdown: hover.contents.value.into(),
            });
            Ok(questions::Converted {
                count: value.is_some().into(),
                value,
                dropped: 0,
                complete: true,
            })
        };
        let hover = "textDocument/hover";
        questions::ask(&self.inner, path, snapshot, offset, hover, params, convert)
    }

    fn targets(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
        question: Question,
    ) -> Ask<Targets> {
        let method = match question {
            Question::Declaration => "textDocument/definition",
            Question::TypeDeclaration => "textDocument/typeDefinition",
            Question::Implementation => "textDocument/implementation",
            _ => return future::ready(Err(Unavailable::NotSupported)).boxed(),
        };
        // The three requests take only the position.
        let params = |position, _: &_| position;
        questions::ask(
            &self.inner,
            path,
            snapshot,
            offset,
            method,
            params,
            questions::targets,
        )
    }

    fn usages(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
        declaration: bool,
    ) -> Ask<Option<Vec<Place>>> {
        let params = move |position, _: &_| ReferenceParams {
            context: ReferenceContext {
                include_declaration: declaration,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            text_document_position_params: position,
        };
        let references = "textDocument/references";
        questions::ask(
            &self.inner,
            path,
            snapshot,
            offset,
            references,
            params,
            questions::usages,
        )
    }

    fn highlight_usages(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
    ) -> Ask<Vec<(Range<usize>, Access)>> {
        let params = |position, _: &_| position;
        let highlight = "textDocument/documentHighlight";
        questions::ask(
            &self.inner,
            path,
            snapshot,
            offset,
            highlight,
            params,
            questions::highlights,
        )
    }

    fn completion(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
        trigger: Trigger,
    ) -> Ask<Vec<CompletionItem>> {
        let triggers = (self.inner.lock().live.as_ref()).is_some_and(|live| match trigger {
            Trigger::Typed(c) => live.triggers.contains(&c),
            _ => false,
        });
        let context = match trigger {
            Trigger::Typed(c) if triggers => CompletionContext {
                trigger_kind: CompletionTriggerKind::TriggerCharacter,
                trigger_character: Some(c.into()),
            },
            Trigger::Again => CompletionContext {
                trigger_kind: CompletionTriggerKind::TriggerForIncompleteCompletions,
                trigger_character: None,
            },
            _ => CompletionContext {
                trigger_kind: CompletionTriggerKind::Invoked,
                trigger_character: None,
            },
        };
        let params = move |position, _: &_| CompletionParams {
            context: Some(context.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            text_document_position_params: position,
        };
        let method = "textDocument/completion";
        questions::ask(
            &self.inner,
            path,
            snapshot,
            offset,
            method,
            params,
            completion::items,
        )
    }

    fn resolve(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        token: &Token,
    ) -> Ask<Vec<(Range<usize>, String)>> {
        let Some(resolvable) = token.0.downcast_ref::<completion::Resolvable>() else {
            return future::ready(Err(Unavailable::NotSupported)).boxed();
        };
        let generation = self.inner.lock().live.as_ref().map(|live| live.generation);
        if generation != Some(resolvable.generation) || resolvable.version != snapshot.version() {
            return future::ready(Err(Unavailable::Outdated)).boxed();
        }
        let item = resolvable.item.clone();
        let main = resolvable.main.clone();
        let convert =
            move |answer, texts: &questions::Texts| completion::resolved(answer, &main, texts);
        // The item holds its position, so the offset of the question does not matter.
        let method = "completionItem/resolve";
        questions::ask(
            &self.inner,
            path,
            snapshot,
            0,
            method,
            move |_, _: &_| item.clone(),
            convert,
        )
    }

    fn parameter_info(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
    ) -> Ask<Option<Signature>> {
        let params = |position, _: &_| SignatureHelpParams {
            context: None,
            work_done_progress_params: Default::default(),
            text_document_position_params: position,
        };
        let method = "textDocument/signatureHelp";
        questions::ask(
            &self.inner,
            path,
            snapshot,
            offset,
            method,
            params,
            completion::signature,
        )
    }

    /// Runs rustfmt, also while the server does not run.
    fn format(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        lines: Option<&[Range<usize>]>,
    ) -> Ask<Formatted> {
        if !self.formats() || !self.handles(path) {
            return future::ready(Err(Unavailable::NotSupported)).boxed();
        }
        format::format(&self.inner, path, snapshot, lines)
    }

    fn context_actions(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        range: Range<usize>,
    ) -> Ask<Vec<ContextAction>> {
        edit::actions(&self.inner, path, snapshot, range)
    }

    fn resolve_action(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        action: &ContextAction,
    ) -> Ask<Change> {
        edit::resolve_action(&self.inner, path, snapshot, action)
    }

    fn rename_target(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
    ) -> Ask<Result<RenameTarget, String>> {
        edit::rename_target(&self.inner, path, snapshot, offset)
    }

    fn rename(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
        new_name: &str,
    ) -> Ask<Change> {
        edit::rename(&self.inner, path, snapshot, offset, new_name)
    }

    fn open(&self, path: &Path, snapshot: &Snapshot, saved: &Snapshot) {
        if !self.handles(path) {
            return;
        }
        let mut locked = self.inner.lock();
        let reopen = locked
            .documents
            .insert(path.to_owned(), snapshot.clone())
            .is_some();
        self.inner.tell(Event::Open {
            path: path.to_owned(),
            snapshot: snapshot.clone(),
            saved: saved.clone(),
        });
        // `didOpen` has the current text.
        locked.held.remove(path);
        if let Some(connection) = locked.ready() {
            let uri: Arc<str> = sync::uri(path).into();
            if reopen {
                connection.close(uri.clone());
            }
            connection.open(uri, snapshot.clone());
        }
    }

    fn edit(&self, path: &Path, edited: &Edited) {
        if edited.patch.hunks.is_empty() {
            return;
        }
        let mut locked = self.inner.lock();
        let Some(current) = locked.documents.get_mut(path) else {
            return;
        };
        // A missed transaction would leave the server with another text. The full text repairs it.
        let text = if current.version() == edited.before.version() {
            Text::Patch(edited.clone())
        } else {
            Text::Full(edited.after.clone())
        };
        *current = edited.after.clone();
        self.inner.tell(Event::Edit {
            path: path.to_owned(),
            edited: edited.clone(),
        });
        if edited.reload {
            locked.reload_check = Some(Instant::now() + RELOAD_CHECK);
        }
        if locked.loading() {
            let held = locked.held.entry(path.to_owned()).or_default();
            held.push(text);
            // The full text then goes anyway, and each held snapshot keeps an old version of the text in memory.
            if sync::hunks(held) > sync::MAX_HUNKS {
                *held = vec![Text::Full(edited.after.clone())];
            }
        } else if let Some(connection) = locked.ready() {
            connection.change(sync::uri(path).into(), text);
            // rust-analyzer does not take the text of a library file. It reads the disk again only on a save.
            let library = (locked.folders.as_ref())
                .is_some_and(|folders| matches!(folders.origin(path), Origin::Library(_)));
            if edited.reload && library {
                connection.notify("textDocument/didSave", Some(saved(path)));
            }
        }
    }

    fn saved(&self, path: &Path, snapshot: &Snapshot) {
        let locked = self.inner.lock();
        if !locked.documents.contains_key(path) {
            return;
        }
        self.inner.tell(Event::Saved {
            path: path.to_owned(),
            snapshot: snapshot.clone(),
        });
        if let Some(connection) = locked.ready() {
            connection.notify("textDocument/didSave", Some(saved(path)));
            // A save is a good moment to see whether the server still reads: a person waits for the check.
            connection.request(PING, None::<()>, |_| {});
        }
    }

    fn close(&self, path: &Path) {
        let mut locked = self.inner.lock();
        locked.held.remove(path);
        if locked.documents.remove(path).is_none() {
            return;
        }
        self.inner.tell(Event::Close {
            path: path.to_owned(),
        });
        if let Some(connection) = locked.ready() {
            connection.close(sync::uri(path).into());
        }
    }

    fn start(&self) {
        self.inner.send(Order::Start);
    }

    fn install(&self) {
        self.inner.send(Order::Install);
    }

    fn restart(&self) {
        self.inner.send(Order::Restart);
    }

    fn stop(&self) {
        self.inner.send(Order::Stop);
    }

    fn shut_down(&self, end: End) -> BoxFuture<'static, ()> {
        let (done, finished) = oneshot::channel();
        self.inner.send(Order::ShutDown(end, done));
        async move {
            let _ = finished.await;
        }
        .boxed()
    }
}

fn saved(path: &Path) -> DidSaveTextDocumentParams {
    DidSaveTextDocumentParams {
        text_document: TextDocumentIdentifier {
            uri: sync::uri(path).into(),
        },
        text: None,
    }
}

/// A service without a supervisor and without a log file, for tests.
#[cfg(test)]
fn test_inner() -> Inner {
    let config = Config {
        name: "test".into(),
        program: Program::RustAnalyzer,
        args: Vec::new(),
        root: "/p".into(),
        env: Vec::new(),
        settings: Value::Null,
        language_id: "rust".into(),
        extensions: vec!["rs".into()],
        log: PathBuf::new(),
        timeouts: Timeouts::default(),
    };
    let log = Log {
        file: Mutex::new(None),
        start: Instant::now(),
    };
    Inner {
        config,
        launcher: Launcher::new(),
        log: Arc::new(log),
        orders: mpsc::channel().0,
        diagnostics: mpsc::channel().0,
        state: Mutex::new(Locked::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_third_crash_in_three_minutes_stops_the_restarts() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut crashes = Crashes::default();
        assert!(!crashes.crashed(at(0)));
        assert!(!crashes.crashed(at(60)));
        // The first crash is more than 3 minutes old now.
        assert!(!crashes.crashed(at(181)));
        assert!(crashes.crashed(at(200)), "three crashes in 140 s");
        crashes.clear();
        assert!(!crashes.crashed(at(201)), "Restart resets the count");
    }
}
