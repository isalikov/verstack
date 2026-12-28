# Theme

State: works since 2026-12-28. The owner chose the theme on that day.

## 1. Purpose

A programmer works for many hours in one window. Verstack has the colours that many programmers know already: One Dark Pro.

## 2. Behaviour

- Verstack always has the theme One Dark Pro. It does not follow the light or dark setting of macOS.
- The parts that macOS draws (the title bar, questions, menus, the dialog Open) are dark too.
- There is no light theme and no choice of a theme. A choice of themes is Later.

## 3. Colours of the code

The names of the colours are in `assets/themes/one-dark-pro.json`.

| Code | Colour |
|---|---|
| keywords, also `crate`, `super`, `mut` | `#c678dd` |
| types, also `Self`, `u8`, `str`; type parameters; lifetimes; modules in a path; `self` | `#e5c07b` |
| functions, where they are declared and where they are called | `#61afef` |
| variables, parameters, fields, and each name that has no other kind | `#e06c75` |
| strings | `#98c379` |
| escapes in strings, enum variants, operators | `#56b6c2` |
| numbers, `true`, `false`, constants, macros, attributes | `#d19a66` |
| comments, in italics | `#7f848e` |
| brackets, commas, `;`, `::`, `->`, `=>`, `&` | `#abb2bf` |

Where the theme has two answers, we use the colours that a person sees with rust-analyzer: macros and enum variants.

A comment has one colour from its first sign to its last one, also `///` and `//!`.

## 4. Contract

- `syntax` tells the kinds that the table needs. It knows no colours.
- `editor` gets a colour, italics, bold and underline for each kind from `EditorStyle`. The kinds of Markdown are in `docs/specs/languages.md`, section 3.
- `app` loads the file of the theme, which is part of the program, and makes `EditorStyle` from it. Our own elements take their colours from the theme of GPUI Kit.
- The theme format of GPUI Kit has no key for the matching bracket, the matches of Find, the scope of In Selection, the usages of the name at the caret with their marks on the scrollbar, and a Markdown quote, and its colours of problems do not work without its feature `tree-sitter`. These colours are in the object `verstack` of the file. All but the scope and the marks of usages are the values of One Dark Pro, which has none for these. A missing or wrong colour stops Verstack at the start.
- The theme format has no underline. `app` underlines the URLs of Markdown links by its own rule.

## 5. License

One Dark Pro has the MIT license. Its text is in `assets/themes/one-dark-pro.LICENSE` and in [NOTICES.md](../../NOTICES.md), which a release contains as `Verstack.app/Contents/Resources/NOTICES.md`. We take only the values of the colours.

## 6. Done when

1. macOS is in the light mode. Verstack starts dark, with its title bar and its questions.
2. A Rust file has the colours of the table. The colours do not change when macOS changes its mode.
3. In a tree, a list, a menu, a popup, a notification and a question, the text and the chosen row are easy to read.
4. A file of 200,000 lines scrolls as fast as before.

## 7. Sources

- One Dark Pro 3.20.7: https://github.com/Binaryify/OneDark-Pro, `themes/OneDark-Pro.json` and `LICENSE.txt`, read on 2026-12-28.
