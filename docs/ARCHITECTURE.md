# Architecture

This is the plan. Of the crates below, `text`, `project`, `syntax` (for Rust, JSON, TOML, YAML, Markdown, JavaScript, TypeScript, JSX, CSS, SCSS, Go and protobuf), `editor` and `app` exist and do the work of stage 1. `language` and `lsp` exist: they start rust-analyzer, keep its text equal to ours, tell its state, give its problems, and answer the documentation of a name, its declaration, its usages, completion and Parameter Info. They also format Rust code with rustfmt, and give context actions and Rename as a change of many files; nothing applies such a change yet. The others do not exist yet. When a part is built, change this file to match the code.

## Layers

```
app         windows, tool windows, tabs, actions, keymap          GPUI, GPUI Kit
editor      draws a document, handles keys and mouse              GPUI
-----------------------------------------------------------------------------
refactor    changes in many files, preview, one undo              no interface
lsp         a client of language servers                          below this
language    what the IDE asks about code; lsp is one answer       line
index       files and symbols of the project, on disk
syntax      parsing, highlighting, folding, structure
project     folders, files, saving, changes on disk
text        document, versions, edits, undo, anchors, selections, the match of names
```

A layer uses only the layers below it. `text` depends on nothing of ours. Only `editor` and `app` know GPUI.

Each layer is a crate in `crates/`, with the name `verstack-<layer>`. `app` builds the program `verstack`. Create a crate when a stage needs it, not before.

## Names

| Name | Meaning |
|---|---|
| document | the text of one file in memory, with its versions and undo |
| view | one place that shows a document; it has its own scroll and selections |
| snapshot | a document at one version; it does not change, and another thread can read it |
| edit | a replacement of one range |
| transaction | edits that apply and undo together, also in many documents |
| anchor | a position that stays with its text when the text changes |
| language service | the part that answers questions about code |
| language server | an external program that speaks LSP |

## Decisions

**D1. The editor is ours.** The editor of GPUI Kit 1.1.0 keeps text, undo and selections in the state of one widget. An IDE needs one document in many views, and one undo for a refactoring in many files. GPUI Kit gives lists, tab bars, menus, dialogs and the look. The splits, the behaviour of tabs and the project tree are ours too: the dock of the kit closes a tab without a step to ask about unsaved text, and its tree loses the selection when the files change on disk.

**D2. The document does not know the interface.** `text` has no GPUI types. Thus tests need no window, and background work uses snapshots.

**D3. Positions are UTF-8 byte offsets.** Two borders need UTF-16, and each converts at once: `lsp` for a server that counts this way, and the input method part of `editor`, because macOS gives the positions of typed text in UTF-16. `text` owns the conversion. No other code knows UTF-16.

**D4. Answers have a version.** Highlighting, diagnostics and completion return the version of the document they are for. The receiver moves an old result through the edits, or drops it. Edits that were made in the background also have a version: the document refuses them if it has changed since.

**D5. A language is behind our own interface.** `language` defines the questions. LSP is the first answer, not the only one. Later, our own analysis can replace a part of it, and the interface of the IDE does not change.

**D6. Language servers are separate processes.** A server can fail or use much memory, and the IDE continues. rust-analyzer is also available as a library, but its interface changes each week.

**D7. All changes of code use one path.** Rename, quick fixes and formatting make a transaction. `refactor` can show it before it applies. A change in many files writes all of them or none, and one undo takes it back in all of them: [specs/refactor.md](specs/refactor.md).

**D8. The index is ours.** tree-sitter gives symbols for each language, and oxc can add more for JavaScript and TypeScript. redb keeps them on disk. oxc does not check types: that stays with the TypeScript server.

**D9. Files are safe.** Verstack saves to a temporary file and then swaps it with the old one. It finds a change on disk and does not write over it without a question. A write must name the state of the file that the caller saw last, so there is no way to write blindly. The state is the length and a hash of the content, not the time. After the swap it compares the old file again, and a change that came in the last moment goes back in place. A volume without swaps, such as exFAT, can still lose a change between the last check and the rename: this takes 0.03 ms for a file of 100 KB. A save of many files changes all of them or none.

**D10. The rope is ropey 2.0.0-beta.1, behind our own types.** Its positions are bytes, as in D3, and a snapshot is a clone. All candidates are fast enough, so safety and the interface decide. The published crop 0.4.3 has a data race when another thread drops a snapshot. ropey 1 counts characters, so each edit converts positions. ropey 2 is a beta: we pin the exact version, and no other crate sees its types. GPUI Kit 1.1.0 uses the same version.

| 200,000 lines, 9.6 MB, M2 Pro | ropey 1.6.1 | ropey 2.0.0-beta.1 | crop 0.4.3 |
|---|---|---|---|
| load | 3.6 ms | 2.4 ms | 1.8 ms |
| type one character and take a snapshot | 583 ns | 514 ns | 288 ns |
| edit at a random place | 629 ns | 421 ns | 386 ns |
| find the text at an offset, for the parser | 57 ns | 54 ns | 411 ns |
| read 60 lines | 19 µs | 15 µs | 18 µs |

**D11. Anchors are a sorted list with a version.** The owner of the list moves it through the edits when it needs the positions. The document does not know its anchors, so nothing must be removed from it. One edit moves 100,000 ranges in less than 1 ms, so a tree is not necessary.

**D12. The LSP client is ours.** It has three threads for each server and no async runtime. async-lsp hides the ids of requests, so a client cannot cancel them, and it stops reading when the server stops reading. The message types come from `gen-lsp-types`, which rust-analyzer also uses. Only `lsp` sees them. The reasons are in [specs/language-server.md](specs/language-server.md).

## Open decisions

Decide each one in the stage that needs it, with a small measurement. Then write the result above.

| Question | Candidates | Stage |
|---|---|---|
| Git | gix, the `git` program | 3 |
| Terminal | alacritty_terminal | 3 |
