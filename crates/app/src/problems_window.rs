//! The Problems tool window (⌘6): section 5 of `docs/specs/diagnostics.md`.

use std::{
    ops::Range,
    path::{Path, PathBuf},
};

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, IconName, Theme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_language::Place;
use verstack_text::Version;

use crate::documents::{Documents, OUTSIDE_CRATES, OpenFile, ProblemRow, Sign};
use crate::services::Services;
use crate::tab::OpenPlace;
use crate::theme;
use crate::workspace::Workspace;

gpui_kit::actions!(problems, [SelectPrevious, SelectNext, JumpToSource, Copy]);

/// The key context of the list, for the keys in `keymap.rs`.
pub const KEY_CONTEXT: &str = "Problems";

const ROW_HEIGHT: Pixels = px(24.);
const FONT_SIZE: Pixels = px(13.);
const INDENT: Pixels = px(18.);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Which {
    /// The problems of the file in the active tab.
    File,
    /// The errors and warnings of all files.
    Project,
}

enum Line {
    File { path: PathBuf, count: usize },
    Problem { path: PathBuf, row: ProblemRow },
}

#[derive(Default)]
struct List {
    lines: Vec<Line>,
    /// Always a problem, not a file.
    selected: Option<usize>,
    count: usize,
    scroll: UniformListScrollHandle,
}

impl List {
    /// New lines. The selected problem stays selected if it is still in the list: the same file, code and message,
    /// at the nearest line. Else the problem at the same position is selected. The scroll stays.
    fn replace(&mut self, lines: Vec<Line>) {
        let old = self.selected.and_then(|index| match &self.lines[index] {
            Line::Problem { path, row } => Some((index, path, row)),
            Line::File { .. } => None,
        });
        let same = old.and_then(|(_, path, row)| {
            (lines.iter().enumerate())
                .filter_map(|(index, line)| match line {
                    Line::Problem { path: p, row: r }
                        if p == path && r.code == row.code && r.message == row.message =>
                    {
                        Some((index, r.line.abs_diff(row.line)))
                    }
                    _ => None,
                })
                .min_by_key(|(_, distance)| *distance)
                .map(|(index, _)| index)
        });
        let old = old.map(|(index, ..)| index);
        self.count = lines
            .iter()
            .filter(|line| matches!(line, Line::Problem { .. }))
            .count();
        self.lines = lines;
        self.selected = same.or_else(|| {
            let index = old?.min(self.lines.len().checked_sub(1)?);
            self.problem_from(index, true)
                .or_else(|| self.problem_from(index, false))
        });
    }

    /// The first problem at `index` or after it, or before it.
    fn problem_from(&self, index: usize, forward: bool) -> Option<usize> {
        let is_problem = |index: &usize| matches!(self.lines[*index], Line::Problem { .. });
        if forward {
            (index..self.lines.len()).find(is_problem)
        } else {
            (0..=index.min(self.lines.len().checked_sub(1)?))
                .rev()
                .find(is_problem)
        }
    }

    fn step(&mut self, forward: bool) {
        let next = match self.selected {
            None => self.problem_from(0, true),
            Some(index) if forward => self.problem_from(index + 1, true),
            Some(index) => index
                .checked_sub(1)
                .and_then(|index| self.problem_from(index, false)),
        };
        if let Some(index) = next {
            self.selected = Some(index);
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
    }

    fn selected(&self) -> Option<(&Path, &ProblemRow)> {
        match &self.lines[self.selected?] {
            Line::Problem { path, row } => Some((path, row)),
            Line::File { .. } => None,
        }
    }
}

/// What the lists were made from. When it changes, they are made again.
#[derive(PartialEq)]
struct Source {
    generation: u64,
    active: Option<EntityId>,
    buffers: Vec<(EntityId, Version, u64)>,
}

pub struct ProblemsWindow {
    focus_handle: FocusHandle,
    documents: Entity<Documents>,
    workspace: WeakEntity<Workspace>,
    which: Which,
    file: List,
    project: List,
    source: Option<Source>,
}

impl EventEmitter<OpenPlace> for ProblemsWindow {}

impl ProblemsWindow {
    pub fn new(
        documents: Entity<Documents>,
        workspace: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            documents,
            workspace,
            which: Which::File,
            file: List::default(),
            project: List::default(),
            source: None,
        }
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus_handle
    }

    pub fn show(&mut self, which: Which, cx: &mut Context<Self>) {
        self.which = which;
        cx.notify();
    }

    fn active_file(&self, cx: &App) -> Option<Entity<OpenFile>> {
        let workspace = self.workspace.upgrade()?;
        let tab = workspace.read(cx).active()?;
        tab.read(cx).file().cloned()
    }

    /// Makes the lists again if a set of problems, the text of an open file or the active tab changed. Each frame
    /// and each command start with it.
    fn sync(&mut self, cx: &App) {
        let documents = self.documents.read(cx);
        let active = self.active_file(cx);
        let source = Source {
            generation: documents.generation(),
            active: active.as_ref().map(Entity::entity_id),
            buffers: (documents.files().iter())
                .map(|file| {
                    let buffer = file.read(cx).buffer().read(cx);
                    let version = buffer.snapshot().version();
                    (file.entity_id(), version, buffer.problems_set())
                })
                .collect(),
        };
        if self.source.as_ref() == Some(&source) {
            return;
        }
        self.source = Some(source);
        let file_lines = active
            .map(|file| {
                let file = file.read(cx);
                let path = file.real().to_path_buf();
                (file.problems(cx).into_iter())
                    .map(|row| Line::Problem {
                        path: path.clone(),
                        row,
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.file.replace(file_lines);
        let mut project_lines = Vec::new();
        for (path, rows) in documents.project_problems(cx) {
            project_lines.push(Line::File {
                path: path.clone(),
                count: rows.len(),
            });
            project_lines.extend(rows.into_iter().map(|row| Line::Problem {
                path: path.clone(),
                row,
            }));
        }
        self.project.replace(project_lines);
    }

    fn list(&mut self) -> &mut List {
        match self.which {
            Which::File => &mut self.file,
            Which::Project => &mut self.project,
        }
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.sync(cx);
        self.list().step(forward);
        cx.notify();
    }

    fn click(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        self.list().selected = Some(index);
        cx.notify();
    }

    /// ⏎, F4, a double click: the place opens, and the editor gets focus.
    fn jump_to_source(&mut self, cx: &mut Context<Self>) {
        self.sync(cx);
        if let Some((path, row)) = self.list().selected() {
            let place = Place {
                path: path.to_path_buf(),
                at: row.at.clone(),
            };
            cx.emit(OpenPlace(place));
        }
    }

    /// ⌘C: the full rustc text if the problem has one, else the message.
    fn copy(&mut self, cx: &mut Context<Self>) {
        self.sync(cx);
        if let Some((_, row)) = self.list().selected() {
            let text = row.full_text.as_ref().unwrap_or(&row.message).to_string();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// The text of an empty list: sections 5 and 7 of diagnostics.md.
    fn note(&self, cx: &App) -> String {
        let workspace = self.workspace.upgrade();
        let services = (workspace.as_ref())
            .and_then(|workspace| workspace.read(cx).services())
            .map(|services| services.read(cx));
        let not_running = Services::not_running(services);
        match self.which {
            Which::File => {
                let Some(file) = self.active_file(cx) else {
                    return "No file is open.".into();
                };
                let file = file.read(cx);
                if file.state(cx).outside_crates {
                    return OUTSIDE_CRATES.into();
                }
                let name = file.name();
                match file.sign(cx) {
                    None => not_running.map_or_else(
                        || format!("No language service checks {name}."),
                        str::to_owned,
                    ),
                    Some(Sign::Waiting(service)) => format!("{service} checks {name}…"),
                    Some(Sign::Counts { .. }) => format!("No problems in {name}."),
                }
            }
            Which::Project => {
                if let Some(text) = not_running {
                    return text.into();
                }
                let checks: Vec<_> = self.documents.read(cx).checks().collect();
                if let Some(trouble) = checks.iter().find_map(|check| check.trouble.clone()) {
                    trouble
                } else if checks.iter().any(|check| check.checked) {
                    "No errors or warnings in the project.".into()
                } else {
                    "Waiting for the first cargo check.".into()
                }
            }
        }
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let focused = self.focus_handle.is_focused(window);
        let root = self
            .workspace
            .upgrade()
            .and_then(|workspace| workspace.read(cx).root().map(Path::to_path_buf));
        let theme = Theme::global(cx);
        let indent = self.which == Which::Project;
        let list = self.list();
        let end = range.end.min(list.lines.len());
        (range.start..end)
            .map(|index| {
                let content = match &list.lines[index] {
                    Line::File { path, count } => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        let folder = path.parent().map(|folder| {
                            let folder = (root.as_deref())
                                .and_then(|root| folder.strip_prefix(root).ok())
                                .unwrap_or(folder);
                            folder.display().to_string()
                        });
                        h_flex()
                            .gap_1()
                            .child(
                                Icon::new(IconName::File)
                                    .size_4()
                                    .flex_none()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(div().flex_none().child(name.to_string()))
                            .children(folder.filter(|folder| !folder.is_empty()).map(|folder| {
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(theme.muted_foreground)
                                    .child(folder)
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(theme.muted_foreground)
                                    .child(count.to_string()),
                            )
                    }
                    Line::Problem { row, .. } => {
                        // Section 7: at most 300 characters of the first line.
                        let message: String = (row.message.lines().next().unwrap_or_default())
                            .chars()
                            .take(300)
                            .collect();
                        h_flex()
                            .gap_1()
                            .when(indent, |line| line.pl(INDENT))
                            .child(theme::severity_icon(row.severity))
                            .child(div().min_w_0().truncate().child(message))
                            .children(row.code.clone().map(|code| {
                                div()
                                    .flex_none()
                                    .text_color(theme.muted_foreground)
                                    .child(code.to_string())
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(theme.muted_foreground)
                                    .child(format!(":{}", row.line + 1)),
                            )
                    }
                };
                let selected = list.selected == Some(index);
                let is_problem = matches!(list.lines[index], Line::Problem { .. });
                div()
                    .id(index)
                    .w_full()
                    .h(ROW_HEIGHT)
                    .px_1()
                    .child(
                        content
                            .size_full()
                            .px_2()
                            .rounded(px(4.))
                            .when(selected, |content| {
                                content.bg(if focused {
                                    theme.selection
                                } else {
                                    theme.sidebar_accent
                                })
                            }),
                    )
                    .when(is_problem, |line| {
                        line.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| this.click(index, window, cx)),
                        )
                        .on_click(cx.listener(
                            |this, event: &ClickEvent, _, cx| {
                                if event.click_count() == 2 {
                                    this.jump_to_source(cx);
                                }
                            },
                        ))
                    })
            })
            .collect()
    }

    fn render_tab(
        &self,
        which: Which,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::global(cx);
        let count = match which {
            Which::File => self.file.count,
            Which::Project => self.project.count,
        };
        let active = self.which == which;
        h_flex()
            .id(label)
            .h_full()
            .px_2()
            .gap_1()
            .border_b_2()
            .border_color(if active {
                theme.primary
            } else {
                theme.transparent
            })
            .text_color(if active {
                theme.foreground
            } else {
                theme.muted_foreground
            })
            .child(label)
            .child(
                div()
                    .text_color(theme.muted_foreground)
                    .child(count.to_string()),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.show(which, cx)))
    }
}

impl Render for ProblemsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync(cx);
        // As in the Project tool window: with focus and no selected row, the first problem becomes selected.
        if self.focus_handle.is_focused(window) && self.list().selected.is_none() {
            self.list().step(true);
        }
        let theme = Theme::global(cx);
        let content = if self.list().lines.is_empty() {
            div()
                .p_4()
                .text_color(theme.muted_foreground)
                .child(self.note(cx))
                .into_any_element()
        } else {
            let id = match self.which {
                Which::File => "problems-file",
                Which::Project => "problems-project",
            };
            let count = self.list().lines.len();
            let scroll = self.list().scroll.clone();
            div()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list(id, count, cx.processor(Self::render_rows))
                        .size_full()
                        .track_scroll(&scroll),
                )
                .vertical_scrollbar(&scroll)
                .into_any_element()
        };
        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .border_t_1()
            .border_color(theme.sidebar_border)
            .text_size(FONT_SIZE)
            .track_focus(&self.focus_handle)
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &JumpToSource, _, cx| this.jump_to_source(cx)))
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy(cx)))
            .child(
                h_flex()
                    .h(px(32.))
                    .flex_none()
                    .px_3()
                    .gap_3()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Problems"))
                    .child(self.render_tab(Which::File, "File", cx))
                    .child(self.render_tab(Which::Project, "Project", cx)),
            )
            .child(content)
    }
}
