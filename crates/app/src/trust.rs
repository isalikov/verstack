//! The folders that the person trusts: section 6 of `docs/specs/language-server.md`. Nothing that a project
//! controls runs before the person trusts it: no rustup with its toolchain file, no rust-analyzer, no cargo.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use verstack_project::{self as project, Format, LineEnding, ReadError, WriteError};

/// The file of trusted folders: one real path on each line.
pub fn file(support: &Path) -> PathBuf {
    support.join("trusted-projects.txt")
}

/// A trusted folder trusts all folders under it. Paths compare by their parts, so `/a/bc` is not under `/a/b`.
pub fn is_trusted(file: &Path, root: &Path) -> bool {
    match project::read(file) {
        Ok(read) => folders(&read.text).any(|folder| root.starts_with(folder)),
        Err(ReadError::Io(error)) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => {
            log::warn!("Cannot read {}: {error:?}", file.display());
            false
        }
    }
}

/// Writes that found the file changed since their read. A link to nothing gives this each time.
const TRIES: usize = 5;

/// Adds a real path. Another process of Verstack can add a folder at the same time, so this reads the file before
/// each write, and the write refuses a file that changed since that read.
pub fn trust(file: &Path, folder: &Path) -> io::Result<()> {
    let line = folder
        .to_str()
        .filter(|line| !line.contains('\n'))
        .ok_or_else(|| io::Error::other("the path cannot be a line of text"))?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    for _ in 0..TRIES {
        let (mut text, format, expected) = match project::read(file) {
            Ok(read) => (read.text, read.format, Some(read.disk)),
            Err(ReadError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                let format = Format {
                    line_ending: LineEnding::Lf,
                    bom: false,
                };
                (String::new(), format, None)
            }
            Err(ReadError::Io(error)) => return Err(error),
            Err(error) => return Err(io::Error::other(format!("{error:?}"))),
        };
        if folders(&text).any(|known| known == folder) {
            return Ok(());
        }
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(line);
        text.push('\n');
        match project::write(file, [text.as_str()], format, expected.as_ref()) {
            Ok(_) => return Ok(()),
            Err(WriteError::Changed) => continue,
            Err(WriteError::Io(error)) => return Err(error),
        }
    }
    Err(io::Error::other(format!(
        "the file changed during each of {TRIES} writes"
    )))
}

fn folders(text: &str) -> impl Iterator<Item = &Path> {
    text.lines().filter(|line| !line.is_empty()).map(Path::new)
}

#[cfg(test)]
mod tests {
    use std::{fs::OpenOptions, io::Write as _, path::Path};

    use super::{is_trusted, trust};

    /// Mistakes: `/a/bc` counts as a folder under `/a/b`; a folder that another process added is lost, because the
    /// list in memory is written back.
    #[test]
    fn trusted_folders_hold_their_subfolders_and_keep_the_lines_of_others() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Verstack").join("trusted-projects.txt");
        assert!(!is_trusted(&file, Path::new("/a/b")));
        trust(&file, Path::new("/a/b")).unwrap();
        // Another process of Verstack.
        let mut other = OpenOptions::new().append(true).open(&file).unwrap();
        other.write_all(b"/x/y\n").unwrap();
        trust(&file, Path::new("/c")).unwrap();
        trust(&file, Path::new("/a/b")).unwrap();

        assert!(is_trusted(&file, Path::new("/a/b/sub")));
        assert!(!is_trusted(&file, Path::new("/a/bc")));
        assert!(is_trusted(&file, Path::new("/x/y")));
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, "/a/b\n/x/y\n/c\n");
    }

    /// The mistake: a link to nothing looks like a file that changed during each write, so the tries never end and
    /// a thread spins.
    #[test]
    fn a_link_to_nothing_ends_the_tries() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("trusted-projects.txt");
        std::os::unix::fs::symlink(dir.path().join("nothing"), &file).unwrap();
        assert!(trust(&file, Path::new("/a")).is_err());
    }
}
