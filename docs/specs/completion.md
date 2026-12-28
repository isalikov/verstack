# Completion and Parameter Info

Stage 2, step 5 of the [roadmap](../ROADMAP.md). While the person types, a list of names opens at the caret. ⏎ or ⇥ puts the chosen name into the code, with the parentheses and the `use` line that it needs. Inside the parentheses of a call, a popup shows the parameters and marks the current one. The path to the server is in [language-server.md](language-server.md), section 7.

State: the server side exists in `language` and `lsp` (the contract below). The list, Parameter Info and the accept in `editor` and `app` are planned.

Marks: **Proposal**: our decision, not a fact of another product. The lead accepted all of them on 2026-12-28. **Later**: not in step 5; the table "Step 5 and later" says what the person loses. Codes in square brackets point to "Sources". We read rust-analyzer at tag `1.101.0` of rust-lang/rust (`src/tools/rust-analyzer`) and the LSP specification 3.17. From JetBrains we read the docs of 2026.3, the macOS keymap, the registry of RustRover 2026.3.3 that is on this Mac, and issues. We did not run RustRover. We ran rust-analyzer 1.101.0 on a sample crate; section 10 has the results.

## Purpose

The person writes code without looking up names. After `acc.` the fields and methods of `acc` show; `gsf` finds `get_some_field`; ⏎ adds `get_some_field()`. A type from another module comes with its `use` line, and one ⌘Z takes both back. Typing never waits for the list, and the list never puts in a name that the person did not see selected.

## 1. What JetBrains does

- **Basic Completion** is ⌃Space. By default the list also opens by itself while the person types [AC]. A second ⌃Space widens the list. Type-Matching Completion is ⌃⇧Space [KM].
- **⏎** or a double click puts the selected item to the left of the caret; the text after the caret stays. **⇥** replaces the identifier to the right of the caret [AC].
- **Typing narrows the list.** Any part of a name matches, also from its middle. For camelCase and snake_case names the first letters of the words are enough [AC]. In RustRover 2026.3.3 the match from the middle is on [RR].
- **Settings** [AC]: case matching (off, first letter, or all letters); insert the only item at once after ⌃Space; sort by name in place of relevance (off; also a toggle in the list); accept with space, dot or brackets (off by default); add parentheses to functions (on); a documentation popup for the selected item after a delay.
- If the items come too slowly, the list may not open by itself; ⌃Space still opens it [AC]. RustRover does not show a late list if the caret or the document changed in the meantime [RR].
- JetBrains shows the list after a short wait with the items that are ready. Then the few most relevant rows that the person sees stay in place while more items come [I56311].
- **Parameter Info** is ⌘P. It opens by itself 1,000 ms after an opening bracket, or after a function is chosen from the list. A setting shows the full signature with the name and the return type [RI] [AC] [KM]. The popup shows at most 20 rows [RR].

Lessons from issues:

| Issue | What went wrong | Lesson |
|---|---|---|
| [I62023], [I214822] | An exact match was not first | The exact match is the first row |
| [I15723] | An LSP client ignored the order of the server | Use the sort text of the server |
| [I56311] | In Search Everywhere, late results moved another row under ⏎; completion keeps its top rows still | ⏎ takes the row that the person sees selected |
| [I28884], [I180417], [I50473], [I188992] | Completion ate the next word, or inserted where it had to replace | ⏎ keeps the text after the caret; ⇥ replaces only the identifier after the caret |
| [I32860], [I31313], [I57340] | With several carets, typing closed the list and added characters; a caret jumped | Several carets need their own design (section 3.3) |
| [I33964], [I104208], [I57448] | Undo of a completion left broken code, undid all the typing, or put the caret at the start | The accept is one undo step of its own and restores the typed text and the caret |
| [I252417], [I42708], [I178445], [I27308] | The list selected a random item, or not the first one | The first row is always selected |
| [I54561] | The list blocked `[` typed with ⌥ on a Finnish layout | The list takes only its own keys |
| [I123164] | A save on loss of focus failed while the list was open | Loss of focus closes the list. Verstack does not save on loss of focus (the owner, 2026-12-28) |
| [I28059] | Users got `()()` | No parentheses before an existing `(` |
| [I28711] | ⇥ typed a tab when it had to act on the completion | ⇥ belongs to the list while the list is open |
| [I238819] | The list blinked while the person typed | The open list changes its rows in place |
| [I31713] | A documentation popup took the focus from the list | Popups never take the focus from the editor |
| [IR21060] | After `::` and one more letter the list went away | Typing in the word filters the open list |
| [I34752] | Parameter Info stayed after the caret left the call | Close it when the caret leaves the call |
| [I41830] | Parameter Info closed when typing started | It stays while the caret is in the call |
| [I51309], [I131884], [I29505], [I49437], [I28939] | Parameter Info covered the edited code, jumped beside the list, or stood at a wrong line | A fixed side, away from the list and the caret line |
| [I29015] | Parameter Info closed when the mouse crossed an error underline | The mouse does not close it |
| [I31271], [I56085], [I49335] | The current parameter was hard to see, also in dark themes | Mark it with weight and colour |
| [I138985], [I55980] | Parameter Info slowed typing | Nothing waits on the UI thread |

## 2. What rust-analyzer gives

All facts are from the source [RAreq] [RAproto] [RAcomp] and from section 10.

- **Trigger characters** are `:`, `.`, `'` and `(`. `(` gives items only inside `pub(…)`; after `add(` the list was empty. One `:` gives null, `::` gives the path items.
- **Not filtered.** The server returns all items of the scope, whatever the person typed: `acc.gsf` gave 27 items, also `balance` and `deposit`. Only the items that need an import depend on the typed name. An empty name gives none of them, one or two characters find them by prefix, and three or more by a fuzzy match. The source says that the client must order the items by relevance and by the match with the typed text [RAitem].
- **`isIncomplete` is always true.** LSP then says: ask again as the person types, and replace all items [LSP].
- **`sortText`** is the relevance as 8 hex digits, the best first. **`filterText`** is the name without parentheses: `deposit` for the label `deposit(…)`. **`preselect`** marks every item with the top score: 5 items after `acc.`.
- **Edits.** With insert and replace support, each item has two ranges. After `acc.dep|xyz` the insert range covers `dep` and the replace range covers `depxyz`. The ranges hold the caret and stay on one line, as LSP demands.
- **Snippets.** By default a function comes as `deposit(${1:amount}, ${2:note})$0`. With the setting `completion.callable.snippets` = `add_parentheses` it comes as `deposit($0)`; without parameters `get_some_field()$0`. A function that returns `()` in a statement gets `;` after `)`. If a `(` already follows the name, no parentheses come [RAfn]. Without snippet support, a function comes as its name only, and the postfix items (`.match`, `.dbg`, `.let`) do not come.
- **Imports come only from resolve,** and only if the client can resolve `additionalTextEdits`. Each item has data for resolve. A resolve computes the whole list again at the saved position, finds the item by its label and a hash, and adds the import edits. It took 5 ms. If it does not find the item, it returns the item unchanged, without an error. It does not check the version of the document.
- **More edits without resolve.** A postfix item deletes the receiver: `.box` on `acc.` gives `Box::new(acc)` and a deletion of `acc.`.
- **Parameter hints.** An item with parameters carries a command that asks the client for Parameter Info, if the client lists that command as one it knows.
- **Comments and strings.** In `// acc.` and `/// acc.` the answer was null; in a plain string it was empty. In a format string, `println!("{ac` gave the local names.
- **While the files load**, completion and signature help answer null at once.
- **An edit during the question.** The server does not answer "content modified" for completion and resolve. It computes them again on the newer text, at the old position [RAdisp]. Thus an answer can belong to a newer text than its question. Signature help answers "content modified" (-32801).
- **Signature help** takes the innermost argument list, generic argument list or struct literal that holds the caret. Right after the inner `)` the caret belongs to the outer call. One signature comes, with the current parameter. That number can be past the last parameter: `add(1, 2, |)` gave 2 for two parameters. Macros give null. The parameter ranges in the label are in UTF-16 units, also when the positions are UTF-8. In `fn größe(&self, ä: u8, …)` the range of `ä: u8` starts at 16; in UTF-8 it starts at byte 18. LSP defines them in UTF-16 [LSP]. With the setting `signatureInfo.detail` = `parameters` they are UTF-8 byte lengths [RAsig].

## 3. When the list opens and closes

### 3.1 Open

Proposal, from section 1:

1. **While typing an identifier.** The person types a word character: a Unicode letter, mark or digit, or `_` (editing.md, section 1.7). The word before the caret must start with a letter or `_`. One character is enough, as in JetBrains. A digit at the start of a word does not open the list.
2. **After `.`** and **after the second `:` of `::`**. After `'` too: the server gives lifetimes and labels there, and an empty answer opens nothing.
3. **⌃Space** asks at the caret anywhere, also in a comment or a string. If exactly one item matches, Verstack puts it in at once (proposal; JetBrains has a setting for this). If no item matches, a hint says "No suggestions".

Only typed characters open the list: not a paste, an undo, a reload or a commit of an input method that is longer than one character. A list from items 1 and 2 opens only if the answer has a match. Such an answer shows only if the document and the caret are the same as at the question.

### 3.2 Close

The list closes on:

1. ⎋, or an accept (section 5).
2. A typed character that is not a word character. The character is typed as usual, and nothing is put in (the JetBrains default). If it is `.` or the second `:`, a new list starts.
3. A caret move by any key or click, except typing and ⌫ in the word. ↑ and ↓ belong to the list.
4. ⌫ before the start of the word. The list also closes when the word becomes empty, except when it opened after `.`, `::` or with ⌃Space.
5. No row matches after the newest answer.
6. Any edit that is not typing at the caret: a paste, undo, redo, a reload, an edit in another view.
7. A scroll, a click outside, loss of focus, and the end of the active state of the window.
8. A stop or restart of the server.

### 3.3 Comments, strings, several carets, input methods

- **Comments and strings.** With a current tree, the list does not open by itself in a comment or a string. rust-analyzer gives nothing in comments, and words in strings are not names. ⌃Space works there, so the names of a format string are one key away (proposal).
- **Several carets.** The list does not open by itself. ⌃Space shows the hint "Completion works with one caret." (proposal). JetBrains completes at all carets, but its issues show bugs there [I32860] [I31313] [I57340]. Postfix items and imports would also need one edit per caret. Later.
- **Input methods.** While marked text exists, the list does not open, and an open list closes. The keys go to the input method first (editor.md). A commit of one character acts as a typed character.

## 4. Filter and order

**Verstack filters and sorts** (proposal). rust-analyzer does not filter, and LSP gives this work to the client [LSP]. On each key while the list is open:

1. Verstack filters the rows that it has by the new typed text at once, in the same frame.
2. It cancels the question on its way and asks again, because the list is not complete.
3. The new answer replaces all rows and sorts them again. If the person moved the selection with ↑ or ↓, it stays on the same item (same label, kind and label detail) while that item is there. Else the first row is selected.

**Typed text.** The text from the start of the insert range of an item to the caret. With rust-analyzer it is the part of the word before the caret, for all items.

**Match** (proposal). The match ignores case. It uses the filter text of the item, else its label. Words of a name split at `_` and before an uppercase letter that follows a lowercase letter or a digit. Ways to match, the best first:

1. **Exact:** the filter text equals the typed text, also in case.
2. **Prefix:** the filter text starts with the typed text.
3. **Word starts:** the typed text splits into parts, and each part is the start of a word, in order. Words between them can be skipped. `gsf`, `getsf` and `g_s_f` find `get_some_field`; `gSF` finds `getSomeField`.
4. **Part of a word:** `ield` finds `get_some_field`.

There is no looser fuzzy match: `gtsmf` finds nothing. The chooser of Find Action uses the same code for a term (actions.md, 2.4).

**Order.** First by the way of the match. Then by the sort text, else the label. Then by the label. With an empty typed text, all items come by sort text. When the list opens and after each typed key, the first row is selected. Verstack ignores `preselect`, because rust-analyzer marks several items.

**Marks.** The matched letters have the highlight colour of lists, as in actions.md.

## 5. Accept

### 5.1 ⏎ and ⇥

- **⏎ inserts.** The text of the item replaces the insert range: the typed part of the word. The text after the caret stays. In `acc.dep|xyz`, ⏎ on `deposit` gives `acc.deposit(|)xyz`.
- **⇥ replaces.** The text replaces the replace range: the whole word. ⇥ gives `acc.deposit(|)`.
- A double click on a row acts as ⏎.
- **An accept that would change nothing is not an accept.** If the text of the item is the text that is there, and the item brings no more edits, the list closes, and ⏎ adds a new line as usual; ⇥ only closes the list. So a word typed to its end and ⏎ gives a new line with one press.
- If a server gives one range only, ⏎ uses it, and ⇥ also deletes the word characters right after the caret (proposal).

### 5.2 Snippets

**Proposal for step 5: snippets as plain text.** Verstack declares snippet support, so that functions get parentheses and postfix items come. It asks rust-analyzer for `add_parentheses`. It inserts the text without the snippet marks:

- The caret goes to the first stop: `$1`, else `$0`, else the end. If that stop has a placeholder, its text is selected: `Some(${1:()})$0` gives `Some(())` with the inner `()` selected.
- Other stops are dropped. A choice inserts its first value. `\$`, `\}` and `\\` give the character.
- A text with line breaks gets the indent of the caret line after each break, as LSP's mode "adjust indentation". The postfix `.match` then stands at the right depth.
- A `)` or `]` that the text puts right after the caret, on the same line, counts as inserted by Verstack for type over (editing.md, section 4). So `add(|)` and a typed `)` move over it.

Why plain text: JetBrains inserts `name()` with the caret inside and then shows Parameter Info, and does not fill in argument names by default. ⇥ through placeholders is Later; it needs a session of stops that moves with the edits.

### 5.3 Imports and other edits

1. When the list shows, and after the selection rests 50 ms on a new row, Verstack resolves the selected item. A resolve answer is valid only if no edit went to the server after its question (section 2).
2. On accept, the main edit and the more edits of the resolve go in as one transaction, at one version. The resolve gives all more edits of the item: its own ones and the imports [RAreq]. All ranges are in the same snapshot. The caret position is computed after all edits, because an import adds lines above.
3. If the resolve answer is not there yet, the accept waits (proposal). The text does not change, and the list stays with its row selected. If the answer comes within 300 ms, the accept goes on as in item 2. If 300 ms pass first, or a key, a click or loss of focus comes, Verstack puts in the item without the import. It shows the hint "rust-analyzer did not answer in time: an import can be missing." Then the key acts as usual. Resolve took 5 ms, so the wait is not visible in normal work.
4. If rust-analyzer returns the item without changes, it adds nothing. A missing import then shows as an error, and step 6 gives the quick fix.

### 5.4 Rows from an older answer

The rows on the screen can come from an answer for a text that is a few typed characters older (section 4, item 1). On accept, Verstack moves the item to the current text (proposal):

- This is allowed only if all edits since that answer are typing and ⌫ of word characters at the caret, inside the same word.
- The insert range then ends at the current caret, and the replace range at the current end of the word.
- The more edits move through the same edits. If one of these edits touches a more edit, the item is dropped, and a hint says "The list changed. Try again."
- The resolve needs the same item from an answer for the current text. The accept waits for that answer and its resolve, as in 5.3, item 3.

Thus `HashM` and a fast ⏎ put in `HashMap`, also when the answer for `HashM` is not there yet.

### 5.5 Undo

The accept is a command: one undo step of its own (editor.md, section 5). It holds the main edit, the import and the deletion of a postfix receiver. The first ⌘Z gives back the typed text, for example `HashM`, the old `use` line and the caret. The next ⌘Z undoes the typing.

## 6. Keys

While the list is open, the list takes only these keys. All other keys go to the editor, also each key with ⌥ that types a character [I54561].

| Key | List open | Parameter Info open, no list |
|---|---|---|
| ⏎ | accept: insert | a new line, as editor.md |
| ⇥ | accept: replace | indent, as editor.md |
| ⎋ | close the list only | close Parameter Info |
| ↑, ↓ | the previous and next row; at the ends they wrap (proposal) | move the caret |
| ⇞ Page Up, ⇟ Page Down | a page of rows | move the caret |
| ←, →, ⌥←, Home, End, a click | close the list, move the caret | move the caret; Parameter Info follows (section 7) |
| ⌘Z, ⇧⌘Z | close the list, then undo or redo | undo or redo; Parameter Info asks again |
| ⌃Space | ask again | open the list |
| ⌘P | open Parameter Info; the list stays | ask again |
| `(`, `[`, `{`, `"`, `'` | close the list, then the pair rules of editing.md | the pair rules |

**⎋ in layers.** The first ⎋ closes the list, the next one Parameter Info, the next one removes extra carets or the selection (editor.md).

**Pairs of editing.md.** A typed `(` never accepts an item, so the pair rule decides alone. After an accept, the `)` of the item works for type over and for ⌫ in an empty pair. The accept ends the typing step, so the first ⌘Z after it removes only the accept (section 5.5).

## 7. Parameter Info

**Open.**

- ⌘P asks at the caret. An answer without a signature shows the hint "No parameter info here."
- It opens by itself 1,000 ms after a typed `(`, if the caret is still in that call (the JetBrains default). It opens at once after an accept that puts the caret into the parentheses, because the person has just chosen the function (proposal). rust-analyzer marks such items with its command. Verstack also opens it when an accept leaves the caret right after `(`.
- A typed `,` or `<` does not open a closed popup.

**While open.** Each edit and each caret move asks again and cancels the question on its way. The popup keeps its old content until the answer comes, so it does not blink. It shows the call of the answer: in `apply(add(1, |), 2, 3)` it is `add`; right after `add(1, 2)` it is `apply`. "content modified" asks again once.

**The current parameter** comes from the server: first from the signature, then from the answer. Its part of the label is bold and has the accent colour. If the number is past the last parameter, nothing is marked. `lsp` converts the UTF-16 ranges into byte ranges of the label. Struct literals and generic arguments show too, for example `struct Account { owner_name: String, … }`.

**Close.** ⎋; an answer without a signature, when the caret left the call; a scroll; a click outside; loss of focus; an edit from elsewhere. Typing inside the call and moves of the mouse do not close it [I41830] [I29015]. ⌘P on an open popup asks again and does not close it. JetBrains does not close it either; [I53186] asks for a toggle.

**Place** (proposal). Above the caret line, with its left edge at the opening bracket. Below the line only if there is no room above. It does not move to the other side while it is open. Thus it never covers the caret line or the completion list, which opens below. One line of the label; a longer label wraps within 600 px.

**Content.** The label as the server gives it, for example `fn add(a: i32, b: i32) -> i32`, in the editor font. The documentation of the signature is Later: F1 shows it.

## 8. The list on the screen

Proposal:

- **Place.** Below the caret line, so that the labels start under the start of the word. Above if there is no room below. It does not move to the other side while it is open.
- **Rows.** A row has three parts:
  - the label with its marks;
  - the label detail after it, in the muted colour, for example `(use std::sync::Arc)`;
  - the description at the right edge, in the muted colour and cut with "…", for example `fn(&mut self, i64, &str) -> i64`.

  A deprecated item is struck through.
- **Size.** At most 10 rows high. The width fits the visible rows, from 300 to 600 px.
- **Focus.** The editor keeps the focus and the caret blinks. The list never takes the focus.
- Later: icons for the kind, with the icon set that the owner chooses.

## 9. Time and old answers

Rule: nothing waits on the UI thread (language-server.md, section 1, item 3). Answers have a version (D4 of ARCHITECTURE.md).

- **Typing never waits.** A key goes into the text at once. The list follows.
- **An old answer after a new key.** A new question cancels the old one with `$/cancelRequest` ("canceled by client" came in 2 ms). rust-analyzer computes a completion again on a newer text (section 2). So `lsp` marks a completion or resolve answer `Outdated` if an edit of the document went to the server after the question. `app` drops it. The local filter of section 4 covers the gap.
- **A slow server.** The list from typing never shows a waiting text; if the answer comes late, it shows only by the rule of 3.1. After ⌃Space, the hint "Waiting for rust-analyzer…" shows after 0.5 s (language-server.md, Hang), and ⎋ cancels.
- **A server that loads.** The answers are null. `lsp` gives `NotReady` for them, and also while edits are held. The list from typing does not open. ⌃Space and ⌘P show the hint "Completion is available after rust-analyzer loads the project." or "Parameter info is available after rust-analyzer loads the project." Verstack does not ask again by itself (proposal).
- **The first question after Ready** can take long: 136 ms on the sample crate, 0.85 s on this repository (language-server.md, section 9).

Targets (proposal):

| What | Target |
|---|---|
| The local filter of 2,000 rows after a key | in the frame of the key, under 4 ms on the UI thread |
| From the last byte of an answer to the rows on the screen | under 16 ms; the JSON is parsed on the reader thread |
| From a key to the list, on this repository after Ready | under 100 ms in 9 of 10 cases (the server took 40 ms) |
| Parameter Info after ⌘P | under 100 ms |
| An accept with a resolve that is ready | in the frame of the key |

## 10. Numbers

We ran rust-analyzer 1.101.0 (4fe83d837 2026-12-22) on 2026-12-28 on a sample crate without dependencies, with the settings of language-server.md but without the check on save. The client declared snippets, insert and replace ranges, label details, resolve of `additionalTextEdits`, documentation and detail, the command for parameter hints, and parameter ranges for signature help. The crate had a `main.rs` with a struct with a field and a method `get_some_field`, a method `größe` with a parameter `ä`, nested calls, `use std::collections::BTreeMap`, and a module of 2,000 functions.

| Question | Time | Answer |
|---|---|---|
| completion, signature help while loading | 15 ms, 1 ms | null |
| Ready (quiescent) | 6.1 s after start | |
| first completion after Ready, `acc.` | 136 ms | 28 items, 19 KB |
| `acc.`, a prefix, an empty expression, 10 runs each | median 7, 3, 5 ms | 28 items; 127 items, 67 KB |
| `big::fun` | median 46 ms, at most 83 ms | 2,000 items, 1.4 MB |
| first `total.` on an `i32` | 302 ms | 183 items, 133 KB |
| `acc.gsf` | 8 ms | 27 items, not filtered |
| `HashM`, `H` | 9 ms, 8 ms | 128 and 132 items: the scope plus 1 and 5 items with an import |
| `std::collections::` | 4 ms | 16 items |
| `std:`, `// acc.`, `/// acc.` | 2–11 ms | null |
| `"acc."` in a string; `add(` with `(` | 4 ms; 48 ms | empty list |
| resolve of `HashMap` | 5 ms | two edits: `use std::collections::{BTreeMap, HashMap};` |
| resolve after an edit of the same line | 7 ms | the same edits, no check of the version |
| completion, then an edit at once | 25 ms | 28 items, no error |
| signature help, first, then others | 65 ms; 2–34 ms | one signature, the current parameter |
| signature help in `println!(` | 12 ms | null |
| `$/cancelRequest` | 2 ms | "canceled by client" (-32800) |

Our client on the same crate, 2026-12-28, after the server side was built:

| What | Time |
|---|---|
| Ready (quiescent) | 2.9 s after start |
| completion and signature help while loading | 14 ms and 1.2 ms: `NotReady` |
| first `acc.` after Ready | 116 ms in a dev build, 92 ms in release |
| `acc.`, a prefix, an empty expression, medians of 10 | 5.4, 2.8, 4.9 ms |
| `big::fun`, 2,000 items | median 29.5 ms, at most 56.7 ms |
| parse and conversion of those 2,000 items (1.4 MB) on the reader thread | 7.4–9.2 ms in release, of which the parse of the JSON is 6.3–7.0 ms; 12.6 ms in a dev build. The UI thread does not wait for it. |
| resolve of `HashMap` | 3.0 ms |
| signature help | 1–2 ms |
| a snippet of 100,000 marks without an end (400 KB) | 1.6–6.2 ms in a dev build: the parse is linear |

## 11. Edges

| Case | Behaviour |
|---|---|
| Server loading | Section 9. |
| Server restart | The list and Parameter Info close; questions get `Stopped`. |
| An answer as a plain array, or with `isIncomplete` false (other servers) | It is complete: filter the rows without asking again, as LSP says. |
| An item whose range does not hold the caret, with edits that overlap, or with an edit that does not fit the text | `lsp` drops the whole item: an accept without its import looks right and is wrong. A resolve with such an edit gives `Failed`. |
| An item without an edit range (other servers) | `lsp` drops it and counts it in the log. Stage 4 decides the word range for such items. |
| 2,000 items, 1.4 MB | The list draws only the visible rows; the filter stays under 4 ms. |
| Unicode | Positions are UTF-8 bytes. The match compares characters and ignores case by simple case folding. Label ranges of signature help come in UTF-16; `lsp` converts them. |
| A library file | It is read-only (navigation.md, section 3), so no list opens. |
| Two views of one document | The list and Parameter Info show only in the view with the focus. An edit in the other view closes them. |
| A file of another language | Nothing opens by itself. ⌃Space and ⌘P show the hint "Completion is not available for this file." Stage 4 adds servers. |
| A very long line | The ranges are on one line; the edit works as any edit. |

## Step 5 and later

| Later | What the person loses |
|---|---|
| ⇥ through the stops of a snippet; argument names as placeholders | types the arguments; Parameter Info shows them |
| Completion at several carets | completes with one caret, then adds carets |
| The documentation of the selected row beside the list; documentation in Parameter Info | presses ⎋ and F1 |
| Icons for the kind of an item | reads the kind from the description |
| Accept with space, dot or brackets; Complete Current Statement ⇧⌘⏎ | the JetBrains defaults are off, so nothing by default |
| Sort by name; a setting for case | the order of section 4 |
| Second Basic Completion and Type-Matching Completion | rust-analyzer has no such modes |
| Cyclic Expand Word ⌥/; words in comments | types words in comments by hand |

## Contract

- **`language`**:
  - `completion(path, snapshot, offset, trigger)` answers a list of `CompletionItem`. `Trigger` is `Typed(char)`, `Invoked` (⌃Space) or `Again` (the next key of an open list). `Answer::complete` is false when the server says that the list is not complete; with rust-analyzer it is always false. While the server loads, the answer is `NotReady`.
  - A `CompletionItem` has a label, a label detail, a description, a `CompletionKind`, a mark for deprecated, a sort text and a filter text. The kinds are a closed list: function, method, field, variable, constant, struct, enum, enum member, trait, type parameter, module, keyword, snippet, other.
  - It also has the new text as plain text, with the indent of section 5.2 already after each line break, and its stops as byte ranges in that text: `$1`, `$2`, …, then `$0`. Step 5 uses the first stop. It has the insert range, the replace range (`None` if the server gave one range), and more edits, all in the snapshot of the question. It has a mark "show Parameter Info after the accept" and a `Token` for resolve.
  - `resolve(path, snapshot, token)` answers all more edits of the item, with its imports; they replace the more edits of the item. The snapshot must be at the version of the answer that gave the item. Another version, or a server that started again since then, gives `Outdated`.
  - `parameter_info(path, snapshot, offset)` answers nothing or one `Signature`: the label, the byte range of each parameter in the label, and the current parameter or none. While the server loads, the answer is `NotReady`.
  - Documentation of an item and of a signature is Later, with the popup that shows it.
  - `can(Question::Completion)` and `can(Question::ParameterInfo)` tell whether the server can answer.
- **`lsp`**: declares the capabilities of section 10 and the default mode "adjust indentation". It sends `completion.callable.snippets` = `add_parentheses` and keeps `signatureInfo.detail` = `full`. It declares documentation and detail as fields that a resolve gives, so the list stays small. It keeps each item, as the server gave it, in the token. It converts ranges to bytes, parses snippet text into plain text and stops, adds the indent, and converts the UTF-16 ranges of signature labels. It drops an item with a bad range or an edit that does not fit, and counts it in the log. It marks a completion, resolve or signature answer `Outdated` if an edit of the document went to the server after the question. It sends the trigger kind "trigger character" for a typed trigger character of the server, "incomplete" for `Again`, else "invoked". The log records each question with its time and the count of items.
- **Seams between `lsp` and `app`**:
  - `lsp` gives the text with its indent and its stops. `app` puts the caret at the first stop and finds a `)` or `]` right after it for type over.
  - `lsp` gives ranges only in the asked snapshot. `app` moves them through the typing of section 5.4 with the patches of the document.
  - A token works only at the version of its answer. After a move (5.4), `app` resolves the same item from a new answer.
  - `lsp` never filters or sorts. `app` never reads JSON.
  - `app` applies the ⇥ rule of 5.1 when `replace` is `None`.
  - `app` keeps the trigger characters of section 3.1 for Rust; `lsp` only names the trigger kind for the server.
  - Loading comes as `NotReady`. `app` shows the loading hint of section 9 for it.
- **`editor`** (GPUI):
  - the word at the caret (start, caret, end) by the word rules;
  - events for a typed character, a caret move, an edit from elsewhere, a scroll and loss of focus;
  - an accept: one transaction at a version and one undo step of its own. It puts the caret and the selected placeholder where they are after all edits, and keeps the inserted closer for type over;
  - the screen bounds of an offset, as for the problem popup.
- **`app`**: the rules of sections 3 to 9: when to ask, the rows, the match and the order (without GPUI types, so a test needs no window), the selection, the resolve of the selected row, the accept that waits, Parameter Info and its questions, the hints. While the list is open, it adds a key context to the editor, so that the keys of section 6 go to the list. It draws the list with the List of the Kit (rows of one height, drawn when visible), as the chooser of actions.md does.
- **Shared with the problem popup and Quick Documentation** (diagnostics.md, sections 3 and 4). All live in `app`. They share one anchored popup:
  - the anchor from the screen bounds of an offset;
  - the side, below or above, that does not change while the popup is open;
  - a width of at most 600 px, the frame and the colours of the theme;
  - the close on a scroll, a click outside and loss of focus.

  They differ in one rule. The problem popup and Quick Documentation close on each edit and caret move. The list and Parameter Info follow the edits and moves in their word or call. Between them: at most one popup of each kind in a window. The list closes the problem popup and Quick Documentation. Parameter Info stays with the list, on the other side of the line. ⎋ closes the newest one first. The Markdown view of Quick Documentation serves the documentation of a row later.
- Tests (skill `testing`): the match and the order (exact first, word starts, no loose match, Unicode case); the move of an item from an older answer (allowed, dropped); the snippet text (stops, placeholders, escapes, indent); the drop of an answer after an edit; one transaction and one undo step with an import above the caret.

## Done when

Use a sample crate as in section 10. Each check runs in `mise run dev` with the crate as the root, after Ready.

1. **Members.** In `main` type `acc.`: within 0.2 s the list shows the fields and methods, and the first row is selected. Type `gsf`: the two `get_some_field` rows are first, with `g`, `s` and `f` marked.
2. **Insert and replace.** Put the caret in `acc.dep|xyz`, press ⌃Space and ⏎ on `deposit`: `acc.deposit()xyz`, the caret inside the parentheses. ⌘Z, then ⌃Space and ⇥: `acc.deposit()`.
3. **Parameter Info.** After step 2, Parameter Info shows at once with `amount: i64` marked. Type `5,`: `note: &str` is marked. Type `"n")`: the caret moves over the `)`, and Parameter Info closes.
4. **Import.** Type `let m = HashM` and ⏎: `HashMap` goes in, and the `use` line becomes `use std::collections::{BTreeMap, HashMap};`. One ⌘Z gives back `HashM` and the old `use` line. The next ⌘Z removes the typing.
5. **Fast typing.** Type `let v = HashM` and ⏎ without a pause: `HashMap` and its import go in.
6. **Keys.** Type a local name to its end and ⏎: one press gives a new line. With the list open: ↓ moves the selection; ⎋ closes only the list; a space closes it and types a space; ← closes it and moves the caret; ⌘Z closes it and undoes.
7. **Exact first.** With a local `map` and the type `BTreeMap` in scope, type `map`: the local `map` is the first row.
8. **Comments and strings.** Type `// acc.` and `"acc.`: no list opens. ⌃Space in the comment shows "No suggestions".
9. **Nested calls.** In `apply(add(1, |), 2, 3)` press ⌘P: `add` with `b: i32` marked. Move the caret right after `add(1, 2)`: `apply` with `first: i32` marked. Move it out of the call: Parameter Info closes.
10. **Unicode.** Type `acc.größe(`: Parameter Info marks exactly `ä: u8`.
11. **Many items.** Type `big::`: 2,000 rows show without a pause. Type `1999`: `function_1999` is the first row.
12. **Loading.** Restart the server and type `acc.` at once: no list and no error. ⌃Space shows the text about loading.
13. **Focus.** With the list open, switch to another application: the list closes, and the file stays unsaved (the owner, 2026-12-28: only the person saves).
14. **Several carets.** Add a caret with ⌥⇧ and a click, type `ac`: no list. ⌃Space shows the hint.

## Proposals

The lead accepted them on 2026-12-28, and added the rule in section 5.1 for an accept that would change nothing.

1. **Verstack filters and sorts, and asks again on each key.** rust-analyzer does not filter, and its list is never complete.
2. **Snippets as plain text with `add_parentheses`.** It matches what JetBrains shows, and costs no session of stops.
3. **One caret only** in step 5.
4. **The exact match first, then the sort text of the server**, with the match ways of Find Action.
5. **The accept waits up to 300 ms for the resolve.** The text never gets an import at an unknown version.
6. **Rows from an older answer move through the typing in the word.** Without this, a fast ⏎ fails.
7. **Parameter Info: 1,000 ms after `(`, at once after an accept; above the line.**
8. **No list by itself in comments and strings.**
9. **⌃Space with one match puts it in at once.** JetBrains has a setting for this; its default is not in the docs.

## Not found

- Whether JetBrains places Parameter Info above or below the call by default. The issues point both ways.
- The defaults of the JetBrains settings for case, for the only item after ⌃Space and for the full signature in Parameter Info. The width and height of its list.
- How JetBrains orders an exact match against a more relevant prefix match. Our order is a proposal.
- Whether rust-analyzer computed the answer "completion, then an edit at once" again on the newer text: the answer came, but it could have been ready before the edit. The rule comes from the source [RAdisp].
- Signature help with an edit during the question: the answer came before the edit could reach it, so "content modified" was not seen.
- The time of a resolve on this repository: not measured. On the sample crate it was 5–7 ms.
- Completion in a crate with dependencies: not measured, because the run had to leave `~/.cargo` alone.

## Sources

- JetBrains docs 2026.3: [AC] https://www.jetbrains.com/help/idea/auto-completing-code.html (keys, narrowing, the settings of the popup and of Parameter Info); [RI] https://www.jetbrains.com/help/idea/viewing-reference-information.html and https://www.jetbrains.com/help/rust/viewing-reference-information.html (Parameter Info, the delay of 1,000 ms); [KM] https://www.jetbrains.com/help/idea/llms-keymap-macos.md.
- [RR] RustRover 2026.3.3 on this Mac: its registry (the match from the middle, the limit of rows, a late list that does not show after a change, at most 20 rows in Parameter Info).
- JetBrains issues: [I56311](https://youtrack.jetbrains.com/issue/IJPL-56311), [I62023](https://youtrack.jetbrains.com/issue/IJPL-62023), [I214822](https://youtrack.jetbrains.com/issue/IJPL-214822), [I15723](https://youtrack.jetbrains.com/issue/IJPL-15723), [I28884](https://youtrack.jetbrains.com/issue/IJPL-28884), [I180417](https://youtrack.jetbrains.com/issue/IJPL-180417), [I50473](https://youtrack.jetbrains.com/issue/IJPL-50473), [I188992](https://youtrack.jetbrains.com/issue/IJPL-188992), [I32860](https://youtrack.jetbrains.com/issue/IJPL-32860), [I31313](https://youtrack.jetbrains.com/issue/IJPL-31313), [I57340](https://youtrack.jetbrains.com/issue/IJPL-57340), [I33964](https://youtrack.jetbrains.com/issue/IJPL-33964), [I104208](https://youtrack.jetbrains.com/issue/IJPL-104208), [I57448](https://youtrack.jetbrains.com/issue/IJPL-57448), [I252417](https://youtrack.jetbrains.com/issue/IJPL-252417), [I42708](https://youtrack.jetbrains.com/issue/IJPL-42708), [I178445](https://youtrack.jetbrains.com/issue/IJPL-178445), [I27308](https://youtrack.jetbrains.com/issue/IJPL-27308), [I54561](https://youtrack.jetbrains.com/issue/IJPL-54561), [I123164](https://youtrack.jetbrains.com/issue/IJPL-123164), [I28059](https://youtrack.jetbrains.com/issue/IJPL-28059), [I28711](https://youtrack.jetbrains.com/issue/IJPL-28711), [I238819](https://youtrack.jetbrains.com/issue/IJPL-238819), [I31713](https://youtrack.jetbrains.com/issue/IJPL-31713), [IR21060](https://youtrack.jetbrains.com/issue/RUST-21060), [I34752](https://youtrack.jetbrains.com/issue/IJPL-34752), [I41830](https://youtrack.jetbrains.com/issue/IJPL-41830), [I51309](https://youtrack.jetbrains.com/issue/IJPL-51309), [I131884](https://youtrack.jetbrains.com/issue/IJPL-131884), [I29505](https://youtrack.jetbrains.com/issue/IJPL-29505), [I49437](https://youtrack.jetbrains.com/issue/IJPL-49437), [I28939](https://youtrack.jetbrains.com/issue/IJPL-28939), [I29015](https://youtrack.jetbrains.com/issue/IJPL-29015), [I53186](https://youtrack.jetbrains.com/issue/IJPL-53186), [I31271](https://youtrack.jetbrains.com/issue/IJPL-31271), [I56085](https://youtrack.jetbrains.com/issue/IJPL-56085), [I49335](https://youtrack.jetbrains.com/issue/IJPL-49335), [I138985](https://youtrack.jetbrains.com/issue/IJPL-138985), [I55980](https://youtrack.jetbrains.com/issue/IJPL-55980).
- [LSP] LSP 3.17, https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/: the completion model (the client filters and sorts; `isIncomplete`; the insert range is a prefix of the replace range; one line; the caret inside), `preselect`, `completionItem/resolve` (which fields resolve may fill), snippet syntax, the UTF-16 offsets of parameter labels.
- rust-analyzer 1.101.0, https://github.com/rust-lang/rust/tree/1.101.0/src/tools/rust-analyzer: [RAreq] `crates/rust-analyzer/src/handlers/request.rs` (completion is always incomplete; resolve computes the list again and does not check the version); [RAproto] `src/lsp/to_proto.rs` (sort text, filter text, preselect, insert and replace ranges, the command for parameter hints, signature labels); `src/lsp/capabilities.rs` (trigger characters; resolve only with the client capability); [RAdisp] `src/main_loop.rs` and `src/handlers/dispatch.rs` (completion and resolve are computed again after a cancel by an edit; signature help answers "content modified"; null while files load); [RAcomp] `crates/ide-completion/src/lib.rs`, `context.rs`, `completions/flyimport.rs`, `completions/postfix.rs`; [RAitem] `crates/ide-completion/src/item.rs` (relevance; the client orders by relevance and match); [RAfn] `crates/ide-completion/src/render/function.rs` (parentheses, `;`, no parentheses before `(`); [RAsig] `crates/ide/src/signature_help.rs`; `docs/book/src/configuration_generated.md` (the defaults of the settings).
- [measured] our run of section 10, 2026-12-28.
