# Minimap

Row E of the [roadmap](../ROADMAP.md), after step 3. At the right edge of each editor, a small picture of the code shows the lines around the view and the box of the visible part. Marks show problems, Find matches, the selection and the caret line. A click or a drag on it scrolls the text. The error stripe and the scrollbar of [diagnostics.md](diagnostics.md), section 2, stay to the right of it.

State: exists since 2026-12-28. Step (a): the background job and its runs, the geometry, the blocks, the box that always shows, the mouse, the place of the problem sign and Show Minimap. Step (b): the marks of section 3. We checked both in the application with the driver: "Measured in the application" in section 6, and "Done when".

Marks: **Proposal**: our decision, not a fact of another product. The lead accepted all of them on 2026-12-28; the owner can change the look when they see it. **Later**: not in the first step; the table "First step and later" says what the person loses. Codes in square brackets point to "Sources". We read the default files of Sublime Text build 4215 for macOS, its documentation, its issues and its forum. We did not run Sublime Text or VS Code. From VS Code we read the documentation and the default options in its source (MIT). From JetBrains we read the minimap plugin that comes with RustRover 2026.3.3 on this Mac, and YouTrack. We read the source of GPUI 0.3.0 and measured it without a window [M].

## Purpose

The person sees the shape of the code above and below the view. They find a part by its shape: a long `match`, a block of comments, a red mark. One click takes the view there. Typing and scrolling never wait for the minimap.

## 1. What other editors do

**Sublime Text**, the model of the owner:

- The menu View has Show Minimap and Hide Minimap; the command palette has a toggle [STD].
- The minimap is a small view of the real text in the colours of the scheme. It has no rulers, no gutter and no indent guides [STD]. A line is about 1.5 px high [I228].
- The scale is fixed. In a file that is higher than the minimap, its content scrolls with the view: a part that moves. A request to fit the whole file into the height is open since 2014 [I228] [I1328].
- **The box** of the visible part shows only while the pointer is over the minimap. It fades in fast and out slowly. A setting shows it always [STD] [STT] [STC]. The default theme fills it with grey at 25% on hover, 18% when always shown [STT].
- **A border** around the box is a setting, off by default; the colour scheme gives its colour [STD] [STC].
- **A click** scrolls the view so that the clicked line shows. This is the default since build 2218 of 2012 [F7275]. Before that, a click worked as on a scrollbar, and users found that it took them "to some unrelated part of the code" [F2866]. A hidden setting brings the old way back [F10942]; with it the minimap feels "jittery" [F18201].
- **A drag** of the box scrolls. It does not follow the horizontal scroll by default [STD].
- Sublime Text also has a scrollbar beside the minimap [STD] [I4350]. Sublime Text has no problems of its own, so its minimap has no problem marks. The minimap shows Find marks in the part of the line that it draws [I1584].

**VS Code** [VSU] [VSO]:

- On by default, at the right. Click or drag the shaded box to jump. A setting moves it to the left.
- The default size is the real scale, and the minimap scrolls in a long file. Two other sizes stretch or shrink the whole file into the height.
- The box shows on mouse over. The minimap draws small characters by default, or blocks. It draws at most 120 columns. On a Retina display a line is 2 pt high and a column 1 pt wide.
- Right of it is a separate scrollbar, 14 px wide. It holds the marks of problems, Find, the selection and Git changes. The theme has colours for Find, selection, error and warning marks in the minimap [VSC].

**JetBrains** got a minimap in 2026 [J479]. In RustRover 2026.3.3 it is a plugin that comes with the IDE [RR]:

- It shows the whole file made smaller and marks the visible part. A click or a drag moves the view.
- It draws the selection, the carets, folded regions, breakpoints and problems. It fills a shape for each token.
- Actions: **Show Minimap** (a toggle on the editor tab bar), Enable, Disable, Minimap Settings, Move Minimap (to the other side), Fit to Document (scale to show the whole document).
- Settings: on for all text files, left or right, fill or fit, a place between the editor and the scrollbar, a structure popup on hover. A choice of image filters shows that it scales a picture.

Lessons from issues:

| Issue | What went wrong | Lesson |
|---|---|---|
| [J26748], [J27836], [I3633], [I4289] | The minimap delayed typing, used much CPU, or froze the IDE with a large file | The UI thread never computes the minimap. The cost of a frame does not depend on the length of the file. |
| [I3578] | The minimap strobed while a long file scrolled | Lines and the scroll of the minimap stay on whole device pixels |
| [I996], [I4514] | After a click, a drag did not continue; a drag of the box broke | A press always starts a drag, also after a jump |
| [F2866] | A click worked as on a scrollbar and jumped to an unrelated place | A click brings the clicked line into view |
| [P90183], [I1584] | Without a border, cut long lines confused people; Find marks past the cut were lost | A thin line separates the minimap; a mark past the last column shows at the right end |
| [J26536], [I536] | The box looked ugly, or had too little contrast on a dark theme | The box uses the colour of the scrollbar thumb |
| [I3054], [I6684] | In a narrow window the minimap covered code; text under the minimap made scrolling slow | The text ends at the minimap. A narrow editor hides the minimap. |
| [I1946], [I2814] | The box went out of the minimap with the space below the last line | The minimap uses the scroll range of the scrollbar |
| [I2696] (60 reactions), [I2414], [I3222] (24), [I1926] | Requests: Git marks, caret line marks, a width setting, hide per view | Git marks and settings are Later |

## 2. What it shows (proposal)

**Blocks, not letters.** Each run of non-space characters with one colour is one block. Small letters cannot be read at 1 pt per column. From a distance they look like blocks with gaps.

| | Blocks | Small letters |
|---|---|---|
| Who | VS Code as an option; JetBrains fills token shapes [RR] | Sublime Text, VS Code by default |
| Cost | about 7 quads per line, 0.16 ms for 500 lines [M] | about 40 glyphs per line through text shaping, or our own tiny font in a picture; not measured |
| Shape of the code | indents, long lines and comments are clear | the same, with more noise |

**Geometry.** A column is 1 pt wide and a line is 2 pt high. A block is one device pixel lower than a line, so lines stay apart. On a Retina display a block is 3 px of 4, on a 1× display 1 px of 2. Cells follow the editor (editor.md, section 1): a tab goes to the next tab stop, and a wide character takes 2 cells. A control character is one block. The minimap draws the first 100 columns of each line and does not scroll horizontally.

**Look in One Dark Pro.** The minimap uses only keys that the theme has now:

| Part | Colour |
|---|---|
| Background | the editor background `#282c34` |
| Blocks | the colour of the highlight: keyword `#c678dd`, function `#61afef`, string `#98c379`, type `#e5c07b`, variable `#e06c75`, constant `#d19a66`, operator `#56b6c2`, comment `#7f848e`, other text `#abb2bf`. Full inside the box, 70% of it outside (decision of the lead, 2026-12-28): the visible part stands out, and the minimap is quieter than the text. The middle of the row of a block decides, so no block splits. |
| Line between text and minimap | the border colour `#181a1f`, 1 px |
| Box | the scrollbar thumb `#4e566680`; while the pointer is over the minimap or a drag runs, the hovered thumb `#5a6375` with the same alpha, `#5a637580` |

Before the first syntax result, and in a file above the syntax limit (languages.md, section 6), all blocks have the editor foreground. In Markdown the minimap shows the colours of the outer tree: headings, lists, quotes and code blocks have their colours, and emphasis and links have the text colour. The inner trees would parse whole paragraphs, and their cache of 256 KB would lose the trees of the screen. The minimap has no line numbers, inlay hints, gutter icons or wavy lines.

**The box** always covers the visible lines, so that the person sees where they are (decision of the owner, 2026-12-28). Sublime Text shows it only while the pointer is over the minimap. Each view shows its own box, also a view without the focus. While the pointer is over the minimap or a drag runs, the box is lighter. In a file shorter than the view, the box covers the visible part: the lines and the space below them, one view high in the scale of the minimap.

## 3. Marks

The marks of the lines in the minimap part, from the bottom up:

1. **The box.** It lies under the blocks, so the code that the person reads is not dimmed (decision of the lead, 2026-12-28).
2. **Caret lines**: a band of the line height across the minimap, the editor foreground at 16%. The active line colour `#2c313c` is too close to the background at 2 pt.
3. **Selection**: the selection colour `#677696` without its alpha, behind the blocks of the selected cells. A line inside the selection is selected from its first cell to its last.
4. **Blocks.**
5. **Usages at the caret** (navigation.md, section 6): the quiet colours of their scrollbar marks over their cells, `#61afef66` for a read and `#61afefb3` for a write. They are below Find matches, as in the text, and below problems, as on the stripe (decision of the lead).
6. **Find matches**, while the Find bar is open: the match colour `#ffffff22` at 55% over the cells of each match; the current match colour `#d19a6644` at 90%. The minimap shows the matches in its part as the text does: those that Find keeps, and after them those that a search in the background finds for the part.
7. **Problems**: the counted problems of the stripe, in the colour of their kind, over the cells of their text only, not over the whole line; the highest kind on top. On the next lines of a problem the mark starts after the indent, as the wave does. An empty range is 2 columns wide.

A mark on the cells of its text counts tabs and wide characters as the blocks do. A Find match or a problem that starts past column 100 shows as 2 columns at the right end of its line. The minimap shows no tooltips; the stripe has them.

Marks of one kind that touch or cover each other on a line are one mark, so that their colour does not add up. All marks of one kind past column 100 of a line are one mark at its right end. The cost of the marks in a frame does not depend on their count: each row walks its first 100 columns once, and each kind finds its first range on the row by a binary search. A row asks the background for the matches after the last kept one only in its first 400 bytes, so a match further on a long line has no mark at the end. Problems are the exception: each row looks at all problems that touch it, because they can overlap, and a file has few of them.

## 4. One thing at the right edge or two

Proposal: **two**. The minimap stands between the text and the 10 pt track of the error stripe and the scrollbar. The track stays as diagnostics.md, section 2, says. VS Code does the same, JetBrains has it as a setting, and Sublime Text also keeps a scrollbar.

| Choice | The person keeps | The person loses |
|---|---|---|
| **Two**: minimap, then stripe and scrollbar | the problems of the whole file and a click to each; the place of the view in the whole file; the hover messages | 10 pt of width, as today. Two position signs side by side: the thumb and the box. In a short file the stripe repeats the minimap marks. |
| **One**: the minimap only, marks in it | 10 pt | the problems outside the minimap part, and the place of the view in the whole file. The part is about 330 lines on a 660 pt view. Only F2 and the Problems tool window still find those problems. |
| **One, merged**: the stripe at the right side of the minimap | a few pt | a mark beside a minimap line is not that line's problem: the stripe maps the whole file and the minimap a part. People will misread it. |

The problem sign at the top right of the editor moves to the left of the minimap, so it does not cover it. With the minimap off, the right edge is as today.

## 5. Large files

**A part that moves** (proposal, as Sublime Text and VS Code). The content of the minimap is 2 pt per line, plus the space below the last line that the scrollbar counts (editor.md, section 7).

- If the content fits into the height, the minimap shows the whole file from the top.
- Else the minimap moves its content by the fraction of the text scroll. At the top of the file it shows the first lines, at the end the last ones. The box then moves inside the minimap and never leaves it.
- The minimap moves in whole device pixels, and lines stay on whole device pixels. So it does not strobe [I3578].

In a file of 200,000 lines, a 1,000 pt view shows about 500 lines in the minimap. Its content moves at about a tenth of the speed of the text.

**The whole file made smaller** is Later. JetBrains has it as Fit to Document, and Sublime Text users ask for it [I228]. With 200,000 lines in 1,000 pt, each point holds 200 lines, so no shape of the code is left. It also needs the runs of the whole file for each version. By the measured 4.5 µs per line, that is about 0.9 s of background work [M]. The stripe already shows the problems of the whole file.

**A line of 5 MB.** The job reads only the first 4,096 bytes of a line, which hold the first 100 columns of any normal text. It counts their cells from the line start and asks highlights only for them. So the cost does not depend on the length of the line, and the job does not need the index of pieces of the editor. Measured: a job for a file with a line of 5 MB took 33–191 µs.

## 6. Cost and drawing in GPUI 0.3.0

**What GPUI does** [GP]:

- A filled rectangle becomes one quad in the scene. Outside a paint layer, the scene finds the draw order of each quad in a tree of bounds. Inside one layer, quads share one draw order and keep their paint order.
- The Metal renderer draws all quads of one draw order in one instanced call. A quad takes 160 bytes of instance data [M].
- An image goes into the sprite atlas once for each image ID. A new picture after each change needs a new ID, and the old one must be dropped. The window keeps inactive images up to 64 MB. Atlas textures are 1024 × 1024 by default, at most 16384 × 16384.

**Measured** [M] on the Apple M2 Pro of the owner, with the GPUI test platform: no window, no GPU. The text is 200,089 lines (7.4 MB) of copies of one Rust file of this repository. Medians:

| Work | Time |
|---|---|
| First parse, in the background | 511 ms |
| Highlights of 55 lines, one screen | 0.34 ms |
| Highlights of 500 lines, the minimap part | 1.96 ms |
| Runs of 500 lines with their highlights: 3,571 runs | 2.24 ms |
| A picture of 200 × 2000 px from these runs | 0.18 ms |
| A frame: no minimap | 0.001 ms |
| A frame: 3,571 quads | 0.83 ms |
| A frame: 3,571 quads in one paint layer | 0.16 ms |
| A frame: one picture that is already in the atlas | 0.002 ms |

A frame here is layout, prepaint and paint into the scene. We did not measure the Metal encoding, the copy of 571 KB of instance data or the GPU time. We also did not measure a real window at 120 Hz, the upload of a picture, or small letters.

**Conclusions:**

1. The highlights of the minimap part cost about 2 ms, twice the target. So the UI thread never computes them. A background job makes the runs, and the frame only paints.
2. **Quads in one paint layer** (proposal): 0.16 ms of CPU for 500 lines, well under 1 ms. No texture to keep, and the theme colours apply at paint time. Without the layer the same quads cost 0.83 ms, so all quads of the minimap go into one layer, in the order of section 3.
3. **A picture** costs almost nothing per frame. But each new version needs 0.18 ms of background work, an upload, and a drop of the old image, else the 64 MB cache fills. It is plan B if the GPU time of the quads is a problem, and the way for the whole file made smaller.

**The background job:**

- A run is a start cell, an end cell and the kind of highlight. It keeps the kind, not the colour, so a theme change does not compute again. Kinds of one colour next to each other make one block at paint time.
- The runs belong to the document. Each view keeps its newest runs there: the minimap part and one part above and below it, at most 1,500 lines. A view uses its own runs and the runs of the other views. When a view closes, its runs go.
- In each frame a view says which lines it shows. If no runs of the current text and the current syntax cover them, and half of the part above and below them, the view asks for a job. So it asks again after each edit, each syntax result, and a scroll that comes near lines without runs. Before the first syntax result, runs have no kind.
- One job runs at a time for a document. A view that asks while a job runs waits, and its newer question replaces its older one. When the job ends, the next question starts. We changed this from "a new request stops the older one": in a drag each frame would stop the job of the last frame, and no job would end. A job ends in 2–14 ms, so the extra work is small.
- The job asks only for the highlights of the outer tree (`Syntax::outer_highlights`), so it parses nothing and takes no lock.
- Until the new runs come, the minimap draws the runs it has. Old runs show at their old line numbers, and lines without runs stay empty. The delay is one job.

**Measured in the application** on 2026-12-28, release build, window 1200 × 800 pt at 2×, with the driver of GPUI Kit. Other programs loaded the computer, so we give medians. A frame is the layout and the paint of the editor element.

| Case | Minimap on | Minimap off |
|---|---|---|
| Typing in the middle of 200,000 lines, full view | 0.54 ms (2,700 blocks) | 0.37 ms |
| Wheel scroll in 200,000 lines | 0.56 ms | 0.38 ms |
| Wheel scroll in `element.rs`, 1,442 lines | 0.62 ms (2,900 blocks) | 0.33 ms |
| Drag of the scrollbar thumb by 1 pt per frame in 200,000 lines | 0.67 ms | 0.41 ms |
| Typing and horizontal scroll on a line of 5 MB | 0.11 ms | 0.17 ms |
| Typing in Markdown, 1,500 paragraphs of 640 bytes on one line each (970 KB) | 1.56 ms | 1.85 ms |
| Wheel scroll in that Markdown file | 1.53 ms | 1.57 ms |

- In the Markdown file the minimap took 15–25 µs of the layout. The same text as plain text takes 0.4–0.5 ms for a frame with the minimap. So the rest of the 1.5 ms is the highlights of the Markdown text in each frame, with and without the minimap. A job there took 11–17 ms for 1,155 lines.
- Marks, in a file of 1,106 lines with 499 warnings and an error: the minimap took 114 µs of the layout and a frame 0.65 ms. With the usages of a name on 100 lines it took 194 µs (frame 0.75 ms), with 499 Find matches and a selection 206 µs (frame 0.69 ms). A selection of all 200,000 lines took 220 µs while the wheel scrolled.
- Marks on long lines, measured on 2026-12-28 with the driver: in a file with a line of 1.2 MB, Find "a" (a match every 3 bytes) took 742–896 ms for each ⏎ before the limit of the work, and 4–7 ms after it. In 1,500 lines of 3,900 bytes with the same matches, ⏎ took 216–223 ms; the text, not the minimap, takes this time (`LineShape::x` for each match of each visible line).
- The blocks of the minimap took 50–76 µs of the layout. Their paint in one layer took 90–170 µs.
- A job took 3.0 ms for 770 lines of `element.rs` and 4–14 ms for 1,155 lines of the file of 200,000 lines, with syntax. Without syntax it took 0.3 ms for 770 lines.
- A drag of the scrollbar thumb by 1 pt per frame in 200,000 lines moves the view by about 270 lines. All rows of the minimap had blocks in each of 647 frames. Before the view asked near the edge, 60 of 266 frames had empty rows. A drag by 2 or 5 pt per frame moves the view by more than the part above and below it: then about half of the frames have empty rows until the job ends, and the next frame fills them.

## 7. Mouse (proposal)

| Action | Result |
|---|---|
| Press outside the box | The view scrolls so that the pressed line is in the middle. The press then drags the box. |
| Press on the box and drag | The box stays under the pointer, as the scrollbar thumb does. The text follows. |
| Release without a move | Nothing more. The caret and the selection stay. |
| Wheel or trackpad over the minimap | Scrolls the text as over the text |
| Pointer over the minimap | The box is lighter; the pointer is an arrow |

The jump has no animation. Sublime Text animates it, and that broke the drag after a click [I996].

## 8. Width, narrow editors, splits, on and off (proposal)

- **Width**: 100 columns, with 4 pt of space at each side: 108 pt. It does not change with the font size. The default line width of rustfmt is 100. VS Code draws 120 columns.
- **Narrow editors**: if an editor view is narrower than 540 pt (five times the minimap), the minimap hides. The text then keeps about 47 columns. When the view grows again, the minimap comes back.
- **Splits**: each editor view has its own minimap with its own box.
- **On and off**: the action **Show Minimap**, the name in JetBrains and in the View menu of Sublime Text. It is a toggle in the View menu with a check mark while the minimap is on, and Find Action finds it. It has no key.
- It applies to all editors in all windows, as the JetBrains setting does. Verstack has no settings yet, so the minimap is on at each start.

## 9. Edges

- **A text change above the view**: the old runs show for one job, then the new ones (section 6).
- **No syntax result yet**: blocks in the foreground colour. The background job makes them from the text without highlights.
- **An empty file**: the box at the top and no blocks.
- **5,000 problems**: the minimap draws only the marks of its part, a few per line.
- **Several carets**: each caret line has its band.
- **Text under the minimap**: never. The text area ends at the line before the minimap; horizontal scroll moves only the text.

## First step and later

| Part | When | What the person loses until then |
|---|---|---|
| Blocks, the box, click and drag, the marks of section 3, Show Minimap | first step of row E | — |
| The whole file made smaller (Fit to Document) | Later | the shape of a long file at one look |
| The minimap at the left (Move Minimap) | Later | — |
| A setting for width and scale [I3222]; remember on and off | Later, with settings | the minimap is on at each start |
| Git change marks [I2696] | Later, with version control | — |
| A popup with the code under the pointer, as the JetBrains structure hover | Later | a preview before the jump |
| An animated jump | Later | — |
| Find marks of the whole file on the stripe | Later (editing.md) | Find marks outside the minimap part |

## Contract

**`editor`** owns the minimap:

- the place, the width and the rule for narrow views; `Editor::minimap_width` tells the owner the width of the last frame, and the view draws one more frame when it changes;
- the map between lines, the minimap and the box, with the scroll range of the scrollbar;
- the paint of all quads in one layer, in the order of section 3; GPUI keeps the order of insertion inside a layer;
- the mouse: press, drag, wheel, hover;
- the runs of each document and their background job, with a stop and a version;
- the marks from its own state: carets, selections, usages at the caret, Find, problems.

**`syntax`** gives the highlights of a range, and `Syntax::outer_highlights` without the inner trees of Markdown. Its result for one version is cheap to clone and other threads can use it.

**`text`** gives snapshots and line ranges, as now.

**`app`**:

- the action Show Minimap in the View menu and in Find Action;
- the on and off state for all windows, through `verstack_editor::show_minimap` and `minimap_shown`;
- the place of the problem sign left of the minimap;
- the theme keys of section 2, all of which exist now.

The UI thread never computes highlights or runs for the minimap. Its cost per frame is under 1 ms and does not depend on the length of the file or of a line.

## Done when

1. In `crates/editor/src/element.rs`, the minimap shows blocks in syntax colours. Their shape matches the indents of the text. The stripe and the scrollbar stay to the right of it.
2. The box covers the visible lines in each view, at rest and while the text scrolls; it does not lag behind the text. Over the minimap it is lighter. At rest it is easy to see over empty lines and over dense code, and the blocks under it stay clear.
3. A click on a block far below the box brings that line to the middle of the view. The caret does not move. A drag after the click continues without a jump.
4. A drag of the box keeps it under the pointer and reaches both ends of the file. At the end, the last line can reach the top, as with the scrollbar.
5. In a file of 200,000 lines, drag the scrollbar thumb from top to bottom. Each frame shows blocks near the view, with no stutter and no strobe.
6. Fast typing in that file has the same frame time with the minimap on and off, within 1 ms (measure with the driver).
7. With a line of 5 MB, the minimap shows one row of 100 columns. Scrolling and typing are as fast as with the minimap off.
8. An error shows a red mark on its cells in the minimap and its mark on the stripe. The selection, the usages at the caret and Find matches show; the current match is orange. A match past column 100 shows at the right end.
9. An editor narrower than 540 pt has no minimap; wider, it comes back. In a split, each view has its own minimap and box.
10. View, Show Minimap turns it off in all editors, and again on. Find Action finds it.
11. No text draws under the minimap. Horizontal scroll of the text does not move it.

## Proposals

1. **Blocks, not letters**, in the full colours of the highlights.
2. **Two things at the right edge**: the minimap, then the stripe and the scrollbar as now.
3. **The box always shows**, in the scrollbar thumb colour, and lighter on hover and drag. The owner decided it on 2026-12-28: "always show the area where we are". It replaces "the box on hover only".
4. **A click brings the line to the middle**, the caret stays, the press continues as a drag.
5. **A part that moves**; the whole file made smaller is Later.
6. **100 columns, 1 pt per column, 2 pt per line, 108 pt wide**; hide below 540 pt.
7. **Quads in one paint layer**, runs from a background job.
8. **Show Minimap** for all editors, on at each start.
9. **Marks**: caret lines, selection, usages at the caret, Find matches while Find is open, counted problems.

## Not found

- The exact scale and width of the Sublime Text minimap, and whether a click puts the line in the middle. The documentation does not say, and we did not run it.
- Whether Sublime Text shows the minimap in a new window. The default files do not say.
- The defaults of the JetBrains minimap: on or off, side, fill or fit. Its help pages did not load.
- The GPU and Metal time of the quads, the upload of a picture, and the cost of small letters (section 6).

## Sources

- Sublime Text build 4215 for macOS, from https://www.sublimetext.com/download: [STD] the default package (the default preferences, the minimap settings, the main menu, the commands, the mouse map of the macOS scrollbar); [STT] the default and adaptive themes (the box colour and fade).
- Sublime Text documentation: [STC] https://www.sublimetext.com/docs/color_schemes.html (the border colour; the box shows on hover unless set); https://www.sublimetext.com/docs/themes.html (the box colour and opacity).
- Sublime Text forum: [F2866](https://forum.sublimetext.com/t/minimap-scroll-behavior-has-some-issues/2866), [F7275](https://forum.sublimetext.com/t/disappointing-minimap-behavior/7275), [F10942](https://forum.sublimetext.com/t/how-do-you-use-minimap-scroll-to-clicked-text/10942), [F18201](https://forum.sublimetext.com/t/bug-minimap-does-not-scroll-to-cursor-on-large-files/18201).
- Sublime Text issues, https://github.com/sublimehq/sublime_text/issues/: [I228](https://github.com/sublimehq/sublime_text/issues/228), [I536](https://github.com/sublimehq/sublime_text/issues/536), [I996](https://github.com/sublimehq/sublime_text/issues/996), [I1328](https://github.com/sublimehq/sublime_text/issues/1328), [I1584](https://github.com/sublimehq/sublime_text/issues/1584), [I1926](https://github.com/sublimehq/sublime_text/issues/1926), [I1946](https://github.com/sublimehq/sublime_text/issues/1946), [I2414](https://github.com/sublimehq/sublime_text/issues/2414), [I2696](https://github.com/sublimehq/sublime_text/issues/2696), [I2814](https://github.com/sublimehq/sublime_text/issues/2814), [I3054](https://github.com/sublimehq/sublime_text/issues/3054), [I3222](https://github.com/sublimehq/sublime_text/issues/3222), [I3578](https://github.com/sublimehq/sublime_text/issues/3578), [I3633](https://github.com/sublimehq/sublime_text/issues/3633), [I4289](https://github.com/sublimehq/sublime_text/issues/4289), [I4350](https://github.com/sublimehq/sublime_text/issues/4350), [I4514](https://github.com/sublimehq/sublime_text/issues/4514), [I6684](https://github.com/sublimehq/sublime_text/issues/6684).
- VS Code: [VSU] https://code.visualstudio.com/docs/getstarted/userinterface (Minimap); [VSO] https://github.com/microsoft/vscode/blob/main/src/vs/editor/common/config/editorOptions.ts, read on 2026-12-28 (the defaults and the layout of the minimap, the scrollbar width); [VSC] https://code.visualstudio.com/api/references/theme-color (the minimap colours).
- JetBrains: [RR] the minimap plugin of RustRover 2026.3.3 on this Mac, version 263.9005.96 (its descriptor and its texts). YouTrack: [J479](https://youtrack.jetbrains.com/issue/IJPL-479), [J26748](https://youtrack.jetbrains.com/issue/IJPL-26748), [J27836](https://youtrack.jetbrains.com/issue/IJPL-27836), [J26536](https://youtrack.jetbrains.com/issue/IJPL-26536), [P90183](https://youtrack.jetbrains.com/issue/PY-90183); also [PY-89725](https://youtrack.jetbrains.com/issue/PY-89725) (glitches while scrolling) and [IJPL-1007](https://youtrack.jetbrains.com/issue/IJPL-1007) (a request to drop the minimap, declined).
- [GP] gpui 0.3.0: `src/window.rs` (quads, images, paint layers, the image cache of 64 MB), `src/scene.rs` (draw order and layers); gpui_platform_apple 0.3.0: `src/metal_renderer.rs` (instanced quads), `src/metal_atlas.rs` (atlas sizes).
- [M] our measurement on 2026-12-28: a scratch program on the GPUI test platform, with `verstack-syntax` and `verstack-text` of this repository.
