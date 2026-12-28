//! The one table of names: section 2.5 of `docs/specs/actions.md`. The menus and Find Action are made from it, so an
//! action has one name everywhere.

use gpui_kit::{Action, App, Menu, MenuItem, OsAction};
use verstack_editor::actions as editor;

use crate::find_action::FindAction;
use crate::find_bar;
use crate::find_window::Rerun;
use crate::navigate::{
    Back, FindUsages, FindUsagesInFile, Forward, GoToDeclaration, GoToImplementation,
    GoToTypeDeclaration, HighlightUsagesInFile, NextOccurrence, PreviousOccurrence, ShowUsages,
};
use crate::services::{ShowLog, TrustProject};
use crate::tool_window::OpenInRightSplit;
use crate::workspace::{
    ActivateFindToolWindow, ActivateProblemsToolWindow, ActivateProjectToolWindow, CloseAllTabs,
    CloseOtherTabs, CloseTab, CloseWindow, HideActiveToolWindow, JumpToLastToolWindow, New,
    NextSplitter, Open, PreviousSplitter, Quit, ReloadAllFromDisk, Save, SaveAll, SelectIn,
    SelectNextTab, SelectPreviousTab, ShowMinimap, SplitDown, SplitRight,
};

/// An action with its JetBrains name.
pub struct Name {
    pub action: Box<dyn Action>,
    pub name: &'static str,
    /// The menu path ("Edit | Find"), else the place of the action ("Editor").
    pub group: &'static str,
    /// Other names that people type: the names of Sublime Text.
    pub words: &'static [&'static str],
    menu: Option<Item>,
}

#[derive(Clone, Copy, Default)]
struct Item {
    /// A separator comes before the item. Before the first item of a submenu, it comes before the submenu.
    separated: bool,
    os: Option<OsAction>,
}

/// An item of the menu at the path `group`.
fn menu(group: &'static str, name: &'static str, action: impl Action) -> Name {
    Name {
        action: Box::new(action),
        name,
        group,
        words: &[],
        menu: Some(Item::default()),
    }
}

/// An action that no menu shows. `place` tells where it acts.
fn place(place: &'static str, name: &'static str, action: impl Action) -> Name {
    Name {
        menu: None,
        ..menu(place, name, action)
    }
}

impl Name {
    fn separated(mut self) -> Self {
        if let Some(item) = &mut self.menu {
            item.separated = true;
        }
        self
    }

    fn os(mut self, os: OsAction) -> Self {
        if let Some(item) = &mut self.menu {
            item.os = Some(os);
        }
        self
    }

    fn words(mut self, words: &'static [&'static str]) -> Self {
        self.words = words;
        self
    }
}

/// All names, the menu items in the order of the menus.
pub fn table() -> Vec<Name> {
    const FIND: &str = "Edit | Find";
    const USAGES: &str = "Edit | Find Usages";
    const TOOLS: &str = "View | Tool Windows";
    const TABS: &str = "Window | Editor Tabs";
    vec![
        menu("Verstack", "Quit Verstack", Quit),
        // Open… has no key: ⌘O is Go to Class in the JetBrains keymap (decision 2 of window.md).
        menu("File", "New…", New),
        menu("File", "Open…", Open),
        menu("File", "Save", Save).separated(),
        menu("File", "Save All", SaveAll),
        menu("File", "Reload All from Disk", ReloadAllFromDisk),
        menu("File", "Trust Project…", TrustProject).separated(),
        menu("File", "Close Tab", CloseTab)
            .separated()
            .words(&["Close File"]),
        menu("File", "Close Window", CloseWindow),
        // The usual items of macOS, then sections 1 and 3 of `docs/specs/editing.md`, as JetBrains has them. In a
        // text field the first six act on the field: `keymap::edit_in_field`.
        menu("Edit", "Undo", editor::Undo).os(OsAction::Undo),
        menu("Edit", "Redo", editor::Redo).os(OsAction::Redo),
        menu("Edit", "Cut", editor::Cut)
            .separated()
            .os(OsAction::Cut),
        menu("Edit", "Copy", editor::Copy).os(OsAction::Copy),
        menu("Edit", "Paste", editor::Paste).os(OsAction::Paste),
        menu("Edit", "Select All", editor::SelectAll)
            .separated()
            .os(OsAction::SelectAll),
        menu(FIND, "Find…", find_bar::Find).separated(),
        menu(FIND, "Replace…", find_bar::Replace),
        menu(FIND, "Find Next", find_bar::FindNext),
        menu(FIND, "Find Previous", find_bar::FindPrevious),
        menu(
            FIND,
            "Add Selection for Next Occurrence",
            editor::AddSelectionForNextOccurrence,
        )
        .separated()
        .words(&["Quick Add Next"]),
        menu(FIND, "Select All Occurrences", editor::SelectAllOccurrences)
            .words(&["Quick Find All"]),
        menu(USAGES, "Find Usages", FindUsages).words(&["Find References"]),
        menu(USAGES, "Find Usages in File", FindUsagesInFile),
        menu(USAGES, "Highlight Usages in File", HighlightUsagesInFile),
        menu(USAGES, "Show Usages", ShowUsages).words(&["Go to Reference"]),
        menu(USAGES, "Next Occurrence", NextOccurrence).separated(),
        menu(USAGES, "Previous Occurrence", PreviousOccurrence),
        menu(
            "Edit",
            "Duplicate Line or Selection",
            editor::DuplicateLineOrSelection,
        )
        .separated()
        .words(&["Duplicate Line"]),
        menu("Edit", "Delete Line", editor::DeleteLine),
        menu("Edit", "Join Lines", editor::JoinLines),
        menu(TOOLS, "Project", ActivateProjectToolWindow).words(&["Toggle Side Bar"]),
        menu(TOOLS, "Find", ActivateFindToolWindow),
        menu(TOOLS, "Problems", ActivateProblemsToolWindow),
        menu("View", "Quick Documentation", editor::QuickDocumentation).separated(),
        menu("View", "Error Description", editor::ErrorDescription),
        menu("View", "Show Minimap", ShowMinimap).separated(),
        menu("Navigate", "Back", Back).words(&["Jump Back"]),
        menu("Navigate", "Forward", Forward).words(&["Jump Forward"]),
        menu("Navigate", "Go to Declaration or Usages", GoToDeclaration)
            .separated()
            .words(&["Go to Definition"]),
        menu("Navigate", "Go to Implementation(s)", GoToImplementation),
        menu("Navigate", "Go to Type Declaration", GoToTypeDeclaration),
        menu("Navigate", "Select In…", SelectIn)
            .separated()
            .words(&["Reveal in Side Bar"]),
        menu(
            "Navigate",
            "Next Highlighted Error",
            editor::NextHighlightedError,
        )
        .separated(),
        menu(
            "Navigate",
            "Previous Highlighted Error",
            editor::PreviousHighlightedError,
        ),
        menu(
            "Code",
            "Comment with Line Comment",
            editor::CommentWithLineComment,
        )
        .words(&["Toggle Comment"]),
        menu("Code", "Move Line Up", editor::MoveLineUp)
            .separated()
            .words(&["Swap Line Up"]),
        menu("Code", "Move Line Down", editor::MoveLineDown).words(&["Swap Line Down"]),
        menu(TABS, "Split Right", SplitRight),
        menu(TABS, "Split Down", SplitDown),
        menu(TABS, "Goto Next Splitter", NextSplitter).separated(),
        menu(TABS, "Goto Previous Splitter", PreviousSplitter),
        menu(TABS, "Close Other Tabs", CloseOtherTabs).separated(),
        menu(TABS, "Close All Tabs", CloseAllTabs).words(&["Close All Files"]),
        menu("Help", "Find Action…", FindAction),
        // Section 2.3: actions with a JetBrains name and no menu item.
        place("Editor tabs", "Select Next Tab", SelectNextTab).words(&["Next File"]),
        place("Editor tabs", "Select Previous Tab", SelectPreviousTab).words(&["Previous File"]),
        place(
            "Tool windows",
            "Jump to Last Tool Window",
            JumpToLastToolWindow,
        ),
        place(
            "Tool windows",
            "Hide Active Tool Window",
            HideActiveToolWindow,
        ),
        place(
            "Project tool window",
            "Open in Right Split",
            OpenInRightSplit,
        ),
        place("Find tool window", "Rerun", Rerun),
        place("Editor", "Extend Selection", editor::ExtendSelection).words(&["Expand Selection"]),
        place("Editor", "Shrink Selection", editor::ShrinkSelection),
        place("Editor", "Start New Line", editor::StartNewLine).words(&["Insert Line After"]),
        place("Editor", "Unselect Occurrence", editor::UnselectOccurrence),
        place("Editor", "Unindent Line or Selection", editor::Unindent).words(&["Unindent"]),
        place("Find bar", "Match Case", find_bar::ToggleMatchCase),
        place("Find bar", "Words", find_bar::ToggleWords).words(&["Whole Word"]),
        place("Find bar", "Regex", find_bar::ToggleRegex),
        place("Find bar", "In Selection", find_bar::ToggleInSelection),
        place("Find bar", "Replace All", find_bar::ReplaceAll),
        place("Language server", "Show Log", ShowLog),
    ]
}

/// The name of an action, for menus that are not made from the table, such as the tab menu.
pub fn of(action: &dyn Action) -> &'static str {
    table()
        .into_iter()
        .find(|name| name.action.partial_eq(action))
        .map_or_else(|| action.name(), |name| name.name)
}

/// The menu bar. Its menus come in the order of their first item in the table. Show Minimap has a check mark while
/// the minimap is on.
pub fn menus(cx: &App) -> Vec<Menu> {
    let mut menus: Vec<Menu> = Vec::new();
    for name in table() {
        let Some(item) = name.menu else {
            continue;
        };
        let mut path = name.group.split(" | ");
        let top = path.next().unwrap_or_default();
        let ix = match menus.iter().position(|menu| menu.name == top) {
            Some(ix) => ix,
            None => {
                menus.push(Menu::new(top));
                menus.len() - 1
            }
        };
        let mut menu = &mut menus[ix];
        let mut separated = item.separated;
        for sub in path {
            let found = (menu.items.iter())
                .position(|item| matches!(item, MenuItem::Submenu(menu) if menu.name == sub));
            let ix = found.unwrap_or_else(|| {
                if std::mem::take(&mut separated) {
                    menu.items.push(MenuItem::separator());
                }
                menu.items.push(MenuItem::submenu(Menu::new(sub)));
                menu.items.len() - 1
            });
            let MenuItem::Submenu(submenu) = &mut menu.items[ix] else {
                unreachable!("the item at `ix` is a submenu");
            };
            menu = submenu;
        }
        if separated {
            menu.items.push(MenuItem::separator());
        }
        let checked = name.action.partial_eq(&ShowMinimap) && verstack_editor::minimap_shown(cx);
        menu.items.push(MenuItem::Action {
            name: name.name.into(),
            action: name.action,
            os_action: item.os,
            checked,
            disabled: false,
        });
    }
    menus
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use gpui_kit::{Action, TestAppContext};
    use verstack_editor::actions as editor;

    use super::table;
    use crate::find_bar;
    use crate::find_window;
    use crate::new_file;
    use crate::problems_window;
    use crate::services::CompareTextWithRustAnalyzer;
    use crate::tool_window;
    use crate::workspace::FocusEditor;

    /// The actions with a key that Find Action does not list: section 2.3 of `docs/specs/actions.md`.
    fn not_listed() -> Vec<Box<dyn Action>> {
        vec![
            // Caret moves and a selection by one step.
            Box::new(editor::Left),
            Box::new(editor::Right),
            Box::new(editor::Up),
            Box::new(editor::Down),
            Box::new(editor::PreviousWord),
            Box::new(editor::NextWord),
            Box::new(editor::LineStart),
            Box::new(editor::LineEnd),
            Box::new(editor::TextStart),
            Box::new(editor::TextEnd),
            Box::new(editor::PageUp),
            Box::new(editor::PageDown),
            Box::new(editor::SelectLeft),
            Box::new(editor::SelectRight),
            Box::new(editor::SelectUp),
            Box::new(editor::SelectDown),
            Box::new(editor::SelectPreviousWord),
            Box::new(editor::SelectNextWord),
            Box::new(editor::SelectLineStart),
            Box::new(editor::SelectLineEnd),
            Box::new(editor::SelectTextStart),
            Box::new(editor::SelectTextEnd),
            Box::new(editor::SelectPageUp),
            Box::new(editor::SelectPageDown),
            // Keys that type.
            Box::new(editor::Escape),
            Box::new(editor::Enter),
            Box::new(editor::Backspace),
            Box::new(editor::Delete),
            Box::new(editor::DeleteToWordStart),
            Box::new(editor::DeleteToWordEnd),
            Box::new(editor::Tab),
            // The Emoji & Symbols item of macOS.
            Box::new(editor::ShowCharacterPalette),
            // Keys of one list or field.
            Box::new(tool_window::SelectPrevious),
            Box::new(tool_window::SelectNext),
            Box::new(tool_window::Expand),
            Box::new(tool_window::Collapse),
            Box::new(tool_window::JumpToSource),
            Box::new(tool_window::ShowSource),
            Box::new(problems_window::SelectPrevious),
            Box::new(problems_window::SelectNext),
            Box::new(problems_window::JumpToSource),
            Box::new(problems_window::Copy),
            Box::new(find_window::SelectPrevious),
            Box::new(find_window::SelectNext),
            Box::new(find_window::Expand),
            Box::new(find_window::Collapse),
            Box::new(find_window::JumpToSource),
            Box::new(new_file::SelectOther),
            Box::new(new_file::Choose),
            Box::new(find_bar::ReplaceMatch),
            Box::new(find_bar::NextField),
            Box::new(find_bar::Close),
            Box::new(FocusEditor),
            Box::new(crate::chooser::SelectPrevious),
            Box::new(crate::chooser::SelectNext),
            Box::new(crate::chooser::PageUp),
            Box::new(crate::chooser::PageDown),
            Box::new(crate::chooser::Choose),
            Box::new(crate::chooser::Dismiss),
            // A hidden check for developers.
            Box::new(CompareTextWithRustAnalyzer),
        ]
    }

    /// Section 2.5 of `docs/specs/actions.md`. The mistakes: one name for two actions, or two names for one action
    /// (JetBrains issues IJPL-112712 and IJPL-105588), and a new action with a key that the list forgets.
    #[test]
    fn each_action_has_one_name() {
        let names = table();
        let mut seen = HashSet::new();
        for name in &names {
            assert!(
                seen.insert(name.name),
                "two actions have the name {}",
                name.name
            );
            let same = names
                .iter()
                .filter(|other| other.action.partial_eq(&*name.action));
            assert_eq!(same.count(), 1, "{} has two names", name.action.name());
        }
        let app = TestAppContext::single();
        app.update(|cx| {
            crate::keymap::init(cx);
            let not_listed = not_listed();
            let keymap = cx.key_bindings();
            for binding in keymap.borrow().bindings() {
                let action = binding.action();
                let known = (names.iter().map(|name| &*name.action))
                    .chain(not_listed.iter().map(|action| &**action))
                    .any(|known| known.partial_eq(action));
                assert!(known, "{} has a key but no name", action.name());
            }
        });
    }
}
