//! Folders and files of a project on disk.
//!
//! Every function here can block. Call it from a background thread.
//!
//! Two promises:
//! - A file that is opened and saved without an edit keeps its bytes.
//! - A write never replaces a state of the file that the caller has not seen.

use std::{
    cmp::Ordering,
    collections::BTreeSet,
    fs::{self, File},
    hash::{DefaultHasher, Hasher},
    io::{self, BufWriter, Read, Write},
    mem,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread::{self, JoinHandle},
    time::Duration,
};

use notify::Watcher as _;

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
///
/// Times are not a part of it: `touch` gives the same content a new time, and some programs
/// put the old time back after a change. Only the length and a hash of the bytes decide.
#[derive(Clone, Debug)]
pub struct DiskState {
    len: u64,
    hash: u64,
}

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

const BOM: &str = "\u{feff}";

/// Reads a file of at most [`MAX_FILE_BYTES`].
pub fn read(path: &Path) -> Result<TextFile, ReadError> {
    let meta = fs::metadata(path).map_err(ReadError::Io)?;
    // `File::open` waits forever on a named pipe.
    if !meta.is_file() {
        let err = io::Error::new(io::ErrorKind::InvalidInput, "not a regular file");
        return Err(ReadError::Io(err));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(ReadError::TooLarge { bytes: meta.len() });
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path)
        .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(ReadError::Io)?;
    // The file can grow after `metadata`.
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(ReadError::TooLarge {
            bytes: bytes.len() as u64,
        });
    }

    let mut hasher = DefaultHasher::new();
    hasher.write(&bytes);
    let disk = DiskState {
        len: bytes.len() as u64,
        hash: hasher.finish(),
    };
    if bytes.contains(&0) {
        return Err(ReadError::NotText);
    }
    let mut text = String::from_utf8(bytes).map_err(|_| ReadError::NotText)?;
    let bom = text.starts_with(BOM);
    if bom {
        text.drain(..BOM.len());
    }
    let line_breaks = text.bytes().filter(|&byte| byte == b'\n').count();
    let crlf = line_breaks > 0 && text.matches("\r\n").count() == line_breaks;
    if crlf {
        text = text.replace("\r\n", "\n");
    }
    let line_ending = if crlf {
        LineEnding::CrLf
    } else {
        LineEnding::Lf
    };
    Ok(TextFile {
        text,
        format: Format { line_ending, bom },
        disk,
    })
}

pub const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;

/// Writes the text to a temporary file next to `path`, then renames it.
///
/// `expected` is the state that the caller saw last. `None` means that there must be no file.
/// To replace a newer state on purpose, read it first and pass its state: there is no way to write blindly.
///
/// Keeps the permissions. If `path` is a symbolic link, writes to its target.
/// After an error, the old file is whole and no temporary file stays.
/// A file that the user cannot write gives [`WriteError::Io`], and the file stays as it is.
///
/// The watcher can report this write before `write` returns. Compare the file with the state
/// that `write` returns, not with the state before it. Do not run two writes of one file at the same time.
pub fn write<'a>(
    path: &Path,
    text: impl IntoIterator<Item = &'a str>,
    format: Format,
    expected: Option<&DiskState>,
) -> Result<DiskState, WriteError> {
    // Replace the target of a symbolic link, not the link. A new file has no target yet.
    let path = match fs::canonicalize(path) {
        Ok(target) => target,
        Err(err) if err.kind() == io::ErrorKind::NotFound => path.to_path_buf(),
        Err(err) => return Err(WriteError::Io(err)),
    };
    let folder = match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };

    let mut builder = tempfile::Builder::new();
    builder.prefix(".verstack-").suffix(".tmp");
    // A new file gets the usual mode after the umask. For an existing file, the temporary file
    // stays 0600 until it gets the mode of the old file.
    #[cfg(unix)]
    if expected.is_none() {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    // From here, each return with an error drops `temp`, and the drop deletes the file.
    let temp = builder.tempfile_in(folder).map_err(WriteError::Io)?;
    let state = write_text(temp.as_file(), text, format).map_err(WriteError::Io)?;
    temp.as_file().sync_all().map_err(WriteError::Io)?;

    match expected {
        // The rename itself refuses an existing file, so nothing can come between. exFAT and FAT
        // have neither this rename nor hard links, so there a new file fails with `Unsupported`.
        // We accept this for now.
        None => {
            temp.persist_noclobber(&path).map_err(|err| {
                if err.error.kind() == io::ErrorKind::AlreadyExists {
                    WriteError::Changed
                } else {
                    WriteError::Io(err.error)
                }
            })?;
        }
        // The check is the last step before the rename. A change that another program makes
        // after the check starts and before the rename ends is lost. This window is the time to
        // read and hash the file, plus one `open`, one `fchmod` and one `rename`. On an M2 Pro,
        // with the file in the page cache, the check takes 0.03 ms for 100 KB and 17 ms for
        // `MAX_FILE_BYTES` in a release build, ten times more in a debug build.
        Some(known) => {
            let (DiskStatus::Same, Some(meta)) = compare(&path, known).map_err(WriteError::Io)?
            else {
                return Err(WriteError::Changed);
            };
            // The rename needs only the right to write the folder. Thus it would replace a file
            // with mode 0444, or a file of root in the folder of the user.
            File::options()
                .write(true)
                .open(&path)
                .map_err(WriteError::Io)?;
            let permissions = meta.permissions();
            temp.as_file()
                .set_permissions(permissions)
                .map_err(WriteError::Io)?;
            temp.persist(&path)
                .map_err(|err| WriteError::Io(err.error))?;
        }
    }
    // The rename is done. If the folder cannot sync, only a power loss can undo the rename,
    // so this is not an error of the write.
    let _ = File::open(folder).and_then(|folder| folder.sync_all());
    Ok(state)
}

fn write_text<'a>(
    file: &File,
    text: impl IntoIterator<Item = &'a str>,
    format: Format,
) -> io::Result<DiskState> {
    let mut out = Hashing::new(BufWriter::new(file));
    if format.bom {
        out.write_all(BOM.as_bytes())?;
    }
    for chunk in text {
        match format.line_ending {
            LineEnding::Lf => out.write_all(chunk.as_bytes())?,
            LineEnding::CrLf => {
                for (i, line) in chunk.split('\n').enumerate() {
                    if i > 0 {
                        out.write_all(b"\r\n")?;
                    }
                    out.write_all(line.as_bytes())?;
                }
            }
        }
    }
    out.flush()?;
    Ok(out.state())
}

/// Passes bytes to `inner` and keeps the length and the hash of all bytes that passed.
struct Hashing<W> {
    inner: W,
    hasher: DefaultHasher,
    len: u64,
}

impl<W> Hashing<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            hasher: DefaultHasher::new(),
            len: 0,
        }
    }

    fn state(&self) -> DiskState {
        DiskState {
            len: self.len,
            hash: self.hasher.finish(),
        }
    }
}

impl<W: Write> Write for Hashing<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        // The bytes come here in parts of any size, and `read` hashes all bytes at once.
        // `Hasher` does not promise the same hash for both. The SipHash of std gives it, and the
        // test `write_after_read_keeps_the_bytes` fails if this changes.
        self.hasher.write(&buf[..written]);
        self.len += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Compares the file with a known state. A new time with the same content is [`DiskStatus::Same`].
pub fn status(path: &Path, known: &DiskState) -> io::Result<DiskStatus> {
    compare(path, known).map(|(status, _)| status)
}

/// Also gives the metadata of the file, if it exists.
fn compare(path: &Path, known: &DiskState) -> io::Result<(DiskStatus, Option<fs::Metadata>)> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        // A folder above the file that became a file gives `NotADirectory`.
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok((DiskStatus::Deleted, None));
        }
        Err(err) => return Err(err),
    };
    // A file of another length has other content. With the same length, only the content can
    // tell. The type comes first, because `File::open` waits forever on a named pipe.
    let same = meta.is_file() && meta.len() == known.len && {
        let mut hashing = Hashing::new(io::sink());
        io::copy(&mut File::open(path)?.take(known.len + 1), &mut hashing)?;
        let state = hashing.state();
        state.len == known.len && state.hash == known.hash
    };
    let status = if same {
        DiskStatus::Same
    } else {
        DiskStatus::Changed
    };
    Ok((status, Some(meta)))
}

/// Whether the user may change the content of the file. Opens it for writing and writes nothing: the same test
/// that [`write`] makes before the rename.
pub fn may_write(path: &Path) -> io::Result<bool> {
    // `File::open` waits forever on a named pipe.
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    match File::options().write(true).open(path) {
        Ok(_) => Ok(true),
        // A read-only volume, for example a mounted disk image, gives its own error.
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
            ) =>
        {
            Ok(false)
        }
        Err(err) => Err(err),
    }
}

/// Creates a folder and the folders above it that do not exist. If the path exists, gives `AlreadyExists` and
/// changes nothing.
pub fn create_folder(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(path)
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
    let mut entries = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".git" || name == ".DS_Store" {
            continue;
        }
        let path = entry.path();
        let kind = entry.file_type()?;
        let is_folder = kind.is_dir() || (kind.is_symlink() && path.is_dir());
        entries.push(Entry {
            name,
            path,
            is_folder,
        });
    }
    entries.sort_by(|a, b| {
        (b.is_folder.cmp(&a.is_folder)).then_with(|| natural_order(&a.name, &b.name))
    });
    Ok(entries)
}

/// Compares numbers in names by value and letters without regard to case.
fn natural_order(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a, b);
    loop {
        let (Some(c), Some(d)) = (x.chars().next(), y.chars().next()) else {
            // Names that differ only in case or in leading zeros still get a fixed order.
            return x.len().cmp(&y.len()).then_with(|| a.cmp(b));
        };
        let order = if c.is_ascii_digit() && d.is_ascii_digit() {
            let end_x = x.find(|c: char| !c.is_ascii_digit()).unwrap_or(x.len());
            let end_y = y.find(|c: char| !c.is_ascii_digit()).unwrap_or(y.len());
            let number_x = x[..end_x].trim_start_matches('0');
            let number_y = y[..end_y].trim_start_matches('0');
            (x, y) = (&x[end_x..], &y[end_y..]);
            (number_x.len().cmp(&number_y.len())).then_with(|| number_x.cmp(number_y))
        } else {
            (x, y) = (&x[c.len_utf8()..], &y[d.len_utf8()..]);
            c.to_lowercase().cmp(d.to_lowercase())
        };
        if order.is_ne() {
            return order;
        }
    }
}

/// What happened on disk since the last call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// These paths were created, changed, renamed or deleted. A folder stands for all that is
    /// in it: `mv dir dir2` reports only the two folders, so check each open file under a reported path.
    Paths(Vec<PathBuf>),
    /// The system lost events, or the root itself changed. Look at everything again.
    Everything,
}

/// Watches a folder with all its content until it is dropped.
pub struct Watcher {
    events: Option<notify::RecommendedWatcher>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

/// More paths than this in one call become [`Change::Everything`]. Thus a build that writes
/// thousands of files does not grow the list without a limit.
const MAX_PATHS: usize = 1000;

const INTERVAL: Duration = Duration::from_millis(100);

#[derive(Default)]
struct Shared {
    pending: Mutex<Pending>,
    wake: Condvar,
}

#[derive(Default)]
struct Pending {
    paths: BTreeSet<PathBuf>,
    everything: bool,
    stop: bool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Calls `on_change` from another thread, not more often than each 100 ms.
/// Changes that Verstack makes with [`write`] come here too: use [`status`] to know them.
///
/// A change behind a symbolic link that goes out of the root is not reported. A change behind a
/// link to a folder inside the root comes with its real path, so compare real paths.
///
/// The drop of the watcher waits for a running `on_change`. Thus `on_change` must not wait for
/// the thread that drops the watcher. `on_change` must not panic: after a panic, no more changes come.
pub fn watch(root: &Path, on_change: impl Fn(Change) + Send + 'static) -> io::Result<Watcher> {
    let shared = Arc::new(Shared::default());
    let thread = thread::Builder::new()
        .name("verstack-watch".into())
        .spawn({
            let shared = shared.clone();
            move || deliver(&shared, on_change)
        })?;
    // If a step below fails, the drop of `watcher` stops the thread.
    let mut watcher = Watcher {
        events: None,
        shared: shared.clone(),
        thread: Some(thread),
    };
    let config = notify::Config::default().with_event_kinds(notify::EventKindMask::CORE);
    let watched = root.to_path_buf();
    let mut events = notify::RecommendedWatcher::new(
        move |event: notify::Result<notify::Event>| collect(&shared, &watched, event),
        config,
    )
    .map_err(io_error)?;
    // notify gives the paths under `root` as the caller wrote it, also when `root` goes through
    // a symbolic link.
    events
        .watch(root, notify::RecursiveMode::Recursive)
        .map_err(io_error)?;
    watcher.events = Some(events);
    Ok(watcher)
}

/// Runs on the thread of notify. It must not block, so it only adds to the pending changes.
fn collect(shared: &Shared, root: &Path, event: notify::Result<notify::Event>) {
    let mut pending = shared.lock();
    match event {
        // A change of the root itself can be a new folder in its place: `mv proj.new proj`
        // reports only `proj`.
        Ok(event) if !event.need_rescan() && !event.paths.iter().any(|path| path == root) => {
            pending.paths.extend(event.paths)
        }
        // The system lost events, or could not watch a part of the folder.
        _ => pending.everything = true,
    }
    if pending.everything || pending.paths.len() > MAX_PATHS {
        pending.everything = true;
        pending.paths.clear();
    }
    drop(pending);
    shared.wake.notify_one();
}

fn deliver(shared: &Shared, on_change: impl Fn(Change)) {
    loop {
        let mut pending = shared
            .wake
            .wait_while(shared.lock(), |p| {
                !p.stop && !p.everything && p.paths.is_empty()
            })
            .unwrap_or_else(PoisonError::into_inner);
        if pending.stop {
            return;
        }
        let change = if mem::take(&mut pending.everything) {
            Change::Everything
        } else {
            Change::Paths(mem::take(&mut pending.paths).into_iter().collect())
        };
        drop(pending);
        on_change(change);
        // Changes that come in this pause go together in the next call.
        drop(
            shared
                .wake
                .wait_timeout_while(shared.lock(), INTERVAL, |p| !p.stop),
        );
    }
}

fn io_error(err: notify::Error) -> io::Error {
    match err.kind {
        notify::ErrorKind::Io(err) => err,
        _ => io::Error::other(err),
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // Stop the events first, then the thread that gives them to `on_change`.
        drop(self.events.take());
        self.shared.lock().stop = true;
        self.shared.wake.notify_one();
        // After the drop, `on_change` is not called again. If `on_change` itself drops the
        // watcher, the thread cannot wait for itself.
        if let Some(thread) = self.thread.take()
            && thread.thread().id() != thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests;
