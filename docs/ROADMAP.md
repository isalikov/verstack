# Roadmap

## Now

**Stage 1, step 6: the window.** Steps 1 to 5 are done, but a person has not tried input methods yet. The editor draws, scrolls, moves many carets, selects, edits, copies, pastes and undoes, also in two views of one file. Try it with `mise run dev <folder>`, `mise run dev <file>` or `mise run dev --split <file>`.

Step 6 follows [specs/window.md](specs/window.md). The lead made the decisions at the end of that file; the owner has not confirmed them. The parts, in order:

1. Open files, saving and changes on disk (`crates/app/src/documents.rs`): done.
2. The window with the Project tool window (`workspace.rs`, `tool_window.rs`, `tree.rs`, `keymap.rs`): done. Checks 1 (without Open…), 2, 3, 4 and 6 passed with the driver.
3. Tabs, banners, messages and the questions Q2 and Q3: next.
4. Splits. `Editor::split` is ready. `--split` goes away then.
5. Select in Project View, New File, Reload All from Disk, Open….

Until part 3, the editor area shows one file, a line of text shows its state, and keys stand in for the banners. ⌘W, ⌘Q and the close button save first and keep the window if unsaved text is left. The red close button is not tried yet: the driver cannot click it. Question Q1 is there; nobody has pressed its buttons yet, because the driver cannot.

Input methods are section 6 of [specs/editor.md](specs/editor.md). Tests call the text input functions in the order of macOS, but only a person can use a real input method: checks 12 to 16 and 21 to 23. One doubt needs them: after a save or a command during a composition, macOS may type the text a second time. GPUI has no function to stop a composition. The owner has not confirmed the rule for a paste when the numbers of pieces and carets differ (`Clip::for_carets`).

The checks 1 to 9, 11, 17, 19 and 20 of "Done when" passed with the driver and the test platform of GPUI, except the parts that need saving. Not tried yet: a real keyboard, a trackpad, and the real clipboard (check 10, and ⌘C with ⌘V directly after it).

In a file of 200,000 lines, the first syntax tree takes about 1 second, and a tree after one key takes 25 ms. Both run in the background, so the editor moves the old highlighting through the edits. In a release build no key and no frame in this file takes more than 10 ms. A known limit: ⇥ on all of its lines takes half a second, because `text` applies 200,000 edits one by one.

Not finished, for step 6:

- `mise run app` builds `target/Verstack.app` with the icon. It takes no arguments from Finder, so it needs Open… to be useful.
- A file with unsaved changes that goes away and comes back with the same content shows a conflict. It must not (specs/window.md, case 6).

Update this section at the end of each session: the current step, what is not finished, what the next session must know.

## Stage 1. An editor for one project

| Step | Result | State |
|---|---|---|
| 1 | Cargo workspace, a window with GPUI Kit, `mise run check` passes | done |
| 2 | `text`: document, edits, undo, anchors, selections, snapshots | done |
| 3 | `project`: open a folder, read, save, see changes on disk | done |
| 4 | `syntax`: tree-sitter for Rust, updated after each edit in the background | done |
| 5 | `editor`: draw, type, select, scroll, clipboard, undo, input methods, line numbers | done; a person must try input methods |
| 6 | `app`: Project tool window, tabs, split view, JetBrains keymap | |

After step 1, steps 2 to 4 do not depend on each other. Step 5 needs 2 and 4. Step 6 needs 3 and 5.

Done when:

- the owner opens this repository in Verstack, changes a file and saves it;
- two views of one file show each edit at the same time, and undo works from both;
- Russian text, emoji and an input method with composition work;
- a file of 200,000 lines opens and scrolls without a pause that a person can see;
- an edit outside Verstack never disappears without a question.

## Stage 2. Rust

rust-analyzer: errors, completion, Go to Declaration, Show Context Actions, Find Usages, Rename with a preview, Reformat Code.

Done when the owner writes Rust in Verstack for a full day and does not open another editor.

## Stage 3. An IDE

The index, Search Everywhere, Find in Files, Recent Files, File Structure, Git, terminal, run and debug.

Done when we develop Verstack in Verstack.

## Stage 4. More languages

1. TypeScript and React.
2. Go.
3. Vue, when its tools support TypeScript 7.

Then: links between an API in Go or Rust and its TypeScript client.
