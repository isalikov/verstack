# Hex view

Row G of the comfort table in the [roadmap](../ROADMAP.md). A file that is not UTF-8 text opens as bytes in a hex view, in place of message B4 of [window.md](window.md): "Cannot open “FiraMono-Medium.ttf”: the file is not UTF-8 text."

State: accepted, not built. The lead accepted the six proposals on 2026-12-29.

Marks: **Proposal**: our decision, not a fact of another product. **Later**: not in the first step. Codes in square brackets point to "Sources". [M] is our measurement on 2026-12-29 on an M2 Pro.

## Purpose

The person clicks a font, a picture, a database or a file in an old encoding, and sees what is in it at once. Nothing blocks the screen. Scrolling stays smooth also in a file of many gigabytes. The first step only reads.

## 1. What other products do

- **Sublime Text** opens a file with NUL bytes as hexadecimal by default. It finds ASCII, UTF-8 and UTF-16 by itself, and else uses Windows 1252. Picture names open as pictures. "Reopen with Encoding" lists many encodings [STD]. Users reported wrong bytes after a save in hexadecimal [ST3044].
- **JetBrains IDEs** ask how to open a file of an unknown type: as text, as a known type, or in the system application [JBT]. A BOM sets the encoding; "Reload" shows a file in another encoding, "Convert" writes it in that encoding [JBE]. There is no built-in hex view; a request of 2026 calls the plugins slow and unstable [IJPL242560].
- **VS Code** shows: "The file is not displayed in the text editor because it is either binary or uses an unsupported text encoding", with a button "Open Anyway" [VSB]. Its Hex Editor extension has a data inspector, editing with undo, Copy As, and find and replace [VSH]. Users asked for compare (121 votes), insert and cut of bytes (104) [VH71], copy of hex as shown [VH341], dim zero bytes [VH419] and Go to offset [VH191].
- **Zed** showed a modal "Failed to open file" at a single click on a binary file; users asked for a quiet state in the editor area [Z11331]. "Hex editing mode" is open with 63 votes [Z17959].
- **hexyl**, a hex viewer for the terminal, colours five kinds of bytes: NUL, printable ASCII, ASCII whitespace, other ASCII, and non-ASCII [HX].

## 2. Which files (proposal)

Facts of today (`crates/project/src/lib.rs`): an open reads the whole file, at most 128 MB. A file with a NUL byte, or one that is not valid UTF-8, is "not text". A file that is not a regular file is an error.

| File | What the person sees |
|---|---|
| Not UTF-8, or has a NUL byte | the hex view |
| Larger than 128 MB, text or not | the hex view, with the banner "“‹name›” is too large to edit (210 MB). The limit is 128 MB. Here are its bytes." |
| No permission, a named pipe, a folder | B4, as now |
| A picture (section 2.1) | the hex view, with a banner |
| UTF-16 or another encoding (section 2.2) | the hex view, with a banner |

### 2.1 Pictures

A PNG file opens as bytes, with the banner "PNG image, ‹width› × ‹height›. Verstack does not show pictures yet." The size comes from the first 24 bytes of the file. JPEG, GIF, WebP and other pictures get "‹format› image." without the size. Verstack tells the format by its first bytes, not by the name.

**Later: a picture view**, as its own row. GPUI 0.3.0 draws PNG, JPEG, WebP, GIF, SVG, BMP, TIFF, ICO and Netpbm [GP], so it is small work. No button opens the system application: for a `.command` file of an untrusted project, that runs code.

### 2.2 Other encodings

The owner can meet Russian text in Windows-1251, KOI8-R or UTF-16. All of them are "not UTF-8".

- **UTF-16 or UTF-32 with a BOM** (`FF FE`, `FE FF` and the UTF-32 forms): the banner "This file is ‹UTF-16 LE› text. Verstack opens only UTF-8 text for now. Here are its bytes."
- **No NUL byte, but not UTF-8:** the banner "This file is not UTF-8. It can be text in another encoding, for example Windows-1251. Here are its bytes."
- **UTF-16 without a BOM** has NUL bytes in its line breaks, so it shows as plain bytes, with no banner.
- The character column shows only ASCII, so Cyrillic in these files is not readable in the first step.

**Later, next after this row: Reopen with Encoding.** The file shows as text in the chosen encoding and saves in it. `encoding_rs` 0.8.44 decodes the WHATWG encodings, among them UTF-16, Windows-1251 and KOI8-R; `chardetng` 1.0.0 guesses a single-byte encoding (both MIT or Apache-2.0). The banner then offers "Reopen as Windows-1251".

### 2.3 A file that changes on disk

- **It becomes UTF-8 text of at most 128 MB:** the tab turns into the text editor at once, with no question, because the hex view holds no edits. The top line is the line of the byte that was at the top. A preview tab stays a preview.
- **It changes and stays not text:** the view reads the visible rows again. The offset of the top row stays, and goes to the end if the file is now shorter.
- **It is deleted:** the name is struck through, as for a text file ([window.md](window.md)), and the view shows "“‹name›” was deleted on disk."
- **A text document whose file stops being text** keeps case 13 of [window.md](window.md): the text stays, with banner B5.

## 3. The look (proposal)

```
00000000  89 50 4E 47 0D 0A 1A 0A  00 00 00 0D 49 48 44 52  ·PNG········IHDR
00000010  00 00 09 60 00 00 06 42  08 06 00 00 00 B0 61 D8  ···`···B······a·
```

- **Font and rows:** the font and size of the editor; a row is one line high, 20 pt at 13 pt.
- **Columns:** the offset in hex, 8 digits, or more for a file of 4 GiB or more; 2 cells; 16 bytes in two groups of 8; 2 cells; 16 characters. This is close to the output of `hexdump -C`. It is 77 cells, about 600 pt at 13 pt. A narrower view shows 8 bytes in a row (44 cells, about 345 pt). Below that, the row is cut at the right.
- **Characters:** printable ASCII as it is; every other byte as `·`.
- **Colours,** after the kinds of hexyl [HX], with whitespace and other ASCII as one kind, in the bytes and in the characters: NUL `#5c6370` (VS Code users asked for dim zero bytes [VH419]); printable ASCII in the editor foreground `#abb2bf`; ASCII whitespace and control `#56b6c2`; bytes above `7F` `#d19a66`. Offsets in the line number colour `#495162`. New keys in the `verstack` object of the theme: `hex_null`, `hex_control`, `hex_high`.
- **The cursor:** a box around the byte in both columns, and the caret line colour `#2c313c` across its row. The selection colour as in the editor.
- No gutter, no minimap; the scrollbar of the editor.

## 4. What the person does (proposal)

| Action | First step | Later |
|---|---|---|
| Click, ⇧click, drag | puts the cursor or selects bytes; both columns show it | |
| ←, →, ↑, ↓, Page Up, Page Down, Home, End, ⌘↑, ⌘↓ | one byte, one row, one page, the row ends, the file ends | |
| ⌘C | copies what the column shows: `48 65 6C 6C 6F` from the bytes, `Hello` from the characters, 16 bytes in each line. More than 16 MB: a message, and nothing copied. | Copy As C array, Base64 |
| ⌘L Go to Offset | a decimal number, or hex with `0x` | |
| Typing | nothing changes; the tab never gets the dot | editing (section 6) |
| ⌘F | | find bytes or text |
| Open any file as hex | | an action "Reopen as Hex" |
| A data inspector, compare two files | | Later |

- **Status bar:** in place of line, column, line ends and encoding: "Hex · Offset 0x1A2B (6,699) · 3 bytes selected · 2.4 MB".
- **Preview tab:** a click in the tree opens the hex view in the preview tab, as for text; the next click replaces it.
- **Splits:** each split has its own scroll, cursor and selection. They share one cache of the file.
- **Back and Forward** remember the file and the offset of the cursor.

## 5. Large files (proposal)

- **No size limit.** The view reads pages of 64 KB with positioned reads on a background thread. It keeps at most 64 pages (4 MB) for each file, near the visible rows. A row whose page has not come yet draws empty.
- **Cost [M]:** 64 KB at a random place of a 2.7 GB system file: median 0.55 ms, 99th percentile 1.9 ms, at most 3 ms; 0.005 ms from the cache of the system. One page covers 68 screens of 60 rows.
- **The scroll position is a row number**, a 64-bit integer with a part of a row. GPUI keeps pixels as `f32` [GP]. A file of 10 GiB has 671 million rows, 13.4 billion pt, and there an `f32` has steps of about 1,000 pt. The scrollbar maps the row number to the track.
- **No full read is kept.** Today `project` reads up to 128 MB before it tells "not text"; the hex view drops those bytes and reads pages.
- **Changes:** at a report of the watcher, the view drops its pages and compares length and modification time. It never hashes the whole file.

## 6. Editing later: what it costs

The first step only reads. Editing of bytes needs parts that Verstack does not have:

1. **A byte buffer.** `text` holds UTF-8 lines, not bytes. Editing needs a piece table over the file with undo. Users want insert and cut, not only overwrite [VH71], so offsets must move.
2. **A save path.** D9 writes a temporary file and swaps it, so each save writes the whole file: seconds at gigabytes. A write in place is fast, but a crash then leaves a broken file. Proposal for then: editing up to 128 MB only, in memory, with the save of today.
3. **A file state without a full hash**, so that the check before a save stays fast.
4. **Input rules:** hex digits by halves of a byte, characters in the right column, insert and overwrite.
5. **Find and replace of bytes.**

## Contract

**`project`:**

- At an open, tell the kind of a file: text; not text, with the reason (NUL byte, not UTF-8, a BOM of UTF-16 or UTF-32, a picture format from the first bytes, too large); or an error.
- A byte reader: the length, and a read of a range at an offset. It never runs on the UI thread.
- A cheap state of a file: length, modification time and inode.

**`editor`:**

- The hex view: rows, columns, colours, cursor, selection, keys, copy, Go to Offset.
- The scroll by row number, and the page cache with its limit.

**`app`:**

- The choice of the view for a tab: text editor, hex view, or B4.
- The banners of sections 2.1 to 2.3, and the switch to the text editor when the file becomes text.
- The status bar, Back and Forward, the preview tab and splits.
- The three theme keys.

**`text`:** nothing.

## Done when

Prepare `/tmp/vs` as for [window.md](window.md), "Done when". Each check takes a minute.

1. `head -c 100000 /dev/urandom > /tmp/vs/bin.dat`, then click it: the hex view, in an italic tab. No dialog, no message.
2. `printf 'hello\x00world\n' > /tmp/vs/z.bin`: the first row shows `68 65 6C 6C 6F 00 77 6F 72 6C 64 0A`, the `00` dim, the characters `hello·world·`.
3. `cp docs/images/main.png /tmp/vs/`: the banner "PNG image, 2400 × 1602".
4. `printf 'привет\n' | iconv -f UTF-8 -t UTF-16 > /tmp/vs/u16.txt`: the UTF-16 banner. `printf 'привет\n' | iconv -f UTF-8 -t WINDOWS-1251 > /tmp/vs/w.txt`: the Windows-1251 banner.
5. `yes line | head -c 200000000 > /tmp/vs/big.txt`: the hex view with the banner "too large to edit". `mkfile -n 3g /tmp/vs/big.img`: drag the scrollbar to the end; the last row starts at `BFFFFFF0`; the memory of Verstack grows by less than 20 MB.
6. In `bin.dat`, ⌘L and `0x1000`: the cursor is on the row `00001000`. Drag over 3 bytes, ⌘C: `pbpaste` prints three pairs of hex digits.
7. Type letters: nothing changes, and the tab has no dot.
8. With `bin.dat` open, `echo hello > /tmp/vs/bin.dat`: within 1 s the tab shows the text `hello`. `rm /tmp/vs/z.bin` with its tab open: the name is struck through.
9. Split Right on `bin.dat`: each side scrolls by itself. Back after Go to Offset returns to the old offset.

## Proposals

1. The hex view for files that are not UTF-8 text and for files over 128 MB; B4 only for files that cannot be read.
2. Banners for pictures and encodings; Reopen with Encoding first among the Later items, then the picture view.
3. The `hexdump -C` layout, colours in four kinds, ASCII characters only.
4. Read only: cursor, selection, copy as shown, Go to Offset.
5. Pages of 64 KB in the background, at most 4 MB for each file, scroll by row number.
6. A file that becomes text turns into the text editor at once.

## Not found

- How the Sublime Text hex view draws large files, and what JetBrains plugins do; we did not run them.
- The cost of a cold read on a slow disk or a network share; we measured only the internal disk, and part of the test file was in the cache of the system.

## Sources

- [STD] Sublime Text build 4215 for macOS, its default package: `Preferences.sublime-settings` (hexadecimal for NUL bytes, detected encodings, the fallback encoding, picture patterns), `Encoding.sublime-menu`, `Context.sublime-menu` and `Image Context.sublime-menu`. Issues: [ST3044](https://github.com/sublimehq/sublime_text/issues/3044), [ST2598](https://github.com/sublimehq/sublime_text/issues/2598).
- JetBrains: [JBT] https://www.jetbrains.com/help/idea/creating-and-registering-file-types.html; [JBE] https://www.jetbrains.com/help/idea/encoding.html. YouTrack: [IJPL242560](https://youtrack.jetbrains.com/issue/IJPL-242560), [IJPL53677](https://youtrack.jetbrains.com/issue/IJPL-53677).
- VS Code: [VSB] `src/vs/workbench/browser/parts/editor/binaryEditor.ts` on the main branch, read on 2026-12-29; [VSH] https://github.com/microsoft/vscode-hexeditor (README, and the issue list sorted by votes); [VH71](https://github.com/microsoft/vscode-hexeditor/issues/71), [VH341](https://github.com/microsoft/vscode-hexeditor/issues/341), [VH419](https://github.com/microsoft/vscode-hexeditor/issues/419), [VH191](https://github.com/microsoft/vscode-hexeditor/issues/191).
- Zed: [Z11331](https://github.com/zed-industries/zed/issues/11331), [Z17959](https://github.com/zed-industries/zed/issues/17959).
- [HX] hexyl, https://github.com/sharkdp/hexyl, README (kinds of bytes and their colours).
- [GP] gpui 0.3.0: `src/platform.rs` (picture formats), `src/geometry.rs` (`Pixels` holds an `f32`).
- Crates on crates.io, read on 2026-12-29: encoding_rs 0.8.44, chardetng 1.0.0.
