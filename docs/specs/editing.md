# Editing without a server

Stage 2, step 1 of the [roadmap](../ROADMAP.md). It adds the daily editing functions that need no language server. The crate `editor` owns the behaviour. `app` owns the find bar, the keys and the menus. `text` adds search and fast large edits. `syntax` adds the context, the brackets and the indent of Rust code. [languages.md](languages.md), section 5, adds the same functions for JSON, JSON with Comments, TOML, YAML and Markdown.

[editor.md](editor.md) stays valid, and its rules hold here too. Each command runs at every caret as one transaction and one undo step. A view has at most 1,000 carets, and the primary caret is the one added last. This file replaces the rows "Later" of its section 3 for the functions below, and does not repeat their sources.

Keys are from the macOS keymap of JetBrains IDEs [KM]. Marks: **S2** must be in this step. **Later** comes after it. **Proposal**: JetBrains does not document it and we could not check it, or we change JetBrains behaviour on purpose. Codes in square brackets point to "Sources".

## Purpose

A person writes Rust for a full day in Verstack. They find and replace text in a file, comment lines, duplicate, delete, move and join lines, and type brackets and quotes. The indent is right after ⏎ and after a typed `}`. The keys and the results are the ones a JetBrains user knows. Nothing here waits for a language server, and nothing blocks typing in a file of 200,000 lines.

## Behaviour

### 0. Rules for all functions

- **Touched lines** of a selection are the lines that have a part of it. If a selection ends at column 0, its last line is not touched, as for ⇥ in editor.md. A caret touches its own line.
- **A current tree** is a syntax tree for the current version of the document. The rules that read the syntax apply only with a current tree. Without one, the editor uses the rules of stage 1 and never waits (editor.md, "Slow or no syntax").
- **Languages.** Comments, pairs and the indent from the syntax apply in Rust files as this file says. In JSON, JSON with Comments, TOML, YAML and Markdown they apply with the changes of the table in languages.md, section 5. In a file without a language these keys do what stage 1 does, or nothing, as each section says.
- **Read-only.** In a read-only file, each command that edits does nothing, as in stage 1. Find works.
- **Undo.** Each command in sections 1 to 3 that changes the text is one undo step of its own. It ends a typing step. Undo and redo put the carets back, as in editor.md, section 5.
- **Composition.** Each command first commits the marked text of an input method, as in stage 1.

### 1. Find and Replace in the file

#### 1.1 Keys

| Action | Keys | Where | Stage |
|---|---|---|---|
| Find | ⌘F | editor, find bar | S2 |
| Replace | ⌘R | editor, find bar | S2 |
| Find Next, Find Previous | ⌘G, ⌘⇧G | editor, find bar | S2 |
| Next, Previous | ⏎ and ↓, ⇧⏎ and ↑ | find field | S2 [I47349] |
| Replace | ⏎ | replace field | S2, proposal |
| Replace All | ⌘⌥⏎ | find bar | S2, proposal |
| Match Case, Words, Regex | ⌃⌥C, ⌃⌥W, ⌃⌥X | find bar | S2; [FR] gives ⌃⌥X for Regex, the other two are a proposal |
| Close the bar | ⎋ | find bar, editor | S2 |
| Add Selection for Next Occurrence | ⌃G | editor | S2 [MC] |
| Unselect Occurrence | ⌃⇧G | editor | S2 [MC] |
| Select All Occurrences | ⌘⌃G | editor | S2 [MC] |

⌥ with a letter types a character on macOS, so the bar takes no ⌥ letter keys.

#### 1.2 The bar

Each tab has its own bar. It shows directly above the text, below the banners of window.md. It does not cover text: the text moves down (proposal).

- The first row has the find field with three toggles (Match Case, Words, Regex), the counter, the buttons Previous and Next, the toggle In Selection and a close button.
- In replace mode, a second row has the replace field and the buttons Replace and Replace All.
- Toggles and buttons show their keys in a tooltip. Use icons of the kit or short text labels, never JetBrains icons.
- The fields take one line.

The search text, the replace text and the four toggles are common to the window: a bar that opens takes the last values (proposal). A change in one bar does not change another bar that is open. Match Case, Words and Regex are off at the first start.

#### 1.3 Open

- ⌘F opens the bar in find mode, or switches an open bar to find mode. ⌘R opens it in replace mode. The find field gets the focus, and all its text is selected, also if the bar was open [I135810].
- **The seed.** If the primary selection is on one line and has at most 1,000 bytes, its text goes into the find field. With Regex on, Verstack escapes it first [RX]. A larger selection on one line does not go into the field: [I197376] shows a freeze after ⌘A and ⌘F.
- **In Selection.** If the primary selection has a line break, the field keeps its text and In Selection turns on. JetBrains does this for ⌘R [I133349] [I142435] and searches for the selected text for ⌘F [FR]. We do it for both, because the fields take one line (proposal). A one-line selection as the new search text turns In Selection off, because a scope of that text has nothing else to find. Without a new search text, a second ⌘F or ⌘R keeps the scope. The window does not remember In Selection after the bar closes.
- **The origin** is the start of the primary selection when the bar opens. A click in the text, Next and Previous move it.

#### 1.4 Type in the find field

1. Each change of the text or of a toggle starts a new search in the background at once [I136563]. A new search stops the one that runs.
2. When the result comes, the editor selects the first match that starts at or after the origin, else the first match of the file. Only one selection stays: it covers the match, and the caret is at its end.
3. If the match is outside the visible lines, the view scrolls so that the match is in the middle. Else it does not scroll (proposal).
4. If nothing matches, or the field is empty, the selection does not change.
5. Typing never waits for a search. Until a result comes, the bar shows the last counter.

#### 1.5 Next and Previous

- **Next:** if the primary selection is exactly a match, the next match in order. Else the first match that starts at or after the end of the primary selection. An empty match at the caret itself does not count.
- **Previous:** if the primary selection is exactly a match, the previous match. Else the last match that starts before the start of the primary selection.
- The new match becomes the only selection, caret at its end. The view scrolls as in 1.4. In the field, the focus stays in the field.
- **Wrap.** After the last match Next goes to the first one, before the first match Previous goes to the last one, at once and without a message. JetBrains asks for a second press first; [I50055] shows that many users want it gone (proposal).
- **The bar is closed.** ⌘G and ⌘⇧G use the last search of the window and select the next or previous match. They do not open the bar and do not highlight. Without a last search they open the bar, as ⌘F does (proposal).
- **No match, an empty field, a pattern with an error:** Next and Previous do nothing [O5809].

#### 1.6 The counter

| State | Text |
|---|---|
| The primary selection is exactly match 3 of 12 | `3/12` |
| Matches exist, the selection is not one of them | `12 results` |
| No match | `0 results`, the field has the colour of an error |
| More than 100,000 matches | `3/100000+`, or `100000+ results` if the selection is no kept match (JetBrains stops at 10,000 [I50027]) |
| The pattern has an error | `Bad pattern`; the tooltip has the message of the regex library |
| After Replace All | `12 replaced`, until the search text or the document changes |

#### 1.7 Options

- **Match Case off:** the search ignores case by Unicode simple case folding. `Строка` finds `строка`; `ß` does not find `SS`.
- **Words:** a match counts only if no word character is right before it and right after it. A word character is a Unicode letter, mark or digit, or `_`. Without Regex, the check at the start applies only if the text starts with a word character, and the check at the end only if it ends with one. Thus `.len` finds `.len` in `v.len()` (proposal).
- **Regex:** the syntax of the Rust regex library [RG], not of Java as in JetBrains [RX]. `^` and `$` match at each line start and end. `.` does not match a line break, and `\n` does, so a match can have many lines. Look-around and back references in the pattern are not supported; the counter then shows `Bad pattern`. The search time grows linearly with the text, so no pattern can hang the search (lesson from [I142366]).
- **In Selection:** the scope is the selected range when the toggle turned on. It stays with its text when the text changes, and text that replaces a match at its edge stays inside it. Its background stays light while the toggle is on, so the selection is free to show the current match. A match uses only the text inside the scope, at both edges, and `^` still means a line start [O8424]. So `\s+$` also finds the spaces at the end of the last selected line, and does not run into the next line. The toggle turns off when the bar closes ([Z35829] shows what goes wrong otherwise). An empty match at the end of a scope that ends after a line break does not count, because it is on the next line. So `^` in four selected lines finds four matches and not five. For the same reason `^` and `$` after the last line break of a file do not count.

#### 1.8 Highlights

- While the bar is open, the view highlights all matches in its visible lines with a colour of the theme. The current match also has a border (proposal).
- A match with many lines is drawn as a selection is drawn. An empty match is a thin bar 2 px wide (proposal).
- Only the view with the open bar highlights. A view that is not visible does not search; it searches again when it shows.

#### 1.9 Close

⎋ in the bar, or the close button: the bar goes away, the highlights go away, the focus goes to the text, and the current match stays selected (proposal). In 2017 JetBrains put the caret at the start of the match, and the report lists editors that keep the match selected [I140955].

⎋ in the text while the bar is open: with many carets, it removes all except the primary one, as in stage 1. Else it closes the bar and keeps the selection (proposal). The next ⎋ removes the selection.

#### 1.10 Replace

- **Replace** (button, or ⏎ in the replace field): if the primary selection is exactly a match, replace it, then select the next match after the new text. Else only select the next match. The next search starts after the new text, so a replacement that also matches is never replaced again ([Z54331]).
- **Replace All:** replaces all matches of the scope from one search of one version. This search has no limit of 100,000 matches. One transaction, one undo step. Carets and selections stay with their text, and the view does not scroll [I50215].
- **Many presses.** A Replace acts only on a result for the current version. If the search for the current version still runs, the press waits for it. Presses run one by one in their order (proposal).
- **The replacement text.** Without Regex it is literal. With Regex [RX]:
  - `$` and digits: a group by number. The first digit always belongs to the number; each next digit belongs to it only if the number stays a group of the pattern. `$0` is the whole match.
  - `${name}`: a named group. `${1}` is the same as `$1`, for a digit after the group. `$$`: one `$`.
  - `\n` a line break, `\t` a tab, `\\` a backslash, `\$` a dollar; a backslash before another character gives that character.
  - A `$` without a digit, `{` or `$` after it, or a group that does not exist, is an error. The replace field then has the colour of an error, its tooltip says why, and Replace does nothing.
- **Read-only file:** the replace row shows, but Replace and Replace All are disabled. Their tooltip says "The file is read-only." (proposal).
- **Limits.** Replace All of more than 1,000,000 matches changes nothing and says "More than 1,000,000 matches. Replace them in parts." (proposal).

#### 1.11 Many carets

All S2: they share the search with the bar, and they are the way to change a local name before Rename comes in step 6.

- **⌃G**, first press without a selection: select the word at the primary caret (a run of word characters, editor.md "Words"). Then the occurrences must be whole words (proposal). With a selection: occurrences of its text, also inside words.
- **⌃G**, next presses: find the next occurrence after the selection that ⌃G added last, with wrap. Add it as a new selection; it becomes primary; the view scrolls to it. The search is case-sensitive [MC]. If the next occurrence is already selected, nothing happens.
- **⌃⇧G:** remove the selection that ⌃G added last; the one before it becomes primary and the view scrolls to it. With one selection it does nothing (proposal).
- **⌘⌃G:** select all occurrences in the file at once [MC]. The primary selection stays where it was. If there are more than 1,000, nothing changes and the editor says "More than 1,000 occurrences." (proposal).
- **With the bar open and a search text,** ⌃G and ⌘⌃G use the search of the bar with its toggles and its scope [FR] [MC].
- The search runs in the background. Its result applies only if the document and the selections did not change in the meantime; else it is dropped, and the person presses again.
- Find with many carets: the seed and the origin come from the primary selection. Next, Previous and the incremental search leave one selection.

#### 1.12 Edges of Find

- **Edits while the bar is open.** Typing in any view of the document starts a new search. Until it comes, the old matches move through the changes (D4). The counter shows a number only for a result of the current version or a moved one.
- **Two views of one document.** Each view has its own bar, matches and current match. Replace All in view A changes the text for both; view B searches again; ⌘Z in B can undo it (editor.md, section 8).
- **200,000 lines.** The UI thread starts searches, finds a match in the sorted list by binary search, and draws only the visible matches. A list keeps at most 100,000 matches. For lines after the last kept match, the view asks the background for the matches of its visible range. Next after the last kept match asks the background for the first match after an offset. Previous at the wrap asks it for the last match before an offset.
- **Unicode.** A match never cuts a code point. It can start or end inside a grapheme cluster, for example `e` in a decomposed `é`; Verstack selects it exactly.
- **A reload from disk** is an edit, so the search runs again.

### 2. Comment with Line Comment

⌘/ [KM]. S2 in each file with a language. languages.md, section 5, gives the marker of each language, and the languages without line comments, where ⌘/ does nothing. In a file without a language it does nothing.

**Which lines.** The touched lines of all carets, as one decision for the whole command (proposal, so that all carets do the same).

**The decision.** A blank line has only whitespace. A commented line starts, after its whitespace, with `//` that is not a doc comment. `///` with no fourth `/` and `//!` start doc comments; `////` is a normal comment. If all touched lines that are not blank are commented, ⌘/ uncomments them. Else it comments all of them, also the commented ones. Blank lines do not count for the decision [I42765]. The check reads the text, not the syntax.

**Comment.**

- Touched lines that follow one another make a block. Each block gets the marker `// ` at one column. The column is after the longest whitespace prefix that all non-blank lines of the block share. Thus the markers stay with the code and do not go to column 0 (Rust defaults since 2020 [R1770] [R4942]).
- Blank lines in a block of two or more lines stay as they are (proposal, as [Z60785]).
- If all touched lines are blank, each gets `// ` after its whitespace. An empty line first gets the indent that ⏎ would give (section 5), or else the whitespace of the nearest non-blank line above it.
- A doc comment line gets `// ` before its `///` or `//!`, so ⌘/ twice gives the line back (proposal).

**Uncomment.** On each commented line remove the first `//` and one space after it, if there is one.

**Carets.**

- Without a selection, each caret then moves down one line and keeps its column in cells. This is the default of the setting "Move caret down after Comment with Line Comment action" [AS]. [I50200] reports that JetBrains also shifts the caret by the marker length, as a defect; we do not.
- On the last line the caret stays with its text.
- When all touched lines were blank, the caret goes after the new `// ` and stays on its line [I46256].
- With a selection, the selection stays on its text. Text inserted at its start becomes part of it, so the selection covers the whole lines with their markers.
- Carets on one line make one comment; carets that meet after the move merge.

**Block comment** ⌘⌥/: Later. rustfmt and Rust code use line comments.

### 3. Line commands

All S2, also in files without a language, except where marked.

| Action | Keys | Without a selection | With a selection |
|---|---|---|---|
| Duplicate Line or Selection | ⌘D | Insert a copy of the line below it. The caret goes to the copy at the same column [I38711]. On a last line without a line break, the copy still goes on a new line [I37578]. | Insert a copy right after the selection and select the copy, in the same direction [I57685]. |
| Delete Line | ⌘⌫ | Delete the line with its line break. The caret goes to the line that takes its place and keeps its column in cells (proposal; [TU] says the line start). On the last line, delete the line break before it; the caret goes up. The clipboard does not change. | Delete all touched lines [I39960]. |
| Move Line Up, Move Line Down | ⌥⇧↑, ⌥⇧↓ | Swap the touched lines with the line above or below, without re-indent [TU]. Carets and selections move with their text. | The same for the block of touched lines. |
| Start New Line | ⇧⏎ | Go to the real end of the caret line, then insert a line break with the indent of ⏎ (section 5). The text of the line does not change [SC]. | The selection goes away; the line of the caret end counts. |
| Join Lines | ⌃⇧J | Join the next line to the caret line, rules below. | Join all touched lines into one; a selection on one line joins the next line. |

**Many carets.** A command acts once on each line, also with many carets on it. Move Line moves each block by exactly one line [I52386]. Blocks that touch or overlap join into one. If one block cannot move, nothing moves (proposal).

**Edges.**

- Move Line Up on the first line and Move Line Down on the last line do nothing and leave no undo step.
- In a file without a final line break, Move Line swaps the texts of the lines and keeps the line breaks where they are. Thus the second-to-last line can move down, and the file still has no final line break [I33079].
- Delete Line on the only line removes its text. Duplicate of a selection that ends at column 0 inserts the copy at that column, so it duplicates whole lines.
- Each press is one undo step, also many presses of Move Line in a row (proposal).

**Join Lines** of line A and the next line B:

1. If A is the last line, nothing happens.
2. If A is blank, delete A with its line break; B keeps its indent.
3. Else remove the whitespace at the end of A, the line break, and the whitespace at the start of B.
4. With a current tree in Rust: if A ends with a line comment and B is a comment line of the same kind (`//`, `///` or `//!`), remove the marker of B and one space after it. Without a current tree, never remove a marker [O11096].
5. Put one space between them. No space if B is empty, if A ends with `(` or `[`, if B starts with `)`, `]`, `.`, `,`, `;` or `?`, or if both characters at the join are wide (East Asian Wide or Fullwidth) [Z21232] (proposal).
6. The caret goes to the join point, before the space. [TU] says "the beginning of the joined part"; the exact place is a proposal. After a join of a selection, the caret goes to the last join point.

Language-aware joins, for example of two string literals, are Later.

**Key conflicts.** Verstack binds none of these keys in the editor now (`crates/app/src/keymap.rs`). ⇧⏎ is Open in Right Split and ⌘⌫ is Delete (Later) in the Project tool window only, which has its own key context. ⌘⇧↑ and ⌘⇧↓ stay free for Move Statement.

### 4. Paired brackets and quotes

S2 in each file with a language. JetBrains has "Insert pair brackets", "Insert pair quote" and "Surround selection on typing quote or brace" on by default [SK]. languages.md, section 5, gives the quotes that pair and surround in each language other than Rust. In a file without a language, typing does what it does in stage 1.

**Brackets** `(`, `[`, `{`. Typing one at a caret without a selection inserts the pair if the character after the caret is a line end, whitespace, `)`, `]`, `}`, `,` or `;`. This is the rule for the next character (proposal; [Z549] and [Z588] show the same idea). Thus `(` before a word types one bracket. Brackets ignore the context, so this works without a tree and also in comments. Inside a string the next character is usually a letter or `"`, so no pair comes. `<>` is Later: in Rust, `<` is also a comparison.

**Double quote** `"`. It pairs only with a current tree, outside strings, character literals and comments, with the same rule for the next character. The character before the caret must not be a word character, unless the word before the caret is a string prefix: `r`, `b`, `br`, `c` or `cr`. Inside a string, also a raw one, `"` types one quote [R687].

**Single quote** `'`. Rust uses it for lifetimes and labels too, and [O5105] shows the cost of a wrong pair. It pairs only if all of these are true (proposal):

1. A current tree exists, and the caret is outside strings, character literals and comments.
2. The rule for the next character holds.
3. On the caret line, the last character before the caret that is not whitespace is `(`, `[`, `{`, `=` or `|`.

Thus `c == '`, `f('` and `{ '` pair, and `&'`, `<'`, `T: '`, `+ '`, `break '` and `<'a, '` type one quote. A missing pair costs one key; a wrong pair costs two.

**Type over.** When Verstack inserts a pair, it remembers it for that caret. If the person then types the closing character right before that remembered closer, the caret moves over it and nothing is typed. The pair is forgotten when the caret leaves the range from the opener to the closer, when either character is deleted, after undo or redo, and when another view changes the document. Nested pairs are remembered each. JetBrains also types over closers that it did not insert, if the brackets balance; we do not (proposal).

**Backspace in a pair.** ⌫ right after `(`, `[`, `{`, `"` or `'` with its closer right after the caret deletes both, also for a pair that the person typed [O14140].

**Surround.** Typing `(`, `[`, `{`, `"` or `'` with a selection puts the opener before it and the closer after it. The same text stays selected [SK]. A selection with many lines gets no re-indent.

**Many carets.** Each caret decides by its own context, in one transaction. The same key at carets with the same context gives the same result [I245086].

**Undo.** A pair joins the typing step, so one ⌘Z removes `()` with the text around it. A type over is no edit and does not end the typing step. ⌫ in a pair joins the deletion step. A surround is a step of its own (proposal).

**Input methods.** Marked text never pairs. A committed composition that is exactly one bracket acts as the typed bracket [O14410]. A committed quote never pairs: on many layouts a dead key composes the quotes.

**Without a current tree:** brackets pair, quotes never pair, type over, ⌫ in a pair and surround still work.

### 5. Indent from the syntax

S2 in Rust files with a current tree. JSON, JSON with Comments, TOML, YAML and Markdown have their own unit and rules of ⏎ and ⌫ in languages.md, section 5. Without a current tree, and in a file without a language, the rules of stage 1 apply (editor.md, section 3, Enter and Backspace).

**The unit** is 4 spaces, or a tab if the whitespace of the opener line ends with a tab, as in stage 1.

**The opener of a place P** is the innermost `{`, `(` or `[` before P that has no closer between it and P. Only bracket tokens of the tree count, not those inside strings, character literals and comments. A token that tree-sitter adds as missing does not count. Thus a tree with errors still gives an opener: tree-sitter keeps the tokens inside its error nodes.

**The indent for a new line at P:**

1. **Base:** no opener means no whitespace. Else the whitespace of the line of the opener, plus one unit.
2. **Closer first.** If the new line starts, after whitespace, with the closer of the opener, its indent is the whitespace of the line of the opener. This rule wins. If it starts with `{`, its indent is the base: rustfmt puts a `{` alone on its line after a condition of many lines.
3. **The line before** is the text from the start of the line before P up to P: for ⏎ in the middle of a line, the text before the caret. Its last token is its last token outside comments.
4. If that last token is `;`, `,`, `{`, `(`, `[` or `}`, or the line before has no token, or it is an attribute (`#[…]`, `#![…]`): the base.
5. Else, if the line before has more whitespace than the base, counted in columns: its whitespace. A continuation goes on. The same if its whitespace equals the base and it starts with a closer: `})` and then ⏎ for `.detach()`.
6. Else: the base plus one unit. A continuation starts, for example `let v = items` and then ⏎ for `.iter()`, or `A =>` in a match.

These steps are a proposal; JetBrains documents only that the indent follows the code style [SK]. We compared them with our own code, which rustfmt formats: 99.8% of 18,181 lines get the indent of rustfmt.

**⏎** (S2, replaces the S1 indent rule when a current tree exists):

- In code: the new line gets the indent above. The whitespace after the caret goes away, as in stage 1. If the text after the caret starts with the closer of an opener on the caret line, as in `{|}`, `(|)` or `[|]`, the closer goes to its own line with the whitespace of the opener line, and the caret goes to an empty line between them with the base indent. `{}` did this in stage 1; now `()` and `[]` do it too (proposal).
- Inside a string literal, also a raw one: insert only a line break. No indent, and no text is removed, because whitespace in a string is its content (proposal).
- Inside a block comment: the rule of stage 1.
- Inside a line comment with text after the caret: the new line gets the whitespace of the comment line, the same marker (`//`, `///` or `//!`) and one space, then the text after the caret without its leading whitespace. Thus the text stays a comment.
- At the end of a doc comment line: the new line gets the same marker and one space. At the end of a `//` comment: no marker (proposal).

**A typed closer.** If the person types `}`, `)` or `]`, and only whitespace is before the caret on its line, and it closes the opener of the caret, the whitespace becomes that of the line of the opener. It is one edit with the typed character. A type over (section 4) comes first. If the line of the caret has only whitespace, and the next text after one line break and whitespace is a remembered closer of the same character, the blank line goes away and the caret goes after that closer. So a person who types `{`, ⏎ and `}` gets one `}`, not two. JetBrains can reformat the whole block on `}` [SK]; that is Later.

**Paste.** The pasted lines move together to the right indent if the paste is one of these:

- a whole-line piece of editor.md, section 4, which goes to the start of the caret line;
- text that ends with a line break, pasted at column 0 or in the whitespace of a blank line.

The first pasted line that is not blank gets the indent for a new line at that place, with the closer rule if it starts with a closer. All other lines move by the same number of columns, so their inner shape stays. JetBrains calls this "Indent block" [SK]. Blank lines stay empty. Paste and indent are one undo step. Other pastes do not change the indent (proposal).

**⌫ in the indent.** On a line with only whitespace, with the caret at its end and no selection:

- if the caret is right of the indent that the rules above give for this line, ⌫ removes the whitespace back to that indent;
- else ⌫ deletes the whitespace and the line break before it, so the caret goes to the end of the line above. On the first line it deletes only the whitespace.

On a line with code, ⌫ in the whitespace keeps the stage 1 rule. JetBrains calls the default "To proper indent position" [SK]; the exact steps are a proposal.

**The tree is old.** Typing a key starts a parse at once. After a key, a file of 200,000 lines parses again in about 25 ms (ROADMAP), and a smaller file faster. A person types slower, so the tree is nearly always current. If it is not, the stage 1 rules apply to that one key. The editor never moves text later, when the tree comes.

### 6. Matching bracket

S2: highlight the matching bracket. JetBrains has "Matched brace" on by default [CE].

- If the primary caret is right after a closer or right before an opener, Verstack highlights that bracket and its match with a colour of the theme [CE]. If both are true, the closer before the caret wins (proposal).
- Only `()`, `[]` and `{}` tokens of a current tree count, not those in strings and comments.
- No highlight for a bracket without a match, and none without a current tree. Unmatched brackets come with the errors of the server in step 3.
- Only the primary caret highlights (proposal).

### 7. Later

- Block comment ⌘⌥/, and its settings "Line comment at first column", "Add a space at comment start", "Block comment at first column".
- The comment markers, pairs and indent rules of the languages after group 1 of `docs/ROADMAP.md`, with each language.
- Move Statement ⌘⇧↑ and ⌘⇧↓ [KM] [SC]: it needs statement rules for Rust.
- Split Line ⌘⏎ and Start New Line Before Current.
- Move Caret to Matching Brace ⌃M, Move Caret to Code Block Start and End ⌘⌥[ and ⌘⌥] [KM].
- Pairs of `<>` and of `|` in closures [R6640]. Jump outside a closer with ⇥ [SK].
- Reformat block on typing `}`, the other modes of "Reformat on paste", Auto-Indent Lines ⌃⌥I [KM].
- Skip an occurrence with ⌘G after ⌃G [MC].
- Search history ⌥↓ [FR], fields with many lines, Preserve Case, Exclude, preview of a regex replacement, case changes `\l \u \L \U \E` in a replacement [RX], marks of matches on the scrollbar.
- A search over the pieces of the rope without a copy (see "Contract").
- Find in Files ⌘⇧F comes in stage 3.

## Edges

**200,000 lines** (`/tmp/big.rs` of editor.md). The UI thread never searches. Line commands and Replace All over all lines need fast large edits from `text` (see "Contract"). Limits (proposal, not measured): the first search result for a word in under 100 ms; Replace All of 200,000 matches in under 1 s, with under 50 ms of it on the UI thread; ⌘A then ⌘/ in under 100 ms.

**A line of 1 MB.** The search works on bytes, so a long line costs nothing more. Highlights use the byte range of the visible part. The seed limit of 1,000 bytes keeps such a line out of the find field.

**Unicode.** Search case folding, Words and the comment column work on Russian text and CJK as on Latin text. [Z59410] shows a toggle that failed on CJK lines.

**Slow or no syntax.** Each function says what it does without a current tree. Find, Duplicate, Delete Line, Move Line and Comment do not need the tree.

**Lessons from issue trackers.**

| Issue | What happened | Lesson |
|---|---|---|
| [O8424], [I47178] | `^` and `$` were counted but not replaced; counts of `^` were wrong. | Empty matches count, move with Next and take a replacement. |
| [O5809] | ⏎ in an empty field or with a bad pattern opened another bar. | No search text or a bad pattern: Next, Previous and Replace do nothing. |
| [I197376] | ⌘A then ⌘F froze on a file of 15 MB. | Never put a large selection into the field. |
| [I142366] | A regex search never finished. | Use a library that searches in linear time. |
| [Z54331] | Replace All repeated forever when the new text matched again. | Replace the matches of one search of one version. |
| [I50215], [Z35829] | Replace All in a selection jumped away and lost the scope; the scope stayed after the bar closed. | Keep the scope and the carets with their text; the scope ends with the bar. |
| [O5105], [R687] | A lifetime got a second `'`; a `"` in a raw string closed it. | Pair quotes only from the local context. |
| [O14140] | ⌫ in `()` left `)`. | ⌫ deletes both in an empty pair. |
| [O14410] | An input method composed `(`, and no pair came. | A committed single bracket acts as typed. |
| [I52386] | Two carets on one line moved it by two lines. | A line moves once. |
| [I37578], [I33079] | Duplicate glued the copy to the last line; the line above the last could not move down. | Treat a missing final line break as a line end. |
| [O11096] | Join Lines removed `#` in `#456` as if it were a comment marker. | Remove a marker only between real comments, from the tree. |
| [R1770] | Comments at column 0 fought rustfmt. | Put `// ` at the code indent. |

## Contract

Each function a person can call is an action with a stable ID, as in stage 1. `editor` owns all behaviour of sections 1 to 6. Only `editor` and `app` know GPUI, and the types of GPUI Kit stay in `app` (skill `gpui`).

### `text` gives

| What | Rule |
|---|---|
| Search in a snapshot | Input: a snapshot, the search text, Regex, Match Case, Words, an optional scope, a stop flag and a limit. Output: the version, sorted matches that do not overlap, a flag "more than the limit", or the error of the pattern. Rules of 1.7. It runs on a background thread and may copy the text of the snapshot once. It checks the stop flag after each match and then drops its result; a newer search never waits for it. |
| One match near an offset | The first match at or after an offset, and the last match before an offset, with the same input. For Next past the limit, for ⌘G with the bar closed, and for ⌃G. |
| The replacement of a match | The text for one match by the rules of 1.10, or the error of the replacement. |
| Large edits | One transaction of 200,000 edits, and its undo, in under 50 ms on the UI thread. Measured in a release build: 11 ms, and 7 ms for the undo. |
| Matches that stay with the text | Exists. The editor keeps old matches in `Anchors` and drops them when `Document::patches_since` gives nothing. The In Selection scope needs the other sides, so the editor moves it with `Patch::move_offset`: its start with `Side::Before`, its end with `Side::After`. |

**Regex over a rope.** We checked the versions in `Cargo.lock` and the current ones:

| Library | Searches the rope without a full copy | Groups for `$1` | Unicode word boundaries | State |
|---|---|---|---|---|
| `regex` 1.13.2 | No: one `&str` or `&[u8]` only [RG] | Yes | Yes, also `\b{start-half}` and `\b{end-half}` | In `Cargo.lock`, through GPUI Kit. Searches in linear time. |
| `regex-automata` 0.4.19 | Partly: its full and lazy DFAs can take one byte at a time, which its documentation names for text that is not in one piece [RA] | No: the DFAs give only the ends of a match; the PikeVM, the backtracker and the meta engine need one slice | Only by a heuristic: a DFA stops at bytes outside ASCII [RA] | In `Cargo.lock`. |
| `regex-cursor` 0.1.5 | Yes: the meta engine over a cursor of chunks, which must also go back [RC] | Yes | Yes, if no chunk cuts a code point; chunks of ropey 2 are `str` | MIT OR Apache-2.0. Last release 2025-02-26. Its author calls it a prototype. Open issue #8 (2026-12-22): its literal prefilter can skip matches in a text of many chunks. Its support of ropey 2 is open draft #6; until then we would write the cursor over `Snapshot::chunks` ourselves. Helix uses it with ropey 1. |

**Decision for S2:** the search copies the text of the snapshot into one string on the background thread and uses the meta engine of `regex-automata` 0.4.19, the engine inside `regex` 1.13.2. The API of `regex` cannot end a search inside the text and still see the text after that point, and In Selection needs this. A skipped match in Replace All loses work without a word, so correctness wins. The copy costs memory equal to the file for the time of one search, at most 128 MB, the largest file that `project` opens. `text` gets `regex` as a dependency at the version that is in `Cargo.lock`, so no new crate is built. A search without a copy is Later, after a measurement shows that the copy costs too much: then `regex-cursor` with issue #8 fixed, or plain text over the chunks with `memchr` 2.8.4.

### `syntax` gives

All answers are for the version of the `Syntax`. The editor uses them only when that version is the current one.

| What | Rule |
|---|---|
| Language data | For Rust: the line comment marker `//`, the doc markers `///` and `//!`, the bracket pairs `()`, `[]`, `{}`, the quotes `"` and `'`, the string prefixes `r`, `b`, `br`, `c`, `cr`. No tree is needed. |
| The context at an offset | Code, string literal (also raw), character literal, line comment (and which marker), block comment. tree-sitter-rust 0.24.2 has these as `string_literal`, `raw_string_literal`, `char_literal`, `line_comment` with its doc markers, and `block_comment`. |
| The opener of an offset | The bracket token and its offset, by the rule of section 5. |
| The match of a bracket | For a bracket token at an offset, the offset of its matching token, or nothing. |
| The indent of a line | The whitespace for a new line at an offset (rules 1 to 6 of section 5), and for a line that starts with a closer. It reads the lines from the snapshot of the tree. |
| The last token of a range | Outside comments, for rule 3 of section 5, and whether a line ends with a line comment, for Join Lines. |

Cost: each answer reads only the nodes on the path from the offset to the root and their children, never the whole file. Each one takes under 1 ms on 200,000 lines (proposal).

### `editor` gives and does

- The commands of sections 2 to 6, with new actions for each function with a key in this file.
- **A search session of a view:** the search input, the scope, the matches with their version, the current match and the origin. It starts searches on snapshots, keeps at most one waiting search (the newest), moves old matches through the changes, draws the highlights and the scope, and does Next, Previous, Replace and Replace All.
- **Calls from `app`:** open a session with an input; change the input; close; Next and Previous, also with an input when no session is open (⌘G with the bar closed); Replace with a replacement; Replace All with a replacement; the seed for the field (the text, or "turn on In Selection").
- **Events to `app`:** the state changed (counter text, error of the pattern, error of the replacement, a search runs); ⎋ in the text asks to close the bar.

### `app` gives and does

- The bar of section 1.2 in each tab, with the `Input` and the buttons of the kit. The window keeps the last search text, replace text and toggles.
- A key context of the bar for ⏎, ⇧⏎, ↑, ↓, ⎋, ⇥ between the fields, the toggles and Replace All. ⌘F, ⌘R, ⌘G and ⌘⇧G are actions of the tab, so they work when the focus is in the text or in the bar. The other keys of this file are bound in the key context of the editor.
- When the editor sends a state, the bar draws it. After ⎋ or the close button, `app` closes the session and focuses the text.
- The menu gets Edit (Find…, Replace…, Find Next, Find Previous, Add Selection for Next Occurrence, Select All Occurrences, Duplicate Line or Selection, Delete Line, Join Lines) and Code (Comment with Line Comment, Move Line Up, Move Line Down), as JetBrains has them (proposal). Bind the keys before the menus, as for stage 1.
- For a read-only file, `app` disables Replace and Replace All. The editor also refuses edits.

## Done when

Test files: `/tmp/big.rs` of editor.md, and a Rust file of this repository.

1. **Find.** Select `snapshot` on one line, press ⌘F: the field shows it, the counter shows `1/N`, all visible matches are highlighted. ⏎ and ↓ go forward, ⇧⏎ and ↑ go back, ⌘G and ⌘⇧G do the same in the field and in the text. ⏎ on the last match goes to the first. ⎋ closes the bar; `snapshot` stays selected; the highlights go.
2. **Options.** In a file with `Строка` and `строка`, Match Case changes the count from 2 to 1. With Words, `count` does not find `counter`. ⌃⌥C, ⌃⌥W and ⌃⌥X switch the toggles.
3. **Bad pattern and no match.** With Regex on, type `(`: `Bad pattern`, and ⏎ does nothing. Type `zzzz`: `0 results` in the colour of an error.
4. **Replace.** ⌘R on a function: replace `old` by `new` one by one with ⏎ in the replace field, then Replace All. One ⌘Z undoes Replace All. With Regex, `(\w+): (\w+)` and `$2: $1\n` swap the words and add a line break.
5. **In Selection.** Select four lines, press ⌘R: In Selection is on. Regex `^`, replacement `// `, Replace All: only those lines change; the selection and the caret stay; ⎋ ends the scope, and a new ⌘F searches the whole file.
6. **Two views.** Open the bar in the left view. Type in the right view above a match: the highlights in the left view move, and the counter updates. Replace All in the left view. In the right view, the first ⌘Z puts the carets where the left view had them (editor.md, section 5), and the second one undoes Replace All.
7. **200,000 lines.** In `/tmp/big.rs`, ⌘F and type `строка`: no key in the field waits, the counter shows `100000+`, highlights show also at ⌘End. Replace All with `line` ends within 1 s, the caret blinks during the work, and one ⌘Z undoes it.
8. **Read-only.** In `ro.txt` of window.md, ⌘F finds text, and Replace and Replace All are disabled.
9. **Comment.** On an indented line ⌘/ gives `// ` at the indent and moves the caret down; three presses comment three lines; three ⌘Z undo them one by one. Select lines with code, a blank line and a comment: ⌘/ comments the code and the comment and skips the blank line; ⌘/ again gives the old text. `/// doc` becomes `// /// doc` and back. On an empty line inside a function, ⌘/ gives `// ` at the indent of the function body, and the caret stays after it.
10. **Duplicate and Delete Line.** ⌘D on a line: the copy is below, the caret at the same column. ⌘D on a selected word selects the copy. ⌘D on a last line without a line break gives two lines. ⌘⌫ deletes the line and does not change the clipboard.
11. **Move Line.** ⌥⇧↓ moves a line down; ⌥⇧↑ on line 1 does nothing and ⌘Z then undoes the previous command. Two carets from ⌃G on one line: ⌥⇧↑ moves the line by one. In a file without a final line break, the line above the last moves down, and the file still ends without a line break.
12. **Join and New Line.** ⌃⇧J on `foo(` with `    a,` below gives `foo(a,`; on `// one` with `// two` gives `// one two`; on `#123 and` with `#456` in a `.txt` file keeps `#456`. ⇧⏎ in the middle of `let x = 1;` adds an indented empty line below and does not cut the line.
13. **Pairs.** `(` gives `()`; typing `)` moves over it; ⌫ in `()` deletes both. `(` before a word gives one `(`. `"` inside a string gives one `"`. `fn f<'a>(x: &'a str)` types without an extra quote; `c == 'x'` gets its pair. Select `name` and type `"`: `"name"` with `name` still selected.
14. **Indent.** ⏎ in `foo(a, |b)` puts `b)` on a new line with 4 more spaces. On an empty line in a nested block, type `}`: it moves to the indent of its `{` line. ⏎ after `let v = items` indents by 4 for `.iter()`; after `.collect();` the next line returns to the block indent. ⏎ inside a multi-line string adds no spaces.
15. **Paste and ⌫.** Copy a line of depth 2 without a selection and paste it on a line of depth 1: it gets depth 1. On an empty line at the right indent, ⌫ removes the line, and the caret goes to the end of the line above.
16. **Matching bracket.** With the caret after a `}` that closes a function, both braces are highlighted; inside a string `"(}"` nothing is.
17. **Occurrences.** Caret in `count`: ⌃G selects it, ⌃G again adds the next whole word `count`, not `counter`. ⌃⇧G removes it. ⌘⌃G selects all; typing `total` changes all; one ⌘Z undoes it.
18. **Many carets.** With three carets from ⌥⇧ click, ⌘/, ⌘D, ⌥⇧↓ and ⌃⇧J each act at all three, and each is one ⌘Z.

## Sources

JetBrains documentation, version 2026.3:

- [KM] Keymap reference, macOS: https://www.jetbrains.com/help/idea/llms-keymap-macos.md
- [FR] Find and replace text in a file: https://www.jetbrains.com/help/idea/finding-and-replacing-text-in-file.html
- [MC] Multiple cursors and selection ranges: https://www.jetbrains.com/help/idea/multicursor.html
- [RX] Find and replace text using regular expressions: https://www.jetbrains.com/help/idea/tutorial-finding-and-replacing-text-using-regular-expressions.html
- [SC] Write and edit source code: https://www.jetbrains.com/help/idea/working-with-source-code.html
- [TU] Tutorial: work with code in the editor: https://www.jetbrains.com/help/idea/work-with-code-in-editor.html
- [SK] Settings, Smart Keys: https://www.jetbrains.com/help/idea/settings-smart-keys.html
- [AS] Advanced Settings: https://www.jetbrains.com/help/idea/advanced-settings.html
- [CE] Settings, Code Editing: https://www.jetbrains.com/help/idea/code-editing.html
- Code style, Java, "Comment Code" (the options that the Rust plugin took over): https://www.jetbrains.com/help/idea/code-style-java.html

Libraries, read in `~/.cargo/registry/src` and in their repositories:

- [RG] `regex` 1.13.2: `src/lib.rs` (syntax, empty matches, half word boundaries), `src/builders.rs`.
- [RA] `regex-automata` 0.4.19: `src/lib.rs` (searches that explore one state at a time), `src/hybrid/dfa.rs` and `src/dfa/dense.rs` (Unicode word boundaries).
- [RC] `regex-cursor` 0.1.5: https://github.com/pascalkuthe/regex-cursor, `README.md`, `src/cursor.rs`, `src/engines/meta/regex.rs`, issues #6 and #8; crates.io for versions and license.
- tree-sitter-rust 0.24.2: `src/node-types.json`.
- Verstack: `crates/text/src`, `crates/syntax/src`, `crates/editor/src`, `crates/app/src/keymap.rs`, `crates/app/src/tab.rs`.

Issues:

- JetBrains: [I47349](https://youtrack.jetbrains.com/issue/IJPL-47349), [I135810](https://youtrack.jetbrains.com/issue/IJPL-135810), [I197376](https://youtrack.jetbrains.com/issue/IJPL-197376), [I133349](https://youtrack.jetbrains.com/issue/IJPL-133349), [I142435](https://youtrack.jetbrains.com/issue/IJPL-142435), [I136563](https://youtrack.jetbrains.com/issue/IJPL-136563), [I50055](https://youtrack.jetbrains.com/issue/IJPL-50055), [I50027](https://youtrack.jetbrains.com/issue/IJPL-50027), [I142366](https://youtrack.jetbrains.com/issue/IJPL-142366), [I140955](https://youtrack.jetbrains.com/issue/IJPL-140955), [I50215](https://youtrack.jetbrains.com/issue/IJPL-50215), [I47178](https://youtrack.jetbrains.com/issue/IJPL-47178), [I42765](https://youtrack.jetbrains.com/issue/IJPL-42765), [I46256](https://youtrack.jetbrains.com/issue/IJPL-46256), [I50200](https://youtrack.jetbrains.com/issue/IJPL-50200), [I38711](https://youtrack.jetbrains.com/issue/IJPL-38711), [I37578](https://youtrack.jetbrains.com/issue/IJPL-37578), [I57685](https://youtrack.jetbrains.com/issue/IJPL-57685), [I39960](https://youtrack.jetbrains.com/issue/IJPL-39960), [I52386](https://youtrack.jetbrains.com/issue/IJPL-52386), [I33079](https://youtrack.jetbrains.com/issue/IJPL-33079), [I245086](https://youtrack.jetbrains.com/issue/IJPL-245086), [R687](https://youtrack.jetbrains.com/issue/RUST-687), [R6640](https://youtrack.jetbrains.com/issue/RUST-6640).
- Rust plugin of JetBrains: [R1770](https://github.com/intellij-rust/intellij-rust/issues/1770), [R4942](https://github.com/intellij-rust/intellij-rust/pull/4942).
- OpenIDEA: [O8424](https://github.com/l0ng-ai/openidea/issues/8424), [O5809](https://github.com/l0ng-ai/openidea/issues/5809), [O5105](https://github.com/l0ng-ai/openidea/issues/5105), [O14140](https://github.com/l0ng-ai/openidea/issues/14140), [O14410](https://github.com/l0ng-ai/openidea/issues/14410), [O11096](https://github.com/l0ng-ai/openidea/issues/11096).
- Zed: [Z35829](https://github.com/zed-industries/zed/issues/35829), [Z54331](https://github.com/zed-industries/zed/issues/54331), [Z60785](https://github.com/zed-industries/zed/issues/60785), [Z21232](https://github.com/zed-industries/zed/issues/21232), [Z59410](https://github.com/zed-industries/zed/issues/59410), [Z549](https://github.com/zed-industries/zed/issues/549), [Z588](https://github.com/zed-industries/zed/issues/588).

**Not found or not checked:**

- We did not run a JetBrains IDE. We did not read the source of IntelliJ IDEA Community.
- JetBrains documents no key for Replace All and no key for Match Case and Words on macOS; it documents ⌃⌥X for Regex.
- Where JetBrains puts the caret after ⎋ in the find bar now: the issues from 2017 disagree.
- How RustRover comments blank lines and doc comments, and where it puts the markers of lines with different indents.
- The commit that set the Rust defaults (marker at the code indent, a space after it). [R1770] says that the maintainer did it; the issue closed in February 2020.
- When RustRover pairs `'`, and whether it pairs brackets inside strings and comments.
- The exact steps of "To proper indent position" for ⌫, and the indent rules of RustRover after ⏎.
- Whether Delete Line keeps the column: [TU] says the caret goes to the line start.
- The speed of the copy and the search on 200,000 lines: we ran no builds. Check 7 measures it.

## Decisions

| # | Decision | Why |
|---|---|---|
| 1 | ⌃G, ⌃⇧G and ⌘⌃G are S2; skip with ⌘G is Later. | They share the search, and they replace Rename until step 6. |
| 2 | A selection with a line break turns on In Selection for ⌘F and ⌘R. | The fields take one line; JetBrains does it for ⌘R. |
| 3 | Next and Previous wrap at once, without a second press. | [I50055]; the counter shows the place. |
| 4 | ⎋ keeps the current match selected. | Typing can then replace it. |
| 5 | The regex syntax is that of the Rust `regex` library. | Linear time; no new crate. |
| 6 | The search copies the text once in the background. | `regex` needs one slice; `regex-cursor` can skip matches (#8). |
| 7 | A list keeps at most 100,000 matches; the counter shows `100000+`. | Memory stays small; Next still works past it. |
| 8 | Replace runs only on a result for the current version; presses wait in order. | No replacement of a stale match. |
| 9 | Comments go at the shared indent with a space; blank lines in a block stay. | Rust defaults since 2020; rustfmt style. |
| 10 | Doc comments are not commented lines: ⌘/ adds `// ` before them. | ⌘/ twice gives the line back. |
| 11 | Block comment and Move Statement are Later. | Rust code uses line comments; statements need their own rules. |
| 12 | Brackets pair by the next character only; quotes need a current tree. | Brackets need no context; quotes do. |
| 13 | In Rust, `'` pairs only after `(`, `[`, `{`, `=` or `\|`. | Lifetimes and labels are common in Rust. |
| 14 | Type over only for pairs that Verstack inserted; ⌫ deletes any empty pair. | Predictable without a full bracket balance. |
| 15 | Pairs and syntax indent apply only in files with a language: Rust, and the formats of languages.md, section 5. | No apostrophe problem in text files. |
| 16 | The syntax indent applies only with a current tree, else the stage 1 rule. | The editor never waits and never moves text later. |
| 17 | Paste re-indents only whole lines, as "Indent block". | Simple and exact; "Indent each line" needs a parse after the paste. |
| 18 | The matching bracket highlight is S2; ⌃M is Later. | It reuses the opener rule and costs little. |
| 19 | `text` must apply 200,000 edits in under 50 ms. | Replace All and ⌘A ⌘/ on large files. |
| 20 | Menus Edit and Code show the new functions. | The menu shows the keys. |
