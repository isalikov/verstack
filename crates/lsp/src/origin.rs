//! Which files are library sources, and which ones the build generated. Section 3 of `docs/specs/navigation.md`.

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use verstack_language::Origin;

use crate::find;

/// The folders of a Rust project, as real paths: on macOS a link in a path can hide a match.
pub(crate) struct Folders {
    /// The toolchain folder of rustup and the name of the toolchain, if the server comes from rustup.
    toolchain: Option<(PathBuf, String)>,
    cargo_home: PathBuf,
    target: PathBuf,
}

impl Folders {
    /// `server` is the rust-analyzer of a rustup toolchain. Reads the disk, so never on the UI thread.
    pub(crate) fn new(server: Option<&Path>, root: &Path, env: &[(OsString, OsString)]) -> Self {
        // Cargo reads a relative path from its current folder, the root.
        let var = |name: &str| {
            let (_, value) = env.iter().find(|(key, _)| key == name)?;
            Some(root.join(value))
        };
        // `toolchains/<name>/bin/rust-analyzer`. The name before the link: `rustup toolchain link` makes links.
        let toolchain = server.and_then(|server| {
            let folder = server.ancestors().nth(2)?;
            let name = find::short(&folder.file_name()?.to_string_lossy());
            Some((real(folder.to_owned()), name))
        });
        // An empty path matches no real path.
        let home = var("CARGO_HOME").or_else(|| Some(var("HOME")?.join(".cargo")));
        let target = var("CARGO_TARGET_DIR").unwrap_or_else(|| root.join("target"));
        Self {
            toolchain,
            cargo_home: home.map(real).unwrap_or_default(),
            target: real(target),
        }
    }

    /// `path` is a real path.
    pub(crate) fn origin(&self, path: &Path) -> Origin {
        if path.starts_with(&self.target) {
            return Origin::Generated;
        }
        if let Some((folder, name)) = &self.toolchain
            && let Ok(rest) = path.strip_prefix(folder)
        {
            let krate = rest.strip_prefix("lib/rustlib/src/rust/library");
            return Origin::Library(match krate.ok().and_then(|rest| rest.iter().next()) {
                Some(krate) => format!("{} (Rust {name})", krate.to_string_lossy()),
                None => format!("Rust {name}"),
            });
        }
        // `registry/src/<index>/<crate>-<version>/…`
        if let Ok(rest) = path.strip_prefix(self.cargo_home.join("registry/src"))
            && let Some(folder) = rest.iter().nth(1)
        {
            return Origin::Library(registry(&folder.to_string_lossy()));
        }
        // `git/checkouts/<repository>-<hash>/<commit>/…`. The crate name is only in its `Cargo.toml`.
        if let Ok(rest) = path.strip_prefix(self.cargo_home.join("git/checkouts"))
            && let [repository, commit, ..] = &rest.iter().collect::<Vec<_>>()[..]
        {
            let repository = repository.to_string_lossy();
            let name = repository
                .rsplit_once('-')
                .map_or(&*repository, |(name, _)| name);
            return Origin::Library(format!("{name} (git {})", commit.to_string_lossy()));
        }
        Origin::Other
    }
}

fn real(path: PathBuf) -> PathBuf {
    fs::canonicalize(&path).unwrap_or(path)
}

/// "serde-1.0.219" gives "serde 1.0.219". A crate name has no dot, so the version starts at the first dash that
/// comes before digits and a dot: "sha-1-0.10.0" is the crate `sha-1`.
fn registry(folder: &str) -> String {
    let dash = folder.match_indices('-').map(|(at, _)| at).find(|&at| {
        let rest = &folder.as_bytes()[at + 1..];
        let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
        digits > 0 && rest.get(digits) == Some(&b'.')
    });
    match dash {
        Some(at) => format!("{} {}", &folder[..at], &folder[at + 1..]),
        None => folder.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Guards against a library file that opens as a file of the person, a generated file that does not, and a wrong
    // name in the banner.
    #[test]
    fn library_and_generated_paths() {
        let folders = Folders {
            toolchain: Some((
                "/r/toolchains/1.101.0-aarch64-apple-darwin".into(),
                "1.101.0".into(),
            )),
            cargo_home: "/h/.cargo".into(),
            target: "/p/target".into(),
        };
        let origin = |path: &str| folders.origin(Path::new(path));
        let library = |name: &str| Origin::Library(name.into());
        let std = "/r/toolchains/1.101.0-aarch64-apple-darwin/lib/rustlib/src/rust/library";
        assert_eq!(
            origin(&format!("{std}/alloc/src/string.rs")),
            library("alloc (Rust 1.101.0)")
        );
        let index = "/h/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f";
        assert_eq!(
            origin(&format!("{index}/serde-1.0.219/src/lib.rs")),
            library("serde 1.0.219")
        );
        assert_eq!(
            origin(&format!("{index}/sha-1-0.10.0-rc.1/src/lib.rs")),
            library("sha-1 0.10.0-rc.1")
        );
        let git = "/h/.cargo/git/checkouts/serde-3c1b2c6e5a7d8f9a/1a2b3c4/serde_derive/src/lib.rs";
        assert_eq!(origin(git), library("serde (git 1a2b3c4)"));
        let out = "/p/target/rust-analyzer/debug/build/vsn-98313af13446906b/out/gen.rs";
        assert_eq!(origin(out), Origin::Generated);
        assert_eq!(
            origin("/p/target2/a.rs"),
            Origin::Other,
            "a folder with a longer name"
        );
        assert_eq!(origin("/p/src/main.rs"), Origin::Other);
        // `CARGO_HOME` through a link, as `/var` on macOS is a link to `/private/var`. `app` gives real paths.
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().canonicalize().unwrap().join("cargo");
        fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, dir.path().join("link")).unwrap();
        let env = [("CARGO_HOME".into(), dir.path().join("link").into())];
        let folders = Folders::new(None, Path::new("/p"), &env);
        let path = real.join("registry/src/index/serde-1.0.219/src/lib.rs");
        assert_eq!(folders.origin(&path), library("serde 1.0.219"));
    }
}
