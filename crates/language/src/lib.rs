//! What the IDE asks about code. A [`LanguageService`] answers; a language server is one kind of service.
//!
//! - No type of a protocol or of GPUI is here. A position is a byte offset in a [`Snapshot`], or a [`Point`] in
//!   a file that is not open.
//! - Each answer names the [`Version`] of the document that the question named.
//! - A question never blocks. A drop of its future cancels it.

use std::{
    any::Any,
    fmt,
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use futures::{
    FutureExt,
    future::{self, BoxFuture},
};
use verstack_project::TextFile;
use verstack_text::{Edit, Patch, Point, Snapshot, Version};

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
    /// Whether the service can answer `question` now. [`Can::NotReady`]: it has no server that runs. While the server
    /// loads, the answer is [`Can::Yes`], but a question about a document with held edits gives
    /// [`Unavailable::NotReady`]. Treat that as "wait for Ready", the same as an empty answer with `complete: false`.
    fn can(&self, question: Question) -> Can;
    /// Whether `path` is a library source or a file that the build generated. Cheap: no disk read. [`Origin::Other`]
    /// while the service does not know its folders, before its first start.
    fn origin(&self, path: &Path) -> Origin;

    // Questions at a position. An old snapshot gives [`Unavailable::Outdated`], and so does an edit of the document
    // before the answer. While the server loads, a document with held edits gives [`Unavailable::NotReady`], and an
    // empty answer with `complete: false` means "not yet", not "nothing".
    /// Quick Documentation at `offset`.
    fn documentation(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
    ) -> Ask<Option<Documentation>>;
    /// [`Question::Declaration`], [`Question::TypeDeclaration`] or [`Question::Implementation`] at `offset`. Other
    /// questions give [`Unavailable::NotSupported`].
    fn targets(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
        question: Question,
    ) -> Ask<Targets>;
    /// Find Usages of the name at `offset`, with its declaration or without it. `None`: there is no name.
    fn usages(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
        declaration: bool,
    ) -> Ask<Option<Vec<Place>>>;
    /// The usages in this document of the name at `offset`, for the highlight at the caret. Ranges in `snapshot`.
    fn highlight_usages(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
    ) -> Ask<Vec<(Range<usize>, Access)>>;
    /// Completion at `offset`. `complete: false`: ask again with [`Trigger::Again`] after the next key, and take
    /// all rows of the new answer. While the server loads, [`Unavailable::NotReady`].
    fn completion(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
        trigger: Trigger,
    ) -> Ask<Vec<CompletionItem>>;
    /// All more edits of an item, with its imports. Use them in place of [`CompletionItem::edits`]. `snapshot`
    /// must be at the version of the answer that gave the item; another version, or a server that started again
    /// since then, gives [`Unavailable::Outdated`].
    fn resolve(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        token: &Token,
    ) -> Ask<Vec<(Range<usize>, String)>>;
    /// Parameter Info at `offset`. `None`: no call there. While the server loads, [`Unavailable::NotReady`].
    fn parameter_info(
        &self,
        path: &Path,
        snapshot: &Snapshot,
        offset: usize,
    ) -> Ask<Option<Signature>>;
    /// Reformat Code: the edits that format the text of `snapshot`. With `lines` (from 0, the end not included), only
    /// the changed blocks inside these lines that change nothing but whitespace and commas. Apply the edits at the
    /// version of the answer. Section 2 of `docs/specs/refactor.md`.
    fn format(
        &self,
        _path: &Path,
        _snapshot: &Snapshot,
        _lines: Option<&[Range<usize>]>,
    ) -> Ask<Formatted> {
        future::ready(Err(Unavailable::NotSupported)).boxed()
    }
    /// Show Context Actions: the actions for `range` of `snapshot`, in the order of the service. While the server
    /// loads, the list can lack actions, and `complete` is false. An action that Verstack cannot do is left out.
    /// Section 3 of `docs/specs/refactor.md`.
    fn context_actions(
        &self,
        _path: &Path,
        _snapshot: &Snapshot,
        _range: Range<usize>,
    ) -> Ask<Vec<ContextAction>> {
        future::ready(Err(Unavailable::NotSupported)).boxed()
    }
    /// The change of an action without one. `snapshot` must be at the version of the answer that gave the action;
    /// another version, or a server that started again since then, gives [`Unavailable::Outdated`].
    fn resolve_action(
        &self,
        _path: &Path,
        _snapshot: &Snapshot,
        _action: &ContextAction,
    ) -> Ask<Change> {
        future::ready(Err(Unavailable::NotSupported)).boxed()
    }
    /// The name that Rename changes at `offset`, or the reason of the service why there is none. While the server
    /// loads, the reason comes with `complete: false`. Section 4 of `docs/specs/refactor.md`.
    fn rename_target(
        &self,
        _path: &Path,
        _snapshot: &Snapshot,
        _offset: usize,
    ) -> Ask<Result<RenameTarget, String>> {
        future::ready(Err(Unavailable::NotSupported)).boxed()
    }
    /// The change that renames the name at `offset` to `new_name`. A name that the service refuses gives
    /// [`Unavailable::Failed`] with its reason, for example "Invalid name `1abc`: not an identifier".
    fn rename(
        &self,
        _path: &Path,
        _snapshot: &Snapshot,
        _offset: usize,
        _new_name: &str,
    ) -> Ask<Change> {
        future::ready(Err(Unavailable::NotSupported)).boxed()
    }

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

/// Where a file comes from. Section 3 of `docs/specs/navigation.md`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A file of the project, or another file that the person can change.
    Other,
    /// A library source, with the name for the banner: "serde 1.0.219", "alloc (Rust 1.101.0)".
    Library(String),
    /// A file in the target folder of the build.
    Generated,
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

/// How a completion question started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// The person typed this character.
    Typed(char),
    /// ⌃Space.
    Invoked,
    /// The next key while the list is open, because its answer was not complete.
    Again,
}

/// A row of the completion list. Its ranges are in the asked snapshot.
#[derive(Clone, Debug)]
pub struct CompletionItem {
    pub label: String,
    /// After the label, for example "(use std::sync::Arc)".
    pub label_detail: Option<String>,
    /// At the right edge, for example "fn(&mut self, i64) -> i64".
    pub description: Option<String>,
    pub kind: CompletionKind,
    pub deprecated: bool,
    /// The order of the server, the best first. `None`: use the label.
    pub sort_text: Option<String>,
    /// The typed text matches this text. `None`: use the label.
    pub filter_text: Option<String>,
    /// The new text, without the marks of a snippet. A line break has the indent of the line of `insert` after it.
    pub text: String,
    /// Ranges in `text`, in the order of the snippet: `$1`, `$2`, …, then `$0`. The first one gets the caret, and
    /// its text is selected. Empty: the caret goes to the end of `text`.
    pub stops: Vec<Range<usize>>,
    /// ⏎ replaces this range: the typed part of the word.
    pub insert: Range<usize>,
    /// ⇥ replaces this range: the whole word. `None`: the server gave one range only.
    pub replace: Option<Range<usize>>,
    /// More edits in the same document. Sorted; they do not overlap each other or the two ranges above.
    pub edits: Vec<(Range<usize>, String)>,
    /// Show Parameter Info after the accept.
    pub parameter_info: bool,
    /// For [`LanguageService::resolve`]. `None`: a resolve adds nothing.
    pub token: Option<Token>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionKind {
    Function,
    Method,
    Field,
    Variable,
    Constant,
    Struct,
    Enum,
    EnumMember,
    Trait,
    TypeParameter,
    Module,
    Keyword,
    Snippet,
    Other,
}

/// What the service that made an item needs to resolve it. Only that service reads it.
#[derive(Clone)]
pub struct Token(pub Arc<dyn Any + Send + Sync>);

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token")
    }
}

/// The signature of the call at the caret, for Parameter Info.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    /// For example "fn add(a: i32, b: i32) -> i32".
    pub label: String,
    /// The byte range of each parameter in `label`.
    pub parameters: Vec<Range<usize>>,
    /// The index of the current parameter in `parameters`.
    pub active: Option<usize>,
}

/// The answer of [`LanguageService::targets`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Targets {
    /// The asked word in the asked snapshot, if the service gives it: the range to underline.
    pub asked: Option<Range<usize>>,
    /// The names of the targets.
    pub places: Vec<Place>,
}

impl Targets {
    /// Whether the person is on the declaration: each target is a name in the asked document, at `version`, that
    /// holds `offset`. rust-analyzer answers a declaration with itself. Section 2.3 of `docs/specs/navigation.md`.
    pub fn on_declaration(&self, path: &Path, version: Version, offset: usize) -> bool {
        !self.places.is_empty()
            && self.places.iter().all(|place| {
                place.path == path
                    && matches!(&place.at, At::Open { version: at, range }
                        if *at == version && range.start <= offset && offset <= range.end)
            })
    }
}

/// The answer of [`LanguageService::format`]. A formatter that fails in another way, or does not end in time, gives
/// [`Unavailable::Failed`] with a reason for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Formatted {
    /// Sorted edits that do not overlap. Empty: the code is formatted already.
    Edits(Vec<Edit>),
    /// The formatter did not read the text. `line` counts from 0. `message` is its first line, for example
    /// "expected expression, found `;`".
    SyntaxError {
        line: usize,
        message: String,
    },
    /// The formatter changes the text, but no changed block is inside the asked lines and changes only whitespace
    /// and commas.
    Outside,
    NotInstalled(Missing),
}

/// A row of Show Context Actions.
#[derive(Clone, Debug)]
pub struct ContextAction {
    pub title: String,
    pub kind: ActionKind,
    /// The actions of one choice share a group, for example "Extract into...".
    pub group: Option<String>,
    /// The change, if the service gave it with the list. Else [`LanguageService::resolve_action`] gives it.
    pub change: Option<Change>,
    /// For [`LanguageService::resolve_action`]. `None` with a change.
    pub token: Option<Token>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    QuickFix,
    Refactor,
    /// An action without a kind: rust-analyzer gives its "generate" assists so.
    Generate,
    Other,
}

/// The name at a place, as Rename sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameTarget {
    /// In the asked snapshot.
    pub range: Range<usize>,
    /// The text of the range, for example `r#match`, or `a` for the lifetime `'a`.
    pub name: String,
}

/// A change of files that the person asked for: a context action or a rename. `refactor` checks it and applies it as
/// one transaction (D7). Each edit names the exact text that its byte ranges are in.
#[derive(Clone, Debug)]
pub struct Change {
    /// In the order of the service. A step names a path as it is at its place: after a rename of the file, its new
    /// path.
    pub steps: Vec<Step>,
    /// After the change, start Rename at the caret. "Extract into variable" asks for it: the person names the new
    /// variable at once.
    pub rename_at_caret: bool,
}

#[derive(Clone, Debug)]
pub enum Step {
    Edit(FileEdit),
    /// A new file with its text. The service does not look whether it exists.
    Create {
        path: PathBuf,
        text: String,
        annotation: Option<Arc<Annotation>>,
    },
    /// A rename of a file or a folder. The service does not look whether `to` exists.
    Rename {
        from: PathBuf,
        to: PathBuf,
        annotation: Option<Arc<Annotation>>,
    },
}

/// The edits of one file, with the text that they were made for.
#[derive(Clone, Debug)]
pub struct FileEdit {
    path: PathBuf,
    base: Base,
    edits: Vec<TextEdit>,
}

impl FileEdit {
    /// Refuses edits that are not sorted, overlap, or are not on character boundaries of the base.
    pub fn new(path: PathBuf, base: Base, edits: Vec<TextEdit>) -> Result<Self, String> {
        let (len, inside): (usize, &dyn Fn(usize) -> bool) = match &base {
            Base::Open(snapshot) => (snapshot.len(), &|offset| {
                offset <= snapshot.len() && snapshot.clip(offset) == offset
            }),
            Base::Disk(file) => (file.text.len(), &|offset| {
                file.text.is_char_boundary(offset)
            }),
        };
        let mut end = 0;
        for edit in &edits {
            let Range { start, end: stop } = edit.range;
            if start < end || stop < start || !inside(start) || !inside(stop) {
                return Err(format!(
                    "the edit {start}..{stop} does not fit a text of {len} bytes after the edit that ends at {end}"
                ));
            }
            end = stop;
        }
        Ok(Self { path, base, edits })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn base(&self) -> &Base {
        &self.base
    }

    /// Sorted, apart, inside the text of [`FileEdit::base`].
    pub fn edits(&self) -> &[TextEdit] {
        &self.edits
    }
}

/// The text that the ranges of a [`FileEdit`] are in.
#[derive(Clone)]
pub enum Base {
    /// The snapshot of an open document that the service had. Apply only at its version.
    Open(Snapshot),
    /// A file that is not open, as the service read it with `project::read`. Write it only with its
    /// [`DiskState`](verstack_project::DiskState), so that a change on disk after the read refuses the write.
    Disk(Arc<TextFile>),
}

impl fmt::Debug for Base {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Base::Open(snapshot) => write!(f, "Open({:?})", snapshot.version()),
            Base::Disk(file) => write!(f, "Disk({} bytes)", file.text.len()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub range: Range<usize>,
    /// Line breaks are `\n`, as in the base. Without the marks of a snippet.
    pub text: String,
    /// The stops of a snippet: ranges in `text`, in the order `$1`, `$2`, …, then `$0`. The first one gets the caret,
    /// and its text is selected.
    pub stops: Vec<Range<usize>>,
    pub annotation: Option<Arc<Annotation>>,
}

/// What the service says about some edits, for example that a rename changes the meaning of the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Annotation {
    pub label: String,
    pub description: Option<String>,
    /// Show the change in the Refactoring Preview before it applies.
    pub needs_confirmation: bool,
}

/// How a usage in [`LanguageService::highlight_usages`] uses the name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    /// Neither, or not known: for example a call or the declaration.
    Text,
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

#[cfg(test)]
mod tests {
    use verstack_text::{Document, Edit, StepId};

    use super::*;

    // Guards against ⌘B on a declaration that goes to itself, and against the usages for a name whose target is at
    // another place.
    #[test]
    fn on_the_declaration_each_target_is_the_asked_name() {
        let mut document = Document::new("fn target() {}");
        let version = document.snapshot().version();
        let edit = Edit {
            range: 0..0,
            text: " ".into(),
        };
        let later = document.apply(vec![edit], StepId::new(), None).after;
        let open = |path: &str, version, range| Place {
            path: path.into(),
            at: At::Open { version, range },
        };
        let name = open("/a.rs", version, 3..9);
        let on = |places: Vec<Place>, offset| {
            let targets = Targets {
                asked: None,
                places,
            };
            targets.on_declaration(Path::new("/a.rs"), version, offset)
        };
        assert!(on(vec![name.clone()], 3));
        assert!(on(vec![name.clone()], 9), "the caret after the name");
        assert!(!on(vec![name.clone()], 10));
        assert!(!on(Vec::new(), 3), "no target");
        assert!(!on(vec![open("/b.rs", version, 3..9)], 3));
        assert!(!on(vec![open("/a.rs", later, 3..9)], 3), "another version");
        let macro_call = open("/a.rs", version, 20..26);
        assert!(
            !on(vec![name, macro_call], 3),
            "a macro gives a second place"
        );
    }
}
