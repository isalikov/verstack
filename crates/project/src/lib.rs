//! Folders and files of a project on disk.
//!
//! Every function here can block. Call it from a background thread.
//!
//! Two promises:
//! - A file that is opened and saved without an edit keeps its bytes.
//! - A write never replaces a state of the file that the caller has not seen.

// The contract, without the code. Remove this line when the last `todo!` is gone.
#![expect(clippy::todo, unused_variables)]

use std::{
    io,
    path::{Path, PathBuf},
};

/// A file as text. Lines end with `\n`, whatever the file uses.
#[derive(Debug)]
pub struct TextFile {
    pub text: String,
    pub format: Format,
    pub disk: DiskState,
}

/// What the text does not show, but the file must keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub line_ending: LineEnding,
    pub bom: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    /// Also a file with mixed line ends. Then each `\r` stays in the text.
    Lf,
    /// Each line of the file ends with `\r\n`.
    CrLf,
}

/// The content of a file at the moment when we read or wrote it.
#[derive(Clone, Debug)]
pub struct DiskState {}

#[derive(Debug)]
pub enum ReadError {
    /// The file is not UTF-8, or it is binary.
    NotText,
    TooLarge {
        bytes: u64,
    },
    Io(io::Error),
}

#[derive(Debug)]
pub enum WriteError {
    /// The file on disk is not in the expected state. Nothing was written.
    Changed,
    Io(io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskStatus {
    Same,
    Changed,
    Deleted,
}

/// Reads a file of at most [`MAX_FILE_BYTES`].
pub fn read(path: &Path) -> Result<TextFile, ReadError> {
    todo!()
}

pub const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;

/// Writes the text to a temporary file next to `path`, then renames it.
///
/// `expected` is the state that the caller saw last. `None` means that there must be no file.
/// To replace a newer state on purpose, read it first and pass its state: there is no way to write blindly.
///
/// Keeps the permissions. If `path` is a symbolic link, writes to its target.
/// After an error, the old file is whole and no temporary file stays.
pub fn write<'a>(
    path: &Path,
    text: impl IntoIterator<Item = &'a str>,
    format: Format,
    expected: Option<&DiskState>,
) -> Result<DiskState, WriteError> {
    todo!()
}

/// Compares the file with a known state. A new time with the same content is [`DiskStatus::Same`].
pub fn status(path: &Path, known: &DiskState) -> io::Result<DiskStatus> {
    todo!()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    /// Also a symbolic link to a folder.
    pub is_folder: bool,
}

/// The entries of one folder without `.git` and `.DS_Store`. Folders are first, then files.
/// Names are in natural order without regard to case: `file2` is before `file10`.
pub fn list(folder: &Path) -> io::Result<Vec<Entry>> {
    todo!()
}

/// What happened on disk since the last call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// These paths were created, changed, renamed or deleted.
    Paths(Vec<PathBuf>),
    /// The system lost events. Look at everything again.
    Everything,
}

/// Watches a folder with all its content until it is dropped.
pub struct Watcher {}

/// Calls `on_change` from another thread, not more often than each 100 ms.
/// Changes that Verstack makes with [`write`] come here too: use [`status`] to know them.
pub fn watch(root: &Path, on_change: impl Fn(Change) + Send + 'static) -> io::Result<Watcher> {
    todo!()
}
