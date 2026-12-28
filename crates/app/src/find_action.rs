//! Find Action: `docs/specs/actions.md`. ⇧⌘A or ⇧⌘P runs any action by its name, on the element that had focus.

use std::ops::Range;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogEntrance;
use gpui_kit::*;
use verstack_text::{Matcher, Way};

use crate::chooser::{Chooser, ChooserEvent, Row, Section};
use crate::names;
use crate::workspace::Workspace;

gpui_kit::actions!(verstack, [FindAction]);

/// The rows under "Recent" for an empty text (2.4).
const RECENT: usize = 5;

/// What the list keeps until Verstack quits (2.1 and 2.4).
#[derive(Clone, Default)]
struct History {
    /// The text of the field when the list closed last.
    text: String,
    /// The IDs of the actions that ran from the list, the last first.
    ran: Vec<&'static str>,
}

impl Global for History {}

/// An action as the list sees it on the element that had focus.
struct Item {
    name: &'static str,
    group: &'static str,
    words: &'static [&'static str],
    id: &'static str,
    keys: Vec<Keystroke>,
    grey: bool,
}

/// Opens the list over the window.
pub fn open(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    // The element that had focus, else the active editor, else the window (2.1).
    if window.focused(cx).is_none() {
        workspace.focus_editor(window, cx);
    }
    let Some(target) = window.focused(cx) else {
        return;
    };
    let mut actions = Vec::new();
    let mut items = Vec::new();
    for name in names::table() {
        // Section 2.3: it would open the list again.
        if name.action.partial_eq(&FindAction) {
            continue;
        }
        // The keys and the state on the element behind the list: GPUI answers them from the last frame.
        // One key can be bound in two contexts on the path of the focus, as ⌥F7 is in the editor and in the chooser.
        // It shows once.
        let mut keys: Vec<Keystroke> = Vec::new();
        for binding in window.bindings_for_action_in(&*name.action, &target) {
            let Some(stroke) = binding.keystrokes().first() else {
                continue;
            };
            let key = Keystroke {
                modifiers: *stroke.modifiers(),
                key: stroke.key().into(),
                key_char: None,
            };
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        items.push(Item {
            name: name.name,
            group: name.group,
            words: name.words,
            id: name.action.name(),
            keys,
            grey: !window.is_action_available_in(&*name.action, &target, cx),
        });
        actions.push(name.action);
    }
    let History { text, ran } = cx.default_global::<History>().clone();
    let chooser = cx.new(|cx| {
        let fill = move |text: &str| {
            let empty = format!("No actions match “{text}”.");
            (sections(text, &items, &ran), empty.into())
        };
        Chooser::new(&text, "", fill, window, cx)
    });
    // 2.6: 600 px wide, or the width of a narrow window less 40 px.
    let width = (window.viewport_size().width - px(40.)).min(px(600.));
    let dialog = window.open_dialog(cx, {
        let chooser = chooser.clone();
        move |dialog, _, _| {
            let select = chooser.clone();
            dialog
                .w(width)
                .margin_top(px(80.))
                .p_0()
                // The list is as high as its rows.
                .min_h_0()
                .close_button(false)
                .overlay(false)
                .keyboard(false)
                .entrance(DialogEntrance::None)
                .child(
                    div()
                        .on_action(move |_: &FindAction, window, cx| {
                            select.update(cx, |chooser, cx| chooser.select_text(window, cx))
                        })
                        .child(chooser.clone()),
                )
        }
    });
    chooser.update(cx, |chooser, cx| chooser.select_text(window, cx));
    cx.subscribe_in(&chooser, window, move |this, chooser, event, window, cx| {
        cx.default_global::<History>().text = chooser.read(cx).text(cx);
        window.close_dialog_by_id(dialog, cx);
        // The element that had focus can be gone: then the active editor, else the window.
        if window.focused(cx).is_none() {
            this.focus_editor(window, cx);
        }
        if let ChooserEvent::Chosen(ix) = event {
            let action = actions[*ix].boxed_clone();
            let ran = &mut cx.default_global::<History>().ran;
            ran.retain(|&id| id != action.name());
            ran.insert(0, action.name());
            // The list is gone first, so that the action can ask a question, open a dialog or close the window.
            window.defer(cx, move |window, cx| window.dispatch_action(action, cx));
        }
    })
    .detach();
}

/// The rows for a typed text, in the order of section 2.4.
fn sections(text: &str, items: &[Item], ran: &[&'static str]) -> Vec<Section<usize>> {
    let terms: Vec<_> = text.split_whitespace().map(Matcher::new).collect();
    let ran_at = |item: &Item| ran.iter().position(|&id| id == item.id);
    let mut sections = Vec::new();
    if terms.is_empty() {
        // Grey rows come after all others, also in "Recent" (2.2).
        let recent: Vec<usize> = (ran.iter())
            .filter_map(|&id| (items.iter()).position(|item| item.id == id && !item.grey))
            .take(RECENT)
            .collect();
        let mut rest: Vec<usize> = (0..items.len()).filter(|ix| !recent.contains(ix)).collect();
        rest.sort_by_key(|&ix| (items[ix].grey, items[ix].name));
        if !recent.is_empty() {
            sections.push(Section {
                title: Some("Recent".into()),
                rows: recent.iter().map(|&ix| row(items, ix, &[])).collect(),
            });
        }
        // The kit list gives each section the height of the first header, so the second one has a title too.
        let title = (!sections.is_empty()).then(|| "Other actions".into());
        sections.push(Section {
            title,
            rows: rest.iter().map(|&ix| row(items, ix, &[])).collect(),
        });
        return sections;
    }
    let whole = Matcher::new(text.trim());
    let mut found: Vec<_> = (items.iter().enumerate())
        .filter_map(|(ix, item)| {
            // The worst way of all terms; each term takes its best way in the name, the group or a search word.
            let mut worst = 0;
            for term in &terms {
                let texts = [item.name, item.group]
                    .into_iter()
                    .chain(item.words.iter().copied());
                let way = texts.filter_map(|text| term.way(text)).min()?;
                worst = worst.max(match way {
                    Way::Exact | Way::Prefix | Way::WordStart => 0,
                    Way::WordStarts => 1,
                    Way::Part => 2,
                });
            }
            let starts_whole = whole.way(item.name).is_some_and(|way| way <= Way::Prefix);
            let in_name = terms.iter().all(|term| term.way(item.name).is_some());
            let ran = ran_at(item).unwrap_or(usize::MAX);
            Some((
                (item.grey, !starts_whole, !in_name, worst, ran, item.name),
                ix,
            ))
        })
        .collect();
    found.sort();
    sections.push(Section {
        title: None,
        rows: found
            .iter()
            .map(|&(_, ix)| row(items, ix, &terms))
            .collect(),
    });
    sections
}

/// A row with the marks of the terms. A term that matched only a search word shows that word after the name (2.4).
fn row(items: &[Item], ix: usize, terms: &[Matcher]) -> Row<usize> {
    let item = &items[ix];
    let (in_name, in_word): (Vec<_>, Vec<_>) =
        terms.iter().partition(|term| term.way(item.name).is_some());
    let marks = |text: &str, terms: &[&Matcher]| {
        merge(terms.iter().flat_map(|term| term.marks(text)).collect())
    };
    let note = (item.words.iter())
        .find(|word| in_word.iter().any(|term| term.way(word).is_some()))
        .map(|word| (SharedString::from(*word), marks(word, &in_word)));
    Row {
        value: ix,
        picture: None,
        text: item.name.into(),
        marks: marks(item.name, &in_name),
        note,
        detail: item.group.into(),
        right: SharedString::default(),
        keys: item.keys.clone(),
        grey: item.grey,
    }
}

/// The marks of two terms can overlap: "line li".
fn merge(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}
