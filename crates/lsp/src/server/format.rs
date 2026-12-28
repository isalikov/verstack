//! Reformat Code with rustfmt, without rust-analyzer: section 2 of `docs/specs/refactor.md`.
//!
//! A [`Server`](super::Server) exists only in a trusted project, so rustfmt runs only there.

use std::{
    ffi::OsString,
    fs,
    ops::Range,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use futures::{FutureExt, channel::oneshot, future};
use verstack_language::{Answer, Ask, Formatted, Unavailable};
use verstack_text::{Edit, Snapshot};

use super::{Inner, Log};
use crate::{
    find::{self, Found},
    process::{self, Launcher},
};

/// rustfmt took 50–60 ms for 240 KB.
const TIMEOUT: Duration = Duration::from_secs(10);
/// The longest line of the errors of rustfmt in the log.
const LOG_LINE: usize = 200;

/// Formats on a thread of its own. A drop of the answer stops rustfmt.
pub(super) fn format(
    inner: &Inner,
    path: &Path,
    snapshot: &Snapshot,
    lines: Option<&[Range<usize>]>,
) -> Ask<Formatted> {
    let job = Job {
        launcher: inner.launcher.clone(),
        root: inner.config.root.clone(),
        env: inner.config.env.clone(),
        log: inner.log.clone(),
        path: path.to_owned(),
        snapshot: snapshot.clone(),
        lines: lines.map(<[_]>::to_vec),
    };
    let (sender, receiver) = oneshot::channel();
    let started = thread::Builder::new()
        .name("rustfmt".into())
        .spawn(move || {
            let answer = job.run(&|| sender.is_canceled());
            let _ = sender.send(answer);
        });
    if let Err(error) = started {
        let reason = format!("cannot start a thread for rustfmt: {error}");
        return future::ready(Err(Unavailable::Failed(reason))).boxed();
    }
    receiver
        .map(|answer| answer.unwrap_or(Err(Unavailable::Stopped)))
        .boxed()
}

struct Job {
    launcher: Launcher,
    root: PathBuf,
    env: Vec<(OsString, OsString)>,
    log: Arc<Log>,
    path: PathBuf,
    snapshot: Snapshot,
    lines: Option<Vec<Range<usize>>>,
}

impl Job {
    fn run(&self, stop: &dyn Fn() -> bool) -> Result<Answer<Formatted>, Unavailable> {
        let started = Instant::now();
        let answer = |value| {
            Ok(Answer {
                version: self.snapshot.version(),
                value,
                complete: true,
            })
        };
        let failed = |reason: String| {
            self.log.event(&reason);
            Err(Unavailable::Failed(reason))
        };
        let program = match find::rustfmt(&self.launcher, &self.root, &self.env, stop) {
            Found::Program(program) | Found::Toolchain(program) => program,
            Found::Missing(missing) => {
                self.log
                    .event(format_args!("rustfmt is not installed: {missing:?}"));
                return answer(Formatted::NotInstalled(missing));
            }
            Found::Failed(reason) => return failed(reason),
        };
        // rustfmt looks for `rustfmt.toml` from its current folder when the text comes on the standard input.
        let mut command = Command::new(&program);
        command
            .current_dir(self.path.parent().unwrap_or(&self.root))
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .args(["--color", "never"]);
        let edition = edition(&self.path);
        if let Some(edition) = &edition {
            command.args(["--edition", edition]);
        }
        let text = self.snapshot.text(0..self.snapshot.len());
        let input = Some(text.as_bytes().to_vec());
        let ran = match process::run_with(&self.launcher, command, input, TIMEOUT, stop) {
            Ok(ran) => ran,
            Err(error) => return failed(format!("rustfmt: {error}")),
        };
        let ms = started.elapsed().as_millis();
        let stderr = String::from_utf8_lossy(&ran.output.stderr);
        let status = ran.output.status;
        let edition = edition.as_deref().unwrap_or("not set");
        // rustfmt exits with 1 also when it cannot remove some whitespace at the end of a line, and then it gives the
        // whole text. A syntax error gives no text.
        let mut errors = (stderr.lines())
            .filter(|line| line.starts_with("error"))
            .peekable();
        let internal = status.code() == Some(1)
            && !ran.output.stdout.is_empty()
            && errors.peek().is_some()
            && errors.all(|line| line.starts_with("error[internal]"));
        if !status.success() && !internal {
            if let Some((line, message)) = syntax_error(&stderr) {
                self.log.event(format_args!(
                    "rustfmt: {ms} ms, edition {edition}, {status}, a syntax error at line {}",
                    line + 1
                ));
                return answer(Formatted::SyntaxError { line, message });
            }
            return failed(format!("rustfmt failed: {status}: {}", first_line(&stderr)));
        }
        if !ran.whole {
            return failed("rustfmt: the output is not whole".into());
        }
        let Ok(mut new) = String::from_utf8(ran.output.stdout) else {
            return failed("rustfmt: the output is not UTF-8".into());
        };
        if new.is_empty() && !text.is_empty() {
            return failed("rustfmt gave an empty text".into());
        }
        // `newline_style` in `rustfmt.toml` can ask for `\r\n`. The document keeps its line breaks.
        if !text.contains('\r') {
            new = new.replace("\r\n", "\n");
        }
        let edits = self.snapshot.edits_to(&new);
        let count = edits.len();
        let value = match &self.lines {
            Some(lines) => only(&self.snapshot, edits, lines),
            None => Formatted::Edits(edits),
        };
        let kept = match &value {
            Formatted::Edits(edits) => edits.len(),
            _ => 0,
        };
        // rustfmt warns about unknown options of `rustfmt.toml`, and formats.
        let warning = match first_line(&stderr) {
            "" => String::new(),
            line => format!(". {line}"),
        };
        self.log.event(format_args!(
            "rustfmt: {ms} ms, edition {edition}, {count} edits, {kept} kept{warning}"
        ));
        answer(value)
    }
}

/// A syntax error of rustfmt, from the first error that points into the text: its line from 0 and its message.
///
/// ```text
/// error: expected expression, found `;`
///  --> <stdin>:2:13
/// ```
fn syntax_error(stderr: &str) -> Option<(usize, String)> {
    let mut lines = stderr.lines();
    let error = lines.find(|line| line.starts_with("error"))?;
    let at = lines.next()?.trim_start().strip_prefix("--> <stdin>:")?;
    let line: usize = at.split(':').next()?.parse().ok()?;
    let message = error.split_once(": ").map_or(error, |(_, message)| message);
    Some((line.checked_sub(1)?, message.to_owned()))
}

/// The first line of the errors, for the log. The lines after it can quote the code.
fn first_line(stderr: &str) -> &str {
    let line = stderr.lines().find(|line| !line.trim().is_empty());
    let line = line.unwrap_or_default();
    let mut end = line.len().min(LOG_LINE);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    &line[..end]
}

/// Section 2.2: the changed blocks whose old lines are all in `lines`, and which change only whitespace and commas.
fn only(snapshot: &Snapshot, edits: Vec<Edit>, lines: &[Range<usize>]) -> Formatted {
    if edits.is_empty() {
        return Formatted::Edits(edits);
    }
    let selected = |line: usize| lines.iter().any(|lines| lines.contains(&line));
    let kept: Vec<Edit> = (edits.into_iter())
        .filter(|edit| {
            // The diff cuts the equal start and end of a block, so an edit that ends at the start of a line does
            // not tell whether the block had that line: the line counts.
            let first = snapshot.point(edit.range.start).line;
            let last = snapshot.point(edit.range.end).line;
            (first..=last).all(selected)
                && same_code(&snapshot.text(edit.range.clone()), &edit.text)
        })
        .collect();
    if kept.is_empty() {
        Formatted::Outside
    } else {
        Formatted::Edits(kept)
    }
}

/// Whether two texts differ only in whitespace and commas.
fn same_code(old: &str, new: &str) -> bool {
    let code = |text: &str| {
        text.chars()
            .filter(|&c| !c.is_whitespace() && c != ',')
            .collect::<String>()
    };
    code(old) == code(new)
}

/// The edition for rustfmt, from the nearest `Cargo.toml` with `[package]`: its `edition`, or the one of
/// `[workspace.package]` for `edition.workspace = true`. Without the key it is 2015, as in Cargo. `None` outside
/// all packages, so that `rustfmt.toml` can set it.
fn edition(file: &Path) -> Option<String> {
    let manifest = |folder: &Path| fs::read_to_string(folder.join("Cargo.toml")).ok();
    let (folder, package) = file.ancestors().skip(1).find_map(|folder| {
        let package = table(&manifest(folder)?, "package")?;
        Some((folder, package))
    })?;
    match package {
        Edition::Text(edition) => Some(edition),
        Edition::Workspace => folder.ancestors().find_map(|folder| {
            match table(&manifest(folder)?, "workspace.package")? {
                Edition::Text(edition) => Some(edition),
                _ => None,
            }
        }),
        Edition::Missing => Some("2015".into()),
    }
}

enum Edition {
    Text(String),
    Workspace,
    Missing,
}

/// The edition key of a table of a manifest, or `None` without the table. A small reader of TOML: enough for the
/// forms `edition = "2021"`, `edition.workspace = true` and `edition = { workspace = true }`.
fn table(manifest: &str, name: &str) -> Option<Edition> {
    let mut inside = false;
    let mut found = None;
    for line in manifest.lines() {
        let line = line.trim();
        if let Some(header) = line.strip_prefix('[') {
            if inside {
                break;
            }
            inside = header.split(']').next().map(str::trim) == Some(name);
            found = inside.then_some(Edition::Missing);
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| inside) else {
            continue;
        };
        let compact = |text: &str| text.split_whitespace().collect::<String>();
        let (key, value) = (compact(key), compact(value));
        if key == "edition.workspace" && value.starts_with("true")
            || key == "edition" && value.starts_with("{workspace=true")
        {
            return Some(Edition::Workspace);
        }
        if key == "edition" {
            let quote = value.chars().next().filter(|&c| c == '"' || c == '\'')?;
            let edition = value[1..].split(quote).next()?;
            return Some(Edition::Text(edition.to_owned()));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use verstack_text::Document;

    use super::*;

    // Guards against a selection that changes code outside its lines, or more than whitespace and commas: a sorted
    // `use` list, a block that starts above the selection, a line below it that the block joins.
    #[test]
    fn a_selection_keeps_only_its_blocks_of_whitespace() {
        // Unchanged lines part the blocks: else the diff can join the `let` line and the removed blank line.
        let old = "use b;\nuse a;\n\nfn f(\n  x: i32,\n) {\n    let z = 0;\nlet y=x+z;\n    g(y);\n\n\n    h()\n}\n";
        let new = "use a;\nuse b;\n\nfn f(x: i32) {\n    let z = 0;\n    let y = x + z;\n    g(y);\n\n    h()\n}\n";
        let snapshot = Document::new(old).snapshot();
        let edits = snapshot.edits_to(new);
        // Pairs of lines: one range in an array is a lint of clippy.
        let format = |lines: &[(usize, usize)]| {
            let lines: Vec<Range<usize>> = lines.iter().map(|&(start, end)| start..end).collect();
            only(&snapshot, edits.clone(), &lines)
        };
        let format = |lines: &[(usize, usize)]| match format(lines) {
            Formatted::Edits(edits) => {
                let mut text = old.to_owned();
                for edit in edits.iter().rev() {
                    text.replace_range(edit.range.clone(), &edit.text);
                }
                Some(text)
            }
            Formatted::Outside => None,
            other => unreachable!("{other:?}"),
        };
        let all = new.replacen("use a;\nuse b;", "use b;\nuse a;", 1);
        assert_eq!(format(&[(0, 14)]), Some(all), "the order of `use` stays");
        assert_eq!(format(&[(0, 2)]), None, "only the sorted `use` lines");
        let line = "use b;\nuse a;\n\nfn f(\n  x: i32,\n) {\n    let z = 0;\n    let y = x + z;\n    g(y);\n\n\n    h()\n}\n";
        assert_eq!(format(&[(7, 8)]).as_deref(), Some(line));
        assert_eq!(
            format(&[(4, 5)]),
            None,
            "a line of a block that starts above it"
        );
        assert_eq!(format(&[(3, 5)]), None, "the block joins the line below");
        let two = "use b;\nuse a;\n\nfn f(x: i32) {\n    let z = 0;\n    let y = x + z;\n    g(y);\n\n\n    h()\n}\n";
        assert_eq!(
            format(&[(3, 6), (7, 8)]).as_deref(),
            Some(two),
            "two selections"
        );
    }

    // Guards against an empty file after an empty output of rustfmt, against `\r` in a document without it, against
    // a syntax error that reaches the person as "rustfmt failed", and against a refusal of the whole text that
    // rustfmt gives with an internal error.
    #[test]
    fn the_output_of_rustfmt_becomes_an_answer_or_a_refusal() {
        use std::{os::unix::fs::PermissionsExt, sync::Mutex};

        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("rustfmt");
        let script = "#!/bin/sh\ncat > /dev/null\ncase \"$MODE\" in\n\
            crlf) printf 'fn main() {}\\r\\n' ;;\n\
            error) printf 'error: expected expression, found `;`\\n --> <stdin>:2:13\\n2 |     let x = ;\\n' >&2; exit 1 ;;\n\
            internal) printf 'fn main() {}\\n'; printf 'error[internal]: left behind trailing whitespace\\n --> <stdin>:1:4:6\\n' >&2; exit 1 ;;\n\
            esac\n";
        fs::write(&fake, script).unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        let snapshot = Document::new("fn main(){}\n").snapshot();
        let run = |mode: &str| {
            let job = Job {
                launcher: Launcher::new(),
                root: dir.path().to_owned(),
                env: vec![
                    ("PATH".into(), dir.path().into()),
                    ("MODE".into(), mode.into()),
                ],
                log: Arc::new(Log {
                    file: Mutex::new(None),
                    start: Instant::now(),
                }),
                path: dir.path().join("main.rs"),
                snapshot: snapshot.clone(),
                lines: None,
            };
            job.run(&|| false).map(|answer| answer.value)
        };
        assert!(matches!(run("empty"), Err(Unavailable::Failed(_))));
        let edit = Edit {
            range: 9..9,
            text: " ".into(),
        };
        assert_eq!(run("crlf"), Ok(Formatted::Edits(vec![edit])));
        let error = Formatted::SyntaxError {
            line: 1,
            message: "expected expression, found `;`".into(),
        };
        assert_eq!(run("error"), Ok(error));
        assert_eq!(
            run("internal"),
            run("crlf"),
            "an internal error with the whole text"
        );
    }

    // Guards against the edition 2015 for a member of a workspace: rustfmt then reads `async fn` as a syntax error.
    #[test]
    fn the_edition_comes_from_the_package_or_its_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write(
            "Cargo.toml",
            "[workspace]\nmembers = [\"a\", \"b\", \"c\"]\n\n[workspace.package] # shared\nedition = \"2024\"\n",
        );
        write(
            "a/Cargo.toml",
            "[package]\nname = \"a\"\nedition.workspace = true\n",
        );
        write(
            "b/Cargo.toml",
            "[package]\nname = \"b\"\nedition = { workspace = true }\n[dependencies]\nx = { edition = \"2018\" }\n",
        );
        write(
            "c/Cargo.toml",
            "[package]\nname = \"c\"\nversion = \"0.1.0\"\n\n[features]\nedition = []\n",
        );
        write(
            "d/Cargo.toml",
            "[package]\nname = \"d\"\nedition = '2021' # a comment\n",
        );
        let edition = |file: &str| edition(&root.join(file));
        assert_eq!(edition("a/src/lib.rs").as_deref(), Some("2024"));
        assert_eq!(edition("b/src/deep/mod.rs").as_deref(), Some("2024"));
        assert_eq!(edition("c/src/main.rs").as_deref(), Some("2015"), "no key");
        assert_eq!(edition("d/build.rs").as_deref(), Some("2021"));
        assert_eq!(edition("e/orphan.rs"), None, "outside all packages");
    }
}
