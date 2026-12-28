//! The environment of the servers of a project: the one of a terminal in the project. Section 2 of
//! `docs/specs/language-server.md`, "Environment".

use std::{
    env,
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use crate::process::{Launcher, run};

/// A tool such as mise sets it for the folder of one terminal. In another project it names the wrong toolchain.
const TOOLCHAIN: &str = "RUSTUP_TOOLCHAIN";
const SHELL_TIMEOUT: Duration = Duration::from_secs(10);
/// The shell can print other text first. The environment comes between these marks. The second mark shows that
/// the output is whole: a program that the rc files start can keep the pipe open, and then the output is cut.
const MARK: &str = "VERSTACK_ENVIRONMENT";
const END_MARK: &str = "VERSTACK_ENVIRONMENT_END";

/// If Verstack was started in a terminal in the project, its own environment. Else the environment of the login
/// shell of the person in the project root. It can take 10 s, so call it in the background.
pub fn environment(launcher: &Launcher, root: &Path) -> Vec<(OsString, OsString)> {
    let in_project =
        env::var_os("TERM").is_some() && env::current_dir().is_ok_and(|dir| dir.starts_with(root));
    if in_project {
        return env::vars_os().collect();
    }
    match login_shell(launcher, root) {
        Some(environment) => environment,
        None => {
            log::warn!("cannot read the environment of the login shell, so Verstack uses its own");
            fallback()
        }
    }
}

fn login_shell(launcher: &Launcher, root: &Path) -> Option<Vec<(OsString, OsString)>> {
    let shell = env::var_os("SHELL")
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| "/bin/zsh".into());
    let mut command = Command::new(shell);
    command
        .args([
            "-l",
            "-i",
            "-c",
            &format!("printf '%s\\0' {MARK}; env -0; printf '%s\\0' {END_MARK}"),
        ])
        .current_dir(root)
        .env_remove(TOOLCHAIN);
    let output = run(launcher, command, SHELL_TIMEOUT).ok()?;
    if !output.status.success() {
        return None;
    }
    let mark = format!("{MARK}\0");
    let start = output
        .stdout
        .windows(mark.len())
        .position(|w| w == mark.as_bytes())?
        + mark.len();
    let entries: Vec<&[u8]> = output.stdout[start..].split(|&byte| byte == 0).collect();
    let end = entries
        .iter()
        .position(|entry| *entry == END_MARK.as_bytes())?;
    let environment: Vec<_> = (entries[..end].iter())
        .filter_map(|entry| {
            let split = entry.iter().position(|&byte| byte == b'=')?;
            let (key, value) = (&entry[..split], &entry[split + 1..]);
            (!key.is_empty()).then(|| {
                (
                    OsString::from_vec(key.to_vec()),
                    OsString::from_vec(value.to_vec()),
                )
            })
        })
        .collect();
    environment
        .iter()
        .any(|(key, _)| key == "PATH")
        .then_some(environment)
}

/// Our own environment without the toolchain of another folder, and with the programs of rustup.
fn fallback() -> Vec<(OsString, OsString)> {
    let mut environment: Vec<_> = env::vars_os().filter(|(key, _)| key != TOOLCHAIN).collect();
    let Some(cargo) = env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo/bin")) else {
        return environment;
    };
    let path = environment.iter_mut().find(|(key, _)| key == "PATH");
    match path {
        Some((_, path)) if !env::split_paths(path).any(|dir| dir == cargo) => {
            let mut joined = cargo.into_os_string();
            joined.push(OsStr::from_bytes(b":"));
            joined.push(&*path);
            *path = joined;
        }
        Some(_) => {}
        None => environment.push(("PATH".into(), cargo.into_os_string())),
    }
    environment
}
