# Colours and editing for TOML, JSON, YAML and Markdown

State: in progress. This is group 1 of "Languages and formats" in `docs/ROADMAP.md`, before step 4 of stage 2. Done: the colours of JSON, JSON with Comments, TOML, YAML and Markdown (sections 1 to 4), the editing rules of section 5, and the older colours of section 7. A file above its limit of section 6 opens as plain text with banner B9. Planned: an edit that crosses the limit removes the tree or brings it back (section 6).

## Purpose

Almost each Rust project has `Cargo.toml`, `Cargo.lock`, a `README.md`, JSON files and the YAML of its CI. A person reads and changes them each day. Verstack gives them the colours of One Dark Pro and the editing keys of editing.md, as it does for Rust. This file has no language servers.

All numbers come from a scratch program on an Apple M2 Pro with 16 GB with tree-sitter 0.27.3 in a release build, on 2026-12-28 [M]. The program parsed a string, not our rope, so Verstack can be slower (section 8).

## 1. Grammars

| Format | Crate | License | Last release | ABI | Binary | Clean build |
|---|---|---|---|---|---|---|
| JSON | tree-sitter-json 0.24.8 | MIT | 2024-11-11, 2 years ago | 14 | +6 KB | 0.5 s |
| TOML | tree-sitter-toml-ng 0.7.0 | MIT | 2024-12-03, 2 years ago | 14 | +24 KB | 0.9 s |
| YAML | tree-sitter-yaml 0.7.2 | MIT | 2025-10-07, 15 months ago | 14 | +185 KB | 1.2 s |
| Markdown | tree-sitter-md 0.5.4 | MIT | 2026-10-24, 2 months ago | 15 | +759 KB | 2.3 s |
| Rust, for comparison | tree-sitter-rust 0.24.2 | MIT | | 15 | 1,093 KB | 1.4 s |

- tree-sitter 0.27.3 loads grammars with ABI 13 to 15 [TS]. All four fit.
- Each crate needs only tree-sitter-language 0.1; we have 0.1.9. tree-sitter-md has an optional two-grammar parser that needs tree-sitter 0.27. We do not use it (below).
- "Binary" is the code and tables of the compiled C objects. "Clean build" is the time of the build script that compiles the C [M]. An incremental build does not compile them again. Together: about 1 MB and 5 s of one core.
- The crate tree-sitter-toml 0.20.0 has had no release since 2022. The `-ng` crate is the maintained one.
- tree-sitter-json, tree-sitter-toml-ng and tree-sitter-md have no license file in the crate. A release takes the texts from their repositories at the same tag.
- In the dev profile the four crates get opt-level 3, as tree-sitter-rust has (proposal).

**YAML 0.7.2 has two open defects.**

- A file with more than 32,768 lines parses as one error node, because the scanner keeps the row in 16 bits [Y49]. We saw it: in a file of 10 MB the tree ended at line 32,767 [M]. With CR LF line ends the limit is 16,384 lines [Y53].
- At about 250 levels of nested mappings, the scanner writes past the end of a buffer, and the process can crash [Y48]. We did not reproduce it.
- An open pull request fixes both [Y53]. Decision of the lead (2026-12-28): the workspace takes the crate from the upstream repository at the commit of that pull request, `a2dfd3c043867b672b0efe2062a714f0366193db`, until a release has the fix. The hash fixes the content. The lead read the change: it is only in `src/scanner.c` and in tests, it keeps the row in 32 bits, and it never writes past the buffer. The commit also has two changes that upstream took into its main branch after 0.7.2: strings over many lines without an indent (4463985, a new `src/parser.c` with ABI 15), and warnings of the scanner (a1c4812). The grammar and the names of the nodes are those of 0.7.2. Checked in a scratch program: 40,000 lines have a tree without an error to the end, also with CR LF, and 400 times `- ` on one line gives error nodes and no crash.

**Markdown has two grammars.** The block grammar parses headings, lists, quotes and code blocks. The inline grammar parses the text of each paragraph, heading and table cell: emphasis, code, links. Each such node gets its own inline parse, over the node without its named children [MDP].

The crate's own parser parses all inline parts again after each edit [MDP]. In a file of 1 MB this took 358 to 1,176 ms per key and 117 MB of trees [M]. That is too slow for typing.

What `syntax` does:

1. The stored tree of a file stays one: the block tree, parsed in the background as Rust is now.
2. A language can name node kinds whose text an inner grammar parses. Markdown names its inline nodes and table cells.
3. Inner trees are made on demand for the range that a caller asks for, on the UI thread (decision of the lead). The text of the node without its named children is the key of a tree, and spaces take the place of the children, so the offsets stay. All versions of a document share these trees, so after a key only the changed paragraph is parsed again. Limits:
   - A node over 8 KB keeps only its block colours. The inline grammar takes 0.2 µs per byte in real READMEs and up to 0.6 µs per byte in text that is all links, code and emphasis, so 8 KB takes 1.5 to 5 ms, after each key in it [M]. The largest paragraph in 300 READMEs of crates.io was 6 KB. Later: cut a larger node into parts of about 4 KB at line starts, so that it keeps its inline colours. Do it when a real file shows a person the missing colours.
   - One call parses at most 16 KB of new text. The rest of the range keeps its block colours until a later call.
   - The trees of at most 256 KB of text stay; the oldest go first.
   - Known limit: in a quote around a list nested 20 or more levels deep, lines deep in the list lose the quote colour. The highlight query starts at most 32 levels above the first visible node, and the quote is higher [M].
4. The answers join both trees: in highlights the inner kind wins, also over the quote, and the `>` of a quote inside a paragraph keeps the quote colour. Extend Selection goes from inner nodes to block nodes.

Measured in a dev build with `syntax` at opt-level 3, on a README of 57 KB and on this file, 60 lines in the middle, the lowest of 7 runs [M]: a new screen 1.2 to 1.3 ms, the same screen again 0.45 to 0.48 ms, the screen after a key 0.49 to 0.52 ms, the next page 0.27 to 1.5 ms.

This is also the smallest step for group 3. There a node chooses the inner language: the language name of a fenced code block, a block of a Vue file, a template string. Group 3 measures whether long inner parts, such as a `<script>` of 2,000 lines, need stored trees that parse incrementally.

## 2. Queries

Decision (proposal): we write our own query for each format, as `rust.scm`. We do not use the queries of the crates, for these reasons:

- **Order.** For equal ranges, our earlier pattern wins. The YAML query puts the key patterns after the general string pattern, so with our rule each key becomes a string: we saw it in the measurement program [M].
- **Other colours.** The TOML query gives keys the type colour and `=` the operator colour; One Dark Pro shows keys red and `=` plain. The YAML query gives anchors and tags the type colour; One Dark Pro shows them purple. The Markdown block query colours whole code blocks; One Dark Pro leaves them plain.
- **Names.** Verstack stops at a capture name that it does not know. A crate query needs a table of foreign names; for JSON that table would be as long as our own query of about ten lines.
- **Stability.** Our query changes only when we change it. A test compiles each query against its grammar, so a renamed node fails a test, not the person.

## 3. Colours

The values are those of One Dark Pro 3.20.7 with the grammars that VS Code users have for these formats [ODP] [VSG] [ETOML]. "Inner wins" applies: inline code in a heading is green.

| What | Kind | Colour |
|---|---|---|
| Keys: of JSON with their quotes, of TOML also in table headers, of YAML | fields, theme key `property` | `#e06c75` |
| String values, also plain YAML values and block scalars | strings | `#98c379` |
| Numbers, TOML dates, `true` and `false` of TOML and YAML, YAML `null` | numbers, constants, booleans | `#d19a66` |
| JSON `true`, `false`, `null` | enum variants, theme key `variant` (One Dark Pro gives them this colour in objects and arrays) | `#56b6c2` |
| Escapes, also `\*` in Markdown | escapes | `#56b6c2` |
| Comments | comments | `#7f848e` italic |
| YAML `&` and `*` of anchors and aliases, tags `!x`, `\|` and `>` | keywords | `#c678dd` |
| YAML names of anchors and aliases | variables | `#e06c75` |
| Brackets, `,`, `:`, `=`, YAML `-` and `---` | punctuation | `#abb2bf` |
| Markdown heading with its `#` or its underline | **new: heading**, Kit `title` | `#e06c75`, bold |
| Markdown italic text with its signs | **new: emphasis**, Kit `emphasis` | `#c678dd` italic |
| Markdown bold text with its signs | **new: strong**, Kit `emphasis.strong` | `#d19a66`, bold |
| Text of a link or image | **new: link text**, Kit `link_text` | `#61afef` |
| URL of a link, image or autolink | **new: link URL**, Kit `link_uri` | `#c678dd`, underline |
| Inline code without its backticks | **new: code**, Kit `text.literal` | `#98c379` |
| Backticks of inline code, list markers `-` `*` `+` `1.` | **new: marker**, Kit `punctuation.special` | `#e5c07b` |
| Block quote with its `>` | **new: quote**, `quote` in the object `verstack` | `#5c6370` |
| Label of a link definition `[x]:` | constants | `#d19a66` |
| Code blocks, HTML, tables, strikethrough, front matter | none: editor text | `#abb2bf` |

- JSON, TOML and YAML need no new kind. A key is red and a string value green, as in One Dark Pro, so a key does not look like a value.
- Known limit: in a JSON escape `\u00e9`, only `\u` has the escape colour, and the four digits have the string colour. The grammar makes only `\u` the escape node [JG], and a query cannot colour a part of a node.
- Markdown needs eight new kinds. The GPUI Kit format has names for seven [KIT]; the quote goes into the object `verstack`, as theme.md says for colours that the Kit lacks.
- **Bold.** One Dark Pro has no bold by default. Its own option "bold" makes headings and bold text bold [ODPB]. Verstack shows them bold (decision of the lead; the owner can change it when they see it).
- The Kit style has a colour, a font style and a font weight, but no underline [KIT]. `app` reads bold from the theme file and underlines link URLs by its own rule. The style of a kind in the editor grows from colour and italics to colour, italics, bold and underline.
- Two small differences from One Dark Pro (proposal): the round brackets of a Markdown link stay plain (One Dark Pro: `#e06c75`), and TOML keys of arrays get no colour of their own (One Dark Pro gives `#e5c07b` only with a TOML language server).

## 4. Which files

| Language | Extensions | Whole names and other rules |
|---|---|---|
| TOML | `.toml`, so also `.clippy.toml`, `rustfmt.toml`, `pyproject.toml` | `Cargo.lock`, `uv.lock`, `poetry.lock`, `rust-toolchain`, `config` in a `.cargo` folder |
| JSON | `.json`, `.jsonl`, `.ndjson`, `.js.map`, `.css.map`, `.webmanifest`, `.har`, `.geojson` | `flake.lock`, `deno.lock`, `composer.lock` |
| JSON with Comments | `.jsonc` | `tsconfig.json`, `jsconfig.json`, `tsconfig.*.json`, `tsconfig-*.json` and the same for `jsconfig`; `.babelrc`, `.babelrc.json`, `babel.config.json`, `.eslintrc.json`, `.swcrc`, `bun.lock`, `devcontainer.json`, `.devcontainer.json`; each `.json` in a `.vscode` folder |
| YAML | `.yaml`, `.yml` | |
| Markdown | `.md`, `.markdown`, `.mdown`, `.mkd` | |
| JSON with Comments or YAML | | `.prettierrc`, `.eslintrc`, `.stylelintrc` without an extension: JSON with Comments if the first character that is not whitespace is `{` or `[`, else YAML (proposal) |

- A whole name wins over an extension: `tsconfig.json` is JSON with Comments. The lists follow VS Code [VSJ] [VSC] [VST], shortened to the files of our users.
- Other names stay plain text, as now. `.mdx` is not Markdown: it contains JSX.
- `rust-toolchain` can be one word in its old form. It then shows without colours.
- **JSON with Comments: one grammar, two languages** (proposal). tree-sitter-json accepts `//` and `/* */` in each JSON file [JG], so both show comments in the comment colour. They differ only in ⌘/ (section 5). A trailing comma, which `tsconfig.json` allows, makes a small error node and no visible change [M].

## 5. Editing

The rules of editing.md apply, with a table per language. The lead accepted the rules of this section as decisions on 2026-12-28.

| | JSON | JSON with Comments | TOML | YAML | Markdown |
|---|---|---|---|---|---|
| ⌘/ | nothing | `// ` | `# ` | `# ` | nothing; `<!-- -->` is Later |
| Quotes that pair | `"` | `"` | `"` `'` | `"` `'` | none |
| Surround a selection, besides brackets | `"` | `"` | `"` `'` | `"` `'` | `"` `'` `` ` `` `*` `_` |
| Matching bracket | yes | yes | yes | yes | Later |

Brackets pair in all of them by the rule of editing.md, section 4.

1. ⌘/, Join Lines and ⏎ in a comment use the marker of the language, as editing.md uses `//`. Only Rust has doc comments.
2. In TOML and YAML, `'` pairs by the rule of `"`, not by the rule for Rust lifetimes. A word character before the caret stops the pair, so `don't` types one quote.
3. Markdown pairs no quotes and no backticks, because prose has apostrophes. VS Code also only surrounds with them [VSM].
4. **The indent unit comes from the file** (decision of the lead, 2026-12-28): the smallest step of 2 or more spaces from a line to a deeper next line, in the first 1,000 lines. Else 2 spaces for JSON, YAML and Markdown, and 4 for TOML. YAML never gets a tab, because YAML does not allow tabs in the indent. JetBrains can also detect the indent of a file [JCS].

**⏎ in JSON and TOML.** The opener rules of editing.md, section 5, with `[` and `{`. The continuation steps 5 and 6 do not apply: a line after a pair without a comma gets the base, not one unit more. TOML lines outside brackets keep the indent of the line above.

**⏎ in YAML**, as JetBrains does it [JY]:

- After a key with no value, `key:`: one unit deeper. After `key: value`: the same level.
- After `|` or `>` at the end of a line: one unit deeper. In a block scalar ⏎ keeps the indent of the line; the Rust rule for strings does not apply.
- After an item `- value`: a new item `- ` at the same column. After an item that holds a mapping, `- key: value`: the column of `key`, without a new marker.
- ⏎ on an item with only `- `: the marker goes away, and the caret goes to the level of the parent.
- ⌫ right after `- `: removes the marker and its space; the text after it stays.
- Inside `[` and `{`: the opener rule.
- In a quoted scalar ⏎ also keeps the indent of the line. YAML ignores whitespace at the start of the next lines of a quoted scalar, and a line with less indent can break the mapping.

**⏎ in Markdown**, as JetBrains does it [JMK]:

- At the end of a list item with text: a new item with the same marker at the same column. `3.` gives `4.`, and `- [x]` gives `- [ ] `.
- On an item with only its marker: the marker goes away (decision of the lead, 2026-12-28; JetBrains documents only ⌫ for this).
- ⌫ right after the marker of an empty item: removes the marker.
- Elsewhere: the rule of stage 1. Renumbering of the rest of a list, `> ` on the next line and tables are Later.

**The indent is a part of the meaning** in YAML and Markdown, so two rules of editing.md, section 5, do not apply there:

- ⌫ in the whitespace of a line goes back to the previous stop of the indent unit, as in stage 1. It does not remove a line at the indent of the rules, because the level after `key: value` or a list is a choice of the person.
- A paste keeps the indent of the pasted text. In JSON and TOML a paste moves to the indent of the place, as in Rust.

**Extend Selection** uses the steps of editor.md. For each language `syntax` names the nodes whose content comes first without delimiters: strings of JSON and TOML, quoted YAML scalars, and in Markdown inline code, emphasis, bold and link text. In Markdown the chain then goes to the lines of the paragraph, the list item, the list, the section of the heading and the file.

## 6. Large files

Proposal: one budget for all languages. The tree of one file uses at most about 256 MB, and the parse after one key takes at most about 50 ms in the background. The measured costs give these limits [M]:

| Format | Tree per MB of text | One key, per MB of file | Limit |
|---|---|---|---|
| JSON | 12.7 MB | 0.6 ms; at 20 MB up to 76 ms, at 50 MB up to 238 ms | 20 MB |
| TOML | 21 MB | 2 ms | 10 MB |
| YAML | 35 to 51 MB | 30 ms | 1.5 MB |
| Markdown | 63 MB | 20 to 59 ms | 1 MB |
| Rust | 36 MB | 7 to 16 ms | 7 MB |

Today Rust has no limit, and by the measured rate a Rust file of 128 MB makes a tree of about 4.6 GB. So Rust gets its limit with this work (decision of the lead). 200,000 lines of Rust are about 4 MB.

Long lines are no problem. A minified JSON of 5 MB on one line: first parse 204 ms, 3 to 5 ms per key, 0.2 ms for the highlights of 8 KB. A source map with one string of 5 MB: 26 to 29 ms per key, because the string is one token.

Above the limit (proposal):

- The file opens as plain text in the editor colour, with the keys of a file without a tree (editor.md, "Slow or no syntax").
- **B9**, an information banner: "No syntax colours: the file is larger than 20 MB." It has the limit of the language.
- Scrolling and typing cost as much as in a plain file.
- An edit that crosses the limit removes the tree, or brings it back, from the next version.

JetBrains turns off its code assistance above 2,500 KiB by default and opens files up to 20,000 KiB [RRP]. CLion also turns off the colours above its limit [JFS].

## 7. Text with errors

We changed a file of about 2,000 lines in the middle, parsed it incrementally, and counted the lines below whose colours changed [M].

| Format | The edit | Lines below with other colours |
|---|---|---|
| JSON | `"` on a new line, a missing comma, `{` or `[` before a value, a key without a value, an extra `}` | 0 to 2 |
| JSON with Comments | `/*` without `*/` | 705 of 897, without colours |
| TOML | `"`, `{` or `[` in a value, a key without a value, half a key, a header `[dep` without `]` | 0 to 2 |
| TOML | `"""` or `'''` in a value | all to the end: one string, correct TOML until it closes |
| YAML | `"`, `'`, `[` or `{` without its end, a key without `:`, `\|` alone, `*` alone | 0 |
| YAML | a line with 3 spaces in a mapping of 2, an item `- x` in a mapping, a tab in the indent | all 1,254 lines to the end lose their colours |
| Markdown | `` ` ``, `**` or `[y](http` without its end; `#`, `>`, `-`, `\|` or 4 spaces at the start of a paragraph | 0 |
| Markdown | a fence ```` ``` ```` without its end | up to the next fence: correct Markdown |
| Markdown | `<!--` without `-->` | all to the end: correct Markdown |

In JSON, TOML and Markdown the rest of the file keeps its colours. The exceptions are an open string, comment or fence, where the format itself gives the rest a new meaning until the person closes it. In YAML a wrong indent is common while a person types, and it removes the colours of the whole rest of the file.

**Rule** (for all languages), in `syntax`:

- A large new error is an error in the lines of the last edit that also changes the nodes 21 lines above or below these lines.
- The older tree is the last tree without a large new error. It moves through each edit.
- While the newest tree has a large new error, each line that changed since the text of the older tree takes the new colours. The older tree colours only text that it parsed. All other lines keep its colours. So new code below an open error has its colours.
- With more than 1,000 changes since the older tree, for example after Replace All, the older colours end.
- The error can start far above the edit: in YAML and JSON it can start at the first line. In YAML the parse can also stop at the edit, and then the lines below have no nodes [M].
- After a large new error, an edit at another place keeps the older colours while the tree has an error anywhere. Below an item `- x` in a YAML mapping there is no error node.
- The older colours end when the tree has no error, or when the nodes at those two lines are the same as in the older tree again. A reload from disk is an edit like the others.
- A file that is broken when it opens has no older tree, so it shows what its tree gives.
- Known limit: the file has a small error at another place, and the person closes a string around more than 20 lines of code. These lines keep the colours of code until an edit that is not near the end of the string, or until the other error is gone.
- Only two lines are compared, in about 15 µs. A comparison of the whole trees takes 40 ms in a JSON of 6 MB [M].

## 8. Numbers

Generated files in the shape of `package-lock.json`, `pnpm-lock.yaml`, `Cargo.lock`, a CI file and a README [M]. "One key" is a character typed in the middle, five times; the table gives the lowest and the highest time.

| File | Size, lines | First parse | Tree | One key |
|---|---|---|---|---|
| JSON lock | 1 MB, 29,593 | 36 ms | 13 MB | 0.5–0.7 ms |
| JSON lock | 10 MB, 293,947 | 335 ms | 127 MB | 5.5–7.5 ms |
| JSON lock | 20 MB, 587,180 | 990 ms | 254 MB | 12–76 ms |
| JSON lock | 50 MB, 1,465,179 | 2,081 ms | 633 MB | 50–238 ms |
| JSON, one line | 5 MB, 1 | 204 ms | 83 MB | 3.3–5.5 ms |
| TOML lock | 1 MB, 40,092 | 54 ms | 21 MB | 1.3–3.8 ms |
| TOML lock | 5 MB, 199,843 | 313 ms | 105 MB | 10–13 ms |
| YAML lock | 0.3 MB, 8,635 | 21 ms | 10.5 MB | 8.8–9.0 ms |
| YAML lock | 1 MB, 28,744 | 67 ms | 35 MB | 31–32 ms |
| YAML CI | 0.3 MB, 13,399 | 32 ms | 15 MB | 12.4–12.5 ms |
| Markdown, block tree | 0.1 MB, 3,935 | 18 ms | 6.4 MB | 1.9–6.1 ms |
| Markdown, block tree | 1 MB, 38,642 | 178 ms | 63 MB | 20–59 ms |
| Markdown, block tree | 10 MB, 381,733 | 2,569 ms | 615 MB | 388–1,737 ms |
| Markdown, crate parser, all inline | 1 MB | 439 ms | 118 MB | 358–1,176 ms |
| Rust | 10 MB, 489,277 | 936 ms | 362 MB | 68–164 ms |

The highlights of one screen took 0.07 to 0.21 ms in each format, under the 1 ms of editor.md. ROADMAP gives 25 ms per key for 200,000 lines of Rust through our own `Parser`, so these numbers have the right order but are not the exact cost in Verstack.

## Group 2 and later

The table per language holds what group 2 needs, without new ideas: an optional line comment marker and block comment markers (CSS has only `/* */`), the quotes `'`, `"` and `` ` ``, nodes of code inside a string (template strings), and the budget of section 6. Group 3 adds inner languages that a node chooses (section 1).

## Contract

- **`syntax`**: the language from the path and the first character of the text (section 4), as `Language::of_path` does it today; for each language the grammar, our query, the comment markers, brackets, quotes, the nodes of strings and comments, the inner grammar, and the limit, checked before a parse. Inner trees on demand, kept with their version. The older colours of section 7, in the highlights of a version.
- **`editor`**: kinds with bold and underline; ⏎ and ⌫ for YAML items and Markdown lists; the indent unit from the file.
- **`app`**: the new keys of the theme file; the banner of section 6. Quick Documentation colours code blocks marked `toml`, `json`, `jsonc`, `yaml` and `yml` with our `syntax`, as it colours `rust` blocks (diagnostics.md, section 9).
- editing.md, section 0 ("Rust only") then names these languages too.

## Done when

1. `Cargo.toml`: `[package]` and the keys are red, strings green, numbers, booleans and dates orange, comments grey italic, `=` and brackets plain.
2. `package.json`: keys with their quotes red, string values green, numbers orange, `true`, `false` and `null` cyan.
3. `tsconfig.json` with a `//` comment and a trailing comma: the comment is grey italic, and nothing else changes colour. ⌘/ adds `// `. In `package.json` ⌘/ changes nothing.
4. `.github/workflows/ci.yml`: keys red, values green, `&x` and `*x` with a purple sign and a red name, `|` purple.
5. `README.md`: headings red and bold, bold text orange and bold, italic text purple and italic, inline code green with yellow backticks, link text blue, its URL purple and underlined, list markers yellow, quotes dark grey, a fenced code block plain.
6. In the middle of a YAML file, type a line with one space too many. The lines below keep their colours. Remove the space: nothing jumps.
7. YAML: ⏎ after `jobs:` indents by the unit of the file. ⏎ after `- run` gives `- `; ⏎ again removes it.
8. Markdown: ⏎ after `1. one` gives `2. `; ⏎ on the empty `2. ` removes it.
9. In a JSON file with 2 spaces, ⏎ between `{` and `}` puts the caret 2 spaces deeper and `}` on its own line.
10. `.prettierrc` that starts with `{` is JSON with Comments; one with `semi: false` is YAML.
11. A `package-lock.json` of 50 MB opens without colours and with the banner, and scrolling and typing show no pause. A file of 10 MB has its colours in 1 s.
12. A YAML file of 40,000 short lines has colours to its end. A YAML file with 400 times `- ` on one line does not crash Verstack.
13. Extend Selection in JSON, caret in a word of a string value: the word, the content, the string, the pair, the content of the object, the object. In Markdown, caret in a bold word: the word, the bold text, the same with `**`, the paragraph, the section.
14. Quick Documentation of a symbol whose docs have a `toml` code block shows it in TOML colours.
15. A Rust file of 200,000 lines scrolls and types as fast as before.

## Decisions

Of the lead: group 1 is TOML, JSON, Markdown and YAML; no language servers; the standard look of One Dark Pro; the design fits group 2 without its details.

Proposals of this file:

1. The four crates of section 1; tree-sitter-md without its own parser.
2. YAML at the commit of [Y53] until a release has the fix (decided).
3. Our own queries for all four formats.
4. Markdown inline trees on demand, kept with their version.
5. Keys use the kind of fields, JSON literals the kind of enum variants; eight new kinds for Markdown; headings and bold text are bold.
6. JSON with Comments: one grammar, two languages.
7. The size limits of section 6, from one budget.
8. Older colours below a large new error (section 7) (decided).
9. The indent unit from the file, and the editing rules of section 5 (decided).

## Not found

- Whether JetBrains keeps any colours above its limit of 2,500 KiB, and what VS Code does with a JSON file of 50 MB: not checked.
- The JetBrains defaults for the indent of JSON and YAML, and whether its indent detection is on by default: not found.
- What JetBrains does on ⏎ on an empty Markdown list item: its help describes only ⌫.
- Real files can differ from our generated ones. We did not measure our rope and `Parser`, a dev build at opt-level 0, or a linked Verstack.
- Why one key in YAML costs 30 ms per MB of file, and why a Markdown block node takes 306 bytes, six times a JSON node: not found.
- The crash of [Y48]: not reproduced.

## Sources

- [M] Measurements of 2026-12-28 with a scratch program outside the repository: tree-sitter 0.27.3 and the four crates of section 1, release build, Apple M2 Pro, 16 GB. Tree memory is the change of the bytes in use of the macOS allocator after the parser was dropped. Binary sizes are the segment sizes of the compiled objects.
- [TS] tree-sitter 0.27.3, `include/tree_sitter/api.h`: language versions 13 to 15.
- crates.io pages of tree-sitter-json, tree-sitter-toml-ng, tree-sitter-toml, tree-sitter-yaml and tree-sitter-md, read on 2026-12-28; the sources of the four crates: `src/parser.c` (ABI), `queries/highlights.scm`, `Cargo.toml`.
- [JG] tree-sitter-json 0.24.8, `grammar.js`: comments in each document, no trailing commas, strings without line breaks.
- [MDP] tree-sitter-md 0.5.4, `bindings/rust/parser.rs`: the inline ranges, and a parse of all inline parts after each edit; `README.md`, "Goals": made for highlighting, not for correctness.
- [Y49] https://github.com/tree-sitter-grammars/tree-sitter-yaml/issues/49
- [Y48] https://github.com/tree-sitter-grammars/tree-sitter-yaml/issues/48
- [Y53] https://github.com/tree-sitter-grammars/tree-sitter-yaml/pull/53
- tree-sitter-markdown, the changes from 0.5.3 to 0.5.4 (fixes of crashes in the scanner): https://github.com/tree-sitter-grammars/tree-sitter-markdown/compare/v0.5.3...v0.5.4
- [ODP] One Dark Pro 3.20.7, `themes/OneDark-Pro.json`: https://github.com/Binaryify/OneDark-Pro
- [ODPB] One Dark Pro 3.20.7, `src/themes/themeData.ts` and `package.json`: the option "bold", off by default.
- [VSG] VS Code grammars of JSON, YAML and Markdown: https://github.com/microsoft/vscode/tree/main/extensions (`json`, `yaml`, `markdown-basics`, folder `syntaxes`).
- [ETOML] Even Better TOML, grammar and package: https://github.com/tamasfe/taplo/tree/master/editors/vscode
- [VSJ] [VSM] VS Code `extensions/json` and `extensions/markdown-basics`: `package.json` and `language-configuration.json`.
- [VSC] VS Code `extensions/configuration-editing/package.json`. [VST] VS Code `extensions/typescript-basics/package.json`.
- [KIT] GPUI Kit (gpui-component) 1.1.0, `src/highlighter/registry.rs`: the theme names and the fields of a style.
- [JY] https://www.jetbrains.com/help/idea/yaml.html, "Typing handlers"
- [JMK] https://www.jetbrains.com/help/idea/settings-smart-keys-markdown.html
- [JCS] https://www.jetbrains.com/help/idea/settings-code-style.html, "Indents detection"
- [JFS] https://www.jetbrains.com/help/clion/configuring-file-size-limit.html
- [RRP] RustRover 2026.3.3, `Contents/bin/idea.properties`.
