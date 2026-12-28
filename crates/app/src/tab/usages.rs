//! The usages of the name at the caret in the file: section 6 of `docs/specs/navigation.md`. The view says when its
//! caret rests. The tab asks the language service and gives the ranges to the view.

use gpui_kit::*;
use verstack_editor::{AskUsages, Usage};
use verstack_language::{Access, Answer, Unavailable};
use verstack_text::Version;

use super::{Content, Tab};

/// The hint of ⇧⌘F7 and ⌘F7 when the server finds nothing at the caret, as for ⌘B.
const NO_SYMBOL: &str = "No symbol here.";

/// The question of the usages at the caret on its way. A drop cancels it.
pub(super) struct Highlighting {
    offset: usize,
    version: Version,
    /// Highlight Usages in File ⇧⌘F7 or Find Usages in File ⌘F7: the ranges stay until ⎋ or an edit.
    keep: bool,
    /// Find Usages in File also selects the first range.
    select_first: bool,
    /// The question went again after an empty answer of a server that was ready, or that became ready.
    retried: bool,
    _answer: Task<()>,
    /// While the server loads: the question goes again when the server is ready.
    _ready: Option<Subscription>,
}

impl Tab {
    /// The caret of the view rested. Only the view with the focus asks.
    pub(super) fn caret_rested(
        &mut self,
        ask: AskUsages,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if (self.editor()).is_some_and(|editor| editor.read(cx).focus_handle(cx).is_focused(window))
        {
            self.ask_usages(ask.offset, ask.version, false, false, window, cx);
        }
    }

    /// ⇧⌘F7, and ⌘F7 with `select_first`, at the primary caret.
    pub(super) fn highlight_usages(
        &mut self,
        select_first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let (Some(offset), Some(version)) = (self.caret(cx), self.version(cx)) {
            self.ask_usages(offset, version, true, select_first, window, cx);
        }
    }

    fn ask_usages(
        &mut self,
        offset: usize,
        version: Version,
        keep: bool,
        select_first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.highlighting = None;
        let Content::File { file, .. } = &self.content else {
            return;
        };
        let file = file.read(cx);
        let snapshot = file.buffer().read(cx).snapshot();
        let Some(service) = file.service().filter(|_| snapshot.version() == version) else {
            return;
        };
        let ask = service.highlight_usages(file.real(), &snapshot, offset);
        let answer = cx.spawn_in(window, async move |this, cx| {
            let answer = ask.await.map(|answer| Answer {
                value: (answer.value.into_iter())
                    .map(|(range, access)| Usage {
                        range,
                        write: access == Access::Write,
                    })
                    .collect(),
                version: answer.version,
                complete: answer.complete,
            });
            this.update_in(cx, |this, window, cx| {
                this.usages_answer(offset, version, answer, window, cx)
            })
            .ok();
        });
        self.highlighting = Some(Highlighting {
            offset,
            version,
            keep,
            select_first,
            retried: false,
            _answer: answer,
            _ready: None,
        });
    }

    fn usages_answer(
        &mut self,
        offset: usize,
        version: Version,
        answer: Result<Answer<Vec<Usage>>, Unavailable>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(asked) = (self.highlighting.as_ref())
            .filter(|asked| asked.offset == offset && asked.version == version)
        else {
            return;
        };
        let (keep, select_first) = (asked.keep, asked.select_first);
        let answer = match answer {
            Ok(answer) if answer.complete || !answer.value.is_empty() => answer,
            Ok(_) | Err(Unavailable::NotReady) => return self.wait_usages(window, cx),
            // After an edit the caret rests again and asks for the new text. Only ⇧⌘F7 and ⌘F7 say why nothing
            // shows, as ⌘B does.
            Err(reason) => {
                self.highlighting = None;
                if keep {
                    let text = match reason {
                        Unavailable::Outdated => "The code changed. Try again.".to_owned(),
                        Unavailable::Stopped => self.not_running(cx),
                        Unavailable::Failed(reason) => {
                            format!("rust-analyzer could not answer: {reason}")
                        }
                        Unavailable::NotReady | Unavailable::NotSupported => NO_SYMBOL.to_owned(),
                    };
                    self.show_note(offset, None, text, cx);
                }
                return;
            }
        };
        self.highlighting = None;
        let list = answer.value;
        let empty = list.is_empty();
        let Some(editor) = self.editor() else {
            return;
        };
        editor.update(cx, |editor, cx| {
            if keep {
                editor.keep_usages(offset, answer.version, list, select_first, cx)
            } else {
                editor.show_usages(offset, answer.version, list, cx)
            }
        });
        if keep && empty {
            self.show_note(offset, None, NO_SYMBOL.into(), cx);
        }
    }

    /// An empty answer while the server loads: the question goes again when the server is ready. If the server is
    /// ready already, it goes again once.
    fn wait_usages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.server_ready(cx) {
            let retried = self
                .highlighting
                .as_ref()
                .is_some_and(|asked| asked.retried);
            if retried {
                let asked = self.highlighting.take();
                if let Some(asked) = asked.filter(|asked| asked.keep) {
                    self.show_note(asked.offset, None, NO_SYMBOL.into(), cx);
                }
            } else {
                self.usages_again(window, cx);
            }
            return;
        }
        let services = (self.workspace.as_ref().and_then(WeakEntity::upgrade))
            .and_then(|workspace| workspace.read(cx).services().cloned());
        let ready = services.map(|services| {
            cx.observe_in(&services, window, |this, _, window, cx| {
                if this.highlighting.is_some() && this.server_ready(cx) {
                    this.usages_again(window, cx);
                }
            })
        });
        if let Some(asked) = &mut self.highlighting {
            asked._ready = ready;
        }
    }

    fn usages_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asked) = &self.highlighting else {
            return;
        };
        let (offset, version) = (asked.offset, asked.version);
        let (keep, select_first) = (asked.keep, asked.select_first);
        self.ask_usages(offset, version, keep, select_first, window, cx);
        if let Some(asked) = &mut self.highlighting {
            asked.retried = true;
        }
    }
}
