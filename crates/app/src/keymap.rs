//! The keys and the menus. The keys come from the macOS keymap of JetBrains IDEs: `docs/specs/editor.md`
//! and `docs/specs/window.md`.

use gpui_kit::component::input;
use gpui_kit::*;
use verstack_editor::actions as editor;

use crate::find_bar::{self, KEY_CONTEXT as FIND_BAR};
use crate::new_file;
use crate::problems_window::{self, KEY_CONTEXT as PROBLEMS};
use crate::services::{CompareTextWithRustAnalyzer, TrustProject};
use crate::tool_window::{self, KEY_CONTEXT as TREE};
use crate::workspace::{
    ActivateProblemsToolWindow, ActivateProjectToolWindow, CloseTab, CloseWindow, FocusEditor,
    HideActiveToolWindow, JumpToLastToolWindow, New, NextSplitter, Open, PreviousSplitter, Quit,
    ReloadAllFromDisk, SaveAll, SelectIn, SelectNextTab, SelectPreviousTab, SplitDown, SplitRight,
};

/// Binds all keys, then sets the menus: the menus show the keys that are bound when they are set.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-w", CloseTab, None),
        KeyBinding::new("cmd-shift-w", CloseWindow, None),
        KeyBinding::new("ctrl-right", SelectNextTab, None),
        KeyBinding::new("cmd-shift-]", SelectNextTab, None),
        KeyBinding::new("ctrl-left", SelectPreviousTab, None),
        KeyBinding::new("cmd-shift-[", SelectPreviousTab, None),
        KeyBinding::new("cmd-s", SaveAll, None),
        KeyBinding::new("alt-tab", NextSplitter, None),
        KeyBinding::new("alt-shift-tab", PreviousSplitter, None),
        KeyBinding::new("cmd-1", ActivateProjectToolWindow, None),
        KeyBinding::new("cmd-6", ActivateProblemsToolWindow, None),
        KeyBinding::new("f12", JumpToLastToolWindow, None),
        KeyBinding::new("alt-f1", SelectIn, None),
        KeyBinding::new("alt-cmd-y", ReloadAllFromDisk, None),
        // Hidden: no menu shows it. A check for a desync with the server.
        KeyBinding::new("ctrl-alt-shift-r", CompareTextWithRustAnalyzer, None),
    ]);
    bind_tree_keys(cx);
    bind_problems_keys(cx);
    bind_new_keys(cx);
    bind_editor_keys(cx);
    bind_find_keys(cx);
    cx.set_menus([
        Menu::new("Verstack").items([MenuItem::action("Quit Verstack", Quit)]),
        // Open… has no key: ⌘O is Go to Class in the JetBrains keymap (decision 2).
        Menu::new("File").items([
            MenuItem::action("New…", New),
            MenuItem::action("Open…", Open),
            MenuItem::separator(),
            MenuItem::action("Save All", SaveAll),
            MenuItem::action("Reload All from Disk", ReloadAllFromDisk),
            MenuItem::separator(),
            MenuItem::action("Trust Project…", TrustProject),
            MenuItem::separator(),
            MenuItem::action("Close Tab", CloseTab),
            MenuItem::action("Close Window", CloseWindow),
        ]),
        // The usual items of macOS, then sections 1 and 3 of `docs/specs/editing.md`, as JetBrains has them. In a
        // text field the first six act on the field: `edit_in_field`.
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", editor::Undo, OsAction::Undo),
            MenuItem::os_action("Redo", editor::Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", editor::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", editor::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", editor::Paste, OsAction::Paste),
            MenuItem::separator(),
            MenuItem::os_action("Select All", editor::SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Find").items([
                MenuItem::action("Find…", find_bar::Find),
                MenuItem::action("Replace…", find_bar::Replace),
                MenuItem::action("Find Next", find_bar::FindNext),
                MenuItem::action("Find Previous", find_bar::FindPrevious),
                MenuItem::separator(),
                MenuItem::action(
                    "Add Selection for Next Occurrence",
                    editor::AddSelectionForNextOccurrence,
                ),
                MenuItem::action("Select All Occurrences", editor::SelectAllOccurrences),
            ])),
            MenuItem::separator(),
            MenuItem::action(
                "Duplicate Line or Selection",
                editor::DuplicateLineOrSelection,
            ),
            MenuItem::action("Delete Line", editor::DeleteLine),
            MenuItem::action("Join Lines", editor::JoinLines),
        ]),
        Menu::new("View").items([
            MenuItem::submenu(Menu::new("Tool Windows").items([
                MenuItem::action("Project", ActivateProjectToolWindow),
                MenuItem::action("Problems", ActivateProblemsToolWindow),
            ])),
            MenuItem::separator(),
            MenuItem::action("Quick Documentation", editor::QuickDocumentation),
            MenuItem::action("Error Description", editor::ErrorDescription),
        ]),
        Menu::new("Navigate").items([
            MenuItem::action("Select In…", SelectIn),
            MenuItem::separator(),
            MenuItem::action("Next Highlighted Error", editor::NextHighlightedError),
            MenuItem::action(
                "Previous Highlighted Error",
                editor::PreviousHighlightedError,
            ),
        ]),
        Menu::new("Code").items([
            MenuItem::action("Comment with Line Comment", editor::CommentWithLineComment),
            MenuItem::separator(),
            MenuItem::action("Move Line Up", editor::MoveLineUp),
            MenuItem::action("Move Line Down", editor::MoveLineDown),
        ]),
        Menu::new("Window").items([MenuItem::submenu(Menu::new("Editor Tabs").items([
            MenuItem::action("Split Right", SplitRight),
            MenuItem::action("Split Down", SplitDown),
            MenuItem::separator(),
            MenuItem::action("Goto Next Splitter", NextSplitter),
            MenuItem::action("Goto Previous Splitter", PreviousSplitter),
        ]))]),
    ]);
}

/// The Edit menu sends the actions of the editor. Below `element`, in a text field of the kit, they become the
/// actions of the field, so that they do not act on the text behind the field.
pub fn edit_in_field<E: InteractiveElement>(element: E) -> E {
    element
        .on_action(|_: &editor::Undo, window, cx| window.dispatch_action(Box::new(input::Undo), cx))
        .on_action(|_: &editor::Redo, window, cx| window.dispatch_action(Box::new(input::Redo), cx))
        .on_action(|_: &editor::Cut, window, cx| window.dispatch_action(Box::new(input::Cut), cx))
        .on_action(|_: &editor::Copy, window, cx| window.dispatch_action(Box::new(input::Copy), cx))
        .on_action(|_: &editor::Paste, window, cx| {
            window.dispatch_action(Box::new(input::Paste), cx)
        })
        .on_action(|_: &editor::SelectAll, window, cx| {
            window.dispatch_action(Box::new(input::SelectAll), cx)
        })
}

/// Section 2.1 and 2.3 of `docs/specs/window.md`.
fn bind_tree_keys(cx: &mut App) {
    let context = Some(TREE);
    cx.bind_keys([
        KeyBinding::new("up", tool_window::SelectPrevious, context),
        KeyBinding::new("down", tool_window::SelectNext, context),
        KeyBinding::new("right", tool_window::Expand, context),
        KeyBinding::new("left", tool_window::Collapse, context),
        KeyBinding::new("enter", tool_window::JumpToSource, context),
        KeyBinding::new("f4", tool_window::JumpToSource, context),
        KeyBinding::new("cmd-down", tool_window::JumpToSource, context),
        KeyBinding::new("cmd-enter", tool_window::ShowSource, context),
        KeyBinding::new("shift-enter", tool_window::OpenInRightSplit, context),
        KeyBinding::new("cmd-n", New, context),
        KeyBinding::new("escape", FocusEditor, context),
        KeyBinding::new("shift-escape", HideActiveToolWindow, context),
    ]);
}

/// The list of New… (section 2.7).
fn bind_problems_keys(cx: &mut App) {
    let context = Some(PROBLEMS);
    cx.bind_keys([
        KeyBinding::new("up", problems_window::SelectPrevious, context),
        KeyBinding::new("down", problems_window::SelectNext, context),
        KeyBinding::new("enter", problems_window::JumpToSource, context),
        KeyBinding::new("f4", problems_window::JumpToSource, context),
        KeyBinding::new("cmd-c", problems_window::Copy, context),
        KeyBinding::new("escape", FocusEditor, context),
        KeyBinding::new("shift-escape", HideActiveToolWindow, context),
    ]);
}

fn bind_new_keys(cx: &mut App) {
    let context = Some(new_file::KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("up", new_file::SelectOther, context),
        KeyBinding::new("down", new_file::SelectOther, context),
        KeyBinding::new("enter", new_file::Choose, context),
    ]);
}

fn bind_editor_keys(cx: &mut App) {
    let context = Some(verstack_editor::KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("left", editor::Left, context),
        KeyBinding::new("ctrl-b", editor::Left, context),
        KeyBinding::new("right", editor::Right, context),
        KeyBinding::new("ctrl-f", editor::Right, context),
        KeyBinding::new("up", editor::Up, context),
        KeyBinding::new("ctrl-p", editor::Up, context),
        KeyBinding::new("down", editor::Down, context),
        KeyBinding::new("ctrl-n", editor::Down, context),
        KeyBinding::new("alt-left", editor::PreviousWord, context),
        KeyBinding::new("alt-right", editor::NextWord, context),
        KeyBinding::new("cmd-left", editor::LineStart, context),
        KeyBinding::new("home", editor::LineStart, context),
        KeyBinding::new("ctrl-a", editor::LineStart, context),
        KeyBinding::new("cmd-right", editor::LineEnd, context),
        KeyBinding::new("end", editor::LineEnd, context),
        KeyBinding::new("ctrl-e", editor::LineEnd, context),
        KeyBinding::new("cmd-home", editor::TextStart, context),
        KeyBinding::new("cmd-end", editor::TextEnd, context),
        KeyBinding::new("pageup", editor::PageUp, context),
        KeyBinding::new("pagedown", editor::PageDown, context),
        KeyBinding::new("shift-left", editor::SelectLeft, context),
        KeyBinding::new("ctrl-shift-b", editor::SelectLeft, context),
        KeyBinding::new("shift-right", editor::SelectRight, context),
        KeyBinding::new("ctrl-shift-f", editor::SelectRight, context),
        KeyBinding::new("shift-up", editor::SelectUp, context),
        KeyBinding::new("ctrl-shift-p", editor::SelectUp, context),
        KeyBinding::new("shift-down", editor::SelectDown, context),
        KeyBinding::new("ctrl-shift-n", editor::SelectDown, context),
        KeyBinding::new("alt-shift-left", editor::SelectPreviousWord, context),
        KeyBinding::new("alt-shift-right", editor::SelectNextWord, context),
        KeyBinding::new("cmd-shift-left", editor::SelectLineStart, context),
        KeyBinding::new("shift-home", editor::SelectLineStart, context),
        KeyBinding::new("ctrl-shift-a", editor::SelectLineStart, context),
        KeyBinding::new("cmd-shift-right", editor::SelectLineEnd, context),
        KeyBinding::new("shift-end", editor::SelectLineEnd, context),
        KeyBinding::new("ctrl-shift-e", editor::SelectLineEnd, context),
        KeyBinding::new("cmd-shift-home", editor::SelectTextStart, context),
        KeyBinding::new("cmd-shift-end", editor::SelectTextEnd, context),
        KeyBinding::new("shift-pageup", editor::SelectPageUp, context),
        KeyBinding::new("shift-pagedown", editor::SelectPageDown, context),
        KeyBinding::new("cmd-a", editor::SelectAll, context),
        KeyBinding::new("alt-up", editor::ExtendSelection, context),
        KeyBinding::new("alt-down", editor::ShrinkSelection, context),
        KeyBinding::new("escape", editor::Escape, context),
        KeyBinding::new("enter", editor::Enter, context),
        KeyBinding::new("backspace", editor::Backspace, context),
        KeyBinding::new("shift-backspace", editor::Backspace, context),
        KeyBinding::new("delete", editor::Delete, context),
        KeyBinding::new("alt-backspace", editor::DeleteToWordStart, context),
        KeyBinding::new("alt-delete", editor::DeleteToWordEnd, context),
        KeyBinding::new("tab", editor::Tab, context),
        KeyBinding::new("shift-tab", editor::Unindent, context),
        KeyBinding::new("cmd-c", editor::Copy, context),
        KeyBinding::new("cmd-x", editor::Cut, context),
        KeyBinding::new("cmd-v", editor::Paste, context),
        KeyBinding::new("cmd-z", editor::Undo, context),
        KeyBinding::new("cmd-shift-z", editor::Redo, context),
        KeyBinding::new("ctrl-cmd-space", editor::ShowCharacterPalette, context),
        // Sections 2 and 3 of `docs/specs/editing.md`.
        KeyBinding::new("cmd-/", editor::CommentWithLineComment, context),
        KeyBinding::new("cmd-d", editor::DuplicateLineOrSelection, context),
        KeyBinding::new("cmd-backspace", editor::DeleteLine, context),
        KeyBinding::new("alt-shift-up", editor::MoveLineUp, context),
        KeyBinding::new("alt-shift-down", editor::MoveLineDown, context),
        KeyBinding::new("shift-enter", editor::StartNewLine, context),
        KeyBinding::new("ctrl-shift-j", editor::JoinLines, context),
        // Section 1.11 of `docs/specs/editing.md`.
        KeyBinding::new("ctrl-g", editor::AddSelectionForNextOccurrence, context),
        KeyBinding::new("ctrl-shift-g", editor::UnselectOccurrence, context),
        KeyBinding::new("ctrl-cmd-g", editor::SelectAllOccurrences, context),
        // Section 4 of `docs/specs/diagnostics.md`.
        KeyBinding::new("f2", editor::NextHighlightedError, context),
        KeyBinding::new("shift-f2", editor::PreviousHighlightedError, context),
        KeyBinding::new("cmd-f1", editor::ErrorDescription, context),
        // Section 9 of `docs/specs/diagnostics.md`.
        KeyBinding::new("f1", editor::QuickDocumentation, context),
        KeyBinding::new("ctrl-j", editor::QuickDocumentation, context),
    ]);
}

/// Section 1.1 of `docs/specs/editing.md`. The keys of a field are bound below the context of the input of the kit,
/// so that they win over its own ⏎, ↑, ↓, ⇥ and ⎋.
fn bind_find_keys(cx: &mut App) {
    let field = Some("FindField > Input");
    let replace = Some("ReplaceField > Input");
    let input = Some("FindBar > Input");
    let bar = Some(FIND_BAR);
    cx.bind_keys([
        // The tab handles these, so they work in the text and in the bar.
        KeyBinding::new("cmd-f", find_bar::Find, None),
        KeyBinding::new("cmd-r", find_bar::Replace, None),
        KeyBinding::new("cmd-g", find_bar::FindNext, None),
        KeyBinding::new("cmd-shift-g", find_bar::FindPrevious, None),
        KeyBinding::new("enter", find_bar::FindNext, field),
        KeyBinding::new("down", find_bar::FindNext, field),
        KeyBinding::new("shift-enter", find_bar::FindPrevious, field),
        KeyBinding::new("up", find_bar::FindPrevious, field),
        KeyBinding::new("enter", find_bar::ReplaceMatch, replace),
        KeyBinding::new("tab", find_bar::NextField, input),
        KeyBinding::new("escape", find_bar::Close, input),
        KeyBinding::new("escape", find_bar::Close, bar),
        KeyBinding::new("cmd-alt-enter", find_bar::ReplaceAll, bar),
        KeyBinding::new("ctrl-alt-c", find_bar::ToggleMatchCase, bar),
        KeyBinding::new("ctrl-alt-w", find_bar::ToggleWords, bar),
        KeyBinding::new("ctrl-alt-x", find_bar::ToggleRegex, bar),
    ]);
}
