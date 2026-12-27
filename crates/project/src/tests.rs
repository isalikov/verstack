use std::{
    fs, panic,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

use super::*;

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// A save without an edit must not change line ends, the byte order mark or the last line break.
/// The editor must see `\n` at the end of each line, and `\r` only where the file mixes line ends.
/// The state that `write` returns must match the file, or the next save is refused. The hash is
/// made of parts of other sizes in `read`, `write` and `status`.
#[test]
fn write_after_read_keeps_the_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let large = "more than one part of io::copy\r\n".repeat(1000);
    let files: [&[u8]; 11] = [
        b"",
        b"no line break",
        b"lf\nlf\n",
        b"crlf\r\ncrlf",
        b"mixed\r\nlf\ncrlf\r\n",
        b"cr\ronly\n",
        b"cr before crlf\r\r\n",
        b"\xEF\xBB\xBFbom\r\n",
        b"\xEF\xBB\xBF",
        "Привет, 👋\n".as_bytes(),
        large.as_bytes(),
    ];
    for (i, bytes) in files.into_iter().enumerate() {
        let path = dir.path().join(i.to_string());
        fs::write(&path, bytes).unwrap();
        let file = read(&path).unwrap();
        let state = write(&path, [file.text.as_str()], file.format, Some(&file.disk)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes, "file {i}");
        assert_eq!(status(&path, &state).unwrap(), DiskStatus::Same, "file {i}");
    }

    let text = |i: usize| {
        let file = read(&dir.path().join(i.to_string())).unwrap();
        (file.text, file.format.line_ending, file.format.bom)
    };
    assert_eq!(text(3), ("crlf\ncrlf".into(), LineEnding::CrLf, false));
    assert_eq!(
        text(4),
        ("mixed\r\nlf\ncrlf\r\n".into(), LineEnding::Lf, false)
    );
    assert_eq!(text(7), ("bom\n".into(), LineEnding::CrLf, true));
}

/// A binary file opened as text would be broken by the next save.
#[test]
fn binary_file_is_not_text() {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes) in [("nul", b"text\0" as &[u8]), ("latin1", b"caf\xE9")] {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        assert!(matches!(read(&path), Err(ReadError::NotText)), "{name}");
    }
}

/// `status` must see a change that keeps the size and the time,
/// and must not see a change when only the time is new.
#[test]
fn status_compares_the_content_not_the_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    fs::write(&path, "one").unwrap();
    let known = read(&path).unwrap().disk;
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    let set_time = |time| {
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(time).unwrap();
    };

    set_time(time + Duration::from_secs(60));
    assert_eq!(status(&path, &known).unwrap(), DiskStatus::Same);

    // A program that puts the old time back after a change.
    fs::write(&path, "two").unwrap();
    set_time(time);
    assert_eq!(status(&path, &known).unwrap(), DiskStatus::Changed);

    fs::remove_file(&path).unwrap();
    assert_eq!(status(&path, &known).unwrap(), DiskStatus::Deleted);
}

/// A save must not replace a state that the user did not see. A refused save changes nothing.
#[test]
fn write_over_a_change_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    fs::write(&path, "mine").unwrap();
    let file = read(&path).unwrap();

    // Another program writes the same number of bytes.
    fs::write(&path, "them").unwrap();
    let result = write(&path, ["new"], file.format, Some(&file.disk));
    assert!(matches!(result, Err(WriteError::Changed)));
    // `None` means that there must be no file.
    let result = write(&path, ["new"], file.format, None);
    assert!(matches!(result, Err(WriteError::Changed)));
    assert_eq!(fs::read_to_string(&path).unwrap(), "them");

    // A deleted file is a change too: the save does not bring it back.
    fs::remove_file(&path).unwrap();
    let result = write(&path, ["new"], file.format, Some(&file.disk));
    assert!(matches!(result, Err(WriteError::Changed)));
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

/// A failure in the middle of a save must leave the old file whole and no temporary file.
/// A write in place would leave a part of the new text.
#[test]
fn failed_write_keeps_the_old_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    fs::write(&path, "old text").unwrap();
    let file = read(&path).unwrap();

    let text = ["new", "text"].into_iter().map(|chunk| match chunk {
        "text" => panic!("a failure in the middle of the save"),
        chunk => chunk,
    });
    let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        write(&path, text, file.format, Some(&file.disk))
    }));
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "old text");
    assert_eq!(names(dir.path()), ["file"]);
}

/// A save must write through a symbolic link and keep the mode: a script must not lose `+x`.
/// A file that the user cannot write must stay as it is, although the rename could replace it.
/// A new file must get the usual mode, not the 0600 of a temporary file.
/// Fails when the tests run as root, because root can write each file.
#[cfg(unix)]
#[test]
fn write_keeps_the_link_and_the_mode() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("run.sh");
    fs::write(&script, "echo 1\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o754)).unwrap();
    let link = dir.path().join("link.sh");
    symlink("run.sh", &link).unwrap();

    let file = read(&link).unwrap();
    write(&link, ["echo 2\n"], file.format, Some(&file.disk)).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&script).unwrap(), "echo 2\n");
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode(&script), 0o754);

    fs::set_permissions(&script, fs::Permissions::from_mode(0o444)).unwrap();
    let file = read(&link).unwrap();
    let result = write(&link, ["echo 3\n"], file.format, Some(&file.disk));
    assert!(
        matches!(result, Err(WriteError::Io(err)) if err.kind() == io::ErrorKind::PermissionDenied)
    );
    assert_eq!(fs::read_to_string(&script).unwrap(), "echo 2\n");

    let usual = dir.path().join("usual");
    fs::write(&usual, "").unwrap();
    let new = dir.path().join("new");
    write(&new, ["new"], file.format, None).unwrap();
    assert_eq!(mode(&new), mode(&usual));
    assert_eq!(names(dir.path()), ["link.sh", "new", "run.sh", "usual"]);
}

/// New Directory must refuse a name that exists, else the person thinks that a new folder was made. `a/b` also
/// makes the folder `a`.
#[test]
fn create_folder_makes_parents_and_refuses_an_existing_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a/b");
    create_folder(&path).unwrap();
    assert!(path.is_dir());
    let err = create_folder(&path).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
}

/// The Project tool window must show folders first, and numbers in names by value.
#[cfg(unix)]
#[test]
fn list_puts_folders_first_in_natural_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for folder in ["src", "Zeta", ".git"] {
        fs::create_dir(root.join(folder)).unwrap();
    }
    for file in ["file10", "file2", "B", "a", ".DS_Store"] {
        fs::write(root.join(file), "").unwrap();
    }
    std::os::unix::fs::symlink("src", root.join("link")).unwrap();

    let names: Vec<String> = list(root).unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["link", "src", "Zeta", "a", "B", "file2", "file10"]);
}

/// Editors and git replace a file by a rename. The path of the change must start with the root
/// as the caller wrote it, also when the root goes through a symbolic link.
/// A new folder in the place of the root must make the caller look at everything again.
#[cfg(unix)]
#[test]
fn watch_sees_a_replaced_file_and_a_replaced_root() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real");
    fs::create_dir(&real).unwrap();
    let root = dir.path().join("root");
    std::os::unix::fs::symlink("real", &root).unwrap();
    let file = root.join("file");
    fs::write(&file, "old").unwrap();

    let (sender, changes) = mpsc::channel();
    let _watcher = watch(&root, move |change| {
        let _ = sender.send(change);
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let wait_for = |what: &str, expected: &dyn Fn(&Change) -> bool| loop {
        match changes.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(change) if expected(&change) => break,
            Ok(_) => {}
            Err(err) => panic!("no change of {what}: {err}"),
        }
    };

    fs::write(root.join("file.tmp"), "new").unwrap();
    fs::rename(root.join("file.tmp"), &file).unwrap();
    wait_for(
        "the file",
        &|change| matches!(change, Change::Paths(paths) if paths.contains(&file)),
    );

    fs::rename(&real, dir.path().join("old")).unwrap();
    fs::create_dir(&real).unwrap();
    wait_for("the root", &|change| *change == Change::Everything);
}
