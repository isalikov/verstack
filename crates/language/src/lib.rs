//! What the IDE asks about code. A [`LanguageService`] answers; a language server is one kind of service.
//!
//! - No type of a protocol or of GPUI is here. A position is a byte offset in a [`Snapshot`], or a [`Point`] in
//!   a file that is not open.
//! - Each answer names the [`Version`] of the document that the question named.
//! - A question never blocks. A drop of its future cancels it.

use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use futures::future::BoxFuture;
use verstack_text::{Patch, Point, Snapshot, Version};

/// One transaction of a document: an edit, undo, redo or reload.
#[derive(Clone)]
pub struct Edited {
    pub before: Snapshot,
    pub patch: Arc<Patch>,
    pub after: Snapshot,
    /// The text came from the disk. A server that checks the code on save can then check it again.
    pub reload: bool,
}

/// A source of answers about code. Paths are real paths.
pub trait LanguageService: Send + Sync {
    /// For example "rust-analyzer".
    fn name(&self) -> &str;
    fn handles(&self, path: &Path) -> bool;
    fn status(&self) -> Status;
    /// Wakes when the status changes, a message comes or diagnostics change. Many changes can give one wake.
    fn subscribe(&self) -> futures::channel::mpsc::Receiver<()>;
    /// Takes the messages that came since the last call. Show each one as a notification.
    fn take_messages(&self) -> Vec<Message>;
    /// The files whose problems changed since the last call.
    fn take_diagnostics(&self) -> Diagnostics;
    fn can(&self, question: Question) -> Can;
    /// Quick Documentation at `offset`. An old snapshot gives [`Unavailable::Outdated`]. While the server loads, a
    /// document with held edits gives [`Unavailable::NotReady`], and an empty answer with `complete: false` means
    /// "not yet", not "no documentation".
    fn documentation(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
    ) -> Ask<Option<Documentation>>;

    // Cheap: they only queue work.
    /// `saved` is the text of the last save or reload: cargo reads that one.
    fn open(&self, path: &Path, snapshot: &Snapshot, saved: &Snapshot);
    fn edit(&self, path: &Path, edited: &Edited);
    fn saved(&self, path: &Path, snapshot: &Snapshot);
    fn close(&self, path: &Path);

    /// Start and Retry.
    fn start(&self);
    /// Install or Install Toolchain, then start.
    fn install(&self);
    fn restart(&self);
    fn stop(&self);
    /// Ends the service. Ready when no process of it is left.
    fn shut_down(&self, end: End) -> BoxFuture<'static, ()>;
}

/// How much time the end has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The window closes: the server can end in its own way, in about 3 s.
    Close,
    /// The program quits and has 200 ms.
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    /// The newest task of the server that is not finished.
    pub progress: Option<Progress>,
    /// What the server said about its health. During an install, the last line of the installer.
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    NotInstalled(Missing),
    Installing,
    Starting,
    Loading,
    Ready(Health),
    NotResponding,
    Failed { reason: String },
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missing {
    /// The toolchain is installed without the server.
    Component { toolchain: String },
    /// The toolchain of the project is not installed.
    Toolchain { toolchain: String },
    /// Nothing found.
    Program,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Ok,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub title: String,
    pub message: Option<String>,
    pub percent: Option<u8>,
}

/// Something that the person must see once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub level: Level,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Question {
    Diagnostics,
    Documentation,
    Declaration,
    TypeDeclaration,
    Implementation,
    Usages,
    HighlightUsages,
    Completion,
    ParameterInfo,
    Format,
    ContextActions,
    Rename,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Can {
    Yes,
    NotReady,
    No,
}

/// The answer to a question, or why there is none.
pub type Ask<T> = BoxFuture<'static, Result<Answer<T>, Unavailable>>;

#[derive(Clone, Debug)]
pub struct Answer<T> {
    /// Of the document that the question named.
    pub version: Version,
    pub value: T,
    /// `false` while the server loads, or when it says that a list is not complete.
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unavailable {
    NotReady,
    NotSupported,
    /// The document changed. Ask again if the person waits for the answer.
    Outdated,
    Stopped,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    pub at: At,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    /// An open document at this version.
    Open {
        version: Version,
        range: Range<usize>,
    },
    /// A file that is not open, as it is on disk.
    Disk { range: Range<Point> },
}

/// The kinds of problems, from low to high: the highest kind is the maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    WeakWarning,
    Warning,
    Error,
}

/// A problem in the code. Section 1 of `docs/specs/diagnostics.md` tells how it looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic<P = usize> {
    /// Bytes in the snapshot of the set's version, or a [`Point`] on disk.
    pub range: Range<P>,
    pub severity: Severity,
    /// Grey text instead of a wave.
    pub unused: bool,
    /// Strikethrough instead of a wave.
    pub deprecated: bool,
    pub message: Arc<str>,
    /// The full text of rustc.
    pub full_text: Option<Arc<str>>,
    pub code: Option<Code>,
    /// The places in the project first.
    pub related: Arc<[Related]>,
    /// Unique in its service. Step 6 asks for fixes by it.
    pub id: DiagnosticId,
}

/// For example E0308, with the page that explains it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub name: Arc<str>,
    pub url: Option<Arc<str>>,
}

/// Another place that a problem names, for example where a value moved. In another open document it has the
/// version of that document. In a file that is not open, it is [`At::Disk`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Related {
    pub place: Place,
    pub message: Arc<str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DiagnosticId(pub u64);

/// All problems of one service in one file, sorted by start. A new one replaces the old one. Empty items clear the
/// file. An open file without a set has no answer yet.
#[derive(Clone, Debug)]
pub enum FileDiagnostics {
    /// An open document. `version` is the newest one that the service knew when it made the set: move the set
    /// from there with `patches_since`.
    Open {
        path: PathBuf,
        version: Version,
        items: Arc<[Diagnostic]>,
        /// No crate includes the file, so the server does not check it.
        outside_crates: bool,
    },
    /// A file that is not open, as it is on disk.
    Disk {
        path: PathBuf,
        items: Arc<[Diagnostic<Point>]>,
    },
    /// The service has no answer for the file any more: after Stopped, Failed and Not installed. An empty set would
    /// say "no problems" while the next server loads.
    Gone { path: PathBuf },
}

/// What [`LanguageService::take_diagnostics`] gives.
#[derive(Clone, Debug, Default)]
pub struct Diagnostics {
    pub files: Vec<FileDiagnostics>,
    /// A cargo check ended since the start of the service. It is false again after Stopped, Failed and Not
    /// installed, because their sets are gone too.
    pub checked: bool,
}

/// The documentation of a name, for Quick Documentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Documentation {
    pub markdown: Arc<str>,
    /// The range of the name in the snapshot of the question.
    pub range: Range<usize>,
}

/// The services of one project window.
#[derive(Default)]
pub struct Languages {
    services: Vec<Arc<dyn LanguageService>>,
}

impl Languages {
    pub fn add(&mut self, service: Arc<dyn LanguageService>) {
        self.services.push(service);
    }

    /// The services for a file, the first one first.
    pub fn of<'a>(&'a self, path: &'a Path) -> impl Iterator<Item = &'a Arc<dyn LanguageService>> {
        self.services
            .iter()
            .filter(move |service| service.handles(path))
    }
}
