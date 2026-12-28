//! The language services of one project window: sections 2, 3 and 6 of `docs/specs/language-server.md`. In stage 2
//! the only service is rust-analyzer. [`crate::status_bar`] shows its state.
//!
//! Nothing that the project controls runs before trust. Then the environment of a terminal in the project is read
//! in the background, and the server starts. The window works all this time.

use std::{
    env, fs, mem,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use futures::{StreamExt as _, future::BoxFuture};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::h_flex;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use verstack_editor::Buffer;
use verstack_language::{End, LanguageService as _, Level, Missing, State, Status, Unavailable};
use verstack_lsp::{Config, Launcher, Server, environment, rust_analyzer};
use verstack_project::Change;

use crate::close::{Ending, Questions};
use crate::documents::Documents;
use crate::trust;

gpui_kit::actions!(
    verstack,
    [TrustProject, ShowLog, CompareTextWithRustAnalyzer]
);

/// Starts all child processes. `main` makes it on the main thread at program start: a child takes the signal mask
/// of the thread that starts it, and the background threads of GPUI block signals.
pub struct Launch(pub Launcher);

impl Global for Launch {}

/// Where Verstack keeps its own files. Tests give other folders.
pub struct Paths {
    /// `~/Library/Application Support/Verstack`.
    pub support: PathBuf,
    /// `~/Library/Logs/Verstack`.
    pub logs: PathBuf,
}

impl Global for Paths {}

impl Paths {
    /// `None` without HOME: then no project is trusted, and no server starts.
    pub fn of_home() -> Option<Self> {
        let library = PathBuf::from(env::var_os("HOME")?).join("Library");
        Some(Self {
            support: library.join("Application Support").join("Verstack"),
            logs: library.join("Logs").join("Verstack"),
        })
    }
}

/// The ends of the servers of closed windows. Verstack quits after them.
#[derive(Default)]
struct Endings(Vec<BoxFuture<'static, ()>>);

impl Global for Endings {}

pub fn take_endings(cx: &mut App) -> Vec<BoxFuture<'static, ()>> {
    mem::take(&mut cx.default_global::<Endings>().0)
}

/// Where messages show. At the top they hide the buttons of the banners.
const MESSAGES: Anchor = Anchor::BottomRight;

/// Compare Text asks again if the text changed during the question, or if the server gives an empty text: while
/// rust-analyzer loads, it can do so for about a second.
const COMPARE_TRIES: usize = 20;
const COMPARE_WAIT: Duration = Duration::from_millis(250);

/// During a load, each edit makes rust-analyzer end its progress and begin it again. The status bar keeps an ended
/// progress for this time, so that its label does not blink.
const PROGRESS_HOLD: Duration = Duration::from_secs(1);

/// The trust question comes by itself, so a person can type when it shows. An answer that comes sooner than this
/// is a key for the editor, and the question shows again.
pub const READ_TIME: Duration = Duration::from_millis(700);

/// A server start deletes the logs of rust-analyzer that did not change for this time.
const LOG_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The id of the notifications "not installed" and "failed". The popup of the status bar repeats them and
/// opens at the same place, so it removes them.
pub struct StateNote;

pub struct Services {
    root: PathBuf,
    window: AnyWindowHandle,
    documents: Entity<Documents>,
    questions: Questions,
    rust: Rust,
    /// A look for a Rust project runs.
    looking: bool,
    /// A change came while the look ran, so the look can miss it.
    look_again: bool,
    /// A trust question is open or waits for its turn.
    asking: bool,
    /// The message "not installed" showed in this window.
    told_missing: bool,
    /// When the progress of the load ended. Until [`PROGRESS_HOLD`] passed, the status keeps it.
    progress_ended: Option<Instant>,
    _hold: Task<()>,
    _status: Task<()>,
    _quit: Subscription,
}

/// What a trust question offers to trust.
#[derive(Clone, Copy)]
pub enum Trust {
    /// The project. Only this question comes by itself.
    Project,
    /// The folder of the project, with all projects in it.
    Parent,
}

/// The state of rust-analyzer in the window.
pub enum Rust {
    /// No Rust project, or the look for one runs: the status bar shows no item.
    None,
    /// The project is not trusted.
    SafeMode,
    /// The project is trusted, and Verstack reads the environment for the server.
    Starting,
    Running {
        server: Arc<Server>,
        status: Status,
    },
}

impl Services {
    pub fn new(
        root: PathBuf,
        documents: Entity<Documents>,
        questions: Questions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            root,
            window: window.window_handle(),
            documents,
            questions,
            rust: Rust::None,
            looking: false,
            look_again: false,
            asking: false,
            told_missing: false,
            progress_ended: None,
            _hold: Task::ready(()),
            _status: Task::ready(()),
            // macOS ends Verstack, or ⌘Q: GPUI gives 200 ms in all.
            _quit: cx.on_app_quit(|this, _| {
                let end = this.take_server().map(|server| server.shut_down(End::Quit));
                async move {
                    if let Some(end) = end {
                        end.await;
                    }
                }
            }),
        };
        this.look(cx);
        this
    }

    pub fn rust(&self) -> &Rust {
        &self.rust
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Why rust-analyzer gives no answers, in the words of section 7 of diagnostics.md. `None` while it starts or
    /// runs.
    pub fn not_running(services: Option<&Self>) -> Option<&'static str> {
        match services.map(Self::rust) {
            None | Some(Rust::None) => Some("No language service for this project."),
            Some(Rust::SafeMode) => Some("rust-analyzer does not run in Safe Mode."),
            Some(Rust::Starting) => None,
            Some(Rust::Running { status, .. }) => match status.state {
                State::NotInstalled(_)
                | State::Installing
                | State::Failed { .. }
                | State::Stopped => Some("rust-analyzer is not running. The status bar tells why."),
                _ => None,
            },
        }
    }

    pub fn server(&self) -> Option<&Arc<Server>> {
        match &self.rust {
            Rust::Running { server, .. } => Some(server),
            _ => None,
        }
    }

    /// A report of the watcher. A `Cargo.toml` that appears later starts the question or the server.
    pub fn changed(&mut self, change: &Change, cx: &mut Context<Self>) {
        let marks = match change {
            Change::Everything => true,
            Change::Paths(paths) => paths.iter().any(|path| marks_rust(&self.root, path)),
        };
        if marks {
            self.look(cx);
        }
    }

    /// Looks for a project that rust-analyzer finds, then asks about trust or starts the server.
    fn look(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.rust, Rust::None) {
            return;
        }
        // Without HOME nothing is trusted, and no server starts.
        let Some(paths) = cx.try_global::<Paths>() else {
            return;
        };
        if self.looking {
            self.look_again = true;
            return;
        }
        self.looking = true;
        let root = self.root.clone();
        let file = trust::file(&paths.support);
        let found =
            cx.background_spawn(
                async move { has_rust(&root).then(|| trust::is_trusted(&file, &root)) },
            );
        let window = self.window;
        cx.spawn(async move |this, cx| {
            let found = found.await;
            update(&this, window, cx, |this, _, cx| {
                this.looking = false;
                let again = mem::take(&mut this.look_again);
                match found {
                    None if again => this.look(cx),
                    None => {}
                    Some(true) => this.start(cx),
                    Some(false) => {
                        this.rust = Rust::SafeMode;
                        this.ask(Trust::Project, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The trust question of section 6, after the questions that wait before it: a window shows one native question
    /// at a time. The project works while the question waits.
    pub fn ask(&mut self, trust: Trust, cx: &mut Context<Self>) {
        let folder = match trust {
            Trust::Project => Some(self.root.clone()),
            Trust::Parent => self.root.parent().map(Path::to_path_buf),
        };
        let Some(folder) = folder else {
            return;
        };
        if self.asking || !matches!(self.rust, Rust::SafeMode) {
            return;
        }
        self.asking = true;
        let turn = self.questions.turn();
        let handle = self.window;
        cx.spawn(async move |this, cx| {
            let _turn = turn.await;
            let question = update(&this, handle, cx, |this, window, cx| {
                let (text, detail, ok, cancel) = match trust {
                    Trust::Project => (
                        format!("Trust the project “{}”?", name(&this.root)),
                        "rust-analyzer runs the build scripts and procedural macros of this project and its \
                         dependencies. They can start any program on this Mac.",
                        "Trust Project",
                        "Safe Mode",
                    ),
                    Trust::Parent => (
                        format!("Trust all projects in “{}”?", folder.display()),
                        "rust-analyzer runs the build scripts and procedural macros of each project in this folder \
                         and of their dependencies. They can start any program on this Mac.",
                        "Trust All",
                        "Cancel",
                    ),
                };
                // Return presses the first button, ⎋ the button of the kind Cancel. Only two buttons: GPUI gives
                // the keyboard focus, and so Space, to the last button that is neither the first nor Cancel
                // (`initial_focus_ix` of its macOS window). With two buttons there is none, and the focus stays on
                // Cancel.
                let buttons = [PromptButton::ok(ok), PromptButton::cancel(cancel)];
                let answer = window.prompt(PromptLevel::Warning, &text, Some(detail), &buttons, cx);
                (answer, cx.background_executor().now())
            });
            let Some((answer, shown)) = question else {
                return;
            };
            let answer = answer.await.ok();
            let after = cx.background_executor().now().duration_since(shown);
            update(&this, handle, cx, |this, _, cx| {
                this.asking = false;
                if answer.is_some() && after < READ_TIME {
                    log::info!("The trust question got an answer after {after:?}: it shows again.");
                    this.ask(trust, cx);
                    return;
                }
                if answer == Some(0) && matches!(this.rust, Rust::SafeMode) {
                    this.trusted(folder, cx);
                }
            });
        })
        .detach();
    }

    fn trusted(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if let Some(paths) = cx.try_global::<Paths>() {
            let file = trust::file(&paths.support);
            cx.background_spawn(async move {
                if let Err(error) = trust::trust(&file, &folder) {
                    log::warn!("Cannot write {}: {error}", file.display());
                }
            })
            .detach();
        }
        self.start(cx);
    }

    /// Reads the environment in the background, then starts the server.
    fn start(&mut self, cx: &mut Context<Self>) {
        self.rust = Rust::Starting;
        cx.notify();
        // Tests run without child processes.
        let (Some(launch), Some(paths)) = (cx.try_global::<Launch>(), cx.try_global::<Paths>())
        else {
            return;
        };
        let launcher = launch.0.clone();
        let logs = paths.logs.clone();
        cx.background_spawn(async move { delete_old_logs(&logs, SystemTime::now()) })
            .detach();
        let log = paths.logs.join(format!(
            "rust-analyzer-{}-{}.log",
            name(&self.root),
            std::process::id()
        ));
        let root = self.root.clone();
        let window = self.window;
        cx.spawn(async move |this, cx| {
            let server = cx
                .background_spawn(async move {
                    let env = environment(&launcher, &root);
                    let config: Config = rust_analyzer(root, env, log);
                    Arc::new(Server::new(launcher, config))
                })
                .await;
            update(&this, window, cx, |this, _, cx| this.run(server, cx));
        })
        .detach();
    }

    fn run(&mut self, server: Arc<Server>, cx: &mut Context<Self>) {
        if !matches!(self.rust, Rust::Starting) {
            return;
        }
        server.start();
        self.documents.update(cx, |documents, cx| {
            documents.add_service(server.clone(), cx)
        });
        let mut wake = server.subscribe();
        self.rust = Rust::Running {
            status: server.status(),
            server,
        };
        let handle = self.window;
        // The status is a newest value: many changes give one wake and one frame.
        self._status = cx.spawn(async move |this, cx| {
            loop {
                let more = update(&this, handle, cx, |this, window, cx| {
                    this.status_changed(window, cx)
                });
                if more.is_none() || wake.next().await.is_none() {
                    break;
                }
            }
        });
        cx.notify();
    }

    fn status_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Rust::Running { server, status } = &mut self.rust else {
            return;
        };
        let mut new = server.status();
        let loading = |status: &Status| matches!(status.state, State::Loading);
        if loading(&new) && loading(status) && new.progress.is_none() && status.progress.is_some() {
            let now = cx.background_executor().now();
            let ended = *self.progress_ended.get_or_insert(now);
            let rest = PROGRESS_HOLD.saturating_sub(now.duration_since(ended));
            if rest.is_zero() {
                self.progress_ended = None;
            } else {
                new.progress = status.progress.clone();
                let handle = self.window;
                self._hold = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(rest).await;
                    update(&this, handle, cx, |this, window, cx| {
                        this.status_changed(window, cx)
                    });
                });
            }
        } else {
            self.progress_ended = None;
        }
        if new != *status {
            log::debug!("rust-analyzer: {new:?}");
        }
        let failed = match &new.state {
            State::Failed { reason } if !matches!(status.state, State::Failed { .. }) => {
                Some(reason.clone())
            }
            _ => None,
        };
        let missing = match &new.state {
            State::NotInstalled(missing) if !self.told_missing => Some(missing.clone()),
            _ => None,
        };
        *status = new;
        // In the same wake as the state: with Stop, the signs and the problems go together.
        self.documents.update(cx, |documents, cx| {
            documents.take_diagnostics(server.as_ref(), status, cx)
        });
        let messages = server.take_messages();
        let this = cx.entity().downgrade();
        for message in messages {
            let note = match message.level {
                Level::Error => Notification::error(message.text),
                Level::Warning => Notification::warning(message.text),
            };
            window.push_notification(note.title("rust-analyzer").placement(MESSAGES), cx);
        }
        if let Some(missing) = missing {
            self.told_missing = true;
            let (label, act) = install_action(&missing);
            let note = Notification::warning(missing_text(&missing))
                .title("rust-analyzer: not installed")
                .id::<StateNote>()
                .placement(MESSAGES)
                .action(server_button("install", label, act, this.clone()));
            window.push_notification(note, cx);
        }
        if let Some(reason) = failed {
            let note = Notification::error(reason)
                .title("rust-analyzer: failed")
                .id::<StateNote>()
                .placement(MESSAGES)
                .content(|_, _, _| {
                    // In a column the button gets the full width and puts its label in the middle.
                    h_flex()
                        .child(
                            Button::new("show-log")
                                .label("Show Log")
                                .link()
                                .xsmall()
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(ShowLog), cx)
                                }),
                        )
                        .into_any_element()
                })
                .action(server_button(
                    "restart",
                    "Restart",
                    |server| server.restart(),
                    this,
                ));
            window.push_notification(note, cx);
        }
        cx.notify();
    }

    /// Ends the server of a window that is gone: slowly for a close, fast for a quit (section 3 "End"). Verstack
    /// quits only after the end.
    pub fn end(&mut self, ending: Ending, cx: &mut Context<Self>) {
        let end = match ending {
            Ending::Window => End::Close,
            Ending::Quit => End::Quit,
        };
        if let Some(server) = self.take_server() {
            cx.default_global::<Endings>().0.push(server.shut_down(end));
        }
    }

    fn take_server(&mut self) -> Option<Arc<Server>> {
        match mem::replace(&mut self.rust, Rust::None) {
            Rust::Running { server, .. } => Some(server),
            other => {
                self.rust = other;
                None
            }
        }
    }

    /// Compare Text with rust-analyzer: the text of the server and of the document must be equal. The result goes
    /// to a message and to the log of Verstack.
    pub fn compare(
        &self,
        path: PathBuf,
        buffer: Entity<Buffer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(server) = self.server().cloned() else {
            let note = Notification::warning("rust-analyzer does not run in this window.");
            window.push_notification(note.placement(MESSAGES), cx);
            return;
        };
        let handle = self.window;
        cx.spawn(async move |this, cx| {
            let mut tries = 0;
            let result = loop {
                // The question goes in the same step as the snapshot, after the edits of this snapshot. A server
                // can also apply a later edit before it answers, so a change during the question asks again.
                let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
                let text = server.server_text(&path).await;
                let changed = buffer.read_with(cx, |buffer, _| buffer.document().version())
                    != snapshot.version();
                match text {
                    Ok(text)
                        if (changed || (text.is_empty() && snapshot.len() > 0))
                            && tries < COMPARE_TRIES =>
                    {
                        tries += 1;
                        cx.background_executor().timer(COMPARE_WAIT).await;
                    }
                    Ok(_) if changed => break unavailable(&Unavailable::Outdated),
                    Ok(text) => {
                        break cx
                            .background_spawn(async move {
                                difference(&text, &snapshot.text(0..snapshot.len()))
                            })
                            .await;
                    }
                    Err(error) => break unavailable(&error),
                }
            };
            log::info!(
                "Compare Text with rust-analyzer, {}: {result}",
                path.display()
            );
            update(&this, handle, cx, |_, window, cx| {
                let note = Notification::info(result).title("Compare Text with rust-analyzer");
                window.push_notification(note.placement(MESSAGES), cx);
            });
        })
        .detach();
    }
}

/// The action of a message: it closes the message and gives the server an order.
fn server_button(
    id: &'static str,
    label: &'static str,
    act: fn(&Server),
    this: WeakEntity<Services>,
) -> impl Fn(&mut Notification, &mut Window, &mut Context<Notification>) -> Button + 'static {
    move |_, _, cx| {
        let (this, note) = (this.clone(), cx.entity());
        Button::new(id).label(label).on_click(move |_, window, cx| {
            note.update(cx, |note, cx| note.dismiss(window, cx));
            if let Some(server) = this
                .upgrade()
                .and_then(|this| this.read(cx).server().cloned())
            {
                act(&server);
            }
        })
    }
}

/// Runs `update` in the window of the services. `None` if the window or the services are gone.
fn update<R>(
    this: &WeakEntity<Services>,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
    update: impl FnOnce(&mut Services, &mut Window, &mut Context<Services>) -> R,
) -> Option<R> {
    cx.update_window(window, |_, window, cx| {
        this.update(cx, |this, cx| update(this, window, cx)).ok()
    })
    .ok()
    .flatten()
}

/// rust-analyzer finds a project here: `rust-project.json` or `Cargo.toml` in the root or a parent folder, or
/// `Cargo.toml` in a folder of the root.
fn has_rust(root: &Path) -> bool {
    let marked = |folder: &Path| {
        ["Cargo.toml", "rust-project.json"]
            .iter()
            .any(|name| folder.join(name).is_file())
    };
    root.ancestors().any(marked)
        || fs::read_dir(root).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.path().join("Cargo.toml").is_file())
        })
}

/// A change of this path can make the root a Rust project: the root, an entry of it, or a `Cargo.toml` in a folder
/// of it. A report of a folder stands for all that is in it.
fn marks_rust(root: &Path, path: &Path) -> bool {
    let Ok(rest) = path.strip_prefix(root) else {
        return false;
    };
    match rest.components().count() {
        0 | 1 => true,
        2 => path.file_name() == Some("Cargo.toml".as_ref()),
        _ => false,
    }
}

/// The message and the action of section 2, "No server".
pub fn missing_text(missing: &Missing) -> String {
    match missing {
        Missing::Component { toolchain } => {
            format!("rust-analyzer is not installed for the toolchain {toolchain}.")
        }
        Missing::Toolchain { toolchain } => {
            format!("The toolchain {toolchain} of this project is not installed.")
        }
        Missing::Program => {
            "Verstack cannot find rust-analyzer. Install it with rustup or Homebrew, then click \
                             Retry."
                .into()
        }
    }
}

pub fn install_action(missing: &Missing) -> (&'static str, fn(&Server)) {
    match missing {
        Missing::Component { .. } => ("Install", |server| server.install()),
        Missing::Toolchain { .. } => ("Install Toolchain", |server| server.install()),
        Missing::Program => ("Retry", |server| server.start()),
    }
}

fn difference(server: &str, mine: &str) -> String {
    if server == mine {
        return "The texts are equal.".into();
    }
    let same = server
        .split('\n')
        .zip(mine.split('\n'))
        .take_while(|(a, b)| a == b)
        .count();
    format!(
        "The texts differ from line {}: rust-analyzer has {} bytes, Verstack has {} bytes.",
        same + 1,
        server.len(),
        mine.len()
    )
}

fn unavailable(error: &Unavailable) -> String {
    match error {
        Unavailable::NotReady => "rust-analyzer is not ready.".into(),
        Unavailable::NotSupported => "rust-analyzer cannot show its text.".into(),
        Unavailable::Outdated => "The text changed during the question. Try again.".into(),
        Unavailable::Stopped => "rust-analyzer stopped.".into(),
        Unavailable::Failed(reason) => format!("rust-analyzer: {reason}"),
    }
}

/// The folder name, or the path if it has none.
fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Deletes the files `rust-analyzer-*.log` in `folder` that did not change for [`LOG_AGE`]. Subfolders, links and
/// other files stay.
fn delete_old_logs(folder: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let ours = name
            .to_str()
            .is_some_and(|name| name.starts_with("rust-analyzer-") && name.ends_with(".log"));
        // The metadata of an entry does not follow a link.
        let old = ours
            && entry.metadata().is_ok_and(|metadata| {
                metadata.is_file()
                    && metadata.modified().is_ok_and(|modified| {
                        now.duration_since(modified).is_ok_and(|age| age > LOG_AGE)
                    })
            });
        if old && let Err(error) = fs::remove_file(entry.path()) {
            log::warn!("Cannot delete {}: {error}", entry.path().display());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::time::{Duration, SystemTime};

    use super::{LOG_AGE, delete_old_logs};

    /// The mistakes: the age is counted the wrong way, so the log of a running server goes; or the cleanup takes
    /// other files, or goes into subfolders.
    #[test]
    fn only_old_logs_of_rust_analyzer_go_away() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        let now = SystemTime::now();
        let old = now - LOG_AGE - Duration::from_secs(60);
        let files = [
            ("rust-analyzer-p-1.log", old),
            ("rust-analyzer-p-2.log", now),
            ("verstack.log", old),
            ("sub/rust-analyzer-p-3.log", old),
        ];
        for (name, modified) in files {
            let file = File::create(dir.path().join(name)).unwrap();
            file.set_modified(modified).unwrap();
        }
        delete_old_logs(dir.path(), now);
        let left: Vec<_> = files
            .iter()
            .filter(|(name, _)| dir.path().join(name).exists())
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(
            left,
            [
                "rust-analyzer-p-2.log",
                "verstack.log",
                "sub/rust-analyzer-p-3.log"
            ]
        );
    }
}
