---
name: spec
description: How to take ideas from JetBrains IDEs, OpenIDEA and Zed without copying code, and how to write the specification of a feature. Use before you study another product or design a feature of Verstack.
---
# From an idea to a specification

Verstack is an independent product. We learn how other IDEs behave. We write our own code from our own specification.

## Sources

| Source | Allowed |
|---|---|
| JetBrains IDEs | use them, read their documentation, describe their behaviour |
| OpenIDEA (Apache-2.0) | study functions, issues and source to understand an idea; do not copy |
| Zed | use it, read its documentation and blog; do not open the source of its editor, it has the GPL |
| GPUI, GPUI Kit, tree-sitter and other dependencies | read the source freely, we build on them |

## Two roles

1. `researcher` studies the sources and writes the specification.
2. `engineer` writes the code from the specification. The engineer does not open the source of another IDE.

The specification describes behaviour. It does not contain code, names of functions or types, file structure or text from another product. Do not use icons, logos or product names of JetBrains in Verstack.

Issues of other projects are the best source: they show what breaks in real use. Give the link and the lesson.

## The file

`docs/specs/<feature>.md`, one page if possible:

1. **Purpose.** What the user can do and why.
2. **Behaviour.** Steps, keys, what is on the screen. Include empty, slow and failed states.
3. **Edges.** Large files, Unicode, files that change on disk, a server that is not ready.
4. **Contract.** Which layer owns it and what it needs from other layers.
5. **Done when.** Checks that a person can do.
6. **Sources.** Links.

Write down what you did not find or could not check.
