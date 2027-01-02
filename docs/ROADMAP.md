# Roadmap

## Now

**Stage 1 is done.** On 2026-12-28 the owner tried `target/Verstack.app` and said that all works: Open…, a change and a save in this repository, typed Russian text and emoji, the clipboard, the questions about unsaved text, and the save when another program becomes active.

**Stage 2: steps 1 to 4 are done, step 6 is in work.** On 2026-12-28 the owner agreed with the steps of stage 2 and asked the lead to do them in order, without questions that are not necessary.

What the next session must know:

- Step 1 follows [specs/editing.md](specs/editing.md). It goes in four parts, and all are done: search and fast large edits in `text`; brackets, context and indent in `syntax`; the commands in `editor`; Find and Replace in `editor` and `app`.
- Step 2 follows [specs/language-server.md](specs/language-server.md). It goes in two parts: the crates `language` and `lsp`; then the start, the trust question and the status bar in `app`. Both are done. The lead started the bundle with the environment of the Dock: rust-analyzer starts, and it ends with Verstack.
- The owner does not want a light theme. Verstack is always dark, with the theme One Dark Pro: [specs/theme.md](specs/theme.md).
- The owner likes Sublime Text and asked for six things from it, and later for a hex view of files that are not text: see "Comfort from Sublime Text" in stage 2. They come between the steps, not before them. The owner also named the languages and formats that Verstack must support: see stage 4.
- The README describes what works in `master`. The commit that changes a feature also changes its line there. `docs/images/screenshots.sh` takes its pictures again: do it when the look changes. It stopped once without a picture, and the cause is not known.
- Not urgent: in a file whose lines have thousands of Find matches each (1,500 lines of 3,900 bytes), each step to the next match takes 0.2 s. `LineShape::x` walks the whole line for each match.
- **No automatic save (decision of the owner, 2026-12-28).** Only the person saves files. Done on 2026-12-28: ⌘S saves the current file, ⌥⌘S saves all, and Verstack asks at a close and at Quit (window.md, section 5). The native questions are not tried in the application. Space chooses Cancel in the save question. In the question for a file that a save cannot help (a conflict, a deleted file), Space still chooses the button that loses the changes: GPUI gives it the focus. In work: Rename and each other change of many files stay in memory, unsaved, also in files without a tab, until the person saves (refactor.md, section 5).
- Proposed to the owner, no answer yet: copies of unsaved text outside the project, so that a crash or a power loss loses nothing, as in Sublime Text.
- The owner asked on 2026-12-28 for the git status and called it very important: see "Git status" in stage 2. It comes after the minimap and the file icons.
- Step 3 follows [specs/diagnostics.md](specs/diagnostics.md). It is done. The problems of rust-analyzer and cargo are in the text, on the scrollbar, in the sign at the top right of the editor and in the Problems tool window ⌘6. F2 visits them, a popup shows the message, and F1 shows Quick Documentation. A popup belongs to one version of the text: a reload closes it. The preview tab (row B of the comfort table) came with this step.
- Group 2 of the languages follows [specs/languages-2.md](specs/languages-2.md). Done: the files, colours, brackets, indents and limits in `syntax`, and the keys in `editor` (section 5).
- Step 4 follows [specs/navigation.md](specs/navigation.md). It is done, in three parts. Part 1: ⌘B, ⇧⌘B, ⌥⌘B, ⌘ with a click, the chooser at the caret, Show Usages ⌥⌘F7, Back ⌘[ and Forward ⌘], and the lock of library and generated files. Part 2: Find Usages ⌥F7, the Find tool window ⌘3 with Stop and Rerun, and Next and Previous Occurrence ⌥⌘↓ and ⌥⌘↑. Part 3: the usages of the name at the caret, with marks on the scrollbar, Highlight Usages in File ⇧⌘F7 and Find Usages in File ⌘F7. Banner B8, mouse buttons 4 and 5, and a restart of the server while results show are not tried in the application. Find Action (row C) uses the same chooser (`chooser.rs` in `app`).
- Step 5 follows [specs/completion.md](specs/completion.md). Done: `language` and `lsp` answer completion, resolve and Parameter Info. Not done: the list, the accept and Parameter Info in `editor` and `app`. They come after the minimap and the git status.
- Step 6 has its specification, [specs/refactor.md](specs/refactor.md). `lsp` formats Rust code with rustfmt, and answers Show Context Actions and Rename with a change of many files. `project` saves many files, all or none, and takes a failed save back. In work: the crate `refactor`, which applies a change. Not done: the interface. Its main rule: a change writes all of its files or none, and never writes over a file that it did not see.
- The specifications of stage 1 are [specs/editor.md](specs/editor.md) and [specs/window.md](specs/window.md). The word "Later" there marks what stage 1 left out.
- Quit in the Dock menu does what ⌘Q does (`macos.rs`). A real log out and shut down with unsaved text are not tried.
- Nobody told us about a try of a Japanese or Chinese input method. One doubt stays: after a save or a command during a composition, macOS may type the text a second time (checks 21 to 23 of the editor). GPUI has no function to stop a composition.
- The owner has not confirmed the rule for a paste when the numbers of pieces and carets differ (`Clip::for_carets`).
- `rust-toolchain.toml` installs rust-analyzer. In a project without this component, the program `rust-analyzer` in the path is only a link of rustup, and it fails.

Known limits:

- If the folder on disk is `Src` and the person types `src/b.rs` in New File, the file opens, but the tree does not select it.

Speed in a release build, in a file of 200,000 lines: no key and no frame takes more than 10 ms on the CPU, without the work of the graphics card. The first syntax tree takes about 1 second and a tree after one key 25 ms, both in the background.

Update this section at the end of each session: the current step, what is not finished, what the next session must know.

## Stage 1. An editor for one project (done)

| Step | Result | State |
|---|---|---|
| 1 | Cargo workspace, a window with GPUI Kit, `mise run check` passes | done |
| 2 | `text`: document, edits, undo, anchors, selections, snapshots | done |
| 3 | `project`: open a folder, read, save, see changes on disk | done |
| 4 | `syntax`: tree-sitter for Rust, updated after each edit in the background | done |
| 5 | `editor`: draw, type, select, scroll, clipboard, undo, input methods, line numbers | done |
| 6 | `app`: Project tool window, tabs, split view, JetBrains keymap | done |

After step 1, steps 2 to 4 do not depend on each other. Step 5 needs 2 and 4. Step 6 needs 3 and 5.

Done when:

- the owner opens this repository in Verstack, changes a file and saves it;
- two views of one file show each edit at the same time, and undo works from both;
- Russian text, emoji and an input method with composition work;
- a file of 200,000 lines opens and scrolls without a pause that a person can see;
- an edit outside Verstack never disappears without a question.

## Stage 2. Rust

rust-analyzer: errors, completion, Go to Declaration, Show Context Actions, Find Usages, Rename with a preview, Reformat Code.

Steps:

| Step | Result | State |
|---|---|---|
| 1 | Daily editing without a server: Find and Replace in the file, line comments, Duplicate, Delete and Move Line, paired brackets and quotes, indent from the syntax | done |
| 2 | `language` and `lsp`: Verstack starts rust-analyzer, sends each edit, shows its state, and continues when it fails | done |
| 3 | Errors and warnings in the text and in a list, Next Error, Quick Documentation: [diagnostics.md](specs/diagnostics.md) | done |
| 4 | Go to Declaration, Back and Forward, Find Usages: [navigation.md](specs/navigation.md) | done |
| 5 | Completion, Parameter Info: [completion.md](specs/completion.md) | the part in `language` and `lsp` is done; the interface comes after the git status |
| 6 | `refactor`: Reformat Code, Show Context Actions, Rename with a preview and one undo in all files: [refactor.md](specs/refactor.md) | the part in `language` and `lsp` is done; `refactor` is in work |

Steps 1 and 2 do not depend on each other. Steps 3 to 6 need step 2. Before each step, a researcher writes its specification.

### Comfort from Sublime Text (A, B and C are done)

The owner asked for these on 2026-12-28, for G a little later. The steps above stay first, and these come between them, one at a time. The order is a proposal of the lead.

| | Result | When |
|---|---|---|
| A | Space below the last line: the last line can scroll up to the top of the view | done |
| B | Preview tab: a click on a file in the tree shows it in a preview tab, and a click on another file shows that file in the same tab. A double click or the first change makes the tab stay: [window.md](specs/window.md), section 3.1 | done |
| C | A list of all actions with a search field, on ⌘⇧P and on ⇧⌘A (Find Action in JetBrains). Each row shows the key of its action: [actions.md](specs/actions.md) | done |
| D | Icons for the files that Verstack understands (the list in "Languages and formats"), in the tree and in the tabs. The owner chose Material Icon Theme (MIT) on 2026-12-28. Our own pictures replace the logos whose owners do not allow a change or a free use: Docker, Node.js, React, Sass, Go and Vue | the owner accepted the pictures on 2026-12-28: [file-icons.md](specs/file-icons.md). Done: the tree, the tabs, the groups of Find and Problems, and Show Usages. `Verstack.app` contains [NOTICES.md](../NOTICES.md) with the licenses. Not tried on a screen with scale 1 |
| E | Minimap: a small picture of the file at the right edge, also with the errors. The box of the visible part always shows (decision of the owner, 2026-12-28): [minimap.md](specs/minimap.md) | done on 2026-12-28, with the marks of the caret, the selection, the usages, Find and the problems |
| F | Keys: each action of the editor has a key or can get one, and the person can change the keys | C shows the keys; the change of keys comes after step 6 |
| G | A file that is not UTF-8 text opens as hex, in place of the message "Cannot open": a font, a picture, a program | the specification is accepted: [hex.md](specs/hex.md). It only reads. A picture view and Reopen with Encoding (Windows-1251, UTF-16) come after it. The code comes after the interface of step 5 |

Sublime Text also shows a binary file as hex. A and B exist in JetBrains IDEs as options, but they are off there. In Verstack they are on. If a key means one thing in Sublime Text and another in JetBrains, JetBrains wins: ⌘D duplicates a line, and ⌃G selects the next occurrence.

### Git status (planned, very important)

The owner asked for it on 2026-12-28. The person sees what they changed since the last commit, without a command of git.

| | Result | State |
|---|---|---|
| 1 | The Project tool window and the tabs show each changed file and each new file in its own colour | the specification is accepted: [git-status.md](specs/git-status.md). First the crate `verstack-git`, then the interface |
| 2 | Beside the line numbers, a mark shows each added line, each changed line and each place where lines were deleted. The marks follow each edit, also before a save | the same |
| 3 | A click on a mark shows the old text and can put it back | after 1 and 2 (proposal of the lead) |

The owner accepted the picture on 2027-01-02: the colours of the names, and that a name follows unsaved text. Two facts from the measurements: paths under `.git` count toward the limit of 1,000 of the watcher, so a large checkout reads all again (the first step repairs it); and a reload of a file of 200,000 lines waits 1 s if each line changed (`text::diff`, not urgent).

It comes before the interface of step 5. The comparison is with the last commit, as in JetBrains. The colours are those of One Dark Pro. Commit, branches and history stay in stage 3.

Done when the owner writes Rust in Verstack for a full day and does not open another editor.

## Stage 3. An IDE

The index, Search Everywhere, Find in Files, Recent Files, File Structure, the rest of Git (commit, branches, history), terminal, run and debug.

Done when we develop Verstack in Verstack.

## Stage 4. More languages

1. TypeScript and React.
2. Go.
3. Vue, when its tools support TypeScript 7.

Then: links between an API in Go or Rust and its TypeScript client.

### Languages and formats (planned)

The owner named this list on 2026-12-28 and added HTML, SVG and `.env` files on the same day. Colours need only a grammar of tree-sitter, so they come before the analysis and do not wait for stage 4. The order is a proposal of the lead.

| Group | Colours for | When |
|---|---|---|
| 1 | TOML, JSON, Markdown, YAML: they are in almost each Rust project: [languages.md](specs/languages.md). JSON, TOML, YAML and Markdown have their colours and editing rules. A file above its limit opens as plain text with banner B9. Not done: an edit that crosses the limit does not add or remove the tree | between the steps of stage 2, before step 4 |
| 2 | JavaScript, TypeScript, React, CSS, SCSS, Go, protobuf: [languages-2.md](specs/languages-2.md). Verstack knows their files, colours, brackets, indents and keys: ⌘/ with block markers in CSS and JSX, closing tags of JSX, and ⏎ in tags, comments and `case` | between the steps of stage 2, after group 1 |
| 3 | Vue, styled-components and Emotion, code blocks in Markdown: one language inside another, which `syntax` cannot do yet. Vue also needs HTML | stage 4 |
| 4 | Stylus: we found no grammar of tree-sitter for it, so we write our own | stage 4 |
| 5 | HTML, SVG, and `.env` files with each ending: `.env`, `.env.example`, `.env.local`. The code in `<script>` and `<style>` needs one language inside another, so its colours can come with group 3 | between the steps of stage 2. [specs/languages-3.md](specs/languages-3.md). Done on 2027-01-02: HTML, XML with SVG, their keys, and a limit of 5 seconds for each parse in all languages. In work: `.env`, with a small grammar of our own |

The grammars of groups 1 and 2 have the MIT license. They are on crates.io, except YAML and Go, which come from git at a fixed commit. A release contains their license texts and the NOTICE file of tree-sitter-scss-modern.

Analysis means errors, completion and Go to Declaration. It needs a language server for each language. The names below are candidates: a researcher checks them before the work.

| Language | Candidate | Note |
|---|---|---|
| Go | gopls | |
| JavaScript, TypeScript, React | TypeScript 7 | |
| Vue | Vue language tools | need Node, and wait for TypeScript 7.1 |
| CSS, SCSS, JSON | the servers of VS Code | need Node; JSON gets its rules from a schema |
| YAML | yaml-language-server | needs Node; rules from a schema |
| TOML | Tombi, or Taplo | Tombi is the newer one |
| protobuf | `buf lsp serve`, or protols | |
| Markdown | Marksman | links between files and headings |
| HTML, SVG | the HTML server of VS Code for HTML; not known for SVG | needs Node |
| `.env` | not known | maybe colours only |
| styled-components, Emotion | not known | TypeScript 7.0 does not run the plugins of older versions |
| Stylus | not known | maybe colours only |

## The first public release (planned)

No date, and nothing to buy before it. The owner decides when it comes. Until then, people build Verstack from the source: macOS does not block a program that was built on the same Mac.

macOS stops a downloaded program if it does not know the author, or if Apple did not check this build. So a release needs:

1. An account in the Apple Developer Program, paid each year. The name of the account is in the signature, and each person can read it.
2. A signature with a Developer ID Application certificate, the Hardened Runtime and a timestamp. Today `mise run app` makes an ad-hoc signature, which names no author. The key never goes into this repository.
3. The check by Apple: `notarytool` sends the build, and `stapler` attaches the answer, so that Verstack also opens without a network.
4. A disk image (`.dmg`) to download. The owner chose it on 2026-12-28 over an installer with steps (`.pkg`): Verstack is one program without a system service. The person drags Verstack into Applications.
5. The licenses of the Rust crates that Verstack links, for example GPUI, GPUI Kit and tree-sitter, in `NOTICES.md`, collected from `Cargo.lock` by a tool (planned). Today the file has only the icons, the theme and the grammars. One crate that gix brings, `unicode-normalization` 0.1.26, has Unicode-3.0 in addition to MIT or Apache-2.0, for its Unicode data tables.

The window of the disk image must look designed, not only show an icon and a folder: our logo, a background that belongs to it, and a hint between the icon and the folder that a programmer likes. The owner showed the window of RustRover as an example: there, the icon and the folder are parts of one line of code. The line and the pictures of Verstack are our own. The background needs a sharp picture for Retina screens. Check that the names under the icons are readable in the light and in the dark look of macOS. The owner chooses from two or three pictures before we build it.

The owner must still decide: an account of a person or of an organization.

Done when a person downloads Verstack with a browser on another Mac and opens it without a visit to System Settings.
