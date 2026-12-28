//! Where rust-analyzer and rustfmt are. Section 2 of `docs/specs/language-server.md`, section 2.1 of
//! `docs/specs/refactor.md`.

use std::{
    ffi::{OsStr, OsString},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use verstack_language::Missing;

use crate::process::{Launcher, run_with};

pub(crate) enum Found {
    Program(PathBuf),
    /// The server of a rustup toolchain. Its folder has the `cargo` and `rustc` of the same toolchain.
    Toolchain(PathBuf),
    Missing(Missing),
    /// rustup failed for another reason, for example a broken `rust-toolchain.toml`.
    Failed(String),
}

/// Looks in this order: the variable `VERSTACK_RUST_ANALYZER`, `rustup which`, then `PATH` without the proxies of
/// rustup. The proxy looks for another server when the toolchain has none, and fails if there is none.
pub(crate) fn rust_analyzer(
    launcher: &Launcher,
    root: &Path,
    env: &[(OsString, OsString)],
) -> Found {
    if let Some(path) = var(env, "VERSTACK_RUST_ANALYZER") {
        return Found::Program(path.into());
    }
    program(launcher, root, env, "rust-analyzer", &|| false)
}

/// As [`rust_analyzer`], without a variable. `stop` ends the wait for rustup.
pub(crate) fn rustfmt(
    launcher: &Launcher,
    root: &Path,
    env: &[(OsString, OsString)],
    stop: &dyn Fn() -> bool,
) -> Found {
    program(launcher, root, env, "rustfmt", stop)
}

fn program(
    launcher: &Launcher,
    root: &Path,
    env: &[(OsString, OsString)],
    name: &str,
    stop: &dyn Fn() -> bool,
) -> Found {
    if let Some(rustup) = rustup(env) {
        return rustup_which(launcher, &rustup, root, env, name, stop);
    }
    match programs(env, name).find(|program| !is_rustup(program)) {
        Some(program) => Found::Program(program),
        None => Found::Missing(Missing::Program),
    }
}

/// The rustup command in the project root that installs what is missing.
pub(crate) fn install(
    root: &Path,
    env: &[(OsString, OsString)],
    missing: &Missing,
) -> Option<Command> {
    let rustup = rustup(env)?;
    let mut command = rustup_command(&rustup, root, env);
    match missing {
        Missing::Component { .. } => command.args(["component", "add", "rust-analyzer"]),
        // Without the flag, rustup also updates itself, and the person did not agree to that.
        Missing::Toolchain { .. } => command.args(["toolchain", "install", "--no-self-update"]),
        Missing::Program => return None,
    };
    Some(command)
}

/// rustup reads `rust-toolchain.toml` in its current folder.
fn rustup_command(rustup: &Path, root: &Path, env: &[(OsString, OsString)]) -> Command {
    let mut command = Command::new(rustup);
    command
        .current_dir(root)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        // Since rustup 1.28.1, a missing toolchain installs itself: several hundred MB without a question.
        .env("RUSTUP_AUTO_INSTALL", "0");
    command
}

fn rustup_which(
    launcher: &Launcher,
    rustup: &Path,
    root: &Path,
    env: &[(OsString, OsString)],
    name: &str,
    stop: &dyn Fn() -> bool,
) -> Found {
    let mut command = rustup_command(rustup, root, env);
    command.args(["which", name]);
    let output = match run_with(launcher, command, None, Duration::from_secs(10), stop) {
        Ok(ran) => ran.output,
        Err(error) => return Found::Failed(format!("Cannot run {}: {error}", rustup.display())),
    };
    if output.status.success() {
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        return whole(path.into());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    missing(&stderr).map_or_else(|| Found::Failed(stderr.trim().to_owned()), Found::Missing)
}

/// A rustup that was killed during an install leaves a toolchain without some of its programs, and rustup still
/// names the program. Without `rustc` beside it, `rustup toolchain install` repairs the toolchain.
fn whole(program: PathBuf) -> Found {
    if program
        .parent()
        .is_some_and(|folder| executable(&folder.join("rustc")))
    {
        return Found::Toolchain(program);
    }
    // `toolchains/<name>/bin/rust-analyzer`
    let name = program.ancestors().nth(2).and_then(Path::file_name);
    let toolchain = name.map_or_else(String::new, |name| short(&name.to_string_lossy()));
    Found::Missing(Missing::Toolchain { toolchain })
}

/// A toolchain name without the host of this Mac.
pub(crate) fn short(name: &str) -> String {
    let host = format!("-{}-apple-darwin", std::env::consts::ARCH);
    name.strip_suffix(&host).unwrap_or(name).to_owned()
}

/// Reads the errors of `rustup which`:
///
/// - "unknown binary 'rust-analyzer' in toolchain '1.99.1-aarch64-apple-darwin'"
/// - "'rustfmt' is not installed for the toolchain 'fake'."
/// - "toolchain '1.90.0-aarch64-apple-darwin' is not installed"
/// - "custom toolchain 'x' specified in override file '/p/rust-toolchain.toml' is not installed"
fn missing(stderr: &str) -> Option<Missing> {
    let name = |quoted: Option<&str>| quoted.map(short);
    stderr.lines().find_map(|line| {
        if line.contains("unknown binary") || line.contains("not installed for") {
            name(line.rsplit('\'').nth(1)).map(|toolchain| Missing::Component { toolchain })
        } else if line.contains("is not installed") {
            name(line.split('\'').nth(1)).map(|toolchain| Missing::Toolchain { toolchain })
        } else {
            None
        }
    })
}

fn var<'a>(env: &'a [(OsString, OsString)], name: &str) -> Option<&'a OsStr> {
    env.iter()
        .rev()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_os_str())
}

/// rustup in `PATH`, else in the folder where rustup installs itself. A terminal outside a project that mise
/// configures for Rust can have only the shims of mise in `PATH`.
fn rustup(env: &[(OsString, OsString)]) -> Option<PathBuf> {
    programs(env, "rustup").next().or_else(|| {
        let cargo = var(env, "CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| var(env, "HOME").map(|home| Path::new(home).join(".cargo")))?;
        Some(cargo.join("bin/rustup")).filter(|file| executable(file))
    })
}

/// The executable files with this name in `PATH`, in its order, without the shims of mise. A shim fails when the
/// configuration of mise for the folder has no version of the tool.
fn programs<'a>(
    env: &'a [(OsString, OsString)],
    name: &'a str,
) -> impl Iterator<Item = PathBuf> + 'a {
    let path = var(env, "PATH").unwrap_or_default();
    let shim = |file: &Path| {
        file.canonicalize()
            .is_ok_and(|real| real.file_name() == Some(OsStr::new("mise")))
    };
    std::env::split_paths(path)
        .map(move |dir| dir.join(name))
        .filter(move |file| executable(file) && !shim(file))
}

fn executable(file: &Path) -> bool {
    file.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

/// A proxy of rustup is a link to the program `rustup`: a symbolic link on macOS, a hard link elsewhere.
fn is_rustup(program: &Path) -> bool {
    let Ok(real) = program.canonicalize() else {
        return true;
    };
    if real
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("rustup"))
    {
        return true;
    }
    let same = |a: &Path, b: &Path| match (a.metadata(), b.metadata()) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    };
    program
        .parent()
        .is_some_and(|dir| same(program, &dir.join("rustup")))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// The mistake: a toolchain that a killed install left without `rustc` counts as installed, and rust-analyzer
    /// runs without a compiler.
    #[test]
    fn a_toolchain_without_its_compiler_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let arch = std::env::consts::ARCH;
        let bin = dir
            .path()
            .join(format!("toolchains/1.100.0-{arch}-apple-darwin/bin"));
        fs::create_dir_all(&bin).unwrap();
        let program = |name: &str| {
            fs::write(bin.join(name), "").unwrap();
            fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        };
        program("rust-analyzer");
        program("cargo");
        let server = bin.join("rust-analyzer");
        assert!(matches!(
            whole(server.clone()),
            Found::Missing(Missing::Toolchain { toolchain }) if toolchain == "1.100.0"
        ));
        program("rustc");
        assert!(matches!(whole(server), Found::Toolchain(_)));
    }
}
