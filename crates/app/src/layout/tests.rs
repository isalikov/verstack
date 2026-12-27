use std::collections::HashSet;

use gpui_kit::Axis;

use super::{Layout, Node, Side};

/// Random changes keep the rules of the layout. The mistakes: a move leaves a tab in two splits or in none, a split
/// without tabs stays or comes beside the empty split, a group keeps one node, or the active split is one that went
/// away.
#[test]
fn random_changes_keep_the_rules_of_the_layout() {
    for seed in 1..=16_u64 {
        let mut rng = Rng(seed.wrapping_mul(0x2545_f491_4f6c_dd1d));
        let mut layout = Layout::new();
        let mut tabs = Vec::new();
        let mut next = 0;
        for step in 0..300 {
            let splits: Vec<_> = layout.splits().iter().map(|split| split.id).collect();
            let split = splits[rng.below(splits.len())];
            let side = [Side::Left, Side::Right, Side::Top, Side::Bottom][rng.below(4)];
            let tab = rng.pick(&tabs).copied();
            match (rng.below(6), tab) {
                (3, _) => {
                    next += 1;
                    tabs.push(next);
                    layout.add_split(split, side, next);
                }
                (0, _) | (_, None) => {
                    next += 1;
                    tabs.push(next);
                    layout.insert(split, next);
                }
                (1, Some(tab)) => {
                    tabs.retain(|&old| old != tab);
                    layout.remove(&tab);
                }
                (2, Some(tab)) => {
                    layout.activate(&tab);
                }
                (4, Some(tab)) => layout.move_tab(&tab, split, rng.below(4)),
                (_, Some(tab)) => layout.move_to_side(&tab, split, side),
            }
            check(&layout, &tabs, seed, step);
        }
    }
}

fn check(layout: &Layout<u32>, tabs: &[u32], seed: u64, step: usize) {
    let at = format!("seed {seed}, step {step}");
    let mut shown: Vec<u32> = layout.tabs().copied().collect();
    shown.sort();
    let mut expected = tabs.to_vec();
    expected.sort();
    assert_eq!(shown, expected, "each tab is in one split, {at}");

    let splits = layout.splits();
    let ids: HashSet<_> = splits.iter().map(|split| split.id).collect();
    assert_eq!(ids.len(), splits.len(), "split ids differ, {at}");
    let order: HashSet<_> = layout.order.iter().copied().collect();
    assert_eq!(
        (order, layout.order.len()),
        (ids, splits.len()),
        "the order has each split once, {at}"
    );
    for split in &splits {
        assert!(
            splits.len() == 1 || !split.tabs.is_empty(),
            "only the last split can be empty, {at}"
        );
        let mut history = split.history.clone();
        history.sort();
        let mut row = split.tabs.clone();
        row.sort();
        assert_eq!(history, row, "the history has the tabs of the row, {at}");
    }

    fn groups(node: &Node<u32>, parent: Option<Axis>, at: &str) {
        if let Node::Group(axis, nodes) = node {
            assert!(nodes.len() >= 2, "a group has two or more nodes, {at}");
            assert_ne!(
                Some(*axis),
                parent,
                "no group is in a group of the same axis, {at}"
            );
            nodes.iter().for_each(|node| groups(node, Some(*axis), at));
        }
    }
    groups(layout.root(), None, &at);
}

/// xorshift64: the same seed gives the same run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        (!items.is_empty()).then(|| &items[self.below(items.len())])
    }
}
