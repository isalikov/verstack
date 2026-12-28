# Window

Stage 1, step 6 of the [roadmap](../ROADMAP.md). The crate `app` owns this feature. It needs `project` (step 3), `text` (step 2) and `editor` (step 5). It continues [editor.md](editor.md): section 5 (undo of a reload), section 8 (two views) and check 18. Section 3.1, the preview tab, is item B of stage 2.

Keys are from the macOS keymap of JetBrains IDEs [KM]. Facts about JetBrains come from its documentation and its issue tracker. For this spec we did not run a JetBrains IDE and did not read its source or bytecode.

Marks: **S1** must be in stage 1. **B** is item B of stage 2, the preview tab. **Later** comes after stage 1. **Proposal**: JetBrains does not document it, or we change JetBrains behaviour on purpose. Codes in square brackets point to "Sources".

Names: a **split** is one area of the editor with its own row of tabs. The **active split** is the split whose view had focus last. The **active editor** is the view in the active split that shows its active tab.

## Purpose

The owner starts Verstack on this repository, finds files in the Project tool window, edits them in tabs and in two splits side by side, and saves. A change of the owner and a change that another program makes on disk never disappear without a question. Stage 1 is done when the owner trusts this.

## Behaviour

### 1. Start and open

| Start | What the window shows | Stage |
|---|---|---|
| `verstack <folder>` | The folder is the project. The window opens at once. The Project tool window is on the left, with the root folder expanded, and it has the focus (proposal). The editor area says "No file is open. Select a file in the Project tool window (⌘1)." | S1 |
| `verstack <file>` | A window without a project, with the file in one tab. The Project tool window says "No project is open" and has an "Open…" button (proposal). | S1 |
| `verstack` | An empty window: "No project is open" and an "Open…" button. JetBrains shows its Home screen with recent projects [OP] [FW]. Recent projects are Later. | S1 |
| A path that does not exist or cannot be read | The window says "Cannot open “/tmp/none”: No such file or directory." with the reason from the system, and an "Open…" button. | S1 |
| More than one path | The window says "Verstack opens one folder or one file." (proposal) | S1 |

- **While the root folder is read**, the tree shows the root row. If the listing takes more than 300 ms, a row "Loading…" appears under it (proposal). The window never waits for the disk.
- **A file without a project.** JetBrains 2026.3 opens such a file on its Home screen [FW]. Verstack does not watch the folder of the file, because that folder can be the home folder. It checks the file when the window becomes active (section 5).
- **Open…** is in the File menu. In the JetBrains keymap ⌘O is Go to Class, and Open… has no key [KM]; see decision 2. Open… shows the macOS folder chooser. If the window is empty, the folder opens in it. Else a new window opens, as a new process of Verstack (proposal). If it does not start, a notification says "Cannot start Verstack for “‹folder›”: ‹reason›." JetBrains asks "New Window" or "This Window" by default [OP]. A window that already shows that folder comes to the front: Later. Files in Open… are Later.
- **Title**: "‹project› – ‹file of the active tab›" (proposal). While a document of the window has unsaved changes, the close button of the window shows the macOS "edited" dot (proposal).
- Two windows do not share documents: each is on its own, like two processes ("Edges"). A switch between them saves one and checks the other.
- Each start of `verstack` is a separate process. One process for all windows is Later.

### 2. Project tool window

#### 2.1 Show, hide, focus

| Action | Key | Behaviour | Stage |
|---|---|---|---|
| Project | ⌘1 | Hidden: show it and focus it. Shown without focus: focus it. Focused: hide it and focus the active editor [TW] [I138563]. | S1 |
| Escape | ⎋ | Focus the active editor. The tool window stays [TW] [EB]. | S1 |
| Hide Active Tool Window | ⇧⎋ | Hide it and focus the active editor [TW] [KM]. | S1 |
| Jump to Last Tool Window | F12 | Show and focus the Project tool window, the only tool window of stage 1 [TW] [KM]. | S1 |
| Resize | drag the border | The width stays until the window closes. The first width is 280 px (proposal). | S1; saved width Later |
| Hide All Tool Windows ⌘⇧F12, Stretch to Left ⌃⌥←, Stretch to Right ⌃⌥→ | | [KM] | Later |

When the tool window gets focus, the selected row stays selected. If no row is selected, the first row becomes selected.

#### 2.2 Content

- **Order** in each folder: folders first, then files. Names are in natural order without regard to case, so `file2` comes before `file10`. `project::list` does this. JetBrains has the options "Folders Always on Top" and "Sort By Name" [PT]. It does not document a natural order.
- **At start** the root is expanded and all other folders are collapsed (proposal). JetBrains restores the tree of the last session; that is Later.
- **Hidden in stage 1:** `.git` and `.DS_Store`, as `project::list` does.
- **What JetBrains hides and shows:**
  - It never shows the names in the list "Ignored Files and Folders". By default the list is `*.pyc;*.pyo;*.rbc;*.yarb;*~;.DS_Store;.git;.hg;.svn;CVS;__pycache__;_svn;vssver.scc;vssver2.scc;` [FT].
  - It shows excluded folders with a special icon. RustRover excludes `target` by itself [RR]. The option "Excluded Files" of the Project view shows or hides them [PT].
  - It shows files that Git ignores, in the colour of the file status "Ignored" [PT]. [I72975] (fixed) asked to exclude the folders of `.gitignore` automatically.
  - Zed hides `.git`, `.DS_Store` and the folders of other version control systems. It shows files that Git ignores, and an option hides them [ZS].
- **Proposal:** show `target`, `node_modules` and the files that Git ignores, and draw them like other files. A hidden file that a person needs is worse than a long folder. Folders start collapsed, so a large folder costs nothing until the person expands it. Git rules come with Git in stage 3: then dim the ignored entries and keep them out of search (Later). See decision 5.
- **A link to a folder** is a folder and can expand. A mark for links is Later.
- **A folder that cannot be read** gets one row under it: "Cannot read: Permission denied", with the reason from the system (proposal).
- **Unsaved files** have a dot after the name, as their tabs have. A collapsed folder has the dot if an unsaved file is in it, so each unsaved file shows at its deepest visible row. The dots come from the open documents, not from the tabs: a document without a tab can have unsaved changes too (refactor.md, section 5). A file behind a link to a folder has the dot at its path in the tree. Decision of the owner, 2026-12-28.

#### 2.3 Keys and mouse

| Action | Key or mouse | Behaviour | Stage |
|---|---|---|---|
| Move | ↑, ↓ | Select the row above or below. A file row shows in the preview tab (3.1). | S1; preview B, done |
| Expand | → | A collapsed folder expands. On an expanded folder, select its first row (not documented). | S1 |
| Collapse | ← | An expanded folder collapses. On any other row, select its parent folder (not documented). | S1 |
| Jump to Source | ⏎, F4, ⌘↓ | A file opens in the active split as a regular tab, and focus goes to its view [SP] [KM]. A folder expands or collapses. | S1 |
| Show Source | ⌘⏎ | The file opens as a regular tab, and focus stays in the tree [KM]. | S1 |
| Open in Right Split | ⇧⏎, ⌥ double click | Section 4 [KM] [EB]. | S1 |
| Click | | Selects the row. A click on a file shows it in the preview tab, and focus stays in the tree (3.1). A click on the arrow of a folder expands or collapses it [PT]. | S1; preview B, done |
| Double click | | A file opens as a regular tab, and focus goes to its view. A folder expands or collapses. In JetBrains the options "Open Files with Single Click" and "Open Directories with Single Click" are off by default [PT]. | S1 |
| New | ⌘N | Section 2.7 [KM]. | S1 |
| Speed search | type a name, ⌘F | Select the first visible row that matches [SP]. | Later |
| Quick Preview, Select All, Collapse All, more than one selected row | Space, ⌘A, ⌘- | [KM] | Later |

#### 2.4 Select the file of the active tab

- **Select In…** ⌥F1 shows a list of targets in JetBrains, and the Project view is one of them [KM]. Proposal: in stage 1, ⌥F1 goes straight to the Project tool window, because it is the only target. It shows the tool window, expands the folders above the file, selects the row and focuses the tree. If the person uses the tree before the folders are read, the selection of the person stays. S1.
- It scrolls only if the row is not visible. Then the row goes to the middle (proposal; lessons [I137099], [I127827]).
- **Always Select Opened File** selects the file of each new active tab. It is an option, and the documentation tells how to turn it on [PT]. Later. Lessons: the tree jumped back to an old file after a switch from another application [I122818], and it scrolled while the row was visible [I137099]. Zed selects by default, but never files that Git ignores [ZS].

#### 2.5 The tree changes on disk

Proposal, from the lessons of [I128117], [I128125], [I126879] and [I256423]:

1. Verstack lists a folder when the person expands it the first time, on a background thread. A listed folder stays listed after it collapses, so it stays current.
2. A report of the watcher for a path lists its parent folder again, if that folder is listed. A report under a hidden entry, for example `.git`, changes nothing in the tree. `Change::Everything` lists all listed folders again.
3. The tree applies only the difference. A new row appears at its sorted place, and a removed row goes away. Expanded folders stay expanded. The tree never collapses by itself.
4. The selected row stays selected; Verstack finds it by its path. If it is removed, the next row in the same folder becomes selected, else the previous row, else the parent folder.
5. The first visible row stays at its place on the screen, unless it was removed.
6. A change on disk never moves focus and never scrolls the tree in another way.
7. A row appears or goes away within 1 s after the change.

#### 2.6 Large folders

- A folder with 50,000 entries lists on a background thread. Its row shows "Loading…" after 300 ms. The tree draws only the visible rows, so scroll and keys stay smooth.
- Typing in the editor stays smooth while a listing runs or the tree changes. An update of the tree takes less than 8 ms on the UI thread with this folder expanded, also in a dev build (proposal; check 6).
- A build that writes many files reports more than 1,000 paths, and the watcher gives `Change::Everything`. Verstack then lists again only the listed folders.

#### 2.7 Create, rename, delete

JetBrains:

- **New…** ⌘N in the Project tool window shows a list: File, Directory and file types. A dialog asks for the name; `a/b` makes nested folders [AI] [KM].
- **Rename…** ⇧F6 shows a dialog. For code it can also change the references [RN].
- **Delete** ⌦ or ⌘⌫ asks first. Safe Delete ⌘⌦ searches for usages [SD] [KM]. The option "Move files to the bin instead of deleting permanently" puts files in the Trash [SS].
- Cut, Copy, Paste and drag and drop move or copy files [PT] [AI]. Local History can restore a deleted file [LH].

Stage 1, proposal:

| Action | Key | Behaviour | Stage |
|---|---|---|---|
| New File | ⌘N, then File | A field asks for the name. The file goes into the selected folder, or into the folder of the selected file. `a/b.rs` also creates the folder `a`. ⏎ creates an empty file, opens it in the active split and selects its row. If the name exists, the field says "“b.rs” already exists", and Verstack writes nothing. ⎋ cancels. | S1 |
| New Directory | ⌘N, then Directory | The same for a folder. It opens no tab. | S1 |
| Rename, Delete, Cut, Copy, Paste, drag and drop | ⇧F6, ⌘⌫ | Delete asks first and moves to the Trash. | Later |

**Names.** Verstack removes spaces at both ends of the name. The field says why it refuses a name:

- nothing, or an empty part as in `a//b`: "Enter a name.";
- `/` at the start: "The name cannot start with “/”.";
- a part `.` or `..`: "The name cannot have the part “..”.", so the new file stays inside the folder;
- a name that exists, also with other capital letters if the file system ignores case: "“b.rs” already exists";
- an error of the system: "Cannot create “b.rs”: ‹reason›."

Verstack creates only the folders that the name has. If the chosen folder is gone, the field says "Cannot create “b.rs”: No such file or directory." Verstack does not make the folder again: after a move of the project, the new file would start a second, empty project at the old place. While the tool window says that the project folder is gone, ⌘N does nothing.

While the write runs, ⎋ does not close the field. Thus a cancelled file never appears.

A link to a folder counts as a folder of the project, also if it points outside.

A new file closes the loop "create, edit, save" in the IDE. Rename and delete need rules for open documents and undo. In stage 1 the terminal does them, and the tree and the tabs follow (sections 2.5 and 5).

### 3. Tabs

| Action | Key or mouse | Behaviour | Stage |
|---|---|---|---|
| Open | from the tree | The file opens in the active split. If that split has a tab of the file, the tab becomes active. Else a new tab opens right of the active tab [EB]. "Open new tabs at the end" is an option in JetBrains [ET]; Later. A click uses the preview tab instead (3.1). | S1 |
| Activate | click | | S1 |
| Select Next Tab, Select Previous Tab | ⌃→, ⌃←; ⌘⇧], ⌘⇧[ | The next or previous tab of the active split, in screen order. By default macOS takes ⌃→ and ⌃← to change Spaces, so there only the other two keys work. After the last tab comes the first (proposal) [KM]. | S1 |
| Close Tab | ⌘W, the close button, middle click | Closes the active tab of the active split [KM] [EB]. With focus in the Project tool window, ⌘W also closes the active tab (proposal). Without tabs, ⌘W does nothing (decision 3). | S1 |
| Close Other Tabs, Close All Tabs | tab menu | [EB] | S1 |
| Close Window | ⌘⇧W | The macOS key. The JetBrains keymap has no key for it [KM] (proposal). | S1 |
| Reorder | drag a tab | | S1 |
| Reopen Closed Tab, Pin Tab, Recent Files, Switcher | ⌘E, ⌃⇥ | [EB] [KM] | Later |

**After a close**, the tab that was active before it in the same split becomes active (proposal). JetBrains has the option "When the current tab is closed, activate", and its documentation does not give the default [ET]. Zed users asked for this after Go to Definition and ⌘W [Z5576]. JetBrains activated a wrong tab after a close [IDEA-124562].

**Names:**

- The tab shows the file name with its extension [ET]. The preview tab shows it in italics (3.1).
- If two open files have one name, each tab also shows the shortest end of its folder path that makes them differ, in a muted colour. `crates/editor/src/lib.rs` and `crates/text/src/lib.rs` show `lib.rs editor/src` and `lib.rs text/src`. A file in the root folder shows the name of the root folder. JetBrains has the option "Show directory for non-unique file names" [ET]; the format here is a proposal.
- The tooltip shows the path from the project root [ET].

**Marks** (proposal). JetBrains shows the mark of unsaved changes only if the person turns on "Mark modified" [ET] [SR]. Verstack shows it by default, because a save can be refused (section 5). Each tab shows its mark, not only the active one [I119403].

| State of the document | Mark on the tab |
|---|---|
| unsaved changes | a dot after the name |
| changed on disk and in Verstack (conflict) | a warning mark, and the name in the warning colour |
| deleted on disk | the name struck through |
| read-only | a lock |
| the last save failed | an error mark |

**Many tabs.** No limit (proposal). JetBrains closes unchanged tabs above a limit without a word [I59306]. Its documentation gives a limit of 10 [EB]; [I59306] says 30. The tab row scrolls, and a menu lists the tabs that do not fit.

**The same file twice.** A split has at most one tab of a file. Two views of one file are in two splits (section 4). A second tab of one file in one split [I28532] is Later.

**A file that disappears from the disk:** section 5, cases 5 and 6.

#### 3.1 Preview tab

B, done. The owner asked for the habit of Sublime Text: a click on a file shows it in a preview, and a click on another file shows that file in the same place. A double click or the first change makes the tab stay. The preview tab is on for everyone. No option turns it off in this stage. If options come, their JetBrains names are "Enable preview tab" and "Open Files with Single Click".

**What others do.**

- Sublime Text: a click in the side bar opens a "semi-transient" sheet. It has a tab, and the next one replaces it [STapi]. The setting `preview_on_click` is on by default [STset]. An edit or a double click on the tab makes it a regular view. The arrow keys in the side bar preview files too [SLSP]. If the file is open in another group, Sublime selects it there [STapi].
- JetBrains: the option "Enable preview tab" is in Settings | Editor | General | Editor Tabs and in the options menu of the Project tool window [ET] [PT]. It is off by default since 2022.3 [I118402]. The title is in italics. Only a file without a tab goes into the preview tab. An edit or a double click on the tab makes it a regular tab [EB]. The arrow keys in the tree preview files too [I118402].
- Zed: a pane has at most one preview tab, with the name in italics. A double click on the file or on the tab, an edit, a drag to another pane or Pin makes it regular. Code navigation opens a preview by default [ZS].

**Show a file** (focus stays in the tree). A click on a file row, or ↑, ↓ or → that selects a file row:

1. If the active split has a tab of the file, that tab becomes active. The preview tab does not change.
2. Else, if another split has a tab of the file, that tab becomes active in its split. The active split does not change. This follows [STapi] and [EB] (proposal).
3. Else, if the active split has a preview tab, the preview tab shows the file in its place and becomes active.
4. Else a new preview tab opens right of the active tab, as each new tab does.

A split has at most one preview tab. Each split can have its own. All marks of section 3 apply to it, and its title is in italics. A click on a folder never changes a preview.

Verstack also selects rows by itself: Select In, New File, ⌘1 without a selection, and a change on disk (2.5, item 4). These selections never show a file. In JetBrains the editor blinked each time a person moved files in the tree [I119663].

**The tab stays.** These events make the preview tab a regular tab. A regular tab never becomes a preview again.

| Event | Regular? |
|---|---|
| The document gets unsaved changes, in any view: typing, paste, Replace, a command such as Duplicate Line, Undo Reload | yes. An undo back to the saved text does not change it back. |
| ⏎, F4, ⌘↓, ⌘⏎ or a double click on the file in the tree; a navigation to the file (below) | yes. The focus follows the action, as in 2.3 [I258865]. |
| A double click on the preview tab | yes |
| A drag of the tab, in its row or to another split | yes (proposal) |
| Split Right or Split Down on it | yes, the old tab and the new one (proposal) |
| Pin Tab | Later |
| A click on the tab, focus in its text, caret moves, a scroll, Copy, Select All, Find ⌘F | no |
| Save ⌘S, Save All ⌥⌘S | no: a preview has nothing to save |
| A reload from disk (5.4, case 3) | no. A change that the person did not make never makes the tab stay [I118447] [WEB48672]. |

So **a preview tab never shows a document with unsaved changes**. A replacement closes the old view as ⌘W does (5.4, case 9), and it never saves or asks. If a letter comes in the same moment as a click on another file, the letter wins: the tab stays, and the click opens a new preview tab (5.6, rule 13).

**Place and close.** A replaced preview keeps its place in the row. A preview that becomes regular keeps its place too. ⌘W, the close button and a middle click close it as any tab. After a close, the tab that was active before it becomes active (section 3). A replacement is no close: the order of activation does not change.

**Fast moves** (proposal). A person who holds ↓ passes many files each second. Each file is read and parsed. rust-analyzer gets each open Rust document with `didOpen` and its full text, and step 3 asks for its problems ([language-server.md](language-server.md), section 4).

- The selection follows each key at once. At most one read for the preview runs. A new request replaces the request that waits, so only the newest file is read after a fast move. A result for a file that is no longer selected is dropped.
- The preview keeps the old text until the new text is read, so a fast read does not blink. A new preview tab appears when its text is read. If a read takes more than 300 ms, a preview tab that exists shows the new name and "Loading…", as in 2.6.
- `app` gives a document that only a preview tab shows to the language service after the preview has shown it for 500 ms, or at once when the tab becomes regular. A preview that goes away earlier sends no `didOpen` and no `didClose`. The users of an LSP client for Sublime Text asked not to start a server for a preview at all [SLSP]. We wait only 500 ms, so that problems and Quick Documentation work in a file that the person reads.
- The parse of a preview document that goes away stops, or its result is dropped.

**Large, binary and failed files.** They follow the rules of an open: message B4 in place of the editor, the limit of 128 MB. The tab keeps its italics, and the next click replaces it. In JetBrains a file failed on a click and opened on a double click [I177889], so both use the same read.

**Changes on disk.** A preview has no unsaved changes, so a conflict (case 4) cannot happen in it. Case 3 reloads it without a question, and it stays a preview. Cases 5 and 7 show their marks and banners, in italics. The next click replaces a deleted or read-only preview without a question.

**Select In** ⌥F1 works on a preview tab as on each tab. Its selection does not show a file.

**Other navigation** (proposal):

- ⏎, F4 and a double click in the Problems tool window (step 3), Go to Declaration ⌘B and Find Usages (step 4) open the target as a regular tab, as ⏎ in the tree does. If the target split shows that file in its preview tab, that tab becomes regular. A target in the same document only moves the caret, and the tab keeps its state. The setting text of JetBrains says that its preview tab is for the Project tool window and the debugger [I118411]. Users asked for previews from Go to Declaration [I118450] and against them [I118411]. Zed previews them [ZS]. Step 4 can change this with the owner.
- Find ⌘F stays in the tab. Replace is an edit.
- Search Everywhere and Go to File (stage 3), the debugger [I59209], and an open of many files at once [I59716] are Later. An open of many files at once always opens regular tabs.

### 4. Split view

JetBrains [EB] [KM]:

- Split Right and Split Down are in the tab menu and in Window | Editor Tabs. They have no keys by default.
- Split and Move Right and Split and Move Down move the tab instead.
- Open in Right Split ⇧⏎ in the Project tool window opens the file in the split on the right. If the focus is in the right split, it opens the file in the next split on the right.
- Goto Next Splitter ⌥⇥ and Goto Previous Splitter ⌥⇧⇥ move the focus.
- Move To Opposite Group, Open In Opposite Group, Unsplit, Unsplit All, and a drag of a tab to an edge.
- When the last tab of a split closes, the split goes away [I59331].

| Action | Key | Behaviour | Stage |
|---|---|---|---|
| Split Right | tab menu, Window menu | A new split right of the active split, with a second view of the active document. Focus goes to the new view. Its scroll and carets are copies of the old view (proposal). | S1 |
| Split Down | tab menu, Window menu | The same, below. | S1 |
| Goto Next Splitter, Goto Previous Splitter | ⌥⇥, ⌥⇧⇥ | Focus the next or previous split: left to right, then top to bottom. After the last comes the first (proposal). | S1 |
| Open in Right Split | ⇧⏎, ⌥ double click in the tree | As in JetBrains, above. If no split is on the right, a new split shows only this file. | S1 |
| Drag a tab to a split | | At an edge, it splits there. In the middle, the tab moves into the split. If that split already has a tab of the file, nothing happens. | S1 |
| Split and Move, Move To Opposite Group, Unsplit, Unsplit All, keys for splits | | | Later |

Rules:

- A file from the tree opens in the active split. A click follows 3.1.
- Each split has its own tabs and its own active tab. It has at most one tab of a file.
- A file that opens in one split while another split shows it starts with the carets and the scroll of that view.
- Focus in a view makes its split active.
- Two views of one document share the text, the undo history and the saved state ([editor.md](editor.md), section 8). Their tabs show the same marks. The banner of section 5 shows in each view of the document.
- When the last tab of a split closes, the split goes away, and focus goes to the split that was active before it (proposal). An empty split that stays [I59331] is Later.
- A tab can close while another view of its document stays open. Then the document stays, and nothing is asked.
- New splits share the space equally. A drag of the divider changes it.

### 5. Saving and changes on disk

#### 5.1 What JetBrains does

- It saves by itself: on compile, run, debug and version control actions, on the close of a file or a project, and on quit [SR]. Two options add saves: when the person switches to another application or to the built-in terminal, and after N seconds without input [SR] [SS]. "You cannot disable autosave completely" [SS]. The documentation does not give the defaults of the two options.
- ⌘S is Save All [SR] [KM].
- It writes a temporary file first ("safe write", the option "Back up files before saving") [SS] [I3130].
- It can remove trailing spaces and add a final line break on save [EG].
- It reloads files that changed on disk when the person switches to the IDE or opens their tab. An experimental option reloads every 15 s while the IDE is not active [SS]. File | Reload All from Disk ⌥⌘Y does it at once [I2188].
- If a file has unsaved changes and changed on disk, the dialog "File Cache Conflict" asks. It says "Changes have been made to ‘…’ in memory and on disk" [I3141], with the buttons Load FS Changes, Keep Memory Changes and Show Difference [FC].
- A close of a tab, of the project or of the IDE saves without a question [SR] [IDEABKL-6460].
- If a file with unsaved changes is deleted on disk, the changes are lost without a word [IDEA-90145].
- A read-only file has a closed lock in the status bar [RO]. Local History keeps old versions [LH].

#### 5.2 When Verstack saves

See decision 1. **Only the person saves** (principle 5 of [PRODUCT.md](../PRODUCT.md), decision of the owner on 2026-12-28). Verstack never writes a document by itself: not when the window stops being active, not at a close or a quit, not for Open…. Each save checks the disk (D9).

| Trigger | Verstack saves | Stage |
|---|---|---|
| Save ⌘S | the document of the active tab, if it has unsaved changes | S1 |
| Save All ⌥⌘S | all documents of the window with unsaved changes, also the ones without a tab | S1 |
| Save or Save All in the question at a close (5.5) | the documents that the question names | S1 |
| Try Again of N1; Save My Version of B1; Save Again of B2b | that document | S1 |
| The window stops being active; a close of a tab or of the window; a quit; Open… | nothing | S1 |
| File \| Reload All from Disk ⌥⌘Y | nothing; it checks all open documents and lists the listed folders again at once [I2188] | S1 |

JetBrains has only Save All, on ⌘S [KM]. Verstack gives ⌘S to Save, as other macOS programs do, and ⌥⌘S to Save All, as Xcode does. Both are in the File menu and in Find Action.

- A save writes only a document with unsaved changes. Verstack never writes a document that the person did not change [Z63409].
- A save does not change the text: it removes no spaces and adds no line break (proposal). Options for this are Later.
- A save keeps the line ends, the BOM and the permissions of the file (`project::write`).
- A save first commits the marked text of an input method ([editor.md](editor.md), section 6, item 9).
- One save of a file runs at a time. A ⌘S during a save of that file runs once more after it, if the document changed in the meantime.
- Save and Save All skip a document in conflict, deleted on disk, read-only or not readable (5.4, cases 4, 6, 7 and 13), and message N2 names it. After a failed write, the next save tries again (case 8).
- Unsaved text stays in Verstack for as long as the person wants, so conflicts with the disk come more often than with automatic saves: `git checkout` or an agent changes a file while the person edits it. Cases 4 and 6 handle them, and no case depends on a save that the person did not start.

**Checks.** Verstack checks the open documents:

- for each report of the watcher, under the reported path. A reported folder stands for all that is in it;
- for each `Change::Everything`;
- each time the window becomes active. This finds changes behind a link that goes out of the project, and changes that the watcher lost after sleep or on a network drive [Z60066];
- for Reload All from Disk.

A check compares the file with the disk state that Verstack saw last, on a background thread (`project::status`).

#### 5.3 What Verstack knows about each document

- The disk state that it saw last: the length and a hash of the bytes, from the last read or write (D9).
- Whether the text has unsaved changes (`Document::is_modified`).
- Whether a save of it runs.
- A blocked state, if any: conflict, deleted, read-only, "cannot read" or "cannot save" with the reason.

#### 5.4 Cases

| # | Case | What Verstack does | What the person sees |
|---|---|---|---|
| 1 | Saved, not changed on disk | Nothing. | Nothing. |
| 2 | Unsaved changes, not changed on disk | A save writes with the known disk state. Then the state that the write returned becomes the known one, and the document is saved at the version that was written. Text typed during the write stays unsaved. | The dot goes away. |
| 3 | Changed only on disk | Read the file in the background. Apply the difference as one transaction of small edits, so carets, scroll and anchors in unchanged parts stay ([editor.md](editor.md), "Edges"). It is one undo step if the document has history (section 6). If the person types before it applies, it does not apply, and case 4 follows. | The new text, within 1 s, without a question. Also in a tab that is not active. |
| 4 | Changed on disk and in Verstack | No reload and no write. If the text on disk is the same as the document, this is no conflict: the disk state becomes the known one, and the document is saved [I2214] [I3141]. Else the document is in conflict. If the person then undoes all changes, it is case 3 again. Save and Save All skip it and show message N2. | Banner B1 in each view, the conflict mark on the tab. |
| 5 | Deleted on disk, no unsaved changes | Keep the tab and the text (decision 4). If a file comes back at the path, check it as in case 3. | The name struck through, banner B2a. |
| 6 | Deleted on disk, unsaved changes | Never close the tab. Save and Save All skip it, because a save would create the file again. If a file comes back at the path with the content that Verstack saw last, it is case 2 again. With other content, it is case 4. | The name struck through, banner B2b. |
| 7 | Read-only: the person may not write the file | The view refuses edits. Verstack checks the permission when the file opens and when the window becomes active. If the document already has unsaved changes, they stay in Verstack: Save and Save All skip it and show N2, and a close asks Q2 or Q3 (cases 9 to 12). | A lock on the tab, banner B3. |
| 8 | The write fails: no space, no permission for the folder, a disk error | The file on disk stays as it was, and no temporary file stays (D9). The document keeps its unsaved changes. The next save tries again. | Message N1, once per file until a save of it works or the person saves again. The error mark on the tab. |
| 9 | The last view of a document with unsaved changes closes | No save. Wait for a save that the person started before, so ⌘S and then ⌘W ask nothing. If the document still has unsaved changes, ask the save question S. Save saves it, and the tab closes; if the save leaves unsaved changes, Q2 asks why. Don't Save closes the tab and drops the text; the file on disk does not change. Cancel keeps the tab and the text. If a save cannot help (cases 4, 6, 7, 13), Q2 asks at once. A close of many tabs (Close Other Tabs, Close All Tabs) asks once about all of their documents. | S, Q2, or nothing. |
| 10 | The window closes | No save. Wait for saves that the person started before. If documents of the window have unsaved changes, also documents without a tab, ask S once with the list: Save All, Don't Save, Cancel. If a save leaves unsaved changes, or no save can help, Q3 asks and says why for each file; the window stays until the answer. | S, Q3, or nothing. |
| 11 | Verstack quits with ⌘Q | The same as case 10, for one window after another. A Cancel stops the quit. The windows that closed before it stay closed. | S or Q3 for each window with unsaved changes, or nothing. |
| 12 | Quit in the Dock menu, log out, shut down | macOS sends the event "quit". Verstack answers it as ⌘Q: it asks if text would be lost. A log out waits for the answer. If macOS or the person stops the process without this event, the text since the last save of the person is lost. Copies of unsaved text for recovery are Later. | S or Q3, if text would be lost. |
| 13 | The file exists but Verstack cannot read it now: not UTF-8 text, too large, no permission to read | Keep the text and the tab. Saves skip it. A later check that can read the file continues with case 3 or 4. | A warning mark on the tab, banner B5. |

#### 5.5 Questions and messages

Each question names the file, what happened and what each button does. "‹name›" stands for the file name.

**B1. Conflict** (a warning banner above the text):

> “‹name›” changed on disk, and you have unsaved changes in Verstack.
>
> [Load Disk Version] [Save My Version]

- **Load Disk Version** reloads as in case 3, as one undo step. ⌘Z then asks Q1 and brings back the text of the person.
- **Save My Version** takes the disk state now and writes the text of the person over it. If the file changes again in between, the banner stays.
- **Compare** is Later. The kit has a read-only view of a patch.

**B2a. Deleted, no unsaved changes** (an information banner):

> “‹name›” was deleted on disk.
>
> [Close Tab]

**B2b. Deleted, unsaved changes** (a warning banner):

> “‹name›” was deleted on disk. Your text is only in Verstack.
>
> [Save Again] [Close Tab]

- **Save Again** creates the file with the text. It writes only if no file exists at the path, so a file that came back is not overwritten.
- **Close Tab** asks Q2.

**B3. Read-only** (an information banner):

> “‹name›” is read-only. Verstack cannot change it.

**B4. Cannot open** (in place of the editor, in the tab):

> Cannot open “‹name›”: the file is not UTF-8 text.
>
> Cannot open “‹name›”: the file is too large (210 MB). The limit is 128 MB.
>
> Cannot open “‹name›”: Permission denied.

**B5. Cannot read any more** (a warning banner):

> “‹name›” changed on disk, and Verstack cannot read it: the file is not UTF-8 text. Here is the last text that Verstack knows.

It has no buttons: Verstack does not write over content that it cannot show.

N1 and N2 show at the bottom right, because at the top they cover the buttons of the banners.

**N1. Cannot save** (an error notification that stays until the person closes it):

> **Cannot save “‹name›”**
>
> No space left on device. Your changes are still in Verstack.
>
> [Try Again]

**N2. ⌘S skipped files** (a warning notification):

> Verstack did not save 2 files: “lib.rs” changed on disk, “main.rs” was deleted on disk.

A click on it activates the tab of the first file.

**S. Save before a close** (a native question), for cases 9 to 12, when a save can help at least one of the documents:

> **Do you want to save the changes you made to “‹name›”?**
>
> If you don't save, your changes are lost.
>
> [Save] [Don't Save] [Cancel]

For more files the first line is "Do you want to save the changes you made to 3 files?", the second lists the files, at most 10, as Q3 does, and the first button is Save All. Return chooses Save, ⌘D chooses Don't Save, ⎋ and Space choose Cancel, as in macOS programs. GPUI gives the first focus, and so Space, to the last button that it does not take for a Cancel button, so Verstack gives Cancel as a usual button; macOS still gives it ⎋ by its title. Save saves only the documents of the question; Don't Save closes them without a write. An answer fits only the state that the question showed (rule 11): if a document changed before the answer, the question asks again. Decision of the owner, 2026-12-28.

**Q2. Close a tab that Verstack cannot save** (a native question):

> **Close “‹name›” and lose your changes?**
>
> The file changed on disk after you started to edit it.
>
> [Cancel] [Close and Lose Changes]

Q2 asks when a save cannot help, or after Save of question S left unsaved changes. The second line is one of: "The file changed on disk after you started to edit it.", "The file was deleted on disk.", "The file is read-only.", "Verstack cannot read the file on disk: ‹reason›.", "Verstack cannot save it: ‹reason›." ⎋ chooses Cancel. Return does not choose "Close and Lose Changes". The native question of GPUI gives Space to that button; we accept this in stage 1. For a close of many tabs the words are "Close the tabs and lose changes in 2 files?", with the list of Q3.

**Q3. Close a window or quit with documents that Verstack cannot save** (a native question), when a save cannot help, or after Save All of question S left unsaved changes:

> **Close the window and lose changes in 2 files?**
>
> lib.rs: changed on disk
> main.rs: cannot save, Permission denied
>
> [Cancel] [Close and Lose Changes]

For ⌘Q the words are "Quit Verstack and lose changes in 2 files?" and "Quit and Lose Changes". The list shows at most 10 files, then "and 3 more". ⎋ chooses Cancel, and then the tab of the first file becomes active.

#### 5.6 Rules

1. A document with unsaved changes never reloads by itself.
2. A save never writes over a disk state that Verstack has not seen (D9). Only "Save My Version" and "Save Again" write after a change on disk, and both are answers of the person.
3. A save never writes a document that the person did not change [Z63409]. Verstack never saves without the person.
4. Verstack compares content, not times (D9) [IDEABKL-6752].
5. A save of Verstack is not a change from outside. The watcher can report it before the write returns. So reports for a file wait while its save runs, and then Verstack compares the file with the state that the save returned [Z5713].
6. The same text on disk and in the document is never a conflict [I2214].
7. A reload applies only to the version that it was made from, and only while the document has no unsaved changes. Else the case becomes a conflict. A reload never starts again without end while the person types.
8. Reads, writes, hashes and listings never run on the UI thread.
9. The disk state and the format (line ends, BOM) always change together. If only the line ends changed on disk, the text is equal, but the document takes the new format. Else the next save puts the old line ends back.
10. No path closes a document with unsaved changes without a question. The rule asks about the document ("does it still have unsaved changes?"), not about the list of cases, so a new case cannot forget it.
11. An answer of the person fits only the state that its banner shows. If the state has changed before the answer runs, Verstack drops the answer and shows the new state. Thus a second click on Save My Version cannot write over a newer change.
12. A save waits for its own work only. A file that another program writes all the time does not hold a save or a close.
13. The check "no unsaved changes" and the act that closes are one step. If other work can run between them, a letter typed there goes into a document that closes.

### 6. Undo after a reload

From [editor.md](editor.md), section 5:

- A reload is one undo step if the document has history or unsaved changes. A reload of a document without both is no undo step.
- ⌘Z on that step asks Q1. The words "Undo Reload from Disk?" are the words of JetBrains [I12074].

**Q1. Undo of a reload** (a native question):

> **Undo Reload from Disk?**
>
> “‹name›” changed on disk, and Verstack loaded the new text. Undo puts back the text from before the reload. The next save writes that text to the disk.
>
> [Undo Reload] [Cancel]

- Return chooses Undo Reload, and ⎋ chooses Cancel. Redo ⌘⇧Z applies the reload again without a question, so the answer is safe until the next save.
- After the undo the document has unsaved changes. Its known disk state is the state after the reload, so the next save writes without a conflict.
- Undo in any view of the document asks, because the history is common.
- The question appears only when the next undo step is a reload. JetBrains showed it for other steps [I234484] and blocked the undo of typing with it [IDEA-89562].
- Users of formatters asked to turn the question off [I12074]. An option is Later.

### 7. What GPUI Kit 1.1.0 and GPUI 0.3.0 give

| Need | What the library gives | It covers | It does not cover |
|---|---|---|---|
| Project tool window | Kit Dock: a left dock with panels; show, hide, a drag of the border; an event when the person opens or closes the dock [KD] | showing, hiding and resizing | ⌘1 with its three states, ⎋, ⇧⎋, F12 and the return of focus |
| Tabs and splits | Kit Dock center: tab groups in nested splits. Each tab has a title element, a close button, a close by middle click and a menu. A drag reorders tabs or splits at an edge. The tab row scrolls and lists hidden tabs. A group without tabs goes away. The layout can be saved and loaded [KD] [KT] | the tab row, splits, drags, marks in the title | A click on the close button, a middle click and the close action of the kit close the tab at once; there is no step to ask first, only a yes or no flag per tab. After a close the kit activates the tab that takes the place, on the right. No keys for tabs or splits. No second view of a document. No short paths for equal names. |
| Tree | Kit Tree: rows drawn only when visible, folders that load on expand, ↑ and ↓ (they wrap at the ends), → expands, ← collapses, ⏎ toggles a folder, a click selects and toggles a folder, a reveal that expands the parents and scrolls, a row menu [KTR] | rows, the expanded state, reveal | New items clear the selection and keep the scroll offset in pixels, so `app` keeps the selection by path and the first visible row (2.5). ← to the parent, → to the first row. ⏎, double click and F4 on a file. JetBrains needs a double click or the arrow for a folder, and the kit toggles it on one click. No speed search, no name field in the tree. |
| Questions Q1 to Q3 and S | GPUI: a native macOS alert as a sheet, with a message, a detail and buttons. The first button answers Return, a Cancel button answers ⎋. One alert at a time [GP]. The kit also has modal dialogs inside the window [KDL] | the questions | Proposal: use the native alert, which has the macOS keys. |
| Banners B1 to B4 | Kit Alert in its banner style: an icon, a title, a message, a close button [KA] | the text | The buttons of a banner |
| Messages N1, N2 | Kit notifications: a type, a title, a message, one action, a click handler, auto hide on or off, an id to replace or remove one [KN] | all | |
| Name field for New File | Kit Input inside a dialog or a popover | all | |
| Open… | GPUI: the native panel to choose folders or files [GP] | all | |
| Close and quit | GPUI: a window can refuse to close. A handler on quit cannot stop the quit and gets 200 ms. The macOS part of GPUI does not ask the app before macOS ends it [GP] | S and Q3 for a window and for ⌘Q; our own handler of the event "quit" of macOS | Case 12: the event quits as ⌘Q |
| Window state | GPUI: the title, the "edited" dot, the file path of the window, an event when the window becomes active or not [GP] | section 1, the checks of 5.2 | |
| Compare | Kit Diff: a read-only view of a patch | | Compare is Later |

## Edges

- **Own writes.** The watcher reports the saves of Verstack too, sometimes before the write returns. Rule 5 of 5.6 handles them.
- **Folder reports.** `mv dir dir2` reports only the two folders. Verstack checks each open document under each reported path (`Change::Paths`).
- **Everything.** On `Change::Everything`, Verstack checks all open documents and lists the listed folders again. If the root folder is gone, the tool window says "The project folder was deleted or moved.", and open documents follow cases 5 and 6. If a new folder is at the root path, Verstack watches it again.
- **Links.** The watcher does not report changes behind a link that goes out of the project. The check on window activation finds them. A link to a folder inside the project reports the real path, so Verstack compares real paths. A file opened through a link and through its target is one document (proposal).
- **Unicode names.** In Zed, a file with a decomposed (NFD) name did not reload [Z65142]. Verstack compares paths in one normalization form (proposal; check 16).
- **Case.** The macOS file system ignores case by default. A rename that changes only case looks like a delete and a new file in stage 1. Following renames is Later.
- **Sleep and network drives.** A watcher can lose events [Z60066]. The check on activation and the check in each write (D9) keep the text safe.
- **Programs that write often.** Formatters and coding agents in the terminal write the same file many times. Each report gives one check. A reload keeps carets and scroll in unchanged parts, so the person can read while it happens.
- **Files that cannot be documents.** Not UTF-8, binary, larger than 128 MB, a named pipe: B4. A file that becomes a folder or a pipe while it is open counts as deleted.
- **Two processes.** Each start of `verstack` is a process. Two processes with one file are safe by D9; they see each other's saves as changes on disk.
- **The tree during a build.** `cargo build` changes thousands of files in `target`. Only listed folders cost work.

**Lessons from issue trackers.**

| Issue | What happened | Lesson |
|---|---|---|
| [IDEA-90145] | Unsaved changes were lost when the file was deleted on disk. | Never close a document with unsaved changes because of the disk. |
| [Z63409], [Z60066] | Edits of a coding agent and of another computer were overwritten without a word. | Never write blindly; never write what the person did not change; check on activation. |
| [Z5713], [Z16709], [Z42253] | Fast ⌘S and own saves gave a false "changed on disk". | Compare with the state that the own write returned. |
| [I2214], [I3141] | The conflict dialog came for equal texts. | Equal text is no conflict. |
| [IDEABKL-6752] | A change with the same size and time was not seen. | Compare content (D9). |
| [I2188] | Changes of tools showed only after a switch of focus. | Watch while the window is active, and check on activation. |
| [IDEABKL-6460], [I119403] | Close and exit saved without a word; the unsaved mark showed only on the active tab. | Show the state of each document on each tab. |
| [I59306] | Tabs closed without a word at the tab limit. | No silent closes. |
| [I128117], [I128125], [I126879] | Changes on disk collapsed the tree, left blank rows or a stuck "loading". | Apply differences; keep expansion, selection and scroll. |
| [I122818], [I137099], [I127827] | The tree scrolled and jumped to the open file. | Reveal only on request; scroll only if the row is hidden. |
| [Z5576], [IDEA-124562] | A close activated an unexpected tab. | Activate the tab that was active before. |
| [I12074], [IDEA-89562], [I234484] | The question before the undo of a reload annoyed people or blocked other undo steps. | Ask only for a reload step; keep it, because D9 promises a question. |
| [Z65142] | A file with an NFD name did not reload. | Compare paths in one normalization form. |

## Contract

`app` owns all behaviour here: windows, the Project tool window, tabs, splits, saves, the reactions to changes on disk, questions, menus and keys. Each function that the person can call is an action with a stable ID.

**From `project`, as it exists:**

| Function | Use |
|---|---|
| `read` | Open and reload. Its `DiskState` and `Format` stay with the document. |
| `write` | Each save, with the disk state that Verstack saw last. "No file" for New File and Save Again. Its result becomes the known state. |
| `status` | Each check: `Same`, `Changed` or `Deleted`, by content. |
| `list` | One folder of the tree, sorted, without `.git` and `.DS_Store`. |
| `watch` | One watcher per project window, dropped with the window. Reports come at most each 100 ms. |

All of them block, so they run on a background thread.

**New in `project`, small:** tell whether the person may write a file (case 7). Later: move to the Trash, rename.

**From `text` and `editor`:**

- `Document::is_modified`; `Buffer::mark_saved` with the snapshot that was written, so text typed during a save stays unsaved.
- `Snapshot::edits_to` on a background thread, then `Document::apply_at` with a new step id for a reload. If the document changed, `apply_at` refuses.
- `Document::next_undo` tells whether the next undo is a reload: the `Buffer` keeps the step id of each reload step, and the view asks `app` with that id (`AskUndoReload`).
- One `Buffer` for all views of a document.
- A view that refuses edits, for read-only files. `accepts_text_input` is false in it.
- The commit of marked text before a save.

**From GPUI 0.3.0:** `Window::prompt` for Q1 to Q3 and S; `App::prompt_for_paths` for Open…; `Window::on_window_should_close` for S and Q3 at a window close; `observe_window_activation` for checks; `set_window_title`, `set_window_edited`, `set_document_path`. `App::on_app_quit` cannot stop a quit and waits at most 200 ms (`SHUTDOWN_TIMEOUT`), so ⌘Q runs the questions in the action of `app` before it calls quit.

**What `app` keeps per document:** the real path, the disk state seen last, the format, whether a save runs, and the blocked state.

**Preview tab (3.1).**

- `app` keeps, for each split, which tab is its preview tab, if any. A tab becomes regular when its document first gets unsaved changes (`Document::is_modified`), in the same update as the edit.
- `app` gives a document to the language service (`open`) when a regular tab shows it, or after a preview tab has shown it for 500 ms. If the first edit comes earlier, `open` goes first, with the text after the edit: `lsp` drops an edit of a document that it does not know. `close` goes only after an `open`.
- One read for the preview at a time; the newest request waits, older ones are dropped.
- `syntax` stops the parse of a document that closes, or `app` drops its result.
- The tab row has a double click on a tab, and italics (GPUI `Styled::italic`).
- `lsp` writes one line to its log for each `didOpen` and `didClose`, with the path, for check 21.

## Done when

Prepare test folders, then start Verstack from the repository with `mise run dev <path>`:

```sh
mkdir -p /tmp/vs/sub /tmp/vs-out
cd /tmp/vs && printf 'one\ntwo\n' > a.txt && cp a.txt sub/a.txt
printf 'locked\n' > ro.txt && chmod 444 ro.txt
printf 'x\n' > /tmp/vs-out/l.txt && ln -sf /tmp/vs-out/l.txt l.txt
printf 'x\n' > "$(printf 'e\xcc\x81').txt"
mkdir -p /tmp/vs-big/many && (cd /tmp/vs-big/many && seq -f 'f%g.txt' 1 50000 | xargs touch)
```

1. **Start.** `mise run dev` shows "No project is open" and Open…; Open… with `/tmp/vs` fills that window. `mise run dev /tmp/vs/a.txt` shows `a.txt` without a project. `mise run dev /tmp/none` says "Cannot open “/tmp/none”: No such file or directory."
2. **Tool window.** In `mise run dev /tmp/vs`: ⌘1 with focus in the tree hides it; ⌘1 again shows and focuses it. ⎋ focuses the editor, and the tree stays. ⇧⎋ hides the tree; F12 shows it.
3. **Tree.** The order is `sub`, `a.txt`, `é.txt`, `l.txt`, `ro.txt`. ↓ to `sub`, → expands it, → selects `sub/a.txt`, ← selects `sub`, ← collapses it. ⏎ on `a.txt` opens it, and focus goes to the editor. ⌘⏎ on `ro.txt` opens it, and focus stays in the tree. A double click opens a file.
4. **The tree follows the disk.** Expand `sub`. Run `touch /tmp/vs/b.txt /tmp/vs/sub/c.txt`: both rows appear within 1 s, `sub` stays expanded, the scroll does not move. Select `sub/c.txt`, run `rm /tmp/vs/sub/c.txt /tmp/vs/b.txt`: the selection goes to `sub/a.txt`.
5. **Select In.** Open `sub/a.txt`, collapse `sub`, click into the editor, press ⌥F1: `sub` expands, `sub/a.txt` is selected, focus is in the tree.
6. **50,000 files.** `mise run dev /tmp/vs-big`, expand `many`: no frame freezes; a fast scroll to the end is smooth. Run `touch /tmp/vs-big/many/new.txt`: the row appears without a visible pause.
7. **Tabs.** In `/tmp/vs`, open `a.txt` and `sub/a.txt`: the tabs show `a.txt vs` and `a.txt sub`. Open `a.txt` again: no new tab. Open `l.txt`: it opens right of the active tab. ⌃→ and ⌘⇧] go right and wrap; ⌃← and ⌘⇧[ go left. Activate the first tab, then the third tab, and press ⌘W: the first tab becomes active, not a neighbour of the closed tab.
8. **Split.** On `a.txt` choose Split Right: typing in one view shows in the other. ⌥⇥ moves focus between the splits. With focus on the right, open `ro.txt` from the tree: it opens on the right. Select `sub/a.txt` in the tree, press ⇧⏎: it opens on the right. ⌘W on all tabs on the right: the split goes away.
9. **Save.** Type in `a.txt`: a dot shows on the tab, at `a.txt` in the tree and in the close button of the window. ⌘S: the dots go, and `cat /tmp/vs/a.txt` shows the text. Type again and press ⌘⇥ to the terminal: `cat` shows the old text, and the dots stay. Type in `sub/a.txt`, collapse `sub`: `sub` has a dot. ⌥⌘S saves both. Type without a pause and press ⌘S ten times in between: no banner appears.
10. **Changed only on disk.** `echo three >> /tmp/vs/a.txt`: `three` appears within 1 s without a question. ⌘Z asks "Undo Reload from Disk?"; Undo Reload removes `three`; ⌘⇧Z brings it back.
11. **Conflict.** Type `X` in `a.txt` without a save. Run `echo four >> /tmp/vs/a.txt`: banner B1 shows, `X` stays, `four` does not appear. Press ⌘⇥ to the terminal: `cat` shows `four` and no `X`. Back in Verstack, Load Disk Version shows `four`; ⌘Z and Undo Reload bring back `X`. Save My Version: `cat` shows `X` and no `four`.
12. **Equal text.** At the end of `a.txt` type `five` and ⏎ without a save. Run `echo five >> /tmp/vs/a.txt`: no banner, and the dot goes away.
13. **Deleted.** Without unsaved changes, `rm /tmp/vs/a.txt`: the name is struck through, the text stays. `printf 'back\n' > /tmp/vs/a.txt`: the tab shows `back`, the mark goes. Type `Y`, `rm /tmp/vs/a.txt`, press ⌘⇥ to the terminal: `ls /tmp/vs` has no `a.txt`. Save Again: `cat /tmp/vs/a.txt` shows the text with `Y`.
14. **Read-only and errors.** `ro.txt` has a lock, and typing changes nothing. Run `chmod 555 /tmp/vs`, type in `a.txt`, ⌘S: "Cannot save “a.txt”" appears, the dot stays, `cat` shows the old text. Run `chmod 755 /tmp/vs`, click Try Again: the dot goes.
15. **Questions.** Type in `a.txt` and press ⌘W: "Do you want to save the changes you made to “a.txt”?". Cancel keeps the tab and the text; Don't Save closes it, and `cat` shows the old text; Save writes it. Type in `a.txt` and `l.txt`, then Close All Tabs: one question lists both. Make a conflict in `a.txt` as in check 11. ⌘W asks "Close “a.txt” and lose your changes?"; Cancel keeps the tab. The close button of the window and ⌘Q ask Q3; Cancel keeps the window. Quit and Lose Changes ends Verstack, and `cat` shows the text on disk.
16. **Links and names.** Open `l.txt`. In the terminal run `echo y >> /tmp/vs-out/l.txt`, then return: `y` shows. Open `é.txt`, run `sleep 3; echo y >> "/tmp/vs/$(printf 'e\xcc\x81').txt"` and click into Verstack before the 3 s end. Then only the watcher can see the write: `y` shows without a tab switch.
17. **This repository.** `mise run dev "$PWD"` in the repository. Open `docs/ROADMAP.md`, add a space at the end of a line, press ⌘S: `git diff` shows only that change. Run `git checkout -- docs/ROADMAP.md`: the editor shows the old text without a question.

Checks 18 to 22 are for the preview tab (B). Before 18 and before 22, make the test folders again and start `mise run dev /tmp/vs`.

18. **Preview.** Click `a.txt`: one tab, `a.txt` in italics, and focus stays in the tree. Press ↓: the same tab shows `é.txt`. Click `ro.txt`: still one tab. Click `sub`: the tab does not change.
19. **The tab stays.** Double click `l.txt`: its title is upright, and focus is in the editor. Click `a.txt`: an italic tab opens right of `l.txt`. Type `Z`: the title is upright at once. ⌘Z: it stays upright. Click `é.txt`, then double click its tab: upright. Click `ro.txt`, drag its tab one place to the left: upright.
20. **Tabs that exist.** Click `l.txt`: its tab becomes active, and no tab changes its file. Split Right on `l.txt`. With focus on the right, press ⏎ on `sub/a.txt` in the tree, then click the tab `l.txt` on the right. Click into the text on the left. Click `sub/a.txt` in the tree: the right split shows it, and the left split gets no new tab.
21. **Fast moves.** `mise run dev /tmp/vs-big`, expand `many`, click `f1.txt` and hold ↓ for 5 s: no frame freezes, and the row has one italic tab. In this repository, with rust-analyzer ready, expand `crates/app/src`, click its first file, hold ↓ to the last file and wait 1 s. Show Log lists `didOpen` only for the files where the selection stayed 0.5 s or longer.
22. **Disk and errors.** Click `a.txt`. Run `echo six >> /tmp/vs/a.txt`: `six` shows, and the title stays in italics. Run `rm /tmp/vs/a.txt`: the name is struck through. Click `é.txt`: it takes the place without a question. Run `head -c 4096 /dev/urandom > /tmp/vs/bin.dat` and click `bin.dat`: "Cannot open “bin.dat”: the file is not UTF-8 text." in an italic tab. A click on `é.txt` replaces it.

## Decisions

The lead decided these by the first principle of [PRODUCT.md](../PRODUCT.md): familiar, and different only if the old habit is clearly worse. The owner can change each of them.

1. **Only the person saves** (the owner, 2026-12-28; principle 5 of [PRODUCT.md](../PRODUCT.md)). JetBrains saves by itself. Verstack saves on ⌘S, ⌥⌘S and the answers of the person, and asks at each close that would lose text (5.2, 5.5). The cost: agents in the terminal read only saved text, and conflicts with the disk come more often (cases 4 and 6).
2. **⌘O stays for Go to Class and File** (stage 3). Open… has no key, as in the JetBrains keymap [KM].
3. **⌘W without tabs does nothing**, and ⌘⇧W closes the window. We think that JetBrains does the same (not checked).
4. **A file that is deleted on disk keeps its tab**, with the name struck through. This is different from JetBrains, which closes the tab [IDEA-90145]; Zed can do both [ZS]. `git checkout`, `git stash` and some formatters delete a file and write it again, and a closed tab loses its scroll and its undo.
5. **The tree shows `target` and the files that Git ignores**, as JetBrains does. Git in stage 3 dims them and keeps them out of search.
6. **The preview tab is on, without an option** (B). The owner asked for the habit of Sublime Text on 2026-12-28. JetBrains has the same tab, but off by default [I118402]. Its users were confused when it came on by itself [I118402] [I119663], so an option can come later.

## Sources

JetBrains documentation, version 2026.3 (the markdown versions at the same addresses with `.md` added):

- [KM] Keymap reference, macOS: https://www.jetbrains.com/help/idea/llms-keymap-macos.md
- [SR] Save and revert changes: https://www.jetbrains.com/help/idea/saving-and-reverting-changes.html
- [SS] System Settings: https://www.jetbrains.com/help/idea/system-settings.html
- [FC] File cache conflict: https://www.jetbrains.com/help/idea/file-cache-conflict.html
- [RO] Read-only files: https://www.jetbrains.com/help/idea/read-only-files.html
- [PT] Project tool window: https://www.jetbrains.com/help/idea/project-tool-window.html
- [TW] Tool windows: https://www.jetbrains.com/help/idea/tool-windows.html
- [SP] Speed Search in tool windows: https://www.jetbrains.com/help/idea/speed-search-in-the-tool-windows.html
- [EB] Editor basics (tabs, split screen): https://www.jetbrains.com/help/idea/using-code-editor.html
- [ET] Settings, Editor Tabs: https://www.jetbrains.com/help/idea/settings-editor-tabs.html
- [EG] Settings, Editor, General (On Save): https://www.jetbrains.com/help/idea/settings-editor-general.html
- [OP] Open, move, and close projects: https://www.jetbrains.com/help/idea/open-close-and-move-projects.html
- [FW] Work with files outside a project: https://www.jetbrains.com/help/idea/files-without-project.html
- [FT] File type associations, "Ignore files and folders": https://www.jetbrains.com/help/idea/creating-and-registering-file-types.html
- [AI] Add items to your project: https://www.jetbrains.com/help/idea/add-items-to-project.html
- [RN] Rename dialog for a file: https://www.jetbrains.com/help/idea/rename-dialog-for-a-file.html
- [SD] Safe delete: https://www.jetbrains.com/help/idea/safe-delete.html
- [LH] Local History: https://www.jetbrains.com/help/idea/local-history.html
- [RR] RustRover, Project analysis ("automatically excludes the target directory"): https://www.jetbrains.com/help/rust/project-analysis.html

Zed:

- [ZS] All settings: `autosave` (default off), `close_on_file_delete`, `file_scan_exclusions`, `project_panel.hide_gitignore`, `auto_reveal_entries`, "Preview tabs" (`preview_tabs`, read on 2026-12-28): https://zed.dev/docs/reference/all-settings

Sublime Text (for 3.1, read on 2026-12-28):

- [STapi] API reference: the flags `TRANSIENT`, `SEMI_TRANSIENT` ("used for the side-bar preview") and `FORCE_GROUP`, `Window.promote_sheet`: https://www.sublimetext.com/docs/api_reference.html
- [STset] Unofficial documentation, settings, `preview_on_click` (default true): https://sublime-text-unofficial-documentation.readthedocs.io/en/latest/reference/settings.html
- [SLSP] The LSP package for Sublime Text, issue 2298 "Don't start/attach language server for semi-transient views": https://github.com/sublimelsp/LSP/issues/2298

GPUI Kit 1.1.0 and GPUI 0.3.0, source in `~/.cargo/registry/src`, and https://gpui-kit.com/component:

- [KD] Dock: `gpui-base-1.1.0/src/dock/` (`mod.rs`, `panel.rs`, `tab_group.rs`, `layout/edit.rs`), `gpui-component-1.1.0/src/dock/`; https://gpui-kit.com/component/dock
- [KT] Tab bar: `gpui-component-1.1.0/src/tab/tab_bar.rs`, middle click in `src/dock/tab_panel.rs`
- [KTR] Tree: `gpui-base-1.1.0/src/tree.rs`, `gpui-component-1.1.0/src/tree.rs`
- [KDL] Dialogs: `gpui-component-1.1.0/src/dialog/`, `src/window_ext.rs`
- [KA] Alert: `gpui-component-1.1.0/src/alert.rs`
- [KN] Notifications: `gpui-component-1.1.0/src/notification.rs`
- [GP] GPUI: `gpui-0.3.0/src/window.rs` (`prompt`, `on_window_should_close`, `set_window_edited`), `src/app.rs` (`prompt_for_paths`, `on_app_quit`, `SHUTDOWN_TIMEOUT`), `src/app/context.rs` (`observe_window_activation`); `gpui_platform_macos-0.3.0/src/window.rs` (the alert sheet and its keys), `src/platform.rs` (quit without `applicationShouldTerminate`)

Issues:

- JetBrains: [I138563](https://youtrack.jetbrains.com/issue/IJPL-138563), [I72975](https://youtrack.jetbrains.com/issue/IJPL-72975), [I137099](https://youtrack.jetbrains.com/issue/IJPL-137099), [I127827](https://youtrack.jetbrains.com/issue/IJPL-127827), [I122818](https://youtrack.jetbrains.com/issue/IJPL-122818), [I128117](https://youtrack.jetbrains.com/issue/IJPL-128117), [I128125](https://youtrack.jetbrains.com/issue/IJPL-128125), [I126879](https://youtrack.jetbrains.com/issue/IJPL-126879), [I256423](https://youtrack.jetbrains.com/issue/IJPL-256423), [I59306](https://youtrack.jetbrains.com/issue/IJPL-59306), [I28532](https://youtrack.jetbrains.com/issue/IJPL-28532), [I59331](https://youtrack.jetbrains.com/issue/IJPL-59331), [I119403](https://youtrack.jetbrains.com/issue/IJPL-119403), [I3130](https://youtrack.jetbrains.com/issue/IJPL-3130), [I2188](https://youtrack.jetbrains.com/issue/IJPL-2188), [I3141](https://youtrack.jetbrains.com/issue/IJPL-3141), [I2214](https://youtrack.jetbrains.com/issue/IJPL-2214), [I12074](https://youtrack.jetbrains.com/issue/IJPL-12074), [I234484](https://youtrack.jetbrains.com/issue/IJPL-234484), [IDEA-89562](https://youtrack.jetbrains.com/issue/IDEA-89562), [IDEA-90145](https://youtrack.jetbrains.com/issue/IDEA-90145), [IDEA-124562](https://youtrack.jetbrains.com/issue/IDEA-124562), [IDEABKL-6460](https://youtrack.jetbrains.com/issue/IDEABKL-6460), [IDEABKL-6752](https://youtrack.jetbrains.com/issue/IDEABKL-6752).
- JetBrains, for 3.1: [I118402](https://youtrack.jetbrains.com/issue/IJPL-118402) (the option, its default, the arrow keys), [I118447](https://youtrack.jetbrains.com/issue/IJPL-118447) and [WEB48672](https://youtrack.jetbrains.com/issue/WEB-48672) (a preview became regular by itself), [I119663](https://youtrack.jetbrains.com/issue/IJPL-119663) (blinks when files move), [I258865](https://youtrack.jetbrains.com/issue/IJPL-258865) (a double click did not make the tab stay), [I118450](https://youtrack.jetbrains.com/issue/IJPL-118450) and [I118411](https://youtrack.jetbrains.com/issue/IJPL-118411) (Go to Declaration), [I177889](https://youtrack.jetbrains.com/issue/IJPL-177889), [I59209](https://youtrack.jetbrains.com/issue/IJPL-59209), [I59716](https://youtrack.jetbrains.com/issue/IJPL-59716).
- Zed: [Z5576](https://github.com/zed-industries/zed/issues/5576), [Z5713](https://github.com/zed-industries/zed/issues/5713), [Z16709](https://github.com/zed-industries/zed/issues/16709), [Z42253](https://github.com/zed-industries/zed/issues/42253), [Z60066](https://github.com/zed-industries/zed/issues/60066), [Z63409](https://github.com/zed-industries/zed/issues/63409), [Z65142](https://github.com/zed-industries/zed/issues/65142).

**Not found or not checked:**

- We did not run a JetBrains IDE or Zed. Behaviour marked "not documented" is our understanding, not a test: ← and → in the tree, focus after ⏎, ⌘W without tabs, ⌘W with focus in a tool window. [I138563] only suggests that ⌘1 hides a focused tool window.
- Defaults that the JetBrains documentation does not give: the two autosave options, "Mark modified", "Show directory for non-unique file names", "Folders Always on Top", "Excluded Files", "When the current tab is closed, activate".
- The tab limit: 10 in [EB], 30 in [I59306].
- Whether JetBrains sorts names in natural order, and how it shortens equal tab names. A file that is open only in the other split: by default a jump activates its tab there ([navigation.md](navigation.md), section 1).
- How JetBrains acts on a read-only file when the person types in it.
- Whether the row content of the kit tree can stop the toggle of a folder on one click.
- Whether the native alert sheet makes the window inactive, and so starts a save. It does no harm.
- The cost of a tree update in the kit with 50,000 rows: not measured.
- How the watcher reports decomposed (NFD) names on macOS: not tested.
- Preview tab (3.1). We did not run Sublime Text. Its official documentation has no page about the side bar; the facts come from its API reference, the unofficial documentation and [SLSP]. Not found: where Sublime puts a new preview tab in the row, and whether a drag or a split makes it regular. Not found for JetBrains: where a preview tab stands, what a drag or a split does, and what a click on a file in another split does. The times 300 ms and 500 ms are our guesses: measure them with the owner.
