use crate::{Patch, Side};

/// One caret with its selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Where the selection started. Equal to `caret` if nothing is selected.
    pub tail: usize,
    pub caret: usize,
    /// The remembered column for Up, Down and the page keys, in cells of the screen. `None` if the caret has no
    /// remembered column. The rules are in `docs/specs/editor.md`, "Remembered column".
    pub goal: Option<u32>,
}

impl Selection {
    fn start(&self) -> usize {
        self.tail.min(self.caret)
    }

    fn end(&self) -> usize {
        self.tail.max(self.caret)
    }

    fn is_empty(&self) -> bool {
        self.tail == self.caret
    }
}

/// All carets of one view. There is always at least one. They are sorted and do not overlap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selections {
    list: Vec<Selection>,
    primary: usize,
}

/// Selections that join into one.
struct Run {
    start: usize,
    end: usize,
    reversed: Option<bool>,
    goal: Option<u32>,
    primary: bool,
}

impl Selections {
    /// Sorts the list and joins selections that overlap and carets that meet. `primary` is an index in `list`.
    ///
    /// A caret at an edge of a selection meets it. A joined selection has the direction of the primary selection
    /// if that is in it and selects text, else of its first member that selects text. It has the goal of the
    /// primary selection if that is in it, else of its first member.
    pub fn new(list: Vec<Selection>, primary: usize) -> Self {
        assert!(
            primary < list.len(),
            "primary {primary} is not in a list of {}",
            list.len()
        );
        let mut order: Vec<usize> = (0..list.len()).collect();
        order.sort_by_key(|&i| (list[i].start(), list[i].end()));
        let mut runs: Vec<Run> = Vec::with_capacity(list.len());
        for i in order {
            let selection = list[i];
            let (start, end) = (selection.start(), selection.end());
            let joins = runs.last().is_some_and(|run| {
                start < run.end
                    || (start == run.end && (run.start == run.end || selection.is_empty()))
            });
            if !joins {
                runs.push(Run {
                    start,
                    end,
                    reversed: None,
                    goal: selection.goal,
                    primary: false,
                });
            }
            let run = runs.last_mut().expect("pushed above");
            run.end = run.end.max(end);
            if !selection.is_empty() && (run.reversed.is_none() || i == primary) {
                run.reversed = Some(selection.caret < selection.tail);
            }
            if i == primary {
                run.goal = selection.goal;
                run.primary = true;
            }
        }
        let primary = runs
            .iter()
            .position(|run| run.primary)
            .expect("the primary is in a run");
        let list = runs
            .into_iter()
            .map(|run| {
                let (tail, caret) = match run.reversed {
                    Some(true) => (run.end, run.start),
                    _ => (run.start, run.end),
                };
                Selection {
                    tail,
                    caret,
                    goal: run.goal,
                }
            })
            .collect();
        Self { list, primary }
    }

    pub fn all(&self) -> &[Selection] {
        &self.list
    }

    /// The caret that the view keeps on the screen.
    pub fn primary(&self) -> &Selection {
        &self.list[self.primary]
    }

    /// Moves the carets through a change that another view made. Text that appears at a caret or at the edge of
    /// a selection stays outside it, and a caret stays before it. If the selected text is replaced, only a caret
    /// at the start of the new text stays.
    ///
    /// A caret that moves with its text keeps its goal. A caret also keeps it at the start of a changed range.
    /// If text before the caret in the same changed range was replaced, the caret has a new place, and it loses
    /// its goal.
    pub fn move_through(&mut self, patch: &Patch) {
        let list = self
            .list
            .iter()
            .map(|selection| {
                let (tail, caret) = if selection.is_empty() {
                    let caret = patch.move_offset(selection.caret, Side::Before);
                    (caret, caret)
                } else {
                    let start = patch.move_offset(selection.start(), Side::After);
                    let end = patch.move_offset(selection.end(), Side::Before);
                    if start >= end {
                        (end, end)
                    } else if selection.caret < selection.tail {
                        (end, start)
                    } else {
                        (start, end)
                    }
                };
                let goal = selection
                    .goal
                    .filter(|_| keeps_place(patch, selection.caret, caret));
                Selection { tail, caret, goal }
            })
            .collect();
        *self = Selections::new(list, self.primary);
    }
}

/// Whether a caret that went from `old` to `new` through `patch` stays at its place in the text.
fn keeps_place(patch: &Patch, old: usize, new: usize) -> bool {
    let i = patch.hunks.partition_point(|hunk| hunk.old.end < old);
    match patch.hunks.get(i) {
        Some(hunk) if hunk.old.start <= old => old == hunk.old.start && new == hunk.new.start,
        _ => true,
    }
}
