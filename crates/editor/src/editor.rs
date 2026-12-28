//! One view of a buffer: carets, scroll, focus, keys and mouse.

use std::{ops::Range, rc::Rc, time::Duration};

use gpui_kit::{
    App, AppContext as _, Bounds, ClipboardItem, Context, Entity, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, InteractiveElement as _, IntoElement, Modifiers, MouseDownEvent,
    ParentElement as _, Pixels, Point, Render, ScrollEvent, Styled as _, Subscription, Task,
    UTF16Selection, Window, div, px, size,
};
use verstack_language::At;
use verstack_syntax::plain_selection_steps;
use verstack_text::{Edit, Selection, Selections, Side, Snapshot, StepId, Version};

mod find;
mod hover;
pub(crate) mod usages;

pub use find::{CloseFind, FindState, Notice, Seed};
pub use hover::Hover;
pub use usages::{AskUsages, Usage};

use crate::{
    KEY_CONTEXT,
    actions::*,
    buffer::{Buffer, Change},
    clipboard::{self, Clip},
    columns::{Columns, cluster_start},
    commands::{self, EditKind, Grouping, Replacement, Transaction},
    comment,
    element::{EditorElement, Frame, LineShape, MinimapFrame, Paint},
    indent, lines,
    motion::{ExtendChain, Motion, follow_changes, move_carets, primary_index},
    pairs::{self, Remembered},
    problems::{self, StripeKey, StripeMark},
    scroll::Scroll,
    style::EditorStyle,
    tags,
};

const BLINK: Duration = Duration::from_millis(500);

/// ⌘Z would undo the reload from disk with this step. The view does not undo it: the owner of the view asks the
/// person, and after a yes calls [`Editor::undo_reload`] with the step.
pub struct AskUndoReload(pub StepId);

impl EventEmitter<AskUndoReload> for Editor {}

pub struct Editor {
    pub(crate) buffer: Entity<Buffer>,
    pub(crate) style: EditorStyle,
    pub(crate) focus: FocusHandle,
    pub(crate) selections: Selections,
    /// The version of the text that the selections and the scroll belong to.
    version: Version,
    grouping: Grouping,
    extended: ExtendChain,
    /// The pairs of brackets and quotes that this view inserted, for type over.
    pairs: Remembered,
    pub(crate) scroll: Scroll,
    /// Scroll to the primary caret in the next frame.
    pub(crate) autoscroll: bool,
    /// With `autoscroll`: if the primary caret is not visible, scroll its line to the middle.
    pub(crate) center: bool,
    /// With `autoscroll`: the line of the primary caret goes this far below the top edge.
    pub(crate) height: Option<Pixels>,
    /// The search of the find bar, while the bar is open.
    find: Option<find::Session>,
    /// The occurrences that ⌃G added.
    chain: Option<find::Chain>,
    /// A search that selects when it ends: ⌃G, ⌘⌃G, ⌘G with the bar closed.
    pick: Option<find::Job>,
    mouse: Option<MouseSelection>,
    scrollbar_drag: Option<Pixels>,
    /// A drag in the minimap: the pointer below the top of the box, in points.
    minimap_drag: Option<f64>,
    /// The pointer is over the minimap: the box shows.
    pub(crate) minimap_hover: bool,
    /// The width of the minimap in the last frame: 0 if it is hidden.
    pub(crate) minimap_width: Pixels,
    /// A press on a mark of the error stripe: where, and the start of its problem. A release at the same place is a
    /// click on the mark.
    mark_press: Option<(Point<Pixels>, usize)>,
    /// What the mouse is over, and the wait until it rests there.
    hover: Option<hover::Target>,
    rest: Task<()>,
    /// The underlined name under the mouse while ⌘ is held, and the character and keys of the last
    /// [`Hover::Link`].
    pub(crate) link: Option<hover::Link>,
    link_at: Option<(usize, Modifiers)>,
    /// F2 or ⇧F2 went to this problem, in this version of the text. The owner learns it after the frame that scrolls
    /// to it, if the text is still the same.
    pub(crate) visited: Option<(usize, Version)>,
    /// The geometry of the last frame.
    pub(crate) frame: Option<Rc<Frame>>,
    /// The marks of the error stripe, and what they are for.
    pub(crate) stripe: Option<(StripeKey, Rc<[StripeMark]>)>,
    /// The usages of the name at the caret.
    pub(crate) usages: Option<usages::Usages>,
    /// The count of usage lists, for their numbers.
    usage_lists: u64,
    /// Their marks on the scrollbar, and what they are for: the number of the list in place of the set of problems.
    pub(crate) usage_stripe: Option<(StripeKey, Rc<[usages::UsageMark]>)>,
    /// In the last frame: the primary caret if it was alone, the version, and the focus.
    caret_place: Option<(Option<usize>, Version, bool)>,
    /// The wait for a rest of the caret.
    usage_rest: Task<()>,
    pub(crate) caret_visible: bool,
    /// The window position of the primary caret that the input method knows, while a composition runs.
    pub(crate) ime_position: Option<Point<Pixels>>,
    blink_epoch: usize,
    blink: Task<()>,
    _subscriptions: Vec<Subscription>,
}

/// A selection that the mouse makes: by characters, words or lines from the place of the press.
#[derive(Clone, Debug)]
struct MouseSelection {
    unit: Unit,
    /// The unit at the press.
    origin: Range<usize>,
    /// The button is down.
    active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Character,
    Word,
    Line,
}

impl Editor {
    pub fn new(
        buffer: Entity<Buffer>,
        style: EditorStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        usages::add_view(&focus, cx);
        let view = cx.entity_id();
        let subscriptions = vec![
            // A closed view leaves no composition that would hold the checks of the file.
            cx.on_release(move |this, cx| {
                this.buffer.update(cx, |buffer, cx| {
                    if buffer.marked_by(view).is_some() {
                        buffer.commit_composition(cx);
                    }
                    buffer.drop_minimap(view);
                })
            }),
            cx.observe(&buffer, |this, _, cx| {
                this.sync(cx);
                cx.notify();
            }),
            cx.on_focus(&focus, window, |this, _, cx| this.restart_blink(cx)),
            cx.on_blur(&focus, window, |this, _, cx| {
                this.commit_composition(cx);
                this.blink = Task::ready(());
                this.close_popups(cx);
                cx.notify();
            }),
        ];
        let version = buffer.read(cx).document().version();
        Self {
            buffer,
            style,
            focus,
            selections: Selections::new(vec![caret(0)], 0),
            version,
            grouping: Grouping::default(),
            extended: ExtendChain::default(),
            pairs: Remembered::default(),
            scroll: Scroll::default(),
            autoscroll: false,
            center: false,
            height: None,
            find: None,
            chain: None,
            pick: None,
            mouse: None,
            scrollbar_drag: None,
            minimap_drag: None,
            minimap_hover: false,
            minimap_width: px(0.),
            mark_press: None,
            hover: None,
            rest: Task::ready(()),
            link: None,
            link_at: None,
            visited: None,
            frame: None,
            stripe: None,
            usages: None,
            usage_lists: 0,
            usage_stripe: None,
            caret_place: None,
            usage_rest: Task::ready(()),
            caret_visible: true,
            ime_position: None,
            blink_epoch: 0,
            blink: Task::ready(()),
            _subscriptions: subscriptions,
        }
    }

    /// A second view of the same buffer, for Split Right: the same style, carets, selections and scroll. A
    /// composition stays with this view. The new view has its own history of Extend Selection and its own undo
    /// grouping.
    pub fn split(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Editor> {
        // The carets and the scroll must belong to the text of now, which the new view starts from.
        self.sync(cx);
        let (buffer, style) = (self.buffer.clone(), self.style.clone());
        let (selections, scroll) = (self.selections.clone(), self.scroll);
        cx.new(|cx| {
            let mut view = Editor::new(buffer, style, window, cx);
            view.selections = selections;
            view.scroll = scroll;
            view
        })
    }

    pub fn set_style(&mut self, style: EditorStyle, cx: &mut Context<Self>) {
        self.style = style;
        cx.notify();
    }

    /// The width of the minimap in the last frame, 0 if the view has none: the owner puts its signs left of it.
    /// When it changes, the view draws one more frame.
    pub fn minimap_width(&self) -> Pixels {
        self.minimap_width
    }

    /// Moves the carets and the scroll through the changes that another view made since the version that this
    /// view knows. A frame or a command can come before the notification of the buffer, so each of them calls it
    /// first.
    pub(crate) fn sync(&mut self, cx: &App) {
        let document = self.buffer.read(cx).document();
        if document.version() == self.version {
            return;
        }
        let snapshot = document.snapshot();
        let patches = document.patches_since(self.version);
        self.selections = follow_changes(&self.selections, patches.as_deref(), &snapshot);
        self.scroll
            .move_through(patches.as_deref().unwrap_or_default(), &snapshot);
        self.version = snapshot.version();
        self.grouping.end();
        self.pairs.clear();
        self.mouse = None;
        self.follow_find(cx);
    }

    fn snapshot(&self, cx: &App) -> Snapshot {
        self.buffer.read(cx).snapshot()
    }

    /// The marked text, if this view composes.
    pub(crate) fn marked(&self, cx: &Context<Self>) -> Option<Range<usize>> {
        self.buffer.read(cx).marked_by(cx.entity_id())
    }

    /// Ends the composition of this view where it is, before a command, a click or a change of focus.
    fn commit_composition(&mut self, cx: &mut Context<Self>) {
        if self.marked(cx).is_some() {
            self.buffer
                .update(cx, |buffer, cx| buffer.commit_composition(cx));
        }
    }

    /// Sets new selections after a command that is not an edit.
    fn select(&mut self, selections: Selections, cx: &mut Context<Self>) {
        self.close_popups(cx);
        self.selections = selections;
        self.pairs.keep_around(&self.selections);
        self.grouping.end();
        self.mouse = None;
        self.autoscroll = true;
        self.center = false;
        self.height = None;
        self.restart_blink(cx);
        cx.notify();
    }

    fn restart_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_visible = true;
        self.blink_epoch += 1;
        let epoch = self.blink_epoch;
        self.blink = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let blinks = this.update(cx, |this, cx| {
                    if this.blink_epoch != epoch {
                        return false;
                    }
                    this.caret_visible = !this.caret_visible;
                    cx.notify();
                    true
                });
                if !matches!(blinks, Ok(true)) {
                    break;
                }
            }
        });
        cx.notify();
    }

    fn motion(&mut self, motion: Motion, select: bool, cx: &mut Context<Self>) {
        let buffer = self.buffer.read(cx);
        let selections = move_carets(
            &buffer.snapshot(),
            buffer.columns(),
            &self.selections,
            motion,
            select,
        );
        self.select(selections, cx);
    }

    fn page(&mut self, down: bool, select: bool, cx: &mut Context<Self>) {
        let Some(frame) = self.frame.clone() else {
            return;
        };
        let rows = ((frame.text_bounds.size.height / frame.line_height).floor() as isize).max(1);
        let lines = if down { rows } else { -rows };
        let snapshot = self.snapshot(cx);
        let height = f32::from(frame.line_height);
        let y = self.scroll.y(&snapshot, height) + lines as f64 * height as f64;
        self.scroll.set_y(
            y,
            &snapshot,
            height,
            f32::from(frame.text_bounds.size.height),
        );
        self.motion(Motion::Lines(lines), select, cx);
    }

    /// Next or Previous Highlighted Error.
    fn next_problem(&mut self, forward: bool, cx: &mut Context<Self>) {
        let caret = self.selections.primary().caret;
        if let Some(offset) = problems::next_stop(self.buffer.read(cx).problems(), caret, forward) {
            self.go_to_problem(offset, cx);
            self.visited = Some((offset, self.buffer.read(cx).document().version()));
        }
    }

    /// One caret at the start of a problem, without a selection. The line comes to the middle if it is not visible.
    fn go_to_problem(&mut self, offset: usize, cx: &mut Context<Self>) {
        let caret = Selection {
            tail: offset,
            caret: offset,
            goal: None,
        };
        self.select(Selections::new(vec![caret], 0), cx);
        self.center = true;
    }

    /// One caret at a place, as [`Buffer::offset_of`] finds it. Its line goes `height` below the top edge, or to the
    /// middle if it is not visible.
    pub fn go_to_place(&mut self, at: &At, height: Option<Pixels>, cx: &mut Context<Self>) {
        self.sync(cx);
        let offset = self.buffer.read(cx).offset_of(at);
        self.go_to_problem(offset, cx);
        self.height = height;
    }

    /// How far the line of the primary caret is below the top edge, in the last frame. The history of
    /// `docs/specs/navigation.md` keeps it.
    pub fn caret_height(&mut self, cx: &App) -> Option<Pixels> {
        let line = self.snapshot(cx).point(self.caret(cx)).line;
        let frame = self.frame.as_ref()?;
        Some(frame.line_top(line) - frame.text_bounds.top())
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        let len = self.snapshot(cx).len();
        let all = Selection {
            tail: 0,
            caret: len,
            goal: None,
        };
        self.select(Selections::new(vec![all], 0), cx);
    }

    fn escape(&mut self, cx: &mut Context<Self>) {
        if self.escape_usages(cx) || self.escape_find(cx) {
            return;
        }
        let primary = *self.selections.primary();
        let kept = if self.selections.all().len() > 1 {
            primary
        } else {
            caret(primary.caret)
        };
        self.select(Selections::new(vec![kept], 0), cx);
    }

    fn extend_selection(&mut self, cx: &mut Context<Self>) {
        let list = self
            .selections
            .all()
            .iter()
            .map(|selection| match self.steps(range(selection), cx).first() {
                Some(next) => Selection {
                    tail: next.start,
                    caret: next.end,
                    goal: None,
                },
                None => *selection,
            })
            .collect();
        let extended = Selections::new(list, primary_index(&self.selections));
        // Nothing can grow: a step that changes nothing would make one Shrink Selection do nothing.
        if same_ends(&extended, &self.selections) {
            return;
        }
        let version = self.buffer.read(cx).document().version();
        self.extended
            .push(version, self.selections.clone(), extended.clone());
        self.select(extended, cx);
    }

    fn shrink_selection(&mut self, cx: &mut Context<Self>) {
        let version = self.buffer.read(cx).document().version();
        if let Some(previous) = self.extended.pop(version, &self.selections) {
            self.select(previous, cx);
            return;
        }
        // The selection did not come from Extend Selection: take the largest step from the caret inside it.
        let list = self
            .selections
            .all()
            .iter()
            .map(|selection| {
                let outer = range(selection);
                let caret = selection.caret;
                self.steps(caret..caret, cx)
                    .into_iter()
                    .rev()
                    .find(|step| {
                        outer.start <= step.start && step.end <= outer.end && *step != outer
                    })
                    .map_or(self::caret(caret), |step| Selection {
                        tail: step.start,
                        caret: step.end,
                        goal: None,
                    })
            })
            .collect();
        self.select(Selections::new(list, primary_index(&self.selections)), cx);
    }

    /// The Extend Selection steps around `range`, from the syntax if it is for the current text.
    fn steps(&self, range: Range<usize>, cx: &App) -> Vec<Range<usize>> {
        let buffer = self.buffer.read(cx);
        let snapshot = buffer.snapshot();
        match buffer.syntax() {
            Some(syntax) if syntax.version() == snapshot.version() => syntax.selection_steps(range),
            _ => plain_selection_steps(&snapshot, range),
        }
    }

    /// Applies one edit command at all carets. `false` if the view refuses edits.
    fn transact(
        &mut self,
        kind: EditKind,
        transaction: Transaction,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.buffer.read(cx).is_read_only() {
            return false;
        }
        self.close_popups(cx);
        self.pairs.edit(&transaction.edits);
        let step = self.grouping.step(kind);
        let before = self.selections.clone();
        let changed = self.buffer.update(cx, |buffer, cx| {
            buffer.change(
                Change::Edit {
                    edits: transaction.edits,
                    step,
                    before: &before,
                    after: &transaction.after,
                },
                cx,
            )
        });
        self.selections = transaction.after;
        self.pairs.keep_around(&self.selections);
        if let Some(changed) = changed {
            let snapshot = self.snapshot(cx);
            self.scroll.move_through(&changed.patches, &snapshot);
            self.version = snapshot.version();
            self.follow_find(cx);
        }
        self.mouse = None;
        self.autoscroll = true;
        self.center = false;
        self.height = None;
        self.restart_blink(cx);
        true
    }

    /// Text from the platform: a typed key, the end of a composition, an accent or an emoji.
    fn type_text(&mut self, range: Option<Range<usize>>, text: &str, cx: &mut Context<Self>) {
        let marked = self.marked(cx);
        self.commit_composition(cx);
        let primary = self::range(self.selections.primary());
        // The text takes the place of the marked text, and the other carets type it too.
        let composed = marked.filter(|marked| range.as_ref().is_none_or(|range| range == marked));
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && (composed.is_some() || range.as_ref().is_none_or(|range| *range == primary))
        {
            let buffer = self.buffer.read(cx);
            let (snapshot, code) = (buffer.snapshot(), buffer.code());
            let typed = tags::type_char(
                &snapshot,
                code,
                &self.pairs,
                &self.selections,
                c,
                composed.is_some(),
            )
            .or_else(|| {
                pairs::type_char(
                    &snapshot,
                    code,
                    &self.pairs,
                    &self.selections,
                    c,
                    composed.clone(),
                )
            });
            if let Some(typed) = typed {
                if self.transact(typed.kind, typed.transaction, cx) {
                    self.pairs.add(typed.pairs);
                    self.pairs.add_runs(typed.runs);
                }
                return;
            }
        }
        let transaction = match (range, composed) {
            (_, Some(marked)) => {
                let primary = primary_index(&self.selections);
                let mut index = 0;
                commands::replace(&self.selections, |selection| {
                    let range = if index == primary {
                        marked.clone()
                    } else {
                        self::range(selection)
                    };
                    index += 1;
                    Replacement::new(range, text)
                })
            }
            // An input method replaces exactly this range, at the primary caret only.
            (Some(range), _) if range != primary => {
                let end = range.start + text.len();
                Transaction {
                    edits: vec![Edit {
                        range,
                        text: text.to_owned(),
                    }],
                    after: Selections::new(vec![caret(end)], 0),
                }
            }
            _ => commands::insert(&self.selections, text),
        };
        self.transact(EditKind::Typing, transaction, cx);
    }

    /// One stage of a composition: `text` becomes the marked text, in place of `range`, else of the marked text,
    /// else of the primary selection. `selected` is the range in `text` that the primary selection gets. The other
    /// carets wait for the commit.
    fn mark_text(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Range<usize>,
        cx: &mut Context<Self>,
    ) {
        let buffer = self.buffer.read(cx);
        if buffer.is_read_only() {
            return;
        }
        // A composition in a document without unsaved changes is a step of its own. Then a cancel leaves no change
        // that the document would count as unsaved.
        if self.marked(cx).is_none() && !buffer.is_modified() {
            self.grouping.end();
        }
        let target = range
            .or(self.marked(cx))
            .unwrap_or_else(|| self::range(self.selections.primary()));
        let start = target.start;
        // Other carets are outside the replaced range.
        let moved = |offset: usize| {
            if offset >= target.end {
                offset - target.len() + text.len()
            } else {
                offset.min(start)
            }
        };
        let primary = primary_index(&self.selections);
        let list = self
            .selections
            .all()
            .iter()
            .enumerate()
            .map(|(index, selection)| {
                if index == primary {
                    Selection {
                        tail: start + selected.start,
                        caret: start + selected.end,
                        goal: None,
                    }
                } else {
                    Selection {
                        tail: moved(selection.tail),
                        caret: moved(selection.caret),
                        goal: selection.goal,
                    }
                }
            })
            .collect();
        let edits = vec![Edit {
            range: target,
            text: text.to_owned(),
        }];
        let after = Selections::new(list, primary);
        self.transact(EditKind::Typing, Transaction { edits, after }, cx);
        // A composition of another view stays as typed text.
        let marked = (!text.is_empty()).then(|| (cx.entity_id(), start..start + text.len()));
        self.buffer
            .update(cx, |buffer, cx| buffer.set_marked(marked, cx));
    }

    fn enter(&mut self, cx: &mut Context<Self>) {
        let buffer = self.buffer.read(cx);
        let transaction = indent::enter(&buffer.snapshot(), buffer.code(), &self.selections);
        self.transact(EditKind::Enter, transaction, cx);
    }

    fn backspace(&mut self, cx: &mut Context<Self>) {
        let buffer = self.buffer.read(cx);
        let (transaction, joins) =
            commands::backspace(&buffer.snapshot(), buffer.code(), &self.selections);
        let kind = if joins {
            EditKind::Alone
        } else {
            EditKind::Deletion
        };
        self.transact(kind, transaction, cx);
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        let transaction = commands::delete(&self.snapshot(cx), &self.selections);
        self.transact(EditKind::Deletion, transaction, cx);
    }

    fn delete_to_word_start(&mut self, cx: &mut Context<Self>) {
        let (transaction, joins) =
            commands::delete_to_word_start(&self.snapshot(cx), &self.selections);
        let kind = if joins {
            EditKind::Alone
        } else {
            EditKind::Deletion
        };
        self.transact(kind, transaction, cx);
    }

    fn delete_to_word_end(&mut self, cx: &mut Context<Self>) {
        let transaction = commands::delete_to_word_end(&self.snapshot(cx), &self.selections);
        self.transact(EditKind::Deletion, transaction, cx);
    }

    fn tab(&mut self, cx: &mut Context<Self>) {
        let buffer = self.buffer.read(cx);
        let transaction = commands::tab(
            &buffer.snapshot(),
            buffer.columns(),
            buffer.code(),
            &self.selections,
        );
        self.transact(EditKind::Alone, transaction, cx);
    }

    fn unindent(&mut self, cx: &mut Context<Self>) {
        let buffer = self.buffer.read(cx);
        let transaction = commands::unindent(&buffer.snapshot(), buffer.code(), &self.selections);
        self.transact(EditKind::Alone, transaction, cx);
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let (clip, selected) = clipboard::copy(&self.snapshot(cx), &self.selections);
        write_clipboard(clip, cx);
        if let Some(selected) = selected {
            self.select(selected, cx);
        }
    }

    fn cut(&mut self, cx: &mut Context<Self>) {
        if self.buffer.read(cx).is_read_only() {
            return;
        }
        let (clip, transaction) = clipboard::cut(&self.snapshot(cx), &self.selections);
        write_clipboard(clip, cx);
        self.transact(EditKind::Alone, transaction, cx);
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let Some(text) = item.text() else {
            return;
        };
        let clip = Clip::read(&text, item.metadata().map(String::as_str));
        let buffer = self.buffer.read(cx);
        let transaction =
            clipboard::paste(&buffer.snapshot(), buffer.code(), &self.selections, &clip);
        self.transact(EditKind::Alone, transaction, cx);
    }

    fn comment(&mut self, cx: &mut Context<Self>) {
        let buffer = self.buffer.read(cx);
        let snapshot = buffer.snapshot();
        if let Some(transaction) =
            comment::toggle(&snapshot, buffer.columns(), buffer.code(), &self.selections)
        {
            self.transact(EditKind::Alone, transaction, cx);
        }
    }

    fn duplicate(&mut self, cx: &mut Context<Self>) {
        let transaction = lines::duplicate(&self.snapshot(cx), &self.selections);
        self.transact(EditKind::Alone, transaction, cx);
    }

    fn delete_line(&mut self, cx: &mut Context<Self>) {
        let buffer = self.buffer.read(cx);
        let transaction =
            lines::delete_line(&buffer.snapshot(), buffer.columns(), &self.selections);
        self.transact(EditKind::Alone, transaction, cx);
    }

    fn move_lines(&mut self, down: bool, cx: &mut Context<Self>) {
        if let Some(transaction) = lines::move_lines(&self.snapshot(cx), &self.selections, down) {
            self.transact(EditKind::Alone, transaction, cx);
        }
    }

    fn start_new_line(&mut self, cx: &mut Context<Self>) {
        let buffer = self.buffer.read(cx);
        let transaction =
            lines::start_new_line(&buffer.snapshot(), buffer.code(), &self.selections);
        self.transact(EditKind::Alone, transaction, cx);
    }

    fn join_lines(&mut self, cx: &mut Context<Self>) {
        let buffer = self.buffer.read(cx);
        let transaction = lines::join_lines(&buffer.snapshot(), buffer.code(), &self.selections);
        self.transact(EditKind::Alone, transaction, cx);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        // If the carets moved away after the last step, the first undo only puts them back.
        let next = self.buffer.read(cx).document().next_undo();
        if let Some(after) = next.and_then(|next| next.selections)
            && !same_ends(after, &self.selections)
        {
            let after = after.clone();
            self.select(after, cx);
            return;
        }
        if let Some(step) = self.buffer.read(cx).reload_to_undo() {
            cx.emit(AskUndoReload(step));
            return;
        }
        self.revert(Change::Undo, cx);
    }

    /// Undoes the reload with `step` after the person agreed. Does nothing if the next undo is no longer that
    /// reload: another reload or an edit can come while the question is open.
    pub fn undo_reload(&mut self, step: StepId, cx: &mut Context<Self>) {
        self.sync(cx);
        if self.buffer.read(cx).reload_to_undo() == Some(step) {
            self.revert(Change::Undo, cx);
        }
    }

    fn revert(&mut self, change: Change, cx: &mut Context<Self>) {
        if self.buffer.read(cx).is_read_only() {
            return;
        }
        let Some(reverted) = self
            .buffer
            .update(cx, |buffer, cx| buffer.change(change, cx))
        else {
            return;
        };
        let snapshot = self.snapshot(cx);
        self.version = snapshot.version();
        self.follow_find(cx);
        self.pairs.clear();
        let selections = match reverted.selections {
            Some(stored) => stored,
            None => follow_changes(&self.selections, Some(&reverted.patches), &snapshot),
        };
        self.scroll.move_through(&reverted.patches, &snapshot);
        self.select(selections, cx);
    }

    /// The offset at a point of the window: the nearest cluster boundary on the line at that height. A click hits
    /// the text that the person saw, so the point is found in the text of the last frame and then moves through
    /// the changes since that frame.
    fn offset_at(&self, position: Point<Pixels>, window: &Window, cx: &App) -> usize {
        let Some(frame) = &self.frame else {
            return 0;
        };
        let offset = self.frame_offset(frame, position, window, cx);
        self.since_frame(frame, offset, cx)
    }

    /// The start of the cluster under a point: for a double click.
    fn cluster_at(&self, position: Point<Pixels>, window: &Window, cx: &App) -> usize {
        let Some(frame) = &self.frame else {
            return 0;
        };
        let snapshot = &frame.snapshot;
        let offset = self.frame_offset(frame, position, window, cx);
        let line = snapshot.point(offset).line;
        let x = position.x - frame.line_left();
        let left = self.with_shape(frame, snapshot, line, window, cx, |shape, columns| {
            shape.x(offset, snapshot, columns, frame.cell)
        });
        let start = if x < left && offset > snapshot.line_range(line).start {
            snapshot.previous_caret(offset)
        } else {
            offset
        };
        self.since_frame(frame, start, cx)
    }

    /// The nearest cluster boundary at a point of the window, in the text of the last frame.
    fn frame_offset(
        &self,
        frame: &Frame,
        position: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> usize {
        let snapshot = &frame.snapshot;
        let line = frame.line_at(position.y);
        let x = (position.x - frame.line_left()).max(px(0.));
        self.with_shape(frame, snapshot, line, window, cx, |shape, columns| {
            shape.offset(x, snapshot, columns, frame.cell)
        })
    }

    /// Moves an offset in the text of the last frame to the current text.
    fn since_frame(&self, frame: &Frame, offset: usize, cx: &App) -> usize {
        let document = self.buffer.read(cx).document();
        if frame.snapshot.version() == document.version() {
            return offset;
        }
        let snapshot = document.snapshot();
        let offset = match document.patches_since(frame.snapshot.version()) {
            Some(patches) => patches.iter().fold(offset, |offset, patch| {
                patch.move_offset(offset, Side::Before)
            }),
            None => snapshot.clip(offset),
        };
        cluster_start(&snapshot, offset)
    }

    /// The window position of the top of the caret at `offset`.
    fn position_of(&self, offset: usize, window: &Window, cx: &App) -> Option<Point<Pixels>> {
        let frame = self.frame.as_ref()?;
        let snapshot = self.snapshot(cx);
        let line = snapshot.point(offset).line;
        let x = self.with_shape(frame, &snapshot, line, window, cx, |shape, columns| {
            shape.x(offset, &snapshot, columns, frame.cell)
        });
        Some(Point::new(frame.line_left() + x, frame.line_top(line)))
    }

    /// Calls `f` with the shape of `line` of `snapshot` and the columns to read it with. The shape comes from the
    /// last frame if the frame shows this line of this text; otherwise the line is shaped now.
    fn with_shape<R>(
        &self,
        frame: &Frame,
        snapshot: &Snapshot,
        line: usize,
        window: &Window,
        cx: &App,
        f: impl FnOnce(&LineShape, &Columns) -> R,
    ) -> R {
        let buffer = self.buffer.read(cx);
        // The shared index of long lines follows the current text. An old text must not replace it.
        let old_text_columns;
        let columns = if snapshot.version() == buffer.document().version() {
            buffer.columns()
        } else {
            old_text_columns = Columns::default();
            &old_text_columns
        };
        match frame.shape(line) {
            Some(shape) if frame.snapshot.version() == snapshot.version() => f(shape, columns),
            _ => {
                let mut shape = LineShape::new(
                    snapshot,
                    columns,
                    line,
                    frame.visible.clone(),
                    Paint::default(),
                    &self.style,
                    window,
                );
                shape.snap_to_grid(frame.cell);
                f(&shape, columns)
            }
        }
    }

    /// The range that a mouse selection by `unit` takes at `position`.
    fn unit_at(
        &self,
        unit: Unit,
        position: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> Range<usize> {
        let snapshot = self.snapshot(cx);
        match unit {
            Unit::Character => {
                let offset = self.offset_at(position, window, cx);
                offset..offset
            }
            Unit::Word => snapshot.run_at(self.cluster_at(position, window, cx)),
            Unit::Line => {
                let offset = self.offset_at(position, window, cx);
                let line = snapshot.line_range(snapshot.point(offset).line);
                line.start..(line.end + 1).min(snapshot.len())
            }
        }
    }

    pub(crate) fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        let follow = self.link_under(
            self.cluster_at(event.position, window, cx),
            event.modifiers,
            cx,
        );
        self.close_popups(cx);
        // The marked text stays as typed text, then the caret moves.
        self.commit_composition(cx);
        window.focus(&self.focus, cx);
        let mark = self.frame.as_ref().and_then(|frame| {
            let index = frame.mark_at(event.position)?;
            Some(frame.stripe[index].offset)
        });
        self.mark_press = mark.map(|offset| (event.position, offset));
        // The thumb drags also over marks; else a file with many problems has no place to grab it.
        if let Some(scrollbar) = self.frame.as_ref().and_then(|frame| frame.scrollbar)
            && scrollbar.track.contains(&event.position)
        {
            let grab = if scrollbar.thumb.contains(&event.position) {
                event.position.y - scrollbar.thumb.top()
            } else {
                scrollbar.thumb.size.height / 2.
            };
            self.scrollbar_drag = Some(grab);
            self.drag_scrollbar(event.position, cx);
            return;
        }
        if let Some(minimap) = self.frame.as_ref().and_then(|frame| frame.minimap)
            && minimap.bounds.contains(&event.position)
        {
            self.press_minimap(minimap, event.position, cx);
            return;
        }
        if self.mark_press.is_some() {
            return;
        }
        let modifiers = event.modifiers;
        // A click on the link moves the caret as a plain click, and starts no selection.
        if follow && event.click_count <= 1 {
            let offset = self.offset_at(event.position, window, cx);
            self.select(Selections::new(vec![caret(offset)], 0), cx);
            cx.emit(Hover::Follow(modifiers));
            return;
        }
        if modifiers.alt && modifiers.shift {
            let offset = self.offset_at(event.position, window, cx);
            self.toggle_caret(offset, cx);
            return;
        }
        let unit = match event.click_count {
            0 | 1 => Unit::Character,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        let primary = *self.selections.primary();
        let (unit, origin) = match &self.mouse {
            Some(mouse) if modifiers.shift && unit == Unit::Character => {
                (mouse.unit, mouse.origin.clone())
            }
            _ if modifiers.shift => (unit, primary.tail..primary.tail),
            _ => (unit, self.unit_at(unit, event.position, window, cx)),
        };
        let target = self.unit_at(unit, event.position, window, cx);
        self.select(Selections::new(vec![span(&origin, &target)], 0), cx);
        self.click_find();
        self.mouse = Some(MouseSelection {
            unit,
            origin,
            active: true,
        });
    }

    /// A middle click acts as a click and then ⌘B (2.1 of `docs/specs/navigation.md`).
    pub(crate) fn middle_click(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        self.close_popups(cx);
        self.commit_composition(cx);
        window.focus(&self.focus, cx);
        let offset = self.offset_at(position, window, cx);
        self.select(Selections::new(vec![caret(offset)], 0), cx);
        cx.emit(Hover::Follow(Modifiers::command()));
    }

    /// ⌥⇧ click: removes the caret at `offset`, or adds one there. The last caret stays.
    fn toggle_caret(&mut self, offset: usize, cx: &mut Context<Self>) {
        let all = self.selections.all();
        let hit = all
            .iter()
            .position(|selection| range(selection).contains(&offset) || selection.caret == offset);
        let selections = match hit {
            Some(i) if all.len() > 1 => {
                let mut list = all.to_vec();
                list.remove(i);
                let primary = primary_index(&self.selections);
                let primary = if primary == i {
                    list.len() - 1
                } else {
                    primary - usize::from(primary > i)
                };
                Selections::new(list, primary)
            }
            Some(_) => return,
            None => {
                let mut list = all.to_vec();
                list.push(caret(offset));
                Selections::new(list.clone(), list.len() - 1)
            }
        };
        self.select(selections, cx);
    }

    pub(crate) fn minimap_dragging(&self) -> bool {
        self.minimap_drag.is_some()
    }

    pub(crate) fn dragging(&self) -> bool {
        self.scrollbar_drag.is_some()
            || self.minimap_drag.is_some()
            || self.mark_press.is_some()
            || self.mouse.as_ref().is_some_and(|mouse| mouse.active)
    }

    pub(crate) fn mouse_drag(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        if self.scrollbar_drag.is_some() {
            self.drag_scrollbar(position, cx);
            return;
        }
        if self.minimap_drag.is_some() {
            self.drag_minimap(position, cx);
            return;
        }
        let Some(mouse) = self.mouse.clone().filter(|mouse| mouse.active) else {
            return;
        };
        let target = self.unit_at(mouse.unit, position, window, cx);
        let selection = span(&mouse.origin, &target);
        if self.selections.all() != [selection] {
            self.select(Selections::new(vec![selection], 0), cx);
        }
        self.mouse = Some(mouse);
    }

    /// While the button is down and the pointer is above or below the text, scrolls one step in each frame.
    pub(crate) fn drag_outside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(frame) = self.frame.clone() else {
            return;
        };
        let position = window.mouse_position();
        let text = frame.text_bounds;
        if !self.mouse.as_ref().is_some_and(|mouse| mouse.active)
            || (text.top() <= position.y && position.y < text.bottom())
        {
            return;
        }
        self.mouse_drag(position, window, cx);
        window.request_animation_frame();
    }

    pub(crate) fn mouse_up(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some((at, offset)) = self.mark_press.take()
            && (position.y - at.y).abs() <= px(2.)
            && (position.x - at.x).abs() <= px(2.)
        {
            self.go_to_problem(offset, cx);
        }
        self.scrollbar_drag = None;
        self.minimap_drag = None;
        if let Some(mouse) = &mut self.mouse {
            mouse.active = false;
        }
        cx.notify();
    }

    fn drag_scrollbar(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(frame), Some(grab)) = (self.frame.clone(), self.scrollbar_drag) else {
            return;
        };
        self.close_popups(cx);
        let Some(scrollbar) = frame.scrollbar else {
            return;
        };
        let room = f32::from(scrollbar.track.size.height - scrollbar.thumb.size.height).max(1.);
        let top = f32::from(position.y - grab - scrollbar.track.top()).clamp(0., room);
        let snapshot = self.snapshot(cx);
        let y = top as f64 / room as f64 * scrollbar.max;
        self.scroll.set_y(
            y,
            &snapshot,
            f32::from(frame.line_height),
            f32::from(frame.text_bounds.size.height),
        );
        cx.notify();
    }

    /// A press outside the box scrolls the pressed line to the middle of the view. Then, as a press on the box, it
    /// drags the box. The caret stays.
    fn press_minimap(
        &mut self,
        minimap: MinimapFrame,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(frame) = self.frame.clone() else {
            return;
        };
        let map = minimap.map;
        let top = f64::from(f32::from(position.y - minimap.bounds.top()));
        let snapshot = self.snapshot(cx);
        let (height, view) = (
            f32::from(frame.line_height),
            f32::from(frame.text_bounds.size.height),
        );
        let box_top = map.box_top(minimap.y);
        if !(box_top..box_top + map.box_height()).contains(&top) {
            let line = map.line_at(top, minimap.y).min(snapshot.line_count() - 1);
            self.scroll
                .set_y(map.y_for_middle(line), &snapshot, height, view);
        }
        self.minimap_drag = Some(top - map.box_top(self.scroll.y(&snapshot, height)));
        cx.notify();
    }

    /// The box stays under the pointer, as the scrollbar thumb does.
    fn drag_minimap(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(frame) = self.frame.clone() else {
            return;
        };
        let (Some(minimap), Some(grab)) = (frame.minimap, self.minimap_drag) else {
            return;
        };
        let top = f64::from(f32::from(position.y - minimap.bounds.top())) - grab;
        let snapshot = self.snapshot(cx);
        self.scroll.set_y(
            minimap.map.y_for_box_top(top),
            &snapshot,
            f32::from(frame.line_height),
            f32::from(frame.text_bounds.size.height),
        );
        cx.notify();
    }

    pub(crate) fn scroll_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        self.sync(cx);
        let Some(frame) = self.frame.clone() else {
            return;
        };
        self.close_popups(cx);
        let delta = event.delta.pixel_delta(frame.line_height);
        let (dx, dy) = if event.modifiers.shift && delta.x == px(0.) {
            (delta.y, px(0.))
        } else {
            (delta.x, delta.y)
        };
        let snapshot = self.snapshot(cx);
        let height = f32::from(frame.line_height);
        let y = self.scroll.y(&snapshot, height) - f32::from(dy) as f64;
        self.scroll.set_y(
            y,
            &snapshot,
            height,
            f32::from(frame.text_bounds.size.height),
        );
        // The frame clamps it to the widest line.
        self.scroll.left = (self.scroll.left - f32::from(dx)).max(0.);
        cx.notify();
    }
}

fn write_clipboard(clip: Clip, cx: &mut App) {
    let metadata = clip.metadata();
    cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(clip.text, metadata));
}

fn caret(offset: usize) -> Selection {
    Selection {
        tail: offset,
        caret: offset,
        goal: None,
    }
}

fn range(selection: &Selection) -> Range<usize> {
    selection.tail.min(selection.caret)..selection.tail.max(selection.caret)
}

/// The selection from the unit at the press to the unit under the pointer.
fn span(origin: &Range<usize>, target: &Range<usize>) -> Selection {
    if target.start < origin.start {
        Selection {
            tail: origin.end,
            caret: target.start,
            goal: None,
        }
    } else {
        Selection {
            tail: origin.start,
            caret: target.end.max(origin.end),
            goal: None,
        }
    }
}

/// Whether two lists have the same ends; the remembered columns do not count.
fn same_ends(a: &Selections, b: &Selections) -> bool {
    a.all().len() == b.all().len()
        && a.all()
            .iter()
            .zip(b.all())
            .all(|(a, b)| a.tail == b.tail && a.caret == b.caret)
}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Each action first takes the changes that another view made, and ends a composition where it is.
        macro_rules! actions {
            ($element:expr, $($action:ident => |$this:ident, $cx:ident| $body:expr;)*) => {
                $element$(.on_action(cx.listener(|$this, _: &$action, _, $cx| {
                    $this.sync($cx);
                    $this.commit_composition($cx);
                    $body
                })))*
            };
        }
        let element = div()
            .size_full()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(|_: &ShowCharacterPalette, window, _| window.show_character_palette());
        actions!(element,
            Left => |this, cx| this.motion(Motion::Left, false, cx);
            Right => |this, cx| this.motion(Motion::Right, false, cx);
            Up => |this, cx| this.motion(Motion::Up, false, cx);
            Down => |this, cx| this.motion(Motion::Down, false, cx);
            PreviousWord => |this, cx| this.motion(Motion::PreviousWord, false, cx);
            NextWord => |this, cx| this.motion(Motion::NextWord, false, cx);
            LineStart => |this, cx| this.motion(Motion::LineStart, false, cx);
            LineEnd => |this, cx| this.motion(Motion::LineEnd, false, cx);
            TextStart => |this, cx| this.motion(Motion::TextStart, false, cx);
            TextEnd => |this, cx| this.motion(Motion::TextEnd, false, cx);
            PageUp => |this, cx| this.page(false, false, cx);
            PageDown => |this, cx| this.page(true, false, cx);
            SelectLeft => |this, cx| this.motion(Motion::Left, true, cx);
            SelectRight => |this, cx| this.motion(Motion::Right, true, cx);
            SelectUp => |this, cx| this.motion(Motion::Up, true, cx);
            SelectDown => |this, cx| this.motion(Motion::Down, true, cx);
            SelectPreviousWord => |this, cx| this.motion(Motion::PreviousWord, true, cx);
            SelectNextWord => |this, cx| this.motion(Motion::NextWord, true, cx);
            SelectLineStart => |this, cx| this.motion(Motion::LineStart, true, cx);
            SelectLineEnd => |this, cx| this.motion(Motion::LineEnd, true, cx);
            SelectTextStart => |this, cx| this.motion(Motion::TextStart, true, cx);
            SelectTextEnd => |this, cx| this.motion(Motion::TextEnd, true, cx);
            SelectPageUp => |this, cx| this.page(false, true, cx);
            SelectPageDown => |this, cx| this.page(true, true, cx);
            SelectAll => |this, cx| this.select_all(cx);
            NextHighlightedError => |this, cx| this.next_problem(true, cx);
            PreviousHighlightedError => |this, cx| this.next_problem(false, cx);
            ExtendSelection => |this, cx| this.extend_selection(cx);
            ShrinkSelection => |this, cx| this.shrink_selection(cx);
            Escape => |this, cx| this.escape(cx);
            Enter => |this, cx| this.enter(cx);
            Tab => |this, cx| this.tab(cx);
            Unindent => |this, cx| this.unindent(cx);
            Backspace => |this, cx| this.backspace(cx);
            Delete => |this, cx| this.delete(cx);
            DeleteToWordStart => |this, cx| this.delete_to_word_start(cx);
            DeleteToWordEnd => |this, cx| this.delete_to_word_end(cx);
            Copy => |this, cx| this.copy(cx);
            Cut => |this, cx| this.cut(cx);
            Paste => |this, cx| this.paste(cx);
            Undo => |this, cx| this.undo(cx);
            Redo => |this, cx| this.revert(Change::Redo, cx);
            CommentWithLineComment => |this, cx| this.comment(cx);
            DuplicateLineOrSelection => |this, cx| this.duplicate(cx);
            DeleteLine => |this, cx| this.delete_line(cx);
            MoveLineUp => |this, cx| this.move_lines(false, cx);
            MoveLineDown => |this, cx| this.move_lines(true, cx);
            StartNewLine => |this, cx| this.start_new_line(cx);
            JoinLines => |this, cx| this.join_lines(cx);
            AddSelectionForNextOccurrence => |this, cx| this.add_next_occurrence(cx);
            UnselectOccurrence => |this, cx| this.unselect_occurrence(cx);
            SelectAllOccurrences => |this, cx| this.select_all_occurrences(cx);
        )
        .child(EditorElement {
            editor: cx.entity(),
        })
    }
}

/// Typing and input method compositions through the text input of the platform: section 6 of
/// `docs/specs/editor.md`. Its offsets are UTF-16 code units; they become bytes here, and no other code sees them.
impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let snapshot = self.snapshot(cx);
        let range = bytes(&snapshot, range_utf16);
        *adjusted = Some(snapshot.utf16_offset(range.start)..snapshot.utf16_offset(range.end));
        Some(snapshot.text(range).into_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        self.sync(cx);
        let snapshot = self.snapshot(cx);
        let primary = *self.selections.primary();
        let range = range(&primary);
        Some(UTF16Selection {
            range: snapshot.utf16_offset(range.start)..snapshot.utf16_offset(range.end),
            reversed: primary.caret < primary.tail,
        })
    }

    fn accepts_text_input(&self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        !self.buffer.read(cx).is_read_only()
    }

    fn marked_text_range(&self, _: &mut Window, cx: &mut Context<Self>) -> Option<Range<usize>> {
        let marked = self.marked(cx)?;
        let snapshot = self.snapshot(cx);
        Some(snapshot.utf16_offset(marked.start)..snapshot.utf16_offset(marked.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.commit_composition(cx);
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        let snapshot = self.snapshot(cx);
        let range = range_utf16.map(|range| bytes(&snapshot, range));
        self.type_text(range, text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        selected_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        let snapshot = self.snapshot(cx);
        let range = range_utf16.map(|range| bytes(&snapshot, range));
        // The selected range counts from the start of the new text.
        let selected = selected_utf16.map_or(text.len()..text.len(), |selected| {
            utf16_in(text, selected.start)..utf16_in(text, selected.end)
        });
        self.mark_text(range, text, selected, cx);
    }

    /// The first line part of the range. During a composition it is never `None`, also for a line that the view
    /// does not show: else macOS puts the candidate window in a corner of the screen.
    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.sync(cx);
        let snapshot = self.snapshot(cx);
        let range = bytes(&snapshot, range_utf16);
        let line_end = snapshot.line_range(snapshot.point(range.start).line).end;
        let origin = self.position_of(range.start, window, cx)?;
        let end = self.position_of(range.end.min(line_end), window, cx)?;
        Some(Bounds::new(
            origin,
            size(end.x - origin.x, self.style.line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        if !self.frame.as_ref()?.text_bounds.contains(&point) {
            return None;
        }
        let offset = self.offset_at(point, window, cx);
        Some(self.snapshot(cx).utf16_offset(offset))
    }
}

/// A UTF-16 range of the document in bytes.
fn bytes(snapshot: &Snapshot, range: Range<usize>) -> Range<usize> {
    snapshot.offset_of_utf16(range.start)..snapshot.offset_of_utf16(range.end)
}

/// The byte offset in `text` of a UTF-16 offset in it. An offset inside a character goes to its start.
fn utf16_in(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (offset, c) in text.char_indices() {
        units += c.len_utf16();
        if units > utf16 {
            return offset;
        }
    }
    text.len()
}
