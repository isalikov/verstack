# Product

## What it is

Verstack is an open-source desktop IDE for Rust, Go, TypeScript, React and Vue. A person who knows a JetBrains IDE can use Verstack without new habits: the keys, the names and the places are the same.

## Why

- RustRover, GoLand and WebStorm know code deeply, but they are closed products.
- Zed is open and native, but it works in its own way. Its own comparison pages say that JetBrains IDEs have deeper refactoring.
- OpenIDEA is open and follows IntelliJ IDEA, but a webview draws its interface.

Verstack is open, native and familiar at the same time.

## For whom

The first user is the owner: a developer who works with Rust, Go, TypeScript and Vue each day and knows the JetBrains keymap. After that, each developer with the same habits.

## Principles

1. **Familiar.** The same action has the same name, key and place as in a JetBrains IDE. We change a habit only if the old one is clearly worse, or if the owner prefers the habit of Sublime Text: the preview tab, the space below the last line, the minimap.
2. **Nothing blocks typing.** A key press shows in the next frame, also while the project is indexed or a server starts.
3. **Useful before the server is ready.** Our own index answers a search of files and symbols without a language server.
4. **Each change is safe.** A refactoring shows a preview. One undo reverts it in all files.
5. **Only the person saves.** Verstack never writes an unsaved text to its file by itself: not when another program becomes active, not at a close, not for a refactoring. ⌘S saves the current file. (JetBrains IDEs save by themselves. The owner decided against it on 2026-12-28.)
6. **Honest.** If a result is not complete, the interface says so.
7. **Keyboard first.** Each function has an action and can have a key.

## Main scenarios

Keys are from the macOS keymap of JetBrains. Stages are in the [roadmap](ROADMAP.md).

| Action | Key | Stage |
|---|---|---|
| Project tool window | ⌘1 | 1 |
| Extend Selection | ⌥↑ | 1 |
| Go to Declaration | ⌘B | 2 |
| Show Context Actions | ⌥⏎ | 2 |
| Find Usages | ⌥F7 | 2 |
| Rename, with a preview | ⇧F6 | 2 |
| Reformat Code | ⌥⌘L | 2 |
| Find Action: all actions with their keys | ⇧⌘A or ⌘⇧P | 2 |
| Search Everywhere | ⇧ ⇧ | 3 |
| Find in Files | ⇧⌘F | 3 |
| Recent Files | ⌘E | 3 |
| File Structure | ⌘F12 | 3 |
| Commit | ⌘K | 3 |
| Run, Debug | ⌃R, ⌃D | 3 |

## Languages

The IDE is written in Rust. Language servers and debuggers are external programs, and Verstack starts them as separate processes.

| Language | Server | Debugger |
|---|---|---|
| Rust | rust-analyzer | CodeLLDB |
| Go | gopls | Delve |
| TypeScript, React | TypeScript 7, which has a language server | not chosen |
| Vue | Vue language tools, which need Node | not chosen |

Verstack also colours, and analyses where a good server exists: JavaScript, JSON, TOML, YAML, Markdown, CSS, SCSS, Stylus, styled-components and Emotion, protobuf. Today it colours Rust, JSON, TOML, YAML, Markdown, JavaScript, TypeScript, React, CSS, SCSS, Go and protobuf. The order is in the [roadmap](ROADMAP.md).

TypeScript 7.0 does not support the Vue tools: it has no stable programming interface for them. Version 7.1 brings it back, and it was a beta in October 2026. This is one reason why Vue is last.

## Not now

We do not start these before stage 2 is done: plugins, a theme editor, database tools, an HTTP client, AI functions, remote development, work of many people in one file.

## Success

We develop Verstack in Verstack. Until then, nothing else counts as success.

## License

Apache-2.0. The text is in [LICENSE](../LICENSE).

## Open questions for the owner

- **Platforms.** The assumption is macOS first. We keep the code portable, and we build and check Linux and Windows after stage 2.
