//! The Project tool window: the tree of the project folder. Section 2 of `docs/specs/window.md`.

use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, IconName, Theme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_project::Change;

use crate::tree::{Job, Kind, Row, Tree};
use crate::workspace::open_button;

gpui_kit::actions!(
    project_tree,
    [
        SelectPrevious,
        SelectNext,
        Expand,
        Collapse,
        JumpToSource,
        ShowSource,
        OpenInRightSplit
    ]
);

/// The key context of the tree, for the keys in `keymap.rs`.
pub const KEY_CONTEXT: &str = "ProjectTree";

/// The row of a JetBrains IDE is about 24 px high with a 13 px font. We compared pictures, it is
/// not documented.
const ROW_HEIGHT: Pixels = px(24.);
const FONT_SIZE: Pixels = px(13.);
const INDENT: Pixels = px(18.);
/// The first listing of a folder shows "Loading…" if it takes longer (2.6).
const LOADING_DELAY: Duration = Duration::from_millis(300);

/// The tool window asks the workspace to open a file.
pub struct Open {
    pub path: PathBuf,
    /// Jump to Source moves focus to the view of the file. Show Source keeps it in the tree.
    pub focus: bool,
    /// Open in Right Split (section 4).
    pub right: bool,
}

pub struct ToolWindow {
    focus_handle: FocusHandle,
    /// `None` in a window without a project.
    tree: Option<Tree>,
    /// The project folder is not on disk now.
    gone: bool,
    scroll: UniformListScrollHandle,
    /// The real paths of the open files with unsaved changes (2.2).
    unsaved: Vec<PathBuf>,
}

/// The tool window asks the workspace to show a file in the preview tab (3.1). Focus stays in the tree.
pub struct Show {
    pub path: PathBuf,
}

impl EventEmitter<Open> for ToolWindow {}
impl EventEmitter<Show> for ToolWindow {}

impl ToolWindow {
    /// `root` must be a real path, because the watcher reports real paths.
    pub fn new(root: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            focus_handle: cx.focus_handle(),
            tree: None,
            gone: false,
            scroll: UniformListScrollHandle::new(),
            unsaved: Vec::new(),
        };
        if let Some(root) = root {
            let (tree, job) = Tree::new(root);
            this.tree = Some(tree);
            this.run(job, cx);
        }
        this
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus_handle
    }

    /// A report of the watcher.
    pub fn changed(&mut self, change: &Change, cx: &mut Context<Self>) {
        if let Some(tree) = &mut self.tree {
            let jobs = tree.changed(change);
            self.run(jobs, cx);
            cx.notify();
        }
    }

    /// The open files with unsaved changes, by real path. They and their collapsed folders show a dot.
    pub fn set_unsaved(&mut self, unsaved: Vec<PathBuf>, cx: &mut Context<Self>) {
        if self.unsaved != unsaved {
            self.unsaved = unsaved;
            cx.notify();
        }
    }

    /// The project folder went away from disk, or came back.
    pub fn set_gone(&mut self, gone: bool, cx: &mut Context<Self>) {
        self.gone = gone;
        cx.notify();
    }

    /// Lists folders on the background thread.
    fn run(&mut self, jobs: impl IntoIterator<Item = Job>, cx: &mut Context<Self>) {
        for job in jobs {
            let folder = job.folder().to_path_buf();
            let done = cx.background_spawn(async move { job.run() });
            cx.spawn(async move |this, cx| {
                let done = done.await;
                this.update(cx, |this, cx| {
                    if let Some(tree) = &mut this.tree {
                        let again = tree.listed(done);
                        this.run(again, cx);
                        this.scroll_to_revealed();
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LOADING_DELAY).await;
                this.update(cx, |this, cx| {
                    if let Some(tree) = &mut this.tree {
                        tree.show_loading(&folder);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Builds the rows again after changes, and keeps the first visible row at its place (2.5.5).
    /// Each frame and each command start with it.
    fn sync(&mut self) {
        let Some(tree) = &mut self.tree else {
            return;
        };
        let scroll = self.scroll.0.borrow();
        let offset = scroll.base_handle.offset();
        let top = (-offset.y / ROW_HEIGHT).floor().max(0.) as usize;
        if let Some(new_top) = tree.refresh(top) {
            let delta = ROW_HEIGHT * (new_top as f32 - top as f32);
            scroll
                .base_handle
                .set_offset(point(offset.x, offset.y - delta));
        }
    }

    /// Runs a command on the tree, then shows the selected row if it is not visible.
    fn command(&mut self, cx: &mut Context<Self>, command: impl FnOnce(&mut Tree) -> Option<Job>) {
        self.sync();
        let Some(tree) = &mut self.tree else {
            return;
        };
        let job = command(tree);
        self.run(job, cx);
        self.sync();
        if let Some(ix) = self.tree.as_ref().and_then(Tree::selected_index) {
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    /// Select In (2.4). The row becomes selected when the listings of the folders above it end.
    pub fn reveal(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.sync();
        let Some(tree) = &mut self.tree else {
            return;
        };
        let job = tree.reveal(path);
        self.run(job, cx);
        self.scroll_to_revealed();
        cx.notify();
    }

    /// After a reveal: a row that is not visible goes to the middle (2.4).
    fn scroll_to_revealed(&mut self) {
        let Some(tree) = &mut self.tree else {
            return;
        };
        if !tree.take_revealed() {
            return;
        }
        self.sync();
        let Some(ix) = self.tree.as_ref().and_then(Tree::selected_index) else {
            return;
        };
        let visible = {
            let scroll = self.scroll.0.borrow();
            let top = -scroll.base_handle.offset().y;
            let height = scroll.base_handle.bounds().size.height;
            let row = ROW_HEIGHT * ix as f32;
            row >= top && row + ROW_HEIGHT <= top + height
        };
        if !visible {
            self.scroll.scroll_to_item(ix, ScrollStrategy::Center);
        }
    }

    /// The folder for New…: the selected folder, or the folder of the selected file (2.7). `None` while the project
    /// folder is gone, because then no row shows.
    pub fn selected_folder(&self) -> Option<PathBuf> {
        if self.gone {
            return None;
        }
        let row = self.selected_row()?;
        match row.kind {
            Kind::File => row.path.parent().map(Path::to_path_buf),
            _ => Some(row.path.to_path_buf()),
        }
    }

    fn selected_row(&self) -> Option<&Row> {
        let tree = self.tree.as_ref()?;
        tree.selected_index().map(|ix| &tree.rows()[ix])
    }

    /// A file opens. A folder expands or collapses with Jump to Source only.
    fn activate(&mut self, focus: bool, right: bool, cx: &mut Context<Self>) {
        self.sync();
        let Some(row) = self.selected_row() else {
            return;
        };
        let path = row.path.to_path_buf();
        match row.kind {
            Kind::File => cx.emit(Open { path, focus, right }),
            Kind::Folder { .. } if focus && !right => self.command(cx, |tree| tree.toggle(&path)),
            _ => {}
        }
    }

    fn click(&mut self, path: &Arc<Path>, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        self.command(cx, |tree| {
            tree.select(path);
            None
        });
        self.show_selected(None, cx);
    }

    /// ↑, ↓ and →.
    fn step(&mut self, cx: &mut Context<Self>, command: impl FnOnce(&mut Tree) -> Option<Job>) {
        self.sync();
        let before = self.selected_row().map(|row| row.path.clone());
        self.command(cx, command);
        self.show_selected(before, cx);
    }

    /// A click on a file row, or a key that selects another file row, shows the file in the preview tab. The
    /// selections that Verstack makes by itself show nothing.
    fn show_selected(&self, before: Option<Arc<Path>>, cx: &mut Context<Self>) {
        if let Some(row) = self.selected_row()
            && matches!(row.kind, Kind::File)
            && before.as_ref() != Some(&row.path)
        {
            cx.emit(Show {
                path: row.path.to_path_buf(),
            });
        }
    }

    fn render_row(
        &self,
        ix: usize,
        row: &Row,
        focused: bool,
        unsaved: &[PathBuf],
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::global(cx);
        // A file with unsaved changes has a dot, as its tab has. A collapsed folder has one if such a file is in it.
        let dot = match row.kind {
            Kind::File => unsaved.iter().any(|path| path.as_path() == &*row.path),
            Kind::Folder { expanded: false } => {
                unsaved.iter().any(|path| path.starts_with(&row.path))
            }
            _ => false,
        };
        let selected = self.tree.as_ref().and_then(Tree::selected_index) == Some(ix);
        let (chevron, icon) = match row.kind {
            Kind::Folder { expanded } => (
                Some(if expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                }),
                Some(IconName::Folder),
            ),
            Kind::File => (None, Some(IconName::File)),
            Kind::Loading | Kind::Failed(_) => (None, None),
        };
        let label: SharedString = match &row.kind {
            Kind::Loading => "Loading…".into(),
            Kind::Failed(reason) => format!("Cannot read: {reason}").into(),
            _ => row.name.clone().into(),
        };
        let path = row.path.clone();
        let content = h_flex()
            .size_full()
            .pl(px(4.) + INDENT * row.depth as f32)
            .pr_2()
            .gap_1()
            .rounded(px(4.))
            .when(selected, |content| {
                content.bg(if focused {
                    theme.selection
                } else {
                    theme.sidebar_accent
                })
            })
            .child(
                div()
                    .size_4()
                    .flex_none()
                    .when_some(chevron, |div, chevron| {
                        let path = path.clone();
                        div.child(
                            Icon::new(chevron)
                                .size_4()
                                .text_color(theme.muted_foreground),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                // The arrow expands or collapses; it does not select.
                                cx.stop_propagation();
                                this.command(cx, |tree| tree.toggle(&path));
                            }),
                        )
                    }),
            )
            .when_some(icon, |content, icon| {
                content.child(
                    Icon::new(icon)
                        .size_4()
                        .flex_none()
                        .text_color(theme.muted_foreground),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(!row.is_entry(), |label| {
                        label.text_color(theme.muted_foreground)
                    })
                    .child(label),
            )
            .when(dot, |content| {
                content.child(
                    div()
                        .size(px(6.))
                        .flex_none()
                        .rounded_full()
                        .bg(theme.foreground),
                )
            });
        // The whole width of the row takes clicks, as in JetBrains IDEs.
        div()
            .id(ix)
            .w_full()
            .h(ROW_HEIGHT)
            .px_1()
            .child(content)
            .when(row.is_entry(), |div| {
                div.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| this.click(&path, window, cx)),
                )
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    if event.click_count() == 2 {
                        // ⌥ double click: Open in Right Split.
                        this.activate(true, event.modifiers().alt, cx);
                    }
                }))
            })
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let focused = self.focus_handle.is_focused(window);
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let unsaved: Vec<PathBuf> = (self.unsaved.iter())
            .flat_map(|real| tree.paths_of(real))
            .collect();
        let rows = &tree.rows()[range.start..range.end.min(tree.rows().len())];
        rows.iter()
            .enumerate()
            .map(|(i, row)| self.render_row(range.start + i, row, focused, &unsaved, cx))
            .collect()
    }
}

impl Render for ToolWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync();
        // 2.1: when the tool window has focus and no row is selected, the first row becomes
        // selected. A listener of the focus misses the focus that comes with the new window.
        if self.focus_handle.is_focused(window)
            && let Some(tree) = &mut self.tree
        {
            tree.ensure_selection();
        }
        let theme = Theme::global(cx);
        let note = |text: &'static str| div().p_4().text_color(theme.muted_foreground).child(text);
        let content = match &self.tree {
            _ if self.gone => note("The project folder was deleted or moved.").into_any_element(),
            None => v_flex()
                .child(note("No project is open"))
                .child(div().px_4().child(open_button()))
                .into_any_element(),
            Some(tree) => div()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list(
                        "project-tree",
                        tree.rows().len(),
                        cx.processor(Self::render_rows),
                    )
                    .size_full()
                    .track_scroll(&self.scroll),
                )
                .vertical_scrollbar(&self.scroll)
                .into_any_element(),
        };
        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .text_size(FONT_SIZE)
            .track_focus(&self.focus_handle)
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| {
                this.step(cx, |tree| {
                    tree.select_previous();
                    None
                })
            }))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| {
                this.step(cx, |tree| {
                    tree.select_next();
                    None
                })
            }))
            .on_action(cx.listener(|this, _: &Expand, _, cx| this.step(cx, Tree::right)))
            .on_action(cx.listener(|this, _: &Collapse, _, cx| {
                this.command(cx, |tree| {
                    tree.left();
                    None
                })
            }))
            .on_action(cx.listener(|this, _: &JumpToSource, _, cx| this.activate(true, false, cx)))
            .on_action(cx.listener(|this, _: &ShowSource, _, cx| this.activate(false, false, cx)))
            .on_action(
                cx.listener(|this, _: &OpenInRightSplit, _, cx| this.activate(true, true, cx)),
            )
            .child(
                h_flex()
                    .h(px(32.))
                    .flex_none()
                    .px_3()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Project"),
            )
            .child(content)
    }
}
