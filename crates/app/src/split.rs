//! One split: its tab row with the menu of a tab, the drags of tabs, and the view of its active tab. Sections 3 and 4
//! of `docs/specs/window.md`.

use std::{collections::HashMap, path::PathBuf};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tab::{Tab as TabItem, TabBar};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{IconName, Sizable as _, Theme, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::close;
use crate::layout::{Side, Split, SplitId};
use crate::names;
use crate::tab::Tab;
use crate::workspace::{CloseAllTabs, CloseOtherTabs, CloseTab, SplitDown, SplitRight, Workspace};

/// A tab that the person drags: to another place in a row, into another split, or to an edge of a split.
#[derive(Clone)]
pub struct DraggedTab {
    tab: Entity<Tab>,
    name: SharedString,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::global(cx);
        div()
            .px_2()
            .py_1()
            .text_sm()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .child(self.name.clone())
    }
}

/// Where a dragged tab drops now: a split, and an edge of it, or its middle.
pub type Drop = (SplitId, Option<Side>);

/// The split, with the end of the folder path for each path that needs one (section 3).
pub fn render(
    workspace: &Workspace,
    split: &Split<Entity<Tab>>,
    folders: &HashMap<PathBuf, String>,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let id = split.id;
    let Some(active) = split.active().cloned() else {
        // Only the last split can be empty, and the window shows its hint instead.
        return div().into_any_element();
    };
    let drop_color = Theme::global(cx).drop_target;
    let overlay = workspace
        .drop
        .filter(|(split, _)| *split == id && cx.has_active_drag())
        .map(|(_, side)| overlay(side, drop_color));
    let content = div()
        .flex_1()
        .min_h_0()
        .relative()
        .child(active)
        .on_drag_move(
            cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                let target = event
                    .bounds
                    .contains(&event.event.position)
                    .then(|| (id, zone(event.bounds, event.event.position)));
                // Each split hears each move; the one under the pointer takes the drop.
                let mine = target.is_some() || this.drop.is_some_and(|(split, _)| split == id);
                if mine && this.drop != target {
                    this.drop = target;
                    cx.notify();
                }
            }),
        )
        .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
            let side = this.drop.take().and_then(|(_, side)| side);
            this.move_to_side(&dragged.tab, id, side, window, cx);
        }))
        .children(overlay);
    v_flex()
        .size_full()
        .child(tab_row(workspace, split, folders, cx))
        .child(content)
        .into_any_element()
}

/// The edge of a split that a drop at `position` makes a new split at, or `None` for the middle.
fn zone(bounds: Bounds<Pixels>, position: Point<Pixels>) -> Option<Side> {
    let x = (position.x - bounds.left()) / bounds.size.width;
    let y = (position.y - bounds.top()) / bounds.size.height;
    let (dx, dy) = (x.min(1. - x), y.min(1. - y));
    if dx.min(dy) > 0.25 {
        None
    } else if dx < dy {
        Some(if x < 0.5 { Side::Left } else { Side::Right })
    } else {
        Some(if y < 0.5 { Side::Top } else { Side::Bottom })
    }
}

/// The place that the dropped tab takes: a half of the split, or all of it.
fn overlay(side: Option<Side>, color: Hsla) -> Div {
    let area = div().absolute().bg(color);
    match side {
        None => area.inset_0(),
        Some(Side::Left) => area.top_0().bottom_0().left_0().w_1_2(),
        Some(Side::Right) => area.top_0().bottom_0().right_0().w_1_2(),
        Some(Side::Top) => area.left_0().right_0().top_0().h_1_2(),
        Some(Side::Bottom) => area.left_0().right_0().bottom_0().h_1_2(),
    }
}

/// The tab row of section 3. The close button, a middle click and the menu of a tab go the way of ⌘W.
fn tab_row(
    workspace: &Workspace,
    split: &Split<Entity<Tab>>,
    folders: &HashMap<PathBuf, String>,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let id = split.id;
    let root = workspace.root();
    let tabs = split.tabs.clone();
    let active = split.active().and_then(|active| split.position(active));
    let this = cx.entity().downgrade();
    let close = move |this: &WeakEntity<Workspace>, tabs: Vec<Entity<Tab>>| {
        let this = this.clone();
        move |window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                close::close_tabs(this, tabs.clone(), window, cx)
            })
            .ok();
        }
    };
    let drop_color = Theme::global(cx).drop_target;
    // The menu tells equal names apart as the tabs do.
    let names: Vec<SharedString> = tabs
        .iter()
        .map(|tab| {
            let tab = tab.read(cx);
            match folders.get(tab.path()) {
                Some(folder) => format!("{} {folder}", tab.name()).into(),
                None => tab.name().into(),
            }
        })
        .collect();
    let items = tabs.iter().enumerate().map(|(ix, tab)| {
        let path = tab.read(cx).path();
        let tooltip: SharedString = root
            .and_then(|root| path.strip_prefix(root).ok())
            .unwrap_or(path)
            .display()
            .to_string()
            .into();
        let close_button = close(&this, vec![tab.clone()]);
        let close_middle = close(&this, vec![tab.clone()]);
        let dragged = DraggedTab {
            tab: tab.clone(),
            name: names[ix].clone(),
        };
        TabItem::new()
            .child(tab.read(cx).label(folders.get(path).cloned(), cx))
            .suffix(
                Button::new(("close-tab", ix))
                    .icon(IconName::Close)
                    .xsmall()
                    .ghost()
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        close_button(window, cx);
                    }),
            )
            .on_aux_click(move |event, window, cx| {
                if event.is_middle_click() {
                    close_middle(window, cx);
                }
            })
            // A double click makes a preview tab stay (3.1). The tab of the kit stops each press, so the release
            // counts the clicks.
            .on_mouse_up(MouseButton::Left, {
                let tab = tab.clone();
                move |event, _, cx| {
                    if event.click_count == 2 {
                        tab.update(cx, |tab, cx| tab.keep(cx));
                    }
                }
            })
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(drop_color))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                this.move_tab(&dragged.tab, id, ix, window, cx);
            }))
    });
    let overflowing = split.scroll.max_offset().x > px(0.);
    let bar = TabBar::new(("tabs", id))
        .track_scroll(&split.scroll)
        .children(items)
        .when_some(active, |bar, ix| bar.selected_index(ix))
        .on_click({
            let (this, tabs) = (this.clone(), tabs.clone());
            move |&ix, window, cx| {
                let tab = tabs[ix].clone();
                this.update(cx, |this, cx| this.activate(&tab, true, window, cx))
                    .ok();
            }
        })
        .context_menu({
            let (this, tabs) = (this.clone(), tabs.clone());
            move |ix, menu, _, _| {
                let others: Vec<_> = tabs
                    .iter()
                    .enumerate()
                    .filter(|&(other, _)| other != ix)
                    .map(|(_, tab)| tab.clone())
                    .collect();
                let item = |label: &'static str, tabs: Vec<Entity<Tab>>| {
                    let close = close(&this, tabs);
                    PopupMenuItem::new(label).on_click(move |_, window, cx| close(window, cx))
                };
                let split = |label: &'static str, side: Side| {
                    let (this, tab) = (this.clone(), tabs[ix].clone());
                    PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        this.update(cx, |this, cx| this.split_tab(&tab, side, window, cx))
                            .ok();
                    })
                };
                // The names of the actions: the items act on this tab, the actions on the active one.
                menu.item(item(names::of(&CloseTab), vec![tabs[ix].clone()]))
                    .item(item(names::of(&CloseOtherTabs), others))
                    .item(item(names::of(&CloseAllTabs), tabs.clone()))
                    .separator()
                    .item(split(names::of(&SplitRight), Side::Right))
                    .item(split(names::of(&SplitDown), Side::Bottom))
            }
        })
        // The tabs that do not fit are in this menu (section 3).
        .when(overflowing, |bar| {
            bar.suffix(
                Button::new(("all-tabs", id))
                    .icon(IconName::ChevronDown)
                    .xsmall()
                    .ghost()
                    .dropdown_menu(move |mut menu, _, _| {
                        for (ix, name) in names.iter().enumerate() {
                            let (this, tab) = (this.clone(), tabs[ix].clone());
                            menu = menu.item(
                                PopupMenuItem::new(name.clone())
                                    .checked(Some(ix) == active)
                                    .on_click(move |_, window, cx| {
                                        this.update(cx, |this, cx| {
                                            this.activate(&tab, true, window, cx)
                                        })
                                        .ok();
                                    }),
                            );
                        }
                        menu
                    }),
            )
        });
    // A drop after the last tab puts the tab at the end of the row.
    div()
        .w_full()
        .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
            this.move_tab(&dragged.tab, id, usize::MAX, window, cx);
        }))
        .child(bar)
}
