# Colours and editing for JavaScript, TypeScript, CSS, SCSS, Go and protobuf

State: done. The lead accepted the proposals on 2026-12-28. This is group 2 of "Languages and formats" in `docs/ROADMAP.md`. Done: the repair of the slow query of section 6, which group 1 had too, the part of `syntax` in the contract (the files of section 4, the grammars, the queries of section 3, the tables of section 5 and the limits of section 6), and the keys of section 5 in `editor`. The items marked Later are not done. Analysis with language servers is stage 4.

## Purpose

The users of Verstack write Rust, Go, TypeScript and React. A Go service has `.proto` files, and a web client has CSS or SCSS. Verstack gives these files the colours of One Dark Pro and the editing keys of editing.md, as it does for Rust and the formats of group 1.

This file adds only what group 2 needs. All rules that are the same are in [languages.md](languages.md), and this file refers to them.

All numbers come from a scratch program on an Apple M2 Pro with 16 GB with tree-sitter 0.27.3 in a release build, on 2026-12-28, with real files [M]. The program parsed a string, not our rope, as in languages.md.

## 1. Grammars

| Language | Crate | License | Last release | ABI | Binary | Clean build |
|---|---|---|---|---|---|---|
| JavaScript, also JSX | tree-sitter-javascript 0.25.0 | MIT | 2025-09-01, 16 months ago | 15 | +414 KB | 0.8 s |
| TypeScript and TSX | tree-sitter-typescript 0.23.2 | MIT | 2024-11-11, 2 years ago | 14 | +2,862 KB | 2.0 s |
| CSS | tree-sitter-css 0.25.0 | MIT | 2025-09-28, 15 months ago | 15 | +130 KB | 0.5 s |
| SCSS | tree-sitter-scss-modern 0.4.1 | MIT | 2026-12-17, 11 days ago | 15 | +436 KB | 0.8 s |
| Go | tree-sitter-go 0.25.0, or a fork (below) | MIT | 2025-08-29, 16 months ago | 15 | +218 KB | 0.5 s |
| protobuf | tree-sitter-proto 0.6.1 | MIT | 2026-11-17, 6 weeks ago | 15 | +86 KB | 0.5 s |

- All six load in tree-sitter 0.27.3, and each needs only tree-sitter-language 0.1. We built them in one program and parsed with each [M].
- "Binary" and "Clean build" are measured as in languages.md, section 1. Together: about 4.1 MB and 5 s. The two grammars of TypeScript are 70% of it.
- The TypeScript crate has two grammars. `.ts` files need the TypeScript grammar: there `<T>value` is a type assertion, and the TSX grammar reads it as a tag and gives an error node [M].
- The TypeScript crate has no license file. A release takes the text from its repository. Its main branch has 5 commits after 0.23.2, and none changes the grammar.
- In the dev profile the six crates get opt-level 3, as the crates of group 1 have.

**SCSS has three grammars.** We parsed all 42 files of Bootstrap 5.3.3 and 120 files of Angular Material, which use `@use` and maps [M]:

| Grammar | Bootstrap: files with errors | Angular Material: files with errors | Binary | State |
|---|---|---|---|---|
| tree-sitter-scss 1.0.0 | 34 of 42, 2,317 error nodes | 109 of 120, 2,551 error nodes | +167 KB | repository archived; ABI 14 |
| tree-sitter-scss-modern 0.4.1 | 6 of 42, 14 error nodes | 10 of 120, 45 error nodes | +436 KB | a fork of the one above, from 2026-09; 9 releases; one person |

- The old grammar fails on custom properties with interpolation, `--#{$prefix}x: …`, and on nested selectors that start with `>`. Each Bootstrap component has them.
- The fork keeps the node names of the old grammar [SM]. Its errors stay small: a comment or a trailing comma in a list of arguments, and `@error` with a mix of strings and variables.
- cortexkit-tree-sitter-scss 1.0.1 has the grammar of 1.0.0 with a fix of the build on Windows.
- Proposal: tree-sitter-scss-modern. The risk is its age and one maintainer. The grammar is MIT and small, so we can keep a copy if it stops.

**protobuf has three grammars.** We parsed `descriptor.proto` and `unittest.proto` (proto2), `unittest_features.proto` (editions), two files of googleapis (proto3) and `compute.proto` of 4.1 MB [M]:

- tree-sitter-proto 0.6.1 (of coder3101): no error in the 6 files.
- The grammar of mitchellh has no crate and ABI 13. It fails in 5 of the 6 files: at the first line of proto2 and editions files, at `extend`, and at strings that continue on the next line.
- devgen-tree-sitter-protobuf needs tree-sitter 0.21, a second copy of the library. We cannot use it.
- Proposal: tree-sitter-proto 0.6.1.

**Go: the upstream grammar has no maintainer since about 2025** [GO195]. Open issues show code of current Go that gives errors: `new(expr)` of Go 1.26 [GO201] and methods with type parameters [GO200]. A fork of one person has releases up to 0.25.2 of 2026-12-16 [GOF]. It is MIT, ABI 15, and has a Rust binding, but it is not on crates.io. We parsed small files with each new form [M]:

| Code | tree-sitter-go 0.25.0 | The fork 0.25.2 |
|---|---|---|
| `new(42)` | 1 error node | no error |
| A method with type parameters, `func (l *L[T]) Map[U any](…)` | 5 error nodes; in a longer file the next 12 lines got error nodes too | no error |
| `if ; true {` | 1 error node | no error |
| A label right before `}` | no error | no error |
| `const ( A = 1 )` on one line | 1 error node | 1 error node |
| `server.go`, `rewriteAMD64.go` | no error | no error; the same parse time, a tree 6% to 7% larger |

The fork comes as a git dependency on the full hash of a commit, because its owner can move a tag. Before the first use, an engineer compares the grammar of the fork with the upstream grammar. Go has no scanner, so `parser.c` holds only tables.

We use commit `cdcf601f23c1101bd614b7cd2077ca4801a4ff65`, the tag v0.25.2. Its history contains the commit of upstream 0.25.0. We compared the two on 2026-12-28. The Rust binding, its `build.rs` and the C headers are the same. `Cargo.toml` differs only in the version and the repository. The other differences outside the grammar are metadata of other bindings, CI and a configuration of git hooks for the repository of the fork, which a cargo build does not run. We did not check that `parser.c` is the output of `grammar.js`; the CI of the fork checks it.

**go.mod, go.sum and go.work.** The crates tree-sitter-gomod 1.0.1 and tree-sitter-go-sum 1.0.0 need tree-sitter 0.20, a second copy of the library. The grammars on GitHub also fail on current files [M]. The go.mod and go.work of Kubernetes 1.34 give errors at `godebug`. Its go.sum gives an error in line 3. Proposal: plain text in group 2 (section 4).

**Defects of the scanners.** The YAML grammar of group 1 wrote past the buffer of its saved state (languages.md, section 1). In group 2 no scanner keeps a state: the scanners of JavaScript, TypeScript, CSS and both SCSS grammars save 0 bytes, and Go and protobuf have no scanner [M]. So that class of defect cannot occur. The only fixed buffer, 4 bytes in the scanner of tree-sitter-scss-modern, gets at most 4 bytes.

We also compiled tree-sitter 0.27.3 and each grammar with the address and undefined-behaviour sanitizers of clang. A program made random edits to real files and parsed them incrementally, with two seeds per grammar [M]:

- 227,300 parses of the six grammars, the old SCSS grammar, JSDoc and regular expressions. The sanitizers reported nothing. No parse ran past its time limit.
- After every 25th edit the program compared the tree with a fresh parse of the same text. 61 times the two trees differed, most often in SCSS (31) and JavaScript (10). tree-sitter can recover from an error in other ways after an edit than in a fresh parse. So the colours near an error can differ from those after the file opens again. We did not check each case.

**Known defects** (open issues):

- JavaScript: a bare `&` in JSX text or in some attribute strings gives an error node [JS366]. We saw it in 2 of 150 fixture files of React [M]. A fix waits in [JS388].
- TypeScript: [TS323] reports an endless loop of the TSX grammar. With tree-sitter 0.27.3 the same input gives an error node in 3 ms [M].
- CSS: escapes in an attribute selector [CSS101] and keyframe selectors with a fraction, `24.99%` [CSS102], give error nodes. A string that misses its end runs to the next `"`, also over lines (section 7).

## 2. Queries

We write our own query for each language, for the reasons of languages.md, section 2 (proposal). Two more reasons:

- The query of the TypeScript crate holds only the TypeScript part: it must run together with the query of JavaScript.
- The crate queries give other colours than One Dark Pro. The CSS query gives class names and ids one colour and units the type colour; the Go query gives the built-in types the colour of other types.

The queries of TypeScript and TSX are the query of JavaScript plus a part of their own. The test of languages.md compiles each against its grammar.

## 3. Colours

The values are those of One Dark Pro 3.20.7 with the grammars of VS Code for these languages [ODP] [VSG] [P3]. A kind is chosen by its colour in One Dark Pro, as for the JSON literals of group 1. So no new kind is necessary (proposal). The column "Kind" uses the names of languages.md, section 3. "Different" marks a proposal that differs from One Dark Pro, with the reason.

**JavaScript, TypeScript, JSX and TSX**

| What | Kind | Colour |
|---|---|---|
| Keywords, also `=>`, `?` of an optional member, and TypeScript words such as `interface`, `type`, `keyof`, `readonly`, `as`, `satisfies` | keywords | `#c678dd` |
| `${` and `}` in a template, `{` and `}` around code in JSX | keywords | `#c678dd` |
| Names of functions and methods, in declarations and calls; a `const` whose value is a function; the name after `new`; a decorator | function names | `#61afef` |
| Classes, interfaces, type aliases, enums, namespaces, built-in types such as `string`, `number`, `void`, `never` | types | `#e5c07b` |
| Type parameters | type parameters | `#e5c07b` |
| A JSX tag with a capital letter: `Button`, `Menu.Item` | types | `#e5c07b` |
| `this`, `super`, and the object before a `.`: `console` in `console.log`, `item` in `item.name` | receivers, theme key `variable.special` | `#e5c07b` |
| A JSX tag in lower case, `div`, and an entity, `&amp;` | variables | `#e06c75` |
| JSX attribute names | attributes | `#d19a66`; different: One Dark Pro adds italics |
| Properties, object keys, private names `#x` | fields | `#e06c75` |
| Variables and parameters | variables, parameters | `#e06c75`; One Dark Pro adds italics to parameters, and Verstack has none in Rust either |
| Enum members | enum variants | `#56b6c2`, the semantic colour of One Dark Pro for enum members |
| Numbers, also `10n`; `true`, `false`, `null`, `undefined` | numbers, booleans | `#d19a66` |
| Names in capitals, `MAX_SIZE` | constants | `#d19a66`; different: One Dark Pro gives `#e5c07b`, but its semantic colour for constants and the Rust constants of Verstack are `#d19a66` |
| Strings and templates with their quotes and backticks | strings | `#98c379` |
| Escapes | escapes | `#56b6c2` |
| A regular expression with its slashes | variables | `#e06c75` |
| The flags of a regular expression, `gi` | keywords | `#c678dd` |
| Operators: `=`, `+`, `===`, `&&`, `??`, `!` | operators | `#56b6c2` |
| Brackets, `,`, `;`, `.`, `?.`, `...`, `:`, and `<`, `>`, `</`, `/>` of JSX | punctuation | `#abb2bf` |
| Comments, also a first line `#!` | comments | `#7f848e` italic |
| `/** */` comments | comments: the grammar has one node for all comments | as comments |
| JSX text | none: editor text | `#abb2bf` |

- Code inside `${ }` and inside JSX `{ }` has its own colours. The rule "inner wins" of `syntax` does this today: only comments and lifetimes are one piece.
- In One Dark Pro, JSDoc tags such as `@param` are purple, and the types in `{ }` are yellow. A comment is one piece in `syntax`, so the tags stay grey. Later: an inner grammar for JSDoc (tree-sitter-jsdoc, +26 KB). The same for the parts of a regular expression (tree-sitter-regex, +22 KB): One Dark Pro colours quantifiers such as `+` and `*` orange.
- One Dark Pro shows the name of a `const` variable yellow when the language server marks it. That needs analysis: stage 4.

**CSS and SCSS**

| What | Kind | Colour |
|---|---|---|
| Tag selectors `div`, also `*` and `&` | variables | `#e06c75` |
| Class selectors with the dot; SCSS placeholders `%name`; the names in `[type="x"]` | attributes | `#d19a66` |
| Id selectors with `#` | function names | `#61afef` |
| Pseudo-classes and pseudo-elements with their colons, `:hover`, `::before` | enum variants | `#56b6c2` |
| Property names | none: editor text | `#abb2bf` |
| Custom properties `--x`; SCSS variables `$x`, module names `math.`, `#{` and `}` | variables | `#e06c75` |
| Value words such as `block` and `solid`, colour names, hex colours `#fff` | constants | `#d19a66` |
| Numbers | numbers | `#d19a66` |
| Units: `px`, `%`, `rem`, `s` | variables | `#e06c75` |
| Functions: `calc`, `var`, `rgb`, `url`; SCSS functions and mixins | function names | `#61afef`; different: One Dark Pro gives CSS functions and SCSS functions `#56b6c2` by its rule for library functions, and the library functions of JavaScript `#61afef` |
| At-rules with their `@`; `!important`, `!default`, `!global`; the SCSS words `as`, `with`, `from`, `through`, `to`, `in` | keywords | `#c678dd` |
| `and`, `not`, `only` of media queries; `+`, `-`, `*`, `/` in values | operators | `#56b6c2` |
| Keyframe names | variables | `#e06c75`; different: One Dark Pro adds italics |
| Strings, escapes | strings, escapes | `#98c379`, `#56b6c2` |
| Comments, also SCSS `//` | comments | `#7f848e` italic |
| Brackets, `,`, `;`, `:`, combinators `>`, `+`, `~` | punctuation | `#abb2bf` |

- The SCSS grammar has one token for a function with its module, `math.div`, so the module name has the colour of the function.

**Go**

| What | Kind | Colour |
|---|---|---|
| Keywords | keywords | `#c678dd` |
| Built-in types: `int`, `string`, `error`, `any`, `byte` | keywords | `#c678dd` |
| `*` and `&` of pointers | keywords | `#c678dd` |
| Type names; the name in `package x` | types, modules | `#e5c07b` |
| Type parameters | type parameters | `#e5c07b` |
| Names of functions and methods; built-in functions such as `len`, `make`, `append` | function names | `#61afef` |
| The package before a `.`, `fmt` in `fmt.Println`; import names | variables | `#e06c75` |
| Variables, parameters, fields | variables, parameters, fields | `#e06c75` |
| Names in a `const` declaration | constants | `#d19a66`; different: One Dark Pro gives `#e5c07b`, see constants in JavaScript |
| `iota`, `nil`, `true`, `false`, numbers | constants, booleans, numbers | `#d19a66` |
| Strings, raw strings, runes, struct tags | strings | `#98c379` |
| Escapes | escapes | `#56b6c2` |
| Operators, also `=` and `:=` | operators | `#56b6c2`; different: One Dark Pro gives `=` and `:=` `#e5c07b` only in Go |
| Comments, also `//go:build` | comments | `#7f848e` italic |
| Brackets, `,`, `;`, `.`, `:` | punctuation | `#abb2bf` |

- A struct tag is one string, also in One Dark Pro. Colours for its keys are Later.
- One Dark Pro colours format verbs such as `%s` orange. The grammar has no node for them [GO182]: Later.

**protobuf**

| What | Kind | Colour |
|---|---|---|
| Keywords: `syntax`, `edition`, `package`, `import`, `option`, `message`, `enum`, `service`, `rpc`, `returns`, `stream`, `oneof`, `map`, `reserved`, `extend`, `optional`, `repeated` and the others | keywords | `#c678dd` |
| Scalar types: `int32`, `string`, `bytes`, `bool` | keywords | `#c678dd` |
| The name after `package` | modules | `#e5c07b`; different: the grammar gives it the colour of strings |
| Names of messages, enums and services, also as the type of a field | types | `#e5c07b`; different: the VS Code grammar cannot tell a message type from a scalar type, so it gives both `#c678dd` |
| Names of `rpc` methods | function names | `#61afef` |
| Field names | fields | `#e06c75` |
| Enum values | enum variants | `#56b6c2`; different: the grammar gives `#e06c75`, and we use the colour of enum members in JavaScript |
| Field numbers, `true`, `false`; a name as an option value, `NO_SIDE_EFFECTS` | numbers, booleans, constants | `#d19a66` |
| Strings | strings | `#98c379` |
| `=` | operators | `#56b6c2` |
| Option names, also `(my.option)` | none: editor text | `#abb2bf` |
| Comments | comments | `#7f848e` italic |
| Brackets, `;`, `,`, `.`, `<`, `>` | punctuation | `#abb2bf` |

- One kind takes several roles: "variables" colours JSX tags, units and regular expressions. A theme that changes `variable` changes them all. Verstack has one theme, One Dark Pro, so this is acceptable. A kind for tags can come with HTML in group 3.

## 4. Which files

| Language | Extensions | Other rules |
|---|---|---|
| JavaScript | `.js`, `.mjs`, `.cjs`, `.jsx` | A file without an extension whose first line starts with `#!` and has the word `node` (proposal) |
| TypeScript | `.ts`, `.mts`, `.cts`, so also `.d.ts` | A file without an extension whose first line starts with `#!` and has `deno`, `bun` or `ts-node` (proposal) |
| TSX | `.tsx` | |
| CSS | `.css` | |
| SCSS | `.scss` | |
| Go | `.go` | |
| protobuf | `.proto` | |

- `.mjs` and `.cjs` are JavaScript modules, and `.mts` and `.cts` are TypeScript modules. They get colours. The lists follow VS Code [VSP], without its rare `.es6`, `.pac` and `jakefile`.
- JSX in a `.js` file has its colours too: the JavaScript grammar accepts JSX in each file. 117 of 150 `.js` files in the fixtures of the React repository contain JSX [M].
- Plain text, as now: `go.mod`, `go.sum`, `go.work`, `go.work.sum` (section 1); `.sass`, which has another syntax; `.less`; protobuf text files `.textproto`, `.txtpb`, `.pbtxt`; `.vue`, `.svelte`, `.astro`, `.mdx`.
- `tsconfig.json`, `jsconfig.json` and `.babelrc` are JSON with Comments, by languages.md, section 4.
- The first line is read only for a file without an extension, as the first character is read for `.prettierrc` in languages.md.

## 5. Editing

The rules of editing.md and of languages.md, section 5, apply. This table adds the languages of group 2.

| | JavaScript, TypeScript | In JSX | CSS | SCSS | Go | protobuf |
|---|---|---|---|---|---|---|
| ⌘/ | `// ` | `{/* */}` around the line | `/* */` around the line | `// ` | `// ` | `// ` |
| Block comment | `/* */` | `{/* */}` | `/* */` | `/* */` | `/* */` | `/* */` |
| Quotes that pair | `"` `'` `` ` `` | `"` `'` in attributes; none in text | `"` `'` | `"` `'` | `"` `'` `` ` `` | `"` `'` |
| Surround a selection, besides brackets | `"` `'` `` ` `` | `"` `'` | `"` `'` | `"` `'` | `"` `'` `` ` `` | `"` `'` |
| Matching bracket | yes | yes; tags Later | yes | yes | yes | yes |
| Indent unit if the file has none | 2 spaces | 2 spaces | 2 spaces | 2 spaces | a tab, always | 2 spaces |

**⌘/ in JSX.** A line that is a child of a JSX element gets `{/* ` and ` */}` around its text: JSX does not allow `//` there. All other lines get `// `. These are lines between the attributes of a tag, lines outside JSX, and the line of the outermost tag, which is not a child [W41722]. JetBrains comments JSX children this way since a fix [W21653]. ⌘/ again removes the markers.

**⌘/ in CSS.** CSS has no line comment, so each line gets `/* ` and ` */` (proposal). This changes editing.md, section 2, where a language without a line comment does nothing. JSON stays as it is.

**Quotes.** The backtick pairs by the rule of `"` in editing.md, section 4: outside strings and comments, with the rule for the next character. In Go it also starts a raw string. Inside a template string, `{` directly after `$` pairs, except when the next character belongs to a word: a letter, a digit, `_` or `$` (decision of the lead, 2026-12-28). Thus `` `${|}` `` and `` `${|}/path` `` get the pair, and `` `${|name` `` gets none. The rule for brackets would give no pair before the closing backtick. `'` pairs in all these languages by the rule of `"`, not by the rule for Rust lifetimes. In JSX text no quote pairs, because there a quote is only text: `Don't`. `<` never pairs, because it is also a comparison and starts type arguments.

**Closing a JSX tag by itself** (in JavaScript and TSX files, not in `.ts`). JetBrains documents a closing tag after the completion of a tag and on `</` [JSK]. The steps are a proposal:

1. Typing `>` that ends an opening tag, `<div className="a">`, inserts `</div>` after the caret. `<>` gets `</>`; `>` must come right after `<` there. The closing tag is in the undo step of the typing.
2. Typing `</` inserts the name of the nearest open tag and `>`. A person who types that name and `>` goes over them, as over a closer of section 4. If only whitespace is before `<` on its line, the line gets the whitespace of the line of the open tag, as a typed `}` does. If a name follows the caret, as in `<|div>`, nothing is inserted: the person makes a closing tag of that tag (proposal).
3. Nothing happens after a self-closing tag `/>`, and nothing when `<` follows a name or `)`: `a < b`, `foo<T>()`, `Array<Foo>`. The last tree decides whether the place is JSX. If it does not show the tag for sure, nothing happens: a closing tag at a wrong place costs more than a missing one. For `</`, an open tag that has its closing tag already, and a tag in an error region of more than 256 nodes, count as not sure.
   For `>`, the tree reads the tag before the caret. After the caret the tree has an error, so a count in the text decides whether the tag is new (decision of the lead, 2026-12-28):
   - `>` in a tag that goes on, as `<div| id="a">`, inserts nothing.
   - After the caret, the tags count up to the end of the JSX. An open tag adds a level, and a self-closing tag adds none. A closing tag at level 0 closes the tag, if the tag is old, or one of its open ancestors. Strings, comments and the code in `{…}` do not count. A `}` or a `>` outside a tag ends the JSX, as `=>` or the end of a function does.
   - If the first of these closing tags has another name, the tag is new. Else the tag is old if these closing tags are more than its open ancestors. So `<div>` in `<div>` works in both directions.
   - The open ancestors are the open tags before the caret without a closing tag before it. A closing tag closes the open tag of its name, so an open `<li>` in a closed `<ul>` is no ancestor. The count stops at the first code before the tag.
   - Thus a new tag gets its closing tag before another child, as `<b id="x"|` before `<p>`, and before the closing tag of its parent. An old tag whose `>` the person types again gets nothing. An unclosed tag in another component changes nothing.
   - Limits: 64 KiB of text after the caret, and 1000 nodes before it in one parent, about 500 elements. A `<` in code can start no element, as in `a < b`; then the count reads the text after it again as code. It reads at most 256 KiB again, so broken elements in each other cannot take exponential time. The count also stops at once if an element runs to the end of the text, because the code around it cannot end either. Over a limit, nothing happens.
   - A known limit: an unclosed tag in a JSX value above, as `const b = <main><p>;`, with no `}` or `=>` after it, makes the code after it the text of that tag by the JSX grammar. The count then takes that tag as an ancestor.
4. A change of the name in the opening tag that also changes the closing tag is Later.

**⏎ after a tag.**

- Between an opening tag and its closing tag on one line, `<div>|</div>`, the rule of editing.md for `{|}` applies. The closing tag goes to its own line with the indent of the opening line. The caret goes to an empty line one unit deeper.
- After an opening tag at the end of a line: one unit deeper. After a closing tag or a self-closing tag: the same level.

**⏎ in a block comment** (all languages of group 2):

- After `/**` at the end of a line: a new line ` * ` and, below it, ` */`, if the comment has no end yet. After `/*` the same with ` * ` too. JetBrains closes a block comment on ⏎ by default [ISK]. A comment has no end of its own if the tree has no comment there, or if the comment ends with the `*/` of a later comment. The new lines are one undo step with the ⏎. Rust keeps the rule of editing.md.
- On a line of the comment that starts with `*`: the new line gets ` * ` at the same column.
- JetBrains also fills a JSDoc comment with `@param` lines for each parameter [JDOC]. The tree gives the names of the parameters, so this is possible, but it is Later.

**⏎ after `case` and `default`.** In JavaScript, TypeScript and Go, a line that ends with the `:` of `case x:` or `default:` gives one unit deeper. Go puts `case` at the level of `switch`, as gofmt does. All lines of the clause get this level: after `break;` or `return x;` the line keeps it. The nearest place wins: a bracket inside the clause gives its own level, and the same is true for the children of a JSX element inside a bracket.

**⏎ in code** (proposal of the engineer, 2026-12-28). The opener rules of editing.md, section 5, without the continuation steps 5 and 6, as in JSON and TOML (languages.md, section 5). A line of JavaScript or TypeScript often ends without `;`, and a line of Go always does, so step 6 would add a unit after most lines. Outside brackets a line keeps the indent of the line above. The rules for tags, block comments and `case` above come with the keys in `editor`.

**The indent unit.** The rule of languages.md, section 5, item 4, with two changes (proposal):

1. Go always uses a tab: gofmt indents with tabs. GoLand uses a tab for Go by default [GCS], and VS Code too [VSP].
2. In the other languages the unit can be a tab: if most indented lines of the sample start with a tab, the unit is a tab. Today the unit is only spaces.

A tab is 4 columns wide, as in stage 1 and as the default of GoLand [GCS]. Else the unit is 2 spaces, the default of Prettier [PRT] and of the protobuf style guide [PSG].

## 6. Large files

The budget and the behaviour above the limit are those of languages.md, section 6 (proposal there). The measured costs give these limits [M]:

| Language | Tree per MB of text | One key, per MB of file | Limit |
|---|---|---|---|
| JavaScript | 12 to 22 MB; 69 MB in minified code | 0.02 to 9 ms | 3.5 MB |
| TypeScript, TSX | 10 to 19 MB | 0.1 to 1.0 ms | 12 MB |
| CSS | 17 to 20 MB | 1.4 to 2.3 ms | 12 MB |
| SCSS | 14 MB | 1.8 to 2.5 ms | 12 MB |
| Go | 17 MB; 37 MB in generated code | 0.1 to 2.4 ms | 7 MB |
| protobuf | 4 MB | 0.25 to 0.8 ms | 20 MB |

- **Minified JavaScript** has short names, so it has about three times more nodes per byte. `react-dom.production.min.js` of 0.13 MB made a tree of 69 times its size, and 40 copies of it, 5.3 MB, a tree of 365 MB. The limit of 3.5 MB keeps its tree under the budget. Normal code of 3.5 MB makes a tree of about 80 MB. An option is a limit of 10 MB for files without long lines; we propose the simple rule. JetBrains turns off its code assistance above 2,500 KiB anyway [RRP].
- `typescript.js` of 9.1 MB is above the limit and opens as plain text. `checker.ts` of 3.1 MB, the largest file of the TypeScript compiler, has its colours.
- A minified CSS of 4.7 MB in 120 lines costs as much as normal CSS. Long lines are no problem, as in languages.md.

**Long tokens and deep nesting** [M]:

- A string, comment, regular expression or `url(…)` of 5 MB parses in 18 to 52 ms to a tree of a few nodes.
- A template of 5 MB with one million `${b}` makes a tree of 582 MB. The limit of JavaScript stops it.
- The limit counts bytes, not nodes. Generated JavaScript under the limit can still pass the budget. One million lines `a;` (3 MB) made a tree of 480 MB in 1.1 s. A `` ` `` without its end before one million short lines (2 MB) made a tree of 560 MB in 1.2 s. Real files gave at most 69 times their size.
- 100,000 times an unclosed `{`, `(`, `<a>`, `a?b:`, `a{` or `message A {` parse in 14 to 220 ms. No grammar crashed.

**A run of unclosed brackets made a slow query, also in group 1.** tree-sitter puts N unclosed `(`, `[` or `{` in one error node with N children. Then one screen of highlights took about 80 ms for N = 10,000, 0.7 s for 30,000 and 7.5 s for 100,000. It was the same in JavaScript, TypeScript, CSS, SCSS, Go, JSON and Rust [M]. 100,000 times `` `${ ``, and in Go 100,000 times `[]`, took 30 s. Real files did not have this, but a paste of broken text can.

The cause is in tree-sitter 0.27.3 [M]. The children of such an error node are one array, not a balanced tree of hidden nodes. A query visits each child of a node that it enters, also outside its range. For each child, `ts_tree_cursor_current_status` reads the later children up to one with a name, and brackets have no name. Thus the time grows as the square of N. tree-sitter calls the progress function after about 500 children, and for N = 100,000 the first call came after 75 ms. A stop by time cannot stop the query earlier.

What `syntax` does (done). An error node with more than 256 children is *wide*. No query goes through a wide node: the queries of a screen start at its children in the range. A node above a wide node has its colour only outside of it. The other walks through a wide node go forward, because a step back to a child on another line also reads all children before it. Each walk to the child at an offset still reads the children before it, about 12 ns for each. With these rules no frame repeats a stopped query, and no line loses its colour. If the limit of work stops a query in another tree, the rest of the range has no colours, and each frame does the same work again.

Measured in Verstack code in a release build, 100,000 times `    (` on lines of their own, the caret at the end:

| Operation | Before | After |
|---|---|---|
| Highlights of 60 lines | 7.6 s | 1.2 ms |
| The pair of the bracket at the caret, in each frame | 0.9 ms | 0.9 ms |
| ⏎: the context and the indent | 8.3 ms | 6.7 ms |
| ⏎ after 500 line comments | 328 ms | 9.7 ms |
| Extend Selection | 31 s | 3.7 ms |
| The parse after one key, on the thread of the parser | 18 ms | 17 ms |

- 100,000 times `[1,` gives 300,000 children, and the costs are about three times larger: highlights 3.5 ms, ⏎ 13 ms.
- The parse after one key takes 15 to 60 ms in these texts, because tree-sitter makes the error node of N children again. This does not stop the UI thread: the editor shows the older colours until the parse ends.
- 100,000 lines of `` `${ `` in JavaScript: highlights 2.3 ms, ⏎ 9.0 ms, Extend Selection 7.2 ms, the parse after one key 42 ms. 100,000 lines of `[]` in Go: 2.3 ms, 14 ms, 7.3 ms and 46 ms.
- The same runs on one line: the highlights of the whole line of 300 KB take 38 to 51 ms, because it has 100,000 pieces. A screen of a normal long line costs much less (languages.md, section 6).
- 100,000 lines of `x[]` in Go: the parse after one key takes 300 ms on the thread of the parser. The other costs are under 15 ms.

## 7. Text with errors

We changed a real file in the middle, parsed it incrementally, and counted the lines below whose colours changed [M]. The column "Rule" tells whether the rule of languages.md, section 7, keeps the older colours of these lines.

| Language | The edit | Lines below with other colours | Rule |
|---|---|---|---|
| JavaScript, TypeScript | `"`, `[`, `(` or a regular expression without its end; `if (` | 0 to 1 | |
| JavaScript, TypeScript | `{` without its end | 0 in lodash; 33 of the 2,146 lines below in `scanner.ts`, up to 413 lines away | yes in lodash, no in `scanner.ts` |
| JavaScript, TypeScript | `/*` or `/**` without its end | up to the next `*/`: 2 in lodash, 53 in `scanner.ts` | yes in lodash, no in `scanner.ts` |
| JavaScript, TypeScript | `` ` `` without its end | up to the next backtick: 1,075 to 8,428 lines | yes |
| JSX, TSX | `<div` without `>`; `<` in text; `{` or `{/*` in text; `"` in an attribute | 1 to 4 | |
| JSX, TSX | an opening tag `<div>` without its closing tag | 38, up to 165 lines away | yes |
| CSS, SCSS | `.x {` without `}`; `(` without `)`; a property without `;`; half a property or selector; SCSS `#{` and `@if $a {` | 0 to 10 | only for SCSS `{`, `#{` and `@if` |
| CSS, SCSS | `/*` without `*/` | up to the next `*/` | no |
| CSS | `"` without its end | up to the next `"`: 658 lines | no |
| Go | `"`, `'`, `(`, `/*` without their end; `x.`; `if a {` or `func() {` without `}` | 0 to 3, up to 59 lines away | |
| Go | `` ` `` without its end | all to the end: one raw string | yes |
| protobuf | `message X {` without `}`; `"` without its end; a field without `;`; half a field | 0 to 1 | |
| protobuf | `/*` without `*/` | up to the next `*/` | no |

- The rule needs no change for group 2. It keeps the colours below an open template, an open raw string of Go and an open JSX tag.
- Known limit: a CSS string without its end takes the lines up to the next `"`. CSS ends such a string at the line end, but the grammar does not. The grammar also gives no error at the edit, so the rule does not act.
- A comment without its end changes the lines up to the next `*/`. That is the meaning of the code, as in languages.md.

## 8. Numbers

"One key" is a letter typed at the end of a name in the middle, five times. The table gives the lowest and the highest time [M].

| File | Size, lines | First parse | Tree | One key |
|---|---|---|---|---|
| lodash.js | 0.54 MB, 17,210 | 32 ms | 6.5 MB | 3.1–4.7 ms |
| react-dom.development.js | 1.1 MB, 29,925 | 46 ms | 17 MB | 1.1–1.6 ms |
| typescript.js | 9.1 MB, 200,277 | 506 ms | 204 MB | 7.8–12 ms |
| react-dom.production.min.js 40 times | 5.3 MB, 10,720 | 836 ms | 365 MB | 0.08–0.13 ms |
| utilities.ts | 0.51 MB, 12,367 | 25 ms | 9.9 MB | 0.32–0.36 ms |
| checker.ts | 3.1 MB, 53,777 | 146 ms | 55 MB | 0.68–0.95 ms |
| lib.dom.d.ts | 1.9 MB, 39,430 | 48 ms | 19 MB | 0.67–0.80 ms |
| checker.ts 3 times | 9.4 MB, 161,331 | 430 ms | 165 MB | 0.72–1.05 ms |
| sidebar.tsx 100 times | 2.2 MB, 72,700 | 110 ms | 38 MB | 1.9–2.3 ms |
| bootstrap.css 20 times | 5.6 MB, 241,140 | 334 ms | 96 MB | 9.1–10.3 ms |
| bootstrap.min.css 20 times | 4.7 MB, 120 | 276 ms | 93 MB | 8.5–10.5 ms |
| Bootstrap SCSS 20 times | 5.0 MB, 152,420 | 234 ms | 69 MB | 10–12 ms |
| server.go | 0.13 MB, 4,103 | 7 ms | 2.2 MB | 0.24–0.31 ms |
| rewriteAMD64.go 10 times | 7.3 MB, 318,410 | 791 ms | 272 MB | 1.0–1.5 ms |
| compute.proto | 4.1 MB, 99,486 | 67 ms | 15 MB | 0.97–1.1 ms |

- The highlights of one screen took 0.04 to 0.28 ms with the crate queries. Minified JavaScript has more pieces per screen and took 0.85 to 1.0 ms. The runs of unclosed brackets of section 6 are the exception.
- A query compiles once per language: 6 ms for JavaScript, 13 ms for TypeScript, 15 ms for TSX, about 1 ms or less for the others.

## 9. Stage 4: one language inside another

styled-components and Emotion put CSS in a template string, and Vue puts HTML, TypeScript and CSS in one file. Both are group 3 of `docs/ROADMAP.md`.

**The inner trees of today cannot colour CSS in a template string without a new design** [M]:

1. A language names node kinds, and all nodes of such a kind get one inner grammar. A template has one node kind for all tags, so each template would become CSS. The choice must depend on the tag: `styled.div`, `styled(Button)`, `css`, `keyframes`, `createGlobalStyle`.
2. A language has one inner grammar. JavaScript would need CSS, and later GraphQL and HTML.
3. The inner text is the node without its named children. In the JavaScript grammar the text of a template is in named children, so the inner text would be only the backticks and spaces. A template needs the reverse: only its text parts, with spaces in place of each `${…}`.

What already fits: the CSS grammar accepts declarations without a selector and the nesting `&`, which styled-components use. A space in place of `${p => p.pad}` in `padding: ${…}px;` gives a small error, a missing value, and the rest parses [M]. `${Button} &` in a selector gives an error node.

Vue needs an HTML grammar, and the inner language comes from the `lang` attribute of a block.

## Contract

- **`syntax`**: seven new languages: JavaScript, TypeScript, TSX, CSS, SCSS, Go and protobuf.
  - The files of section 4, also by the first line of a file without an extension.
  - The grammars of section 1 and our queries.
  - The table of each language: an optional line comment marker, the block comment markers, the JSX comment and where it applies, the quotes with the backtick, and the indent unit, which can be a tab.
  - The nodes of strings that have code inside them: `${…}` is code.
  - The limits of section 6, and a stop by time in the highlight query.
- **`editor`**: ⌘/ with block markers, in CSS and in JSX; closing JSX tags; ⏎ between tags, in block comments and after `case`; a tab as the indent unit.
- **`app`**: no new theme keys. The banner of languages.md, section 6, with the limits of section 6.
- The workspace: the six crates, at opt-level 3 in the dev profile; the license text of the TypeScript crate from its repository.

## Done when

1. A `.tsx` component: keywords purple, components yellow, `div` red, attribute names orange, strings green, `{` and `}` around code purple, function names blue.
2. A template `` `a ${b + 1}` ``: green text, purple `${` and `}`, and `b + 1` in code colours.
3. ⌘/ on a child line in JSX gives `{/* … */}`; on an attribute line inside a tag, `// `; on a line of CSS, `/* … */`. ⌘/ again gives the line back.
4. Typing `<div>` in JSX gives `<div></div>` with the caret between the tags; ⏎ there puts `</div>` on its own line. Typing `</` completes the tag. In a `.ts` file, `foo<T>()` gets no closing tag.
5. `/**` and ⏎ above a function give ` * ` and ` */`. ⏎ on a line ` * text` gives ` * `.
6. In a Go file, ⏎ inside a block indents with a tab. `` ` `` gives a pair.
7. `_buttons.scss` of Bootstrap 5.3: variables red, mixin names blue, `@include` purple, no wide area without colours.
8. `descriptor.proto`: message names yellow, field names red, field numbers orange, keywords purple.
9. `typescript.js` (9 MB) opens without colours and with the banner; scrolling and typing show no pause. `checker.ts` (3 MB) has its colours in 1 s.
10. Type `` ` `` in the middle of a TypeScript file: the lines below keep their colours. Close the template: nothing jumps.
11. `go.mod` opens as plain text. A file without an extension that starts with `#!/usr/bin/env node` has the colours of JavaScript.
12. Paste 30,000 `(` into a JavaScript file: Verstack does not pause for longer than the stop of section 6.

## Decisions

Of the lead: group 2 is JavaScript, TypeScript, React, CSS, SCSS, Go and protobuf; colours and editing only; analysis is stage 4.

Proposals of this file, all accepted by the lead:

1. The six crates of section 1: tree-sitter-scss-modern for SCSS, at an exact version, because it is new and has one maintainer, and tree-sitter-proto for protobuf.
2. Go: the fork 0.25.2 as a git dependency on a commit hash, because 0.25.0 gives errors on current Go and has no maintainer. If the fork stops, tree-sitter-go 0.25.0 from crates.io is the way back.
3. Our own queries; TypeScript and TSX build on the JavaScript query.
4. No new kind: each colour of One Dark Pro comes from a kind that exists. The small differences are marked "different" in section 3.
5. `go.mod`, `go.sum` and `go.work` stay plain text.
6. ⌘/ wraps lines in `/* */` in CSS and in `{/* */}` in JSX children.
7. Closing JSX tags on `>` and `</`; ⏎ between tags and in block comments.
8. Go indents with a tab; the indent unit of other files can be a tab.
9. The limits of section 6; a stop by time in the highlight query.
10. CSS in templates and Vue wait for a new design of inner trees in group 3.

## Not found

- Whether JetBrains closes a JSX tag on `>` or only after completion: its help names closing on completion and on `</` [JSK]. We propose both.
- The default indent of WebStorm for JavaScript and CSS: its help names the settings but not the values.
- What JetBrains does on ⌘/ in CSS: not checked.
- We did not measure with our rope, in a dev build, or in Verstack itself. The deep nesting and the long tokens are generated text, not real files.
- Colours of Go and protobuf with a language server: we used the VS Code grammars only. For protobuf we used the grammar of the VS Code extension vscode-proto3 [P3].

## Sources

- [M] Measurements of 2026-12-28 with scratch programs outside the repository: tree-sitter 0.27.3 and the crates of section 1, release build, Apple M2 Pro, 16 GB; a C program with clang sanitizers; One Dark Pro colours from the VS Code grammars through vscode-textmate 9.4.1. Real files: lodash 4.17.21, react-dom 18.3.1, TypeScript 5.9.3 (`typescript.js`, `lib.dom.d.ts`, `checker.ts`, `scanner.ts`, `utilities.ts`), components of shadcn/ui, fixtures of the React repository, Bootstrap 5.3.3 (CSS and SCSS), Angular Material SCSS, Go 1.25.0 (`net/http/server.go`, `cmd/compile/internal/ssa/rewriteAMD64.go`), protobuf 31.1 and googleapis, Kubernetes 1.34 (`go.mod`, `go.sum`, `go.work`). Memory and sizes are measured as in languages.md.
- crates.io pages of tree-sitter-javascript, tree-sitter-typescript, tree-sitter-css, tree-sitter-scss, tree-sitter-scss-modern, cortexkit-tree-sitter-scss, tree-sitter-go, tree-sitter-proto, devgen-tree-sitter-protobuf, tree-sitter-gomod, tree-sitter-go-sum, tree-sitter-jsdoc and tree-sitter-regex, read on 2026-12-28; the sources of these crates: `src/parser.c` (ABI), `src/scanner.c`, `Cargo.toml`, `queries/highlights.scm`.
- [SM] https://github.com/alfpricot/tree-sitter-scss-modern, `README.md`. The archived grammar: https://github.com/tree-sitter-grammars/tree-sitter-scss
- The grammars without a crate: https://github.com/mitchellh/tree-sitter-proto, https://github.com/camdencheek/tree-sitter-go-mod, https://github.com/tree-sitter-grammars/tree-sitter-go-sum, https://github.com/omertuc/tree-sitter-go-work
- [GO195] https://github.com/tree-sitter/tree-sitter-go/issues/195 [GO200] …/issues/200 [GO201] …/issues/201 [GO182] …/issues/182
- [GOF] https://github.com/stefanvanburen/tree-sitter-go, tag v0.25.2
- [JS366] https://github.com/tree-sitter/tree-sitter-javascript/issues/366 [JS388] …/pull/388
- [TS323] https://github.com/tree-sitter/tree-sitter-typescript/issues/323
- [CSS101] https://github.com/tree-sitter/tree-sitter-css/issues/101 [CSS102] …/issues/102
- [ODP] One Dark Pro 3.20.7, `themes/OneDark-Pro.json`, also its semantic token colours: https://github.com/Binaryify/OneDark-Pro
- [VSG] VS Code grammars of JavaScript, JavaScript React, TypeScript, TypeScript React, JSDoc, CSS, SCSS and Go: https://github.com/microsoft/vscode/tree/main/extensions, folder `syntaxes` of each.
- [VSP] VS Code `extensions/javascript`, `typescript-basics`, `css`, `scss` and `go`: `package.json` and `language-configuration.json`.
- [P3] The proto3 grammar of the extension vscode-proto3: https://github.com/zxh0/vscode-proto3
- [JSK] https://www.jetbrains.com/help/webstorm/settings-smart-keys-html-css.html
- [ISK] https://www.jetbrains.com/help/idea/settings-smart-keys.html
- [JDOC] https://www.jetbrains.com/help/webstorm/creating-jsdoc-comments.html
- [W21653] https://youtrack.jetbrains.com/issue/WEB-21653 [W41722] …/WEB-41722
- [GCS] https://www.jetbrains.com/help/go/code-style-go.html
- [PRT] https://prettier.io/docs/options, "Tab Width".
- [PSG] https://protobuf.dev/programming-guides/style/, "Standard File Formatting".
- [RRP] RustRover 2026.3.3, `Contents/bin/idea.properties`, as in languages.md.
