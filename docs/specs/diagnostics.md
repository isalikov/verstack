# Errors, warnings and Quick Documentation

Stage 2, step 3 of the [roadmap](../ROADMAP.md). rust-analyzer finds the mistakes. Verstack shows them in the text, on the scrollbar and in the Problems tool window, F2 goes to them, and F1 shows the documentation of a name. The path to the server is in [language-server.md](language-server.md).

Marks: **Proposal**: our decision, not a fact of another product. **Later**: not in step 3; the table "Step 3 and later" says what the person loses. Codes in square brackets point to "Sources". We read rust-analyzer at tag `1.101.0` of rust-lang/rust (`src/tools/rust-analyzer`), LSP 3.18, gen-lsp-types 0.11.0, GPUI 0.3.0 and GPUI Kit 1.1.0 (`gpui-base`, `gpui-component`) in `~/.cargo/registry`. From JetBrains we read the docs of 2026.3, and the keymap, colour schemes and registry of RustRover 2026.3.3 (build RR-263.9005.96) that is on this Mac. We did not run RustRover or Zed. The lead ran rust-analyzer 1.101.0 on a sample crate and on this repository; section 6.6 has the results.

## Purpose

The owner writes Rust a full day. A mistake shows in the text less than a second after the person stops typing. The person reads the full text of rustc without a terminal and goes from mistake to mistake with F2. The person trusts the marks: they do not blink while typing, they move with the text, and a mark of a fixed mistake does not come back by itself.

## 1. Kinds and look

rust-analyzer gives each problem a severity and tags [LSP]. Its own analysis maps its weak warnings to Hint [RAdiag]. Cargo maps rustc levels: error to Error, warning to Warning, note to Information, help to Hint [RAfc].

| Server gives | Kind in Verstack | In the text | Stripe mark | Counted, listed, visited by F2 |
|---|---|---|---|---|
| Error | Error | red wave under the range | red | yes |
| Warning | Warning | yellow wave | yellow | yes |
| Information, Hint | Weak Warning | grey wave | grey | yes |
| tag "unused" | the kind stays | grey text and no wave | as the kind | yes |
| tag "deprecated" | the kind stays | strikethrough and no wave | as the kind | yes |
| Weak Warning with tag "unused" (code under a false `#[cfg]`) | | grey text only | none | no |
| the code `unlinked-file` | banner B6, section 7 | nothing | none | no |

- JetBrains names three kinds for code problems: Error, Warning, Weak Warning [SEV]. Its Light scheme draws errors as a red wave, warnings as a pale yellow background and weak warnings as a light grey wave. Its Dark scheme draws a yellow wave for warnings. Both draw unused code as grey text and deprecated code with a strikethrough, without a wave [CS]. LSP lets a client fade unused code and strike deprecated code [LSP].
- **Proposal:** a wave for warnings too. A background would hide the colours of selection and search matches.
- The colours `error`, `warning` and `weak_warning` are in the object `verstack` of the theme file, with the values of One Dark Pro ([theme.md](theme.md)). The status colours of the Kit do not work here: without its feature `tree-sitter`, which Verstack does not use, they are transparent. GPUI draws a wavy underline and a strikethrough in text runs [GU].
- rust-analyzer marks code under a false `#[cfg]` as a weak warning with the tag "unused", and the message says that the code is inactive [RAide]. It is not a mistake, so Verstack only greys it.

**Ranges (proposal).**

1. A range of zero width draws its wave under the next character. At the end of a line or of the file, the wave is one cell wide after the last character.
2. A range over many lines draws the wave under its part of each line, without the spaces at the start of the line.
3. Where problems overlap, the highest kind draws its wave. Grey text and a strikethrough add to it.
4. The editor draws only problems that touch the visible lines. The time of a frame does not depend on the number of problems.

## 2. Stripe and sign

**Error stripe** [FPA]. The scrollbar track of the editor shows one mark for each line with a counted problem. A mark is at least 3 px high (proposal; JetBrains has a setting "Error stripe mark min height", default not found [CE]). Marks that fall on the same pixel row merge, and the highest kind gives the colour. The editor computes the marks when the text, the set or the height changes, not in each frame: 1.2 ms for 5,000 problems.

- A mark has the place of its line on the scrollbar: the marks of the visible lines are beside the thumb, also with the space below the last line. In a text that does not scroll, a mark is beside its line.
- A press on the thumb drags it, also where a mark is. A press and a release at the same place on a mark is a click on the mark. Else a file with many errors has no place to drag.
- A click on a mark puts the caret at the start of its first problem and scrolls that line into view.
- The mouse over a mark shows the messages of its problems, at most 5, then "and N more".

**Sign at the top right of the editor** [FPA]. It shows the count of each counted kind in the file, with the icon of the kind; a kind with zero is not shown.

| Case | Sign |
|---|---|
| Problems | the counts, for example a red icon with 2 and a yellow icon with 1 |
| No problems | a green check mark |
| No answer for this file yet | a grey icon; its tooltip says that rust-analyzer checks the file |
| No service (Safe Mode, no Rust, not installed or being installed, failed, stopped) | no sign |

A click opens the Problems tool window on the tab File. The mouse over it shows "2 errors, 1 warning". Later: the arrows and the compact view of the JetBrains widget [FPA].

## 3. The problem popup and Error Description (⌘F1)

**Show.** The mouse rests 500 ms over the range of a problem (proposal), or the person presses ⌘F1 with the caret in a problem [KM]. The popup opens below the line, or above it if there is no room below. It never moves to the other side while it is open [IJPL31703]. With the mouse, it starts at the mouse; with ⌘F1, at the caret. Without a problem at the caret, ⌘F1 does nothing.

- The JetBrains setting "Tooltip delay" applies to all editor popups [CE]. Its default is not documented. The registry of RustRover 2026.3.3 has 150 ms for tooltips of highlighted ranges in the editor and 1200 ms for other tooltips [RR]. 500 ms is our choice.

**Content.** For each problem at that place, the highest kind first, at most 5:

1. The icon of the kind, and the message as plain text. A `<` or `*` in a message is not markup.
2. The code, for example E0308, as a link. A click opens its page in the browser. rust-analyzer gives the address: the error index of rustc, the lint list of Clippy, or its own manual [RAdiag] [RAfc].
3. The related places, one line each: "lib.rs:12: value moved here". A click opens the place. rustc names other spans, and they can be in other files [RAfc]. Places in the project come first. A place that contains the range of the problem itself does not show: for a mistake inside `println!`, rust-analyzer adds the call and lines of `macros.rs` of the standard library, and the place where the value moved comes last.
4. If there is a full rustc text, a link "Show full text". It shows the text in the editor font with a scrollbar. ⌘F1 a second time does the same.

**Close.** ⎋, an edit, a move of the caret, a scroll, a click outside, or loss of focus closes it. The mouse can go from the range into the popup. If the mouse is outside both for 300 ms, the popup closes.

**Copy.** The person selects text in the popup with the mouse and presses ⌘C. JetBrains users ask for this: there they can only copy all with ⌥-click [IJPL247093] [IJPL30027] [RRI].

Later: one popup with the problem and the documentation, as JetBrains shows on hover [IJPL31778]; the message at the end of the line when the caret is on it, which RustRover shows by default [RRI].

## 4. Next and Previous Error (F2, ⇧F2)

Next Highlighted Error is F2, Previous Highlighted Error is ⇧F2 [KM]. By default, JetBrains goes through the highest kind first: errors, then warnings, then weak warnings [FPA] [CE].

1. F2 goes to the first problem that starts after the caret. It visits only the highest kind that the file has, and it skips problems that section 1 does not count.
2. After the last one, F2 goes to the first one from the top of the file (proposal; the docs do not say). ⇧F2 goes in the other direction.
3. Problems that start at the same place are one stop.
4. The caret goes to the start of the range, without a selection, and the line scrolls into view. The problem popup opens at the caret, as with ⌘F1 (proposal).
5. F2 stays in the file. Without problems it does nothing.

Verstack has no folding yet, so there are no hidden lines. Later: the option "Next Error goes through all problems" [CE].

## 5. Problems tool window (⌘6)

**Show and hide.** ⌘6 works like ⌘1 in window.md 2.1: show and focus, focus, or hide [KM]. ⎋ focuses the editor; ⇧⎋ hides the tool window; F12 shows the last tool window. It is at the bottom of the window under the editor area, 30% of the height (proposal). A drag of its border changes the height for this session.

**Tabs.** JetBrains has the tabs File and Project Errors. File lists the problems of the current file and follows the active tab. In RustRover the project tab shows the results of the external check with Cargo [PTW] [JRL]. Verstack has two tabs, each with its count:

| Tab | Rows | Order | Empty |
|---|---|---|---|
| File | all counted problems of the file in the active tab | by place in the file, as JetBrains lists without options [PTW] | "No problems in main.rs." Before the first answer: "rust-analyzer checks main.rs…" |
| Project | errors and warnings of all files, one group per file, expanded | groups by path, rows by place | "No errors or warnings in the project." Before the first check: "Waiting for the first cargo check." If the health of the server is a warning or an error, its message instead: with a broken `Cargo.toml` no check runs, and "no errors" would be false |

The Project tab has no weak warnings: cargo gives problems for all files, but weak warnings come only for open files (section 6), so a weak warning list would change with the open tabs.

**Rows.** A file group shows the file name, the folder in grey, and the count. A problem row shows the icon, the first line of the message, the code in grey, and the line in grey. Lines start at 1. There is no column: for a file that is not open, the server gives it in bytes, and the row opens the exact place anyway.

**Keys and mouse.** ↑ and ↓ select. A click selects. ⏎, F4 or a double click opens the place and focuses the editor [PTW]. ⌘C copies the full rustc text if the problem has one, else the message (proposal). Later: filters, sorting, groups, preview, the context menu, Show Quick-Fixes.

**Open a place.** Verstack opens the file as a regular tab, as ⏎ in the Project tool window does, or activates its tab, and puts the caret at the start of the range. A place in a file that was not open has a line and a column. If the line is after the end of the text, the caret goes to the end.

**Changes.** A new set changes the rows at once. The list draws only the visible rows. The selected problem stays selected if it is still in the list (same file, code and message, the nearest line). Else the row at the same position is selected. The scroll position stays. If a file is deleted on disk, its rows go at once. If a file that is not open changes on disk, its rows stay until the next check, and their lines can be wrong.

## 6. Two sources and time

### 6.1 What rust-analyzer 1.101.0 does

- If the client supports pull, rust-analyzer does not push its own diagnostics. It still pushes the results of `cargo check` [RAml]. A maintainer: a client "is expected to handle both" [RA23126].
- A pull gets a full report each time, with a constant result id [RAreq].
- Until the files are read and the crate graph is complete, a pull gets an empty report [RAdisp]. This is a false "no problems".
- An edit cancels the pull, and the answer is the error "server cancelled" with "retrigger" [RAdisp].
- While it is quiescent, it sends `workspace/diagnostic/refresh` after each change of a file, and also when it becomes quiescent [RAml] [RAgs]. So a refresh comes after nearly each edit.
- The positions of cargo problems belong to the files on disk at the time of the check. The version in the push is the newest version of the open document, which is wrong after an edit [RAml] [RAfc].
- Cargo problems stay until the next check. Edits do not move or remove them [RAdiag] [RA23126]. A new check removes the old problems of a package when the first new message of that package comes [RAflc]. If Cargo cannot start, for example with a broken `Cargo.toml`, rust-analyzer removes all cargo problems and reports a warning "cargo check failed to start" [RAcmd] [RAflc].
- For each related place of a rustc problem, it pushes one more problem of severity Hint at that place, with the same code. That Hint has one related place: the place of the main problem [RAfc]. For a mistake inside a macro, it adds a Hint at each call site in the same way [RAfc].
- Its own analysis uses the codes of rustc for the same mistakes, for example E0308, E0425, E0004 [RAide]. So one mistake can come twice, with the same code: the native problem and the cargo problem.

Users see what goes wrong: misplaced and old problems [Z31259]; a cargo problem that stays after an edit outside the editor [Z59041]; a list that clears while the person fixes problems [Z27275]; cargo problems that disappear after a tab closes [RUST16506]; old ranges after an edit [RUST16016]; a syntax error that blinks on each key, so users ask to keep the last valid state [RIDER143501] [WEB13623] [RA10690].

### 6.2 Native problems (pull)

1. `lsp` declares pull diagnostics and refresh support. It does not ask for related documents.
2. `lsp` pulls a document when it opens, and 300 ms after the last edit of it. JetBrains starts its analysis 300 ms after the last change by default [IJPL160535]. Zed waits 50 ms [ZS].
3. A refresh does not pull at once. It marks all open documents as old. 300 ms after the last edit or refresh, `lsp` pulls the old documents one at a time: the last edited first.
4. One pull per document waits at a time. If a new pull is due, `lsp` cancels the old one.
5. "Server cancelled" or "content modified": `lsp` keeps the old set and pulls again by rule 2 or 3. Another error: it keeps the old set and writes the log.
6. While the state is Loading, `lsp` does not pull, and it holds the edits (language-server.md, section 4). A pull in that time waits until the indexing ends. Old sets stay. An answer that arrives in that time is dropped, because it can be a false "no problems". When loading ends, the held edits go first, and 300 ms later `lsp` pulls all open documents, also without a refresh of the server.
7. A set stays on the screen until a new answer replaces it. No edit clears a set. An answer belongs to the text that the server had when it got the question. `lsp` reads the positions with that text and moves them to the newest one. If it cannot, it drops the answer and pulls again.
8. A closed document loses its native problems.
9. In the state Ready, the pull after an edit replaces the ping of language-server.md section 3.

### 6.3 Cargo problems (push)

1. A check begins with the progress of a token that starts with `rust-analyzer/flycheck/` [RAml]. At that moment `lsp` takes, for each open document, the snapshot that matches the disk: the last saved or reloaded one. Pushes up to the next begin belong to that snapshot; a document that opens later takes the saved snapshot that `open` gives. The version in the push is not used.
2. `lsp` keeps each open document's snapshot from the disk and the patches since it, in the limits of the log of `Document`: 1,000 patches and 100,000 hunks. Above the limits, the cargo problems of that document go away until the next check.
3. While the person types, cargo problems stay and move with the text. A problem whose whole range is deleted goes away. A problem in one line also goes away when an edit changes the text inside its range, or adds or removes a word character at its edge: the person repairs it, and the next check tells the truth. A problem over many lines stays. A problem does not turn grey (Later). `lsp` applies this rule, not the editor: else the next set would bring the problem back. When an edit removes a cargo problem, `lsp` sends a new set.
4. Each push replaces the cargo problems of its file, but `lsp` waits until the check ends or no push for this file came for 100 ms. During a check, rust-analyzer often pushes an empty list first and then the list again and again, each time longer: 84 pushes for 5,000 problems. Without the wait, the marks blink. During a check, a push with fewer problems than the file has now waits until the check ends: after a restart, 5,000 problems came again as growing lists, more than 100 ms apart. rust-analyzer stops a check when a new save comes. It sends the same end as for a complete check, and the next begin 85 to 232 ms later. So an end counts only when no begin and no push came for 300 ms. If a begin comes first, the short lists of the stopped check go, because the new check pushes them again.
5. A file that is not open gets places as line and column on disk. When it opens, `lsp` converts them with the opened text. When it closes, its cargo problems go back to the places of the push.
6. A Hint from cargo whose only related place is the place of a cargo problem with the same code is a part of that problem. `lsp` drops it: the main problem already lists its place and its text [RAfc]. rust-analyzer puts the suggested fix of a "help" on that Hint, so step 6 must ask for fixes by range, not only by problem.

### 6.4 One mistake, one mark

1. A native problem and a cargo problem are one mistake if they are in the same file, and either they have the same code and their ranges overlap or touch, or both are errors with equal ranges. For a field that does not exist, rust-analyzer says E0559 and rustc says E0609 at the same place. There is one more case. For an argument too many (E0061), rustc marks the name of the function and rust-analyzer the argument, and the two do not touch. So a cargo problem without such a twin is also one mistake with a native problem of the same code that starts on the line where the cargo problem starts, but only if that native problem has no other twin. A wrong join hides a real mistake, which is worse than two marks for one mistake.
2. The native one shows: its range follows each pull. It takes the full text and the related places of the cargo one, and the higher kind of the two. The counts see one problem.
3. If a newer native answer no longer has that mistake, the cargo copy also goes. It stays away until the next check of the file. The person fixed the mistake, and the live analysis agrees.
4. A cargo problem without a native twin, for example a borrow error, stays by section 6.3.
5. The syntax errors of a file are one group. The native ones have the code `syntax-error`, the ones of cargo have no code, and their places differ. So while the native answer has a syntax error, or had one when the check began, the errors of cargo without a code do not show in this file. They stay away until the next check.

### 6.5 More checks of rust-analyzer

`lsp` turns on `diagnostics.experimental.enable`. Without it, rust-analyzer does not report a function, a method, a field or an import that does not exist, and the person sees a wrong name only after a save. rust-analyzer calls these checks experimental, because they can be wrong. With them, the 68 files of this repository gave no problem at all, so there was no false one. Not found by them: a type or a module that does not exist, borrow errors, unused names. Cargo finds these. rustc reports unused names only if the crate has no errors.

### 6.6 Numbers

| What | Value |
|---|---|
| Pull after the last edit or refresh | 300 ms |
| Mouse rest before a popup; popup stays after the mouse leaves | 500 ms; 300 ms |
| A push of cargo waits for more pushes | 100 ms |
| The end of a check waits for a begin or a push | 300 ms |
| Target: from the last key to new marks, in this repository | under 1 s |

Measured with rust-analyzer 1.101.0, 5 keys per second, with the rules of 6.2:

| File | From the last key to new marks | The pull itself |
|---|---|---|
| `main.rs` of a new crate | 400 ms | 1 to 99 ms |
| 2,000 lines, 222 functions | 350 ms | 46 ms; the first one 7.1 s |
| `editor.rs` of this repository, 1,224 lines | 320 ms; after the first edit 2.0 s | 13 ms; the first one 1.7 s |
| 5,000 errors | 460 ms | 156 ms, 1.3 MB |

- A refresh comes within 4 ms after each edit, so it does not delay the pull.
- No pull ended with "server cancelled", also not with a pull 50 ms after each edit. The rule for it stays.
- A pull while loading gave an empty list, and after the end of loading the right one.
- For E0308, the ranges of rust-analyzer and cargo are equal.
- `cargo check` of a new crate ends 0.2 s after a save.
- The documentation of `String` has 9 KB, `println!` 2 KB, a local variable 26 bytes. An answer takes 0 to 35 ms.
- Not measured: the time to move 5,000 problems and the time of a frame. The engineers measure them.

## 7. States and edges

| Case | What the person sees |
|---|---|
| Safe Mode, no Rust | No marks, no sign. Problems says "rust-analyzer does not run in Safe Mode." or "No language service for this project." F1 shows the same text. |
| Not installed, Failed, Stopped | All problems of the service go away at once. Problems and F1 say "rust-analyzer is not running. The status bar tells why." |
| Starting, Loading, Not responding | Old sets stay and move with the text, also after a restart or a crash. The answers of the new server replace them. |
| cargo check runs | The status bar shows it (language-server.md). Cargo problems change as pushes come. |
| Cargo cannot start (broken `Cargo.toml`) | rust-analyzer removes the cargo problems [RAcmd]. Native problems stay. The status bar icon has the warning colour, and its popup gives the message of the server. |
| Workspace fails to load | Health error "Failed to load workspaces." [RAreload]; files can show banner B6. |
| A file outside all crates | Banner B6: "This file is not part of any crate. rust-analyzer does not check it." No buttons in step 3: the fix that adds `mod` comes with Context Actions (⌥⏎) in step 6. The grey look over the whole file that rust-analyzer asks for does not show [RAide]. B6 has the style of the banners of window.md. While B6 shows, the sign at the top right does not show, and the File tab of Problems says the text of B6. |
| Macro not expanded | The problems of rust-analyzer show as they come; the status bar shows its health warnings. |
| A file in `target` or outside the root | Its problems are in the Project tab with the full path, and it opens like other files. |
| 5,000 problems in one file | Section 8 rules. The sign shows 5000. |
| A text of 100 KB | `lsp` keeps at most 64 KB of each message and full text, cut at a line end. A row shows the first line, at most 300 characters. The popup shows the first 200 lines and scrolls; ⌘C copies all that is kept. |

## 8. Speed

- `lsp` converts positions and builds the sets on its own threads. The UI thread gets finished sets in an `Arc`. No JSON and no line-to-offset work on it.
- A set is sorted by start. The editor finds the visible problems by binary search.
- The editor moves a set through `patches_since` once for each new version, not in each frame. If `patches_since` gives nothing, the set is hidden until the next one comes.
- Counts and stripe marks are computed when a set arrives.

## 9. Quick Documentation (F1, ⌃J, mouse)

**Keys.** Quick Documentation is F1 and ⌃J in the macOS keymap; ⌃ and a middle click also call it [KM]. In RustRover the mouse over a name shows it too, after the tooltip delay [RRI] [CE]. Step 3: F1, ⌃J, and the mouse after 500 ms. Over a problem, the mouse shows the problem popup instead.

**Content.** rust-analyzer sends Markdown [RAhov]:

1. The module path in a Rust code block, then the signature in a Rust code block. A local variable has no path.
2. Sometimes a line with the memory layout, for example "size = 24, align = 0x8", after a rule.
3. After a rule, the doc comment. rust-analyzer removes hidden lines of examples, marks Rust examples as Rust code, and keeps other code blocks, for example `text` or `toml` [RAdoc].
4. Links between items become web addresses: doc.rust-lang.org for the standard library, else docs.rs, also for crates of the workspace, which rust-analyzer notes as a known defect [RAlinks].

**View.** The Markdown view of the Kit shows it: `TextView` of gpui-base 1.1.0 [KT]. It parses with the crate `markdown` 1.0.0: headings, lists, code blocks, tables, quotes, links, images and raw HTML. A text up to 4 KB parses on the UI thread, a longer one in the background. It can select text, scroll, change links and highlight code blocks through a function of the app.

- Rust code blocks get the colours of our editor: `app` parses each one with our syntax crate. Other code blocks use the editor font without colours. JetBrains also colours signatures in its documentation popup [RR].
- A click on a link opens it in the browser. Later: links to items open the source in Verstack (after step 4).
- Images do not load: the view gets an image source that returns nothing. Documentation must not send requests to the network.

**Popup.** Below the line of the caret (for F1) or of the mouse, at most 600 px wide and 400 px high; a longer text scrolls (proposal). Above if there is no room below; it does not jump to the other side later [IJPL31703].

**Time.** JetBrains computes the documentation in the background. If it is ready within 300 ms, the popup opens with it. Else a popup opens with a loading text, and the answer replaces it in place [IJPL31703]. Verstack does the same, with "Loading documentation…".

| Answer | F1 or ⌃J | Mouse |
|---|---|---|
| Markdown | the popup | the popup |
| Nothing at this place | "No documentation here." | no popup |
| Nothing, while the state is Loading (rust-analyzer answers nothing until it has read the files [RAdisp]) | "Documentation is available after rust-analyzer loads the project." | no popup |
| No service | the text of section 7 | no popup |

**Close.** As the problem popup in section 3. A move of the caret or an edit also cancels a question on its way. The mouse can go into the popup to scroll, select, copy with ⌘C, and click links.

Later: F1 a second time opens a Documentation tool window [RRI]; External Documentation ⇧F1 [KM]; ⌃ and a middle click.

## 10. Actions

| Action | Key | Where |
|---|---|---|
| Next Highlighted Error, Previous Highlighted Error | F2, ⇧F2 | editor |
| Error Description | ⌘F1 | editor |
| Quick Documentation | F1, ⌃J | editor |
| Problems | ⌘6 | window |
| Jump to Source | ⏎, F4 | Problems |

Each action has a stable ID. The names are the JetBrains names [KM].

## Step 3 and later

Step 3 is the sections above without the parts marked Later. Two engineers: one in `language` and `lsp` (section 6, Documentation), one in `editor` and `app` (sections 1 to 5, 7, 9).

| Later | What the person loses in step 3 |
|---|---|
| The message at the end of the line at the caret | must rest the mouse or press ⌘F1 to read it |
| One popup with the problem and the documentation | over a problem, documentation needs F1 |
| Wave under file names in tabs and in the Project tool window [IJPL51468] | uses the Project tab of Problems to find files with errors |
| Filters, sorting, groups, preview, the context menu of Problems | one fixed order, no filter by kind |
| Arrows of the sign; "Next Error goes through all problems" | F2 skips warnings while there are errors |
| Related places drawn in the text, for example where a value moved | sees them only in the popup |
| Grey look of a cargo problem after an edit near it | a cargo problem looks valid until the next check |
| Native problems of files that are not open | sees only cargo problems for them |
| Documentation tool window, External Documentation, links to the source | opens docs.rs by hand; a link to a workspace crate can hit a missing page |
| Settings for the delays and for documentation on hover | fixed numbers of section 6.6 |
| Fixes (⌥⏎) | step 6 |

## Contract

`language`, in addition to language-server.md section 7 (agreed on 2026-12-28, in work):

```rust
/// From low to high, so that the highest kind is the maximum.
pub enum Severity { WeakWarning, Warning, Error }

pub struct Diagnostic<P = usize> {
    pub range: Range<P>,              // bytes of the set's version, or a Point on disk
    pub severity: Severity,
    pub unused: bool,                 // grey text instead of a wave
    pub deprecated: bool,             // strikethrough instead of a wave
    pub message: Arc<str>,
    pub full_text: Option<Arc<str>>,  // the full text of rustc
    pub code: Option<Code>,
    pub related: Arc<[Related]>,      // places in the project first
    pub id: DiagnosticId,             // unique in its service; step 6 asks for fixes by it
}
pub struct Code { pub name: Arc<str>, pub url: Option<Arc<str>> }
pub struct Related { pub place: Place, pub message: Arc<str> }
pub struct DiagnosticId(pub u64);

/// All problems of one service in one file. A new one replaces the old one; empty items clear the file.
pub enum FileDiagnostics {
    Open { path: PathBuf, version: Version, items: Arc<[Diagnostic]>, outside_crates: bool },
    Disk { path: PathBuf, items: Arc<[Diagnostic<Point>]> },
    Gone { path: PathBuf },           // no answer any more: the file has no set
}
pub struct Diagnostics {
    pub files: Vec<FileDiagnostics>,
    pub checked: bool,                // a cargo check ended since the start of the service
}
pub struct Documentation { pub markdown: Arc<str>, pub range: Range<usize> }

// LanguageService, changed and new:
/// `saved`: the text of the last save or reload.
fn open(&self, path: &Path, snapshot: &Snapshot, saved: &Snapshot);
/// The files whose problems changed since the last call. `subscribe` also wakes for them.
fn take_diagnostics(&self) -> Diagnostics;
fn documentation(&self, path: &Path, snapshot: &Snapshot, offset: usize) -> Ask<Option<Documentation>>;
```

- A set has one version: the newest one that `lsp` knows when it builds the set. `lsp` moves the native and the cargo problems to that version, and the editor moves the set from there.
- A related place in another open document has the version of that document.
- An open file without a set has no answer yet: the grey sign.
- A set can come for a document that closed a moment ago: `app` ignores an `Open` set without its document.
- A stop by the person, Failed and Not installed send `Gone` for each file that had a set, and `checked` is false again. An empty set would say "no problems" while the next server loads. A restart, a crash and the end of a window send none.
- `documentation` gives `Outdated` for an old snapshot. While the server loads: `NotReady` for a document with held edits, because sending them would start the indexing again; else the answer of the server, with `complete: false`. An empty answer with `complete: false` means "not yet", not "no documentation".

- Diagnostics are a stream, not an `Ask`, unlike the plan in language-server.md section 7. The pushes of cargo and the refreshes come without a question, and only `lsp` sees both sources and all edits.
- `lsp`: the capabilities (pull, refresh, related information, tags, code descriptions, data, Markdown hover), the pulls of 6.2, the pushes of 6.3, the join of 6.4, the cuts of section 7, `unlinked-file` as `outside_crates`, and `textDocument/hover`. It brings both sources to the newest version that it has before it joins them. The positions are converted on its threads.
- `editor`: a buffer keeps one set per service and moves it (section 8). The element draws waves, grey text, strikethrough and stripe marks. It tells `app` where the mouse rests, and gives the screen bounds of an offset for popups. It owns F2 and ⇧F2.
- `app`: it routes the sets to buffers and keeps the sets of files that are not open. It owns the sign, the Problems tool window, both popups (the types of the Kit stay in `app`), banner B6, the keys and the highlighter of code blocks. For an open file, the Problems list uses the set that the editor shows.
- `text`, `syntax`, `project`: nothing new.

## Done when

Run `cargo new /tmp/vsd`, then `mise run dev /tmp/vsd`, choose Trust Project, wait until the status bar shows only the icon, and open `src/main.rs`.

1. **Live.** In `main`, type `let a: u32 = 1.5;` and stop. Within 1 s a red wave is under `1.5`, and the sign shows 1 error. Rest the mouse on `1.5`: the popup has the message and E0308; a click on E0308 opens the browser.
2. **One mark.** Save. After the check, the sign still shows 1 error, and the Project tab of ⌘6 has one row with E0308. ⌘F1 twice shows a text that starts with `error[E0308]: mismatched types`; select a part, ⌘C, and paste it elsewhere.
3. **Fixed.** Replace `1.5` with `1` and do not save. Within 1 s the wave goes, and it does not come back before the next save. Save: `a` is grey without a wave, because rustc reports unused names only without errors. Type `nope();` under it: a red wave comes within 1 s, before a save.
4. **Cargo only.** Replace the body of `main` with `let s = String::new(); let t = s; println!("{} {}", s, t);` and save. After the check, a red wave is under the `s` after the string, the sign shows 1 error, and the popup lists the place where the value moved; a click puts the caret there. Put the caret at the start of `fn main` and press ⏎ three times: the wave moves with `s`. Change `s` in `println!` to `t`: the wave goes at once.
5. **F2.** Replace the body of `main` with `let _b: i32 = "x"; let _c: bool = 1; let d = 0;` and save. From line 1, F2 goes to `"x"`, then to `1`, then to `"x"` again. ⇧F2 goes back. Replace `"x"` with `1` and `1` with `true`, and save: F2 goes to `d`.
6. **No blink.** With an error in `main`, type `fn f() -> u32 { 1 }` at the end of the file one key at a time: the other wave never goes and comes back. The same during a save. Then type `let x = ;` and save: the sign counts each syntax error once.
7. **Outside crates.** Create `src/other.rs` with `fn x() {}` and open it: banner B6, the text is not grey. Add `mod other;` to `main.rs` and save: the banner goes.
8. **Inactive.** Type `#[cfg(any())] fn g() { let x: u8 = "y"; }`: it is grey, without a wave, and the sign does not count it.
9. **Documentation.** Caret on `String` in `String::new()`, F1: within 1 s a popup with `alloc::string` and `pub struct String` in the colours of the editor, then the docs. Scroll, click a link (the browser opens), ⎋. ⌃J does the same. Rest the mouse on `println` for 0.5 s, move into the popup, select text, move away: it closes. F1 on an empty line: "No documentation here."
10. **Many.** Run `python3 -c 'print("\n".join(f"fn f{i}() -> u32 {{ \"\" }}" for i in range(5000)))' > /tmp/vsd/src/many.rs`, add `mod many;` to `main.rs`, save, open `many.rs`. The sign shows 5000 errors; typing at the top stays smooth; the Problems list scrolls smoothly; the stripe has marks over the full height.
11. **Restart.** With errors on screen, choose Restart in the rust-analyzer popup: the marks stay while it loads and are the same after.
12. **Cargo.toml.** Add `[dependencies` at the end of `Cargo.toml` and save: no cargo problem stays at a wrong place, and the status bar popup gives the message of the server. Remove the line and save: the problems are as before.
13. **Closed.** With an error saved in `main.rs`, close it: the Project tab still lists it, and ⏎ opens the file at that line.
14. **Stop.** Choose Stop: all marks and rows go, and F1 says that rust-analyzer is not running.

## Decisions

- Three kinds, as JetBrains: the person knows Error, Warning, Weak Warning; Information and Hint differ only for the server.
- Tags replace the wave: as JetBrains draws unused and deprecated code; less noise.
- Waves in both themes: one shape per kind; a background would hide selections.
- Pull 300 ms after the last edit or refresh: the JetBrains default; rust-analyzer sends a refresh after nearly each edit, so a refresh must wait too.
- No pull while Loading: rust-analyzer answers empty then, and a false "no problems" breaks trust.
- Keep old sets until a new answer: users of JetBrains IDEs, Zed and rust-analyzer complain about blinking.
- Cargo problems belong to the disk at the begin of the check: the version in the push is wrong after an edit.
- Cargo problems move with edits and stay bright: JetBrains, VS Code and Zed keep them until the next check; grey needs more work.
- The extra checks of rust-analyzer are on: a wrong name must show before a save, and our own code gave no false error.
- An edit in a cargo problem removes it: a line that is still red after the repair costs more trust than one that comes back 0.5 s after the save.
- Pushes wait 100 ms: rust-analyzer sends an empty list and then many growing ones.
- The native twin wins, and its end ends the cargo copy: the fixed mistake goes at once, before a save.
- Drop the extra Hints of cargo: the main problem lists their places, and they would double the counts.
- Diagnostics are a stream from `lsp`: only it sees pushes, refreshes and edits together.
- `lsp` joins and moves on its own threads: no JSON and no positions on the UI thread.
- Project tab in step 3, without weak warnings: cargo finds errors in files that are not open; weak warnings exist only for open files.
- Popups live in `app`: the Markdown view is a type of the Kit, and only `app` uses Kit types.
- Images in documentation do not load: no network request without the person.
- Unlinked file is a banner: rust-analyzer would grey the whole file.

## Not found

- The default of "Tooltip delay" and of "Error stripe mark min height" in JetBrains; whether F2 starts again at the top after the last problem; the exact row format of the Problems tool window.
- How RustRover joins its own analysis with the results of Cargo: only its source tells, and we did not read it.
- How often the experimental checks of rust-analyzer are wrong in crates with many macros. If the owner meets a false error, we add a switch.
- Whether pushes of a cancelled check can come after the next begin.

## Sources

- JetBrains docs 2026.3: [KM] https://www.jetbrains.com/help/idea/llms-keymap-macos.md (also the keymap `Mac OS X 10.5+` of RustRover 2026.3.3); [FPA] https://www.jetbrains.com/help/idea/file-and-project-wide-analysis.html; [PTW] https://www.jetbrains.com/help/idea/problems-tool-window.html; [SEV] https://www.jetbrains.com/help/idea/configuring-inspection-severities.html; [CE] https://www.jetbrains.com/help/idea/code-editing.html; [RRI] https://www.jetbrains.com/help/rust/viewing-reference-information.html; [JRL] https://www.jetbrains.com/help/rust/rust-external-linters.html.
- [CS] RustRover 2026.3.3: the colour schemes Light, Dark and Islands Dark. [RR] its registry (`misc/registry.properties`): tooltip delays, highlighting of signatures in documentation.
- JetBrains issues, https://youtrack.jetbrains.com/issue/ + the code: [IJPL160535] IJPL-160535, IJPL-165302 (analysis delay 300 ms); [IJPL31778] IJPL-31778; [IJPL247093] IJPL-247093, IJPL-163753; [IJPL30027] IJPL-30027; [IJPL31703] IJPL-31703, IJPL-33564; [IJPL51468] IJPL-51468, WEB-18968, IDEA-17310; [RUST16016] RUST-16016, RUST-16102; [RUST16506] RUST-16506, RUST-13510; [RIDER143501] RIDER-143501; [WEB13623] WEB-13623.
- rust-analyzer at https://github.com/rust-lang/rust/tree/1.101.0/src/tools/rust-analyzer: [RAml] `crates/rust-analyzer/src/main_loop.rs`; [RAgs] `src/global_state.rs` (`process_changes`); [RAreq] `src/handlers/request.rs`; [RAdisp] `src/handlers/dispatch.rs`; [RAdiag] `src/diagnostics.rs`; [RAfc] `src/diagnostics/flycheck_to_proto.rs`; [RAflc] `src/flycheck.rs`; [RAcmd] `src/command.rs`; [RAreload] `src/reload.rs`; capabilities in `src/lsp/capabilities.rs`; [RAide] `crates/ide-diagnostics/src/lib.rs` and handlers `unlinked_file.rs`, `inactive_code.rs`, `type_mismatch.rs`; [RAhov] `crates/ide/src/hover/render.rs`; [RAdoc] `crates/ide-db/src/rust_doc.rs`; [RAlinks] `crates/ide/src/doc_links.rs`.
- rust-analyzer issues: [RA23126](https://github.com/rust-lang/rust-analyzer/issues/23126), [RA10690](https://github.com/rust-lang/rust-analyzer/issues/10690), also [18732](https://github.com/rust-lang/rust-analyzer/issues/18732), [22359](https://github.com/rust-lang/rust-analyzer/issues/22359), [22254](https://github.com/rust-lang/rust-analyzer/issues/22254), [11229](https://github.com/rust-lang/rust-analyzer/issues/11229).
- [LSP] LSP 3.18: https://microsoft.github.io/language-server-protocol/specifications/lsp/3.18/specification/ (diagnostic tags, pull diagnostics, refresh, server cancelled).
- VS Code: `client/src/common/diagnostic.ts` of https://github.com/microsoft/vscode-languageserver-node: it keeps old diagnostics until a full report, pulls hidden open documents one per 500 ms, and pulls again after a cancel.
- Zed: [ZS] https://zed.dev/docs/reference/all-settings (`lsp_pull_diagnostics`, 50 ms); issues [Z31259](https://github.com/zed-industries/zed/issues/31259), [Z59041](https://github.com/zed-industries/zed/issues/59041), [Z27275](https://github.com/zed-industries/zed/issues/27275).
- GPUI Kit 1.1.0: [KT] `gpui-base-1.1.0/src/text/text_view.rs`; [KH] `gpui-component-1.1.0/src/highlighter/diagnostic_styles.rs`. [GU] `gpui-0.3.0`: wavy underline and strikethrough of text runs.
