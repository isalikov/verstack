//! The splits of a window: groups side by side or one above the other, with a split at each leaf. Section 4 of
//! `docs/specs/window.md`. The model knows no views, so its test checks the rules alone.
//!
//! Rules that each change keeps: a tab is in one split; only the last split can be empty; a group has two or more
//! nodes, and no group is in a group of the same axis.

use std::mem;

use gpui_kit::{Axis, ScrollHandle};

pub type SplitId = usize;

/// Where a new split goes, beside another split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    fn axis(self) -> Axis {
        match self {
            Side::Left | Side::Right => Axis::Horizontal,
            Side::Top | Side::Bottom => Axis::Vertical,
        }
    }

    fn after(self) -> bool {
        matches!(self, Side::Right | Side::Bottom)
    }
}

pub struct Split<T> {
    pub id: SplitId,
    /// The tabs in the order of the row.
    pub tabs: Vec<T>,
    /// The tabs in the order of activation. The last one is active.
    history: Vec<T>,
    /// The scroll of the tab row.
    pub scroll: ScrollHandle,
}

impl<T: Clone + PartialEq> Split<T> {
    fn new(id: SplitId, tabs: Vec<T>) -> Self {
        Self {
            id,
            history: tabs.clone(),
            tabs,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn active(&self) -> Option<&T> {
        self.history.last()
    }

    pub fn position(&self, tab: &T) -> Option<usize> {
        self.tabs.iter().position(|old| old == tab)
    }

    fn insert(&mut self, ix: usize, tab: T) {
        self.tabs.insert(ix.min(self.tabs.len()), tab.clone());
        self.history.push(tab);
    }

    fn remove(&mut self, tab: &T) {
        self.tabs.retain(|old| old != tab);
        self.history.retain(|old| old != tab);
    }

    fn activate(&mut self, tab: &T) {
        self.history.retain(|old| old != tab);
        self.history.push(tab.clone());
        if let Some(ix) = self.position(tab) {
            self.scroll.scroll_to_item(ix);
        }
    }
}

pub enum Node<T> {
    Split(Split<T>),
    /// Nodes side by side (horizontal axis) or one above the other (vertical axis).
    Group(Axis, Vec<Node<T>>),
}

pub struct Layout<T> {
    root: Node<T>,
    /// The splits in the order in which they were active. The last one is the active split.
    order: Vec<SplitId>,
    next_id: SplitId,
}

impl<T: Clone + PartialEq> Layout<T> {
    pub fn new() -> Self {
        Self {
            root: Node::Split(Split::new(0, Vec::new())),
            order: vec![0],
            next_id: 1,
        }
    }

    pub fn root(&self) -> &Node<T> {
        &self.root
    }

    /// The splits in the order of ⌥⇥: left to right, then top to bottom.
    pub fn splits(&self) -> Vec<&Split<T>> {
        fn collect<'a, T>(node: &'a Node<T>, splits: &mut Vec<&'a Split<T>>) {
            match node {
                Node::Split(split) => splits.push(split),
                Node::Group(_, nodes) => nodes.iter().for_each(|node| collect(node, splits)),
            }
        }
        let mut splits = Vec::new();
        collect(&self.root, &mut splits);
        splits
    }

    pub fn split(&self, id: SplitId) -> Option<&Split<T>> {
        self.splits().into_iter().find(|split| split.id == id)
    }

    fn split_mut(&mut self, id: SplitId) -> Option<&mut Split<T>> {
        fn find<T>(node: &mut Node<T>, id: SplitId) -> Option<&mut Split<T>> {
            match node {
                Node::Split(split) => (split.id == id).then_some(split),
                Node::Group(_, nodes) => nodes.iter_mut().find_map(|node| find(node, id)),
            }
        }
        find(&mut self.root, id)
    }

    pub fn active_split(&self) -> &Split<T> {
        let id = *self.order.last().expect("a layout has a split");
        self.split(id).expect("the active split exists")
    }

    /// The active tab of the active split.
    pub fn active(&self) -> Option<&T> {
        self.active_split().active()
    }

    pub fn tabs(&self) -> impl Iterator<Item = &T> {
        self.splits().into_iter().flat_map(|split| &split.tabs)
    }

    pub fn find(&self, tab: &T) -> Option<SplitId> {
        let split = self
            .splits()
            .into_iter()
            .find(|split| split.tabs.contains(tab))?;
        Some(split.id)
    }

    /// Puts a new tab right of the active tab of the split, and activates it.
    pub fn insert(&mut self, id: SplitId, tab: T) {
        let Some(split) = self.split_mut(id) else {
            return;
        };
        let ix = split.active().and_then(|active| split.position(active));
        split.insert(ix.map_or(split.tabs.len(), |ix| ix + 1), tab.clone());
        self.activate(&tab);
    }

    /// Puts a new tab at the place of an old one, for a file that opens after its message B4.
    pub fn replace(&mut self, old: &T, tab: T) {
        let Some(split) = self.find(old).and_then(|id| self.split_mut(id)) else {
            return;
        };
        let ix = split.position(old).unwrap_or(split.tabs.len());
        split.remove(old);
        split.insert(ix, tab.clone());
        self.activate(&tab);
    }

    /// Makes the tab active in its split, and its split the active split. Gives `false` for a tab that is not in
    /// the layout.
    pub fn activate(&mut self, tab: &T) -> bool {
        let Some(id) = self.find(tab) else {
            return false;
        };
        if let Some(split) = self.split_mut(id) {
            split.activate(tab);
        }
        self.order.retain(|&old| old != id);
        self.order.push(id);
        true
    }

    /// Makes the tab active in its split. The active split does not change.
    pub fn show(&mut self, tab: &T) {
        if let Some(split) = self.find(tab).and_then(|id| self.split_mut(id)) {
            split.activate(tab);
        }
    }

    /// Removes the tab. A split without tabs goes away, unless it is the last one; then the split that was active
    /// before it is active.
    pub fn remove(&mut self, tab: &T) {
        let Some(id) = self.find(tab) else {
            return;
        };
        let split = self.split_mut(id).expect("the split of the tab exists");
        split.remove(tab);
        let empty = split.tabs.is_empty();
        if empty && self.order.len() > 1 {
            remove_split(&mut self.root, id);
            self.order.retain(|&old| old != id);
        }
    }

    /// Makes a new split with the tab beside the split `beside`, and makes it the active split. The tab must not be
    /// in the layout. If `beside` is gone, the new split goes beside the active one.
    pub fn add_split(&mut self, beside: SplitId, side: Side, tab: T) {
        let split = self.split(beside).unwrap_or_else(|| self.active_split());
        let (beside, empty) = (split.id, split.tabs.is_empty());
        if empty {
            // Only the last split can be empty, so it takes the tab itself.
            return self.insert(beside, tab);
        }
        let id = self.next_id;
        self.next_id += 1;
        insert_split(
            &mut self.root,
            beside,
            side,
            &mut Some(Split::new(id, vec![tab])),
        );
        self.order.push(id);
    }

    /// Moves the tab into the split `to`, at the place `ix` of its row. In its own row, the tab takes the place of
    /// the tab at `ix`.
    pub fn move_tab(&mut self, tab: &T, to: SplitId, ix: usize) {
        if self.find(tab).is_none() || self.split(to).is_none() {
            return;
        }
        if self.find(tab) == Some(to) {
            let split = self.split_mut(to).expect("checked above");
            split.tabs.retain(|old| old != tab);
            split.tabs.insert(ix.min(split.tabs.len()), tab.clone());
        } else {
            self.remove(tab);
            let split = self.split_mut(to).expect("only an empty split goes away");
            split.insert(ix, tab.clone());
        }
        self.activate(tab);
    }

    /// Moves the tab into a new split beside the split `beside`. The only tab of a split stays where it is when it
    /// drops beside its own split.
    pub fn move_to_side(&mut self, tab: &T, beside: SplitId, side: Side) {
        let Some(from) = self.find(tab) else {
            return;
        };
        let alone = self.split(from).is_some_and(|split| split.tabs.len() == 1);
        if from == beside && alone {
            return;
        }
        self.remove(tab);
        self.add_split(beside, side, tab.clone());
    }

    /// The split `step` places after the active one in the order of ⌥⇥, around the end.
    pub fn next_split(&self, step: isize) -> SplitId {
        let splits = self.splits();
        let active = self.active_split().id;
        let ix = splits
            .iter()
            .position(|split| split.id == active)
            .unwrap_or(0);
        splits[(ix as isize + step).rem_euclid(splits.len() as isize) as usize].id
    }

    /// The split on the right of the split `id`, for Open in Right Split.
    pub fn right_of(&self, id: SplitId) -> Option<SplitId> {
        fn first<T>(node: &Node<T>) -> SplitId {
            match node {
                Node::Split(split) => split.id,
                Node::Group(_, nodes) => first(&nodes[0]),
            }
        }
        fn contains<T>(node: &Node<T>, id: SplitId) -> bool {
            match node {
                Node::Split(split) => split.id == id,
                Node::Group(_, nodes) => nodes.iter().any(|node| contains(node, id)),
            }
        }
        // The nearest group side by side that has a node after the one with the split.
        fn find<T>(node: &Node<T>, id: SplitId) -> Option<SplitId> {
            let Node::Group(axis, nodes) = node else {
                return None;
            };
            let ix = nodes.iter().position(|node| contains(node, id))?;
            find(&nodes[ix], id).or_else(|| match nodes.get(ix + 1) {
                Some(next) if *axis == Axis::Horizontal => Some(first(next)),
                _ => None,
            })
        }
        find(&self.root, id)
    }
}

/// Removes the split from the group, then makes the group follow the rules again.
fn remove_split<T>(node: &mut Node<T>, id: SplitId) -> bool {
    let Node::Group(axis, nodes) = node else {
        return false;
    };
    let found = nodes
        .iter()
        .position(|node| matches!(node, Node::Split(split) if split.id == id));
    if let Some(ix) = found {
        nodes.remove(ix);
    } else if !nodes.iter_mut().any(|node| remove_split(node, id)) {
        return false;
    }
    let axis = *axis;
    let mut flat = Vec::new();
    for node in mem::take(nodes) {
        match node {
            // A node that became a group of the same axis is a part of this group.
            Node::Group(inner, inner_nodes) if inner == axis => flat.extend(inner_nodes),
            node => flat.push(node),
        }
    }
    *nodes = flat;
    if nodes.len() == 1 {
        *node = nodes.pop().expect("one node");
    }
    true
}

fn insert_split<T>(
    node: &mut Node<T>,
    beside: SplitId,
    side: Side,
    new: &mut Option<Split<T>>,
) -> bool {
    match node {
        Node::Split(split) => {
            if split.id != beside {
                return false;
            }
            let old = mem::replace(node, Node::Group(side.axis(), Vec::new()));
            let new = Node::Split(new.take().expect("one insert"));
            if let Node::Group(_, nodes) = node {
                *nodes = if side.after() {
                    vec![old, new]
                } else {
                    vec![new, old]
                };
            }
            true
        }
        Node::Group(axis, nodes) => {
            // Along the axis of the group, the new split joins it.
            let found = nodes
                .iter()
                .position(|node| matches!(node, Node::Split(split) if split.id == beside));
            if let Some(ix) = found.filter(|_| *axis == side.axis()) {
                let new = Node::Split(new.take().expect("one insert"));
                nodes.insert(ix + usize::from(side.after()), new);
                return true;
            }
            nodes
                .iter_mut()
                .any(|node| insert_split(node, beside, side, new))
        }
    }
}

#[cfg(test)]
mod tests;
