# Colours and editing for HTML, SVG and `.env` files

State: HTML, XML and the stop of a parse after 5 s are built (2027-01-02). `.env` is in work. The lead accepted the proposals on 2026-12-28, with the six decisions in "Decisions of the lead". This is group 5 of "Languages and formats" in `docs/ROADMAP.md`. The items marked Later are not part of it.

## Purpose

A web client has an `index.html`, icons in SVG and a `.env` file with its settings. Rust and Go services have `.env` files too, for Docker Compose and for their loaders. Verstack gives these files the colours of One Dark Pro and the editing keys of editing.md, as it does for the languages of groups 1 and 2.

This file adds only what group 5 needs. The rules that are the same are in [languages.md](languages.md) and [languages-2.md](languages-2.md).

All numbers come from a scratch program on an Apple M2 Pro with 16 GB, with tree-sitter 0.27.3 in a release build, on 2026-12-28, with real files [M]. The program parsed a string, not our rope, as in languages.md.

## 1. Grammars

| Language | Grammar | License | Last release | ABI | Objects | Compile |
|---|---|---|---|---|---|---|
| HTML | tree-sitter-html 0.23.2, crates.io | MIT | 2024-11-11, 2 years ago | 14 | 18 KB | 0.5 s |
| XML, also SVG | tree-sitter-xml 0.7.0, crates.io | MIT | 2024-11-13, 2 years ago | 14 | 45 KB | 0.3 s |
| `.env` | tree-sitter-dotenv 1.1.4 of pnx, git tag only | MIT | 2026-12-21, 1 week ago | 15 | 9 KB | 0.1 s |

- All three load in tree-sitter 0.27.3, and each needs only tree-sitter-language 0.1.
- "Objects" is the code and data of the compiled C files, and "Compile" is one compile of them with `-O3` [M].
- The crates of HTML and XML have no license file. Their repositories added one after these releases. A release of Verstack takes the text from the repositories, as for the TypeScript crate.
- The XML crate also has a grammar of DTD files. We did not measure whether the linker drops it when Verstack does not use it.

**HTML.** tree-sitter-html has 33 open issues and pull requests. Since the release, the main branch has only changes of CI and a license file. In 3,113 pages of the Rust documentation, 3 pages had error nodes, 10 in all. 13 Angular templates and 16 `index.html` files of Vite had none. Defects that we saw [M]:

- A bare `>` or `&` in text gives a small error node [HI141] [HI143]. The Wikipedia page "HTML" has 129 of them, all from `>` in code samples. The error stays inside its element.
- The text of `<title>` and `<textarea>` has elements, as in VS Code. In a browser it is only text [HI146].
- A list of open tags in the scanner makes the parse quadratic in the number of unclosed tags (section 6).
- A new tag in the middle of a large file parses again only near it in our test: 4.8 ms in a page of 16 MB. An old issue says that everything after a new tag parses again [HI23].

**XML and SVG.** tree-sitter-xml has 4 open issues and pull requests. Its main branch moved to ABI 15 on 2026-12-28 and fixed the scanner for newer tree-sitter headers [XI37]. The crate 0.7.0 compiles with its own older header, and our sanitizer run found nothing in it (section 7). Open defects: attribute names with letters other than ASCII [XI40], and a processing instruction before the root element on the same line [XI41].

The XML grammar keeps each character of an attribute value as a node of its own. So its tree is about 90 times the size of the attribute text, and a key in an attribute of 52 KB takes 11 ms (section 6). SVG files are mostly attribute text: the `d` of a path.

**Three grammars for SVG** [M]. We parsed 1,261 Material icons, 3,480 Simple Icons, 70 SVG files of Wikimedia and of Vite templates, and 43 XML files: 40 property lists of macOS, a Maven schema, a Maven project and a property list of 2.75 MB.

| | tree-sitter-xml 0.7.0 | tree-sitter-html 0.23.2 | tree-sitter-svg 0.8.0 |
|---|---|---|---|
| SVG files with error nodes | 0 of 4,811 | 5 of 4,811 | 1 of 4,811, and 41 error nodes in the Bootstrap Icons sprite |
| XML files with error nodes | 0 of 43 | 43 of 43 | 43 of 43 |
| Its errors | none | the `<?xml … ?>` line, a DOCTYPE with declarations | an `id` that starts with a digit, a DOCTYPE with `PUBLIC` |
| Tree per MB of SVG | 50 to 98 MB | 2 to 17 MB | 3 to 41 MB |
| One key in a path of 52 KB | 11 ms | 0.35 ms | 0.5 ms |
| A typed `<g>` without its end | most lines change colour; the older colours of languages.md, section 7, stay | nothing changes | 3 lines change |
| Its project | tree-sitter-grammars | tree-sitter | one author, on crates.io since 2026-07, 3 stars, 790 downloads |

Proposal: tree-sitter-xml 0.7.0 for SVG and for XML. It is the only one without errors in real files, and XML files come with it at no cost. VS Code also opens SVG as XML [VSX]. The cost is the size of its tree: the limit of section 6 is 2.5 MB. A fix is one change of the grammar: one token for a run of plain characters in an attribute value. With it, the tree would be near the size of the HTML grammar. We did not build it. It needs the tree-sitter CLI and a fork or an upstream change.

**`.env` has no grammar on crates.io.** We compared four choices with our samples and with 100 public `.env.example` files from GitHub [M]:

| | dotenv of pnx 1.1.4 | tree-sitter-bash 0.25.1 | tree-sitter-properties 0.3.0 | A small grammar of ours |
|---|---|---|---|---|
| Source | git tag, no crate | crates.io, MIT, 109 open issues and pull requests | crates.io, MIT | none yet |
| Objects | 9 KB | 1,365 KB | 10 KB | about 10 KB, by the size of pnx |
| Public files with error nodes | 8 of 100: mostly lines that are not `.env` at all, and `${A:?error}` | 9 of 100: placeholders such as `<value>` | 0 | not measured |
| `"say \"hi\""` | error | yes | no strings | yes |
| `${PORT:-3000}`, `${A}/path`, `$A/path` | errors | yes | no expansion | yes |
| `KEY.WITH.DOTS`, `KEY-WITH-DASH`, `KEY: value` | errors | the colours of a command | yes | yes |
| `export KEY=1` | yes | yes | the key is `export KEY` | yes |
| Values over many lines in quotes | yes | yes | no | yes |
| `KEY=a#b` | `#b` is a comment | `a#b` is the value | `a#b` is the value | by the rule below |
| An error spreads | no, the line ends it | yes: after `<value>` the next lines become redirections | no | — |

Decision of the lead: a small grammar of ours. Most entries are one line, so the grammar is short, and the rules come from the loaders that people use (below). pnx gives errors on forms that the loaders accept: escaped quotes, `${A:-b}`, a variable at the start of a value, and keys with `.`, `-` or `:`. bash gives wrong colours to placeholders and to values with spaces. properties knows no quotes, `export` or `${…}`.

**The rules of `.env`.** The loaders do not agree [DOTENV]:

| | Node dotenv 18.0.10: Vite, Next.js | Docker Compose | python-dotenv 1.2.5 | godotenv 1.6 | dotenvy 0.15.7, Rust |
|---|---|---|---|---|---|
| `#` after a value | starts a comment, also in `a#b` | a comment only after a space | a comment only after a space | a comment only after a space | a comment only after a space |
| `${A}` and `$A` | no; dotenv-expand adds them | both, also `${A:-b}`, `${A?err}` | only `${A}` and `${A:-b}` | both | both |
| In single quotes | text | text | text | text | text |
| Quotes over many lines | yes, also backticks | single quotes | yes | yes | yes |
| `export`, `KEY: value` | both | `:`; its rules do not name `export` | `export` | both | `export` |

Decision of the lead: the grammar of ours takes the rule of four loaders. `#` starts a comment only at the start of a line, or after a space or a tab outside quotes. Thus `URL=https://x.test/#top` and `COLOR=#ff0000` keep their values. A Node project reads `KEY=a#b` as `a`.

## 2. Queries

Our own queries, as for group 2. They map the nodes to the kinds of section 3. The query of the HTML crate has only seven patterns and no kind for character references. The query of the XML crate uses kinds that Verstack does not have.

## 3. Colours

The colours of VS Code come from its HTML, XML and dotenv grammars with One Dark Pro 3.20.7 [M].

**Tags keep the variables kind** (decision of the lead). JSX tags have this kind today, and One Dark Pro gives it #e06c75. There is no new kind.

**HTML**

| What | Kind | Colour | VS Code |
|---|---|---|---|
| Tag names: opening, closing and self-closing tags, also a closing tag without an opening tag | variables | #e06c75 | same |
| `<`, `>`, `</`, `/>`, `=` | punctuation | #abb2bf | same |
| Attribute names, also `data-…`, `aria-…` and attributes without a value | attributes | #d19a66 | same |
| Attribute values with their quotes, also values without quotes | strings | #98c379 | same |
| Character references `&amp;`, `&#169;`, `&#x2014;` | escapes | #56b6c2 | different: #e06c75 |
| Comments `<!-- … -->` | comments | #7f848e italic | same |
| `<!DOCTYPE html>`: `<!` and `>`, `DOCTYPE`, `html` | punctuation, variables, attributes | | same |
| Text | none | editor colour | same |
| The text of `<script>` and `<style>` | none until group 3 (section 8) | editor colour | different: JavaScript and CSS colours |
| The value of `style="…"` | strings | #98c379 | same: VS Code shows CSS there, all green in One Dark Pro |
| The value of `onclick="…"` and other `on…` attributes | strings | #98c379 | different: JavaScript colours |

**XML and SVG**

| What | Kind | Colour | VS Code |
|---|---|---|---|
| `<?xml version="1.0"?>`: `<?` and `?>`, `xml`, `version`, `encoding`, `standalone`, values | punctuation, variables, attributes, strings | | same |
| A processing instruction such as `<?xml-stylesheet …?>`: its name; the rest | variables; editor colour | | not compared |
| `<!DOCTYPE svg PUBLIC "…" "…">`: `DOCTYPE`, the root name, the rest | keywords, types, editor colour | #c678dd, #e5c07b | same |
| Declarations inside the DOCTYPE: `ENTITY`, `ELEMENT`, `ATTLIST`; their values | keywords; strings | | not compared |
| Tag names, also with a prefix: `svg:rect` | variables | #e06c75 | same |
| Attribute names with a prefix and its `:`: `xmlns:xlink`, `xlink:href`, `inkscape:label` | attributes | #d19a66 | same |
| `<`, `>`, `</`, `/>`, `=` | punctuation | #abb2bf | same |
| Attribute values with their quotes | strings | #98c379 | same |
| `<![CDATA[ … ]]>`, also the CSS of an SVG `<style>` in it | strings | #98c379 | same |
| Entity and character references | escapes | #56b6c2 | different: `&` and `;` #d19a66, the name #e06c75 |
| Comments | comments | #7f848e italic | same |
| Text | none | editor colour | same |

**`.env`**

| What | Kind | Colour | VS Code |
|---|---|---|---|
| Comments: a line that starts with `#`, and `#` after a space at the end of a value | comments | #7f848e italic | same, but VS Code also cuts at `#` without a space |
| `export` | keywords | #c678dd | same |
| The key | variables | #e06c75 | same |
| `=` and `:` | operators | #56b6c2 | same |
| Values in quotes, with the quotes | strings | #98c379 | same |
| Values without quotes, also numbers and `true` | strings | #98c379 | different: editor colour, numbers #d19a66 |
| `${` and `}` | keywords | #c678dd | same, as in JavaScript templates |
| The name in `${NAME}` and in `$NAME` | variables | #e06c75 | same for `${…}`; VS Code does not colour `$NAME` |
| `:-`, `-`, `:?`, `?`, `:+` in `${A:-b}`; the default value | operators; strings | | different: all #e06c75, as the name |
| Escapes in double quotes: `\n`, `\t`, `\"`, `\\` | escapes | #56b6c2 | same |
| Single quotes | strings, no `${…}` and no escapes inside | | same |

A value is always text for the program that reads it. So all values have one colour (proposal).

## 4. Which files

| Language | Files |
|---|---|
| HTML | `.html`, `.htm`, `.xhtml` |
| XML | `.svg`, `.xml`, `.xsd`, `.xsl`, `.xslt`, `.plist`, `.rss`, `.atom`, `.csproj`, `.props`, `.targets`, `.xaml`, `.storyboard`, `.xib`, `.iml`, `.wsdl`, `.kml`, `.gpx`, `.xlf`, `.xliff`; a file without an extension whose first characters are `<?xml` |
| `.env` | `.env`; a name that starts with `.env.`; a name that ends with `.env` |

- `.env.example`, `.env.local`, `.env.production.local` and `.env.vault` are `.env` files. So are `web.env` and `production.env`: VS Code opens them as dotenv [VSD].
- A known extension wins over the `.env.` name. `.env.d.ts` stays TypeScript, and `.env.json`, `.env.js` and `.env.yaml` keep their languages. `vite-env.d.ts` and `env.d.ts` do not start with `.env`, so they are TypeScript anyway.
- `.envrc` stays plain text. It is a shell script of direnv, with commands such as `use flake` and `PATH_add bin`, and VS Code opens it as a shell script [VSD]. It gets the shell picture.
- `.flaskenv` is a `.env` file in VS Code. Verstack leaves it as plain text: our users rarely have it.
- A property list in the binary format starts with `bplist00` and is not UTF-8 text. It opens as a file that is not text, whatever its extension. `.svgz` is compressed, so it is not text either. Both go to the hex view of [hex.md](hex.md) when it exists.
- `.dtd` stays plain text. The XML crate has a DTD grammar: Later.
- Go templates `.tmpl` and `.gohtml`, and the templates of other tools, stay plain text.
- The pictures of these files are in [file-icons.md](file-icons.md).

## 5. Editing

The rules of editing.md, languages.md and languages-2.md apply. This table adds group 5.

| | HTML | XML, SVG | `.env` |
|---|---|---|---|
| ⌘/ | `<!-- ` and ` -->` around the line; `// ` in the text of `<script>`; `/* */` in the text of `<style>` | `<!-- ` and ` -->` around the line | `# ` |
| Block comment | `<!-- -->` | `<!-- -->` | none |
| Quotes that pair | `"` `'` in tags; none in text | `"` `'` in tags; none in text | `"` `'` |
| `=` after an attribute name | gives `=""` with the caret between the quotes | the same | — |
| Closing tags on `>` and on `</` | yes, not for void elements | yes | — |
| ⏎ between tags | yes | yes | — |
| Matching bracket | yes; tags Later | yes; tags Later | yes |
| Indent unit if the file has none | 2 spaces | 2 spaces | the indent of the line above |

**⌘/ in `<script>` and `<style>`.** The outer tree tells that the line is the text of a `<script>` or a `<style>` element. That is enough for the marker, before group 3 (proposal). JetBrains takes the marker of the language at the caret.

**Quotes after `=`.** JetBrains adds the quotes of an attribute value on `=` [JSK3]. This is new: JSX does not do it, because a JSX value can also be `{…}`. Typing `"` over the closing quote goes over it, as over a closer.

**Closing tags.** The rules for JSX in languages-2.md, section 5, apply, with these changes:

1. A void element of HTML gets no closing tag: `area`, `base`, `br`, `col`, `embed`, `hr`, `img`, `input`, `link`, `meta`, `source`, `track`, `wbr` [HV]. XML has no void elements.
2. HTML compares tag names without case: `</DIV>` closes `<div>`. The inserted name has the letters of the opening tag. XML compares names with case.
3. A tag of HTML whose end the standard allows to leave out, such as `p`, `li`, `dt`, `dd`, `option`, `tr`, `td` and `th`, still gets a closing tag [HO]. JetBrains does the same. In the count after the caret, such a tag without an end closes at the next tag of the same name at its level, or at the end of its parent.
4. The text of `<script>`, `<style>`, comments, attribute values and CDATA never close a tag, and the count skips them.
5. `<?`, `<!` and `<!--` start no tag.
6. A change of the name in the opening tag that also changes the closing tag is Later, as for JSX. JetBrains has it for HTML, XML and JSX [JSK3].

The XML grammar is strict: a tag without its end changes the colours of most of the file (section 7). The closing tag on `>` keeps the tree whole while the person types.

**⏎ after a tag.**

- Between an opening tag and its closing tag on one line: the rule for JSX. The closing tag goes to its own line, and the caret goes one unit deeper.
- After an opening tag at the end of a line: one unit deeper. After a void element, a closing tag, a self-closing tag, `<?xml …?>`, a DOCTYPE or a comment: the same level.
- In the text of `<script>` and `<style>`: the rules of a text without a tree, until group 3.

**`.env`.** No indent: a new line keeps the indent of the line above, which is mostly none. `{` directly after `$` pairs, by the rule of templates in languages-2.md, section 5.

## 6. Large files

The budget and the behaviour above the limit are those of languages.md, section 6 [M]:

| Language | Tree per MB of text | One key, per MB of file | Limit |
|---|---|---|---|
| HTML | 4 to 17 MB | 0.06 to 0.26 ms | 15 MB |
| XML, SVG | 28 to 98 MB; 98 MB for one path | 0.25 to 3 ms outside long attributes; in an attribute, 0.22 ms for each KB of it | 2.5 MB |
| `.env` | 4 to 4.5 MB | 8.6 to 11.4 ms | 4 MB |

- The HTML Standard of WHATWG on one page, 16.1 MB and 110,993 lines, is above the limit. Its tree took 269 MB and its first parse 1.1 s; one key took 3.7 to 5.0 ms.
- Long lines are no problem for HTML. A page of 4.85 MB on one line: first parse 217 ms, tree 57 MB, one key 0.02 ms.
- **An SVG file of some MB on one line** [M]:

| File | XML grammar | HTML grammar, for comparison |
|---|---|---|
| Bootstrap Icons sprite, 1.12 MB, one line | parse 243 ms, tree 101 MB, one key 0.5 ms; 1.4 ms in its longest attribute of 4 KB | 25 ms, 5 MB |
| A sprite of 5 MB, one line | parse 1.1 s, tree 467 MB: above the limit | 57 ms, 9 MB |
| One path of 5 MB | parse 1.6 s, tree 488 MB, one key in the path 1.5 s: above the limit | 23 ms, 0 MB, one key 23 ms |
| BlankMap-World, 1.10 MB, 3,267 lines, its longest path 52 KB | parse 244 ms, tree 103 MB, a key in the path 11 ms | 15 ms, 3 MB |

- The editor asks only for the visible part of a long line, so the highlights of a screen took 0.01 to 0.34 ms in all these files.
- Under the limit, an attribute of more than about 230 KB makes the parse after each key in it longer than 50 ms. The parse runs on its own thread, and the editor shows the older colours until it ends. The longest attribute in our real files was 54 KB, 11 ms.

**Unclosed tags make the parse quadratic** [M]. The scanners of HTML and XML keep a list of open tags. They save it after each tag, up to 1 KB, and restore the rest as empty entries. So each tag costs the length of the list, and a run of unclosed tags costs the square of its length:

| Text | HTML | XML |
|---|---|---|
| 10,000 unclosed `<div>` or `<g>` | 0.4 s | 0.5 s |
| 30,000 | 3.4 s | 3.9 s |
| 100,000 | 34 s | 37 to 48 s |
| 10,000 `<a` without `>` | 0.8 s, also after each key | 12 ms |
| 30,000 `<a` without `>` | 6.8 s, also after each key | 37 ms |
| 100,000 `<a` without `>` | more than 60 s | 129 ms |
| 100,000 tags that leave the list short: `<p>`, `<br>`, `<path/>`, `</div>`, `</g>` | 85 to 181 ms | 90 to 123 ms |

Real pages do not have this. A paste of broken text can. Before group 5 the parse of `syntax` had no limit.

**A parse stops after 5 s** (decision of the lead). This applies to all languages, also those of languages.md and languages-2.md. 5 s is long, so that a computer under load does not lose the colours of a normal file. After the stop the file has no colours and shows a banner, until it opens again. So the person loses 5 s once, not on each key. The text of the banner (proposal): "Colours are off: this file took longer than 5 s to parse. Reopen it to try again."

`.env`: 100,000 lines of `A=${` parse in 216 ms and take 238 ms after each key. All other runs took less than 100 ms.

## 7. Text with errors

The rule of the older colours in languages.md, section 7, applies. We typed broken text in the middle of real files [M]:

- **HTML** is tolerant. A half tag, a stray closing tag, `<p>` without its end, `a < b` in text and a half reference changed at most 5 lines. An unclosed `<!--` changed up to 33 lines. An unclosed `<script>` or `<style>` makes the rest of the file its text, as in a browser: 57 to 40,690 lines changed, and the older colours stayed in 7 of 10 cases.
- **XML** is strict. An unclosed `<g` or `<g>` changed the colours of 38 lines above and 7,114 below, in a file of 8,232 lines. The older colours stayed in each such case. A stray `</g>`, an unclosed comment and an unclosed CDATA changed 1 line.
- **`.env`** with pnx: an unclosed quote makes the next lines a value until the next quote of the same kind. In two files it changed 15 to 429 lines. The pair of quotes of editing.md prevents it while the person types. The other broken lines changed no other line.

**Sanitizers** [M]. We compiled tree-sitter 0.27.3 and each grammar with the address and undefined-behaviour sanitizers of clang, as in languages-2.md. A program made random edits to real files and parsed them incrementally, with two seeds:

- HTML 34,800 parses, XML 0.7.0 26,400, the XML main branch 6,600 with one seed, dotenv of pnx 78,400. The sanitizers reported nothing, and no parse ran past its limit of 3 s.
- Every 25th parse we compared the incremental tree with a fresh one. They differed 0 times for HTML, 3 times for XML 0.7.0 and 56 times for pnx, in 1.8% of its checks. The grammars of group 2 differed 0 to 31 times; SCSS in 1.6% of its checks. We did not look where the trees differed.

## 8. `<script>`, `<style>`, `style=` and `onclick=`

**What the person sees until group 3** (proposal):

- The tags `<script>` and `<style>` and their attributes have their colours. The text between them has the editor colour, with no error marks.
- `style="…"` and `onclick="…"` are green, as all attribute values.
- ⌘/ in that text uses the marker of JavaScript or CSS (section 5). Matching brackets and ⏎ use the rules of a text without a tree.
- In SVG, the text of `<style>` and `<script>` has the editor colour. In CDATA it is green. VS Code shows it the same way.

**The inline code waits for group 3** (decision of the lead). The HTML files of our users have little code inside:

| Files | Code in `<script>` or `<style>` |
|---|---|
| 16 `index.html` of the Vite templates, 13 Angular templates | none |
| 3,113 pages of the Rust documentation (every 20th page of the local copy) | 7.5% of the bytes; 22 of 4,147 blocks are over 8 KB |
| An e-mail template | 67% of the bytes, in one `<style>` of 6 KB |
| The Wikipedia page "HTML" | 4%; 346 `style=` attributes |

The pages with code are mostly made by tools, and people seldom edit them. The inner trees of languages.md could colour blocks up to 8 KB, which are 99.5% of these blocks. But HTML needs two inner grammars, JavaScript and CSS, and today a language has one (languages-2.md, section 9). So this is the design of group 3, not a small step.

## Contract

- **`syntax`**: three new languages: HTML, XML (also SVG) and `.env`.
  - The files of section 4, also XML by its first characters.
  - The grammars of section 1 and our queries of section 3.
  - The table of each language: the block comment markers of HTML and XML, the line comment of `.env`, the quotes, the indent unit, and the void elements of HTML.
  - For ⌘/: whether a line is the text of `<script>` or `<style>`.
  - The limits of section 6, and the stop of each parse after 5 s, for all languages.
- **`editor`**: closing tags of HTML and XML, from the code for JSX with the changes of section 5; `=""`; ⌘/ with `<!-- -->` on each line; ⏎ between tags.
- **`app`**: no new theme keys. The banner of section 6 after a stop. The pictures of file-icons.md.
- The workspace: tree-sitter-html 0.23.2 and tree-sitter-xml 0.7.0, at opt-level 3 in the dev profile, with their license texts from their repositories; the `.env` grammar of section 1.

## Done when

Make samples in a scratch folder: an `index.html`, an SVG icon, the Bootstrap Icons sprite, and a `.env` with each line of section 3. Do not use a `.env` that has real secrets.

1. `index.html`: tag names red, attribute names orange, values green, `&amp;` cyan, comments grey and italic. The text of `<script>` has the editor colour.
2. An SVG icon: `<?xml …?>` with its colours, tag names red, `xlink:href` orange, the CDATA green.
3. `.env`: keys red, `=` cyan, `export` purple, values green, `${` and `}` purple with a red name inside. `URL=https://x.test/#top` has no comment colour.
4. Typing `<div>` in HTML gives `<div></div>` with the caret between the tags. Typing `<br>` gives nothing more. Typing `<g>` in SVG gives `<g></g>`. Typing `</` completes the nearest open tag.
5. ⏎ in `<div>|</div>` puts `</div>` on its own line. ⏎ after `<img src="a.png">` keeps the level.
6. ⌘/ on a line of HTML gives `<!-- … -->`; in `<script>`, `// `; in `<style>`, `/* … */`; in `.env`, `# `. ⌘/ again gives the line back.
7. `class=` gives `class=""` with the caret between the quotes.
8. The Bootstrap Icons sprite, 1.1 MB on one line, has its colours. Scrolling along the line does not pause.
9. An SVG of 5 MB on one line opens without colours and with the banner.
10. Type `<g` in the middle of a large SVG. The lines away from it keep their colours.
11. `.env.local`, `.env.example` and `web.env` have the `.env` colours. `.env.d.ts` has the colours of TypeScript. `.envrc` is plain text.
12. Paste 100,000 `<div>` into an HTML file. Typing does not pause. After 5 s the colours go away and the banner of section 6 shows.

## Decisions of the lead

On 2026-12-28 the lead accepted the proposals of this file, with these decisions:

1. The picture of `.svg` files is our own, as for the other logos. A changed copy of the SVG logo of W3C must stay under CC BY-SA, and we do not want that condition in our assets. The HTML5 picture (CC BY 3.0) stays, with its credit. See file-icons.md.
2. `.env` files get a small grammar of our own.
3. In `.env`, `#` starts a comment only at the start of a line or after a space or a tab.
4. Each parse stops after 5 s, in all languages. After the stop the file has no colours and shows a banner, until it opens again.
5. Tags keep the variables kind. There is no new kind.
6. The code inside `<script>`, `<style>` and attributes waits for group 3.

## Not found

- How JetBrains colours `.env` files and which names its ".env files" plugin knows. JetBrains now owns the plugin; its page lists colours, completion and Go to Declaration [JENV]. We did not open its source.
- The size of the XML tree with one token for attribute text. We did not regenerate the grammar.
- Whether the tree-sitter CLI can make our `.env` grammar without Node, from a grammar in JSON.
- The colours of VS Code for processing instructions other than `<?xml` and for declarations in a DOCTYPE.
- Real `.env` files of the owner. We used our own samples and public examples only.

## Sources

- [M] Measurements of 2026-12-28 with scratch programs outside the repository: tree-sitter 0.27.3 and the grammars of section 1 in a release build, Apple M2 Pro, 16 GB; a C program with clang sanitizers; One Dark Pro 3.20.7 colours from the VS Code grammars of HTML, XML and dotenv through vscode-textmate 9.4.1. Real files: the HTML Standard of WHATWG (one page), the Wikipedia page "HTML", an MDN reference page, the `net/http` page of pkg.go.dev, the `Vec` page of the Rust documentation, 3,113 pages of the local Rust 1.101.0 documentation, a responsive e-mail template, html5-boilerplate, 13 templates of Angular Components, create-vite 9.4.2, Material Icon Theme 5.41.0, Simple Icons 16.42.0, Bootstrap Icons 1.13.2, Font Awesome 4.7.0, six files of Wikimedia Commons (BlankMap-World, Ghostscript Tiger, Tux, the SVG logo, the Wikipedia logo, a periodic table), 40 property lists of macOS, the Maven 4.0.0 schema, spring-petclinic `pom.xml`, 10 `.env` examples of known projects and 100 `.env.example` files found on GitHub.
- Grammars: https://github.com/tree-sitter/tree-sitter-html, https://github.com/tree-sitter-grammars/tree-sitter-xml, https://github.com/pnx/tree-sitter-dotenv, https://github.com/kjanat/svg, https://github.com/tree-sitter/tree-sitter-bash, https://github.com/tree-sitter-grammars/tree-sitter-properties.
- Issues: [HI23] https://github.com/tree-sitter/tree-sitter-html/issues/23; [HI141] https://github.com/tree-sitter/tree-sitter-html/pull/141; [HI143] https://github.com/tree-sitter/tree-sitter-html/issues/143; [HI146] https://github.com/tree-sitter/tree-sitter-html/issues/146; [XI37] https://github.com/tree-sitter-grammars/tree-sitter-xml/issues/37; [XI40] https://github.com/tree-sitter-grammars/tree-sitter-xml/issues/40; [XI41] https://github.com/tree-sitter-grammars/tree-sitter-xml/issues/41.
- [DOTENV] Node dotenv 18.0.10, `lib/main.js`: https://github.com/motdotla/dotenv; Docker Compose, ".env file syntax": https://docs.docker.com/compose/how-tos/environment-variables/variable-interpolation/; python-dotenv 1.2.5, `src/dotenv/parser.py`; godotenv 1.6.0-pre.4, `parser.go`; dotenvy 0.15.7, `src/parse.rs` and `src/iter.rs`.
- [VSX] VS Code, `extensions/xml/package.json`: `.svg` is XML. [VSD] VS Code, `extensions/dotenv/package.json` and `extensions/shellscript/package.json`.
- [JSK3] JetBrains, Smart Keys: HTML/CSS: https://www.jetbrains.com/help/webstorm/settings-smart-keys-html-css.html.
- [JENV] JetBrains Marketplace, ".env files": https://plugins.jetbrains.com/plugin/9525.
- [HV] HTML Standard, void elements: https://html.spec.whatwg.org/multipage/syntax.html#void-elements. [HO] HTML Standard, optional tags: https://html.spec.whatwg.org/multipage/syntax.html#optional-tags.
