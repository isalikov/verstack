use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    os::unix::fs::PermissionsExt as _,
    rc::Rc,
};

use futures::{FutureExt as _, future::LocalBoxFuture};

use gpui_kit::{
    EntityInputHandler as _, Focusable as _, Hsla, Keystroke, TestAppContext, TestDispatcher,
    VisualTestContext, font, px,
};
use verstack_editor::{AskUndoReload, Editor, EditorStyle, actions};
use verstack_text::StepId;

use super::*;

/// One step of a case. Only `Settle` lets the work of the queue run, so the steps between a request and `Settle`
/// happen during that work.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// The person types. The caret starts at the start of the text and goes after the typed text.
    Type(&'static str),
    /// An input method puts this marked text in place of the marked text, at the caret. An empty text cancels.
    Compose(&'static str),
    /// An input method commits this text in place of the marked text.
    Commit(&'static str),
    /// Another program writes the file in place.
    Write(&'static [u8]),
    Remove,
    FileMode(u32),
    FolderMode(u32),
    /// The folder of the file becomes a file, and the file is gone.
    FolderToFile,
    /// From now on, while a save or a close waits, another program writes the file after each job of the queue and
    /// the watcher reports it. At most 100 times: then the flags say "save waited".
    Busy,
    /// The watcher reports the file.
    Report,
    CheckAll,
    /// ⌘S. If the save leaves unsaved changes, the flags give the reasons.
    Save,
    /// The last view closes. If the file stays open, the flags give the reason.
    Close,
    /// Another view opens the path. The state at the end is the state of the file that the last open gave.
    Open,
    /// The answer "Don't Save" or "Close and Lose Changes" to a question at a close.
    Discard,
    LoadDiskVersion,
    SaveMyVersion,
    SaveAgain,
    /// ⌘Z in the view. If it asks, the answer is yes at the end of the next `Settle`.
    Undo,
    Settle,
}

use Step::*;

fn style() -> EditorStyle {
    EditorStyle {
        background: Hsla::default(),
        text: Hsla::default(),
        selection: Hsla::default(),
        current_line: Hsla::default(),
        gutter: Hsla::default(),
        line_number: Hsla::default(),
        current_line_number: Hsla::default(),
        caret: Hsla::default(),
        matching_bracket: Hsla::default(),
        scrollbar: Hsla::default(),
        minimap_box_hover: Hsla::default(),
        border: Hsla::default(),
        find_match: Hsla::default(),
        find_current: Hsla::default(),
        find_current_border: Hsla::default(),
        find_scope: Hsla::default(),
        usage_read: Hsla::default(),
        usage_write: Hsla::default(),
        usage_border: Hsla::default(),
        usage_read_mark: Hsla::default(),
        usage_write_mark: Hsla::default(),
        error: Hsla::default(),
        warning: Hsla::default(),
        weak_warning: Hsla::default(),
        link: Hsla::default(),
        highlights: HashMap::new(),
        font: font("Menlo"),
        font_size: px(13.),
        line_height: px(20.),
    }
}

/// Background work runs in an order that the seed chooses. One order can hide a race, so each case runs with
/// these seeds.
const SEEDS: u64 = 4;

/// Opens a file with `content` in a view, runs the steps, and gives the text of the document, the bytes on disk
/// and the state.
fn run(seed: u64, content: &[u8], steps: &[Step]) -> (String, Option<Vec<u8>>, String) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("a.txt");
    fs::write(&path, content).unwrap();
    let real = folder.canonicalize().unwrap().join("a.txt");

    let mut app = TestAppContext::build(TestDispatcher::new(seed), None);
    let documents = app.new(|_| Documents::default());
    let open = documents.update(&mut app, |documents, cx| {
        documents.open(path.clone(), false, cx)
    });
    app.run_until_parked();
    let file = open.now_or_never().unwrap().unwrap();
    let buffer = file.read_with(&app, |file, _| file.buffer.clone());
    let (editor, cx) = app.add_window_view(|window, cx| Editor::new(buffer, style(), window, cx));
    let asked = Rc::new(Cell::new(0));
    let question = Rc::new(Cell::new(None::<StepId>));
    let _ask = cx.update(|window, cx| {
        window.focus(&editor.read(cx).focus_handle(cx), cx);
        let (asked, question) = (asked.clone(), question.clone());
        cx.subscribe(&editor, move |_, ask: &AskUndoReload, _| {
            asked.set(asked.get() + 1);
            question.set(Some(ask.0));
        })
    });
    cx.run_until_parked();

    // The writer of `Busy`, and what the last save or close gave.
    let (busy, writes) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
    let waiting = Rc::new(Cell::new(false));
    let unsaved = Rc::new(RefCell::new(Vec::<Reason>::new()));
    let _writer = cx.update(|_, cx| {
        let (busy, writes, waiting) = (busy.clone(), writes.clone(), waiting.clone());
        let (documents, path, real) = (documents.clone(), path.clone(), real.clone());
        cx.observe(&file, move |_, cx| {
            if busy.get() && waiting.get() && writes.get() < 100 {
                writes.set(writes.get() + 1);
                fs::write(&path, b"two\n").unwrap();
                documents.update(cx, |documents, cx| {
                    documents.changed(project::Change::Paths(vec![real.clone()]), cx)
                });
            }
        })
    });
    let wait = |reasons: LocalBoxFuture<'static, Vec<Reason>>, cx: &mut VisualTestContext| {
        waiting.set(true);
        let (waiting, unsaved) = (waiting.clone(), unsaved.clone());
        cx.foreground_executor().spawn(async move {
            *unsaved.borrow_mut() = reasons.await;
            waiting.set(false);
        })
    };

    let mut tasks = Vec::new();
    let mut opened = None;
    for &step in steps {
        match step {
            Type(text) => {
                for (i, c) in text.char_indices() {
                    let keystroke = Keystroke::parse(&text[i..i + c.len_utf8()]).unwrap();
                    cx.update(|window, cx| window.dispatch_keystroke(keystroke, cx));
                }
            }
            Compose(text) => cx.update(|window, cx| {
                editor.update(cx, |editor, cx| {
                    editor.replace_and_mark_text_in_range(None, text, None, window, cx)
                })
            }),
            Commit(text) => cx.update(|window, cx| {
                editor.update(cx, |editor, cx| {
                    editor.replace_text_in_range(None, text, window, cx)
                })
            }),
            Write(bytes) => fs::write(&path, bytes).unwrap(),
            Remove => fs::remove_file(&path).unwrap(),
            FileMode(mode) => fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap(),
            FolderMode(mode) => {
                fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap()
            }
            FolderToFile => {
                fs::remove_file(&path).ok();
                fs::remove_dir(&folder).unwrap();
                fs::write(&folder, b"").unwrap();
            }
            Busy => busy.set(true),
            Report => documents.update(cx, |documents, cx| {
                documents.changed(project::Change::Paths(vec![real.clone()]), cx)
            }),
            CheckAll => documents.update(cx, |documents, cx| documents.check_all(cx)),
            Save => {
                let save = documents.update(cx, |documents, cx| documents.save_all(cx));
                let reasons = async move {
                    let unsaved = save.await;
                    unsaved.into_iter().map(|unsaved| unsaved.reason).collect()
                };
                tasks.push(wait(reasons.boxed_local(), cx));
            }
            Close => {
                let close = documents.update(cx, |documents, cx| {
                    documents.close(std::slice::from_ref(&file), cx)
                });
                let (documents, file, mut app) = (documents.clone(), file.clone(), cx.to_async());
                let reasons = async move {
                    close.await;
                    let finish = documents
                        .update(&mut app, |documents, cx| documents.finish_close(&file, cx));
                    finish.err().into_iter().collect()
                };
                tasks.push(wait(reasons.boxed_local(), cx));
            }
            Open => {
                opened = Some(
                    documents.update(cx, |documents, cx| documents.open(path.clone(), false, cx)),
                )
            }
            Discard => drop(documents.update(cx, |documents, cx| documents.discard(&file, cx))),
            LoadDiskVersion => file.update(cx, |file, cx| file.load_disk_version(cx)),
            SaveMyVersion => file.update(cx, |file, cx| file.save_my_version(cx)),
            SaveAgain => file.update(cx, |file, cx| file.save_again(cx)),
            Undo => cx.update(|window, cx| window.dispatch_action(Box::new(actions::Undo), cx)),
            Settle => {
                cx.run_until_parked();
                if let Some(step) = question.take() {
                    editor.update(cx, |editor, cx| editor.undo_reload(step, cx));
                    cx.run_until_parked();
                }
            }
        }
    }
    cx.run_until_parked();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    let file = opened.map_or(file, |open| open.now_or_never().unwrap().unwrap());

    let (text, mut flags) = cx.update(|_, cx| {
        let snapshot = file.read(cx).buffer.read(cx).snapshot();
        let state = file.read(cx).state(cx);
        let mut flags = Vec::new();
        if state.modified {
            flags.push("modified");
        }
        match state.disk {
            Disk::Seen => {}
            Disk::Conflict => flags.push("conflict"),
            Disk::Deleted => flags.push("deleted"),
            Disk::Unreadable(_) => flags.push("cannot read"),
        }
        if state.read_only {
            flags.push("read-only");
        }
        if state.save_error.is_some() {
            flags.push("cannot save");
        }
        if !documents.read(cx).files.contains(&file) {
            flags.push("closed");
        }
        if file.read(cx).buffer.read(cx).marked().is_some() {
            flags.push("composing");
        }
        if writes.get() == 100 {
            flags.push("save waited");
        }
        (
            snapshot.text(0..snapshot.len()).into_owned(),
            flags.join(", "),
        )
    });
    if asked.get() > 0 {
        flags = format!("{flags}; asked {}", asked.get());
    }
    let unsaved = unsaved.borrow();
    if !unsaved.is_empty() {
        let reasons: Vec<_> = unsaved.iter().map(|reason| format!("{reason:?}")).collect();
        flags = format!("{flags}; not saved: {}", reasons.join(", "));
    }
    (text, fs::read(&path).ok(), flags)
}

/// The cases of section 5.4 and the rules of 5.6 in `docs/specs/window.md`. Each row names the mistake that it
/// guards against.
#[test]
fn saves_and_changes_on_disk_lose_no_text() {
    type Row = (
        &'static str,
        &'static [u8],
        &'static [Step],
        &'static str,
        Option<&'static [u8]>,
        &'static str,
    );
    let rows: &[Row] = &[
        (
            "text typed during a save is marked as saved",
            b"one\n",
            &[Type("a"), Save, Type("b"), Settle],
            "abone\n",
            Some(b"aone\n"),
            "modified; not saved: Modified",
        ),
        (
            "an own save is seen as a conflict: the report comes during the save",
            b"one\n",
            &[Type("a"), Save, Type("b"), Report, Settle],
            "abone\n",
            Some(b"aone\n"),
            "modified; not saved: Modified",
        ),
        (
            "an own save is seen as a conflict: the report comes after it",
            b"one\n",
            &[Type("a"), Save, Settle, Type("b"), Report, Settle],
            "abone\n",
            Some(b"aone\n"),
            "modified",
        ),
        (
            "a save writes over a change from outside that no report showed",
            b"one\n",
            &[Type("a"), Write(b"outside\n"), Save, Settle],
            "aone\n",
            Some(b"outside\n"),
            "modified, conflict; not saved: Conflict",
        ),
        (
            "a save writes over a change from outside that comes during the save",
            b"one\n",
            &[Type("a"), Save, Write(b"outside\n"), Report, Settle],
            "aone\n",
            Some(b"outside\n"),
            "modified, conflict; not saved: Conflict",
        ),
        (
            "a change only on disk does not reload",
            b"one\n",
            &[Write(b"one\ntwo\n"), Report, Settle],
            "one\ntwo\n",
            Some(b"one\ntwo\n"),
            "",
        ),
        (
            "a document with unsaved changes reloads",
            b"one\n",
            &[Type("a"), Write(b"one\ntwo\n"), Report, Settle],
            "aone\n",
            Some(b"one\ntwo\n"),
            "modified, conflict",
        ),
        (
            "a reload applies over text typed after the check started",
            b"one\n",
            &[Write(b"one\ntwo\n"), Report, Type("a"), Settle],
            "aone\n",
            Some(b"one\ntwo\n"),
            "modified, conflict",
        ),
        (
            "the same text on disk is a conflict",
            b"one\n",
            &[Type("x"), Write(b"xone\n"), Report, Settle],
            "xone\n",
            Some(b"xone\n"),
            "",
        ),
        (
            "a reload keeps the old line ends, so the next save changes them back",
            b"one\n",
            &[
                Write(b"one\r\ntwo\r\n"),
                Report,
                Settle,
                Type("a"),
                Save,
                Settle,
            ],
            "aone\ntwo\n",
            Some(b"aone\r\ntwo\r\n"),
            "",
        ),
        (
            "equal text with new line ends keeps the old line ends",
            b"one\n",
            &[Write(b"one\r\n"), Report, Settle, Type("a"), Save, Settle],
            "aone\n",
            Some(b"aone\r\n"),
            "",
        ),
        (
            "a deleted file closes the document, or it does not come back",
            b"one\n",
            &[Remove, Report, Settle, Write(b"back\n"), Report, Settle],
            "back\n",
            Some(b"back\n"),
            "",
        ),
        (
            "Save All creates a deleted file again",
            b"one\n",
            &[Type("a"), Remove, Report, Settle, Save, Settle],
            "aone\n",
            None,
            "modified, deleted; not saved: Deleted",
        ),
        (
            "a save creates again a file deleted after the last check",
            b"one\n",
            &[Type("a"), Remove, Save, Settle],
            "aone\n",
            None,
            "modified, deleted; not saved: Deleted",
        ),
        (
            "Save Again does not create the file",
            b"one\n",
            &[Type("a"), Remove, Report, Settle, SaveAgain, Settle],
            "aone\n",
            Some(b"aone\n"),
            "",
        ),
        (
            "a file that comes back with the content seen last is a conflict",
            b"one\n",
            &[
                Type("a"),
                Remove,
                Report,
                Settle,
                Write(b"one\n"),
                Report,
                Settle,
                Save,
                Settle,
            ],
            "aone\n",
            Some(b"aone\n"),
            "",
        ),
        (
            "a save writes over a file that comes back with other content",
            b"one\n",
            &[
                Type("a"),
                Remove,
                Report,
                Settle,
                Write(b"two\n"),
                Report,
                Settle,
                Save,
                Settle,
            ],
            "aone\n",
            Some(b"two\n"),
            "modified, conflict; not saved: Conflict",
        ),
        (
            "a save writes over a file that Verstack cannot read",
            b"one\n",
            &[Type("a"), Write(b"\xff\n"), Report, Settle, Save, Settle],
            "aone\n",
            Some(b"\xff\n"),
            "modified, cannot read; not saved: Unreadable(\"the file is not UTF-8 text\")",
        ),
        (
            "Save My Version writes over content that Verstack cannot show",
            b"one\n",
            &[
                Type("a"),
                Write(b"two\n"),
                Report,
                Settle,
                Write(b"\xff\n"),
                SaveMyVersion,
                Settle,
            ],
            "aone\n",
            Some(b"\xff\n"),
            "modified, cannot read",
        ),
        (
            "a file that can be read again stays blocked",
            b"one\n",
            &[
                Write(b"\xff\n"),
                Report,
                Settle,
                Write(b"two\n"),
                Report,
                Settle,
            ],
            "two\n",
            Some(b"two\n"),
            "",
        ),
        (
            "a read-only file takes typing",
            b"one\n",
            &[FileMode(0o444), CheckAll, Settle, Type("a"), Settle],
            "one\n",
            Some(b"one\n"),
            "read-only",
        ),
        (
            "a close loses the text of a read-only file",
            b"one\n",
            &[Type("a"), FileMode(0o444), CheckAll, Settle, Close, Settle],
            "aone\n",
            Some(b"one\n"),
            "modified, read-only; not saved: ReadOnly",
        ),
        (
            "a close loses the text of a file that cannot be saved",
            b"one\n",
            &[Type("a"), FolderMode(0o555), Save, Settle, Close, Settle],
            "aone\n",
            Some(b"one\n"),
            "modified, cannot save; not saved: CannotSave(\"Permission denied\")",
        ),
        (
            "a save does not try again after a failed write",
            b"one\n",
            &[
                Type("a"),
                FolderMode(0o555),
                Save,
                Settle,
                FolderMode(0o755),
                Save,
                Settle,
            ],
            "aone\n",
            Some(b"aone\n"),
            "",
        ),
        (
            "the error mark stays when the document has nothing to save",
            b"one\n",
            &[Type("a"), FolderMode(0o555), Save, Settle, Undo, Settle],
            "one\n",
            Some(b"one\n"),
            "; not saved: CannotSave(\"Permission denied\")",
        ),
        (
            "a close saves without the person (principle 5 of PRODUCT.md)",
            b"one\n",
            &[Type("a"), Close, Settle],
            "aone\n",
            Some(b"one\n"),
            "modified; not saved: Modified",
        ),
        (
            "Don't Save writes the text",
            b"one\n",
            &[Type("a"), Close, Settle, Discard],
            "aone\n",
            Some(b"one\n"),
            "modified, closed; not saved: Modified",
        ),
        (
            "a close asks while the save that the person started runs: ⌘S and then ⌘W",
            b"one\n",
            &[Type("a"), Save, Close, Settle],
            "aone\n",
            Some(b"aone\n"),
            "closed",
        ),
        (
            "a close removes a file that an open gave during the close",
            b"one\n",
            &[Type("a"), Save, Close, Open, Settle],
            "aone\n",
            Some(b"aone\n"),
            "",
        ),
        (
            "Don't Save removes a file that an open gave after the question",
            b"one\n",
            &[Type("a"), Close, Settle, Open, Settle, Discard],
            "aone\n",
            Some(b"one\n"),
            "modified; not saved: Modified",
        ),
        (
            "Load Disk Version keeps the text of the person, or its undo loses it",
            b"one\n",
            &[
                Type("a"),
                Write(b"two\n"),
                Report,
                Settle,
                LoadDiskVersion,
                Settle,
                Undo,
                Settle,
            ],
            "aone\n",
            Some(b"two\n"),
            "modified; asked 1",
        ),
        (
            "a conflict stays after the person undoes all own changes",
            b"one\n",
            &[Type("a"), Write(b"two\n"), Report, Settle, Undo, Settle],
            "two\n",
            Some(b"two\n"),
            "",
        ),
        (
            "Save My Version does not write",
            b"one\n",
            &[
                Type("a"),
                Write(b"two\n"),
                Report,
                Settle,
                SaveMyVersion,
                Settle,
            ],
            "aone\n",
            Some(b"aone\n"),
            "",
        ),
        (
            "the undo of a reload does not ask",
            b"one\n",
            &[
                Type("a"),
                Save,
                Settle,
                Write(b"two\n"),
                Report,
                Settle,
                Undo,
                Settle,
            ],
            "aone\n",
            Some(b"two\n"),
            "modified; asked 1",
        ),
        (
            "the yes to the undo of a reload undoes a newer reload",
            b"one\n",
            &[
                Type("a"),
                Save,
                Settle,
                Write(b"two\n"),
                Report,
                Settle,
                Undo,
                Write(b"three\n"),
                Report,
                Settle,
            ],
            "three\n",
            Some(b"three\n"),
            "; asked 1",
        ),
        (
            "a reload of a file without history is an undo step",
            b"one\n",
            &[Write(b"two\n"), Report, Settle, Undo, Settle],
            "two\n",
            Some(b"two\n"),
            "",
        ),
        (
            "a change on disk during a composition is a conflict before the composition ends",
            b"one\n",
            &[Compose("に"), Write(b"two\n"), Report, Settle],
            "にone\n",
            Some(b"two\n"),
            "modified, composing",
        ),
        (
            "a check that waits for a composition never runs",
            b"one\n",
            &[
                Compose("に"),
                Write(b"two\n"),
                Report,
                Settle,
                Commit("日"),
                Settle,
            ],
            "日one\n",
            Some(b"two\n"),
            "modified, conflict",
        ),
        (
            "after a cancelled composition the old text stays without a mark",
            b"one\n",
            &[
                Compose("に"),
                Write(b"two\n"),
                Report,
                Settle,
                Compose(""),
                Settle,
            ],
            "two\n",
            Some(b"two\n"),
            "",
        ),
        (
            "a second Save My Version writes over a newer change",
            b"one\n",
            &[
                Type("a"),
                Write(b"two\n"),
                Report,
                Settle,
                SaveMyVersion,
                Settle,
                Write(b"three\n"),
                SaveMyVersion,
                Settle,
            ],
            "aone\n",
            Some(b"three\n"),
            "",
        ),
        (
            "Load Disk Version forgets unsaved text that has no undo history",
            b"one\n",
            &[
                Type("a"),
                Save,
                Settle,
                Write(b"two\n"),
                Report,
                Settle,
                Undo,
                Settle,
                // The first ⌘Z only puts the caret back to the typing.
                Undo,
                Undo,
                Settle,
                Write(b"three\n"),
                Report,
                Settle,
                LoadDiskVersion,
                Settle,
                Undo,
                Settle,
            ],
            "one\n",
            Some(b"three\n"),
            "modified; asked 2",
        ),
        (
            "a save waits while another program writes the file all the time",
            b"one\n",
            // The second report comes during the first check, as all later ones do.
            &[Type("a"), Busy, Report, Report, Save, Settle],
            "aone\n",
            Some(b"two\n"),
            "modified, conflict; not saved: Conflict",
        ),
        (
            "a file whose folder became a file cannot be read",
            b"one\n",
            &[FolderToFile, Report, Settle],
            "one\n",
            None,
            "deleted",
        ),
        (
            "a deleted file whose folder became a file cannot be read",
            b"one\n",
            &[Remove, Report, Settle, FolderToFile, Report, Settle],
            "one\n",
            None,
            "deleted",
        ),
        (
            "a cancelled composition after a save leaves unsaved changes",
            b"one\n",
            &[Type("a"), Save, Settle, Compose("に"), Compose(""), Settle],
            "aone\n",
            Some(b"aone\n"),
            "",
        ),
        (
            "a save leaves the composition open",
            b"one\n",
            &[Compose("に"), Save, Settle],
            "にone\n",
            Some("にone\n".as_bytes()),
            "",
        ),
    ];
    for seed in 0..SEEDS {
        for &(mistake, content, steps, text, disk, flags) in rows {
            let (actual_text, actual_disk, actual_flags) = run(seed, content, steps);
            let actual_disk = actual_disk.as_deref();
            assert_eq!(
                (actual_text.as_str(), actual_disk, actual_flags.as_str()),
                (text, disk, flags),
                "mistake: {mistake} (seed {seed})"
            );
        }
    }
}

/// Mistake: a file opened through a link, through its target, or with its name in another Unicode form becomes two
/// documents. Then two texts of one file overwrite each other's saves.
#[test]
fn one_real_path_is_one_document() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("e\u{301}.txt");
    fs::write(&target, "x\n").unwrap();
    let link = dir.path().join("link.txt");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let mut app = TestAppContext::single();
    let documents = app.new(|_| Documents::default());
    let paths = [target, link, dir.path().join("\u{e9}.txt")];
    let opens: Vec<_> = paths
        .into_iter()
        .map(|path| documents.update(&mut app, |documents, cx| documents.open(path, false, cx)))
        .collect();
    app.run_until_parked();
    let files: Vec<_> = opens
        .into_iter()
        .map(|open| open.now_or_never().unwrap().unwrap())
        .collect();
    assert!(files.iter().all(|file| *file == files[0]));
    assert_eq!(
        documents.read_with(&app, |documents, _| documents.files.len()),
        1
    );
}
