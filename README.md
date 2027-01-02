<div align="center">
  <img src="assets/logo.svg" width="160" alt="">
  <h1>Verstack</h1>
  <p>An open-source IDE for Rust, Go, TypeScript, React and Vue.</p>
</div>

![Verstack with a small Rust project: the Project tool window, the usages of the name at the caret, and the text of a compiler error](docs/images/main.png)

Verstack works the way JetBrains IDEs work: an action has the same name, the same key and the same place. The IDE is written in Rust, and [GPUI](https://gpui.rs) draws its interface.

> [!NOTE]
> Verstack is young. Today it edits any project, and it understands Rust through rust-analyzer. Other languages have colours now and get code analysis later. Verstack runs only on macOS, and there is no build to download yet: [build it from the source](#build-and-start).

## Why Verstack

- RustRover, GoLand and WebStorm know code deeply, but they are closed products.
- Zed is open and native, but it works in its own way.
- OpenIDEA is open and follows IntelliJ IDEA, but it is built with Tauri, so a webview draws its interface.

Verstack wants to be open, native and familiar at the same time. We build it by these rules:

1. **Familiar.** If you know the macOS keymap of JetBrains IDEs, you know the keys of Verstack. A few habits come from Sublime Text, such as the preview tab, the space below the last line and the minimap.
2. **Nothing blocks typing.** Parsing, search and the language server work in the background.
3. **Only you save.** Verstack never writes your text to a file by itself. Here it differs from JetBrains IDEs, which save by themselves.
4. **Each change is safe.** A save never loses a change that another program made.
5. **Honest.** If a result is not complete, the interface says so.

## What works now

The keys come from the macOS keymap of JetBrains IDEs. Find Action ⇧⌘A shows the actions with their keys.

### Rust code intelligence

Verstack starts rust-analyzer in the background and shows its state in the status bar. If the server is missing, fails or does not answer, the editor works as before, and the status bar tells you what to do.

| Feature | Key |
|---|---|
| Errors and warnings of rust-analyzer and `cargo check`: in the text, on the scrollbar and in a sign at the top right of the editor | |
| Problems tool window, with the problems of the file and of the project | ⌘6 |
| Next and previous error | F2, ⇧F2 |
| Error Description: the full text of the compiler | ⌘F1 |
| Quick Documentation, also when the mouse stays over a name | F1, ⌃J |

- If rust-analyzer and `cargo check` report the same mistake, you see one mark.
- ⌘B also goes into the standard library and other dependencies. Their sources open read-only, so you cannot change them by mistake.
- rust-analyzer runs the build scripts and procedural macros of a project. So Verstack asks before it starts the server for a new project. Until you trust the project, Verstack works in Safe Mode, without the server.

### Navigation

| Feature | Key |
|---|---|
| Go to Declaration or Usages | ⌘B, ⌘ click, middle click |
| Go to Type Declaration | ⇧⌘B |
| Go to Implementation(s) | ⌥⌘B |
| Back and Forward, to the exact place, also after edits | ⌘[, ⌘] |
| Show Usages in a popup | ⌥⌘F7 |
| Find Usages in the Find tool window, with Rerun and Stop | ⌥F7 |
| Next Occurrence, Previous Occurrence: the next and the previous usage in the Find tool window | ⌥⌘↓, ⌥⌘↑ |
| Find tool window | ⌘3 |
| Find Usages in File | ⌘F7 |
| Highlight Usages in File | ⇧⌘F7 |
| Select In: show the current file in the Project tool window | ⌥F1 |

Verstack highlights the usages of the name at the caret and marks them on the scrollbar.

![Find Usages: the usages of a struct, in groups by file, in the Find tool window](docs/images/find-usages.png)

### Editing

| Feature | Key |
|---|---|
| Extend Selection and Shrink Selection, by the syntax | ⌥↑, ⌥↓ |
| Add or remove a caret | ⌥⇧ click |
| Add Selection for Next Occurrence, Unselect Occurrence | ⌃G, ⌃⇧G |
| Select All Occurrences | ⌃⌘G |
| Comment with Line Comment | ⌘/ |
| Duplicate Line or Selection | ⌘D |
| Delete Line | ⌘⌫ |
| Move Line Up, Move Line Down | ⌥⇧↑, ⌥⇧↓ |
| Join Lines | ⌃⇧J |
| Start New Line | ⇧⏎ |
| Indent and unindent, with the indent unit of the file | Tab, ⇧Tab |
| Undo and Redo: one step for a command at all carets | ⌘Z, ⇧⌘Z |

- Brackets and quotes come in pairs. You can type over the closing one, and a typed bracket surrounds a selection.
- After ⏎ and after a typed `}`, the indent follows the syntax. On the code of Verstack, these rules give the indent of rustfmt for 99.8% of the lines.
- The matching bracket is highlighted.
- In JSX, `>` closes a tag. ⌘/ uses block comments in CSS and JSX.
- Text in any script, emoji, and input methods with composition work. ⌃⌘Space opens the emoji picker of macOS.

### Search

| Feature | Key |
|---|---|
| Find and Replace in the file | ⌘F, ⌘R |
| Find Next, Find Previous | ⌘G, ⇧⌘G |
| Match Case, Words, Regex | ⌃⌥C, ⌃⌥W, ⌃⌥X |
| Replace All | ⌥⌘⏎ |
| Find Action: all actions with their keys | ⇧⌘A, ⇧⌘P |

- The search in the file runs in the background, so typing in the field never waits. In Selection limits it to the selected lines.
- Find Action also knows the names of Sublime Text, such as Toggle Comment and Expand Selection.

![Find Action: the actions that match "line", each with its key](docs/images/find-action.png)

### Project, tabs and splits

| Feature | Key |
|---|---|
| Project tool window | ⌘1 |
| New File, New Directory, in the Project tool window | ⌘N |
| Open in Right Split, in the Project tool window | ⇧⏎ |
| Select Next Tab, Select Previous Tab | ⇧⌘], ⇧⌘[ |
| Close Tab | ⌘W |
| Goto Next Splitter, Goto Previous Splitter | ⌥Tab, ⌥⇧Tab |
| Jump to Last Tool Window | F12 |
| Hide Active Tool Window | ⇧⎋ |

- A click on a file in the tree shows it in a preview tab. A click on another file shows that file in the same tab. A double click or the first edit makes the tab stay.
- Split Right and Split Down are in the tab menu and in Window | Editor Tabs. Two views of one file show each edit at once and share one undo history.
- A tab shows unsaved changes, a conflict with the disk, a deleted file and a read-only file.
- The tree follows the changes on disk. It keeps the expanded folders and the selected row.
- Open… is in the File menu. It has no key, because ⌘O is Go to Class in the JetBrains keymap.

### Look

- Verstack is always dark, with the colours of One Dark Pro. The title bar and the dialogs of macOS are dark too. There is no light theme.
- A minimap at the right edge shows the shape of the file in the colours of the code. A box always shows the visible part. Marks show the caret line, the selection, the usages of the name at the caret, Find matches and problems. A click or a drag on it scrolls the text. View | Show Minimap turns it on and off.
- The last line can scroll up to the top of the view.
- Each file and folder has a coloured icon in the tree, in the tabs, in the groups of Find and Problems, and in the rows of Show Usages. Most icons come from Material Icon Theme. Our own pictures replace the logos that their owners do not allow to change.

### Safety of files

- Only you save files. ⌘S saves the current file, and ⌥⌘S saves all files. Verstack does not save when another program becomes active, when a tab or the window closes, or when it quits.
- When you close a tab with unsaved changes, Verstack asks: Save, Don't Save or Cancel. A close of many tabs, of the window, ⌘Q, Quit in the Dock menu and a log out ask once, with the list of files. Don't Save leaves the file on disk as it was.
- A dot shows unsaved files on their tabs and in the tree, also at a collapsed folder.
- A save writes a temporary file, and then the new file and the old one swap places. Verstack compares the old file again, so a change that another program made in the last moment is not lost. On a volume without swaps, such as exFAT, a very small risk stays.
- A save keeps the line ends, the byte order mark and the permissions of the file. It does not change your text.
- If a file changed on disk and in Verstack, a banner asks: Load Disk Version or Save My Version.
- A file that changed only on disk reloads within 1 second. The reload is one undo step.
- A file that was deleted on disk keeps its tab and its text.
- Reload All from Disk ⌥⌘Y checks all open files at once.

### Large files

- A file of 200,000 lines opens and scrolls without a pause that you can see.
- A file above the limit of its language opens without colours, and a banner tells why. For Rust the limit is 7 MB.
- If a parse of a file takes longer than 5 s, for example after a paste of 100,000 unclosed tags, the file loses its colours until you open it again. A banner tells why. Typing does not wait for the parse.

## Languages and formats

| Language or format | Colours | Code analysis |
|---|---|---|
| Rust | yes | yes, with rust-analyzer |
| TOML, JSON, JSON with Comments, YAML, Markdown | yes | planned, stage 4 |
| JavaScript, TypeScript, React (JSX, TSX) | yes | planned, stage 4 |
| CSS, SCSS | yes | planned, stage 4 |
| Go | yes | planned, stage 4 |
| protobuf | yes | planned, stage 4 |
| HTML, SVG and other XML files | yes | HTML planned, stage 4; no server chosen for XML |
| `.env` files | planned, stage 2 | no server chosen |
| Vue | planned, stage 4 | planned, stage 4 |
| styled-components, Emotion, code blocks in Markdown | planned, stage 4 | no server chosen |
| Stylus | planned, stage 4, with our own grammar | no server chosen |

A file with colours also gets the editing keys: comments, brackets and indent. In HTML and XML, `>` and `</` add the closing tag, and `=` after an attribute name adds the quotes. Code analysis means errors, completion and Go to Declaration. It needs a language server for each language. The [roadmap](docs/ROADMAP.md#stage-4-more-languages) lists the candidates.

## Planned

The order is that of the [roadmap](docs/ROADMAP.md). There are no dates.

### Stage 2: Rust for a full day (in progress)

Stage 2 is done when a full day of work in Rust needs no other editor.

- **Refactoring.** Reformat Code ⌥⌘L with rustfmt, Show Context Actions ⌥⏎ with the quick fixes and assists of rust-analyzer, and Rename ⇧F6 with a preview. A change of many files stays in memory, unsaved, until you save. One ⌘Z takes it back in all files. Save All writes the files of one change together, all or none. Verstack already gets these changes from rust-analyzer. The part that applies them is in work, and the interface is planned.
- **Git status.** Changed and new files get their own colour in the tree and in the tabs. Marks beside the line numbers show added, changed and deleted lines, also before a save. A click on a mark shows the old text and can put it back.
- **Completion and Parameter Info.** A list of names opens while you type. ⏎ or Tab puts in the name with its parentheses and its `use` line. In a call, a popup shows the parameters. Verstack already gets the answers from rust-analyzer; the interface is planned.
- **Hex view** of files that are not UTF-8 text, such as fonts and pictures. Today Verstack shows "Cannot open" for them.
- **Your own keys.** Each action of the editor gets a key or can get one, and you can change the keys.
- **Colours** for `.env` files.

### Stage 3: an IDE

Stage 3 is done when we develop Verstack in Verstack.

- An index of the files and symbols of the project, so that search works before the language server is ready.
- Search Everywhere ⇧⇧, Find in Files ⇧⌘F, Recent Files ⌘E and File Structure ⌘F12.
- Git: Commit ⌘K, branches and history.
- A terminal.
- Run ⌃R and Debug ⌃D.

### Stage 4: more languages

1. TypeScript and React, with the language server of TypeScript 7.
2. Go, with gopls and the Delve debugger.
3. Vue, when its tools support TypeScript 7.

Then: links between an API in Go or Rust and its TypeScript client.

### The first public release

The release has no date. Until then, you build Verstack from the source. The release brings:

- a signature with a Developer ID and the check by Apple, so that a downloaded Verstack opens without a visit to System Settings;
- a disk image (`.dmg`): you drag Verstack into Applications.

### Not now

- **Linux and Windows.** We keep the code portable. The plan is to build and check Linux and Windows after stage 2. This is not decided yet.
- **Not before stage 2 is done:** plugins, a theme editor, database tools, an HTTP client, AI functions, remote development, and work of many people in one file.

## Build and start

Verstack runs only on macOS now. There is no build to download yet.

You need:

- macOS 12 or later;
- the Command Line Tools of Xcode: `xcode-select --install`. Xcode itself is not necessary;
- [rustup](https://rustup.rs). `rust-toolchain.toml` selects Rust 1.101.0 and its components, and rustup installs them at the first build;
- [mise](https://mise.jdx.dev) 2026.12.0 or later, for the commands below. Without mise, use cargo directly.

```sh
git clone https://github.com/isalikov/verstack.git
cd verstack
mise trust                          # once, so that mise reads mise.toml
mise run dev /path/to/your/project  # build a debug version and open the folder
```

| Command | Result |
|---|---|
| `mise run dev <folder or file>` | builds a debug version and starts it |
| `mise run app` | builds a release and puts `target/Verstack.app` together, with an ad-hoc signature |
| `mise run check` | the format check, clippy and the tests |

Without mise: `cargo build --release --bin verstack`, then `target/release/verstack <folder>`.

You can move `target/Verstack.app` into Applications. macOS opens it, because it was built on the same Mac.

For Rust code intelligence, the toolchain of your project needs the `rust-analyzer` component. If it is missing, the status bar offers Install, which runs rustup for you. Verstack never downloads a server without your click.

## Speed

Measured in a release build, in a file of 200,000 lines:

- No key press and no frame took more than 10 ms of CPU time. The work of the graphics card is not in this number.
- The first syntax tree takes about 1 second, and a new tree after one key about 25 ms. Both are built in the background.

## Documentation

- [Product](docs/PRODUCT.md): what we make, for whom, and what we do not make
- [Architecture](docs/ARCHITECTURE.md): layers, crates and decisions
- [Roadmap](docs/ROADMAP.md): the stages and the current step
- [Specifications](docs/specs): the behaviour, the keys and the checks of each feature

## Report a problem

Open an [issue](https://github.com/isalikov/verstack/issues). Write your version of macOS, what you did, what you expected and what happened. For a problem with rust-analyzer, add its log: click the rust-analyzer item at the right end of the status bar, then Show Log. The logs are in `~/Library/Logs/Verstack/`.

## License and credits

Verstack has the [Apache-2.0](LICENSE) license.

- [GPUI](https://gpui.rs) and [GPUI Kit](https://gpui-kit.com) (Apache-2.0) draw the interface.
- [tree-sitter](https://tree-sitter.github.io/tree-sitter) and its grammars for Rust, JSON, TOML, YAML, Markdown, JavaScript, TypeScript, CSS, SCSS, Go and protobuf (MIT) parse the code. The SCSS grammar, [tree-sitter-scss-modern](https://github.com/alfpricot/tree-sitter-scss-modern), is a fork of tree-sitter-scss by Amaan Qureshi.
- [rust-analyzer](https://rust-analyzer.github.io) answers the questions about Rust code. Verstack starts it as a separate program.
- The colours come from the theme [One Dark Pro](https://github.com/Binaryify/OneDark-Pro) by Binaryify (MIT): [assets/themes/one-dark-pro.LICENSE](assets/themes/one-dark-pro.LICENSE).
- The file icons in [assets/file-icons/material](assets/file-icons/material) come from [Material Icon Theme](https://github.com/material-extensions/vscode-material-icon-theme) 5.41.0 by Material Extensions (MIT). Some of them follow the logos of other owners. Their credits are in [assets/file-icons/README.md](assets/file-icons/README.md).

[NOTICES.md](NOTICES.md) has the license texts and credits of the icons, the theme and the grammars. `Verstack.app` contains it in `Contents/Resources`.

Verstack is not affiliated with JetBrains.
