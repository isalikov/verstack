# Git status

Row "Git status" of the [roadmap](../ROADMAP.md). File names show which files differ from the last commit. Marks beside the line numbers show which lines are added, changed and deleted. The marks follow the text in the editor also before a save.

State: accepted, not built. The lead accepted the ten proposals on 2026-12-29. The two questions at the end are open with the owner; until an answer comes, the proposals of this file count.

Marks: **Proposal**: our decision, not a fact of another product. **Later**: not in this row. Codes in square brackets point to "Sources". [M] is our measurement on 2026-12-28 and 2026-12-29 on an M2 Pro, with scratch programs outside this repository. During some runs other builds loaded the computer (load average 40 to 48), so we give ranges and the lowest of three runs.

## Purpose

The person sees what they changed since the last commit, without a terminal and without a second window. A collapsed folder tells where the changes are. A mark at a line tells what changed there, also before a save. Typing never waits for Git. The person's own `git` in the terminal never fails because of Verstack.

## Closed decisions

These came from the owner and the lead with the brief.

1. The comparison is with the last commit (HEAD). Staged and not staged changes look the same.
2. The colours are those of One Dark Pro. There is no light theme.
3. This row only shows. Commit, branches and history are stage 3.
4. Second step, after the display: a click on a mark opens a small view with the old text, and a button puts it back. This is an edit in the editor, unsaved, with undo (principle 5 of [PRODUCT.md](../PRODUCT.md): only the person saves).
5. The marks follow the text in the editor also before a save.

## 1. What other products do

- **JetBrains IDEs** colour file names by status: added, modified, unversioned, ignored, merged with conflicts, deleted, renamed, and more [JBF]. An option colours folders that contain changed files [JBC]. The gutter shows modified, added and deleted lines. A click on a mark shows the previous text, with buttons to roll back and to show the diff [JBF]. Rollback has the key Ctrl+Alt+Z on the default keymap [JBF].
- **VS Code** colours file names and shows marks in the gutter, on the scrollbar and on the minimap [VSS]. The gutter bar is 3 px wide by default, and a setting allows 1 to 5. By default the bar of changed lines has a pattern, and the bar of added lines is solid. A click on a bar opens the old text inline [VSC]. Status lists at most 10,000 changes by default [VSG].
- **Zed** shows bars for added, modified and deleted lines in the gutter, compared with HEAD by default. Their width follows the font size. The scrollbar shows the same marks. The project panel shows status colours by default; tabs do not [ZS].
- **Sublime Text** follows each edit with an incremental diff. By default it compares with the index, and a setting compares with HEAD [STI]. A folder shows the badge of the strongest status inside it. Ignored names have a lower opacity [STG].
- **One Dark Pro 3.20.7** for VS Code sets the line marks: added `#109868`, modified `#948B60`, deleted `#9A353D`, the same on the scrollbar and on the minimap. Of the file name colours it sets only ignored, `#636b78` [ODP]. A VS Code user with this theme sees the VS Code defaults for the other names: modified `#E2C08D`, untracked `#73C991`, conflict `#e4676b` [VSG].

## 2. What the person sees (proposal)

The owner sees a picture of this section before the interface is built. The picture is not in the repository.

### 2.1 File names

The colour shows the state of the file against HEAD. It applies to the name in the Project tree, in tabs, and in the file rows of the Find and Problems tool windows.

| State | Meaning | Colour | From |
|---|---|---|---|
| changed | the file is in HEAD and its text differs | `#e2c08d` | VS Code default, seen with One Dark Pro [VSG] |
| new | the file is not in HEAD: untracked, added, or added with intent | `#73c991` | VS Code default for untracked [VSG] |
| in conflict | a merge left the file unresolved | `#e4676b` | VS Code default [VSG] |
| ignored | the rules of `.gitignore` match it, and the index does not have it | `#636b78` | One Dark Pro [ODP] |
| no colour | the text equals HEAD | the normal colour | |

All four colours are new keys in the `verstack` object of the theme file, as [theme.md](theme.md) requires: `git_changed`, `git_new`, `git_conflict`, `git_ignored` (proposal).

- **Open files follow the editor.** For an open document, the colour comes from its text, as the marks do (closed decision 5). An unsaved edit makes the name "changed" at once. An undo back to the HEAD text removes the colour, also while the disk differs. Files that are not open take their state from Git.
- **A folder** takes the strongest state inside it: in conflict, then changed, then new. A deleted tracked file makes its folder "changed", because nothing else in this row shows it. An ignored folder has the ignored colour. A folder is coloured also when it is collapsed, because then it hides its files. Sublime Text uses the same rule of the strongest state [STG].
- **A deleted file** is not in the tree. Its tab already shows the name struck through ([window.md](window.md), "Marks"). Git adds no colour to it.
- **A staged rename** is "changed", and its marks compare with the text at the old path. A rename without `git mv` is a deleted file and a new file.
- **The unsaved dot** keeps its place after the name and its own colour, the foreground. It never takes the Git colour. Thus the two facts read apart: the colour says "differs from the last commit"; the dot says "differs from the disk". This holds in tabs, in the tree and on collapsed folders.
- **Other tab marks win.** A disk conflict ([window.md](window.md)) keeps its warning mark and the warning colour `#d19a66` of the name, because the person must act on it now. The Git colour `#e2c08d` is too near to it to show both. Italics of the preview tab, the lock and the error mark of a failed save combine with the Git colour.

### 2.2 Marks beside the numbers

Facts of our gutter (`crates/editor/src/element.rs`): it is `cell × (digits + 3)` wide, where a cell is the width of `m`. The numbers end 2 cells before the text. At 13 pt a cell is about 7.8 pt, so the gap is about 15.6 pt. There are no fold icons yet.

- **Place:** in the gap after the numbers, 4 pt after the end of the numbers. The gutter keeps its width, so the text never moves when the first mark comes. Fold icons, when they come, take the right part of the gap (Later).
- **Added lines:** a solid bar 3 pt wide over the full height of the lines, in `#109868`.
- **Changed lines:** a bar 3 pt wide with horizontal stripes, 2.5 pt of colour and 1.5 pt of space, in `#948b60`. The two colours have almost the same lightness (relative luminance 0.24 and 0.26 [M]). Without the stripes, a person who does not see green well cannot tell them apart. VS Code also uses a pattern for changed lines by default [VSC].
- **Deleted lines:** a triangle 6 pt wide and 8 pt high, which points right, in `#9a353d`. Its centre is on the border between the two lines around the deleted lines. Lines deleted above line 1 show the lower half at the top edge of line 1. Lines deleted after the last line show the upper half at its bottom edge.
- **Hover and click:** the target is the whole gap between the numbers and the text, over the lines of the mark. On hover the bar becomes 5 pt wide. A click opens the view of section 2.4. JetBrains users asked for marks that are thicker and nearer to the text [IJPL43556].
- **Other things in the gutter:** the caret line paints under the marks, as now. The number of the caret line keeps its colour. Problems have no gutter icons today; their waves and stripe marks do not change.
- **Theme keys:** `git_line_added`, `git_line_changed`, `git_line_deleted` in the `verstack` object, with the values of One Dark Pro above.

### 2.3 Scrollbar and minimap

- **Scrollbar:** a lane 2 pt wide at the left edge of the track. Today problem marks use x 2 to 8 of the 10 pt track (`element.rs`), so the two never cover each other. A mark is as tall as its lines on the track scale, and at least 2 pt. A deletion is 2 pt tall. The marks paint over the thumb, as problem marks do.
- **Minimap:** a bar 2 pt wide at x 1 to 3, inside the left pad of 4 pt (`crates/editor/src/minimap.rs`). Each line is 2 pt, as the blocks are. The marks paint last, so no other mark of [minimap.md](minimap.md), section 3, hides them.
- **Tooltips:** none in this row (Later).

### 2.4 The old text (second step)

- A click on a mark opens a small view under its last line. It shows the HEAD lines of the hunk in the editor font, on a band of the deleted colour at 25%. For an added hunk it says "These lines are new." Above it: "Line ‹n› in the last commit."
- **Restore** replaces the lines of the hunk with the HEAD lines. It is one edit in the editor, unsaved, and ⌘Z takes it back. **Close** and ⎋ close the view.
- ⌥⌘Z restores the hunk at the caret without the view. It is the macOS form of the JetBrains key [JBF].
- The view closes when its hunk changes or goes away.

## 3. How we ask Git

### 3.1 Three ways, measured [M]

Versions: the `git` program 2.98.0 from Homebrew and 2.39.5 from Apple; `gix` 0.91.0 with the features `status`, `sha1` and, where named, `parallel`; `git2` 0.22.0 with its own libgit2 2.0 built in. Large repository: a shallow clone of `rust-lang/rust` at commit 543beefeb, 65,761 files, 483 MB of files and 60 MB of `.git`. We removed it after the measurements. Small repository: a copy of this one, 209 files.

| | `git` program | gix | git2 |
|---|---|---|---|
| License | GPL-2.0, a separate process | MIT or Apache-2.0 | MIT or Apache-2.0; libgit2 is GPL-2.0 with a linking exception [L2] |
| Size added to the program | 0 | 4.4 to 4.6 MB | 0.9 MB |
| Clean release build of a test program | 0 | 36 s, 114 s of processor time | 14 s, 27 s of processor time, needs a C compiler |
| Status, small repository | 25 to 37 ms (Apple: 28 to 49) | 7 to 13 ms; 7 ms with `parallel` | 2 to 4 ms |
| Status, large, clean | 231 to 250 ms; first run 649 ms | 461 to 576 ms; 191 to 270 ms with `parallel` | 487 to 536 ms |
| Status, large, 10 changed and 1,000 new files | 234 to 294 ms | 449 ms; 147 to 164 ms with `parallel` | 445 to 462 ms |
| Status, large, after `touch` of all files, no index write | 3.4 to 7.8 s | 1.0 to 4.5 s with `parallel` | 18.7 to 20.0 s |
| Most memory, large | about 30 MB | 191 MB; 125 MB with `parallel` | 111 MB |
| HEAD text of one file of 645 KB | 10 to 45 ms per process; 0.95 ms with one `cat-file --batch` process | 0.39 ms | 1.6 ms |

How complete each is for status. "Tested" means a scratch repository of that kind [M].

| | `git` program | gix | git2 |
|---|---|---|---|
| Line ends and `.gitattributes` | yes | yes [GXS] | yes |
| Filter programs, as Git LFS uses | runs them (tested) | runs them only from trusted config (tested) | none (tested) |
| Linked worktrees | yes (tested) | yes (tested) | yes (tested) |
| Submodules | yes, with a child process each | yes [GXS] | yes |
| Sparse checkout | yes (tested) | yes (tested) | wrong: 179 files reported changed (tested) |
| Sparse index | yes (tested) | error "cannot diff indices that contain sparse entries" (tested) | error "unsupported mandatory extension: 'sdir'" (tested) |
| Split index | yes (tested) | yes (tested) | error "unsupported mandatory extension: 'link'" (tested) |
| SHA-256 | yes (tested) | needs the feature `sha256`; not tested | yes (tested) |
| reftable | yes (tested) | error "the reference at HEAD could not be decoded" (tested) | yes (tested) |
| Partial clone | fetches missing objects over the network unless told not to [GC] | never fetches [GXS] | no support [L2] |
| `core.fsmonitor` | runs it (tested) | status does not use it [GXS] (tested) | no support [L2] |
| Without Git on the computer | missing; on a Mac without the Command Line Tools, `/usr/bin/git` asks to install them [VSGT] | works | works |

VS Code avoids the dialog: before it runs `/usr/bin/git`, it runs `xcode-select -p`, and exit code 2 means that the tools are missing [VSGT].

### 3.2 Decision (proposal)

**gix in our process**, with the features `status`, `sha1` and `parallel`. Verstack starts no `git` program in this row.

- It is the fastest on the large repository with `parallel`, and it starts no process for each question.
- It works on a Mac without Git.
- The switches of section 4 are in our hands, not in the configuration of the repository.
- Its diff crate comes with it, so the lines of section 6 need no new dependency.

What it costs: about 36 s more in a clean build and about 4.5 MB in the program. Repositories with reftable or a sparse index give an error. Then the window shows once: "Git status is off: this repository uses ‹reftable / a sparse index›, which Verstack cannot read yet." It never shows wrong colours. SHA-256 repositories get the same message until we add the feature `sha256`.

This answers the open question "Git" of [ARCHITECTURE.md](../ARCHITECTURE.md) for reading. Stage 3 writes: commit, checkout, hooks, signatures and passwords. gix does not run hooks yet [GXS], so stage 3 decides then whether writes go through the `git` program.

git2 is out. It writes the index during status unless told not to (section 4). It reads one file at a time: 19 s above. It fails on split and sparse indexes.

## 4. Safety

[language-server.md](language-server.md), section 6, promises that a project that is not trusted starts nothing of its own. The trust question comes only for Rust projects. So Git status must keep the promise in every project, also with no question.

### 4.1 What runs, measured [M]

A scratch copy had these settings in `.git/config`: `core.fsmonitor` set to a script, a filter with clean and smudge programs, a long-running filter process, a `textconv` program, and `core.hooksPath` with a `post-index-change` hook. `.git/info/attributes` selected the filters. Each program wrote a line to a log. Before each call we touched two tracked files, so that Git had to read their content.

| Call | Index written | Programs that ran |
|---|---|---|
| `git status` | yes | fsmonitor, clean filter, hook |
| `git --no-optional-locks status` | no | fsmonitor, clean filter |
| the same with `-c core.fsmonitor=false` | no | clean filter |
| the same with `-c filter.‹name›.clean=` (and smudge, process) for each filter name in the config | no | none; but `filter.‹name›.required=true` makes status fail |
| the same with `--attr-source` set to an empty tree | no | clean filter (`.git/info/attributes` still applies) |
| `git cat-file blob` and `git cat-file --batch` | no | none |
| `git cat-file --filters` | no | smudge filter |
| `git --no-optional-locks -c core.fsmonitor=false diff HEAD` | **yes** | clean filter, hook |
| gix, full trust (the default for a repository of the same owner) | no | clean filter |
| gix, reduced trust | no | none from `.git/config`; a filter from the person's global config ran |
| gix, reduced trust, and no config section trusted for programs | no | none |
| git2, default options | **yes** | none |
| git2, with the index update turned off | no | none |

A snapshot of `.git` before and after showed no new or changed file for gix and for `git --no-optional-locks -c core.fsmonitor=false status`. Plain `git status` changed `.git/index`.

So `--no-optional-locks` does not stop a write by porcelain `git diff` in 2.98.0. The git-status manual names the background write and the option against it [GS]. The git manual: the option equals `GIT_OPTIONAL_LOCKS=0`, and `--no-lazy-fetch` stops fetches from a promisor remote [GC].

### 4.2 Rules (proposal)

1. **No Git program.** Only gix, in our process.
2. **Trust nothing that runs.** Open each repository with reduced trust and with a filter that trusts no config section for programs. Then no filter program of any config runs, also not the person's own Git LFS: its clean step writes into `.git/lfs`. Line ends and other built-in conversions still apply. gix accepts an index with a null checksum also without the setting that allows it [GXI], so this costs nothing.
3. **Never write.** We never ask gix to write the index, and we take no lock. Git replaces the index by a rename, so a read sees the old file or the new one.
4. **No `textconv`, no external diff.** We read HEAD text as stored and diff it ourselves (section 6).
5. **No hooks, no fsmonitor, no network.** gix status runs no hooks, does not ask an fsmonitor, and does not fetch missing objects [GXS]. A missing HEAD object only means no marks for that file.
6. **A repository of another owner** gets no status, unless `safe.directory` in the person's own config names it. Git refuses even to parse the config of such a repository [GCF]. The window shows once: "Git status is off: this repository belongs to another user."
7. **A hostile repository** can be very large. Status runs on a background thread, one at a time. An error or a panic there turns status off for that repository, with the message of section 3.2.

The price of rule 2: a file under a filter, such as Git LFS, can show "changed" after a `touch`, until the person's own `git status` refreshes the index. With rules 1 to 7, a trusted and an untrusted project use one path.

## 5. When it is new (proposal)

Facts of the watcher (`crates/project/src/lib.rs`): it watches the root with all its content, and reports paths in batches every 100 ms. More than 1,000 paths in one batch become "everything". It reports paths under `.git` too.

| Event | What tells us | What runs |
|---|---|---|
| An edit in the editor | the document | the line diff of that document (section 6); no Git call |
| A save, or a change by another program | the watcher | one status of the repository |
| `git add`, `git restore --staged` | `.git/index` [M] | one status |
| `git stash`, `git stash pop` | `.git/index`, `.git/refs/stash`, `.git/logs/…`, `ORIG_HEAD` [M] | one status |
| `git branch`, `git tag`, `git pack-refs` | `.git/refs/…`, `.git/packed-refs` [M] | one status |
| `git reset` | the branch file, `.git/index`, `ORIG_HEAD` [M] | one status, and new HEAD texts |
| commit, checkout | `.git/HEAD`, the branch file, `.git/index` [GL] | one status, and new HEAD texts |
| rebase, merge, cherry-pick | the above, plus `rebase-merge/` or `rebase-apply/`, `MERGE_HEAD`, `CHERRY_PICK_HEAD` [GXR] [GM] [GCP] | see "Long operations" |

- **Which paths count.** Any path under the Git folder, except `objects/`, `logs/`, `fsmonitor--daemon/` and names that end in `.lock`. Without this rule, the cookie files of Git's own fsmonitor start a status, which makes the next cookie, without end [HG58]. Our reads make no files in `.git`, so they start nothing.
- **The Git folder outside the root.** If the project is a folder inside a repository, or a linked worktree, `project` also watches that Git folder.
- **`index.lock` exists:** Git writes now. Wait for its removal, at most 1 s, then read anyway.
- **One status at a time** for each repository. A change during a run asks for one more run after it.
- **Long operations.** A rebase, a merge or a cherry-pick leaves `rebase-merge/`, `rebase-apply/`, `MERGE_HEAD` or `CHERRY_PICK_HEAD` in the Git folder; gix reads the same names [GXR]. While one exists, status runs at most once each second, and once more when they go away. A rebase of 1,000 steps then costs one read each second. It never waits for Verstack, because we take no lock. We did not measure such a rebase: the guard of this session lets only the lead run `git commit` and `git checkout`.
- **A safety net:** one status when the window becomes active. Zed users saw old branch names and colours after work in a terminal [Z13176].
- **How soon:** in a small repository the colour changes about 0.1 to 0.2 s after a save: 100 ms of batching and about 10 ms of status. In the large one, 0.25 to 0.5 s.

## 6. The lines (proposal)

### 6.1 The HEAD text

When a file opens, and when HEAD changes, a background job reads the HEAD text of its path through gix: 0.39 ms for 645 KB [M]. The document keeps it, read-only, with the id of HEAD.

### 6.2 The diff

Measured on a Rust file of 200,000 lines (8.0 MB), the lowest of three runs, in ms [M]:

| Change | imara-diff 0.2.0, Histogram | the same, HEAD side kept | gix-imara-diff 0.3.4, Histogram, HEAD side kept | similar 3.3.0, Myers | similar 3.3.0, Histogram | similar 2.7.0, Myers, deadline 1 s |
|---|---|---|---|---|---|---|
| one letter in one line | 11.9 | 5.6 | 5.4 | 1.5 | 1.5 | 1.9 |
| 100 edits over the file | 34.9 | 27.8 | 28.3 | 13.0 | 134 | 16.6 |
| 5,000 lines pasted | 15.0 | 5.5 | 6.3 | 1.5 | 1.5 | 1.9 |
| every line changed | 42.2 | 43.5 | 26.9 | 140 | 141 | 1,000: stopped by its deadline |

"HEAD side kept" means that the interned lines of the HEAD text stay between runs, and only the new text is read again. A split of the new text into lines costs about 4 ms of this.

- **Algorithm:** Histogram of the imara-diff copy that gix uses, gix-imara-diff 0.3.4 (Apache-2.0), with the HEAD side kept. gix gives it, so no new crate. It is the fastest in the worst case and fast enough in the others. similar 3.3.0 is faster for small changes but 5 times slower when much changes. similar 2.7.0, which `text` uses now for reloads, gives up after its 1 s deadline.
- **Thread:** a background job for each document. Each result has the version of its snapshot (D4 of [ARCHITECTURE.md](../ARCHITECTURE.md)). Only the newest version runs; an older run that ends late is dropped.
- **When:** after each edit, with no pause. A small change costs about 6 ms at 200,000 lines, the worst case 27 to 45 ms in our runs. Both are far below the time between two keys.

### 6.3 Marks between two diffs

The hunks are anchors (D11): a sorted list with a version, which moves through each edit. Until the next diff comes:

- An edit inside a hunk, or at its edge, makes the hunk larger.
- An edit on a line without a mark marks that line "changed" at once; new lines are "added". The next diff corrects it, for example after an undo.

So a mark never lags behind the text and never jumps to a wrong line.

### 6.4 Limits and odd texts

- **No marks** above 500,000 lines or 32 MB, and when one diff takes longer than 500 ms. The file keeps its colour. There is no banner: the marks are a help, not the work.
- **Line ends.** Our text has LF where the file had CRLF on each line ([editor.md](editor.md), "Line ends"). HEAD can hold CRLF or LF. The diff compares lines without one final CR on both sides. A file that only changed its line ends is "changed" by Git and has no marks.
- **Not text:** no marks when either side has a NUL byte in its first 8,000 bytes. gix uses the same rule [GXD]. Also no marks when `.gitattributes` unsets `diff` for the path [GA].
- **Not valid UTF-8 in HEAD:** the lines compare as bytes.

## 7. Cases (proposal)

| Case | What the person sees |
|---|---|
| No repository | no colours, no marks, no message |
| The project is a folder inside a repository | Verstack looks up from the root. A repository whose work tree is the home folder or above it does not count, because people keep dotfiles there. VS Code asks by default before it uses a repository in a parent folder [VSG]. Status covers only the project folder. |
| Several repositories inside the project | Each folder with its own `.git`, found by the status walk, gets its own status, up to 20 for each window. The outer repository does not colour it. |
| A submodule | as a repository of its own; its folder is also "changed" when its commit differs from the one in HEAD |
| A new repository without a commit | everything is "new"; no marks (gix works with an unborn HEAD [M]) |
| A new file, also after `git add -N` | "new"; no marks, because a bar along each line says no more than the colour |
| A renamed file | section 2.1 |
| Ignored but tracked | Git tracks it, so it is not ignored. The ignore rules apply only to paths that the index does not have. |
| A link | The link takes the state of the link in Git. Its document shows the text of the real path, and the marks compare with the HEAD text of that path, if a repository has it. |
| Not text | the colour; no marks (section 6.4) |
| A merge with conflicts | "in conflict" on the file and up its folders. The marks compare with HEAD, so the conflict markers show as added lines. |
| A very large untracked folder | Status reports the folder once, and each row under it is "new". With 1,000 new files in 10 folders, status of the large repository took 147 to 164 ms, no more than without them [M]. |
| Ignored folders such as `target` | Only rows that the tree shows ask the ignore rules. Status never walks into them. |
| reftable, sparse index, SHA-256 | the message of section 3.2 |

## 8. What breaks in other products

| Issue | What happened | What we do |
|---|---|---|
| [Z13176] | Branch and diffs stayed old after work in a terminal (163 comments). | Watch `.git` (section 5), and a status when the window becomes active. |
| [Z52265] | Zed left `index.lock`, and the `git` of the person failed. | We take no lock and write nothing. |
| [Z58069] | For a moment all files showed as changed; a commit at that moment emptied a repository. | Keep the old state until a new status is complete; never show a partial one. |
| [Z29248] | A rebase in the terminal was slower while Zed had changed files open. | Reads only, at most one each second during a rebase. |
| [VS134921], [VS196807] | Colours updated late, or only after Refresh. | Section 5. |
| [VS11918], [VS46934] | Refresh during a rebase in the terminal made `index.lock` errors. | No writes, no locks. |
| [VS177773] | A refresh each 5 s ran a status of 862 ms. | A status only after a change, one at a time. |
| [IJPL2188] | Changes from outside showed only after a refresh of the file system (101 votes). | The watcher, and the safety net. |
| [IJPL250731], [IJAI9028] | Git processes without end; with 145 submodules, about 330 processes each second. | No process at all; submodules read in our process, one status at a time. |
| [IJPL245415], [IJPL76250] | "Git is not installed" by mistake; a check that waited 30 s. | We do not need Git. |
| [IJPL43556], [IJPL996] | Gutter marks too thin and too far from the text; a gutter too wide. | 3 pt near the numbers, a wide click target, no extra width. |
| [CN13614], [KC17234] | Tools ran `git status` and so ran a `core.fsmonitor` command of a repository. | Rules 1 and 5 of section 4.2. |
| [CC112392] | A tool turned off the fsmonitor of a large repository and scanned the full tree on each poll. | We poll nothing; the watcher tells us. Status of the large repository costs about 0.2 s. |
| [HG58] | fsmonitor cookie files in `.git` started a status without end. | Section 5, "Which paths count". |

## First step and later

| Later | What the person loses |
|---|---|
| The view of section 2.4 | in step 1, the old text needs a terminal |
| Tooltips on marks and names | must open the view or a terminal to read the state |
| Next and previous change keys | scrolls to the next mark |
| Compare with a branch other than HEAD | sees only the changes since the last commit |
| Staged and unstaged in different looks | sees both as one (closed decision 1) |
| Ignored files out of search | ignored files show in search results |
| reftable, sparse index, SHA-256 | no Git status in such repositories |
| Branch name in the status bar, commit, history | stage 3 |

Step 1 is sections 2.1 to 2.3 and 3 to 7. Step 2 is section 2.4.

## Contract

**New crate `verstack-git`** (proposal), a layer above `project` and below `syntax` in [ARCHITECTURE.md](../ARCHITECTURE.md). It has no GPUI. It uses `project` and `text`. It owns gix and all its options.

- Find the repositories of a project root: up from the root with the home-folder rule, and nested ones from the status walk.
- Status of a repository: a state for each changed path (changed, new, in conflict, deleted), with a version. The state of a folder follows from its paths. A check whether one path is ignored.
- Take the watcher changes, keep the rules of section 5, and tell when a new status is ready.
- The HEAD text of a path, with the id of HEAD.
- The hunks of a text snapshot against a HEAD text: kind, lines in the new text, lines in the old text, and the version of the snapshot.
- A reason when status is off.
- It names each repository by its work tree and its Git folder, so stage 3 can add writes. Build nothing for stage 3 now.

**`project`:** watch a Git folder outside the root. Keep paths under a Git folder out of the limit of 1,000, so that a checkout of many files does not turn into "everything" for the editor (proposal).

**`text`:** anchors and snapshots, as now.

**`editor`:**

- The marks of sections 2.2 and 2.3: the gutter, the scrollbar lane, the minimap.
- Hover and click on the target.
- The hunks of each view, moved through edits as section 6.3 says.

**`app`:**

- The colours of section 2.1 in the tree, tabs, Find and Problems.
- The state of folders and of open documents.
- The seven theme keys.
- The view of section 2.4 and the action of ⌥⌘Z.
- The message of section 3.2.

## Done when

All checks take a new small repository, about ten minutes in all. Prepare it in a terminal:

```
mkdir /tmp/gs && cd /tmp/gs && git init -q
printf 'a\nb\nc\nd\ne\n' > f.txt && printf 'x\n' > g.txt
git add . && git commit -qm one
```

Then open `/tmp/gs` in Verstack.

1. No name has a colour. `f.txt` has no marks.
2. In `f.txt`, type a letter on line 2. Do not save. Line 2 gets a striped bar; the tab and the tree name of `f.txt` turn `#e2c08d`; the dot shows after the name. ⌘Z: the bar and the colour go away; the dot too.
3. Delete line 2 (`b`): a triangle on the border between the new lines 1 and 2. Add two lines after `c`: a solid green bar on both. Delete the last line (`e`): a half triangle at the bottom edge of the new last line. Delete line 1 (`a`): a half triangle at the top edge of the new line 1. The scrollbar and the minimap show the marks at their left edges.
4. Save. In the terminal, `echo y > new.txt`. Within 1 s, `new.txt` shows in `#73c991`.
5. `echo 'build/' > .gitignore && mkdir build && touch build/a.o`. `build` shows in `#636b78`; `.gitignore` is new.
6. `git add -A && git commit -qm two`. Within 1 s all colours and marks go away.
7. `echo z >> g.txt`, then `git stash`: `g.txt` loses its colour. `git stash pop`: it is `#e2c08d` again.
8. Write down `stat -f %m .git/index`. Edit and save `f.txt` three times, and wait 2 s. The number is the same. Then run `while git status >/dev/null; do :; done` in a terminal, and edit and save `f.txt` for 30 s. The loop never stops with an `index.lock` error. Stop the loop.
9. Run no other `git` command during this check. `git config core.fsmonitor 'touch /tmp/gs-ran'`, `git config filter.x.clean 'touch /tmp/gs-ran'`, `echo '*.txt filter=x' > .git/info/attributes`, `touch f.txt g.txt`. Edit and save `f.txt`, and wait 2 s. `/tmp/gs-ran` does not exist. Then `git config --unset core.fsmonitor`, `git config --unset filter.x.clean`, `rm .git/info/attributes`.
10. A conflict: `git switch -qc side && echo side > g.txt && git commit -qam side && git switch -q - && echo main > g.txt && git commit -qam main && git merge side`. `g.txt` and the root show in `#e4676b`. `git merge --abort` clears it.
11. If a large repository is at hand (more than 50,000 files), open it and save a file: its colour changes within 0.5 s, and typing in a file of 200,000 lines never pauses.
12. Second step: a click on a mark opens the old text. Restore puts it back, the file stays unsaved, and ⌘Z brings the edit back.

## Proposals

1. Four file colours and three mark colours in the `verstack` object; values of section 2.1 and One Dark Pro.
2. Open documents take their colour from their text; folders take the strongest state; the dot stays apart; a disk conflict wins.
3. Marks 3 pt wide, 4 pt after the numbers; changed lines striped; deletions as triangles and half triangles; the gutter keeps its width.
4. Scrollbar lane at x 0 to 2; minimap bar at x 1 to 3.
5. gix 0.91.0 in our process, no `git` program; a message for repositories it cannot read.
6. Reduced trust, no config section trusted for programs, no writes, no status for a repository of another owner.
7. Status after watcher events under `.git`, one at a time, once each second during long operations, and when the window becomes active.
8. Histogram of gix-imara-diff with the HEAD side kept, after each edit, on a background thread; hunks as anchors.
9. Lines compare without a final CR; no marks above 500,000 lines or 32 MB, for new files and for files that are not text.
10. The cases of section 7, and a new crate `verstack-git`.

## Questions for the owner

1. **Which colours for names?** One Dark Pro sets only the ignored colour. We took the VS Code defaults that a One Dark Pro user sees: `#e2c08d`, `#73c991`, `#e4676b`. The other choice is the palette of One Dark Pro itself: `#e5c07b`, `#98c379`, `#e06c75`. These are also the colours of types, strings and errors in the code.
2. **Does the name colour follow unsaved text?** We propose yes, as the marks do. The other choice: the colour follows the disk, and only the dot tells about unsaved text.

## Not found

- A rebase of 1,000 steps and the files that commit and checkout change were not measured: the guard of this session lets only the lead run `git commit` and `git checkout`.
- gix with the feature `sha256` was not built.
- Whether the JetBrains key for Rollback in the editor is ⌥⌘Z on its macOS keymap. The help page gives the default keymap only.
- The memory of the `git` program is the largest process seen by `time -l`; we did not check each child.

## Sources

- Git 2.98.0 manuals, read on 2026-12-28: [GS] https://git-scm.com/docs/git-status ("Background refresh"); [GC] https://git-scm.com/docs/git (`--no-optional-locks`, `--no-lazy-fetch`); [GL] https://git-scm.com/docs/gitrepository-layout; [GA] https://git-scm.com/docs/gitattributes; [GCF] https://git-scm.com/docs/git-config (`safe.directory`); [GM] https://git-scm.com/docs/git-merge (`MERGE_HEAD`); [GCP] https://git-scm.com/docs/git-cherry-pick (`CHERRY_PICK_HEAD`).
- gix 0.91.0 from crates.io, built from commit 541b4db of https://github.com/GitoxideLabs/gitoxide: [GXS] `crate-status.md` at that commit (status, fsmonitor, hooks, promisor, reftable, sparse index); `src/open/options.rs` and `src/filter.rs` (trust and filter drivers); [GXR] `src/repository/state.rs` (a rebase, merge or cherry-pick in progress). [GXI] gix-index 0.59.0, `src/file/init.rs` (a null checksum). [GXD] gix-diff 0.71.0, `src/blob/pipeline.rs` (binary test), `src/blob/mod.rs` (the diff crate it gives).
- [L2] git2 0.22.0 and libgit2-sys 0.19.0+2.0.0 from crates.io: `libgit2/COPYING`; `src/libgit2/index.c` (index extensions); `src/libgit2/diff_generate.c` (index update); `src/libgit2/repository.c` (object format, ref storage).
- Diff crates from crates.io: imara-diff 0.2.0, gix-imara-diff 0.3.4, similar 3.3.0 and 2.7.0.
- JetBrains: [JBF] https://www.jetbrains.com/help/idea/adding-files-to-version-control.html (file status colours, line marks, roll back); [JBC] https://www.jetbrains.com/help/idea/settings-version-control-confirmation.html (colour folders with changes). YouTrack: [IJPL43556](https://youtrack.jetbrains.com/issue/IJPL-43556), [IJPL996](https://youtrack.jetbrains.com/issue/IJPL-996), [IJPL2188](https://youtrack.jetbrains.com/issue/IJPL-2188), [IJPL250731](https://youtrack.jetbrains.com/issue/IJPL-250731), [IJAI9028](https://youtrack.jetbrains.com/issue/IJAI-9028), [IJPL245415](https://youtrack.jetbrains.com/issue/IJPL-245415), [IJPL76250](https://youtrack.jetbrains.com/issue/IJPL-76250).
- VS Code: [VSS] https://code.visualstudio.com/docs/sourcecontrol/overview; [VSC] `src/vs/workbench/contrib/scm/browser/scm.contribution.ts` on the main branch, read on 2026-12-28 (gutter width, pattern, click); [VSG] `extensions/git/package.json` on the main branch (colours, status limit, parent repositories); [VSGT] `extensions/git/src/git.ts` on the main branch (finding Git on macOS). Issues: [VS134921](https://github.com/microsoft/vscode/issues/134921), [VS196807](https://github.com/microsoft/vscode/issues/196807), [VS11918](https://github.com/microsoft/vscode/issues/11918), [VS46934](https://github.com/microsoft/vscode/issues/46934), [VS177773](https://github.com/microsoft/vscode/issues/177773).
- [ODP] One Dark Pro 3.20.7, `themes/OneDark-Pro.json` of https://github.com/Binaryify/OneDark-Pro.
- Zed documentation: [ZS] https://zed.dev/docs/git and https://zed.dev/docs/reference/all-settings, read on 2026-12-28. Issues: [Z13176](https://github.com/zed-industries/zed/issues/13176), [Z52265](https://github.com/zed-industries/zed/issues/52265), [Z58069](https://github.com/zed-industries/zed/issues/58069), [Z29248](https://github.com/zed-industries/zed/issues/29248).
- Sublime Text documentation: [STI] https://www.sublimetext.com/docs/incremental_diff.html; [STG] https://www.sublimetext.com/docs/git_integration.html.
- Other trackers: [CN13614](https://github.com/continuedev/continue/issues/13614), [KC17234](https://github.com/Kilo-Org/kilocode/issues/17234), [CC112392](https://github.com/anthropics/claude-code/issues/112392), [HG58](https://github.com/ChmaraX/herdr-gitview/issues/58).
