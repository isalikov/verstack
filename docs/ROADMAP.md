# Roadmap

## Now

**Stage 1: the code of all six steps is done. A person must now try it.** The list is below. After it, the lead closes the stage with the owner. The editor draws, scrolls, moves many carets, selects, edits, copies, pastes and undoes, also in two views of one file. Try it with `mise run dev <folder>` or `mise run dev <file>`, or build `target/Verstack.app` with `mise run app` and use File, Open….

Step 6 follows [specs/window.md](specs/window.md). The lead made the decisions at the end of that file; the owner has not confirmed them. The parts:

1. Open files, saving and changes on disk (`crates/app/src/documents.rs`): done.
2. The window with the Project tool window (`workspace.rs`, `tool_window.rs`, `tree.rs`, `keymap.rs`): done. Checks 1 to 6 passed with the driver.
3. Tabs, banners, messages and questions (`tab.rs`, `close.rs`): done. Checks 7, 9 and 11 to 14 passed with the driver. A reviewer read the close paths, and the defects that it found have tests.
4. Splits (`layout.rs`, `split.rs`): done. Check 8 passed with the driver.
5. Open…, Select In…, New…, Reload All from Disk (`new_file.rs`): done. Checks 16 and 17 passed with the driver. A reviewer read it; the three defects that it found are fixed. A known limit: if the folder on disk is `Src` and the person types `src/b.rs` in New File, the file opens, but the tree does not select it.

The driver cannot press the buttons of a native question, use the folder chooser or the macOS menu, click the title bar or change the active window. So a person must try these in the real program: the questions Q1, Q2 and Q3 (checks 10 and 15), the red close button and its dot, the save when another program becomes active (check 9), and Open… in an empty window and in a window with a project. Tests on the platform of GPUI answer the questions and close the window.

Input methods are section 6 of [specs/editor.md](specs/editor.md). Tests call the text input functions in the order of macOS, but only a person can use a real input method: checks 12 to 16 and 21 to 23. One doubt needs them: after a save or a command during a composition, macOS may type the text a second time. GPUI has no function to stop a composition. The owner has not confirmed the rule for a paste when the numbers of pieces and carets differ (`Clip::for_carets`).

The checks 1 to 9, 11, 17, 19 and 20 of that file passed with the driver and the test platform of GPUI. Check 18 passed in part: a reload was seen, and its question "Undo Reload from Disk?" needs a person. Not tried yet: a real keyboard, a trackpad, and the real clipboard (check 10, and ⌘C with ⌘V directly after it).

In a file of 200,000 lines, the first syntax tree takes about 1 second, and a tree after one key takes 25 ms. Both run in the background, so the editor moves the old highlighting through the edits. In a release build no key and no frame in this file takes more than 10 ms. Two views side by side cost about 1.8 times one view: in the median 0.6 ms for a key and 0.8 ms for a frame on the CPU, without the work of the graphics card. A known limit: ⇥ on all of its lines takes half a second, because `text` applies 200,000 edits one by one.

Update this section at the end of each session: the current step, what is not finished, what the next session must know.

## Stage 1. An editor for one project

| Step | Result | State |
|---|---|---|
| 1 | Cargo workspace, a window with GPUI Kit, `mise run check` passes | done |
| 2 | `text`: document, edits, undo, anchors, selections, snapshots | done |
| 3 | `project`: open a folder, read, save, see changes on disk | done |
| 4 | `syntax`: tree-sitter for Rust, updated after each edit in the background | done |
| 5 | `editor`: draw, type, select, scroll, clipboard, undo, input methods, line numbers | done; a person must try input methods |
| 6 | `app`: Project tool window, tabs, split view, JetBrains keymap | done; a person must try the questions and Open… |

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
