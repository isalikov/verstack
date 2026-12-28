# Find Action

Item C of stage 2 in the [roadmap](../ROADMAP.md), done. The crate `app` owns it; the match is `Matcher` in `text`. Not checked: ⇧⌘A with the Russian input source, ⏎ during a composition, and the grey items of the macOS menus (the driver does not show the menu bar). Keys are from the macOS keymap of JetBrains [KM]. We did not run a JetBrains IDE, Sublime Text or Zed for this spec.

Marks: **Proposal**: our decision, not a fact of another product. **Later**: not in item C. Codes in square brackets point to "Sources".

## Purpose

The person runs any action by its name and learns its key, without the mouse and without the menus. ⇧⌘A opens the list, as Find Action does in JetBrains. ⇧⌘P (⌘⇧P in the roadmap) opens the same list, as the Command Palette does in Sublime Text and VS Code [VS]. The JetBrains keymap gives ⇧⌘P no action [KM], so the two keys do not conflict. The same popup later chooses one declaration of many (step 4) and shows Search Everywhere (stage 3), so its common parts are in section 3.

## 1. What others do

- **JetBrains.** Find Action ⇧⌘A finds each action by its name, also an action without a menu item or a key. A row shows the shortcut. A synonym finds an action: "toggle presentation mode" finds Enter Presentation Mode. The person can add an abbreviation in the keymap, and ⌥⏎ on a row assigns a shortcut [SE]. Find Action is one scope of Search Everywhere [SE]. Users asked to sort often used actions higher, and the issue is fixed [I131568].
- **Sublime Text.** Since build 3154, terms separated by spaces match on their own: "hw" and "w h" find "Hello World", "wh" does not [ST3154]. For each typed text it remembers the chosen command, and the palette opens with the last text and command selected [ST16052]. Often used commands come first [ST11016].
- **Zed.** The command palette sorts by the history of the person by default (`command_palette.use_command_history`) [ZS].

Lessons from the JetBrains tracker:

| Issue | What happened | Lesson |
|---|---|---|
| [I112712], [I105588] | One action had two names in the menu and in Find Action; two rows had one name. | One name per action, everywhere, and a group on each row. |
| [I42650], [I125044] | An action from Find Action did not act on the editor, or was grey only there. | Run and test each action on the element that had focus before the list. |
| [I137392] | Enter Full Screen did nothing from Find Action. | Close the list first, then run. |
| [I143884] | After fast typing, another row than the expected one was selected. | ⏎ runs the first row of the current text. |
| [I125011] | From the Help menu, the typed text went into the editor. | The field gets the focus also when the menu opens the list. |
| [I120011] | Since macOS 10.14.4, the second ⇧⌘A opened a search in Terminal: a Services key of macOS. | Check ⇧⌘A twice on this Mac. |

## 2. Behaviour

### 2.1 Keys and focus

| Key or mouse | Result |
|---|---|
| ⇧⌘A, ⇧⌘P, Help \| Find Action… | Opens the list. The field has the focus and shows the last text, selected, so that typing replaces it. The action that ran last is the first row (proposal, as [ST16052]). |
| type | The rows follow the text in the next frame. The first row that can run becomes selected. |
| ↑, ↓, ⇞, ⇟ | Select another row. Grey rows are skipped. After the last row comes the first. |
| ⏎, a click on a row | Closes the list, gives the focus back, then runs the action. |
| ⎋, a click outside the list | Closes the list and gives the focus back. One ⎋ is enough (proposal). |
| ⇧⌘A or ⇧⌘P in the list | Selects the text of the field (proposal). |

- **The element that had focus.** The list remembers it when it opens. If no element had focus, it takes the active editor, else the window. If that element is gone when the list closes, the focus goes to the active editor, else to the window.
- **Run.** ⏎ removes the list, focuses the element, and runs the action in the next step. Thus an action can show a question (Q2 of window.md), open a dialog or close the window.
- **Other keys** do nothing while the list is open, so that ⌘W does not close a tab behind it (proposal). The field takes typing, ⌘A, ⌘C, ⌘V, ⌘X and ⌘Z. ⌘Q still quits.
- Find Action… goes into the Help menu with its key, as in JetBrains [I125011].

### 2.2 Rows

A row shows, from left to right: the name, its group in a muted colour, and the keys at the right edge. The group is the menu path ("Edit | Find"), else the place of the action ("Project tool window", "Editor").

**Keys.** A row shows all keys that run the action on the element that had focus, in the order of the keymap. The first one is the main key, and it is the key of the menu (2.5). The symbols are in the order of the macOS menu: ⌃⌥⇧⌘. Select Next Tab shows "⇧⌘] ⌃→". A row whose action has no key there shows no key.

**Grey rows.** An action that cannot run on that element is grey (2.5). Grey rows come after all others. ↑, ↓ and ⏎ skip them, and a click does nothing. We show them, because a hidden action makes the person think that it does not exist. The menu of macOS greys the same actions.

### 2.3 Which actions

In the list: each action that has a name in the table of names (2.5). These are all menu items and the actions that have a JetBrains name but no menu item: for example Select Next Tab, Jump to Last Tool Window, Hide Active Tool Window, Open in Right Split, Extend Selection, Shrink Selection, Start New Line, Unselect Occurrence, Show Log.

Not in the list (proposal):

| Kind | Examples | Why |
|---|---|---|
| Caret moves and a selection by one step | ←, ⌥→, ⌘←, ⇞, ⇧← | The key is faster, and the list cannot point to a place. JetBrains lists them. |
| Keys that type | ⏎, ⌫, ⌦, ⇥ | The same. |
| Keys of one list or field | ↑ and → in the tree, ⏎ in New…, ⇥ in the find bar | They work only there. |
| Find Action itself | | It would open the list again. |
| Hidden checks | Compare Text with rust-analyzer ⌃⌥⇧R | For developers. No menu shows it. |
| Actions of GPUI Kit | its fields, lists and dialogs | They are not actions of Verstack. |

### 2.4 Match and order

Proposal. The match ignores case.

1. The text splits at spaces into terms. Each term must match the name, the group or a search word of the action. The order of the terms does not matter [ST3154].
2. A term matches in one of three ways, the best first:
   1. the start of a word: "dup" finds Duplicate Line or Selection;
   2. the starts of words, one letter or more of each, in their order, with words between them: "sa" and "savall" find Save All, "clc" finds Comment with Line Comment;
   3. a part of a word: "plic".
3. There is no other fuzzy match: "dpl" finds nothing. Completion uses the same code (completion.md, section 4). Fewer wrong rows come, and the same rule later serves Search Everywhere with many thousands of names.
4. **Order.** First the names that start with the whole text. Then the rows where each term matches the name, before the rows where a term matches only the group or a search word: "next tab" with two splits gives Select Next Tab before Goto Next Splitter. Then by the worst way of all terms: start of a word, then starts of words, then a part. Then the actions that the person ran from the list, the last one first [I131568] [ZS]. Then by name. Grey rows last.
5. **Empty text.** First "Recent", the last 5 actions that ran from the list, the last one first. Then all other actions by name, under "Other actions": the List of the kit gives each section the height of the first heading. The history lasts until Verstack quits; a history that stays after a quit is Later.
6. **Marks.** The matched letters of the name have the highlight colour of lists in the theme. If a term matched only a search word, the row shows that word in the muted colour after the name, with its marks.
7. **Search words** are other names of an action that people type. They are the names of Sublime Text, so that the owner finds the JetBrains name: "Toggle Comment" finds Comment with Line Comment, "Swap Line Up" finds Move Line Up, "Quick Add Next" finds Add Selection for Next Occurrence. A row always shows the JetBrains name.

**Nothing matches.** The list shows "No actions match “‹text›”." and ⏎ does nothing. If only grey rows match, they show, and ⏎ does nothing too.

### 2.5 One source for names, keys and state

The menu, the list and the keys never differ, because each has one source:

| What | Source |
|---|---|
| Name and group | One table in `app`: the action, its JetBrains name, its group, its search words. The menus and the list are made from it. A name is in it once. |
| Keys and their order | The keymap of GPUI, as `keymap.rs` binds it. |
| Can it run | The dispatch path of GPUI for the element that had focus. |

Facts of GPUI 0.3.0 that this needs:

- `App::all_action_names` gives the names of all registered action types, also those of GPUI Kit, and no JetBrains names. So it is not the source of the list. A test can use it: each action of Verstack that has a key has a name, or is on the "not in the list" table (proposal). This catches a new action that the list forgets.
- `Window::bindings_for_action_in` gives the bindings of an action for a focus handle, in the order of the keymap. The list asks it for the element that had focus.
- The macOS menu shows one key per item. GPUI chooses it when the menus are set: the first binding of the action that fits the editor, else the first binding at all (`create_menu_item` in `gpui_platform_macos`). Other helpers of GPUI and the `Kbd` of the kit show the last binding (`highest_precedence_binding_for_action`). The list follows the menu: the first binding is the main key. So `keymap.rs` binds the main JetBrains key of each action first. Today it binds ⌃→ before ⇧⌘] for Select Next Tab, and JetBrains lists ⇧⌘] first [KM]: change the order.
- The macOS menu greys an item when no handler of the action is on the dispatch path of the focused element and no global handler exists (`init_app_menus`, `App::is_action_available`). The list asks the same with `Window::is_action_available_in` for the element that had focus. GPUI answers it from the last frame; the element is drawn behind the list, so the answer is current.
- GPUI does not know that nothing is there to undo, or that no tab is open. Proposal: a view registers the handler of an action only while the action can run. Then the menu greys it, the list greys it, and its key does nothing. Start with Close Tab, Close Other Tabs, Close All Tabs, Split Right, Split Down, Select Next Tab, Select Previous Tab, Goto Next Splitter, Goto Previous Splitter and Select In. Undo and Redo keep their handlers always: a handler comes with a frame, and ⌘Z must work also before the next frame. So they are never grey in an editor.

### 2.6 Size and place

Proposal. The list stands at the top centre of the window, 80 px below the top of its content, over the tab row and the first lines of text. It is 600 px wide; in a window narrower than 640 px it is the width of the window less 40 px. It shows at most 12 rows and then scrolls. Its top edge stays fixed when the number of rows changes, so the field does not move. Only the visible rows are drawn.

## 3. The common list for later features

Find Action, the choice of a declaration (step 4) and Search Everywhere (stage 3) use one part of `app`, the **chooser** (`chooser.rs`). It has two layers. `Rows` are the rows with their selection, keys, marks, grey rows and mouse, without a field and a frame: completion can take them, with the editor as the field. `Chooser` puts a field above them. Each use puts it into its frame: Find Action into the dialog of the kit, whose layer is not inside the window view, so that the other keys of 2.1 find no handler. Today the chooser has only what Find Action uses: no results that come later, no place at the caret.

| The chooser gives | Each use gives |
|---|---|
| A field, the rows that are visible, the keys and the mouse of 2.1, the place and size of 2.6 or a place that the use names | Where it stands: the top centre, or at the caret for a declaration, as JetBrains does |
| The focus: remember, give back, run the choice after the list is gone | What a chosen row does |
| The match, the order and the marks of 2.4, without GPUI types, so a test needs no window | The texts and search words of each row, and its own extra order, for example the path of a file |
| Recent choices first | Where the history is kept |
| Results that come later: the old rows stay until the new rows come; "Searching…" after 300 ms; ⏎ waits for the result of the current text [I143884] | A search that can run in the background |
| Grey rows that keys skip; the empty text | Which rows are grey; the noun of the empty text ("actions", "declarations") |
| A row: main text with marks, a muted detail, a text at the right edge | The detail (group, path) and the right text (key, line) |

## 4. What we take from GPUI Kit 1.1.0, and what we write

- **Command** (the command palette of the kit, `gpui-component-1.1.0/src/command/`) has a field, groups with headings, rows drawn when visible, ↑ and ↓ that wrap and skip disabled rows, and the key of each item. We do not take it as it is:
  - it matches only a part of the label or of a keyword, with no word starts, no first letters and no order by quality;
  - it marks only that part;
  - it looks up the key in its own focus, not in the element behind it, and shows the last binding;
  - it sends the action to its own focus;
  - its ⎋ first clears the text.
- **List** with a delegate (`gpui-component-1.1.0/src/list/`) has a search field, a search that can be a background task, sections, rows of one height drawn when visible, disabled rows that the keys skip, views for empty, loading and the first state, and confirm and cancel. Its ⏎ confirms the first row of the newest search, and its ⎋ cancels at once. The chooser uses it without its search field: a searchable List shows a spinner in the field after each key, and completion needs the rows without a field. Our own field above the List has the keys of 2.1.
- We also take the popup frame (the dialog of the kit), the input field, `Kbd` to draw a key, and the theme colour `list_highlight_foreground` for the marks.
- We write: the table of names, the match, the order and the marks, the rows, the focus and the run, the block of other keys, the history.

## 5. Edges

- **Russian input.** ⇧⌘A and ⇧⌘P must work with the Russian input source. Russian letters match no English name. A match as if the text were typed in the English layout is Later.
- **Input method.** ⏎ during a composition ends the composition and runs nothing.
- **A native question is open.** The window gets no keys, so the list does not open.
- **Opened from the find bar or New….** The actions run there: Match Case toggles in the find bar.
- **A window without a project or tabs.** The actions for tabs and splits are grey.

## Contract

`app` owns all of it: the table of names, the menus made from it, the list, the chooser, the history.

- The keymap binds the main JetBrains key of each action first (2.5).
- Close Other Tabs and Close All Tabs are items of the tab menu today, not actions. They become actions, so that the list has them ([PRODUCT.md](../PRODUCT.md), principle 6).
- Views register the handlers of the actions in 2.5 only while those actions can run. `editor` does not change.
- The match has no GPUI types, so `index` can take it in stage 3.

## Done when

Start `mise run dev /tmp/vs` with the test folders of window.md.

1. ⇧⌘A and ⇧⌘P open the list in the editor, in the tree and in an empty window. Help | Find Action… opens it, and typed text goes into the field.
2. "sa" shows Save All first, with ⌘S. "line dup" shows Duplicate Line or Selection, with ⌘D. "clc" shows Comment with Line Comment, with ⌘/. The matched letters have the highlight colour. "Toggle Comment" finds Comment with Line Comment.
3. Select a word in `a.txt`, then ⇧⌘A, "dup", ⏎: that editor duplicates the word, and the focus is back in it. ⇧⌘A, ⎋: the focus is back where it was.
4. With the focus in the tree, "comment" shows Comment with Line Comment grey and last, and ⏎ does nothing. The Code menu shows it grey too. Close all tabs: Close Tab is grey in the list and in the File menu.
5. "next tab" shows Select Next Tab with "⇧⌘] ⌃→".
6. Type "split" and run Split Right from the list. ⇧⌘A shows "split", selected. Delete it: Split Right is first under "Recent".
7. ⇧⌘A, ⎋, ⇧⌘A: the list opens both times [I120011]. With the Russian input source, ⇧⌘A opens the list.
8. "xyz" shows "No actions match “xyz”.".
9. Make a conflict in `a.txt` (check 11 of window.md). Run Close Tab from the list: question Q2 shows, and the list is gone.
10. ⌘W while the list is open: no tab closes.

## Sources

- [KM] JetBrains keymap reference, macOS (Find Action… ⇧⌘A; no action on ⇧⌘P; Select Next Tab ⇧⌘], ⌃→): https://www.jetbrains.com/help/idea/llms-keymap-macos.md
- [SE] JetBrains, Search everywhere (Find Action, synonyms, abbreviations, ⌥⏎ assigns a shortcut): https://www.jetbrains.com/help/idea/searching-everywhere.html
- [VS] VS Code, user interface, Command Palette ⇧⌘P: https://code.visualstudio.com/docs/getstarted/userinterface
- [ZS] Zed, all settings, `command_palette.use_command_history`: https://zed.dev/docs/reference/all-settings
- [ST3154] Sublime Text forum, dev build 3154, by the developer: https://forum.sublimetext.com/t/dev-build-3154/33286
- [ST16052] Sublime Text forum, the history of the command palette: https://forum.sublimetext.com/t/is-there-a-command-palette-history/16052
- [ST11016] Sublime Text forum, the order of the command palette: https://forum.sublimetext.com/t/few-questions-about-command-palette-sublime-commands/11016
- JetBrains issues: [I131568](https://youtrack.jetbrains.com/issue/IJPL-131568), [I112712](https://youtrack.jetbrains.com/issue/IJPL-112712), [I105588](https://youtrack.jetbrains.com/issue/IJPL-105588), [I42650](https://youtrack.jetbrains.com/issue/IJPL-42650), [I125044](https://youtrack.jetbrains.com/issue/IJPL-125044), [I137392](https://youtrack.jetbrains.com/issue/IJPL-137392), [I143884](https://youtrack.jetbrains.com/issue/IJPL-143884), [I125011](https://youtrack.jetbrains.com/issue/IJPL-125011), [I120011](https://youtrack.jetbrains.com/issue/IJPL-120011).
- GPUI 0.3.0 and GPUI Kit 1.1.0 in `~/.cargo/registry/src`: `gpui-0.3.0/src/app.rs` (`all_action_names`, `is_action_available`), `src/window.rs` (`bindings_for_action_in`, `is_action_available_in`, `highest_precedence_binding_for_action`), `src/platform/app_menu.rs` (`init_app_menus`), `gpui_platform_macos-0.3.0/src/platform.rs` (`create_menu_item`), `gpui-component-1.1.0/src/command/`, `src/list/`, `src/kbd.rs`, `src/label.rs`.

**Not found or not checked:**

- JetBrains: whether Find Action shows disabled actions or has a checkbox for them, what a second ⇧⌘A does today, how it matches first letters and orders rows, and the size and place of the popup. Its documentation does not say. A blog post of 2012 says that a second press widened the search to actions without a menu item: https://blog.jetbrains.com/idea/2012/02/want-more-from-intellij-idea-press-the-same-shortcut-again/
- Sublime Text: its official documentation has no page about the Command Palette. The facts come from its forum.
- Whether the Services key ⇧⌘A of macOS reaches a GPUI program without a Services menu: not tried.
- Whether the kit List can show grey rows after the others and keep a fixed top edge: not tried.
