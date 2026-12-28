use std::{fs, os::unix::fs::PermissionsExt as _, path::Path};

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::{Cancel, Confirm};
use gpui_kit::{
    Action, AppContext as _, Entity, Keystroke, TestAppContext, VisualTestContext, WindowHandle,
    base,
};

use super::{CloseTab, CloseWindow, SplitRight, Start, Workspace, close};
use crate::services::{Paths, READ_TIME, Rust, Trust, TrustProject};
use crate::trust;

/// A window with the file at `path`, after the open.
fn window(path: &Path) -> (TestAppContext, Entity<Workspace>, WindowHandle<base::Root>) {
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let path = path.to_owned();
    let window = app.add_window(move |window, cx| {
        let workspace = cx.new(|cx| Workspace::new(Start::Path(path), window, cx));
        base::Root::new(workspace, window, cx)
    });
    let workspace = window
        .read_with(&app, |root, _| root.view().clone().downcast::<Workspace>())
        .unwrap()
        .unwrap();
    app.run_until_parked();
    (app, workspace, window)
}

fn check_all(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update(cx, |workspace, cx| {
        workspace
            .documents
            .update(cx, |documents, cx| documents.check_all(cx))
    });
    cx.run_until_parked();
}

/// Rule 10 of section 5.4: no path closes a document with unsaved text without a question. The mistakes that lose
/// text: a close path that does not ask, an answer that closes a document that an open gave back, an answer that
/// no longer fits the state (rule 11), and a tab or an index from an old frame that brings back a closed tab without
/// its document, or crashes.
#[test]
fn closes_lose_no_text_without_a_question() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.txt"), dir.path().join("b.txt"));
    fs::write(&a, "one\n").unwrap();
    fs::write(&b, "b\n").unwrap();

    let (app, workspace, window) = window(&a);
    let cx = &mut VisualTestContext::from_window(window.into(), &app);

    let tabs = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |workspace, cx| {
            let names = workspace.layout.tabs().map(|tab| tab.read(cx).name());
            names.collect::<Vec<_>>()
        })
    };
    let text = |name: &str, cx: &mut VisualTestContext| {
        workspace.read_with(cx, |workspace, cx| {
            let tab = workspace
                .layout
                .tabs()
                .find(|tab| tab.read(cx).name() == name);
            let snapshot = tab
                .unwrap()
                .read(cx)
                .file()
                .unwrap()
                .read(cx)
                .buffer()
                .read(cx)
                .snapshot();
            snapshot.text(0..snapshot.len()).into_owned()
        })
    };
    let check = |cx: &mut VisualTestContext| check_all(&workspace, cx);
    let answer = |label: &str, cx: &mut VisualTestContext| {
        cx.simulate_prompt_answer(label);
        cx.run_until_parked();
    };

    // ⌘W in a conflict asks; a second ⌘W while the question is open asks nothing more; Cancel keeps the text.
    cx.simulate_input("x");
    fs::write(&a, "two\n").unwrap();
    check(cx);
    cx.dispatch_action(CloseTab);
    assert!(cx.has_pending_prompt());
    cx.dispatch_action(CloseTab);
    answer("Cancel", cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(tabs(cx), ["a.txt"]);
    assert_eq!(text("a.txt", cx), "xone\n");

    // An open of the file while its close asks keeps the tab, whatever the answer.
    cx.dispatch_action(CloseTab);
    assert!(cx.has_pending_prompt());
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open(a.clone(), true, false, window, cx)
    });
    cx.run_until_parked();
    answer("Close and Lose Changes", cx);
    assert_eq!(tabs(cx), ["a.txt"]);
    assert_eq!(text("a.txt", cx), "xone\n");

    // Two views of one document: the close of one view asks nothing and keeps the text. Two closes at once of the
    // two last views ask once, so neither of them thinks that the other view stays.
    cx.dispatch_action(SplitRight);
    assert_eq!(tabs(cx), ["a.txt", "a.txt"]);
    cx.dispatch_action(CloseTab);
    assert!(!cx.has_pending_prompt());
    assert_eq!(tabs(cx), ["a.txt"]);
    cx.dispatch_action(SplitRight);
    workspace.update_in(cx, |workspace, window, cx| {
        let views = workspace.layout.tabs().cloned().collect();
        close::close_tabs(workspace, views, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    answer("Cancel", cx);
    assert_eq!(tabs(cx), ["a.txt"]);
    assert_eq!(text("a.txt", cx), "xone\n");

    // A new view of the document before the answer keeps the document: the answer closes only the old view.
    cx.dispatch_action(CloseTab);
    assert!(cx.has_pending_prompt());
    cx.dispatch_action(SplitRight);
    answer("Close and Lose Changes", cx);
    assert_eq!(tabs(cx), ["a.txt"]);
    assert_eq!(text("a.txt", cx), "xone\n");

    // The question was about a deleted file, but the file came back with the content seen last (case 6). The answer
    // no longer fits: the close saves the text instead of losing it.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open(b.clone(), true, false, window, cx)
    });
    cx.run_until_parked();
    let tab_b = workspace.read_with(cx, |workspace, _| workspace.active().cloned().unwrap());
    cx.simulate_input("y");
    // The close of a view that is not the last one does not save. In a conflict a save writes nothing, so this check
    // needs a file without one.
    cx.dispatch_action(SplitRight);
    cx.dispatch_action(CloseTab);
    cx.run_until_parked();
    assert_eq!(
        (tabs(cx), fs::read(&b).unwrap()),
        (
            vec!["a.txt".to_owned(), "b.txt".to_owned()],
            b"b\n".to_vec()
        )
    );
    fs::remove_file(&b).unwrap();
    check(cx);
    cx.dispatch_action(CloseTab);
    assert!(cx.has_pending_prompt());
    fs::write(&b, "b\n").unwrap();
    check(cx);
    answer("Close and Lose Changes", cx);
    assert_eq!(tabs(cx), ["a.txt"]);
    assert_eq!(fs::read(&b).unwrap(), b"yb\n");

    // The overflow menu of an old frame activates the closed tab, and a drag of it ends after its close.
    workspace.update_in(cx, |workspace, window, cx| {
        let split = workspace.layout.active_split().id;
        workspace.activate(&tab_b, true, window, cx);
        workspace.move_tab(&tab_b, split, 0, window, cx);
    });
    let active = workspace.read_with(cx, |workspace, cx| {
        workspace.active().unwrap().read(cx).name()
    });
    assert_eq!(
        (tabs(cx), active.as_str()),
        (vec!["a.txt".to_owned()], "a.txt")
    );

    // Try Again of an old frame, after the person chose to lose the text of a file that could not be saved.
    let folder = dir.path().join("ro");
    let c = folder.join("c.txt");
    fs::create_dir(&folder).unwrap();
    fs::write(&c, "c\n").unwrap();
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open(c.clone(), true, false, window, cx)
    });
    cx.run_until_parked();
    let file_c = workspace.read_with(cx, |workspace, cx| {
        workspace.active().unwrap().read(cx).file().unwrap().clone()
    });
    cx.simulate_input("z");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    cx.dispatch_action(CloseTab);
    answer("Close and Lose Changes", cx);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.try_again(&file_c, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        (tabs(cx), fs::read(&c).unwrap()),
        (vec!["a.txt".to_owned()], b"c\n".to_vec())
    );

    // The close button of the window asks Q3; Cancel keeps the window.
    assert!(!cx.simulate_close());
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    answer("Cancel", cx);
    assert_eq!(tabs(cx), ["a.txt"]);

    // ⌘Q asks Q3 too. Only the answer of the person loses the text, and the file on disk stays as it is.
    cx.update(|_, cx| close::quit(cx));
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    answer("Quit and Lose Changes", cx);
    assert!(app.windows().is_empty());
    assert_eq!(fs::read(&a).unwrap(), b"two\n");
}

#[derive(Clone, Copy, Debug)]
enum Close {
    Tab,
    /// Two views of the file close at once.
    TwoViews,
    Window,
    /// One file in conflict, so Q3 asks, and the letter goes into another file.
    WindowWithConflict,
}

/// Rule 10 with one letter after each step of a close. The mistake: the check "no unsaved changes" and the close
/// are two updates, so a letter between them goes into a document that closes, or that Q3 does not name.
#[test]
fn a_letter_typed_during_a_close_is_not_lost() {
    for close in [
        Close::Tab,
        Close::TwoViews,
        Close::Window,
        Close::WindowWithConflict,
    ] {
        for step in 0.. {
            let Some((text, disk)) = close_with_a_letter(close, step) else {
                break;
            };
            assert_eq!(disk, text, "{close:?}, a letter after step {step}");
        }
    }
}

/// Starts the close, types a letter after `step` steps of the executor, answers "Close and Lose Changes" to each
/// question, and gives the text and the disk of the file with the letter. `None` if the close ended earlier.
fn close_with_a_letter(close: Close, step: usize) -> Option<(String, String)> {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.txt"), dir.path().join("b.txt"));
    fs::write(&a, "one\n").unwrap();
    fs::write(&b, "b\n").unwrap();
    let (app, workspace, window) = window(&a);
    let cx = &mut VisualTestContext::from_window(window.into(), &app);
    cx.simulate_input("x");
    let path = match close {
        Close::Tab | Close::Window => a,
        Close::TwoViews => {
            cx.dispatch_action(SplitRight);
            a
        }
        Close::WindowWithConflict => {
            fs::write(&a, "two\n").unwrap();
            check_all(&workspace, cx);
            workspace.update_in(cx, |workspace, window, cx| {
                workspace.open(b.clone(), true, false, window, cx)
            });
            cx.run_until_parked();
            b
        }
    };
    let file = workspace.read_with(cx, |workspace, cx| {
        workspace.active().unwrap().read(cx).file().unwrap().clone()
    });
    match close {
        Close::Tab => cx.update(|window, cx| window.dispatch_action(Box::new(CloseTab), cx)),
        Close::TwoViews => workspace.update_in(cx, |workspace, window, cx| {
            let views = workspace.layout.tabs().cloned().collect();
            close::close_tabs(workspace, views, window, cx)
        }),
        _ => cx.update(|window, cx| window.dispatch_action(Box::new(CloseWindow), cx)),
    }
    for _ in 0..step {
        if !cx.executor().tick() || app.windows().is_empty() {
            return None;
        }
    }
    cx.update(|window, cx| window.dispatch_keystroke(Keystroke::parse("y").unwrap(), cx));
    cx.run_until_parked();
    for _ in 0..3 {
        if !cx.has_pending_prompt() {
            break;
        }
        cx.simulate_prompt_answer("Close and Lose Changes");
        cx.run_until_parked();
    }
    let closed = match close {
        Close::Tab | Close::TwoViews => {
            workspace.read_with(cx, |workspace, _| workspace.layout.tabs().next().is_none())
        }
        _ => app.windows().is_empty(),
    };
    assert!(
        closed,
        "{close:?}, a letter after step {step}: the close did not end"
    );
    let typed = app.read(|cx| {
        let snapshot = file.read(cx).buffer().read(cx).snapshot();
        snapshot.text(0..snapshot.len()).into_owned()
    });
    Some((typed, fs::read_to_string(&path).unwrap()))
}

/// Section 2.7. The mistake: ⎋ while New… writes closes the dialog, then the write ends, and the file that the person
/// cancelled opens and takes the focus.
#[test]
fn escape_waits_for_the_write_of_new() {
    let dir = tempfile::tempdir().unwrap();
    let (app, workspace, window) = window(dir.path());
    let cx = &mut VisualTestContext::from_window(window.into(), &app);
    let dispatch = |action: Box<dyn Action>, cx: &mut VisualTestContext| {
        cx.update(|window, cx| window.dispatch_action(action, cx))
    };
    let dialog = |cx: &mut VisualTestContext| cx.update(|window, cx| window.has_active_dialog(cx));

    workspace.update_in(cx, |workspace, window, cx| workspace.new_entry(window, cx));
    cx.run_until_parked();
    dispatch(Box::new(Confirm { secondary: false }), cx);
    cx.simulate_input("b.rs");
    // The write waits for the executor, so ⎋ comes while it runs.
    dispatch(Box::new(Confirm { secondary: false }), cx);
    dispatch(Box::new(Cancel), cx);
    assert!(dialog(cx), "⎋ waits for the write");

    cx.run_until_parked();
    assert!(!dialog(cx));
    assert!(dir.path().join("b.rs").exists());
    let tabs = workspace.read_with(cx, |workspace, cx| {
        let names = workspace.layout.tabs().map(|tab| tab.read(cx).name());
        names.collect::<Vec<_>>()
    });
    assert_eq!(tabs, ["b.rs"]);
}

/// Section 6 of `docs/specs/language-server.md`. Mistakes: the trust question shows while another question is open,
/// and a window shows only one; a Return typed for the editor as the question shows trusts the project; Safe Mode
/// writes the trust file or goes on to the server; Trust Project… does not ask again; "Trust All" trusts the project
/// and not its parent.
#[test]
fn the_trust_question_waits_for_its_turn_and_trusts_the_chosen_folder() {
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().canonicalize().unwrap();
    let project = parent.join("p");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("Cargo.toml"), "[package]\nname = \"p\"\n").unwrap();
    let support = parent.join("support");

    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    app.update(|cx| {
        cx.set_global(Paths {
            support: support.clone(),
            logs: parent.join("logs"),
        })
    });
    let window = app.add_window(move |window, cx| {
        let workspace = cx.new(|cx| Workspace::new(Start::Path(project), window, cx));
        base::Root::new(workspace, window, cx)
    });
    let workspace = window
        .read_with(&app, |root, _| root.view().clone().downcast::<Workspace>())
        .unwrap()
        .unwrap();
    // Another question has the turn.
    let turn = workspace.read_with(&app, |workspace, _| workspace.questions.try_turn());
    app.run_until_parked();
    let cx = &mut VisualTestContext::from_window(window.into(), &app);
    let rust = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |workspace, cx| {
            match workspace.services.as_ref().unwrap().read(cx).rust() {
                Rust::None => "none",
                Rust::SafeMode => "safe mode",
                Rust::Starting => "starting",
                Rust::Running { .. } => "running",
            }
        })
    };
    assert_eq!(rust(cx), "safe mode");
    assert!(!cx.has_pending_prompt());
    drop(turn);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());

    cx.simulate_prompt_answer("Trust Project");
    cx.run_until_parked();
    assert_eq!(rust(cx), "safe mode");
    assert!(cx.has_pending_prompt(), "a too early answer asks again");

    cx.executor().advance_clock(READ_TIME);
    cx.simulate_prompt_answer("Safe Mode");
    cx.run_until_parked();
    assert_eq!(rust(cx), "safe mode");
    assert!(!trust::file(&support).exists());

    cx.dispatch_action(TrustProject);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.executor().advance_clock(READ_TIME);
    cx.simulate_prompt_answer("Safe Mode");
    cx.run_until_parked();

    // Trust All in the popup of the status bar.
    workspace.update(cx, |workspace, cx| {
        let services = workspace.services.as_ref().unwrap();
        services.update(cx, |services, cx| services.ask(Trust::Parent, cx))
    });
    cx.run_until_parked();
    let question = cx.pending_prompt().map(|(text, _)| text);
    let expected = format!("Trust all projects in “{}”?", parent.display());
    assert_eq!(question, Some(expected));
    cx.executor().advance_clock(READ_TIME);
    cx.simulate_prompt_answer("Trust All");
    cx.run_until_parked();
    assert_eq!(rust(cx), "starting");
    let trusted = fs::read_to_string(trust::file(&support)).unwrap();
    assert_eq!(trusted, format!("{}\n", parent.display()));
}

/// ⌘Q while the trust question is open, with a change that Verstack cannot save. Mistakes: Q3 shows while the trust
/// question is open, and a window shows only one; Q3 does not come after the answer, so the quit hangs; the quit
/// writes the file or leaves the window.
#[test]
fn a_quit_waits_for_the_trust_question_and_then_asks_about_lost_changes() {
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().canonicalize().unwrap();
    let project = parent.join("p");
    let folder = project.join("ro");
    fs::create_dir_all(&folder).unwrap();
    fs::write(project.join("Cargo.toml"), "[package]\nname = \"p\"\n").unwrap();
    let note = folder.join("note.txt");
    fs::write(&note, "n\n").unwrap();

    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    app.update(|cx| {
        cx.set_global(Paths {
            support: parent.join("support"),
            logs: parent.join("logs"),
        })
    });
    let window = app.add_window(move |window, cx| {
        let workspace = cx.new(|cx| Workspace::new(Start::Path(project), window, cx));
        base::Root::new(workspace, window, cx)
    });
    let workspace = window
        .read_with(&app, |root, _| root.view().clone().downcast::<Workspace>())
        .unwrap()
        .unwrap();
    app.run_until_parked();
    let cx = &mut VisualTestContext::from_window(window.into(), &app);
    let question = |cx: &mut VisualTestContext| cx.pending_prompt().map(|(text, _)| text);
    assert_eq!(question(cx).as_deref(), Some("Trust the project “p”?"));

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open(note.clone(), true, false, window, cx)
    });
    cx.run_until_parked();
    cx.simulate_input("z");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    cx.update(|_, cx| close::quit(cx));
    cx.run_until_parked();
    assert_eq!(question(cx).as_deref(), Some("Trust the project “p”?"));

    cx.executor().advance_clock(READ_TIME);
    cx.simulate_prompt_answer("Safe Mode");
    assert!(
        !cx.has_pending_prompt(),
        "Q3 showed during the trust question"
    );
    cx.run_until_parked();
    assert_eq!(
        question(cx).as_deref(),
        Some("Quit Verstack and lose changes in 1 file?")
    );
    cx.simulate_prompt_answer("Quit and Lose Changes");
    cx.run_until_parked();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(app.windows().is_empty());
    assert_eq!(fs::read(&note).unwrap(), b"n\n");
}
