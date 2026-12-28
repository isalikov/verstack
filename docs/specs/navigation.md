# Navigation: declarations, Back and Forward, usages

State: done. Part 1 exists since 2026-12-28: ⌘B, ⌘ with a click, a middle click, the ⌘ hover, ⇧⌘B, ⌥⌘B, Show Usages ⌥⌘F7, the chooser at the caret, Back and Forward (section 4), and the lock of library and generated files with banners B7 and B8 (section 3). We checked them in the application on a sample crate, but not banner B8 and not mouse buttons 4 and 5. Part 2 exists since 2026-12-28: Find Usages ⌥F7, the Find tool window ⌘3 with Rerun and Stop, Next and Previous Occurrence, old results after edits, the wait for a server that loads, and ⌥F7 in the chooser (section 5). We checked it in the application on crates with 10,001 usages in 1,001 files and in one file, and with a library search, but not the header for an incomplete list, `Outdated` after Rerun and a server restart. Part 3 exists since 2026-12-28: the usages at the caret, their marks on the scrollbar, ⇧⌘F7, ⌘F7 and ⌘G (section 6). We checked it in the application on a small crate, on 10,001 ranges in one file, in two splits, with the focus in the tree and in `string.rs` (168 ranges, 52 ms), but not the answer `complete: false` while the server loads.

Stage 2, step 4 of the [roadmap](../ROADMAP.md). The person goes from a name to its declaration, its type and its implementations. Back and Forward return through the places. Find Usages lists all usages of a name, and the usages of the name at the caret are highlighted. The path to the server is in [language-server.md](language-server.md), section 7.

Marks: **Proposal**: our decision, not a fact of another product. **Later**: not in step 4; the table "Step 4 and later" says what the person loses. Codes in square brackets point to "Sources". We read rust-analyzer at tag `1.101.0` of rust-lang/rust (`src/tools/rust-analyzer`), GPUI 0.3.0 and `gpui_platform_macos` 0.3.0 in `~/.cargo/registry`. From JetBrains we read the docs of 2026.3, the macOS keymap, and the registry and advanced settings of RustRover 2026.3.3 (build RR-263.9005.96) that is on this Mac. We did not run RustRover. We ran rust-analyzer 1.101.0 on a sample crate; section 8 has the results.

## Purpose

Most of a work day is reading code. ⌘B and ⌘ with a click go to a declaration in less than a second, also into the standard library. ⌘[ goes back to the exact place where the person was, also after edits. ⌥F7 lists all usages, also 10,000 of them, without a pause of the window. The person trusts each jump: it never goes to a wrong place because the text changed, and a file of a library never changes by mistake.

## 1. What JetBrains does

- **Go to Declaration or Usages** ⌘B, ⌘ and a click, a middle click. On a usage it goes to the declaration. On the declaration it shows the usages in a popup; with only one usage it goes there [WSN] [KM]. With ⌘ held, a name under the mouse becomes a link, a tooltip shows its declaration, and a click goes there. ⇧⌘ does the same for the type [WSN].
- **Go to Type Declaration** ⇧⌘B, ⌃⇧B, ⇧⌘ and a click. **Go to Implementation(s)** ⌥⌘B, ⌥⌘ and a click [KM] [SCN]. Several targets give a popup to choose from.
- **Back** ⌘[, ⌥⌘←, mouse button 4; **Forward** ⌘], ⌥⌘→, button 5 [KM]. The history has at most 150 places [RR]. It is one history for all splits [I59696].
- **Find Usages** ⌥F7 shows the results in the Find tool window ⌘3 at the bottom. A new search replaces the results in the same tab by default. The window can group by file and other things, and can show or hide read and write access. Rerun is ⌘R; Previous and Next Occurrence are ⌥⌘↑ and ⌥⌘↓ [FHU] [FTW] [KM]. From 1,000 results it warns about too many results [ADV].
- **Usages at the caret.** When the caret is on a name, the IDE highlights all its usages in the file. An option turns this off. Highlight Usages in File ⇧⌘F7 does it by hand; Find Usages in File ⌘F7 does the same and selects the first usage [FHU] [CE] [RR]. Show Usages ⌥⌘F7 shows them in a popup [KM].
- **Splits.** When the target file has a tab in the other split, JetBrains activates that tab by default. It does not open a second tab in the active split [ADV] [RR].
- **Library files** are read-only by default and show no lock. Other files outside the project ask before the first edit. Generated sources are often read-only too [RO] [NPF].

Lessons from issues:

| Issue | What went wrong | Lesson |
|---|---|---|
| [I5485], [I41002] | After typing in one tab and a click on another tab, Back went to a wrong place | A change of the active editor records the place that the person leaves |
| [I4012] | Back went to an older caret, not to the caret just before ⌥⌘B | Save the newest caret when leaving a place |
| [I8321], [I28494] | Lines added above a place sent Back to a wrong line | Places move with the text |
| [I168211], [I163160] | Back showed the place at another height in the view | Back restores the scroll |
| [I47765] | Back opened files that the person had closed | JetBrains keeps this; an option is Later |
| [I59696], [I3564] | One history for all splits moves the focus between splits | JetBrains keeps one history; per split is Later |
| [I118445] | Back acted differently after a preview tab | Only a view with the focus records places |
| [I4035] | Go to Line did not record a place | Each jump of the caret records, also later ones |
| [I105805] | The underline showed on ⌘, but a click did nothing | Underline only a name that has a target |
| [I29509] | The ⌘ tooltip covered the name, and the click missed | Nothing covers the name under the mouse |
| [I156979], [I141825] | With LSP, ⌘B on a declaration did nothing | On the declaration itself, show the usages |
| [I138455] | A jump opened a second tab of a file that the other split showed | Use the tab in the other split |

## 2. Go to Declaration, Type Declaration, Implementation

### 2.1 Keys

| Action (Find Action name) | Keys and mouse | Question |
|---|---|---|
| Go to Declaration or Usages | ⌘B, ⌘ and a click, a middle click | Declaration (`textDocument/definition`) |
| Go to Type Declaration | ⇧⌘B, ⇧⌘ and a click | Type Declaration |
| Go to Implementation(s) | ⌥⌘B, ⌥⌘ and a click | Implementation |
| Show Usages | ⌥⌘F7 | Usages, in the chooser |

The actions are in the Navigate menu, and Show Usages in Edit | Find Usages. They work in a view of a file that a language service handles; else they are grey. ⌃⇧B stays Select Left, as macOS text views have it (proposal). The question uses the primary caret.

### 2.2 One question

1. The action asks the question for the primary caret, in the current snapshot.
2. After 0.5 s without an answer, a hint at the caret says "Waiting for rust-analyzer…" (language-server.md, Hang).
3. These cancel the question: ⎋, a caret move or an edit in that view, a new navigation, or the focus going to another view or window. The future is dropped, and `lsp` sends `$/cancelRequest`.
4. If the answer is "content modified", `lsp` asks again once, without a sign [RAdisp]. The second request goes with the texts that the server has at that time. If the asked document changed after the question, or the second answer is also "content modified", the answer is `Outdated`. `app` does not ask again: a hint says "The code changed. Try again."
5. While the server loads, it answers an empty list at once [RAdisp] (measured in section 8). An empty answer with `complete: false` is not "no target": Verstack keeps the hint and asks again when the state becomes Ready (proposal). `NotReady` after `can` gave `Yes` means the same: the document has edits that wait until the server loads. A non-empty answer works at once. If the state is Ready already when such an answer comes, Verstack asks again at once: `complete` has the state at the time of the question, and `lsp` can leave out all places. If that answer is also empty and not complete, the hint says "No … here." (decision of the lead).
6. While a question waits for Ready, the close of its hint cancels it, so that the window does not jump later without a sign. The question of item 1 keeps its rule: a scroll closes the hint but does not cancel the question (decision of the lead).
7. If the service is stopped, failed, not installed or in Safe Mode, a hint names the state, for example "rust-analyzer is not running." (proposal).

A **hint** is a popup of one line near the caret. The next key, click or scroll closes it (proposal).

### 2.3 The answer

| Answer | Behaviour |
|---|---|
| No target | A hint: "No declaration here.", "No type declaration here." or "No implementations here." A primitive type such as `i32` has no type declaration [measured]. |
| One target | Verstack goes there (2.4). |
| Many targets | The chooser of [actions.md](actions.md), section 3, at the caret. The noun of its empty text is "declarations" or "implementations". |
| One target, and it is the name at the caret (⌘B only) | The person is on the declaration. Verstack asks the Usages question and shows the result as Show Usages does. |

**On the declaration.** rust-analyzer answers ⌘B on a declaration with that declaration: the target is the asked word [measured]. Rule: if each target is in the same document and its name range holds the asked offset, the person is on the declaration. Show Usages then gives: no usage, the hint "No usages of “‹name›” found."; one usage, go there; more, the chooser with one row per usage [WSN]. ⌥F7 in this chooser runs Find Usages for the same name (proposal). The `fn` keyword also gives itself as the target, so ⌘B on `fn` shows the usages that the server gives for it.

**Rows of the chooser.** The main text is the line of the target, without its indent, with the name range marked. A line longer than 200 characters shows 100 characters on each side of the name, cut at grapheme boundaries. `app` makes this text, as for the rows of Find (5.2). The detail is the path from the project root, or the library name (section 3). The right text is the line number. The empty field says what the list is, in the words of the header of Find (5.2): "Usages of “target”: 3", "Implementations of “area”: 2", "Declarations of “x”: 2" (decision of the lead). Rows are in this order: files of the project, then other files; by path; by line (proposal). Typing filters the rows by the line text and the path. 66 implementations of `String` came in one answer of 27 KB [measured]; the chooser draws only the visible rows.

**Macros** [RAnav] [measured]:

- A name that the macro call gives, as `made` in `make_fn!(made)`, goes to that name in the call.
- A name that the macro body writes gives two targets: the name in the `macro_rules!` body, then the macro call. The chooser shows both.
- `println!` and other macros of the standard library go to their `macro_rules!` in the library.
- Verstack cannot show the text of an expansion. Expand Macro is Later.

**Generated files.** A name from `include!(concat!(env!("OUT_DIR"), …))` goes into the folder `target/rust-analyzer/debug/build/…/out/` of the project, because Verstack gives rust-analyzer its own target folder [measured] (language-server.md, section 2). Section 3 says how such a file opens.

### 2.4 Where a target opens

1. If the active editor shows the document of the target, only its caret moves. The tab keeps its state (window.md, 3.1).
2. Else, if the active split has a tab of the file, that tab becomes active.
3. Else, if another split has a tab of the file, that tab becomes active, and its split becomes the active split. This is the default of JetBrains [ADV] [RR].
4. Else the file opens as a regular tab in the active split, as ⏎ in the Project tool window does.

In steps 2 to 4, a preview tab that shows the file becomes regular (window.md, 3.1).

The caret goes to the start of the name range, without a selection. If the line is not visible, the view scrolls the line to the middle of the view (proposal) [I163160]. The focus goes to the view. A file that cannot open shows B4 of window.md.

A target in another file comes as a line and a column on disk, and Verstack clips it to the text. A target in the same document moves with the edits that came after the question (language-server.md, section 4).

### 2.5 ⌘ and the mouse

- When ⌘ is the only modifier held and the mouse is over the text, Verstack asks Declaration for the position under the mouse. It asks again when the mouse goes to another word, or when ⌘ goes down while the mouse rests. A new question drops the old one. ⇧⌘ asks Type Declaration, ⌥⌘ asks Implementation.
- If the answer has a target, the server also gives the range of the asked word. That range gets an underline and the link colour `#61afef` of the theme. The pointer becomes a hand [WSN]. Without a target there is no underline [I105805]. With `complete: false` there is no underline.
- The underline goes when ⌘ goes up, when the mouse leaves the range, on an edit, a scroll, or a change of focus.
- A click on the underlined range first moves the caret there, as a click does, then acts as the key of 2.1 (proposal). So Back returns to the clicked name. A ⌘ click without an underline is a plain click and shows no hint.
- Step 4 shows no tooltip on ⌘ (Later). A later tooltip never covers the name [I29509]. While the keys of a link are held, a rest of the mouse opens no Quick Documentation. A popup that is open already stays by its own rules (decision of the lead).
- Answers come in about 1 ms after the first question [measured], so the underline needs no delay. The first question after Ready took 0.39 s on the sample crate and 0.85 s on this repository (language-server.md).

GPUI gives the modifiers with each mouse move and as a separate event, and the pointer style `PointingHand` [GP].

## 3. Library and generated files

| File | Example | Opens | Edits | In the tree |
|---|---|---|---|---|
| Library source | the toolchain sources (`…/lib/rustlib/src/rust/library/…`), `~/.cargo/registry/src/…`, `~/.cargo/git/checkouts/…` | as a regular tab with a lock, banner B7 | refused, as for a read-only file (window.md, case 7) | no |
| Generated by Cargo | each file in the Cargo target folder `target` of the project | as a regular tab with a lock, banner B8 | refused | yes, under `target` (window.md, 2.2) |
| Other file outside the root | a path dependency in a parent folder | as each file | allowed | no |

Facts:

- rust-analyzer treats packages from the registry and from git, and the toolchain sources, as libraries. Packages from paths are local [RAcw]. For a library file it ignores the text of `didOpen` and all `didChange`: the disk is the truth [RAnotif]. We saw it: after a line was added at the top of `string.rs`, the server answered as for the file on disk [measured].
- The toolchain sources are writable on disk for the user [measured]. So the file mode cannot tell that a file is a library.
- rust-analyzer does not watch library files. Only `didSave` makes it read such a file again [RAnotif].
- rust-analyzer treats the `out` folders of build scripts of local packages as local files [RApw]. In JetBrains, generated sources are often read-only [RO].

Decisions (proposal):

- Library sources are read-only, as in JetBrains. An edit there would also make the answers of the server wrong.
- Generated files are read-only, because the next build replaces them.
- The Rust service tells `app` which paths are library sources and which are generated (`LanguageService::origin`). The rule compares real paths with three folders, which `lsp` learns when it looks for rust-analyzer, not on the UI thread:
  - the toolchain folder of rustup, if rust-analyzer comes from rustup; a server from `PATH` or `VERSTACK_RUST_ANALYZER` gives no toolchain sources;
  - `CARGO_HOME`, else `~/.cargo`: `registry/src/…` and `git/checkouts/…` in it;
  - `CARGO_TARGET_DIR`, else `target` in the root.
- Before the first start the folders are not known, and each file is a file of the person. `build.target-dir` in `.cargo/config.toml` and a root inside a Cargo workspace are not read: their generated files open as files of the person (Later).
- The file gets `didOpen`, as each `.rs` file does (language-server.md, section 4). When Verstack reloads a library file from disk, `lsp` also sends `didSave` for it, so the server reads it again. While the server loads, the reload waits with the other held edits, and no `didSave` goes.
- No question of trust. Reading a file runs nothing, and the trusted server already reads these files.
- Library files are not in the Project tool window. Select In ⌥F1 on such a tab does nothing and shows the hint "The file is outside the project." An External Libraries node is Later.
- rust-analyzer gives no problems for library files, so the Problems tool window shows none.

**B7. Library** (an information banner):

> “‹name›” is a file of the library ‹library›. Verstack does not change libraries.

‹library› is the crate name and version for the registry (`serde 1.0.219`), the repository name and the commit for git (`serde (git 1a2b3c4)`), and the crate name and the toolchain name for the toolchain (`alloc (Rust 1.101.0)`, or `alloc (Rust stable)` for a channel). The crate name of a git package is only in its `Cargo.toml`, and the rule reads no file.

**B8. Generated** (an information banner):

> Cargo generated “‹name›”. Verstack does not change it, because the next build replaces it.

## 4. Back and Forward

| Action | Keys and mouse |
|---|---|
| Back | ⌘[, ⌥⌘←, mouse button 4, the back swipe of a mouse that sends swipes |
| Forward | ⌘], ⌥⌘→, mouse button 5, the forward swipe |

GPUI 0.3.0 gives buttons 4 and 5 and the swipe of such mice as navigation buttons [GPM]. The actions are in the Navigate menu, grey when there is no place to go.

**The history** (proposal, from the lessons of section 1):

- One history per window. It has at most 150 places, as in JetBrains [RR]. The oldest place goes first.
- A place is a document path, a position, the split, and the height of the caret line in the view.
- One entry is the **current** place. It follows the person: when the person leaves it, it gets the newest caret and scroll of the view that had the focus [I4012].
- These record a jump: each action of this spec, the open of a row in Find, Problems and the Project tool window, and each change of the active editor to another document (a click on a tab, the tab keys, a close, the focus going to another split). Go to Line, Search Everywhere and Go to File record when they come [I4035].
- A jump saves the current place, removes all places after it, and adds the place reached as the new current place.
- A jump to the same line of the same document records nothing. This is the only join (proposal). A join over more lines would lose Back after ⌘B to a declaration three lines above.
- Caret moves by keys, by clicks and by scrolls record nothing.
- A preview tab that the person only looks at records nothing. Its place records when its view gets the focus [I118445].
- Back saves the current place and goes to the place before it. Forward goes to the place after it.
- The newest jump, Back or Forward wins. While a place opens, the person is at that place in the history: a second Back does not save the view of the last focus into it. A place that opens after a newer go came opens nothing (decision of the lead).

**Going to a place.** Back and Forward open the place by 2.4, in the split of the place. If that split is gone, they use the active split. They activate that split and focus its view, as JetBrains does [I59696]. The caret goes to the saved position, and the view scrolls so the caret line is at its saved height [I168211].

| Case | Behaviour |
|---|---|
| Edits in an open document | Places move through the patches, as old highlights do ([editor.md](editor.md)) [I8321] [I28494]. A place inside removed text goes to the start of the removal. |
| The document closes | Its places keep a line and a column. When the file opens again, they turn into positions. A line after the end goes to the end. |
| The file is closed | Back opens it again as a regular tab, as JetBrains does [I47765]. |
| The file is deleted on disk | If a tab still shows the document (window.md, cases 5 and 6), Back goes there. Else Back removes the place and goes to the one before it. |
| The file changed on disk while closed | The line and the column stay; they can point to other text. |
| A library or generated file | It opens read-only again (section 3). |
| The window closes | The history goes. Keeping it is Later. |

## 5. Find Usages and the Find tool window

### 5.1 Keys

| Action | Key | Where |
|---|---|---|
| Find Usages | ⌥F7 | editor |
| Find Usages in File, Highlight Usages in File | ⌘F7, ⇧⌘F7 | editor, section 6 |
| Find (tool window) | ⌘3, as ⌘1 in window.md 2.1 | everywhere |
| Rerun | ⌘R | Find tool window; there it wins over Replace ⌘R |
| Next Occurrence, Previous Occurrence | ⌥⌘↓, ⌥⌘↑ | everywhere; they open the next or previous result of Find. Grey without results. |
| Jump to Source | ⏎, F4, a double click | Find tool window |

Find Usages and its two siblings are in Edit | Find Usages, as in JetBrains. Show Usages, Next Occurrence and Previous Occurrence are there too (proposal).

### 5.2 Behaviour

1. ⌥F7 asks the Usages question at the primary caret, without the declaration (`includeDeclaration: false`), as JetBrains lists no declaration.
2. A null answer (no symbol at the caret) gives the hint "No symbol here." An empty list gives the hint "No usages of “‹name›” found." A search that fails, or that the person stops, also ends with a hint at the caret. The tool window does not open for them, and an old list stays in it, with its header, Rerun and ⌥⌘↓ (proposal).
3. Else the Find tool window shows with the first result selected (proposal). ‹name› is the word that touches the caret.
4. The window gets the focus once in a search: at its first show, after 300 ms, at "Waiting for rust-analyzer…" or with the rows. It gets it only if the focus is still where it was at ⌥F7, and no open document changed since ⌥F7: an edit is the person at work. Rerun leaves the focus where it is (proposal).
5. The Find tool window has the place and size of the Problems tool window: at the bottom, 30% of the height ([diagnostics.md](diagnostics.md), section 5). They share that place: one shows at a time, as tool windows at the bottom do in JetBrains.

**Header.** "Usages of “‹name›”: 10,001 in 101 files". While the search runs: "Searching for usages of “‹name›”…" after 300 ms, as the chooser does, and a Stop button. Stop shows only while the header says "Searching…" or "Waiting…". After the first search the header has a Rerun button. Without a search the window says "Find Usages ⌥F7 shows its results here." (proposal).

**Groups and rows.** As the Problems tool window: one group per file, expanded, with the file name, the folder in grey and the count. Files of the project come first, by path. Then come the files of libraries (section 3); their group shows the library name of B7 in place of the folder (proposal). A result row shows the line number in grey and the line without its indent, with the usage marked. One row per usage. A line longer than 200 characters shows 100 characters on each side of the usage, cut at grapheme boundaries. Rows of a file that is not open read their text from disk in the background. All rows are read before the list shows: 1,001 files that were not open took 28–85 ms [measured], so the list does not read visible groups first.

**Keys.** ↑ and ↓ select, ← and → collapse and expand a group, ⏎, F4 and a double click open the place by 2.4 and focus the editor. On a group they collapse or expand it (proposal). ⎋ focuses the editor, ⇧⎋ hides the window. While the search runs, ⎋ in the window stops it, and the next ⎋ focuses the editor (proposal).

**A new search** replaces the results only when it has rows. While it runs, the header says "Searching for usages of “‹name›”…", and the old rows stay below. A search that runs is cancelled by a new one: its future is dropped and the server answers "canceled by client" [measured]. Results in new tabs are Later.

**Many results.** rust-analyzer gives all results in one answer. 10,000 usages took 150 ms and 1.7 MB of JSON [measured]. `lsp` parses the answer and `app` builds the groups off the UI thread. The list draws only the visible rows. On the UI thread, 10,001 places in 1,001 files took 2 ms, the visible rows 0.06 ms or less, and an edit in a file with 10,001 results 0.04 ms; the first edit took 2.6 ms, because it converts the places from lines to offsets [measured]. Verstack shows no "too many results" question: the work is already done (proposal).

**Usages in libraries.** For a name of a library, rust-analyzer also searches the other libraries. Usages of `String::new` from inside `string.rs` gave 27 results in several library crates and took 1.3 s [measured].

**Read and write.** The answer of `textDocument/references` has no kind: rust-analyzer drops it [RAreq]. Only `textDocument/documentHighlight` gives Read and Write, for one file [RAproto]. So step 4 shows no read and write marks in Find. Later: ask `documentHighlight` once per group as the group becomes visible, and add marks and the filters "Show read access" and "Show write access". rust-analyzer answers it also for a file that is not open, 100 ranges in 1 ms [measured], but LSP does not promise this.

**Comments and strings.** rust-analyzer finds only real usages. A comment and a string with the same word gave no results [measured]. A text search in comments and strings comes with Find in Files (stage 3).

**Old results.** Results in an open document move with its edits. A result whose text an edit removed stays, struck through, with its old text, and opens at the place where the text was. After the first edit in a file of the results, the header adds "The code changed. Rerun ⌘R." (proposal). Results in a file that is not open stay; if the file changes on disk, their lines can be wrong. If a file is deleted, its group goes. "content modified" during the search makes `lsp` ask again once [RAdisp]. If the asked document changes before the answer, the answer is `Outdated`. `lsp` also gives `Outdated` after a second "content modified", for example when the person types in another file while the server loads [measured]. The search then asks again at its moved place after 300 ms without an edit, until it has an answer or the person stops it; the header stays at "Searching…" (proposal). The place of the search moves with edits too. If its document closed, Rerun opens it again without a tab for the question, and the document closes when the search ends. A complete empty answer of Rerun removes the rows, and the window says "No usages of “‹name›” found."; another failure of Rerun keeps the rows, and the header says why.

**While the server loads.** An empty list with `complete: false`: the header says "Waiting for rust-analyzer…", and the search runs again when the state is Ready. A list that is not empty shows, and the header adds "rust-analyzer is still loading: the list can be incomplete. Rerun ⌘R." Verstack does not run it again by itself, so rows do not change under the person (proposal).

## 6. Usages in the file at the caret

- The view with the focus asks the HighlightUsages question (`textDocument/documentHighlight`) when its primary caret rests 100 ms after a move, or 500 ms after an edit (proposal). With 100 ms after an edit, the ranges came at the last letter of each known name and went at the next key while a person typed with 190 ms between keys (lead, 2026-12-28). Zed waits 75 ms [ZS]; the JetBrains delay is not documented. The answer takes 0–1 ms, 51 ms in a library file of 3,846 lines, and 640–754 ms for 10,001 ranges in one file [measured]. A caret that moves inside the ranges asks nothing, because the name is the same. A caret that moves with ↓ held asks nothing until it rests [measured].
- Only with one caret and no selection (proposal).
- Only the view with the focus asks. When another view gets the focus, the ranges of a view go, but kept ranges stay. While the focus is in a tool window, the tree or a bar, the ranges stay as they are. When the focus comes back, the view asks again after the rest (proposal).
- Read and text ranges get the background `#d2e0ff2f`; write ranges get `#abb2bf26`. Both have a border `#7f848e`. These are the One Dark Pro colours for word highlights [ODP]. They go into the object `verstack` of the theme file ([theme.md](theme.md)). rust-analyzer marks a `let` binding and an assignment as Write, a read as Read, and calls and declarations without a kind [measured].
- **Scrollbar.** Each usage range has a mark on the scrollbar, one mark for each pixel row as for problems. The marks of usages are below the marks of problems, so an error always shows. Read and text marks are `#61afef66`, write marks `#61afefb3`, in the object `verstack` too: both are quieter than a warning, and a write wins over a read on one row (proposal).
- The old ranges stay while the caret is inside one of them or at the place of the question: on `fn` the ranges can leave out the caret. When the caret leaves them, they go at once. An edit removes them at once, also kept ranges. Ranges for an old version are dropped. The view moves no range.
- While the server loads the answer can be null [measured]; `lsp` gives an empty list with `complete: false`. Verstack asks again when the state becomes Ready. In our run on 1,001 files the question at 2.7 s waited 3.7 s and then answered [measured].
- On `fn`, `return`, `?`, `break`, loops, `async` and closures, rust-analyzer highlights the exit points, break points, yield points or captures [RAgd]. Verstack shows what it gives.
- Find matches draw over usage ranges (proposal).
- **Highlight Usages in File** ⇧⌘F7 asks at the caret and keeps the ranges until ⎋ or an edit. While they stay, ⌘G and ⇧⌘G in the text select the next and previous range, around the ends of the file, instead of Find Next. In the find field ⏎ stays Find Next. **Find Usages in File** ⌘F7 does the same and selects the first range in the file [FHU] [RR]. Both are in Edit | Find Usages. If the server finds nothing at the caret, both show the hint "No symbol here." at the caret. An error shows the same hint as for ⌘B (2.3).
- ⎋ in the text: a popup or the chooser closes first, then the kept ranges go, then the find bar closes, then the selection and the carets go (proposal).
- **Speed.** On the UI thread, 10,001 ranges took 0.23 ms to arrive and 2.6 ms in their first frame, which puts the marks on the scrollbar. A frame with them took 0.2 ms to lay out and 0.17 ms to paint; without them, 0.2 ms and 0.13 ms. A caret step took 5–12 µs inside a range and 12 µs out of it, and the frame after it the same as other frames [measured].
- A setting that turns the highlight off is Later.

## 7. Edges

| Case | Behaviour |
|---|---|
| Server loading | 2.2 step 5, 5.2 and section 6. |
| Slow answer | "Waiting for rust-analyzer…" after 0.5 s; ⎋ cancels. |
| Answer for an old text | An edit during a question gives "content modified": `lsp` asks again once. An edit of the asked document gives `Outdated`. A target in the same document moves with later edits; elsewhere it is clipped. |
| A file of another language | The actions are grey. Stage 4 adds servers. |
| A target file over 128 MB or binary | B4 of window.md. |
| Unicode | Positions are UTF-8 bytes (language-server.md). A target on disk has a byte column; Verstack converts it when the file opens. A row of Find cuts the line at grapheme boundaries. |
| Two views of one document | Usage ranges only in the view with the focus; kept ranges stay in their view. Back opens the place in the split of the place. |
| A target inside a macro expansion | The call site, or the two places of 2.3. |
| Server restart | Questions get `Stopped` and drop their hints. Find results stay. |

## 8. Numbers

We ran rust-analyzer 1.101.0 (4fe83d837 2026-12-22) on 2026-12-28 on a sample crate without dependencies, with the settings of language-server.md but without the check on save. The crate had a `main.rs` with two `macro_rules!`, an `include!` of a file written by `build.rs`, a trait with two implementations, a comment and a string with the word `target`, and 100 files with 100 calls of `crate::target()` each.

| Question | Time | Answer |
|---|---|---|
| definition, references while loading | 1–3 ms | empty list |
| documentHighlight while loading | 0 ms | null |
| Ready (quiescent) | 3.9 s after start | |
| first definition after Ready | 391 ms | |
| definition, typeDefinition, implementation after that | 0–2 ms | |
| definition on the declaration name | 0 ms | the declaration itself |
| implementation on `String` | 2 ms | 66 places, 27 KB |
| references of `target` | 142–151 ms, three runs | 10,001 places, 1.7 MB |
| references from `String::new` in `string.rs` | 1,342 ms | 27 places, also in other library crates |
| documentHighlight | 0–1 ms; 51 ms in `string.rs` | |
| a request, then an edit at once | | "content modified" (-32801) |
| `$/cancelRequest` | | "canceled by client" (-32800) |

## Step 4 and later

| Later | What the person loses |
|---|---|
| A tooltip on ⌘ and the mouse; Quick Definition ⌥Space | sees a declaration only after a jump or with F1 |
| Read and write marks and filters in Find; group options; preview; exclude; export; tabs per search; Recent Find Usages | reads all usages in one list |
| A history per split; an option to skip closed files; Last Edit Location ⇧⌘⌫; Recent Locations ⇧⌘E; a history kept after a close | uses one history per window |
| External Libraries in the Project tool window | reaches library files only by jumps |
| Expand Macro; Go to Super Method ⌘U; a force click | reads macro bodies |
| A setting for usages at the caret | cannot turn the highlight off |
| The name of the `impl` or the module in a row of the chooser, when we have a structure of the file | two implementations in one file give rows that differ only in the line number |

## Contract

- **`language`**: `targets` answers the questions Declaration, TypeDeclaration and Implementation with `Targets`: a `Place` of each target name, and the range of the asked word in the asked snapshot if the server gives it (for the underline). `Targets::on_declaration` is the rule "on the declaration". `usages` answers a list of `Place`, or none if no symbol is at the offset. `highlight_usages` answers ranges in the asked snapshot, each with an `Access`: read, write or text. `Answer::complete` is false while the server loads. A question with an old snapshot, or an edit of the asked document before the answer, gives `Outdated`. `origin` tells whether a path is a library source or generated, with the library name.
- **`lsp`**: declares `linkSupport` for definition, type definition and implementation, and support for `documentHighlight` and `references`. `can` answers `Yes` for each question whose provider the server declares. It turns locations into `Place`: `At::Open` with the version of the text that the server has for an open document, `At::Disk` with a line and a byte column for other files. It leaves out a place in an open document whose full text waits until the server loads; then `complete` is false, and the log records it. It asks again once after "content modified", then gives `Outdated`. A drop of the future cancels the request, also the second one. It sends `didSave` after a reload of a library file. The log records each question with its method, its time and the count of results, never a text of the code or of the answer.
- **`editor`** (GPUI): an underline range with a colour and the hand pointer; usage ranges for one version, with two backgrounds, a border and marks on the scrollbar, dropped at an edit; the event of a caret that rests; ⌘ hover and ⌘ click events with the offset and the modifiers; a caret jump that scrolls a line to the middle or to a given height; the current caret height for the history.
- **`app`**: the actions, keys and menus of this spec; the hint popup; the use of the chooser; the Find tool window; the opening rules of 2.4; banners B7 and B8 and the read-only views; the history of section 4. The history and the grouping of results have no GPUI types, so a test needs no window.
- Tests (skill `testing`): the history (jump, Back, Forward, the same-line join, places moved by an edit, a deleted file); the rule "on the declaration"; the path rules of section 3; the conversion of answers into places; one ask again after "content modified"; `Outdated` after an edit of the asked document; the rule when usage ranges stay, go or are dropped.

## Done when

Use a sample crate as in section 8. Each check runs in `mise run dev` with the crate as the root.

1. **⌘B.** On `target()` in `main` the caret goes to `fn target` in under 0.5 s after Ready. ⌘[ returns to the call, ⌘] goes again.
2. **On the declaration.** ⌘B on the name `target` shows the chooser with 10,001 usages without a pause. In a function with one call, ⌘B on its name goes to the call.
3. **Mouse.** Hold ⌘ over `target()`: it is underlined in blue, the pointer is a hand; release ⌘: the underline goes. Over whitespace and over the comment: no underline. ⌘ click goes to the declaration; ⌘[ returns to the clicked name.
4. **Library.** ⌘B on `String` opens `string.rs` with a lock and B7. Typing changes nothing. ⌥F1 shows the hint. ⌘B inside that file works.
5. **Macros.** ⌘B on `made()` goes into `make_fn!(made)`. ⌘B on `hidden()` shows the chooser with two rows.
6. **Generated.** ⌘B on `generated()` opens `gen.rs` under `target` with a lock and B8.
7. **Many targets.** ⌥⌘B on a trait name shows two rows; ⌥⌘B on `String` shows 66 rows, and typing `byte` filters them.
8. **No target.** ⇧⌘B on a local `i32` shows "No type declaration here."; the next key closes the hint.
9. **Loading.** Restart the server and press ⌘B at once: "Waiting for rust-analyzer…" shows, and the jump happens when the server is Ready. ⎋ before that cancels it.
10. **History.** Type in `main.rs` at line 20, click the tab of another file, press ⌘[: the caret is back at line 20. Add five lines above a saved place, go back: the caret is on the same text. Close the tab, press ⌘[: the file opens again.
11. **Splits.** Show `f1.rs` in the right split. Focus the left split, press ⌥F7 on `target` and open a row of `f1.rs`: the right split becomes active with its tab, and no second tab opens.
12. **Find Usages.** ⌥F7 on `target`: the Find tool window shows 10,001 usages in 101 files, grouped, and the window does not freeze. ⌥⌘↓ opens the next usage. ⌥F7 on another name replaces the list.
13. **Old results.** Delete a call in `f0.rs`: its row is struck through and the header offers Rerun. ⌘R in the window gives 10,000.
14. **Highlight.** Put the caret on `v` in `main`: its `let` and the assignment get the write background, the reads the read background. Move the caret to whitespace: the highlight goes at once. ⇧⌘F7 keeps it; ⌘G goes to the next one.

## Decisions

1. **Definition for ⌘B**, as language-server.md says. The declaration of rust-analyzer differs only for outline modules, items of trait implementations and fields in patterns [RAdecl]. For the trait item JetBrains has Go to Super Method ⌘U [KM] (Later).
2. **On the declaration, the chooser shows the usages** (as JetBrains), and ⌥F7 in it opens the Find tool window.
3. **Library and generated files are read-only.** The server ignores edits in library files, so an edit would also break its answers.
4. **One history per window, joins only on the same line, closed files open again.** This is the JetBrains behaviour, and the issues against it ask for options, not for another default.
5. **The other split wins** when it has a tab of the target file (JetBrains default).
6. **No read and write marks in Find in step 4.** LSP has no kind for references; the fix costs one question per file.
7. **No automatic rerun of a list that the person sees.** Rows that change by themselves lose the selection and the place.

## Not found

- How JetBrains joins close places in its history, and whether a click or Find Next records a place. Our rules are in section 4.
- Whether a ⌘ click in JetBrains moves the caret before the jump, and whether Find Usages gives the focus to the Find tool window.
- The delay of the usage highlight in JetBrains. 100 ms after a move and 500 ms after an edit are our guess: measure them with the owner.
- Packages in `~/.cargo/registry` and in git: not measured, because the run had to leave `~/.cargo` alone. The rule comes from the source [RAcw].
- Targets of procedural macros and of `derive`: not measured.
- How the Find results and the history act with a symbolic link to a file: real paths are the rule of language-server.md, not checked here.

## Sources

- JetBrains docs 2026.3: [KM] https://www.jetbrains.com/help/idea/llms-keymap-macos.md; [SCN] https://www.jetbrains.com/help/idea/navigating-through-the-source-code.html; [WSN] https://www.jetbrains.com/help/webstorm/navigating-through-the-source-code.html (⌘ hover, ⌘B on a declaration); [FHU] https://www.jetbrains.com/help/idea/find-highlight-usages.html; [FTW] https://www.jetbrains.com/help/idea/find-tool-window.html; [CE] https://www.jetbrains.com/help/idea/code-editing.html; [ADV] https://www.jetbrains.com/help/idea/advanced-settings.html (Editor Tabs, Find); [RO] https://www.jetbrains.com/help/idea/read-only-files.html; [NPF] https://www.jetbrains.com/help/idea/non-project-files-access-dialog.html; https://www.jetbrains.com/help/idea/recent-files-and-changes.html.
- [RR] RustRover 2026.3.3 on this Mac: its registry (the size of the Back and Forward history; Find Usages in File as Highlight Usages in File) and the default of the advanced setting about a tab in the inactive split.
- JetBrains issues: [I59696](https://youtrack.jetbrains.com/issue/IJPL-59696), [I3564](https://youtrack.jetbrains.com/issue/IJPL-3564), [I47765](https://youtrack.jetbrains.com/issue/IJPL-47765), [I8321](https://youtrack.jetbrains.com/issue/IJPL-8321), [I28494](https://youtrack.jetbrains.com/issue/IJPL-28494), [I4035](https://youtrack.jetbrains.com/issue/IJPL-4035), [I5485](https://youtrack.jetbrains.com/issue/IJPL-5485), [I41002](https://youtrack.jetbrains.com/issue/IJPL-41002), [I4012](https://youtrack.jetbrains.com/issue/IJPL-4012), [I168211](https://youtrack.jetbrains.com/issue/IJPL-168211), [I163160](https://youtrack.jetbrains.com/issue/IJPL-163160), [I118445](https://youtrack.jetbrains.com/issue/IJPL-118445), [I105805](https://youtrack.jetbrains.com/issue/IJPL-105805), [I29509](https://youtrack.jetbrains.com/issue/IJPL-29509), [I156979](https://youtrack.jetbrains.com/issue/IJPL-156979), [I141825](https://youtrack.jetbrains.com/issue/IJPL-141825), [I138455](https://youtrack.jetbrains.com/issue/IJPL-138455).
- [ZS] Zed settings, the debounce of highlights from the language server, default 75 ms: https://zed.dev/docs/reference/all-settings.
- [ODP] One Dark Pro 3.20.7, `themes/OneDark-Pro.json`: the colours of highlighted words (read and write), their border, and the link colour. https://github.com/Binaryify/OneDark-Pro
- rust-analyzer 1.101.0, https://github.com/rust-lang/rust/tree/1.101.0/src/tools/rust-analyzer: [RAdisp] `crates/rust-analyzer/src/handlers/dispatch.rs` (default answers while files load; "content modified"); `src/main_loop.rs` (the navigation requests are not retried); [RAreq] `src/handlers/request.rs` (references drop the kind; `includeDeclaration`); [RAproto] `src/lsp/to_proto.rs` (location links; highlight kinds); [RAnotif] `src/handlers/notification.rs` (library files: disk is the truth; `didSave`); [RAnav] `crates/ide/src/navigation_target.rs` (call site and definition site of macros); [RAgd] `crates/ide/src/goto_definition.rs`, `highlight_related.rs`; [RAdecl] `crates/ide/src/goto_declaration.rs`; [RAcw] `crates/project-model/src/cargo_workspace.rs` (`is_local`), `crates/load-cargo/src/lib.rs`; [RApw] `crates/project-model/src/workspace.rs` (the `out` folder joins the roots of its package).
- [GP] GPUI 0.3.0: `src/interactive.rs` (mouse buttons, modifiers on mouse moves, the event of changed modifiers), `src/platform.rs` (pointer styles). [GPM] `gpui_platform_macos` 0.3.0, `src/events.rs` (buttons 4 and 5, swipes as navigation).
- [measured] our run of section 8, 2026-12-28.
