use std::{
    fs,
    ops::Range,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use futures::{channel::mpsc, future::BoxFuture};

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::{Cancel, Confirm};
use gpui_kit::{
    Action, AppContext as _, Entity, Keystroke, TestAppContext, VisualTestContext, WindowHandle,
    base,
};

use verstack_editor::actions::{QuickDocumentation, SelectLineEnd, TextEnd};
use verstack_language::{
    Access, Ask, Can, CompletionItem, Diagnostics, Documentation, Edited, End, LanguageService,
    Message, Origin, Place, Question, Signature, State, Status, Targets, Token, Trigger,
    Unavailable,
};
use verstack_text::Snapshot;

use super::{CloseTab, CloseWindow, SplitRight, Start, Workspace, close};
use crate::chooser::Choose;
use crate::find_action::FindAction;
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

/// Rule 10 of section 5.4: no path closes a document with unsaved text without a question, and no path saves without
/// the person (principle 5 of `docs/PRODUCT.md`). The mistakes that lose or write text: a save when the window stops
/// being active, a close path that does not ask or that saves, Don't Save that writes, Cancel that closes, one
/// question for each of many tabs, an answer that closes a document that an open gave back, an answer that no longer
/// fits the state (rule 11), and a tab or an index from an old frame that brings back a closed tab without its
/// document, or crashes.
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

    // A window that stops being active writes nothing.
    cx.simulate_input("x");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.deactivate_window();
    cx.run_until_parked();
    assert_eq!(fs::read(&a).unwrap(), b"one\n");

    // ⌘W in a conflict asks; a second ⌘W while the question is open asks nothing more; Cancel keeps the text.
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
        workspace.open(a.clone(), true, false, None, window, cx)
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
    // no longer fits: the close asks again, now whether to save, and Save writes the text.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open(b.clone(), true, false, None, window, cx)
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
    answer("Save", cx);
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
        workspace.open(c.clone(), true, false, None, window, cx)
    });
    cx.run_until_parked();
    let file_c = workspace.read_with(cx, |workspace, cx| {
        workspace.active().unwrap().read(cx).file().unwrap().clone()
    });
    cx.simulate_input("z");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    cx.dispatch_action(CloseTab);
    answer("Save", cx);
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

    // A close of two tabs asks once about both. Cancel keeps their text; Don't Save closes them, and the disk stays as
    // it was.
    let (d, e) = (dir.path().join("d.txt"), dir.path().join("e.txt"));
    let mut closed = Vec::new();
    for path in [&d, &e] {
        fs::write(path, "d\n").unwrap();
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.open(path.clone(), true, false, None, window, cx)
        });
        cx.run_until_parked();
        cx.simulate_input("w");
        closed.extend(workspace.read_with(cx, |workspace, _| workspace.active().cloned()));
    }
    let close_two = |cx: &mut VisualTestContext| {
        workspace.update_in(cx, |workspace, window, cx| {
            close::close_tabs(workspace, closed.clone(), window, cx)
        });
        cx.run_until_parked();
    };
    close_two(cx);
    answer("Cancel", cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(tabs(cx), ["a.txt", "d.txt", "e.txt"]);
    assert_eq!(
        (text("d.txt", cx), text("e.txt", cx)),
        ("wd\n".into(), "wd\n".into())
    );
    close_two(cx);
    answer("Don't Save", cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(tabs(cx), ["a.txt"]);
    assert_eq!(
        (fs::read(&d).unwrap(), fs::read(&e).unwrap()),
        (b"d\n".to_vec(), b"d\n".to_vec())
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

/// Starts the close, types a letter after `step` steps of the executor, answers Save to the save question and "Close
/// and Lose Changes" to Q2 and Q3, and gives the text and the disk of the file with the letter. `None` if the close
/// ended earlier.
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
                workspace.open(b.clone(), true, false, None, window, cx)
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
        let Some((question, _)) = cx.pending_prompt() else {
            break;
        };
        let button = match question {
            _ if !question.starts_with("Do you want to save") => "Close and Lose Changes",
            _ if question.ends_with("files?") => "Save All",
            _ => "Save",
        };
        cx.simulate_prompt_answer(button);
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

/// Sections 3 and 9 of `docs/specs/diagnostics.md`: a popup belongs to one version of the text. The mistake: a reload
/// to a shorter text keeps the popup, and the next frame asks for the place of an offset after the end of the text.
#[test]
fn a_reload_to_a_shorter_text_closes_the_popup() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.txt");
    fs::write(
        &a,
        "one two three four five six seven eight nine ten\n".repeat(2),
    )
    .unwrap();
    let (app, workspace, window) = window(&a);
    let cx = &mut VisualTestContext::from_window(window.into(), &app);
    cx.dispatch_action(TextEnd);
    // Without a language service, F1 shows a note at the caret.
    cx.dispatch_action(QuickDocumentation);
    cx.run_until_parked();
    let tab = workspace.read_with(cx, |workspace, _| workspace.active().unwrap().clone());
    assert!(tab.read_with(cx, |tab, _| tab.has_popup()));
    fs::write(&a, "x\n").unwrap();
    check_all(&workspace, cx);
    assert!(!tab.read_with(cx, |tab, _| tab.has_popup()));
}

/// The calls about documents that a fake service heard, in order: the call, the real path, and the text of an open.
type Heard = Arc<Mutex<Vec<(&'static str, PathBuf, String)>>>;

/// A language service that only writes down the calls about documents.
struct Fake(Heard);

impl Fake {
    fn write(&self, call: &'static str, path: &Path, text: String) {
        self.0.lock().unwrap().push((call, path.to_owned(), text));
    }
}

fn not_supported<T: Send + 'static>() -> Ask<T> {
    Box::pin(futures::future::ready(Err(Unavailable::NotSupported)))
}

impl LanguageService for Fake {
    fn name(&self) -> &str {
        "fake"
    }
    fn handles(&self, _: &Path) -> bool {
        true
    }
    fn status(&self) -> Status {
        Status {
            state: State::Stopped,
            progress: None,
            message: None,
        }
    }
    fn subscribe(&self) -> mpsc::Receiver<()> {
        mpsc::channel(1).1
    }
    fn take_messages(&self) -> Vec<Message> {
        Vec::new()
    }
    fn take_diagnostics(&self) -> Diagnostics {
        Diagnostics::default()
    }
    fn can(&self, _: Question) -> Can {
        Can::No
    }
    fn origin(&self, _: &Path) -> Origin {
        Origin::Other
    }
    fn documentation(&self, _: &Path, _: &Snapshot, _: usize) -> Ask<Option<Documentation>> {
        not_supported()
    }
    fn targets(&self, _: &Path, _: &Snapshot, _: usize, _: Question) -> Ask<Targets> {
        not_supported()
    }
    fn usages(&self, _: &Path, _: &Snapshot, _: usize, _: bool) -> Ask<Option<Vec<Place>>> {
        not_supported()
    }
    fn highlight_usages(
        &self,
        _: &Path,
        _: &Snapshot,
        _: usize,
    ) -> Ask<Vec<(Range<usize>, Access)>> {
        not_supported()
    }
    fn completion(&self, _: &Path, _: &Snapshot, _: usize, _: Trigger) -> Ask<Vec<CompletionItem>> {
        not_supported()
    }
    fn resolve(&self, _: &Path, _: &Snapshot, _: &Token) -> Ask<Vec<(Range<usize>, String)>> {
        not_supported()
    }
    fn parameter_info(&self, _: &Path, _: &Snapshot, _: usize) -> Ask<Option<Signature>> {
        not_supported()
    }
    fn open(&self, path: &Path, snapshot: &Snapshot, _: &Snapshot) {
        self.write("open", path, snapshot.text(0..snapshot.len()).into_owned());
    }
    fn edit(&self, path: &Path, _: &Edited) {
        self.write("edit", path, String::new());
    }
    fn saved(&self, path: &Path, _: &Snapshot) {
        self.write("saved", path, String::new());
    }
    fn close(&self, path: &Path) {
        self.write("close", path, String::new());
    }
    fn start(&self) {}
    fn install(&self) {}
    fn restart(&self) {}
    fn stop(&self) {}
    fn shut_down(&self, _: End) -> BoxFuture<'static, ()> {
        Box::pin(futures::future::ready(()))
    }
}

/// Section 3.1: the services get a document that only a preview tab shows after 500 ms, or at once when the tab
/// stays, and nothing about a preview that went away earlier. The mistake gives rust-analyzer a text that it does
/// not have, or an edit of a document that it never opened, and nobody sees why its answers are wrong.
#[test]
fn a_preview_tells_the_services_only_what_they_know() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c, d] = ["a.txt", "b.txt", "c.txt", "d.txt"].map(|name| dir.path().join(name));
    for path in [&a, &b, &c, &d] {
        fs::write(path, "one\n").unwrap();
    }
    let (app, workspace, window) = window(&a);
    let cx = &mut VisualTestContext::from_window(window.into(), &app);
    let heard = Heard::default();
    workspace.update(cx, |workspace, cx| {
        let fake = Arc::new(Fake(heard.clone()));
        (workspace.documents).update(cx, |documents, cx| documents.add_service(fake, cx));
    });
    let preview = |path: &Path, cx: &mut VisualTestContext| {
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.preview(path.to_owned(), window, cx)
        });
        cx.run_until_parked();
    };
    let calls = |path: &Path| -> Vec<(&'static str, String)> {
        let real = path.canonicalize().unwrap();
        let heard = heard.lock().unwrap();
        (heard.iter())
            .filter(|(_, path, _)| *path == real)
            .map(|(call, _, text)| (*call, text.clone()))
            .collect()
    };
    let open = |text: &str| ("open", text.to_owned());
    let close = ("close", String::new());

    // A replacement before 500 ms: nothing about b.
    preview(&b, cx);
    preview(&c, cx);
    assert_eq!(calls(&b), []);
    assert_eq!(calls(&c), []);
    // The preview of c stays for more than 500 ms: one open.
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    assert_eq!(calls(&c), [open("one\n")]);
    // A letter before 500 ms: the open has the text after the letter, and no edit comes before it.
    preview(&d, cx);
    assert_eq!(calls(&c), [open("one\n"), close.clone()]);
    workspace.update_in(cx, |workspace, window, cx| {
        let tab = workspace.active().unwrap().clone();
        tab.update(cx, |tab, cx| tab.focus(window, cx));
    });
    cx.simulate_input("x");
    cx.run_until_parked();
    assert_eq!(calls(&d), [open("xone\n")]);
    workspace.update_in(cx, |workspace, window, cx| {
        let tab = workspace.active().unwrap().clone();
        close::close_tabs(workspace, vec![tab], window, cx)
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Don't Save");
    cx.run_until_parked();
    assert_eq!(calls(&d).last(), Some(&close));
    assert_eq!(calls(&d).iter().filter(|call| **call == close).count(), 1);

    // For each path, open and close alternate, and nothing comes outside them.
    for path in [&a, &b, &c, &d] {
        let mut opened = false;
        for (call, _) in calls(path) {
            match call {
                "open" => assert!(!opened, "{path:?}: open twice"),
                "close" => assert!(opened, "{path:?}: close without open"),
                _ => assert!(opened, "{path:?}: {call} outside open and close"),
            }
            opened = match call {
                "open" => true,
                "close" => false,
                _ => opened,
            };
        }
    }
}

/// Section 3.1: a preview tab never shows a document with unsaved changes, and a replaced preview leaves no document
/// open. The mistakes: a letter typed into the preview a moment before the next file replaces it, and the view with
/// the unsaved text goes away; a replaced or dropped preview keeps its document open without a view.
#[test]
fn a_letter_in_a_preview_tab_is_not_lost() {
    for step in 0.. {
        if !preview_with_a_letter(step) {
            break;
        }
    }
}

/// Shows b.txt in the preview tab, types a letter in it `step` steps after the tree asks for c.txt, then checks the
/// documents. `false` if the preview of c.txt ended earlier.
fn preview_with_a_letter(step: usize) -> bool {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c] = ["a.txt", "b.txt", "c.txt"].map(|name| dir.path().join(name));
    for path in [&a, &b, &c] {
        fs::write(path, "one\n").unwrap();
    }
    let (app, workspace, window) = window(&a);
    let cx = &mut VisualTestContext::from_window(window.into(), &app);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.preview(b.clone(), window, cx)
    });
    cx.run_until_parked();
    let b_file = workspace.update_in(cx, |workspace, window, cx| {
        let tab = workspace.active().unwrap().clone();
        assert!(tab.read(cx).is_preview());
        tab.update(cx, |tab, cx| tab.focus(window, cx));
        tab.read(cx).file().unwrap().clone()
    });
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.preview(c.clone(), window, cx)
    });
    for _ in 0..step {
        if !cx.executor().tick() {
            return false;
        }
    }
    cx.simulate_input("x");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, cx| {
        let shown = |file| workspace.views(file, cx).next().is_some();
        let modified = b_file.read(cx).state(cx).modified;
        assert!(
            !modified || shown(&b_file),
            "step {step}: b.txt lost its letter"
        );
        for file in workspace.documents.read(cx).files() {
            let name = file.read(cx).name();
            assert!(shown(file), "step {step}: {name} is open without a view");
        }
        let names: Vec<_> = workspace
            .layout
            .tabs()
            .map(|tab| tab.read(cx).name())
            .collect();
        assert!(names.contains(&"c.txt".into()), "step {step}: {names:?}");
    });
    true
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

/// ⌘Q while the trust question is open, with a change that Verstack cannot save. Mistakes: the save question shows
/// while the trust question is open, and a window shows only one; it does not come after the answer, so the quit
/// hangs; a failed save quits without Q3; the quit writes the file or leaves the window.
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
        workspace.open(note.clone(), true, false, None, window, cx)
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
        "the save question showed during the trust question"
    );
    cx.run_until_parked();
    cx.simulate_prompt_answer("Save");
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

/// Section 2.1 of `docs/specs/actions.md`. The mistakes: the action runs on the list and not on the element that had
/// focus (JetBrains issues IJPL-42650 and IJPL-125044), or it runs while the list is still there (IJPL-137392).
#[test]
fn find_action_runs_on_the_element_that_had_focus() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.txt");
    fs::write(&a, "one\n").unwrap();
    let (app, workspace, window) = window(&a);
    let cx = &mut VisualTestContext::from_window(window.into(), &app);
    let tab = workspace.update_in(cx, |workspace, window, cx| {
        let tab = workspace.active().unwrap().clone();
        tab.update(cx, |tab, cx| tab.focus(window, cx));
        tab
    });
    cx.dispatch_action(SelectLineEnd);
    cx.dispatch_action(FindAction);
    cx.run_until_parked();
    cx.simulate_input("dup");
    cx.dispatch_action(Choose);
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert!(!window.has_active_dialog(cx), "the list is still open");
        assert!(
            tab.read(cx).has_focus(window, cx),
            "the editor lost the focus"
        );
        let snapshot = (tab.read(cx).file().unwrap().read(cx).buffer().read(cx)).snapshot();
        assert_eq!(snapshot.text(0..snapshot.len()), "oneone\n");
    });
}
