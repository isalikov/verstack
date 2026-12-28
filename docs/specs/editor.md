# Editor

Stage 1, step 5 of the [roadmap](../ROADMAP.md). The crate `editor` owns this feature. It needs `text` (step 2) and `syntax` (step 4).

Keys are from the macOS keymap of JetBrains IDEs, checked in the JetBrains keymap reference [KM]. Keys that [KM] does not list are checked in the keymap files of RustRover 2026.3.3 [KF]. On a Mac laptop, Home is Fn←, End is Fn→, Page Up is Fn↑, Page Down is Fn↓.

Marks: **S1** must be in stage 1. **Later** comes after stage 1. **Proposal**: JetBrains does not document it and we could not check it, or we change JetBrains behaviour on purpose. Codes in square brackets point to "Sources".

## Purpose

A person who knows a JetBrains IDE moves, selects, types and undoes with the same keys and gets the same results. The editor never loses text and never blocks typing. A file of 200,000 lines and a line of 1 MB open and scroll without a pause that a person can see.

## Behaviour

### 1. Caret and movement

| Action | Keys | Behaviour | Stage |
|---|---|---|---|
| Left, Right | ←, → (also ⌃B, ⌃F) | One grapheme cluster. With a selection, the caret goes to its start (←) or end (→), and the selection goes away [MC]. | S1 |
| Up, Down | ↑, ↓ (also ⌃P, ⌃N) | One line, to the remembered column. On the first or last line the caret stays (proposal). | S1 |
| Previous Word, Next Word | ⌥←, ⌥→ | To the start or the end of the current word [EG]. Rules below. | S1 |
| Line Start | ⌘←, Home (also ⌃A) | Smart Home [SK]. Caret in the text: to the first non-whitespace character. Caret at that character or in the leading whitespace: to column 0. Caret at column 0: to the first non-whitespace character [IC]. | S1 |
| Line End | ⌘→, End (also ⌃E) | The first press stops before trailing whitespace; the next goes to the real end [IC]. | S1 |
| Text Start, Text End | ⌘Home, ⌘End | [KM] [KF] | S1 |
| Page Up, Page Down | Page Up, Page Down | Scroll by the visible height in whole lines and move the caret by as many lines. The caret keeps its row on the screen until the file edge [IC] [KF]. | S1 |
| Page Top, Page Bottom | ⌘Page Up, ⌘Page Down | [KM] | Later |

In this keymap ⌘↑ is Jump to Navigation Bar and ⌘↓ is Jump to Source [KM]. They do not go to the file start or end as in macOS text fields.

**One caret step.** The caret stops only at boundaries of extended grapheme clusters [UAX]. One press passes an emoji with a joiner or a skin tone (👨‍👩‍👧), a flag (🇯🇵), a letter with combining marks, or a tab. The caret never stops inside a tab [IC]. A line break is always one step (see "Line ends" in "Contract"). If an edit elsewhere leaves a caret inside a cluster, the editor uses the cluster start (proposal).

**Remembered column.** Each caret keeps a goal: a column on the screen, counted in cells. A narrow grapheme is one cell, a wide one (East Asian Wide or Fullwidth, emoji) two cells, and a tab reaches the next tab stop. Up, Down and the page keys go to the cluster nearest to the goal. On a short line the caret goes to the line end and keeps its goal [IC]. A horizontal move, typing or a click clears it. JetBrains keeps a pixel x [IC]; with a monospace font, cells give the same result.

**Words** (text-only rules, proposal from [IC] and [EG]). Camel humps are off by default [SK].

- A word is a run of Unicode letters, digits and `_`, or a run of other non-whitespace characters.
- ⌥→ goes to the end of the word at the caret, or of the next word if the caret is at a word end or in whitespace. ⌥← does the same backward. The caret never stops between two whitespace characters.
- At a line end ⌥→ goes to the next line start; at a line start ⌥← goes to the end of the line above [IC].
- A double click selects the run at the click: a word, a run of other non-whitespace characters, or a run of whitespace. At the end of a run it selects that run (proposal).
- JetBrains also stops at token edges, for example just inside quotes [IC]. Later, with syntax tokens.

**Click.** The caret goes to the nearest cluster boundary. After the line end it goes to the line end, because "Allow placement of caret after end of line" is off by default [EG] [IC]. Below the last line it goes to the last line (proposal).

### 2. Selection

A selection has a fixed end and a caret end. If they are equal, it is a caret only.

| Action | Keys or mouse | Behaviour | Stage |
|---|---|---|---|
| Extend by keys | ⇧ with each movement key above, for example ⌥⇧→, ⌘⇧←, ⌘⇧End | The caret end moves; the fixed end stays. | S1 |
| Select All | ⌘A | One selection over the document; other carets go away. | S1 |
| Drag | press and drag | Selects from the press point; the view scrolls if the pointer leaves it. | S1 |
| Double click | | Selects the word (or the run of punctuation or whitespace, proposal), caret at its end. A drag after it extends by words [IC]. | S1 |
| Triple click | | Selects the line with its line break. A drag after it extends by lines [IC]. | S1 |
| Shift and click | ⇧ click | Moves the caret end. After a double or triple click it extends by words or lines [IC]. | S1 |
| Extend Selection, Shrink Selection | ⌥↑, ⌥↓ | Steps below. | S1 |
| Escape | ⎋ | Removes all carets except the primary one [MC]. With one caret, removes the selection (proposal). | S1 |
| Add or Remove Caret | ⌥⇧ click | Adds a caret, or removes the one there; the last caret stays [MC] [KM]. | S1 |
| Other ways to add carets | Add Selection for Next Occurrence ⌃G, Unselect Occurrence ⌃⇧G, Select All Occurrences ⌘⌃G, clone caret (press ⌥ twice, hold, then ↑ or ↓), rectangular selection (⌥ drag, ⌥⇧ middle click, Column Selection Mode ⌘⇧8), Add Carets to Ends of Selected Lines ⌥⇧G | [MC] [KM] | Later |

In this keymap ⌥ with a click and a drag makes a rectangular selection; ⌥⇧ with a click adds a caret [KM].

**Extend Selection** [IC]:

1. Caret in a word: select the word. Caret in whitespace: select the spaces and tabs around it [AS].
2. Each next press selects the smallest range from this list that contains the selection and is larger:
   - each syntax node that contains the selection;
   - a string or character literal: its content without quotes, then with quotes;
   - a group in braces, brackets or parentheses: the content without delimiters and without whitespace at its ends, then the group with delimiters;
   - a node that covers whole lines: those lines with the last line break;
   - the file.
3. Shrink Selection goes back one step of the same chain. If Extend did not make the selection, it takes the largest range from the list that is inside the selection and holds the caret, or else the caret only [IC].
4. Without a syntax tree for the current version: word, line, block between blank lines, file (proposal). JetBrains documents word, sentence, paragraph for plain text, and argument, arguments, call for Java [SC]. We could not check the steps for Rust in RustRover.

**Many carets: the model is S1.**

- A view has a list of selections, sorted, never overlapping. Selections that overlap and carets that meet merge into one [MC].
- Each selection has its two ends and its remembered column. The view keeps the unit of a mouse drag (character, word or line) itself.
- The primary selection is the one added last [MC]. The current line, the scroll to the caret and the input method use it.
- At most 1,000 carets [MC] [IC].
- Each command runs at every selection as one transaction and one undo step.
- Edits from other views, undo and reload move the ends with their text (see section 8).

**Stage 1 has ⌥⇧ click and ⎋ only.** It is the smallest way to make many carets, so each command is built and checked with many carets from the start. ⌃G, ⌃⇧G and ⌘⌃G come first after stage 1: they add search, word rules and a scroll to each new caret, and a person can edit a file without them. Column selection waits for carets after the line end, which stage 1 does not have. Clone caret waits because its gesture is not one keystroke in GPUI.

### 3. Editing

Each command runs at every caret as one transaction.

| Action | Keys | Without a selection | With a selection | Stage |
|---|---|---|---|---|
| Type | | Insert at each caret. | Replace each selection. | S1 |
| Enter | ⏎ | Break the line. The new line gets the indent of the current line, plus one unit if the text before the caret ends with `{`, `(` or `[`. Between `{` and `}` with only whitespace between, `}` goes to its own line at the old indent and the caret to an indented empty line. Whitespace after the caret is removed, but not if only whitespace is before the caret: then the line keeps its indent, and ⏎ at column 0 makes an empty line above it (proposal). | Delete the selection, then the same. | S1 |
| Tab | ⇥ | Insert spaces to the next indent stop [IC]. The unit is 4 spaces, or one tab where the indent of the line has tabs (proposal; later from code style and `.editorconfig`). | If the selection has a non-whitespace character [IC] or a line break (proposal), indent each touched line by one unit; a last line where the selection ends at column 0 is not touched [IC], and an empty line stays empty (proposal). Otherwise the spaces replace the selection. ⇥ never removes a line break. | S1 |
| Unindent Line or Selection | ⇧⇥ | Remove up to one unit from the caret line [IC] [KM]. | The same for each touched line. | S1 |
| Backspace | ⌫ | Delete the cluster before the caret (exception below). At a line start, join with the line above. If only spaces are before the caret, delete back to the previous indent stop (proposal). | Delete the selection. | S1 |
| Delete | ⌦ | Delete the cluster after the caret. At a line end, join the next line. | Delete the selection. | S1 |
| Delete to Word Start, Delete to Word End | ⌥⌫, ⌥⌦ | ⌥⌫ deletes back to the previous word start. ⌥⌦ deletes to the next word start or end, so in whitespace it deletes only the whitespace. No copy to the clipboard [IC] [KM]. | Delete the selection. | S1 |
| Duplicate Line or Selection | ⌘D | Insert a copy of the line below it [TU]. The caret goes to the copy at the same column (proposal). | Insert a copy after the selection and select the copy [IC]. | Later |
| Delete Line | ⌘⌫ | Delete the line, without a copy; the caret goes to the next line [TU] [IC]. | Delete each touched line. | Later |
| Move Line Up, Move Line Down | ⌥⇧↑, ⌥⇧↓ | Swap the line with the one above or below, without re-indent; the caret moves with it [TU] [IC]. | Move the touched lines as a block. | Later |
| Comment with Line Comment | ⌘/ | Add the comment marker, or remove it if present [SC]. The caret then moves down one line [AS] [IC]. | If all touched lines are comments, uncomment them, else comment all. The caret stays [AS] [IC]. | Later |

Also later: Start New Line ⇧⏎, Split Line ⌘⏎, Join Lines ⌃⇧J, Move Statement ⌘⇧↑ and ⌘⇧↓ [KM]; paired brackets and quotes, and a selection surrounded when you type a quote or bracket (both on by default in JetBrains [SK]).

- **Backspace in a cluster.** Backspace deletes a whole emoji sequence or flag. In a letter with combining marks it deletes only the last mark (proposal; [Z46028] says TextEdit, Chrome and Firefox do so). Delete always deletes the whole cluster.
- **Indent from the language.** JetBrains takes the indent for Enter and Backspace from the code style ("Unindent on Backspace: To proper indent position" by default) [SK] [IC]. Later. Stage 1 uses indent stops, as the JetBrains option "To nearest indent position" does [SK].

### 4. Clipboard

All S1, except where marked.

- **With a selection.** ⌘C and ⌘X copy the selected text. With many carets the pieces are joined with LF, and the borders of the pieces go to the clipboard as extra data.
- **Without a selection.** ⌘C and ⌘X take the whole line with its line break and mark it as a whole line [SC] [TU]. After ⌘C the line becomes selected [AS]; ⌘X removes it. If no caret has a selection, each caret copies its line. If some have one, only selections are copied (proposal).
- **Paste.** ⌘V replaces each selection. If no caret has a selection, a whole-line piece goes above the caret line, not at the caret [SC], and the caret stays with its text (proposal). ⌘C and then ⌘V does not change the text, also on a last line without a line break. An empty last line has nothing to select, so there ⌘V adds an empty line.
- **Many carets.** If the pieces are as many as the carets, caret N gets piece N. Text from another app counts one piece per line. One piece goes to each caret [IC]. In other cases each caret gets the whole text (proposal). JetBrains gives line N to caret N and drops the lines without a caret [IC]; that loses text without a word, so we change it.
- **Line ends.** Paste turns CRLF and CR into LF [IC].
- **Extra data.** GPUI 0.3.0 stores extra data with clipboard text. On macOS it drops the data if another app changed the text, by a hash check [GP]. Then the paste is plain.
- **Later:** indent of pasted lines (JetBrains default "Indent each line" [SK] [IC]), Paste from History ⌘⇧V, Paste as Plain Text ⌘⌥⇧V [KM].

### 5. Undo and redo

Undo ⌘Z, Redo ⌘⇧Z [KM]. S1.

**One step joins:**

- typed characters, also spaces, new words and pauses; there is no time limit [IC];
- Enter presses in a row; thus `abc⏎def` makes three steps [IC];
- Backspace and Delete presses in a row, except a Backspace that joins two lines [IC];
- a committed input method composition, with the typing around it (proposal).

**A new step starts** at a caret move by key or mouse, a different kind of edit (typing, Enter, delete), each paste, cut, Tab and line command, an edit from another view (proposal), a reload from disk, undo and redo. Save does not end a step (concluded from [IC]).

**Carets.** After Undo the carets and selections go back to where they were before the step; after Redo, to where they were after it. The view scrolls to the primary caret [IC]. If the carets moved away after the last step, the first ⌘Z only puts them back and scrolls, and the next ⌘Z undoes the text. This is the JetBrains default; the advanced setting "Use undo transparent caret movement" turns it off [AS] [I28593]. The setting is later.

**Rules:**

- A new edit clears Redo. Save does not clear Redo [Z30505].
- At least 100 steps per document, but not more than 256 MB of text; JetBrains keeps 100 [IC].
- The history belongs to the document. A step stores the selections of the view that made it, and Undo in any view gives them to that view [IC].
- A reload from disk is one step if the document has history [IC]. Its undo asks "Undo Reload from Disk?" [IC] [I12074]. We keep the question because D9 promises that an outside edit never disappears without a question.
- Undo goes past a save without a question; the document is modified again (concluded from [IC]).
- A command makes its step completely or not at all [I172002].

### 6. Input methods

All S1.

**What the person sees:**

1. **Composition** (Japanese, Pinyin, Korean): marked text at the caret with a thin underline. A part that the input method selects has a thick underline. The caret is where the input method puts it.
2. **Candidate window**: under the marked text. It follows the text when the caret moves or the view scrolls.
3. **Commit and cancel**: the input method chooses the keys. A cancel leaves nothing in the document.
4. **Dead keys**: on the ABC layout ⌥E shows `´` as marked text; the next key commits `é`.
5. **Accent menu**: holding a letter opens it. The choice replaces exactly the range that macOS gives; the text after it stays [I55253].
6. **Emoji & Symbols**: ⌃⌘Space opens the macOS panel [KF]; the emoji comes as committed text.
7. **Undo**: the stages of a composition are not undo steps. The committed text joins the typing step; a cancel leaves no step (proposal).
8. **Click elsewhere**: the marked text stays as normal text, then the caret moves to the click [GP].
9. **Another command during a composition** (a menu action, a focus change): commit the marked text where it is, then run the command (proposal, from [J1995] and [Z62058]). A reload from disk waits until the composition ends.
10. **Many carets**: the marked text is at the primary caret only. The commit types the text at the other carets too (proposal).
11. **Two views**: the marked text is in the document (see "Contract"), so other views show it as plain text.

**What GPUI 0.3.0 does on macOS** [GP]:

- While marked text exists, each key goes to the input method first, also ⏎, ⎋, ⌫ and arrows. A key it does not use comes back as a normal key event.
- With a composing input source active, printable keys go to the input method before key bindings, if the view accepts text input. So do keys without a character and without ⌘, ⌃ or Fn.
- A mouse press goes to the input method first. If the method does not use it and marked text exists, GPUI tells the method to drop the composition and calls our unmark function. Then the press reaches the editor.
- Press and hold is on, so holding a letter opens the accent menu.
- GPUI has no public function to make the input method drop a composition from app code; only focus on a native view does it. Thus item 9 can leave the method composing. "Done when" checks it.

**What the editor supplies.** GPUI 0.3.0 has one interface for a view that takes text input [GP]:

| Function | What the editor does | Units |
|---|---|---|
| `text_for_range` | Return the text. If the range cuts a character, widen it and report the adjusted range. | UTF-16 in, string out |
| `selected_text_range` | Return the primary selection (a caret is an empty range) and its direction. | UTF-16 |
| `marked_text_range` | Return the marked range, or nothing. | UTF-16 |
| `replace_text_in_range` | Commit text. A given range is replaced exactly. Without a range, replace the marked text, else the selections. End the composition. | UTF-16 |
| `replace_and_mark_text_in_range` | The same range rule; the new text becomes marked. The selected range counts from the start of the new text [AK]. | UTF-16 |
| `unmark_text` | End the composition; keep the text. | |
| `bounds_for_range` | The rectangle of the first line part of the range, in window coordinates; for an empty range, the caret with width 0 [AK]. Never return nothing during a composition: GPUI then gives macOS an empty rectangle at the screen origin [GP], so the window goes to the screen corner (conclusion). | UTF-16 in, pixels out |
| `character_index_for_point` | The offset nearest to a point in window coordinates, or nothing outside the text. | pixels in, UTF-16 out |
| `accepts_text_input` | True while the document can change. GPUI also uses it to send printable keys to a composing input method first [GP]. | |

The other functions have defaults that are enough on macOS. Keep the default configuration, which turns off autocorrect and suggestions. The focused view registers the handler in each paint (`Window::handle_input`). During a composition, after a caret move or a scroll, it calls `Window::invalidate_character_coordinates`. ⌃⌘Space calls `Window::show_character_palette`.

**Units.** All ranges are UTF-16 code units from the start of the document [GP]; see "UTF-16" in "Contract". Apple writes that the replacement range of marked text counts "from the beginning of the marked text", and that of committed text is a range of the document [AK]. Proposal: treat both as document ranges. We could not check what macOS input methods send; check 14 shows it.

### 7. Drawing

| Part | Behaviour | Stage |
|---|---|---|
| Line numbers | On by default, absolute [AP] [IC]. Right-aligned in a gutter that fits the largest number. The primary caret line number is brighter (proposal). | S1 |
| Current line | Background on the primary caret line [MC]. | S1 |
| Caret | A thin bar; the block caret is off by default [IC]. Blink period 500 ms [AP] [IC]. Solid while the person types or moves it. All carets blink together. No caret in a view without focus (proposal). | S1 |
| Selection | Background behind the text. A selected line break fills its line to the right edge (proposal). | S1 |
| Tabs | To the next tab stop; 4 columns (proposal). | S1 |
| Control characters | U+0000 to U+001F except tab and LF, and U+007F: a small box with the code, so they never hide (proposal). JetBrains shows special characters by their Unicode abbreviation [SC]. | S1 |
| Invisible characters | Dots for spaces, arrows for tabs; off by default [AP] [IC]. | Later |
| Vertical scroll | The last line can scroll up to the top edge. A text that fits into the view does not scroll. JetBrains has this space as the option "Show virtual space at the bottom of the file", off by default [EG] [IC]. Verstack always has it, because the owner asked for it. ⌘End, typing and Find scroll the least amount, so a caret at the end stays at the bottom edge. The scrollbar counts the space. The wheel does not move the caret. | S1; space S2 |
| Horizontal scroll | Trackpad, and ⇧ with the wheel, to the widest line (see "Edges"). | S1 |
| Caret stays visible | After each caret command, scroll the least amount that shows 1 line above and below and 3 columns left and right of the primary caret: the JetBrains defaults [EG] [IC]. | S1 |
| Highlighting | Colors from `syntax` for the visible part; plain text before the first result. | S1 |
| Soft wrap | JetBrains has it on by default only for `*.md`, `*.txt`, `*.rst`, `*.adoc`, not for code [IC]. | Later |

### 8. Two views of one document

| Common, one per document | Separate, one per view |
|---|---|
| Text, version, undo history, saved state, line separator, syntax tree, highlighting | Scroll, carets and selections with their remembered columns, the Extend Selection chain, blink, focus |

When view A changes the text, view B does this (proposal; JetBrains does not document it):

| Where the edit is | View B |
|---|---|
| Above the lines B shows | Keeps the same text at its top edge. Nothing on its screen moves. |
| Inside the lines B shows | Lines below the edit move; carets stay with their text. |
| An insert exactly at a caret of B | The caret stays before the new text. |
| An insert at an edge of a selection of B | The new text stays outside the selection. |
| A delete or replace over a selection of B | The rest stays selected. If nothing is left, a caret at the start of the changed range. |
| Below the lines B shows | Nothing changes on its screen. |

Undo in B can undo a step of A, because the history is common [IC]. B gets the stored carets of that step and scrolls to them; A does not scroll (proposal).

## Edges

**200,000 lines.** The UI thread does no work that grows with the file length. Line counts and line positions come from `text`. The first screen shows in the first frame after the document exists. Until highlighting comes, the editor draws plain text (D4).

**A line of 1 MB.** JetBrains turns on soft wrap in a document with a line longer than 100,000 characters [AS], and users asked to turn that off [I28581]. Stage 1 has no soft wrap, and the cost of a frame depends on the visible part of a line, not on its length (proposal):

- A line up to 4 KB is shaped whole and kept until it changes.
- In a longer line, graphemes stand on a grid of cells: one cell for a narrow grapheme, two for a wide one (East Asian Wide or Fullwidth, emoji), a tab to the next stop. Only the visible part and one screen width at each side are shaped. Small errors of proportional glyphs are accepted.
- An index per long line keeps the cell count of each piece of about 4 KB. An edit recounts only the changed pieces.
- The editor asks `syntax` for byte ranges, never for whole lines.
- The editor never cuts a line [Z12666].

**The widest line** sets the horizontal scroll. The editor measures it in cells from a snapshot in the background after the file opens, and after an edit checks only the changed lines. Before the first result it uses the widest visible line (proposal).

**Unicode.** Russian text, emoji and CJK follow section 1. GPUI picks fallback fonts. Right-to-left text shows in logical order; bidirectional layout is later (not checked in GPUI). The document is valid UTF-8; `project` decides about other bytes.

**A change on disk.** `app` applies a reload as one transaction of small edits, for example a line diff, so carets, scroll and anchors in unchanged parts stay (proposal).

**Slow or no syntax.** The editor never waits for `syntax`. Without a current tree it draws plain text and uses the text-only Extend Selection steps.

**Empty file, last line.** An empty file shows line 1 and a caret. The editor never adds a final line break.

**Lessons from issue trackers.**

| Issue | What happened | Lesson |
|---|---|---|
| [I50432], [Z16120] | Files of one long line froze the editor. | Layout and caret cost depend on the visible part. Check a 1 MB line. |
| [I28581], [Z12666] | Forced soft wrap made users ask for a switch. Zed shows only 1,024 characters of a long line. | Do not force wrap; do not cut lines. |
| [Z28174] | A key binding took the first letter of Pinyin input. | With a composing input source, printable keys go to the input method first. |
| [J1995], [Z62058] | After a click, a Korean syllable or a dead-key character appeared in the wrong place. | Commit marked text where it is before the caret moves. |
| [I55253] | The accent menu erased the text after the caret. | Replace exactly the range that the input method gives. |
| [I172002] | Undo stopped until a restart: a cancelled command left a broken step. | A command makes its step completely or not at all. |
| [Z30505], [I12074] | Save cleared Redo. A dialog asks before undo of a reload. | Save never changes the history. Keep the reload question for D9. |
| [I28593], [Z22692] | Undo first took back caret moves. Undo changed text off screen without a scroll. | Undo always scrolls to the change. |
| [I57690], [I28729] | Multi-caret copy and paste gave different results. Copy without a selection was asked for and added. | Keep pieces and the whole-line mark with the clipboard text. |
| [I46311], [Z46028] | An emoji needed two Backspaces. In some scripts one Backspace removed a whole cluster. | Move by clusters; Backspace removes one mark in a cluster with combining marks. |

## Contract

`editor` owns all behaviour here. Each function a person can call is an action with a stable ID. `app` binds the keys and owns the split of views (step 6). Only `editor` and `app` know GPUI.

**How the editor uses `text`**. `text` sends no events: the owner of a document (a GPUI entity) gives each patch from `apply`, `undo` and `redo` to all views of that document.

| Behaviour | Built on |
|---|---|
| One caret step | `Snapshot::next_caret`, `previous_caret`. They stop between CR and LF, as "Line ends" below requires. |
| ⌥←, ⌥→, ⌥⌫ | `Snapshot::previous_word`, `next_word`, with the rules of "Words" in section 1. |
| Double click, ⌥⌦ | `Snapshot::run_at`, with the run rule of "Words". |
| Smart Home, End, page keys, Extend Selection without a tree | `Snapshot::line_count`, `line_range`, `point`, `text`. |
| Remembered column | `Selection::goal`, in cells (section 1). |
| Many carets, merge, primary | `Selections::new`, `all`, `primary`. Two carets at one offset count as overlapping and become one. |
| The first ⌘Z after a caret move, the question before undo of a reload | `Document::next_undo`: the step and the selections after it. The editor compares only the two ends of each selection, not the goal. |
| Grouping into undo steps | `Document::apply` with a `StepId`. A view keeps its current id while the step continues (section 5) and takes `StepId::new()` when a new step starts. Another view has another id, so its edits never join the step. |
| Carets after undo and redo | `before` of `apply`, `Document::set_selections_after`, `Reverted::selections`. Undo in view B gives B the selections that view A stored. |
| Composition | Each change of the marked text and the commit are transactions with the id of the current typing step. Undo then removes the composition with the typing, in one step. A cancelled composition leaves no step. |
| View B after an edit of A | `Selections::move_through`, with the sides below. |
| Reload from disk | `Snapshot::edits_to` in the background, then `Document::apply_at` with a new id. If the document has changed since the snapshot, `apply_at` refuses, and the reload starts again. |
| Save | `Document::mark_saved`, `is_modified`. `mark_saved` must not clear Redo and must not end a step [Z30505]. |
| Input method offsets | `Snapshot::utf16_offset`, `offset_of_utf16`. |
| Old highlights, the marked range, the scroll position | `Document::patches_since`, `Patch::move_offset`. |

**Sides in `move_through`.** A caret (an empty selection) uses `Side::Before`, so text that view A inserts exactly at it comes after it. In a selection with text, the start uses `Side::After` and the end uses `Side::Before`, so text inserted at its edges stays outside, as in `Anchors`. If the two ends cross because A replaced the whole selection, the selection becomes a caret at the start of the new text.

**Two rules that the editor adds:**

1. **Delete to Word End.** ⌥⌦ in whitespace deletes only the whitespace, but `next_word` goes on to the end of the next word. The editor uses the end of `Snapshot::run_at`.
2. **Combining marks.** Backspace in a cluster with combining marks deletes one mark (section 3). `previous_caret` gives only the cluster start, so the editor needs a check for Unicode marks (category M).

**The editor asks `syntax`**, and each answer carries its version (D4):

- highlight spans in a byte range, each a byte range and a kind (keyword, string, comment and so on);
- the chain of ranges around a byte range for Extend Selection, from small to large, with the contents of strings and bracket groups. This has the shape of LSP selection ranges, so in stage 2 a language server can answer too;
- later: the line comment marker and the bracket pairs.

**`syntax` tells the editor** when a result for a new version is ready. It parses in the background and never blocks the editor.

**Speed** (proposal; 200,000 lines, 10 MB, the owner's laptop):

| Operation | Limit |
|---|---|
| Snapshot | constant, under 10 µs |
| Line to offset, offset to line, cluster step, byte to UTF-16 | O(log n), under 5 µs |
| A small edit with its undo record and patch | under 100 µs; with 1,000 carets under 5 ms |
| Move 1,000 carets through a patch | under 1 ms |
| Undo of a typing step | under 1 ms |
| Highlights for one screen; the Extend Selection chain | under 1 ms each |
| One frame while scrolling, 100 visible lines | under 8 ms (120 Hz) |

**UTF-16.** The macOS input method uses UTF-16 offsets over the whole document, and GPUI 0.3.0 passes them through [GP]. So `text` converts in O(log n), and only the input method part of `editor` uses it (D3).

**Line ends.** `project` turns CRLF into LF on read if each line of the file ends with CRLF, and writes CRLF again on save. In a file with mixed line ends, each CR stays in the text, and the editor shows it as a control character. Thus a save without an edit never changes the file. The step to and from a line break is always one caret step, also after a CR.

## Done when

Test files: `yes 'let s = "строка 😀 text";' | head -200000 > /tmp/big.rs` and `head -c 1000000 /dev/zero | tr '\0' 'a' > /tmp/long.txt`.

1. **Smart Home and End.** On an indented line, ⌘← goes to the first non-whitespace character, then to column 0, then back. On a line with trailing spaces, ⌘→ stops before them, then passes them.
2. **Remembered column.** ↓ from column 20 over an empty line and a line with a tab and 😀 keeps the caret in the same screen column on each long line.
3. **Clusters.** In `👨‍👩‍👧 🇯🇵 é` (é as e and a combining accent), → passes each emoji in one press, ⌫ deletes the flag in one press, ⌫ after é leaves `e`.
4. **Words.** ⌥→ through `foo_bar.baz(qux)` and Russian words stops at word ends. ⌥⌫ deletes to the word start; the clipboard does not change.
5. **Mouse.** Double click selects a word and a drag extends by words. Triple click selects the line. ⇧ click extends. A click after a line end puts the caret at the line end.
6. **Extend Selection.** In a Rust function, caret in a word of a string argument: ⌥↑ selects the word, the string content, the string, the arguments, the call, and on to the function and the file. ⌥↓ goes back step by step.
7. **Many carets.** ⌥⇧ click adds three carets. Typing, ⌫, ⏎ and ⇥ act at each; one ⌘Z undoes each command at all carets. ⎋ leaves one caret.
8. **Editing.** ⏎ after `{` indents by 4 spaces. ⏎ between `{}` puts `}` on its own line. ⇥ on three selected lines indents them; ⇧⇥ unindents.
9. **Clipboard.** ⌘C without a selection on line 3, ⌘V on line 7 at column 5: line 3 appears above line 7. ⌘X without a selection removes the line. Words copied from three carets paste one per caret at three carets. Three lines from TextEdit paste one per caret at three carets, and in full at each of two carets.
10. **Line ends.** `printf 'a\r\nb\r\n' | pbcopy`, then paste: two lines, LF only.
11. **Undo grouping.** Click, type `hello`, press ⌘S, wait 5 s, type ` world`, press ⌘Z: `hello world` goes in one step. `abc⏎def` needs three ⌘Z. Type `abc`, press ←, ⌘Z: the caret returns after `abc`; the next ⌘Z removes it. ⌘⇧Z redoes.
12. **Japanese.** Click an empty line, type `nihongo`, press Space: candidates open under the text. ⏎ commits `日本語`. One ⌘Z removes exactly `日本語`.
13. **Pinyin.** Type `nihao`, scroll during the composition: the candidate window follows. Choose `你好`.
14. **Accent menu.** With text after the caret, hold `e`, choose `é` with the arrows and ⏎: `e` becomes `é`, the text after it is unchanged. ⎋ and ⌘Z still work after it.
15. **Dead key, emoji panel.** ⌥E then E gives `é`. ⌃⌘Space and 😀 inserts it at the caret.
16. **Click during composition.** Type `nihon` without a commit and click another line: the marked text stays as plain text, the caret moves, the next typing goes to the new place, no text appears twice. Repeat with a click into another view.
17. **Two views.** Typing in A above the lines that B shows does not move the text in B. Typing in A on the caret line of B keeps the caret of B with its text. In B, the first ⌘Z moves the carets of B to the change of A, the next undoes it, and A shows it.
18. **Reload.** Edit and save a file, then change it in another editor. Verstack shows the new text, and ⌘Z asks "Undo Reload from Disk?".
19. **200,000 lines.** `/tmp/big.rs` opens with no visible pause. ⌘End, fast trackpad scroll and a scrollbar drag do not stutter. Each typed key at the end shows in the next frame.
20. **1 MB line.** In `/tmp/long.txt`, ⌘→ reaches the end with no visible pause, typing there shows in the next frame, and the horizontal scroll reaches the end.
21. **Korean** (2-Set). Type `gksrmf`: `한글` appears. Click elsewhere while the last syllable composes: no syllable appears twice.
22. **Many carets and a composition.** Add two carets with ⌥⇧ click, type `nihon` and press ⏎: the underline shows only at the primary caret, and the text goes in at all three.
23. **Save during a composition.** Type `nihon`, press ⌘S, type on and commit: no text appears twice.

## Sources

JetBrains documentation, version 2026.3:

- [KM] Keymap reference, macOS: https://www.jetbrains.com/help/idea/llms-keymap-macos.md
- [KF] Keymap files "Mac OS X 10.5+" and its parent, in `Contents/lib/intellij.platform.resources.jar` of RustRover 2026.3.3: for Page Up, Page Down, ⌘End and ⌃⌘Space, which [KM] does not list.
- [MC] Multiple cursors and selection ranges: https://www.jetbrains.com/help/idea/multicursor.html
- [SC] Write and edit source code: https://www.jetbrains.com/help/idea/working-with-source-code.html
- [TU] Tutorial: work with code in the editor: https://www.jetbrains.com/help/idea/work-with-code-in-editor.html
- [EG] Settings, Editor, General: https://www.jetbrains.com/help/idea/settings-editor-general.html
- [SK] Settings, Smart Keys: https://www.jetbrains.com/help/idea/settings-smart-keys.html
- [AS] Advanced Settings: https://www.jetbrains.com/help/idea/advanced-settings.html
- [AP] Settings, Appearance: https://www.jetbrains.com/help/idea/settings-editor-appearance.html
- [LS] Line separators: https://www.jetbrains.com/help/idea/configuring-line-endings-and-line-separators.html

Other:

- [IC] Source of IntelliJ IDEA Community (Apache-2.0), tag `idea/263.9005.84`, the nearest to RustRover 2026.3.3. Read only for behaviour and defaults that the documentation does not state. The engineer does not open it.
- [GP] GPUI 0.3.0 and `gpui_platform_macos` 0.3.0 in `~/.cargo/registry/src`: `gpui/src/input.rs` and `gpui/src/platform.rs` (the text input interface), `gpui/src/window.rs` (`handle_input`, `invalidate_character_coordinates`, `show_character_palette`), `gpui_platform_macos/src/window.rs` (key and mouse routing, rectangles), `gpui_platform_macos/src/pasteboard.rs` (extra data).
- [AK] Apple, NSTextInputClient (setMarkedText, insertText, firstRect): https://developer.apple.com/documentation/appkit/nstextinputclient
- [UAX] Unicode Standard Annex #29: https://www.unicode.org/reports/tr29/

Issues: [I50432](https://youtrack.jetbrains.com/issue/IJPL-50432), [I28581](https://youtrack.jetbrains.com/issue/IJPL-28581), [J1995](https://youtrack.jetbrains.com/issue/JBR-1995), [I55253](https://youtrack.jetbrains.com/issue/IJPL-55253), [I172002](https://youtrack.jetbrains.com/issue/IJPL-172002), [I12074](https://youtrack.jetbrains.com/issue/IJPL-12074), [I28593](https://youtrack.jetbrains.com/issue/IJPL-28593), [I57690](https://youtrack.jetbrains.com/issue/IJPL-57690), [I28729](https://youtrack.jetbrains.com/issue/IJPL-28729), [I46311](https://youtrack.jetbrains.com/issue/IJPL-46311), [Z16120](https://github.com/zed-industries/zed/issues/16120), [Z12666](https://github.com/zed-industries/zed/issues/12666), [Z28174](https://github.com/zed-industries/zed/issues/28174), [Z62058](https://github.com/zed-industries/zed/issues/62058), [Z30505](https://github.com/zed-industries/zed/issues/30505), [Z22692](https://github.com/zed-industries/zed/issues/22692), [Z46028](https://github.com/zed-industries/zed/issues/46028).

**Not found or not checked:**

- We did not run a JetBrains IDE. Facts marked [IC] come from its source, not from a test.
- The Extend Selection steps for Rust in RustRover.
- Where JetBrains puts the carets and the scroll of view B after an edit in view A.
- How JetBrains puts an input method composition into undo.
- Whether a switch to another window ends a typing step.
- Which replacement range macOS input methods send for marked text.
- How GPUI 0.3.0 lays out right-to-left text.
