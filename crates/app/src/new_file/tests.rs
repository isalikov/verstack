use std::{
    fs::{self, Permissions},
    os::unix::fs::{PermissionsExt as _, symlink},
    path::Path,
};

use super::{Kind, create, target};

/// The mistakes: a name with ".." or a leading "/" writes outside the project; a write replaces a file that exists,
/// also through a link that points out of the project; a new folder over a name that exists passes without a word;
/// a folder that was deleted or moved comes back, and the person works in the wrong folder.
#[test]
fn a_new_entry_stays_in_the_folder_and_replaces_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (project, outside) = (dir.path().join("project"), dir.path().join("outside"));
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let new = |folder: &Path, name: &str, kind| {
        create(folder, &target(folder, name).unwrap(), name, kind)
    };
    let exists = |name: &str| Err(format!("“{name}” already exists"));

    for name in [
        "",
        "  ",
        "a/",
        "a//b.rs",
        "..",
        "../x.rs",
        "a/../../x.rs",
        "./x.rs",
        "/x.rs",
    ] {
        assert!(target(&project, name).is_err(), "{name:?} is refused");
    }

    assert_eq!(
        target(&project, " a/b.rs ").unwrap(),
        project.join("a/b.rs")
    );
    new(&project, "a/b.rs", Kind::File).unwrap();
    assert_eq!(fs::read(project.join("a/b.rs")).unwrap(), b"");
    new(&project, "d/e", Kind::Directory).unwrap();
    assert!(project.join("d/e").is_dir());

    fs::write(project.join("c.rs"), "keep").unwrap();
    assert_eq!(new(&project, "c.rs", Kind::File), exists("c.rs"));
    assert_eq!(fs::read(project.join("c.rs")).unwrap(), b"keep");
    assert_eq!(new(&project, "a", Kind::Directory), exists("a"));

    // A link to a file that does not exist yet, and a link to a file in a folder where Verstack may not write.
    symlink(outside.join("l.rs"), project.join("l.rs")).unwrap();
    assert_eq!(new(&project, "l.rs", Kind::File), exists("l.rs"));
    assert_eq!(new(&project, "l.rs", Kind::Directory), exists("l.rs"));
    assert!(!outside.join("l.rs").exists());
    fs::write(outside.join("t.rs"), "keep").unwrap();
    symlink(outside.join("t.rs"), project.join("t.rs")).unwrap();
    fs::set_permissions(&outside, Permissions::from_mode(0o555)).unwrap();
    let linked = new(&project, "t.rs", Kind::File);
    fs::set_permissions(&outside, Permissions::from_mode(0o755)).unwrap();
    assert_eq!(linked, exists("t.rs"));

    // The chosen folder is gone: nothing appears, also not that folder.
    let gone = project.join("gone");
    for (name, kind) in [
        ("b.rs", Kind::File),
        ("x/b.rs", Kind::File),
        ("x", Kind::Directory),
        ("x/y", Kind::Directory),
    ] {
        assert!(
            new(&gone, name, kind).is_err(),
            "{name:?} in a folder that is gone"
        );
    }
    assert!(!gone.exists());
}
