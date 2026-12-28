//! New… ⌘N (section 2.7 of `docs/specs/window.md`): a list chooses File or Directory, then a field asks for the
//! name. Verstack makes an empty file or an empty folder, and it never replaces a file or a folder that exists.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, IconName, Theme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_project::{self as project, Format, LineEnding, WriteError};

use crate::documents::reason;

/// The key context of the list.
pub const KEY_CONTEXT: &str = "NewList";

// ↑ and ↓ both select the other row: the list has two.
gpui_kit::actions!(new_file, [SelectOther, Choose]);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Directory,
}

/// The file or the folder was made. The folder is the one that the field writes into.
pub struct Created {
    pub folder: PathBuf,
    pub path: PathBuf,
    pub kind: Kind,
}

/// The content of the New dialog: first the list, then the name field.
pub struct NewEntry {
    folder: PathBuf,
    /// The selected row of the list. File is selected first, so ⌘N ⏎ gives the name field.
    selected: Kind,
    /// `None` while the list shows.
    kind: Option<Kind>,
    list: FocusHandle,
    input: Entity<InputState>,
    error: Option<SharedString>,
    /// A write runs, so a second ⏎ does nothing.
    busy: bool,
    _subscription: Subscription,
}

impl EventEmitter<Created> for NewEntry {}

impl NewEntry {
    pub fn new(folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        // A new name makes the old reason wrong.
        let subscription = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && this.error.take().is_some() {
                cx.notify();
            }
        });
        Self {
            folder,
            selected: Kind::File,
            kind: None,
            list: cx.focus_handle(),
            input,
            error: None,
            busy: false,
            _subscription: subscription,
        }
    }

    /// The focus of the list, which shows first.
    pub fn focus_handle(&self) -> FocusHandle {
        self.list.clone()
    }

    pub fn title(&self) -> &'static str {
        match self.kind {
            None => "New",
            Some(Kind::File) => "New File",
            Some(Kind::Directory) => "New Directory",
        }
    }

    /// A write runs. Then the dialog must not close: the file would appear after a cancel.
    pub fn busy(&self) -> bool {
        self.busy
    }

    fn choose(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.kind = Some(kind);
        self.input.read(cx).focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// ⏎ of the dialog: in the list it chooses the selected row. In the field it checks the name, then writes on a
    /// background thread.
    pub fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.kind else {
            return self.choose(self.selected, window, cx);
        };
        if self.busy {
            return;
        }
        let name = self.input.read(cx).value().trim().to_owned();
        let path = match target(&self.folder, &name) {
            Ok(path) => path,
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
                return;
            }
        };
        self.busy = true;
        let created = cx.background_spawn({
            let (folder, path) = (self.folder.clone(), path.clone());
            async move { create(&folder, &path, &name, kind) }
        });
        cx.spawn(async move |this, cx| {
            let created = created.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                cx.notify();
                match created {
                    Ok(()) => cx.emit(Created {
                        folder: this.folder.clone(),
                        path,
                        kind,
                    }),
                    Err(error) => this.error = Some(error.into()),
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for NewEntry {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::global(cx);
        if self.kind.is_none() {
            let rows = [
                (Kind::File, IconName::File, "File"),
                (Kind::Directory, IconName::Folder, "Directory"),
            ]
            .map(|(kind, icon, label)| {
                h_flex()
                    .id(label)
                    .h(px(24.))
                    .px_2()
                    .gap_1()
                    .rounded(px(4.))
                    .when(kind == self.selected, |row| row.bg(theme.selection))
                    .child(Icon::new(icon).size_4().text_color(theme.muted_foreground))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| this.choose(kind, window, cx)))
            });
            return v_flex()
                .key_context(KEY_CONTEXT)
                .track_focus(&self.list)
                .on_action(cx.listener(|this, _: &SelectOther, _, cx| {
                    this.selected = match this.selected {
                        Kind::File => Kind::Directory,
                        Kind::Directory => Kind::File,
                    };
                    cx.notify();
                }))
                .on_action(cx.listener(|this, _: &Choose, window, cx| {
                    this.choose(this.selected, window, cx)
                }))
                .children(rows)
                .into_any_element();
        }
        v_flex()
            .map(crate::keymap::edit_in_field)
            .gap_2()
            .child(Input::new(&self.input))
            .when_some(self.error.clone(), |field, error| {
                field.child(div().text_sm().text_color(theme.danger).child(error))
            })
            .into_any_element()
    }
}

/// The path of the new file or folder in `folder`. The name cannot leave the folder: it cannot start with "/", and
/// no part of it can be "." or "..". `a/b.rs` puts it into the folder `a`.
fn target(folder: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.starts_with('/') {
        return Err("The name cannot start with “/”.".into());
    }
    let mut path = folder.to_path_buf();
    // An empty part also comes from "a//b" and from "a/".
    for part in name.split('/') {
        if part.trim().is_empty() {
            return Err("Enter a name.".into());
        }
        if part == "." || part == ".." {
            return Err(format!("The name cannot have the part “{part}”."));
        }
        path.push(part);
    }
    Ok(path)
}

/// Makes an empty file or folder at `path` in `folder`, and the folders of the name that do not exist. It blocks: run
/// it on a background thread. It makes no folder above the name: if `folder` was deleted or moved, nothing appears on
/// disk. It never replaces what exists: not a name in another case on a file system that ignores case, not a link,
/// not a file that another program makes at the same moment.
fn create(folder: &Path, path: &Path, name: &str, kind: Kind) -> Result<(), String> {
    let failed = |error: io::Error| format!("Cannot create “{name}”: {}.", reason(&error));
    let exists = || format!("“{name}” already exists");
    // One `create_dir` for each folder of the name, from the top. Unlike `create_dir_all`, it fails if `folder` is
    // gone. A folder that is there, also through a link, is good.
    let folders: Vec<&Path> = (path.ancestors().skip(1))
        .take_while(|dir| *dir != folder)
        .collect();
    for dir in folders.into_iter().rev() {
        match fs::create_dir(dir) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && dir.is_dir() => {}
            Err(error) => return Err(failed(error)),
        }
    }
    // `write` follows a link, and puts its temporary file next to the target before it refuses.
    if fs::symlink_metadata(path).is_ok() {
        return Err(exists());
    }
    let format = Format {
        line_ending: LineEnding::Lf,
        bom: false,
    };
    let made = match kind {
        Kind::File => match project::write(path, [""], format, None) {
            Ok(_) => Ok(()),
            Err(WriteError::Changed) => Err(io::ErrorKind::AlreadyExists.into()),
            Err(WriteError::Io(error)) => Err(error),
        },
        Kind::Directory => fs::create_dir(path),
    };
    match made {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(exists()),
        made => made.map_err(failed),
    }
}

#[cfg(test)]
mod tests;
