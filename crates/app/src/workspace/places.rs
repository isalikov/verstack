//! Where a jump opens, and the history of Back and Forward: 2.4 and section 4 of `docs/specs/navigation.md`. The
//! workspace owns the history of its window.

use std::path::PathBuf;

use gpui_kit::*;
use verstack_language::{At, Edited};
use verstack_project::ReadError;

use super::Workspace;
use crate::history::Place;
use crate::layout::SplitId;
use crate::tab::Tab;

/// What the history does when a jump arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    /// A jump: an action of navigation, or the open of a row of a list. It records the place that the person leaves
    /// and the place reached.
    Jump,
    /// Back or Forward reached a place of the history.
    Back,
    Forward,
}

/// Where an open puts the caret, and what the history does then.
pub struct Arrival {
    pub at: At,
    /// How far the line goes below the top edge. `None`: to the middle, if it is not visible.
    pub height: Option<Pixels>,
    pub go: Go,
}

impl Workspace {
    /// Opens a place by 2.4: the active editor, else a tab of the file in `split`, else in another split, else a new
    /// regular tab in `split`. `split`: the active split, or the split of a place of the history.
    pub(super) fn go_to(
        &mut self,
        path: PathBuf,
        split: Option<SplitId>,
        arrival: Arrival,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let split = split
            .filter(|id| self.layout.split(*id).is_some())
            .unwrap_or(self.layout.active_split().id);
        let shows = |tab: &&Entity<Tab>| {
            (tab.read(cx).file()).is_some_and(|file| file.read(cx).real() == path)
        };
        let split_tabs = self
            .layout
            .split(split)
            .map(|split| (split.active().cloned(), split.tabs.clone()));
        let (active, tabs) = split_tabs.unwrap_or_default();
        // Step 1 keeps the state of the tab, also of a preview tab.
        let (tab, keep) = match active.as_ref().filter(shows) {
            Some(active) => (Some(active.clone()), false),
            None => {
                let tab = (tabs.iter().find(shows))
                    .or_else(|| self.layout.tabs().find(shows))
                    .cloned();
                (tab, true)
            }
        };
        let Some(tab) = tab else {
            // Step 4 opens in `split`: the open uses the active split.
            if let Some(active) = active {
                self.layout.activate(&active);
            }
            return self.open_at(path, true, false, Some(arrival), window, cx);
        };
        if keep {
            tab.update(cx, |tab, cx| tab.keep(cx));
        }
        self.activate(&tab, true, window, cx);
        self.arrive(&tab, arrival, cx);
    }

    /// Puts the caret of the tab at the arrival, and tells the history. A place that still opens loses.
    pub(super) fn arrive(&mut self, tab: &Entity<Tab>, arrival: Arrival, cx: &mut Context<Self>) {
        let Some(editor) = tab.read(cx).editor().cloned() else {
            return;
        };
        let from = self.here(cx);
        editor.update(cx, |editor, cx| {
            editor.go_to_place(&arrival.at, arrival.height, cx)
        });
        if arrival.go == Go::Jump
            && let Some(to) = self.place_of(tab, cx)
        {
            self.history.jump(from, to);
        }
        self.history.arrived();
        self.here = tab.downgrade();
        cx.notify();
    }

    /// The open of a place of the history failed. If the file is gone, the place goes, and the next one is tried.
    pub(super) fn not_arrived(
        &mut self,
        path: PathBuf,
        error: &ReadError,
        go: Go,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let gone =
            matches!(error, ReadError::Io(error) if error.kind() == std::io::ErrorKind::NotFound);
        let back = go == Go::Back;
        if !gone
            || !matches!(go, Go::Back | Go::Forward)
            || self
                .history
                .current()
                .is_none_or(|place| place.path != path)
        {
            return false;
        }
        self.history.remove_current(back);
        self.step(back, window, cx);
        true
    }

    /// Back (`back`) or Forward.
    pub(super) fn step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.here(cx);
        let place = match back {
            true => self.history.back(here),
            false => self.history.forward(here),
        };
        let Some(place) = place.cloned() else {
            return;
        };
        let arrival = Arrival {
            at: At::Disk {
                range: place.point..place.point,
            },
            height: Some(px(place.height)),
            go: if back { Go::Back } else { Go::Forward },
        };
        self.go_to(place.path, Some(place.split), arrival, window, cx);
        cx.notify();
    }

    /// The focus went into the view of a tab. A view of another document is a jump of the history.
    pub(super) fn entered(&mut self, tab: &Entity<Tab>, cx: &mut Context<Self>) {
        let path = |tab: &Entity<Tab>, cx: &App| {
            tab.read(cx)
                .file()
                .map(|file| file.read(cx).real().to_path_buf())
        };
        let here = self.here.upgrade();
        if here.as_ref() == Some(tab) {
            return;
        }
        let same = here
            .as_ref()
            .is_some_and(|here| path(here, cx) == path(tab, cx));
        if !same && let Some(to) = self.place_of(tab, cx) {
            let from = self.here(cx);
            self.history.jump(from, to);
            self.history.arrived();
            cx.notify();
        }
        self.here = tab.downgrade();
    }

    /// The tab closes: if the person is there, the current place keeps its newest caret.
    pub(super) fn leave(&mut self, tab: &Entity<Tab>, cx: &mut Context<Self>) {
        if self.here.upgrade().as_ref() == Some(tab) {
            let here = self.place_of(tab, cx);
            self.history.leave(here);
        }
    }

    /// The places and the results of Find move with each edit of an open document. One subscription for each
    /// document.
    pub(super) fn follow_edits(&mut self, tab: &Entity<Tab>, cx: &mut Context<Self>) {
        let Some(file) = tab.read(cx).file().cloned() else {
            return;
        };
        let buffer = file.read(cx).buffer().clone();
        self.edits
            .retain(|_, (buffer, _)| buffer.upgrade().is_some());
        if self.edits.contains_key(&buffer.entity_id()) {
            return;
        }
        let path = file.read(cx).real().to_path_buf();
        let subscription = cx.subscribe(&buffer, move |this, buffer, edited: &Edited, cx| {
            this.history
                .edit(&path, &edited.before, &edited.patch, &edited.after);
            let buffer = buffer.entity_id();
            (this.find_window).update(cx, |find, cx| find.edit(&path, buffer, edited, cx));
        });
        self.edits
            .insert(buffer.entity_id(), (buffer.downgrade(), subscription));
    }

    /// The place where the person is: the caret of the view that had the focus last.
    fn here(&self, cx: &mut App) -> Option<Place> {
        let here = self.here.upgrade()?;
        self.place_of(&here, cx)
    }

    fn place_of(&self, tab: &Entity<Tab>, cx: &mut App) -> Option<Place> {
        let path = tab.read(cx).file()?.read(cx).real().to_path_buf();
        let editor = tab.read(cx).editor()?.clone();
        let split = self.layout.find(tab)?;
        let (caret, height) =
            editor.update(cx, |editor, cx| (editor.caret(cx), editor.caret_height(cx)));
        let snapshot = tab.read(cx).file()?.read(cx).buffer().read(cx).snapshot();
        Some(Place {
            path,
            point: snapshot.point(caret),
            split,
            height: height.map_or(0., f32::from),
        })
    }
}
