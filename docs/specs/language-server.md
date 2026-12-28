# Language server

Stage 2, step 2 of the [roadmap](../ROADMAP.md). Two new crates: `language` defines the questions that the IDE asks about code, and `lsp` answers them with rust-analyzer. `app` starts the server and shows its state. Steps 3 to 6 add questions to the interface of section 7 without a rewrite.

Marks: **Proposal**: our decision, not a fact of another product. **Step N**: a later step of stage 2. Codes in square brackets point to "Sources". We read rust-analyzer master `17eb5691cf` (2026-12-28), async-lsp 0.2.4, lsp-types 0.97.0, gen-lsp-types 0.11.0 and rustup main (1.29.4 is on this Mac). The lead measured rust-analyzer 1.101.0 on this repository; section 9 has the numbers.

## Purpose

The owner opens a Rust project. Verstack starts rust-analyzer in the background, sends it each edit, and shows its state in the status bar. If the server is missing, fails or hangs, the editor works as before, and the status bar tells what happened and what to do. Step 2 shows no errors and no completion. It makes the path for them reliable.

## 1. The client

**Decision: our own small client in `lsp`. The message types come from `gen-lsp-types`, pinned to `=0.11.0`.**

async-lsp 0.2.4 (2026-04-24, MIT or Apache-2.0) [AL]:

- It needs no tokio: it works over the traits of `futures`. But the pipes of a child process must then be asynchronous, so we add `async-process` with its reactor thread, or tokio.
- The main loop gives each outgoing request its id and does not tell the caller. So a client cannot send `$/cancelRequest` for its own request. A dropped future only forgets the answer.
- All outgoing messages go into one unbounded channel, and one loop reads and writes. When the server stops reading, the loop waits on the write and also stops reading answers.
- It reads `Content-Length` and allocates that many bytes, without a limit.
- It depends on lsp-types 0.95. GPUI Kit already brings lsp-types 0.97, so we compile two old copies.
- It is a framework of tower layers for servers and clients, and we use a small part. Lessons: a panic when the server ended at once [AL13]; an open bug in its lifecycle layer [AL28]. Its author refused newer types because "there are currently many crates attempting to be lsp-types alternatives" [AL27].

Types:

- lsp-types: last release 0.97.0 on 2024-06-04, last push 2024-07-09, LSP 3.17 [LT]. GPUI Kit 1.1.0 depends on it, so it costs no build time. Nobody follows the protocol in it any more.
- gen-lsp-types: generated from the metamodel of LSP 3.18, MIT, 19,000 lines, it depends only on serde and serde_json [GT]. rust-analyzer moved to it on 2026-06-24 and uses 0.11.0 [RA22115], so both ends of our pipe use the same definitions. It is young: 11 minor versions in 2026, and each can break. Only `lsp` sees it.

Our client is about 1,200 to 1,500 lines (estimate). Its design:

1. Three threads per server: one reads standard output, one writes standard input, one reads standard error. They block on the pipes. There is no async runtime.
2. The reader always drains the output, also while the writer waits. The stderr thread always drains too, else the server stops when the pipe holds 64 KB.
3. Callers get channels of `futures`, and `app` awaits them on the GPUI executor. Nothing waits on the UI thread.
4. The reader thread parses JSON and converts positions to byte offsets. The writer thread makes JSON. The UI thread sees only our own types.
5. A message has at most 256 MB. A broken header or broken JSON counts as a crash (section 3).
6. One ordered queue holds all outgoing messages. A request goes after all changes before it, so the server answers for the version that the request names. Completion and resolve are different: rust-analyzer can compute them again on a newer text, so an answer counts as outdated if an edit went to the server after the question (completion.md, section 2).
7. If the queue holds more than 64 MB, the client replaces the queued changes of each document with one change that has the full text. Changes on the two sides of a question, an open or a close stay apart, so a document can have more than one full text in the queue.

Licences: gen-lsp-types (MIT), serde_json (MIT or Apache-2.0) and rustix (Apache-2.0 or MIT) fit Apache-2.0 with their notices.

## 2. The server

Verstack looks for rust-analyzer after the person trusts the project (section 6), in this order (proposal):

1. The environment variable `VERSTACK_RUST_ANALYZER`: this path. For a server from GitHub or an own build.
2. rustup: `rustup which rust-analyzer` in the project root, with `RUSTUP_AUTO_INSTALL=0`. rustup reads `rust-toolchain.toml` there. Since rustup 1.28.1 it installs a missing toolchain by default [RU]; the variable stops a silent download of several hundred MB.
3. Without rustup: the first `rust-analyzer` in `PATH` that is not a link to `rustup`. Compare the real path and the file identity with the `rustup` program, because its proxies are links (symbolic links on this Mac).

A link to `mise` in `PATH` is a shim of mise. It fails in a folder without a version of the tool, so Verstack skips it. If `PATH` has no rustup, Verstack tries `$CARGO_HOME/bin/rustup` and `~/.cargo/bin/rustup`. A server from a toolchain gets the `bin` folder of this toolchain first in `PATH`, so that it runs the `cargo` of the same toolchain.

Verstack never starts the proxy `~/.cargo/bin/rust-analyzer`. If the toolchain has no rust-analyzer, the proxy looks for another one in `PATH`; if there is none, it says "`rust-analyzer` is unavailable for the active toolchain" and fails [RU]. The proxy also hid a server from Homebrew [RU3846] and broke the examples of async-lsp [AL13].

**Environment.** The environment of a terminal belongs to the folder of that terminal. Two cases go wrong without a rule. Started from the Dock, Verstack has only the system `PATH`, without `~/.cargo/bin`. Started in one project, it can open another one (Open…, or `verstack /other`), and a tool such as mise sets `RUSTUP_TOOLCHAIN` for the first project only: we saw `rustup which rust-analyzer` then give the server of the wrong toolchain, without an error. Rule (proposal):

- If `TERM` is set and Verstack was started in the project root or below it, it uses its own environment.
- Else it starts the login shell of the person once per project window, interactive, in the project root, in its own session, without the variable `RUSTUP_TOOLCHAIN`, and reads its environment with `env -0`. It waits at most 10 s, as VS Code does [VC]; Zed also reads a login shell in the project root [ZE]. If this fails, Verstack uses its own environment without `RUSTUP_TOOLCHAIN` and adds `~/.cargo/bin` to `PATH`.

The session is necessary: an interactive shell in a background group of a terminal stops itself, and we saw a wait of 10 s for nothing.

rust-analyzer gets this environment, so `cargo`, the linker and `RUSTFLAGS` are the same as in a terminal in the project.

**No server.** The status bar shows "rust-analyzer: not installed" in the warning colour, and a notification shows once per window. The popup of the status bar tells what Verstack found and gives one action:

| Found | Message | Action |
|---|---|---|
| rustup and the toolchain, no component | rust-analyzer is not installed for the toolchain 1.101.0. | **Install**: `rustup component add rust-analyzer` in the project root, then start |
| rustup, the toolchain of the project is not installed | The toolchain 1.101.0 of this project is not installed. | **Install Toolchain**: `rustup toolchain install --no-self-update` in the project root, then start |
| no rustup, nothing in `PATH` | Verstack cannot find rust-analyzer. Install it with rustup or Homebrew, then click Retry. | **Retry** |

A toolchain without `rustc` beside its `rust-analyzer` is not whole, and counts as not installed: an install that stopped in the middle leaves this state, and the same command repairs it. The status bar shows the install while it runs, its popup shows the last line of the output, and the log gets all of it. An install continues after the window or Verstack closes, because a rustup that is killed leaves half a toolchain. Two installs never run at the same time: rustup holds a lock on `rustup.lock` in the log folder. After Install Toolchain, the toolchain can still lack rust-analyzer, and `rustup toolchain install` without a name ignores `--component`. Verstack then adds the component at once, one time, without a second question. Verstack never downloads a server by itself: Zed users objected to downloads without their consent [Z12589]. rust-analyzer needs `rust-src`; if it is missing, rust-analyzer runs `rustup component add rust-src` itself [RAsys].

## 3. Life

**Start** (proposal). A project window starts one server when the project is trusted and has a Rust project where rust-analyzer finds one: `rust-project.json` or `Cargo.toml` in the root or a parent folder, or `Cargo.toml` in a direct subfolder [RApm]. If `Cargo.toml` appears later, the watcher report starts it. A window without a project starts no server. Each window is a process (window.md), so two windows of one project start two servers.

**Process.** A child takes the signal mask of the thread that starts it, and the background threads of GPUI block signals (skill `gpui`). So `app` creates the `Launcher` of `lsp` on the main thread at program start. The launcher owns one thread, and that thread starts every child process: servers, restarts that other threads ask for, rustup installs and the login shell. Each child gets its own session, and so its own process group: the end can kill the group, and ⌃C in the terminal of `mise run dev` does not reach it. In a session without a terminal, a program that wants to ask for a password there (ssh for `cargo fetch`) fails at once. In a background group of a terminal, it would stop for ever.

**Initialize.** The root is the real path of the project folder, sent as the root URI and as the only workspace folder. Client name "Verstack" with its version, and the process id. Capabilities of step 2: position encodings `utf-8`, then `utf-16`; text sync with `didSave`, without `willSave`; `window.workDoneProgress`; `workspace.configuration`; watched files without dynamic registration; `experimental.serverStatusNotification`. Each later step adds its own capabilities. The initialization options, and the answer to `workspace/configuration`, are:

```json
{ "cargo": { "targetDir": true }, "checkOnSave": true, "check": { "command": "check" }, "files": { "watcher": "server" } }
```

All else keeps the defaults of rust-analyzer. A project can change them in its own `rust-analyzer.toml`, which rust-analyzer reads; its support is not complete [RAconf]. After `initialized`, the client sends `didOpen` for each open document.

**States.** Step 2 adds a status bar at the bottom of the window. Its right end has a rust-analyzer item with a popup on click. Each edit during the indexing makes rust-analyzer end its progress and begin it again, so the label of a progress stays for 1 s after its end: it must not blink. JetBrains also shows the language servers in a status bar widget [JL].

| State | When | Status bar | Popup actions |
|---|---|---|---|
| Safe Mode | the project is not trusted | rust-analyzer: Safe Mode | Trust Project… |
| Not installed | section 2 | rust-analyzer: not installed (warning) | Install, Install Toolchain or Retry |
| Installing | rustup runs | rust-analyzer: installing… | Show Log |
| Starting | the process runs, `initialize` has no answer yet | rust-analyzer: starting… | Stop, Show Log |
| Loading | initialized, the server is not `quiescent` | the newest progress, for example "rust-analyzer: Indexing 120/430", and a progress bar | Stop, Show Log |
| Ready | `quiescent`, health `ok` | the icon only | Restart, Stop, Show Log |
| Ready, warning or error | health `warning` or `error` | the icon in the warning or error colour; the popup shows the message of the server | Restart, Stop, Show Log |
| Not responding | see Hang | rust-analyzer: not responding (warning) | Restart, Show Log |
| Failed | the third crash in 3 minutes, or the program does not start | rust-analyzer: failed (error) and one notification | Restart, Show Log |
| Stopped | the person chose Stop | rust-analyzer: stopped | Start |

A project without Rust shows no item.

**Progress.** The server sends `$/progress` (begin, report, end) for tokens that it creates with `window/workDoneProgress/create`; the client answers that request with `null`. The status keeps the newest open task: its title, message and percent. rust-analyzer uses titles like "Fetching", "Building compile-time-deps", "Loading proc-macros" and "Indexing" [RAml]. `experimental/serverStatus` gives the health, `quiescent` and a message [RAext]. The status is a "newest value": many updates give one redraw.

**Messages and log.** `window/showMessage` with Error or Warning shows a notification; other types and `window/logMessage` go to the log. `window/showMessageRequest` goes to the log and gets `null` in step 2. Standard error of the server and the events of Verstack (path, version, start, exit code, restarts) go to a log file in `~/Library/Logs/Verstack/`, one per window and server, cut at 10 MB. A start of a server deletes the logs of rust-analyzer that are older than 7 days. Show Log opens it in a tab.

**Crash.** A crash is an end of the process that Verstack did not ask for, a broken pipe or a broken message. All waiting questions end with `Stopped`. Verstack starts a new server at once and opens all documents again with their current text. At the third crash within 3 minutes it does not: the state is Failed, and a notification says "rust-analyzer stopped 3 times in 3 minutes. The log has the reason." with Restart and Show Log. Restart resets the count. VS Code stops at the fifth crash in 3 minutes [VL].

**Hang.** The state is Not responding when a message waits more than 10 s for the server to read it, or when a request has no answer for 30 s and the server sent nothing in that time. After typing and a save only notifications wait, and they fit into the pipe. So Verstack sends a request that no server knows (`$/verstack/ping`) after each save; a server that works answers it at once with an error. From step 3, each edit asks for diagnostics, and the ping goes away. Verstack does not kill the server by itself, because a large project can keep rust-analyzer busy. The person chooses Restart. From step 3, an action that waits shows "Waiting for rust-analyzer…" after 0.5 s, and ⎋ cancels it.

**End.**

1. The window closes: send `shutdown` and wait at most 2 s for the answer, as VS Code does [VL]. Send `exit` and wait at most 1 s for the process to end. Then kill the process group and reap the process.
2. ⌘Q: GPUI gives 200 ms. Send `exit`, close the pipe, wait at most 100 ms, then kill the group.
3. Verstack crashes: the pipe closes. rust-analyzer reads the end of its input, stops with "client exited without proper shutdown sequence" and stops its cargo processes [RAml].

The order matters. rust-analyzer runs `cargo check` in a new session and kills it only when it ends normally [RAcmd], so our group kill does not reach that check. The kill reaches `cargo metadata`, build scripts and the proc macro server, which rust-analyzer starts in its own group [RAbd]. Orphan `cargo metadata` processes held the lock of the package cache after a quit of Zed [Z58166], and a hung rust-analyzer did the same [RA14351]. A check that survives holds only `target/rust-analyzer` (section 5).

## 4. Text

The server gets each open document with the extension `.rs`, language id `rust`. Other files, for example `Cargo.toml`, reach it through its own watcher after a save.

| In Verstack | To the server |
|---|---|
| A document opens, or the server starts | `didOpen`: the URI of the real path, version 1, the full text. A document in a preview tab waits 500 ms (planned, window.md section 3.1) |
| A transaction: edit, undo, redo, reload | `didChange` with incremental changes |
| A save wrote the file | `didSave`, after the write returned, without text |
| The document closes after its last view | `didClose` |
| The file is deleted on disk (cases 5 and 6 of window.md) | `didClose`; `didOpen` again when a file comes back at the path |

**Changes.** rust-analyzer asks for incremental sync [RAcap]. `editor` gives one `Edited` per transaction: the snapshot before, the patch and the snapshot after. `lsp` sends the hunks from the last to the first. The range of each comes from the snapshot before, and its text from the snapshot after at `hunk.new`. The hunks are sorted and do not overlap, so a later hunk never moves an earlier one. rust-analyzer applies the changes one by one and builds its line index again only when a change ends on or after the start line of the change before it [RAutil]. So this order is also its fast path. Transactions that wait in the queue for one document go into one `didChange`, in their order.

**Edits while the server loads.** Each `didChange` stops the indexing of rust-analyzer, and it begins again. A person who opens a project and types at once would never get an answer. Measured on this repository with 5 keys per second: the indexing began again 122 and 234 times when each edit went at once, and 0 and 1 time with the rule below. So in the state Loading, `lsp` holds the edits of the open documents. When loading ends, it sends one change per document. `didOpen`, `didClose` and `didSave` do not wait: a save starts `cargo check`, which reads the disk. A close drops the held edits of its document. A question that needs the current text, for example Compare Text, sends the held edits first.

Measured in this repository with 5 keys per second from the start of the indexing: with held edits, rust-analyzer was ready after 11.5 s and gave the right problems after 12.2 s. With edits that go at once, the indexing began 202 times, and rust-analyzer was not ready after 45 s.

**Encoding.** Verstack offers `utf-8` first. rust-analyzer takes UTF-8 if the client offers it, and prefers any encoding to UTF-16 [RAcap]. With UTF-8 an LSP position is our `Point`: a line and a byte column. If a server takes UTF-16 or says nothing, `lsp` converts with `Snapshot::utf16_offset` (D3).

Traps of rust-analyzer: it cuts a column after the line end to the line end without an error, and skips a change whose line is after the end, also without an error [RAfp] [RAutil]. So a wrong range is a silent desync. A column inside a UTF-8 character makes it panic, because it splices a string there. Our offsets are always on character boundaries.

**Line ends.** The document has only `\n`, because `project` converts CRLF files. rust-analyzer also counts only `\n` and removes each `\r` before `\n` [RAle]. A file with mixed line ends keeps its `\r` in our text, so a position at the end of such a line can differ. Rule (proposal): a document that has a `\r` gets the full text in each `didChange`. `project` removes the BOM; rust-analyzer showed false syntax errors for a BOM [RA23048].

**Versions.** LSP needs a number that grows. `lsp` counts per document from 1 at each `didOpen`, and keeps the last 1,000 pairs of the LSP number and our `Version` to read versions in messages of the server. A request names the snapshot that it asks about, and its answer belongs to that `Version`.

**Old answers** (D4, for steps 3 to 6):

- Positions that the person sees, for example diagnostics: move them through `Document::patches_since`. If it gives `None`, drop them and ask again.
- A place to go to: move it through the patches in the same document. In another file, clip it.
- Edits of formatting, rename, quick fixes and completion: apply them only at their version with `Document::apply_at`. If the document changed, ask again once for formatting; drop the others and tell the person.
- An error "content modified" means an old answer. Ask again once if the person waits for it; else drop it.

| Case | Behaviour |
|---|---|
| Two views | One document, one `didOpen`. Views do not matter to the server. |
| Undo and redo | Their patches are transactions: `didChange`. |
| Reload from disk | A `didChange`, not a save. 500 ms after the last reload, `lsp` sends `rust-analyzer/runFlycheck` once, because the check runs only on save. Zed users had trouble when each change on disk started the check [Z34965]. |
| A file outside the root, for example library source | `didOpen` too. rust-analyzer knows library files and ignores edits in them [RAnotif]. Step 4 decides how to show them. |
| A file that no crate includes | `didOpen`; rust-analyzer calls it an unlinked file (step 3). |
| A window without a project | No server in stage 2. |
| A rename outside Verstack | The old path is deleted: `didClose`. The server's watcher sees the new path. |
| A file of 200,000 lines (9.6 MB) | `didOpen` sends the full text once; the writer thread makes about 10 MB of JSON. Each edit sends only its hunks. A position takes a lookup in the rope, so its cost does not grow with the file. |
| Many edits in one frame, for example ⇥ on 200,000 lines | One change per hunk, from the end to the start, in one `didChange`. A transaction with more than 1,000 hunks goes as the full text: rust-analyzer needs about 70 µs per change in a file of 6.4 MB, so 20,000 changes take 1.4 s, and the full text takes 0.01 s. Above 64 MB in the queue: full text (section 1). |
| The server starts again | `didOpen` for each open document with its current text. |

**Watching.** rust-analyzer watches the files itself (`files.watcher: "server"`). Without dynamic registration on our side it would do this anyway [RAcfg]. In client mode it asks to watch every local package, also path dependencies outside the root [RAreload], and our watcher sees only the root. For an open document our text wins over the disk. Look at this again in stage 3, when our index watches files.

## 5. Cargo

- rust-analyzer runs `cargo check` on each save by default (`checkOnSave`), and builds the build scripts and proc macros when it loads [RAcfg].
- Stable Cargo 1.101 locks the whole build folder during a build. Locks per unit exist only behind the unstable flag fine-grain-locking, also in the changelog of 1.103 [CG]. So the check waits for the build of the person, and the reverse.
- `cargo.targetDir: true` gives rust-analyzer the folder `target/rust-analyzer`, "at the expense of duplicating build artifacts" [RAcfg]. `check.command` can be `clippy`. `check.workspace: false` checks only the package of the saved file.
- RustRover runs Cargo Check on the fly by default, with Clippy as the other choice [JRL]. Zed keeps the defaults of rust-analyzer, says that the check on save does not scale to large projects, and has its own setting for a separate target folder [ZR].

**Decision (proposal): check on save with `cargo check` in `target/rust-analyzer`.** Clippy comes later as a setting.

- The person's builds and the check never wait for each other.
- Errors of the borrow checker and of traits come only from cargo; the native diagnostics of rust-analyzer are not enough [RA23126]. RustRover users have these errors by default.
- The cost is disk space for a second set of check results, and a peak of CPU and memory when a build and a check run at the same time. If the peak hurts on 16 GB, set `check.workspace: false` first; keep the check on.

## 6. Trust

- rust-analyzer "assumes that all code is trusted": build scripts, proc macros, `.cargo/config` and `rust-toolchain.toml` can start any program [RAsec].
- RustRover asks before it opens a project: Trust Project, Preview in Safe Mode, Don't Open. Safe Mode turns off the Cargo import, build scripts, macros, rustc, Cargo Check, Clippy and Rustfmt. A checkbox trusts all projects in the parent folder, and a list keeps trusted locations [JPS].
- VS Code turns rust-analyzer off in Restricted Mode, and a parent folder can be trusted [VT]. Zed starts each folder in Restricted Mode without language servers, remembers trust, and can trust a parent folder [ZT].

Rule for stage 2 (proposal):

1. Nothing that the project controls runs before trust: no `rustup which` with its toolchain file, no rust-analyzer, no cargo.
2. When a window opens a Rust project (section 3) that is not trusted, a native question asks:

   > **Trust the project “‹name›”?**
   >
   > rust-analyzer runs the build scripts and procedural macros of this project and its dependencies. They can start any program on this Mac.
   >
   > [Trust Project] [Safe Mode]

   Return chooses Trust Project, and ⎋ chooses Safe Mode. The question comes by itself while the person can be typing, so an answer in the first 700 ms does not count, and the question comes again.
3. Safe Mode: editing, saving and the tree work. The status bar shows "rust-analyzer: Safe Mode". Its popup and the action Trust Project… in the File menu ask the question again. The popup also has Trust All in “‹parent›”…, which asks with the full path of the parent folder. This choice is not in the question that comes by itself: GPUI gives the first focus to a middle button, and Space would trust a folder with many projects. Safe Mode lasts until the window closes.
4. Verstack keeps trusted real paths in `~/Library/Application Support/Verstack/trusted-projects.txt`, one per line. A trusted folder trusts all folders under it.

## 7. The interface of `language`

Rules:

- No LSP type and no GPUI type leaves `lsp`. A position is a byte offset in a snapshot, or a `Point` in a file that is not open.
- Each answer names its `Version`. A drop of the future cancels the question: `lsp` removes it from the queue, or sends `$/cancelRequest`. A late answer is dropped.
- A question never blocks. It gives `NotReady`, `NotSupported` or a future.
- `language` knows nothing of rust-analyzer. `Languages`, a list of services, gives the services for a file. Stage 3 adds our index as a second service, stage 4 gopls and the TypeScript server.

Step 2, in `language` (it depends on `text` and `futures`):

```rust
/// One transaction of a document: an edit, undo, redo or reload.
pub struct Edited { pub before: Snapshot, pub patch: Arc<Patch>, pub after: Snapshot, pub reload: bool }

/// A source of answers about code. Paths are real paths.
pub trait LanguageService: Send + Sync {
    fn name(&self) -> &str; // "rust-analyzer"
    fn handles(&self, path: &Path) -> bool;
    fn status(&self) -> Status;
    /// Wakes when the status changes. Many changes can give one wake.
    fn subscribe(&self) -> futures::channel::mpsc::Receiver<()>;
    fn can(&self, question: Question) -> Can;

    // Cheap: they only queue work.
    // `saved` is the text of the last save or reload (planned with step 3): cargo reads that one.
    fn open(&self, path: &Path, snapshot: &Snapshot, saved: &Snapshot);
    fn edit(&self, path: &Path, edited: &Edited);
    fn saved(&self, path: &Path, snapshot: &Snapshot);
    fn close(&self, path: &Path);

    fn start(&self); // Start and Retry
    fn install(&self); // Install or Install Toolchain: the rustup command of section 2, then start
    fn restart(&self);
    fn stop(&self);
    /// Errors and warnings of the server for the person, once each. `subscribe` also wakes for them.
    fn take_messages(&self) -> Vec<Message>;
    /// Ends the service, slowly for a window or fast for ⌘Q. Ready when no process of it is left.
    fn shut_down(&self, end: End) -> BoxFuture<'static, ()>;
}

pub struct Status { pub state: State, pub progress: Option<Progress>, pub message: Option<String> }
pub enum State {
    NotInstalled(Missing), Installing, Starting, Loading, Ready(Health),
    NotResponding, Failed { reason: String }, Stopped,
}
pub enum Missing { Component { toolchain: String }, Toolchain { toolchain: String }, Program }
pub enum Health { Ok, Warning, Error }
pub struct Progress { pub title: String, pub message: Option<String>, pub percent: Option<u8> }

pub enum Question {
    Diagnostics, Documentation, Declaration, TypeDeclaration, Implementation, Usages,
    HighlightUsages, Completion, ParameterInfo, Format, ContextActions, Rename,
}
pub enum Can { Yes, NotReady, No }

// Used from step 3.
pub type Ask<T> = BoxFuture<'static, Result<Answer<T>, Unavailable>>;
pub struct Answer<T> {
    pub version: Version, // of the document that the question named
    pub value: T,
    pub complete: bool,   // false while the server loads, or when it says that a list is not complete
}
pub enum Unavailable { NotReady, NotSupported, Outdated, Stopped, Failed(String) }
pub struct Place { pub path: PathBuf, pub at: At }
pub enum At {
    Open { version: Version, range: Range<usize> }, // an open document at this version
    Disk { range: Range<Point> },                  // a file that is not open, as it is on disk
}
```

Safe Mode is not a state of the service: `app` creates the service only after trust. `lsp` gives `Launcher::new()` (main thread only), a generic server with a configuration (program, arguments, root, environment, settings, language id, extensions), `rust_analyzer(...)` that builds that configuration with section 2, and `server_text(path)` for debugging (`rust-analyzer/viewFileText`, [RAext]).

Questions of steps 3 to 6. Each method takes the path and the snapshot, and returns an `Ask`.

| Step | Question | More data | Answer | LSP | Traps |
|---|---|---|---|---|---|
| 3 | Diagnostics | | per file: range, severity, message, code, source (rust-analyzer, rustc, clippy), related places, tags "unused" and "deprecated", the full rustc text | pull `textDocument/diagnostic` for the native ones; push `textDocument/publishDiagnostics` for cargo; `workspace/diagnostic/refresh` | rust-analyzer sends both kinds, and a client must handle both [RA23126]. The cargo ones belong to the version of the last save, not to the version in the message. Errors in files that are not open come as `Disk`. The full rustc text is in `data.rendered` [RAfc]. The rules are in [diagnostics.md](diagnostics.md). There, diagnostics are a stream and not an `Ask`. |
| 3 | Documentation (F1) | offset | Markdown, range | `textDocument/hover`; `experimental/externalDocs` for External Documentation | |
| 4 | Declaration (⌘B), Type Declaration, Implementation | offset | places, and the range that was asked | `textDocument/definition`, `typeDefinition`, `implementation`, with link support | Targets in library sources outside the root. Empty answers while the server loads; ask again on `workspace/*/refresh` [RA14048]. |
| 4 | Usages (⌥F7), Highlight Usages | offset, with or without the declaration | places | `textDocument/references`, `textDocument/documentHighlight` | Can be slow in a large workspace: ⎋ must cancel. Not complete while loading. |
| 5 | Completion | offset, typed character | items: label, kind, detail, edit, more edits, sort and filter text; `complete` | `textDocument/completion`, `completionItem/resolve` | The edit range must hold the caret. Snippets `$0` and `${1:x}`. rust-analyzer adds the imports only in resolve, if the client says that it can resolve `additionalTextEdits` [RAcap]. "Not complete" means ask again on the next key. |
| 5 | Parameter Info (⌘P) | offset | signatures, active parameter | `textDocument/signatureHelp` | |
| 6 | Format (⌥⌘L) | the selected lines, or none | edits at the version | none: `lsp` runs the rustfmt of the toolchain itself | `textDocument/formatting` is slow for large changes, silent on failures, and uses edition 2015 while the server loads: [refactor.md](refactor.md), section 2.1. |
| 6 | Context Actions (⌥⏎) | range, diagnostics there | titles, kinds, groups; edits on choice | `textDocument/codeAction`, `codeAction/resolve`; extensions `snippetTextEdit`, `codeActionGroup` [RAext] | Most actions need a resolve for their edits; the fixes of diagnostics come with them. Edits name document versions. [refactor.md](refactor.md), section 3. |
| 6 | Rename (⇧F6) | offset, new name | range and old name; then edits per document with versions, and file renames | `textDocument/prepareRename`, `textDocument/rename` | A rename of a module renames its file, and the server does not look if the target exists. Declare `documentChanges` and resource operations, not `willRename`. One transaction in all files (D7). [refactor.md](refactor.md), sections 4 to 6. |

## 8. Tests

Each test names the mistake that it finds (skill `testing`).

1. **Sync, a property test without a process.** Random texts with Cyrillic, emoji, `\r` and empty lines. Random transactions with many hunks, at the end, across lines, with empty text. The test applies the changes of `lsp` to a `String` with its own small function from the LSP rules, in UTF-8 and UTF-16, and compares with the document. Mistake: a wrong order or column, a silent desync (section 4).
2. **Framing on bytes.** A message split at each byte, two messages in one read, an extra header, a body of 20 MB, a broken header. Mistake: a lost message, a panic or a huge allocation.
3. **A fake server over a pipe pair** (`std::io::pipe`). The client takes any pair of reader and writer, not only a child. Mistakes it finds: no `$/cancelRequest` after a drop, or a late answer that is not dropped; a deadlock when the fake writes 20 MB without reading; a server request (`workspace/configuration`, `window/workDoneProgress/create`) without an answer; a waiting question that never ends when the output ends; a wrong restart count (with a test clock, no sleep).
4. **One process test.** The test binary starts itself again as a fake server. The fake starts its own child and does not answer `shutdown`. After `shut_down`, neither process exists. Mistake: orphans, or a close that hangs. Short timeouts keep it under 1 s.

Do not test the real rust-analyzer in `mise run check`: it needs the component, takes seconds and can download `rust-src`. Do not test the JSON of each message: gen-lsp-types and rust-analyzer share it. The real server is a check by hand below.

## 9. Measured

rust-analyzer 1.101.0 (4fe83d837) on this repository (GPUI, 15,900 lines of our own code), 10 cores, 16 GB:

| What | Result |
|---|---|
| Answer to `initialize` | 50 ms; it chose `utf-8` |
| Ready, first start | 35 s, of which 19 s build scripts and proc macros |
| Ready, later starts | 11 s |
| First question after Ready | 0.85 s |
| Later questions | definition and references 1 ms, completion 40 ms (235 items, 117 KB) |
| Memory (footprint) | 4.7 GB at the peak of the start, 3.5 GB after 30 s without work |
| `cargo check` on save | 30 s the first time, 0.5 s without a change |
| Its own target folder | 773 MB |
| End | exit code 0 about 1 s after `shutdown` and `exit` |

- **Memory.** Without `cachePriming` the footprint is about 1.4 GB smaller, but the first answer comes after 25 s and not after 11 s. We keep `cachePriming` on. macOS compresses the memory of an idle server, so RSS shows far less than the truth. Two windows of one project cost twice; one server for both needs one process for all windows, and that is Later.
- **Traps.** The server sends requests without the member `params` (`workspace/diagnostic/refresh`). A check can begin, end, begin and end within 200 ms.
- **rustup.** `RUSTUP_AUTO_INSTALL=0 rustup which rust-analyzer` works as section 2 says: "toolchain '1.90.0-aarch64-apple-darwin' is not installed", or "unknown binary 'rust-analyzer' in toolchain '1.99.1-aarch64-apple-darwin'", each with exit code 1.

## Contract

- `language`: the types and the trait of section 7, and `Languages`. No GPUI.
- `lsp`: the client. It depends on `language`, `text`, `gen-lsp-types = "=0.11.0"`, `serde`, `serde_json` with `raw_value`, `futures`, `rustix` with `process` (kill a process group) and `log`. No GPUI, no tokio, no async-lsp.
- `editor`: `Buffer` emits an event for each transaction (edit, undo, redo, reload) with the snapshot before, the patch and the snapshot after. The snapshot before is a clone before the change, at a constant cost.
- `app`: the `Launcher` at program start; the trust question and its file; the environment; one service per project window; `open`, `edit`, `saved`, `close` with real paths; the status bar, its popup and notifications; the end of section 3 at a close and at ⌘Q; a hidden action "Compare Text with rust-analyzer" that compares `server_text` with the document.
- `text` and `project`: nothing new.

## Done when

Start Verstack with `mise run dev <path>`, unless a check says otherwise.

1. **Trust.** Open this repository for the first time: the question shows. Safe Mode: editing works, and `pgrep -x rust-analyzer` finds nothing. Trust Project: the status bar shows starting, then the progress titles, then the icon. Start again: no question.
2. **Dock.** `open target/Verstack.app` on this repository: the server starts, so the environment rule works.
3. **Not installed.** In a new crate, run `printf '[toolchain]\nchannel = "1.90.0"\n' > rust-toolchain.toml` and open it: "The toolchain 1.90.0 of this project is not installed." No download starts by itself.
4. **Sync.** Type, paste a large block, undo, redo, edit in two views, run `git checkout` on an open file, press ⇥ on all lines of a crate file with 200,000 lines. After each, "Compare Text with rust-analyzer" says that the texts are equal. Typing stays smooth while the server loads.
5. **Check.** Save a file: the status bar shows the check, and `target/rust-analyzer` exists. While it runs, `cargo build` in the terminal does not wait for a file lock.
6. **Crash.** `pkill -x rust-analyzer`: a new server starts, and the texts compare equal. Three kills within 3 minutes: Failed and one notification. Restart works.
7. **Hang.** `pkill -STOP -x rust-analyzer`, then type and save: after about 30 s "not responding". Restart: one new server runs, and the stopped one is gone.
8. **End.** Close the window: within 3 s neither `rust-analyzer` nor `cargo metadata` nor the proc macro server runs. ⌘Q while the server loads: the same within 1 s; a `cargo check` that ran can end later by itself. `pkill -9 -x verstack`: rust-analyzer ends within 2 s.
9. **No Rust.** `/tmp/vs` of window.md: no status bar item, no server.

## Decisions

| # | Decision |
|---|---|
| 1 | Our own client with three threads per server, no async runtime; types from `gen-lsp-types =0.11.0`. |
| 2 | JSON and position conversion never on the UI thread; a message has at most 256 MB; above 64 MB in the queue, full text. |
| 3 | Find the server: `VERSTACK_RUST_ANALYZER`, then `rustup which` without auto install, then `PATH` without the rustup proxy. Never download a server. |
| 4 | Not started in a terminal in the project: take the environment of the login shell in the project root, at most 10 s, without `RUSTUP_TOOLCHAIN`. |
| 5 | One server per trusted Rust project window, started when the window opens. |
| 6 | States in a new status bar, progress from `$/progress` and `experimental/serverStatus`. |
| 7 | Restart at once after a crash; Failed at the third crash in 3 minutes. A hang shows Not responding; only the person restarts. |
| 8 | Own session. Close: `shutdown` 2 s, `exit` 1 s, then kill the group. ⌘Q: `exit`, 100 ms, kill. |
| 9 | Incremental sync from one event per transaction, hunks from the last to the first. Full text for a document with `\r`. |
| 10 | UTF-8 positions, UTF-16 as the fallback. |
| 11 | rust-analyzer watches the files. A reload sends `didChange` and, after 500 ms, one `runFlycheck`. |
| 12 | Check on save with `cargo check` in `target/rust-analyzer`; Clippy later. |
| 13 | Trust before any code of the project runs; Safe Mode for the window; trusted folders in a file. |
| 14 | No server for a window without a project in stage 2. |

## Sources

- [AL] async-lsp 0.2.4: https://crates.io/crates/async-lsp, source `src/lib.rs` (`MainLoop`, `PeerSocket::request`); issues [AL13](https://github.com/oxalica/async-lsp/issues/13), [AL28](https://github.com/oxalica/async-lsp/issues/28), PR [AL27](https://github.com/oxalica/async-lsp/pull/27); [AL14](https://github.com/oxalica/async-lsp/issues/14) shows UTF-8 with rust-analyzer.
- [LT] lsp-types: https://crates.io/crates/lsp-types, https://github.com/gluon-lang/lsp-types. GPUI Kit: `gpui-component-1.1.0/Cargo.toml` depends on `lsp-types 0.97.0`.
- [GT] gen-lsp-types 0.11.0: https://crates.io/crates/gen-lsp-types, https://github.com/ribru17/gen-lsp-types. [RA22115] https://github.com/rust-lang/rust-analyzer/pull/22115.
- rust-analyzer, https://github.com/rust-lang/rust-analyzer at `17eb5691cf`: [RAcap] `crates/rust-analyzer/src/lsp/capabilities.rs`; [RAutil] `src/lsp/utils.rs`; [RAfp] `src/lsp/from_proto.rs`; [RAnotif] `src/handlers/notification.rs`; [RAml] `src/main_loop.rs`; [RAcmd] `src/command.rs`; [RAreload] `src/reload.rs`; [RAfc] `src/diagnostics/flycheck_to_proto.rs`; [RAle] `crates/vfs/src/line_endings.rs`; [RApm] `crates/project-model/src/lib.rs`; [RAbd] `crates/project-model/src/build_dependencies.rs`, `cargo_workspace.rs`; [RAsys] `crates/project-model/src/sysroot.rs`; [RAext] `docs/book/src/contributing/lsp-extensions.md`; [RAcfg] `docs/book/src/configuration_generated.md`, `src/config.rs`; [RAconf] `docs/book/src/configuration.md`; [RAsec] `docs/book/src/security.md`.
- rust-analyzer issues: [RA23126](https://github.com/rust-lang/rust-analyzer/issues/23126), [RA14048](https://github.com/rust-lang/rust-analyzer/issues/14048), [RA14351](https://github.com/rust-lang/rust-analyzer/issues/14351), [RA23048](https://github.com/rust-lang/rust-analyzer/issues/23048).
- [RU] rustup, https://github.com/rust-lang/rustup: `src/cli/rustup_mode.rs` (`which`), `src/toolchain.rs` (the fallback of the proxy), `src/config.rs`, `CHANGELOG.md` (1.28.1); [RU3846](https://github.com/rust-lang/rustup/issues/3846).
- [CG] Cargo changelog: https://doc.rust-lang.org/nightly/cargo/CHANGELOG.html (`-Zfine-grain-locking`).
- Zed docs: [ZR] https://zed.dev/docs/languages/rust, [ZE] https://zed.dev/docs/environment, [ZT] https://zed.dev/docs/worktree-trust. Issues: [Z58166](https://github.com/zed-industries/zed/issues/58166), [Z34965](https://github.com/zed-industries/zed/issues/34965), [Z12589](https://github.com/zed-industries/zed/issues/12589).
- JetBrains: [JPS] https://www.jetbrains.com/help/rust/project-security.html, https://www.jetbrains.com/help/idea/project-security.html; [JRL] https://www.jetbrains.com/help/rust/rust-external-linters.html; [JL] https://plugins.jetbrains.com/docs/intellij/language-server-protocol.html.
- VS Code: [VT] https://code.visualstudio.com/docs/editing/workspaces/workspace-trust and `editors/code/package.json` of rust-analyzer (`untrustedWorkspaces`); [VL] `client/src/common/client.ts` of https://github.com/microsoft/vscode-languageserver-node (restarts, 2 s stop); [VC] https://code.visualstudio.com/docs/supporting/faq (shell environment, 10 s).
- LSP 3.17: https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/

**Not found or not checked:**

- While rust-analyzer loads, `rust-analyzer/viewFileText` can give an empty text for about a second. The compare action asks again.
- We read rust-analyzer master. The component of 1.101.0 is some weeks older. Check in the first run: the answer to `initialize` names `utf-8`, and the parts of section 4 behave as written.
- Whether the native question of GPUI can give ⎋ to a button "Safe Mode".
- The target folder of Cargo Check in RustRover is not documented. We did not run RustRover or Zed.
- Which settings `rust-analyzer.toml` supports today. For this repository, the check of rust-analyzer runs outside `scripts/heavy`.
- We did not read helix: its docs and issues gave nothing that the sources above do not have.
