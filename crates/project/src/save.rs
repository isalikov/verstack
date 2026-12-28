//! A save of many files that changes all of them or none, with renames of files and folders. Section 5.2 of
//! `docs/specs/refactor.md`.
//!
//! [`prepare`] does phases 1 and 2. Phase 1 writes each new text to a temporary file in the folder of its file
//! and syncs it. Phase 2 compares each file with the state that the caller saw, and checks each rename. Only
//! temporary files changed, and a drop of the [`Prepared`] save deletes them.
//!
//! [`Prepared::commit`] is phase 3. It swaps each temporary file with its file (`RENAME_SWAP`), so the old file
//! is then at the temporary path. It compares that old file with the expected state again: if another program
//! changed the file after phase 2, a second swap puts the change back. Then it does the renames. A failure
//! takes back each step that was done, in the reverse order, with the same swaps and checks, so a change by
//! another program is never lost.
//!
//! A crash or a power loss can leave `.verstack-*.tmp` files in the folders: in phases 1 and 2 with new texts,
//! in phase 3 with old texts. Each file itself is always whole, old or new.

use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use rustix::fs::{Access, CWD, RenameFlags};

use super::{DiskState, DiskStatus, Format, WriteError, compare, write_text};

/// A file that a save writes.
pub struct NewText<T> {
    pub path: PathBuf,
    pub text: T,
    pub format: Format,
    /// The state that the caller saw last. `None`: there must be no file.
    pub expected: Option<DiskState>,
}

/// A rename of a file or a folder. It never replaces another file or folder. A change of the letter case of a
/// name on a volume that ignores the case renames the same file, so it is allowed.
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Debug)]
pub struct SaveError {
    pub path: PathBuf,
    pub error: WriteError,
}

/// A failure in phase 3. Each step before it is taken back, except the files in `kept`.
#[derive(Debug)]
pub struct CommitError {
    pub failed: SaveError,
    /// [`WriteError::Changed`]: another program changed the file after the step, and the file keeps that
    /// change. [`WriteError::Io`]: the step back failed, and the file keeps the new text or name. If a text is
    /// left in a temporary file, the path is that of the temporary file.
    pub kept: Vec<SaveError>,
}

/// The save after phases 1 and 2. A drop deletes the temporary files.
pub struct Prepared {
    writes: Vec<Ready>,
    moves: Vec<Checked>,
}

struct Ready {
    /// The real path: a write through a symbolic link replaces its target.
    path: PathBuf,
    temp: Temp,
    expected: Option<DiskState>,
    /// Of the new text.
    state: DiskState,
    /// The volume swaps files.
    swaps: bool,
}

struct Checked {
    from: PathBuf,
    to: PathBuf,
    /// The device and inode at `to` after the rename.
    id: (u64, u64),
    /// `to` is `from` under another case of letters.
    same: bool,
}

/// A temporary file. Its drop deletes it, unless it holds a text that must stay.
struct Temp {
    path: PathBuf,
    keep: bool,
}

impl Temp {
    /// Keeps the file, because it holds the only copy of a text, and names it in the error. `app` shows the text of
    /// an error up to " (os error", so the text has only the kind of the error.
    fn kept(&mut self, error: io::Error) -> WriteError {
        self.keep = true;
        let text = format!(
            "the save could not be taken back ({}). The text that another program wrote is in {}",
            error.kind(),
            self.path.display()
        );
        WriteError::Io(io::Error::new(error.kind(), text))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Phases 1 and 2: writes the temporary files and checks the disk. After an error only the temporary files
/// changed, and they are deleted.
pub fn prepare<'a, T: IntoIterator<Item = &'a str>>(
    writes: impl IntoIterator<Item = NewText<T>>,
    moves: impl IntoIterator<Item = Move>,
) -> Result<Prepared, SaveError> {
    let mut ready = Vec::new();
    let mut files = HashSet::new();
    let mut flush = Flush::default();
    for write in writes {
        let path = real(&write.path).map_err(failed(&write.path))?;
        // A second write of one file would replace the first.
        let file = match fs::metadata(&path) {
            Ok(meta) => Err((meta.dev(), meta.ino())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path.clone()),
            Err(error) => return Err(failed(&write.path)(error)),
        };
        if !files.insert(file) {
            let error = io::Error::new(
                io::ErrorKind::InvalidInput,
                "two paths of the change are one file",
            );
            return Err(failed(&write.path)(error));
        }
        let new = write.expected.is_none();
        let (file, temp, state) =
            temporary(&path, write.text, write.format, new).map_err(failed(&path))?;
        flush.add(file, &path);
        ready.push(Ready {
            path,
            temp,
            expected: write.expected,
            state,
            swaps: false,
        });
    }

    flush.run().map_err(|(path, error)| failed(&path)(error))?;
    point("flushed", Path::new("")).map_err(failed(Path::new("")))?;
    for ready in &ready {
        compared(ready).map_err(|error| SaveError {
            path: ready.path.clone(),
            error,
        })?;
    }
    let moves: Vec<Move> = moves.into_iter().collect();
    let mut checked = Vec::with_capacity(moves.len());
    for planned in &moves {
        checked.push(check_move(planned, &ready)?);
    }
    // A save of one file needs no take-back, so it works also on a volume without swaps. A new file and a
    // rename need no swaps for one file.
    let single = ready.len() + checked.len() == 1;
    let mut volumes = HashMap::new();
    for ready in &mut ready {
        if ready.expected.is_some() || !single {
            ready.swaps = swaps(&mut volumes, folder(&ready.path), single)?;
        }
    }
    for checked in checked.iter().filter(|_| !single) {
        for folder in [folder(&checked.from), folder(&checked.to)] {
            swaps(&mut volumes, folder, single)?;
        }
    }
    Ok(Prepared {
        writes: ready,
        moves: checked,
    })
}

impl Prepared {
    /// Phase 3: puts the new files in place, then renames, then syncs the folders. Gives the state of each
    /// written file in the order of the writes.
    pub fn commit(self) -> Result<Vec<DiskState>, CommitError> {
        let mut progress = Progress {
            prepared: self,
            done: Vec::new(),
            finished: false,
        };
        match progress.forward() {
            Ok(()) => {
                progress.finished = true;
                let writes = &progress.prepared.writes;
                Ok(writes.iter().map(|ready| ready.state.clone()).collect())
            }
            Err(failed) => Err(CommitError {
                failed,
                kept: progress.take_back(),
            }),
        }
    }
}

/// Phase 3 while it runs. A drop before the end takes back what was done, also after a panic.
struct Progress {
    prepared: Prepared,
    done: Vec<Step>,
    finished: bool,
}

#[derive(Clone, Copy)]
enum Step {
    Swapped(usize),
    Created(usize),
    /// A file on a volume without swaps: it cannot be taken back.
    Replaced(usize),
    Moved(usize),
}

impl Progress {
    fn forward(&mut self) -> Result<(), SaveError> {
        let single = self.prepared.writes.len() + self.prepared.moves.len() == 1;
        for i in 0..self.prepared.writes.len() {
            let ready = &self.prepared.writes[i];
            let fail = |error| SaveError {
                path: ready.path.clone(),
                error,
            };
            let Some(known) = &ready.expected else {
                match rename(&ready.temp.path, &ready.path, false) {
                    Ok(()) => self.done.push(Step::Created(i)),
                    // A volume without this rename, but maybe with hard links. Only `prepare` of a single file
                    // lets such a volume come here.
                    Err(error) if single && error.kind() == io::ErrorKind::Unsupported => {
                        fs::hard_link(&ready.temp.path, &ready.path)
                            .map_err(|error| fail(changed(error)))?;
                        self.done.push(Step::Replaced(i));
                    }
                    Err(error) => return Err(fail(changed(error))),
                }
                point("created", &ready.path).map_err(|error| fail(WriteError::Io(error)))?;
                continue;
            };
            // Only a save of one file comes here on a volume without swaps.
            if !ready.swaps {
                replace(ready, known).map_err(fail)?;
                self.done.push(Step::Replaced(i));
                continue;
            }
            swap(&ready.temp.path, &ready.path).map_err(|error| fail(changed(error)))?;
            self.done.push(Step::Swapped(i));
            point("swapped", &ready.path).map_err(|error| fail(WriteError::Io(error)))?;
            // The old file is at the temporary path now. A change after phase 2 goes back by the take-back.
            match compare(&ready.temp.path, known) {
                Ok((DiskStatus::Same, _)) => {}
                Ok(_) => return Err(fail(WriteError::Changed)),
                Err(error) => return Err(fail(WriteError::Io(error))),
            }
        }
        // Before the renames, which can move these folders.
        sync(self.prepared.writes.iter().map(|ready| folder(&ready.path)));
        for j in 0..self.prepared.moves.len() {
            let checked = &self.prepared.moves[j];
            let fail = |error| SaveError {
                path: checked.to.clone(),
                error,
            };
            rename(&checked.from, &checked.to, checked.same)
                .map_err(|error| fail(changed(error)))?;
            self.done.push(Step::Moved(j));
            let (from, to) = (checked.from.clone(), checked.to.clone());
            relocate(&mut self.prepared.writes, &from, &to);
            let checked = &self.prepared.moves[j];
            point("moved", &checked.to).map_err(|error| fail(WriteError::Io(error)))?;
            // Another program can replace `from` after phase 2.
            if id(&checked.to).ok() != Some(checked.id) {
                return Err(fail(WriteError::Changed));
            }
        }
        sync(self.moved_folders());
        point("done", Path::new("")).map_err(|error| SaveError {
            path: PathBuf::new(),
            error: WriteError::Io(error),
        })
    }

    /// Takes back the steps in the reverse order. Each step back is checked as the step was: a file that changed
    /// after the step stays as it is.
    fn take_back(&mut self) -> Vec<SaveError> {
        self.finished = true;
        let mut kept = Vec::new();
        let mut keep = |path: &Path, error| {
            kept.push(SaveError {
                path: path.to_owned(),
                error,
            })
        };
        while let Some(step) = self.done.pop() {
            match step {
                Step::Moved(j) => {
                    let checked = &self.prepared.moves[j];
                    let (from, to) = (checked.from.clone(), checked.to.clone());
                    if let Err(error) = rename(&to, &from, checked.same) {
                        keep(&to, WriteError::Io(error));
                        continue;
                    }
                    if id(&from).ok() != Some(checked.id) {
                        let error = rename(&from, &to, checked.same).err();
                        keep(&from, error.map_or(WriteError::Changed, WriteError::Io));
                        continue;
                    }
                    relocate(&mut self.prepared.writes, &to, &from);
                }
                Step::Swapped(i) => {
                    let ready = &mut self.prepared.writes[i];
                    let back = point("swapping back", &ready.path);
                    if let Err(error) = back.and_then(|()| swap(&ready.temp.path, &ready.path)) {
                        // The temporary path holds the old file, or the text of another program if it changed
                        // the file after phase 2. That text has no other copy.
                        let expected = ready.expected.as_ref();
                        match expected.is_some_and(|known| holds(&ready.temp.path, known)) {
                            true => keep(&ready.path, WriteError::Io(error)),
                            false => {
                                let error = ready.temp.kept(error);
                                keep(&ready.temp.path, error);
                            }
                        }
                        continue;
                    }
                    if !holds(&ready.temp.path, &ready.state) {
                        if let Err(error) = swap(&ready.temp.path, &ready.path) {
                            let error = ready.temp.kept(error);
                            keep(&ready.temp.path, error);
                            continue;
                        }
                        keep(&ready.path, WriteError::Changed);
                    }
                }
                Step::Created(i) => {
                    let ready = &mut self.prepared.writes[i];
                    if let Err(error) = rename(&ready.path, &ready.temp.path, false) {
                        keep(&ready.path, WriteError::Io(error));
                        continue;
                    }
                    if !holds(&ready.temp.path, &ready.state) {
                        if let Err(error) = rename(&ready.temp.path, &ready.path, false) {
                            let error = ready.temp.kept(error);
                            keep(&ready.temp.path, error);
                            continue;
                        }
                        keep(&ready.path, WriteError::Changed);
                    }
                }
                Step::Replaced(i) => {
                    let error =
                        io::Error::new(io::ErrorKind::Unsupported, "the volume cannot swap files");
                    keep(&self.prepared.writes[i].path, WriteError::Io(error));
                }
            }
        }
        let writes = self.prepared.writes.iter().map(|ready| folder(&ready.path));
        sync(writes.chain(self.moved_folders()));
        kept
    }

    fn moved_folders(&self) -> impl Iterator<Item = &Path> {
        (self.prepared.moves.iter())
            .flat_map(|checked| [folder(&checked.from), folder(&checked.to)])
    }
}

/// The renames in the folders are done. If a folder cannot sync, only a power loss can undo them, so this is
/// not an error.
fn sync<'a>(folders: impl Iterator<Item = &'a Path>) {
    let folders: HashSet<&Path> = folders.collect();
    let mut flush = Flush::default();
    for folder in folders {
        if let Ok(folder) = File::open(folder)
            && rustix::fs::fsync(&folder).is_ok()
        {
            flush.add(folder, Path::new(""));
        }
    }
    let _ = flush.run();
}

/// Durable files with one flush of the drive for each volume. On macOS a plain `fsync` moves the data to the
/// drive, and `F_FULLFSYNC` makes the drive write all that it holds. So a plain `fsync` of each file and one
/// `F_FULLFSYNC` at the end are as safe as an `F_FULLFSYNC` of each file: git does the same with
/// `core.fsyncMethod=batch`. 101 files take 10 ms in place of 300 ms.
#[derive(Default)]
struct Flush(HashMap<u64, (File, PathBuf)>);

impl Flush {
    /// After a plain `fsync` of the file. `path` is for an error.
    fn add(&mut self, file: File, path: &Path) {
        if let Ok(meta) = file.metadata() {
            self.0.insert(meta.dev(), (file, path.to_owned()));
        }
    }

    /// A volume without `F_FULLFSYNC` keeps the plain syncs.
    fn run(self) -> Result<(), (PathBuf, io::Error)> {
        for (file, path) in self.0.into_values() {
            #[cfg(target_vendor = "apple")]
            if let Err(error) = rustix::fs::fcntl_fullfsync(&file).map_err(unsupported)
                && error.kind() != io::ErrorKind::Unsupported
            {
                return Err((path, error));
            }
            let _ = (file, path);
        }
        Ok(())
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        if !self.finished {
            self.take_back();
        }
    }
}

/// Phase 1 for one file.
fn temporary<'a>(
    path: &Path,
    text: impl IntoIterator<Item = &'a str>,
    format: Format,
    new: bool,
) -> io::Result<(File, Temp, DiskState)> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".verstack-").suffix(".tmp");
    // A new file gets the usual mode after the umask. For an existing file, the temporary file stays 0600 until
    // it gets the mode of the old file.
    if new {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    let (file, temp) = builder.tempfile_in(folder(path))?.into_parts();
    let temp = Temp {
        path: temp.keep().map_err(|error| error.error)?,
        keep: false,
    };
    point("temporary", path)?;
    let state = write_text(&file, text, format)?;
    point("written", path)?;
    rustix::fs::fsync(&file)?;
    point("synced", path)?;
    Ok((file, temp, state))
}

/// Phase 2 for one file.
fn compared(ready: &Ready) -> Result<(), WriteError> {
    match &ready.expected {
        Some(known) => {
            let (DiskStatus::Same, Some(meta)) =
                compare(&ready.path, known).map_err(WriteError::Io)?
            else {
                return Err(WriteError::Changed);
            };
            // The swap needs only the right to write the folder. Thus it would replace a file with mode 0444, or a
            // file of root in the folder of the user.
            File::options()
                .write(true)
                .open(&ready.path)
                .map_err(WriteError::Io)?;
            fs::set_permissions(&ready.temp.path, meta.permissions()).map_err(WriteError::Io)?;
        }
        None => {
            if exists(&ready.path).map_err(WriteError::Io)? {
                return Err(WriteError::Changed);
            }
        }
    }
    point("compared", &ready.path).map_err(WriteError::Io)
}

fn check_move(planned: &Move, ready: &[Ready]) -> Result<Checked, SaveError> {
    let fail = |path: &Path, error| SaveError {
        path: path.to_owned(),
        error,
    };
    let (from, to) = (entry(&planned.from), entry(&planned.to));
    let (from, to) = (
        from.map_err(failed(&planned.from))?,
        to.map_err(failed(&planned.to))?,
    );
    let Some(now) = id(&from).ok() else {
        return Err(fail(&planned.from, WriteError::Changed));
    };
    let same = match id(&to) {
        // Two hard links of one file are two names: the rename would do nothing and keep the old name.
        Ok(other) if other == now && case_only(&from, &to) => true,
        Ok(_) => return Err(fail(&planned.to, WriteError::Changed)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(failed(&planned.to)(error)),
    };
    // A file that the save writes first is the temporary file at the time of the rename.
    let written = ready.iter().find(|ready| ready.path == from);
    let id = match written {
        Some(ready) => self::id(&ready.temp.path).map_err(failed(&planned.from))?,
        None => now,
    };
    for folder in [folder(&from), folder(&to)] {
        let access = rustix::fs::access(folder, Access::WRITE_OK | Access::EXEC_OK);
        access.map_err(|error| failed(folder)(error.into()))?;
    }
    point("checked", &from).map_err(failed(&planned.from))?;
    Ok(Checked { from, to, id, same })
}

/// The names differ only in the case of letters, in one folder.
fn case_only(from: &Path, to: &Path) -> bool {
    let name = |path: &Path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(str::to_lowercase)
    };
    from.parent() == to.parent() && from != to && name(from).is_some() && name(from) == name(to)
}

fn failed(path: &Path) -> impl FnOnce(io::Error) -> SaveError + '_ {
    move |error| SaveError {
        path: path.to_owned(),
        error: WriteError::Io(error),
    }
}

/// The last check and a plain rename, on a volume without swaps. A change by another program between them is
/// lost: this takes 0.03 ms for a file of 100 KB.
fn replace(ready: &Ready, known: &DiskState) -> Result<(), WriteError> {
    let (DiskStatus::Same, _) = compare(&ready.path, known).map_err(WriteError::Io)? else {
        return Err(WriteError::Changed);
    };
    fs::rename(&ready.temp.path, &ready.path).map_err(WriteError::Io)
}

/// Whether the volume of `folder` swaps two files and renames without a replace. The take-back of a change of
/// many files needs both, so such a change is refused on another volume, such as exFAT or FAT.
/// Any failure of the probe means no swaps: a save of one file then works in the old way.
fn swaps(volumes: &mut HashMap<u64, bool>, folder: &Path, single: bool) -> Result<bool, SaveError> {
    let device = fs::metadata(folder).map(|meta| meta.dev()).ok();
    let swaps = match device.and_then(|device| volumes.get(&device)) {
        Some(&swaps) => swaps,
        None => {
            let swaps = apfs(folder) || probe(folder).unwrap_or(false);
            if let Some(device) = device {
                volumes.insert(device, swaps);
            }
            swaps
        }
    };
    if !swaps && !single {
        let error = io::Error::new(
            io::ErrorKind::Unsupported,
            "the volume cannot swap two files, so a change of many files cannot be taken back",
        );
        return Err(failed(folder)(error));
    }
    Ok(swaps)
}

/// APFS swaps files. So a usual save makes one temporary file, and other programs that watch the folder see
/// no more changes than before.
fn apfs(folder: &Path) -> bool {
    rustix::fs::statfs(folder).is_ok_and(|stat| {
        let name = stat.f_fstypename.iter().take_while(|&&byte| byte != 0);
        name.map(|&byte| byte as u8).eq(*b"apfs")
    })
}

/// Tries both on two temporary files. FAT on macOS 15 answers a swap with success, but it replaces the second
/// file with the first. So the probe looks at the result.
fn probe(folder: &Path) -> io::Result<bool> {
    let temporary = |bytes: &[u8]| -> io::Result<Temp> {
        let builder = tempfile::Builder::new()
            .prefix(".verstack-")
            .suffix(".tmp")
            .tempfile_in(folder)?;
        let (mut file, path) = builder.into_parts();
        let temp = Temp {
            path: path.keep().map_err(|error| error.error)?,
            keep: false,
        };
        file.write_all(bytes)?;
        Ok(temp)
    };
    let (a, mut b) = (temporary(b"a")?, temporary(b"")?);
    let len = |path: &Path| fs::symlink_metadata(path).map(|meta| meta.len()).ok();
    match swap(&a.path, &b.path) {
        Ok(()) if len(&a.path) == Some(0) && len(&b.path) == Some(1) => {}
        Ok(()) => return Ok(false),
        Err(error) if error.kind() == io::ErrorKind::Unsupported => return Ok(false),
        Err(error) => return Err(error),
    }
    let free = b.path.with_extension("free");
    match rename(&b.path, &free, false) {
        Ok(()) => {
            b.path = free;
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::Unsupported => Ok(false),
        Err(error) => Err(error),
    }
}

fn swap(a: &Path, b: &Path) -> io::Result<()> {
    rustix::fs::renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE).map_err(unsupported)
}

/// `same`: `to` is `from` under another case of letters, so it exists.
fn rename(from: &Path, to: &Path, same: bool) -> io::Result<()> {
    let flags = if same {
        RenameFlags::empty()
    } else {
        RenameFlags::NOREPLACE
    };
    rustix::fs::renameat_with(CWD, from, CWD, to, flags).map_err(unsupported)
}

fn unsupported(errno: rustix::io::Errno) -> io::Error {
    use rustix::io::Errno;
    match errno {
        // `tempfile` also reads EINVAL so for its rename without a replace.
        Errno::NOTSUP | Errno::OPNOTSUPP | Errno::NOSYS | Errno::INVAL => {
            io::ErrorKind::Unsupported.into()
        }
        errno => errno.into(),
    }
}

/// An existing target, or a file that is gone, is a change of the disk.
fn changed(error: io::Error) -> WriteError {
    match error.kind() {
        io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound => WriteError::Changed,
        _ => WriteError::Io(error),
    }
}

/// Whether the file has the state. An error counts as no.
fn holds(path: &Path, state: &DiskState) -> bool {
    matches!(compare(path, state), Ok((DiskStatus::Same, _)))
}

/// The paths of the temporary files that a rename of a folder moved.
fn relocate(writes: &mut [Ready], from: &Path, to: &Path) {
    for ready in writes {
        if let Ok(rest) = ready.temp.path.strip_prefix(from) {
            ready.temp.path = to.join(rest);
        }
    }
}

fn id(path: &Path) -> io::Result<(u64, u64)> {
    fs::symlink_metadata(path).map(|meta| (meta.dev(), meta.ino()))
}

fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// The target of a symbolic link, or the path in the real folder for a new file.
fn real(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(real) => Ok(real),
        Err(error) if error.kind() == io::ErrorKind::NotFound => entry(path),
        Err(error) => Err(error),
    }
}

/// The path in the real folder, without a change of the last name: a rename moves a link, not its target.
fn entry(path: &Path) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    Ok(fs::canonicalize(folder(path))?.join(name))
}

fn folder(path: &Path) -> &Path {
    match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    }
}

/// A place where a test fails the save, panics, or changes a file as another program does.
fn point(name: &str, path: &Path) -> io::Result<()> {
    #[cfg(test)]
    HOOK.with_borrow_mut(|hook| hook.as_mut().map_or(Ok(()), |hook| hook(name, path)))?;
    let _ = (name, path);
    Ok(())
}

#[cfg(test)]
type Hook = Box<dyn FnMut(&str, &Path) -> io::Result<()>>;

#[cfg(test)]
thread_local! {
    pub(crate) static HOOK: std::cell::RefCell<Option<Hook>> = const { std::cell::RefCell::new(None) };
}
