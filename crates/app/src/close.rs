//! The close of tabs, of a window and of Verstack, with the save question, Q2 and Q3: section 5.4, cases 9 to 12, of
//! `docs/specs/window.md`. No path saves without the person (principle 5 of `docs/PRODUCT.md`). Each path closes only
//! documents without unsaved changes, and asks about the others (rule 10). It asks the document, not a list of
//! cases. The close of a tab closes its document only if no other view of the document stays (section 4).
//!
//! The rule of each path (rule 13): the check "no unsaved changes" and the act that closes are in one update, with
//! no await between them. Between two updates the person can type, an open can give the file again, a file can
//! open, and another view can close. The count of the other views is a part of the check. A question shows in the
//! update of its check, from the same state that the answer is compared with later.
//!
//! A window shows one native question at a time, and the others wait for their turn in [`Questions`]. A path checks
//! again when its turn comes, because the state can change while it waits. An answer fits only the state that its
//! question showed (rule 11): if the state changed before the answer, the path asks again.

use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use futures::{
    FutureExt as _,
    channel::oneshot,
    future::{self, LocalBoxFuture},
};
use gpui_kit::*;
use verstack_text::Version;

use crate::documents::{Documents, OpenFile, Reason};
use crate::tab::Tab;
use crate::workspace::Workspace;

/// The questions of one window, one at a time.
#[derive(Clone, Default)]
pub struct Questions(Rc<RefCell<Queue>>);

#[derive(Default)]
struct Queue {
    busy: bool,
    waiting: VecDeque<oneshot::Sender<()>>,
}

/// The right to ask. When it drops, the next question that waits gets it.
pub struct Turn(Rc<RefCell<Queue>>);

impl Questions {
    /// Waits until the questions that are open or wait before this one end.
    pub fn turn(&self) -> impl Future<Output = Turn> + 'static {
        let queue = self.0.clone();
        let wait = {
            let mut waiting = queue.borrow_mut();
            if waiting.busy {
                let (sender, wait) = oneshot::channel();
                waiting.waiting.push_back(sender);
                Some(wait)
            } else {
                waiting.busy = true;
                None
            }
        };
        async move {
            if let Some(wait) = wait {
                wait.await.ok();
            }
            Turn(queue)
        }
    }

    /// The turn now, if no question is open or waits.
    pub fn try_turn(&self) -> Option<Turn> {
        let mut queue = self.0.borrow_mut();
        if queue.busy {
            return None;
        }
        queue.busy = true;
        Some(Turn(self.0.clone()))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut queue = self.0.borrow_mut();
        // A path that stopped while it waited gets no turn.
        while let Some(next) = queue.waiting.pop_front() {
            if next.send(()).is_ok() {
                return;
            }
        }
        queue.busy = false;
    }
}

/// Closes tabs: ⌘W, the close button, a middle click, Close Others, Close All, and Close Tab of banner B2. A tab
/// from an old frame that is no longer in the window is skipped. A tab whose document another view shows goes at
/// once. The documents of the other tabs close when they have no unsaved changes; one question asks about the rest.
pub fn close_tabs(
    workspace: &mut Workspace,
    tabs: Vec<Entity<Tab>>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let mut closing = Vec::new();
    for tab in tabs {
        if !workspace.has_tab(&tab) || tab.read(cx).closing {
            continue;
        }
        match tab.read(cx).file().cloned() {
            // Message B4 has no document.
            None => workspace.remove_tab(&tab, window, cx),
            Some(_) if workspace.has_other_view(&tab, cx) => workspace.remove_tab(&tab, window, cx),
            Some(file) => {
                tab.update(cx, |tab, _| tab.closing = true);
                closing.push((tab, file));
            }
        }
    }
    if closing.is_empty() {
        return;
    }
    let documents = workspace.documents.clone();
    let questions = workspace.questions.clone();
    let files: Vec<_> = closing.iter().map(|(_, file)| file.clone()).collect();
    let wait = documents.update(cx, |documents, cx| documents.close(&files, cx));
    cx.spawn_in(window, async move |this, cx| -> Option<()> {
        let mut wait = wait.boxed_local();
        let mut turn = None;
        let mut saving = false;
        loop {
            wait.await;
            wait = future::ready(()).boxed_local();
            let step = this
                .update_in(cx, |this, window, cx| {
                    // Case 9 for each tab, in the update of its check (rule 13).
                    closing.retain(|(tab, file)| {
                        if view_step(this, tab, window, cx).is_some() {
                            return false;
                        }
                        match documents.update(cx, |documents, cx| documents.finish_close(file, cx))
                        {
                            Ok(true) => this.remove_views(file, window, cx),
                            Ok(false) => tab.update(cx, |tab, _| tab.closing = false),
                            Err(_) => return true,
                        }
                        false
                    });
                    let shown = shown(closing.iter().map(|(_, file)| file), cx);
                    if shown.is_empty() {
                        return Step::Closed;
                    }
                    if saving
                        && shown
                            .iter()
                            .any(|(_, reason, _)| *reason == Reason::Modified)
                    {
                        return Step::SaveAgain;
                    }
                    if turn.is_none() {
                        return Step::Turn;
                    }
                    let save = !saving && shown.iter().any(|(_, reason, _)| savable(reason));
                    let answer = ask(save, None, &shown, window, cx);
                    Step::Ask((save, shown), answer)
                })
                .ok()?;
            let ((save, shown), answer) = match step {
                Step::Closed => return None,
                Step::Keep => return None,
                Step::SaveAgain => {
                    wait = save_files(&documents, &closing, cx);
                    continue;
                }
                Step::Turn => {
                    turn = Some(questions.turn().await);
                    continue;
                }
                Step::Ask(shown, answer) => (shown, answer),
            };
            match choice(save, answer.await) {
                Choice::Save => {
                    saving = true;
                    wait = save_files(&documents, &closing, cx);
                }
                Choice::Cancel => {
                    for (tab, _) in &closing {
                        tab.update(cx, |tab, _| tab.closing = false);
                    }
                    return None;
                }
                Choice::Lose => {
                    let lost = this
                        .update_in(cx, |this, window, cx| {
                            // Rule 11: the answer fits only the state that the question showed.
                            closing.retain(|(tab, _)| view_step(this, tab, window, cx).is_none());
                            if self::shown(closing.iter().map(|(_, file)| file), cx) != shown {
                                return false;
                            }
                            for (tab, file) in closing.drain(..) {
                                if documents
                                    .update(cx, |documents, cx| documents.discard(&file, cx))
                                {
                                    this.remove_views(&file, window, cx);
                                } else {
                                    tab.update(cx, |tab, _| tab.closing = false);
                                }
                            }
                            true
                        })
                        .ok()?;
                    if lost {
                        return None;
                    }
                }
            }
        }
    })
    .detach();
}

/// The next step of a close, decided in the update of its check.
enum Step<S> {
    Closed,
    /// An open of the file stopped the close.
    Keep,
    /// The person chose to save, and typed during the save.
    SaveAgain,
    /// A question is necessary: wait for the turn, then check again.
    Turn,
    Ask(S, oneshot::Receiver<usize>),
}

/// The step that the views alone decide, before the document is asked: the tab is gone with its document, an open
/// showed it again, or another view stays and the tab goes without its document. `None`: the close goes on.
fn view_step(
    workspace: &mut Workspace,
    tab: &Entity<Tab>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<Step<()>> {
    if !workspace.has_tab(tab) {
        return Some(Step::Closed);
    }
    if !tab.read(cx).closing {
        return Some(Step::Keep);
    }
    if workspace.has_other_view(tab, cx) {
        workspace.remove_tab(tab, window, cx);
        return Some(Step::Closed);
    }
    None
}

/// Saves the documents of the tabs that still close, on the answer of the person.
fn save_files(
    documents: &Entity<Documents>,
    closing: &[(Entity<Tab>, Entity<OpenFile>)],
    cx: &mut AsyncWindowContext,
) -> LocalBoxFuture<'static, ()> {
    let files: Vec<_> = closing.iter().map(|(_, file)| file.clone()).collect();
    let save = documents.update(cx, |documents, cx| documents.save(&files, cx));
    async move {
        save.await;
    }
    .boxed_local()
}

/// What the person ends. It gives the words of Q3.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Window,
    Quit,
}

/// Cases 10 to 12: ⌘⇧W, the close button of the window, and a quit. Closes the window if no document has unsaved
/// changes, else asks once about all of them. `workspace.closing` then tells whether the window closed. A second
/// request while one runs does nothing.
pub fn close_window(
    workspace: &mut Workspace,
    ending: Ending,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    if workspace.closing.is_some() {
        return;
    }
    let documents = workspace.documents.clone();
    let questions = workspace.questions.clone();
    let closing = cx
        .spawn_in(window, async move |this, cx| {
            // A window that is gone is closed.
            let closed = ask_window(&this, &documents, &questions, ending, cx)
                .await
                .unwrap_or(true);
            this.update(cx, |this, _| this.closing = None).ok();
            closed
        })
        .shared();
    workspace.closing = Some(closing);
}

async fn ask_window(
    this: &WeakEntity<Workspace>,
    documents: &Entity<Documents>,
    questions: &Questions,
    ending: Ending,
    cx: &mut AsyncWindowContext,
) -> Option<bool> {
    let _turn = questions.turn().await;
    let save_all = |cx: &mut AsyncWindowContext| {
        let save = documents.update(cx, |documents, cx| documents.save_all(cx));
        async move {
            save.await;
        }
        .boxed_local()
    };
    // A save that the person started before ends first, so ⌘S and then ⌘Q at once ask nothing.
    let mut wait = documents
        .update(cx, |documents, cx| {
            let files = documents.files().to_vec();
            documents.wait_for_saves(&files, cx)
        })
        .boxed_local();
    let mut saving = false;
    loop {
        wait.await;
        wait = future::ready(()).boxed_local();
        let step = this
            .update_in(cx, |this, window, cx| {
                let shown = state(documents, cx);
                if shown.is_empty() {
                    this.remove_window(ending, window, cx);
                    return Step::Closed;
                }
                if saving
                    && shown
                        .iter()
                        .any(|(_, reason, _)| *reason == Reason::Modified)
                {
                    return Step::SaveAgain;
                }
                window.activate_window();
                let save = !saving && shown.iter().any(|(_, reason, _)| savable(reason));
                let answer = ask(save, Some(ending), &shown, window, cx);
                Step::Ask((save, shown), answer)
            })
            .ok()?;
        let ((save, shown), answer) = match step {
            Step::Closed => return Some(true),
            Step::Ask(shown, answer) => (shown, answer),
            _ => {
                wait = save_all(cx);
                continue;
            }
        };
        match choice(save, answer.await) {
            Choice::Save => {
                saving = true;
                wait = save_all(cx);
            }
            Choice::Cancel => {
                // ⎋: the tab of the first file becomes active.
                this.update_in(cx, |this, window, cx| {
                    this.activate_file(&shown[0].0, window, cx)
                })
                .ok()?;
                return Some(false);
            }
            Choice::Lose => {
                let closed = this
                    .update_in(cx, |this, window, cx| {
                        // Rule 11: the answer fits only the state that the question showed.
                        if state(documents, cx) != shown {
                            return false;
                        }
                        this.remove_window(ending, window, cx);
                        true
                    })
                    .ok()?;
                if closed {
                    return Some(true);
                }
            }
        }
    }
}

/// The documents with unsaved changes, with their reasons and versions: what a question shows.
type Shown = Vec<(Entity<OpenFile>, Reason, Version)>;

fn state(documents: &Entity<Documents>, cx: &App) -> Shown {
    shown(documents.read(cx).files().iter(), cx)
}

fn shown<'a>(files: impl Iterator<Item = &'a Entity<OpenFile>>, cx: &App) -> Shown {
    files
        .filter_map(|file| {
            let reason = file.read(cx).unsaved(cx)?;
            Some((file.clone(), reason, now(file, cx)))
        })
        .collect()
}

fn now(file: &Entity<OpenFile>, cx: &App) -> Version {
    file.read(cx).buffer().read(cx).document().version()
}

/// A save can help: nothing blocks it, or the last write failed and can work now.
fn savable(reason: &Reason) -> bool {
    matches!(reason, Reason::Modified | Reason::CannotSave(_))
}

/// The answer of the person.
enum Choice {
    Save,
    Lose,
    Cancel,
}

/// The answer to the question of [`ask`].
fn choice(save: bool, answer: Result<usize, oneshot::Canceled>) -> Choice {
    match (save, answer) {
        (true, Ok(0)) => Choice::Save,
        (true, Ok(1)) | (false, Ok(1)) => Choice::Lose,
        _ => Choice::Cancel,
    }
}

/// The question about the documents that a close would lose. With `save`, at least one of them can be saved:
/// Save (⏎), Don't Save (⌘D), Cancel (⎋ and Space), as in macOS programs. Else a save cannot help, and question Q2
/// or Q3 tells why: Cancel (⏎ and ⎋), and the button that loses the changes. `ending` is `None` for tabs.
fn ask(
    save: bool,
    ending: Option<Ending>,
    shown: &Shown,
    window: &mut Window,
    cx: &mut App,
) -> oneshot::Receiver<usize> {
    let names: Vec<_> = (shown.iter())
        .map(|(file, reason, _)| (file.read(cx).name(), reason.clone()))
        .collect();
    // Not `PromptButton::cancel`, on purpose: GPUI gives the first focus, and so Space, to the last button that is not
    // of the Cancel kind, and `From<&str>` makes "Cancel" of that kind. As a usual button, Cancel gets the focus, and
    // Space cannot lose text. macOS itself gives ⎋ to a button with the title "Cancel" and ⌘D to "Don't Save".
    let save_buttons = |save: &str| {
        vec![
            PromptButton::new(save),
            PromptButton::new("Don't Save"),
            PromptButton::new("Cancel"),
        ]
    };
    let (message, detail, buttons) = match (save, &names[..]) {
        (true, [(name, _)]) => (
            format!("Do you want to save the changes you made to “{name}”?"),
            LOST.to_owned(),
            save_buttons("Save"),
        ),
        (true, _) => (
            format!(
                "Do you want to save the changes you made to {}?",
                files(names.len())
            ),
            format!("{}\n\n{LOST}", list(&names)),
            save_buttons("Save All"),
        ),
        // Here Cancel comes first, so the trick above does not help: Space chooses the button that loses the changes.
        (false, [(name, reason)]) if ending.is_none() => (
            format!("Close “{name}” and lose your changes?"),
            q2_detail(reason),
            vec!["Cancel".into(), PromptButton::new("Close and Lose Changes")],
        ),
        (false, _) => {
            let (message, button) = q3(ending, names.len());
            (
                message,
                list(&names),
                vec!["Cancel".into(), PromptButton::new(button)],
            )
        }
    };
    window.prompt(PromptLevel::Warning, &message, Some(&detail), &buttons, cx)
}

/// The second line of the save question.
const LOST: &str = "If you don't save, your changes are lost.";

fn files(count: usize) -> String {
    match count {
        1 => "1 file".to_owned(),
        count => format!("{count} files"),
    }
}

/// Case 11: ⌘Q closes the windows one after another, as ⌘⇧W does, with the words of a quit. The first Cancel stops
/// the quit; the windows that closed before it stay closed.
pub fn quit(cx: &mut App) {
    if cx.has_global::<Quitting>() {
        return;
    }
    cx.set_global(Quitting);
    let windows = cx.windows();
    cx.spawn(async move |cx| {
        for window in windows {
            let close = window.update(cx, |root, window, cx| {
                let workspace = root
                    .downcast::<base::Root>()
                    .ok()?
                    .read(cx)
                    .view()
                    .clone()
                    .downcast::<Workspace>()
                    .ok()?;
                workspace.update(cx, |workspace, cx| {
                    close_window(workspace, Ending::Quit, window, cx);
                    workspace.closing.clone()
                })
            });
            if let Ok(Some(close)) = close
                && !close.await
            {
                break;
            }
        }
        cx.update(|cx| cx.remove_global::<Quitting>());
    })
    .detach();
}

/// A quit runs. A second ⌘Q does nothing.
struct Quitting;

impl Global for Quitting {}

/// The second line of Q2.
fn q2_detail(reason: &Reason) -> String {
    match reason {
        Reason::Conflict => "The file changed on disk after you started to edit it.".into(),
        Reason::Deleted => "The file was deleted on disk.".into(),
        Reason::ReadOnly => "The file is read-only.".into(),
        Reason::Unreadable(reason) => format!("Verstack cannot read the file on disk: {reason}."),
        Reason::CannotSave(reason) => format!("Verstack cannot save it: {reason}."),
        // A save can help, so the save question asks instead.
        Reason::Modified => "The file has unsaved changes.".into(),
    }
}

fn q3(ending: Option<Ending>, count: usize) -> (String, &'static str) {
    let files = files(count);
    match ending {
        None => (
            format!("Close the tabs and lose changes in {files}?"),
            "Close and Lose Changes",
        ),
        Some(Ending::Window) => (
            format!("Close the window and lose changes in {files}?"),
            "Close and Lose Changes",
        ),
        Some(Ending::Quit) => (
            format!("Quit Verstack and lose changes in {files}?"),
            "Quit and Lose Changes",
        ),
    }
}

/// One line for each file, at most 10. A file that a save can help has only its name.
fn list(files: &[(String, Reason)]) -> String {
    const SHOWN: usize = 10;
    let mut lines: Vec<String> = files
        .iter()
        .take(SHOWN)
        .map(|(name, reason)| {
            let reason = match reason {
                Reason::Conflict => "changed on disk".to_owned(),
                Reason::Deleted => "deleted on disk".to_owned(),
                Reason::ReadOnly => "read-only".to_owned(),
                Reason::Unreadable(reason) => format!("cannot read, {reason}"),
                Reason::CannotSave(reason) => format!("cannot save, {reason}"),
                Reason::Modified => return name.clone(),
            };
            format!("{name}: {reason}")
        })
        .collect();
    if files.len() > SHOWN {
        lines.push(format!("and {} more", files.len() - SHOWN));
    }
    lines.join("\n")
}
