# Refactoring: Reformat Code, Context Actions, Rename, one undo in all files

State: in work. The lead accepted it on 2026-12-28, with one change in 5.2. Done: `lsp` runs rustfmt by 2.1 to 2.3. `language` has the type of a change (section 5). `lsp` gives context actions with their resolve and Rename as such changes, by sections 3.3, 4.5 and 6; it applies nothing. `project` saves many files in the three phases of 5.2 and renames files and folders, with the take-back. `refactor` and the interface do not exist yet.

Stage 2, step 6 of the [roadmap](../ROADMAP.md). The person formats a file, applies a quick fix or an assist, and renames a name in all files. Each change is one transaction (D7) and one undo step, also when it changes 100 files. This is the first step that changes files that the person does not see. So the main subject is the safety of the person's text.

Marks: **Proposal**: our decision, not a fact of another product; the lead accepted all of them. **Later**: not in step 6; the table "Step 6 and later" says what the person loses. Codes in square brackets point to "Sources". We read rust-analyzer at tag `1.101.0` of rust-lang/rust (`src/tools/rust-analyzer`) and rustfmt 1.12.0-stable of the toolchain 1.101.0. We also read the LSP specification 3.17 and 3.18 and the JetBrains docs of 2026.3. We did not run RustRover. We ran rust-analyzer 1.101.0 and rustfmt on a sample workspace in a scratch folder; section 7 has the results. No answer was applied to a file.

## Purpose

The person keeps the code tidy with ⌥⌘L, fixes an error with ⌥⏎, and renames a function with ⇧F6 without a search by hand. They trust each of these commands with 100 files. A command changes all of them or none. It never writes over a change that it did not see, and one ⌘Z takes it back everywhere.

## 1. What JetBrains does

- **Reformat Code** ⌥⌘L formats the selection, or the whole file without a selection. **Reformat File…** ⌥⇧⌘L opens a dialog with options: optimize imports, rearrange, code cleanup [RC] [KM].
- **rustfmt in RustRover.** Since 2024.3 rustfmt formats whole Rust files and Cargo projects by default. The built-in formatter of the IDE formats selections, groups of files and folders, because rustfmt formats only whole files. The settings have extra arguments, the channel and environment variables. If rustfmt is missing and rustup is there, RustRover offers to install it [RF] [RBF].
- **Actions on Save** can reformat code and optimize imports. The person turns them on in the settings. They run on each save, also on the automatic saves [SRC] [RC]. Safe Mode turns rustfmt off [LS].
- **Show Context Actions** ⌥⏎ shows quick fixes and intention actions together. A yellow bulb shows next to the line when an intention is available, and a red bulb when a quick fix is available. A preview of the change opens next to the list. A setting hides the bulb [IA].
- **Rename** ⇧F6 renames in place in the editor. ⇧F6 again opens the Rename dialog with options, Preview and Refactor [RN] [KM].
- **Refactoring Preview** shows the changes in the Find tool window. Exclude takes a row out; excluded rows are struck through. Do Refactor applies the rest, Cancel closes the tab. When a refactoring finds a problem, a dialog lists the conflicts. It has a button to continue and a button to show them in the Find tool window [REF] [FTW].
- **Undo** ⌘Z takes back a refactoring [REF] [SRC]. From the issues: before the undo of a change in other files, the IDE asks [GO17523] [I22359] [R88903]. If a file of the change has a newer change, the IDE refuses and lists the files [I44229] [I31069]. Undo history stays after a file closes [I108209]. Local History keeps old versions of files [LH].
- **Read-only files.** Library files are read-only and show no lock. Files outside the project ask before the first edit. Generated sources are often read-only. A file larger than 2.5 MB is read-only [RO].

Lessons from issues:

| Issue | What went wrong | Lesson |
|---|---|---|
| [I44229] | After a refactoring of A, B and C and an edit of C, undo in A was refused without the name of C | Name the files that block an undo |
| [I31069] | An unrelated new file blocked an undo | Only the files of a step can block its undo |
| [I22359] | ⌘Z did nothing after a quick fix that changed another file | ⌘Z in the view where the action started takes it back |
| [I168233], [RSC16242] | Undo of a rename did not rename the file back | The rename of a file is part of the same undo step |
| [I87594], [I77571] | Undo of a rename deleted the file: after a change of letter case, or under Subversion | A rename onto the same file is allowed; an undo never deletes a file that the step did not create |
| [I85129], [V182573] | Undo of a delete gave an empty file. Undo of a create over an existing file deleted it | Step 6 never writes over a file and never deletes one |
| [GO17523], [I1219], [I33977] | Reformat on save broke the undo of a rename and of typing | No format on save in step 6 |
| [R88903] | A question on each undo of an automatic cleanup annoyed people | Ask only before an undo that changes more than one file |
| [V91379] | An undo in many files failed because a closed file had lost its history | The undo of a refactoring does not need the documents of closed files |
| [V346753], [Z44620] | An undo in many files asked nothing; in Zed it took back only the current file | Ask, then take back all files |
| [V181962] | A snippet edit made two undo steps | A snippet edit is one step |
| [RA4249] | Without rustfmt, formatting did nothing and said nothing | Say why the format failed. Measured: still silent in 1.101.0 |
| [RA12458] | rustfmt printed nothing, and the client made the file empty | Refuse a result that empties a file |
| [RA10826] | `ignore` in `rustfmt.toml` does not work when the text comes on stdin | Measured: still true in 1.101.0 |
| [RA15540] | The `rustfmt.toml` of another folder applied | Run rustfmt in the folder of the file |
| [RA7916] | A module rename applied twice: the rename and `willRenameFiles` both gave the edits | Do not declare `willRename` in step 6 |
| [RA17422] | VS Code forced a preview and did not say why: a conflict or a library | Show the reason of each confirmation |
| [RA10713] | A rename changed the meaning of the program through shadowing | Show the conflict that rust-analyzer gives |
| [RA6654], [RA4901] | Clients refused edits without a version, or several entries for one document | A null version means "the text on disk". Accept one text entry per file |
| [I136202] | The rename field selected the whole name, so the caret place was lost | Select the whole name, as JetBrains does; a setting is Later |

## 2. Reformat Code

### 2.1 Who formats

**Proposal: Verstack runs rustfmt itself, not through rust-analyzer.** The measurements of section 7 give four reasons:

1. **Time.** For a file of 3,000 lines that was never formatted (240 KB), rust-analyzer took 43–44 s and sent 27,000 edits in 2.8 MB. rustfmt alone took 50–60 ms. After rustfmt, rust-analyzer computes a diff of characters [RAfmt]. Our conclusion: this diff is slow when much changed. The format thread of rust-analyzer is busy for that time.
2. **Silence.** rust-analyzer answers null for a syntax error, for a missing rustfmt behind rustup, and for a file without changes. The client cannot tell the person what happened [RAfmt].
3. **Edition.** rust-analyzer passes the edition of the crate of the file. While it loads, and for a file outside all crates, it knows no crate and passes no edition. rustfmt then uses 2015, and `async fn` is a syntax error there: the answer was null [measured].
4. **The old text.** The answer of formatting has no version. rust-analyzer answered with edits for the old text 40 s after the document changed [measured].

Verstack runs rustfmt like this (proposal):

- Only in a trusted project. In Safe Mode ⌥⌘L shows the hint "Reformat Code needs a trusted project." (language-server.md, section 6).
- The program: `rustup which rustfmt` in the project root with `RUSTUP_AUTO_INSTALL=0`, else the first `rustfmt` in `PATH` that is not a link to rustup. This is the order of language-server.md, section 2, with the environment of the servers.
- The current folder is the folder of the file. So rustfmt finds the nearest `rustfmt.toml` [RA15540] [RAfmt].
- The edition comes from the nearest `Cargo.toml` with `[package]`: its `edition`, or with `edition.workspace = true` the `[workspace.package]` edition of the nearest `Cargo.toml` from the package up that has it. Without the key it is 2015, as in Cargo. A file outside all packages gets no `--edition`, so `rustfmt.toml` can set it. Verstack reads the forms `edition = "2021"`, `edition.workspace = true` and `edition = { workspace = true }`. It does not read an edition of a target.
- The text goes on stdin. stdout gives the new text.
- A timeout of 10 s stops rustfmt.

### 2.2 Behaviour

1. ⌥⌘L in a Rust file without a selection formats the whole file. The menu item is Code | Reformat Code.
2. ⌥⌘L with a selection formats the selected lines (proposal):
   - rustfmt formats the whole text. Verstack compares the old and the new text by lines.
   - It keeps a changed block only if all its old lines are inside the selected lines.
   - The old and new text of the block must also be equal after Verstack removes whitespace and commas.
   - So a selection never changes code outside the selected lines. It never moves code: a sorted `use` list changes more than whitespace and stays as it is.
   - If rustfmt changed lines but no block passes, the hint says "rustfmt changes code outside the selection. Reformat the whole file: ⌥⌘L without a selection."
   - Several carets or selections use all their lines together.
3. The run is in the background. The view stays usable.
4. The new text becomes edits with the line diff of `text`, which leaves equal lines alone and stops looking for smaller edits after 1 s. The edits apply with `apply_at` at the version of the snapshot. If the document changed, Verstack runs the format once again. If it changed again, the hint says "The code changed during Reformat Code. Try again." (language-server.md, section 4).
5. **Caret and scroll.** Carets and the top line of the view stay in lines that did not change. In a changed line a caret moves with the anchor rules of `text`.
6. **Undo.** The format is one undo step. ⌘Z gives back the old text and the carets.
7. **Hints** (proposal): "Reformatted 12 lines." or "No changes: the code is already formatted."

### 2.3 Failures and edges

| Case | What the person sees |
|---|---|
| A syntax error | The text does not change. The hint gives the first error line of rustfmt with its line number, for example "Cannot reformat: syntax error at line 2: expected expression." An error of the edition is a syntax error too: `async fn` outside all packages gives "`async fn` is not permitted in Rust 2015" at line 1 [measured]. |
| rustfmt is missing | The hint "rustfmt is not installed. Run: rustup component add rustfmt" |
| rustfmt fails in another way, or after 10 s | The hint "rustfmt failed." The log keeps its exit code and the first line of its errors, never the code. A `rustfmt.toml` that is not TOML fails so [measured]. |
| `rustfmt.toml` with an unknown option | rustfmt warns and formats. The log keeps the warning [measured]. |
| rustfmt cannot remove whitespace at the end of a line | rustfmt exits with 1, its errors start with `error[internal]: left behind trailing whitespace`, and it gives the whole formatted text [measured]. Verstack takes the text if the exit code is 1, the text is not empty, and each error line starts with `error[internal]`. The log keeps the first error line. A syntax error gives no text, also together with such an error [measured]. |
| rustfmt gives an empty text for a text that is not empty | Verstack refuses the result [RA12458]. |
| `#![rustfmt::skip]` | rustfmt gives the text back unchanged [measured]: "No changes". |
| A library, generated or read-only file | The hint "This file is read-only." |
| A large file | rustfmt took 50–60 ms for 240 KB. The diff takes at most 1 s plus the time to apply. Measured in a debug build: 12,000 formatted lines with one changed function took 84 ms in all. A file of 13,000 lines with each line unformatted took 1.1 s, of which rustfmt took 0.12 s: the diff stopped at 1 s and gave one edit for the whole file. Then a selection in it gives the hint of 2.2. In a release build the diff took 858 ms and gave 3,250 edits for 13,000 lines with 3 of 4 lines changed, 380 ms when only the indent changed, and 24–48 ms for 3,000 lines. It runs in the background. |
| `ignore` in `rustfmt.toml` | rustfmt ignores it on stdin, so ⌥⌘L formats such a file [measured] [RA10826]. Later: Verstack checks the list itself. |
| CRLF files | The document keeps its line separator. Line breaks in the result become those of the document. |

### 2.4 Format on save and other formats

- **Format on save: Later** (proposal). Verstack saves by itself when the window loses focus. Text that moves while the person is away surprises them, and in JetBrains the action broke undo [GO17523] [I1219]. If it comes, it runs on ⌘S only, and it is its own undo step.
- **JSON, TOML, YAML, Markdown: Later** (proposal). Verstack has no formatter for them. ⌥⌘L gives the hint "Reformat Code is not available for TOML files yet."
- **Reformat File…** ⌥⇧⌘L and its options: Later.

## 3. Show Context Actions

### 3.1 What rust-analyzer gives

Measured at ten places of a sample file:

- **Quick fixes.** "Import `std::collections::HashMap`", "Qualify as …", "Fill struct fields", "Add 3 missing match arms". For a file outside all crates: "Insert `mod orphan;`", "Insert `pub mod orphan;`" and "Insert `pub(crate) mod orphan;`". These three change the parent module, so another file.
- **Assists.** For example "Extract into variable", "Extract into function", "Add `#[derive]`", "Generate `new`", "Generate a documentation template", "Inline `crate::target`", "Convert to tuple struct". rust-analyzer has about 134 assists [RAasst].
- Each place had 1 to 6 actions. Kinds: quick fix, refactor, extract, inline, rewrite, and an empty kind for "generate".
- **Order** of the server: fixes of diagnostics first, then assists by the size of their target, the smallest first. Fixes from cargo check come last [RAca].
- **Groups.** With the extension `codeActionGroup`, actions of one choice share a group. "Import Ordering" holds `std::cmp::Ordering` and `std::sync::atomic::Ordering`. "Extract into..." holds variable, constant, static and function [measured] [RAext].
- **Edits.** Most actions come without an edit and need `codeAction/resolve`. Fixes that come from a diagnostic, such as "Fill struct fields" and "Insert `mod orphan;`", come with their edit at once. Language-server.md, section 7, says "only from resolve": this is not exact.
- **Versions.** Each edit names the version of the document. A resolve after an edit of the file gives "stale code action" [measured].
- **Snippets.** With `snippetTextEdit` one document edit can have snippet marks: `$0var_name`, `#[derive($0)]`, and placeholders such as `${1:todo!()}` [measured] [RAext].
- **Commands.** "Extract into variable" comes with the client command `rust-analyzer.rename`: the client starts a rename of the new name. rust-analyzer gives no action that is only a command. A comment in its source says that edits which the server starts "break causality" [RAca].
- While the server loads, the list can be empty or short. Once it had 3 actions [measured]. `lsp` marks such a list as not complete.

### 3.2 Behaviour

1. ⌥⏎ asks for the actions at the primary caret, or for the primary selection. It sends the diagnostics at that range. The menu item is Code | Show Context Actions.
2. The chooser of actions.md, section 3, opens at the caret. A row has the title. Its detail is the kind in plain words: "Quick fix", "Refactoring" or "Generate". A row whose known edit changes another file shows that file name at the right edge (proposal).
3. The order is the order of the server. A group with two or more actions is one row "‹group›…"; ⏎ or → opens a second chooser with its actions at the same place (proposal). Typing filters the rows.
4. While the server loads, the chooser shows "Waiting for rust-analyzer…" and fills when the state is Ready. Without actions, the hint "No actions here." shows instead of the chooser.
5. ⏎ applies the action:
   - An action without an edit is resolved first. It takes 0–4 ms [measured]. If the resolve takes more than 300 ms, the view shows "Applying…"; ⎋ cancels it.
   - After "stale code action" Verstack asks for the list again once and resolves the action with the same title and kind. If there is not exactly one, the hint says "The code changed. Try again."
   - The edit goes through `refactor` as one transaction (section 5). Edits in other files are part of it.
6. **Snippets** come as plain text, by the rule of completion.md, section 5.2. The caret goes to the first stop, and the text of its placeholder is selected. "Add 3 missing match arms" selects the first `todo!()`.
7. **Command.** After the edit, `rust-analyzer.rename` starts Rename (section 4) at the caret, so the person can name the new variable at once. Verstack declares only this client command for step 6.
8. **The light bulb: no** (proposal). Each measured place had at least one action, so a bulb would show on almost every line and say nothing. Errors already have their marks. A red bulb for quick fixes only is Later.
9. Banner B6 of a file outside all crates (diagnostics.md) adds "Press ⌥⏎ to add it to a module." (proposal).

### 3.3 What `lsp` gives

- The list keeps the order of the server. Each action has its title, a kind (quick fix, refactoring, "generate" for an empty kind, or other) and its group. It has its change, or a token for the resolve.
- `lsp` leaves out an action that Verstack cannot do: a disabled action, an action that is only a command, an action with a command other than `rust-analyzer.rename`, and an action whose change `lsp` refuses (section 6). The log counts them. In the measured lists no action was left out.
- A resolve with a snapshot of another version than the list, or after a restart of the server, is Outdated at once. "stale code action" of the server is also Outdated.
- **Files on disk.** None of the measured actions changed a file that is not open. For an action there is no proof as in Rename (4.5): its edits can have any text. `lsp` only refuses a place that is not in the text that it read. `refactor` then checks that the file did not change after that read (5.1, check 2). A change on disk that the server did not get yet is not found if all places fit.

## 4. Rename

### 4.1 What rust-analyzer gives

Measured, unless the code of a source is given:

- `prepareRename` gives the range of the name, or an error. On a keyword, a comment, a string or a builtin type, and while the server loads, the error is "No references found at position".
- `rename` gives one workspace edit with all changes. 10,002 usages in 101 files took 128–195 ms and 973 KB. Open documents get their version; the other 99 files get a null version.
- **Names.** A keyword becomes a raw name: `fn` gives `r#fn`, `match` gives `r#match`. `self`, `Self`, `crate`, `super`, `1abc`, `a b` and an empty name give an error with a reason. Non-ASCII names such as `zïel` work.
- **Libraries.** A name of a library gives "Cannot rename a non-local definition". `prepareRename` does not say this: it gives a range for `String` and `new`.
- **Modules.** A rename of module `f0` gives the edits and a file rename `m/f0.rs` → `m/g0.rs`. A module with `mod.rs` gives a rename of its folder.
- **Danger.** The file rename has no options. rust-analyzer gave a rename of `m/f0.rs` onto the existing `m/f1.rs`. It also gave a rename of `m.rs` onto the existing `main.rs`, the crate root. On macOS a plain rename replaces the target without a question.
- **Macros.** A name in the input of `macro_rules!`, such as `make_fn!(made)`, is renamed there. A local variable that the body of a macro declares cannot be renamed [RAren]; we did not measure this.
- **Format strings.** `{v}` in `println!` is renamed. Comments, strings, and links in doc comments such as ``[`target`]`` are not.
- **Fields.** A rename of field `x` turns the shorthand `Point { x, y }` into `Point { px: x, y }`.
- **Conflicts.** For locals, rust-analyzer adds the annotation "This rename will change the program's meaning" with "needs confirmation" to each edit. A rename onto the name of another item, such as `fn conflict`, gave no warning at all.
- **A change during the request** gives "content modified" after 3 ms.

### 4.2 Behaviour

1. ⇧F6 in the editor asks `prepareRename` at the primary caret. The menu item is Refactor | Rename….
2. Verstack also asks for the declaration (0–2 ms) and its origin (navigation.md, section 3). If the declaration is in a library or in a generated file, the hint says "“new” is declared in a library. It cannot be renamed." There is no field (proposal).
3. While the server loads, the hint "Waiting for rust-analyzer…" shows, and the field opens when the state is Ready. ⎋ cancels. On other errors the hint says "Nothing to rename here."
4. **In place** (proposal). A field opens over the name in the editor, with the name selected. The document does not change while the person types. ⏎ renames. ⎋ cancels.
5. Under the field a grey note shows what will happen: "Written as r#fn" for a keyword. An error of the server shows under the field in red, for example "Invalid name `1abc`: not an identifier". The field stays open.
6. ⇧F6 in the field opens the **Rename dialog**: the field, Preview, Refactor and Cancel. Step 6 has no options in it.
7. After ⏎ or Refactor, Verstack asks `rename`. After 300 ms the view shows "Renaming…", and ⎋ cancels. After "content modified" Verstack asks once again; then the hint says "The code changed. Try again."
8. The edit applies at once, unless one of these is true. Then the Refactoring Preview opens by itself, with the reason at the top:
   - an edit refers to an annotation that needs confirmation: its label and description show;
   - a file of the edit cannot change (section 5.1);
   - a file is outside the project folder.
9. After the rename, the status bar says "Renamed 10,002 usages in 101 files" (proposal).

### 4.3 Refactoring Preview

- It is a tab of the Find tool window of navigation.md, section 5.2, with the same groups, rows and keys. The header says "Rename “target” to “aim”: 10,002 usages in 101 files, 1 file renamed".
- A file rename shows as a row at the top of its group: "Rename file m/f0.rs to m/g0.rs".
- ⌫ excludes the selected row or group; ⌫ again includes it (proposal). Excluded rows are struck through.
- A row that cannot change shows the reason in grey and stays excluded: "read-only", "library", "generated", "changed on disk", "in conflict".
- Do Refactor applies the included rows as one transaction. ⌘⏎ presses it (proposal). Cancel closes the tab.
- If a document of the preview changes, the header says "The code changed. Rerun ⌘R.", and Do Refactor is grey. ⌘R asks `rename` again. Exclusions do not survive a rerun.

### 4.4 What rename does not do in step 6

- Comments, strings and doc links keep the old name. A text search for them is Later.
- A rename onto the name of another item is not checked. The duplicate shows as an error after the rename, and one ⌘Z takes it back.
- A rename of a file in the Project tool window (with `willRenameFiles`) is Later, as window.md, section 2.7, says.

### 4.5 What `lsp` gives

- `rename_target` gives the range and the text of the name, or the reason of the server. The text keeps `r#`: `r#match`. For a lifetime the range has no quote: `a` of `'a`, but the edits replace `'a` [measured].
- `rename` asks `prepareRename` again, then `rename`. A name that the server refuses gives its reason, for example "Invalid name `1abc`: not an identifier".
- **Files on disk.** The server can have an older text of a file that is not open, for example before the watcher tells it about a change. So each edit in such a file must replace the old name, or insert next to it. `r#` and the quote of a lifetime do not count. The inserts are those of the field shorthand: `S { x }` gets `px: ` before `x`, and `make(x)` gets `: y2` after `x` [measured]. Else `lsp` refuses the whole change. The reason names the file and tells the person to open it, because an open document has a version.
- A rename of `self` also changes each call `v.get(` into `S::get(&v` [measured]. With a call in a file that is not open, the rule refuses it.
- A change of a file on disk after the answer: the change keeps the disk state of each file that `lsp` read, so `project::status` gives Changed (5.1, check 2) [measured]. A change that the server did not get gave a place outside the text, and `lsp` refused the change [measured].

## 5. One transaction and one undo in all files

`refactor` applies each format, action and rename. A **change** is a list of file changes:

- the edits of one file, at a version of its document, or at the text on disk (a null version);
- the creation of a file with its text;
- the rename of a file or a folder.

`refactor` never deletes a file and never writes over one in step 6 (proposal).

### 5.1 Checks before anything changes

All checks run first. If one fails for a row, the row cannot change (section 4.3). If it fails for the whole change, nothing changes, and the hint gives the reason.

1. An open document must have the version that the edit names. Else the whole change is old: "The code changed. Try again."
2. A null version for an open document with unsaved changes: the server used the disk, so the ranges can be wrong. The row cannot change.
3. A file without a document is read in the background. If the watcher reported a change of it after the request, the row cannot change ("changed on disk").
4. The ranges are inside the text, on character boundaries, and do not overlap. A file has at most one text entry. Else Verstack refuses the whole change and logs it.
5. Library and generated files cannot change (navigation.md, section 3).
6. The person must be able to write the file and its folder. A document in conflict (B1), deleted (B2a, B2b) or read-only (B3) cannot change.
7. A new file or a rename target must not exist. Else Verstack refuses the whole change: "Cannot rename: m/f1.rs already exists." A rename onto the same file, for example a change of letter case, is allowed: Verstack compares the file identity.

### 5.2 What goes to the disk, and when

Proposal: **a change writes its files at once, as a Save of exactly these files, and is all or nothing.**

1. `refactor` computes the new text of each file from the snapshots of the documents, or from the text on disk. The documents do not change yet.
2. **Phase 1.** For each changed file, `project` writes a temporary file in its folder and syncs it to the disk: a plain `fsync` of each file, then one `F_FULLFSYNC` for each volume. git does the same with `core.fsyncMethod=batch`, and its documentation says that this is as safe as an `F_FULLFSYNC` of each file on APFS and HFS+ [GITFS]. The syncs of the folders in phase 3 work the same way. An open document writes its full text, also earlier unsaved edits, as Save All does. A new file is written the same way.
3. **Phase 2.** `project` compares each file with the disk state that Verstack saw last (D9).
4. **The documents.** On the UI thread, in one go, `refactor` checks the version of each open document again and applies the edits. All documents get the same step, so the step is one undo step in each of them. If the person typed during phases 1 and 2, a version differs: the temporary files go, nothing changes, and the hint says "The code changed. Try again."
5. **Phase 3.** `project` swaps each temporary file with its file in one step (`RENAME_SWAP`). The old file is then at the temporary path, and `project` compares it with the expected state again. If another program changed the file after phase 2, a second swap puts that change back, and the change fails. Then `project` syncs the folders and does the file renames in the order of the change. A rename never replaces a file or a folder (`RENAME_EXCL`).
6. The tabs and documents of renamed files take the new paths. Places in the Back history and in Find results move with them.

If a write fails in phase 1, or a file changed before phase 2, nothing changes, on disk or in memory. The temporary files go. The warning says: "Rename failed: cannot write m/f17.rs: permission denied. Nothing changed." If something fails in phase 3, Verstack takes back what it did, as Undo does, and says so. `project` takes back its steps in the reverse order, with the same swaps and checks. A file that another program changed after its step keeps that change, and the failure names it. If a step back fails and the temporary file holds the text of another program, the temporary file stays, and the failure names it; a failed `write` names it in its error. Most failures cannot happen here, because the checks of 5.1 ran first. A document with text that the person typed after point 4 keeps that text and the edits of the change, as unsaved changes, and the warning names it: Verstack never throws away typed text.

The order is a decision of the lead: a document changes only when all temporary files are on the disk. So the most likely failures need no take-back in memory.

**What the disk can still show.** Each file is always whole: old or new. macOS cannot change 40 files at one moment. A power loss in phase 3 can leave some files new and some old; phase 3 takes milliseconds. A crash or a power loss in phases 1 and 2 can leave temporary files `.verstack-*.tmp` with the new texts, and the files themselves stay old. In phase 3 the temporary files hold the old texts until the end. Verstack does not repair this after a restart: git shows the state. An `F_FULLFSYNC` of each of 101 small files cost 292–301 ms on this Mac, because Rust syncs so on macOS [measured] [STD]; one for each volume takes 40–66 ms for all of the save.

**Volumes without swaps.** exFAT gives "not supported" for a swap. FAT on macOS answers a swap with success, but it replaces the second file with the first and the old file is gone [measured]. So `project` tries a swap on two temporary files of each volume that is not APFS (0.4–0.5 ms); any failure of this probe means "no swaps". APFS needs no probe, so a usual save makes one temporary file, as before. On a volume without swaps a change of more than one file is refused before anything changes. A save of one file works as before: the last check, then a plain rename, so a change in the last 0.03 ms is lost. On exFAT a new file and a rename are not possible at all, because it has no rename that refuses an existing target [measured].

### 5.3 Undo and Redo

**The journal** (proposal). `refactor` keeps the last 20 changes of more than one file, in memory, for the life of the window. An entry has the label and the step. For each file it has the path, the hash of the text right after the change, and the edits that take the change back. File renames and new files are in it too. Undo needs no documents of closed files, because the entry has all it needs [V91379].

**⌘Z.** A view starts the undo of a change in these cases:

- its document has the step of the change as its next undo step;
- the change started in this view, and the document has not changed since. This covers an action that changed only other files [I22359];
- its document has no undo step left, and the newest entry with this file matches its text (proposal).

For a change of more than one file, Verstack asks first [GO17523] [V346753]:

> **Undo “Rename target to aim”?**
>
> It changes 101 files.
>
> [Undo] [Cancel]

A change of one file, for example a format, needs no question [R88903].

**Checks of the undo.** Each file of the change must be as the change left it:

- an open document must have the step as its next undo step;
- a file without a document must have the text whose hash the journal keeps;
- a renamed file must be at its new path, and the old path must be free;
- a new file must have the text that the change gave it.

If a file fails, nothing changes, and a warning lists the files with the reason, at most five and then "and 12 more" [I44229]:

> **Cannot undo “Rename target to aim”**
>
> These files changed after it: m/f17.rs (edited), m/f42.rs (changed on disk). Undo their later changes first.

So, for the cases of the brief:

| After the change | Undo |
|---|---|
| Nothing changed | All files go back: open documents through their history, the others through the journal. One two-phase save writes them (5.2). File renames go back. A new file is removed only if its text did not change. |
| One file got a new edit | Refused, with the name. ⌘Z in that file takes back the edit first, and then the undo works. |
| A file changed on disk | Refused, with the name. For an open document the reload is its own undo step (window.md, section 6), so its ⌘Z takes back the reload first. |
| A file was closed | Works: the journal and the disk are enough. |
| A file was renamed or deleted outside Verstack | Refused, with the name. |

**Redo** ⇧⌘Z repeats the change with the same checks. A new edit in one file of the change clears its redo there, so the redo of the change is refused with the name.

Partial undo, and undo across later edits that do not touch the change, are Later.

## 6. Workspace edits of LSP

**What Verstack declares** (proposal):

| Capability | Value | Why |
|---|---|---|
| `workspaceEdit.documentChanges` | true | rust-analyzer always sends `documentChanges` [RAproto] |
| `workspaceEdit.resourceOperations` | create, rename | Without them, actions with files fail with "Client does not support … capability" [RAca]. rust-analyzer never sends a delete [RAsc]. |
| `workspaceEdit.failureHandling` | `undo` | This is what 5.2 does. rust-analyzer does not read it. |
| `workspaceEdit.changeAnnotationSupport` | true | Without it, conflicts and library edits come without a warning [RAproto] |
| `codeAction.codeActionLiteralSupport`, `resolveSupport` for `edit`, `dataSupport` | yes | Without literals rust-analyzer gives no actions at all [RAca] |
| `rename.prepareSupport`, `honorsChangeAnnotations` | true | |
| experimental `snippetTextEdit`, `codeActionGroup`, `commands` with `rust-analyzer.rename` | yes | Section 3 |
| `workspace.applyEdit` | false | We found no such request in the source of rust-analyzer |
| `fileOperations.willRename` | not declared | With it, rust-analyzer moves the text edits of a module rename out of the rename answer [RAren] [RA7916] |

**How Verstack reads an edit:**

- `documentChanges` apply in their order. A text entry after a rename of its file or folder is refused: rust-analyzer sends the text entries first [measured].
- A create, then the text edits of the new file, become one create with the whole text. "Extract module to file" sends them so [measured].
- A version maps to a version of Verstack through the pairs of language-server.md, "Versions". A version that `lsp` no longer knows makes the change old.
- A null version means the text on disk (5.1, check 2).
- Positions convert from UTF-16 if the server uses it (D3). Each place must be in the text: not after the end of a line, and not inside a character. Else the whole change is refused. Line breaks in the new text become those of the document: `\r\n` becomes `\n` in a text without `\r`.
- In a file on disk rust-analyzer counts the BOM in the first line: 3 bytes in UTF-8, 1 unit in UTF-16. `project::read` removes the BOM, so `lsp` subtracts it [measured]. A lone `\r` breaks no line for rust-analyzer, as for Verstack. A file with only `\r\n` comes from `project::read` with `\n`, and its columns stay the same [measured].
- Snippet marks of an edit become plain text with stops, by completion.md, section 5.2.
- A change annotation matters only if an edit refers to it. rust-analyzer puts "Edit outside of the workspace" into every answer, also when no edit uses it [measured].

**What Verstack refuses:**

- a delete of a file or folder;
- a create or rename onto an existing path, also with `overwrite` or `ignoreIfExists` (proposal);
- two text entries for one file, or edits that overlap. A `changes` map without versions is accepted: each of its files counts as a null version;
- a command other than `rust-analyzer.rename`, and an annotation that the edit does not have;
- a `workspace/applyEdit` request: the answer is "not applied" with the reason "Verstack applies only edits that the person asked for".

## 7. Numbers

We ran rust-analyzer 1.101.0 (4fe83d837 2026-12-22) on 2026-12-28 on a scratch workspace without dependencies. The settings were those of language-server.md without the check on save. The client declared the capabilities of section 6. The workspace had a crate with `main.rs`, a `macro_rules!` and a module with `mod.rs`. It also had files for formatting, and 100 files with 100 calls of `crate::target()` each. There was a file outside the module tree, a second crate with `rustfmt.toml`, and a file outside all crates.

| Question | Time | Answer |
|---|---|---|
| Ready (quiescent) | 2.9–3.4 s after start | |
| format, small file | 12–16 ms | edits |
| format while loading; file outside all crates, both with `async fn` | 13–31 ms | null. Without an edition rustfmt uses 2015, where `async fn` is an error (exit 1) |
| format with a syntax error | 18 ms | null |
| format, rustfmt not found | 2 ms | error -32603 "Failed to spawn …" |
| format, rustup says rustfmt is not installed | 231 ms | null |
| format, `rustfmt.toml` with `hard_tabs` | 12 ms | tabs: the file is found |
| format, a file in `ignore` of `rustfmt.toml` | 11 ms | 5 edits: the list does not work |
| format, 3,000 unformatted lines (240 KB) | 43–44 s | 27,000 edits, 2.8 MB. rustfmt alone: 50–60 ms |
| format, 1,000 unformatted lines (79 KB) | 4.6 s | 9,000 edits. rustfmt alone: 28 ms |
| format, 12,000 formatted lines with one changed function | 53–55 ms | 8 edits |
| format of the large file, then an edit at once | 40.6 s | edits for the old text, no error |
| codeAction while loading | 1–8 ms | empty list; once 3 actions |
| first codeAction calls (they search imports) | 89–196 ms | 2–4 actions |
| codeAction after that | 0–8 ms | 1–6 actions |
| resolve | 0–4 ms | an edit with the version |
| resolve after an edit of the file | 3 ms | error -32602 "stale code action" |
| prepareRename, rename while loading | 1–17 ms | error "No references found at position" |
| prepareRename after Ready | 0–2 ms; 70 ms the first time on `String` | range |
| rename of `target`: 10,002 edits in 101 files | 128–195 ms; 433 ms the first time | 973 KB; 2 versions, 99 null |
| rename, then an edit at once | 3 ms | error -32801 "content modified" |
| rename to `fn`, `match`, `async` | 132–272 ms | `r#fn`, `r#match`, `r#async` |
| rename to `self`, `Self`, `crate`, `super`, `1abc`, `a b`, empty | 0 ms | error with the reason |
| rename of `String::new` | 0 ms | error "Cannot rename a non-local definition" |
| rename of module `f0` to `g0`, `f1`; of `m` to `main` | 0–59 ms | file rename without options; `f1` and `main` already existed |
| rename of a local into shadowing | 0–1 ms | the conflict annotation on 3 edits |
| `rename` of `lsp`: `target` in 6 files, 5 of them on disk with a BOM, `\r\n`, a lone `\r`, Cyrillic and an emoji | 99 ms with `prepareRename` | the conversion with the reads of 5 files: under 1 ms |
| rename of `target` to `conflict`, an existing function | 159 ms | 10,002 edits, no warning |

The safe write of 101 files of 1.8 KB took 292–301 ms with `F_FULLFSYNC`. Each write had a temporary file, a sync, a rename and a sync of the folder. With a plain `fsync` it took 19 ms, and without a sync 15 ms.

The save of `project` (5.2), in a release build, with files of 1.8 KB:

| Save | All | Where the time goes |
|---|---|---|
| 101 files in 1 or 10 folders | 38–66 ms | phases 1 and 2 15–23 ms; swaps and checks about 22 ms; the rest the syncs of the folders and the deletes of the old files |
| 1,001 files in 1 or 10 folders | 0.40–1.15 s | phases 1 and 2 0.17–0.48 s; phase 3 0.22–0.67 s, of it swaps and checks 172–190 ms and deletes about 60 ms |
| one file with `write` | 5.9 ms | one `F_FULLFSYNC` for the file and one for its folder, about 2.6 ms each |

With an `F_FULLFSYNC` of each file, as Rust's `sync_all` does, 101 files took 291–307 ms and 1,001 files 2.9–3.2 s: phase 1 was nearly all of it.

Other programs see a file that a swap saved as they saw a renamed one [measured]: the watcher of `project` reports the file, rust-analyzer with its own watcher finds a new function in it after 0.11 s, and chokidar 3 and 4 (with `fs.watch`) and `fs.watch` of a folder in Node report a change of the file. Only `fs.watch` of one file in Node gives the name of the temporary file in its event, because it follows the old file.

## Step 6 and later

| Later | What the person loses |
|---|---|
| Format on save; Reformat File… with its options; Optimize Imports ⌃⌥O | formats with ⌥⌘L, and removes imports with ⌥⏎ |
| Formatters for JSON, TOML, YAML, Markdown | formats these files elsewhere |
| The `ignore` list of `rustfmt.toml` | must not press ⌥⌘L in an ignored file |
| The light bulb; a preview of an action; shortcuts for actions; turning actions off | sees actions only with ⌥⏎ |
| Rename in comments and strings; rename of files in the Project tool window; a check of name conflicts between items | fixes these by hand; sees conflicts as errors |
| Partial undo; undo across later edits; Local History; repair after a power loss | undoes later edits first; uses git |

## Contract

- **`text`**: as it is. A step with one `StepId` in many documents; `next_undo`, `undo`, `redo`; `apply_at`; the line diff `Snapshot::edits_to`. New: a hash of the text of a snapshot, for the journal.
- **`project`**: new: a save of many files in the three phases of 5.2, which writes all temporary files, compares all files, and only then renames. New: a rename of a file or folder that refuses an existing target, unless it is the same file. Both name the expected disk state (D9). No delete.
- **`language`**: new: Format (snapshot, optional lines) gives edits at the version of the snapshot; ContextActions gives the actions with title, kind, group and an optional change; a resolve of an action gives its change; Rename gives the range of the name, and then the change for a new name. A change has file changes (5) with byte ranges, the version or "disk", annotations with a label, a description and "needs confirmation", the stops of a snippet, and the command "rename at the caret". It has no LSP types.
- **`lsp`**: declares and reads section 6. Converts positions, versions, snippets and annotations. Asks again once after "content modified". Runs rustfmt by 2.1, only in a trusted project, and turns its exit code and errors into the failures of 2.3. Logs each question with its method, time and count of edits, never code.
- **`refactor`** (new crate, no interface): the checks of 5.1, the apply and the save of 5.2, the take-back on failure, the journal and the undo and redo of 5.3. The rows and exclusions of the Refactoring Preview, without GPUI types. It reaches the documents through a small interface that `app` gives.
- Tests (skill `testing`):
  - a version that changed refuses all;
  - an existing rename target refuses all;
  - a failure in phase 1 leaves memory and disk as before;
  - a letter typed during phases 1 and 2 stops the change, and a letter typed during phase 3 is not lost, also when phase 3 fails;
  - undo after an edit of one file is refused and names it;
  - undo after a close works through the journal;
  - the selection rule of 2.2 never changes anything but whitespace and commas.
- **`editor`** (GPUI): the rename field over a name, with the note and the error under it; the caret and the selected placeholder after a snippet.
- **`app`**: the actions, keys and menus (⌥⌘L, ⌥⏎, ⇧F6); the chooser of actions and its groups; the Rename dialog; the Refactoring Preview tab; the hints, questions and warnings of this spec; documents without a view for the time of a change; tabs and history that follow renamed files; ⌘Z and ⇧⌘Z that start the undo of a change.

## Done when

Use a workspace as in section 7, under git, in `mise run dev`.

1. **Format.** In an unformatted file ⌥⌘L formats it in under 0.5 s. The caret stays on its text. ⌘Z gives back the old text in one step.
2. **Selection.** Select two unformatted lines and press ⌥⌘L: only these lines change. In a file with unsorted `use` lines, select them and press ⌥⌘L: they stay, and the hint offers the whole file.
3. **Errors.** ⌥⌘L in a file with a syntax error names the line and changes nothing. In Safe Mode ⌥⌘L says that it needs trust.
4. **Large.** ⌥⌘L in a file of 3,000 unformatted lines ends in under 2 s, and the window does not freeze. Typing during the run gives no wrong text.
5. **rustfmt.toml.** In the crate with `hard_tabs = true` ⌥⌘L indents with tabs.
6. **Actions.** ⌥⏎ on `HashMap` shows the import and qualify rows. Choose the import: a `use` line comes. ⌘Z removes it.
7. **Snippet and command.** ⌥⏎ on `match k {}`, "Add 3 missing match arms": the first `todo!()` is selected. Select `1 + 2 * 3`, "Extract into variable": the field of Rename opens over `var_name`.
8. **Other file.** In a file outside the module tree, ⌥⏎ "Insert `mod orphan;`": `main.rs` changes and banner B6 goes. ⌘Z in the same view takes it back.
9. **Rename.** ⇧F6 on `target`, type `aim`, ⏎: 101 files change in under 1 s after the answer, and `git diff --stat` shows 101 files. ⌥F7 on `aim` finds 10,001 usages.
10. **Undo in all files.** Close all tabs except `main.rs`. ⌘Z asks "Undo “Rename target to aim”?"; Undo: `git diff` is empty.
11. **Blocked undo.** Rename again, type in `m/f17.rs`, ⌘Z in `main.rs`: the warning names `m/f17.rs`, and nothing changes. ⌘Z in `m/f17.rs`, then ⌘Z in `main.rs` works. Rename again, change `m/f42.rs` with another program, and press ⌘Z in `main.rs`: the warning names `m/f42.rs`.
12. **Module.** Rename module `f0` to `g0` with `m/f0.rs` open: the file and its tab are renamed. ⌘Z renames them back. Rename `f0` to `f1`: Verstack refuses, and `m/f1.rs` stays as it was.
13. **Conflict.** Rename the local `x` of `conflict()` to `y`: the Refactoring Preview opens with the warning. Do Refactor applies it.
14. **Preview.** ⇧F6 twice on `target`, Preview: the Find tool window shows 10,002 rows. Exclude one row and press Do Refactor: that call keeps the old name.
15. **Refusals.** ⇧F6 on `String::new` says that the name is in a library. Type `1abc` in the field: the reason shows and the field stays. Type `fn`: the note says "Written as r#fn".
16. **Read-only.** Remove the write permission of `m/f50.rs` and rename `target`: the preview opens, the row of `m/f50.rs` is grey, and Do Refactor changes the other files.
17. **Loading.** Restart the server and press ⇧F6 at once: "Waiting for rust-analyzer…", then the field.

## Decisions

The lead accepted all of them on 2026-12-28.

1. **rustfmt directly** for Reformat Code (2.1). rust-analyzer formatting is slow for large changes, silent on failures, and uses edition 2015 while it loads.
2. **A selection formats only its lines** by the rule of 2.2, and only whitespace and commas change. The other choice is to format the whole file always.
3. **No format on save, no other formats, no light bulb** in step 6.
4. **Rename in place** with a field that does not change the document, and a small dialog on the second ⇧F6.
5. **A change saves its files at once, all or nothing** (5.2). The other choice is to leave them unsaved until the next save. Then documents without a view must stay in memory, and a failure shows late.
6. **A journal for undo** (5.3), a question before an undo of more than one file, and a refusal with file names.
7. **Never write over a file, never delete one, no `willRename`, no `applyEdit`** in step 6.

## Not found

- Whether JetBrains writes the files of a refactoring at once or at the next automatic save. The docs do not say.
- The exact behaviour of ⇧F6 in RustRover for each kind of Rust name: in place or dialog. We did not run RustRover.
- Whether JetBrains offers to make a read-only file writable during a refactoring. The page of that dialog is gone from the docs.
- Renames of names from procedural macros and `derive`, and the file name of a module renamed to a raw name such as `r#match`: not measured.
- Fixes from cargo check: not measured, because the run had no check on save.
- rustfmt on a file of several MB, and an edition set per target in `Cargo.toml`: not measured.
- A power loss during a save of many files: not tested. Section 5.2 follows from the design of `project::write`.

## Sources

- JetBrains docs 2026.3: [RC] https://www.jetbrains.com/help/idea/reformat-and-rearrange-code.html; [RF] https://www.jetbrains.com/help/rust/rustfmt.html; [RBF] https://www.jetbrains.com/help/rust/reformat-and-rearrange-code.html; [IA] https://www.jetbrains.com/help/rust/intention-actions.html; [RN] https://www.jetbrains.com/help/idea/rename-refactorings.html; [REF] https://www.jetbrains.com/help/idea/refactoring-source-code.html; [FTW] https://www.jetbrains.com/help/idea/find-tool-window.html; [SRC] https://www.jetbrains.com/help/idea/saving-and-reverting-changes.html; [RO] https://www.jetbrains.com/help/idea/read-only-files.html; [LH] https://www.jetbrains.com/help/idea/local-history.html; [KM] https://www.jetbrains.com/help/idea/llms-keymap-macos.md.
- JetBrains issues: [I44229](https://youtrack.jetbrains.com/issue/IJPL-44229), [I31069](https://youtrack.jetbrains.com/issue/IJPL-31069), [I22359](https://youtrack.jetbrains.com/issue/IJPL-22359), [I168233](https://youtrack.jetbrains.com/issue/IJPL-168233), [RSC16242](https://youtrack.jetbrains.com/issue/RSCPP-16242), [I87594](https://youtrack.jetbrains.com/issue/IJPL-87594), [I77571](https://youtrack.jetbrains.com/issue/IJPL-77571), [I85129](https://youtrack.jetbrains.com/issue/IJPL-85129), [GO17523](https://youtrack.jetbrains.com/issue/GO-17523), [I1219](https://youtrack.jetbrains.com/issue/IJPL-1219), [I33977](https://youtrack.jetbrains.com/issue/IJPL-33977), [R88903](https://youtrack.jetbrains.com/issue/RIDER-88903), [I108209](https://youtrack.jetbrains.com/issue/IDEA-108209), [I136202](https://youtrack.jetbrains.com/issue/IJPL-136202).
- rust-analyzer issues: [RA4249](https://github.com/rust-lang/rust-analyzer/issues/4249), [RA12458](https://github.com/rust-lang/rust-analyzer/issues/12458), [RA10826](https://github.com/rust-lang/rust-analyzer/issues/10826), [RA15540](https://github.com/rust-lang/rust-analyzer/issues/15540), [RA7916](https://github.com/rust-lang/rust-analyzer/issues/7916), [RA17422](https://github.com/rust-lang/rust-analyzer/issues/17422), [RA10713](https://github.com/rust-lang/rust-analyzer/issues/10713), [RA6654](https://github.com/rust-lang/rust-analyzer/issues/6654), [RA4901](https://github.com/rust-lang/rust-analyzer/issues/4901).
- VS Code issues: [V91379](https://github.com/microsoft/vscode/issues/91379), [V182573](https://github.com/microsoft/vscode/issues/182573), [V346753](https://github.com/microsoft/vscode/issues/346753), [V181962](https://github.com/microsoft/vscode/issues/181962). Zed issue: [Z44620](https://github.com/zed-industries/zed/issues/44620).
- rust-analyzer 1.101.0, under https://github.com/rust-lang/rust/tree/1.101.0/src/tools/rust-analyzer/: [RAfmt] `crates/rust-analyzer/src/handlers/request.rs`, the run of rustfmt: folder, edition, range refusal, null on failures, diff; [RAca] the same file, code actions, resolve, the check of resource operations, and the comment on server edits; [RAren] the same file, rename and the work-around for `willRename`, and `crates/ide-db/src/rename.rs`; [RAproto] `crates/rust-analyzer/src/lsp/to_proto.rs`, workspace edits, file operations without options, annotations; [RAsc] `crates/ide-db/src/source_change.rs`, file operations: create, move file, move folder; [RAasst] `crates/ide-assists/src/lib.rs`; [RAext] `docs/book/src/contributing/lsp-extensions.md`; `crates/rust-analyzer/src/lsp/capabilities.rs`, the client capabilities that it reads; `crates/rust-analyzer/src/main_loop.rs`, format on its own thread, rename and code actions without retry, resolve with retry; `crates/toolchain/src/lib.rs`, how it finds rustfmt.
- LSP 3.17 and 3.18: workspace edits, resource operations and their options, failure handling, change annotations, `workspace/applyEdit`: https://microsoft.github.io/language-server-protocol/specifications/lsp/3.18/specification/.
- [STD] Rust 1.101.0 standard library, `library/std/src/sys/fs/unix.rs`: `File::sync_all` uses `F_FULLFSYNC` on Apple systems.
- [GITFS] git-config documentation, `core.fsyncMethod`: "`batch` enables a mode that uses writeout-only flushes to stage multiple updates in the disk writeback cache and then does a single full fsync of a dummy file to trigger the disk cache flush at the end of the operation. … This mode is expected to be as safe as `fsync` on macOS for repos stored on HFS+ or APFS filesystems." https://git-scm.com/docs/git-config#Documentation/git-config.txt-corefsyncMethod
- [LS] [language-server.md](language-server.md), sections 2, 4, 6 and 7. Also [navigation.md](navigation.md), [completion.md](completion.md), [window.md](window.md), [editor.md](editor.md), [actions.md](actions.md), [diagnostics.md](diagnostics.md).
