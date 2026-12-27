# Roadmap

## Now

**Stage 1, step 6: the window.** Steps 1 to 5 are done, but a person has not tried input methods yet. The editor draws, scrolls, moves many carets, selects, edits, copies, pastes and undoes, also in two views of one file. Try it with `mise run dev <file>` or `mise run dev --split <file>`.

Step 6 follows [specs/window.md](specs/window.md), in this order: open files with saving and changes on disk, then the window with the Project tool window, tabs and splits. The lead made the decisions at the end of that file; the owner has not confirmed them. Open files, saving and changes on disk are in `crates/app/src/documents.rs`. The window of `main.rs` is temporary: one file, a line of text for its state, and keys in place of the banners. ⌘W, ⌘Q and the close button save first and keep the window if unsaved text is left. The red close button is not tried yet: the driver cannot click it. A review found open defects, which come before the window: ⌘Z undoes a reload without question Q1; a second Save My Version writes over a newer change; Load Disk Version after an undo of everything cannot be undone; a save waits for ever while another program writes the file all the time.

Input methods are section 6 of [specs/editor.md](specs/editor.md). Tests call the text input functions in the order of macOS, but only a person can use a real input method: checks 12 to 16 and 21 to 23. One doubt needs them: after a save or a command during a composition, macOS may type the text a second time. GPUI has no function to stop a composition. The owner has not confirmed the rule for a paste when the numbers of pieces and carets differ (`Clip::for_carets`).

The checks 1 to 9, 11, 17, 19 and 20 of "Done when" passed with the driver and the test platform of GPUI, except the parts that need saving. Not tried yet: a real keyboard, a trackpad, and the real clipboard (check 10, and ⌘C with ⌘V directly after it).

In a file of 200,000 lines, the first syntax tree takes about 1 second, and a tree after one key takes 25 ms. Both run in the background, so the editor moves the old highlighting through the edits. In a release build no key and no frame in this file takes more than 10 ms. A known limit: ⇥ on all of its lines takes half a second, because `text` applies 200,000 edits one by one.

Not finished, for step 6:

- The program has no logger, so an error at the start of the window prints nothing.
- The icon `assets/icon.icns` shows in the Dock only when Verstack is a macOS application bundle. No command builds one yet.
- After `Change::Everything`, check that the watcher still works if the root is a new folder, or call `watch` again.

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
