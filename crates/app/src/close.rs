//! The close of a tab, of a window and of Verstack, with questions Q2 and Q3: section 5.4, cases 9 to 11, of
//! `docs/specs/window.md`. Each path closes only documents without unsaved changes, and asks about the others
//! (rule 10). It asks the document after its save, not a list of cases. The close of a tab closes its document
//! only if no other view of the document stays (section 4).
//!
//! The rule of each path (rule 13): the check "no unsaved changes" and the act that closes are in one update, with
//! no await between them. Between two updates the person can type, an open can give the file again, a file can
//! open, and another view can close. The count of the other views is a part of the check. A question shows in the
//! update of its check, from the same state that the answer is compared with later.
//!
//! A window shows one native question at a time, and the others wait for their turn in [`Questions`]. A path
//! saves again when its turn comes, because the state can change while it waits. An answer fits only the state
//! that its question showed (rule 11): if the state changed before the answer, the path saves and asks again.

use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use futures::{FutureExt as _, channel::oneshot};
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
/// from an old frame that is no longer in the window is skipped.
pub fn close_tabs(
    workspace: &mut Workspace,
    tabs: Vec<Entity<Tab>>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    for tab in tabs {
        if workspace.has_tab(&tab) {
            close_tab(workspace, tab, window, cx);
        }
    }
}

/// The next step of a close, decided in the update of its check.
enum Step<S> {
    Closed,
    /// An open of the file stopped the close, or the person chose Cancel.
    Keep,
    /// Nothing blocks the save; the person typed during it.
    SaveAgain,
    /// A question is necessary: wait for the turn, then save again.
    Turn,
    Ask(S, oneshot::Receiver<usize>),
}

/// Case 9. If another view of the document stays, removes the tab at once. Else saves the document, then removes
/// the tab, or asks Q2 if the document still has unsaved changes. An open that shows the tab again keeps it.
fn close_tab(
    workspace: &mut Workspace,
    tab: Entity<Tab>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    if tab.read(cx).closing {
        return;
    }
    let Some(file) = tab.read(cx).file().cloned() else {
        // Message B4 has no document.
        workspace.remove_tab(&tab, window, cx);
        return;
    };
    if workspace.has_other_view(&tab, cx) {
        workspace.remove_tab(&tab, window, cx);
        return;
    }
    tab.update(cx, |tab, _| tab.closing = true);
    let documents = workspace.documents.clone();
    let questions = workspace.questions.clone();
    let mut save = documents.update(cx, |documents, cx| documents.close(&file, cx));
    cx.spawn_in(window, async move |this, cx| -> Option<()> {
        let mut turn = None;
        loop {
            save.await;
            let step = this
                .update_in(cx, |this, window, cx| {
                    if let Some(step) = view_step(this, &tab, window, cx) {
                        return step;
                    }
                    match documents.update(cx, |documents, cx| documents.finish_close(&file, cx)) {
                        Ok(true) => {
                            this.remove_views(&file, window, cx);
                            Step::Closed
                        }
                        Ok(false) => Step::Keep,
                        Err(Reason::ChangedDuringSave) => Step::SaveAgain,
                        Err(_) if turn.is_none() => Step::Turn,
                        Err(reason) => {
                            let name = file.read(cx).name();
                            let answer = window.prompt(
                                PromptLevel::Warning,
                                &format!("Close “{name}” and lose your changes?"),
                                Some(&q2_detail(&reason)),
                                &["Cancel", "Close and Lose Changes"],
                                cx,
                            );
                            Step::Ask((reason, now(&file, cx)), answer)
                        }
                    }
                })
                .ok()?;
            match step {
                Step::Closed => return None,
                Step::Keep => return keep(&tab, cx),
                Step::SaveAgain => {}
                Step::Turn => turn = Some(questions.turn().await),
                Step::Ask(shown, answer) => {
                    if answer.await != Ok(1) {
                        return keep(&tab, cx);
                    }
                    let step: Step<()> = this
                        .update_in(cx, |this, window, cx| {
                            if let Some(step) = view_step(this, &tab, window, cx) {
                                return step;
                            }
                            let state = file.read(cx).unsaved(cx);
                            if state.map(|reason| (reason, now(&file, cx))) != Some(shown) {
                                return Step::SaveAgain;
                            }
                            if !documents.update(cx, |documents, cx| documents.discard(&file, cx)) {
                                return Step::Keep;
                            }
                            this.remove_views(&file, window, cx);
                            Step::Closed
                        })
                        .ok()?;
                    match step {
                        Step::Closed => return None,
                        Step::SaveAgain => {}
                        _ => return keep(&tab, cx),
                    }
                }
            }
            save = documents.update(cx, |documents, cx| {
                documents.save(std::slice::from_ref(&file), cx)
            });
        }
    })
    .detach();
}

/// The step that the views alone decide, before the document is asked: the tab is gone with its document, an open
/// showed it again, or another view stays and the tab goes without its document. `None`: the close goes on.
fn view_step<S>(
    workspace: &mut Workspace,
    tab: &Entity<Tab>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<Step<S>> {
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

/// Ends a close that keeps the tab.
fn keep(tab: &Entity<Tab>, cx: &mut AsyncWindowContext) -> Option<()> {
    tab.update(cx, |tab, _| tab.closing = false);
    None
}

/// What the person ends. It gives the words of Q3.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Window,
    Quit,
}

/// Case 10: ⌘⇧W and the close button of the window. Saves all documents, then closes the window, or asks Q3 if
/// documents still have unsaved changes. `workspace.closing` then tells whether the window closed. A second request
/// while one runs does nothing.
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
    loop {
        // Documents::save also waits for the saves that run.
        documents
            .update(cx, |documents, cx| documents.save_all(cx))
            .await;
        let step = this
            .update_in(cx, |this, window, cx| {
                let shown = state(documents, cx);
                if shown.is_empty() {
                    this.remove_window(ending, window, cx);
                    return Step::Closed;
                }
                if shown
                    .iter()
                    .any(|(_, reason, _)| *reason == Reason::ChangedDuringSave)
                {
                    return Step::SaveAgain;
                }
                window.activate_window();
                let names: Vec<_> = shown
                    .iter()
                    .map(|(file, reason, _)| (file.read(cx).name(), reason.clone()))
                    .collect();
                let (message, button) = q3(ending, shown.len());
                let answer = window.prompt(
                    PromptLevel::Warning,
                    &message,
                    Some(&q3_detail(&names)),
                    &["Cancel", button],
                    cx,
                );
                Step::Ask(shown, answer)
            })
            .ok()?;
        let (shown, answer) = match step {
            Step::Closed => return Some(true),
            Step::Ask(shown, answer) => (shown, answer),
            _ => continue,
        };
        let answer = answer.await;
        let closed = this
            .update_in(cx, |this, window, cx| {
                if answer != Ok(1) {
                    // ⎋: the tab of the first file becomes active.
                    this.activate_file(&shown[0].0, window, cx);
                    return Some(false);
                }
                if state(documents, cx) != shown {
                    return None;
                }
                this.remove_window(ending, window, cx);
                Some(true)
            })
            .ok()?;
        if let Some(closed) = closed {
            return Some(closed);
        }
    }
}

/// The documents with unsaved changes, with their reasons and versions: what a question shows.
fn state(documents: &Entity<Documents>, cx: &App) -> Vec<(Entity<OpenFile>, Reason, Version)> {
    documents
        .read(cx)
        .files()
        .iter()
        .filter_map(|file| {
            let reason = file.read(cx).unsaved(cx)?;
            Some((file.clone(), reason, now(file, cx)))
        })
        .collect()
}

fn now(file: &Entity<OpenFile>, cx: &App) -> Version {
    file.read(cx).buffer().read(cx).document().version()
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
        // The paths save again instead of asking.
        Reason::ChangedDuringSave => "You typed during the save.".into(),
    }
}

fn q3(ending: Ending, files: usize) -> (String, &'static str) {
    let files = match files {
        1 => "1 file".to_owned(),
        files => format!("{files} files"),
    };
    match ending {
        Ending::Window => (
            format!("Close the window and lose changes in {files}?"),
            "Close and Lose Changes",
        ),
        Ending::Quit => (
            format!("Quit Verstack and lose changes in {files}?"),
            "Quit and Lose Changes",
        ),
    }
}

/// One line for each file, at most 10.
fn q3_detail(files: &[(String, Reason)]) -> String {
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
                Reason::ChangedDuringSave => "typed during the save".to_owned(),
            };
            format!("{name}: {reason}")
        })
        .collect();
    if files.len() > SHOWN {
        lines.push(format!("and {} more", files.len() - SHOWN));
    }
    lines.join("\n")
}
