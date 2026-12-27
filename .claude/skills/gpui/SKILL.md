---
name: gpui
description: Facts about GPUI and GPUI Kit for Verstack - versions, what we take from the kit, what we write ourselves, where the documentation is. Use before you change code that draws or handles input.
---
# GPUI and GPUI Kit

Checked on 2026-12-27 against GPUI Kit 1.1.0.

## Dependency

- Depend on `gpui-kit` only. It pins the matching GPUI (`=0.3.0`) and exports it. Do not add `gpui` itself.
- Both libraries are young: GPUI 0.3.0 is from 2026-12-09, GPUI Kit 1.0.0 from 2026-12-14. Update them in a separate commit, never together with a feature.
- This computer has the Command Line Tools without the `metal` compiler. GPUI Kit turns on `runtime_shaders`, so Xcode is not necessary. A build here proved it.
- An unoptimized GPUI is slow. `[profile.dev.package]` in `Cargo.toml` sets `opt-level = 3` for the crates that work in each frame. On macOS there are no separate text crates: GPUI uses Core Text through `gpui_platform_apple` and `zed-font-kit`.

## What we take and what we write

| Part | Source |
|---|---|
| Dock, tabs, tree, lists, menus, dialogs, command palette, themes, icons | GPUI Kit |
| The code editor | ours, a GPUI element over our document |
| Documents, undo, selections, anchors | ours, without GPUI |
| Terminal | not in GPUI Kit |

We do not use the `Editor` of GPUI Kit for code. Its text, undo and selections are fields of one widget state, so two views cannot show one document. Its LSP providers are only an interface: the host starts and runs the servers.

Only the crates `editor` and `app` know GPUI. Keep the types of GPUI Kit inside `app`.

## Rules for code that draws

- The UI thread draws and handles input. It does not read files, parse, search or wait for a server.
- Background work takes a snapshot of the document and returns a result with its version. If the version is old, drop the result or move it.
- Draw only the visible lines. The time of a frame must not depend on the length of the file.
- Take colours and sizes from the theme.
- Each function that the user can call is an action with a stable ID.

## Facts that cost us time

- `gpui_kit::init` sets the light theme, and nothing follows the system. Call `Theme::sync_system_appearance` when you make the window, and again in `cx.observe_window_appearance`.
- Actions go up from the focused element. If nothing has focus, `on_action` of your view does not run. Focus a handle of the view.
- `cx.active_window()` is `None` while the application is not active. Do not use it in the handler of an action.
- `cx.set_menus` reads the keymap. Bind the keys first, so that the menu shows them.
- `gpui_kit::open_window` puts your view in the `Root` of the kit. It paints the background, the font and the text colour.

## Look at the result

- `scripts/screenshot <file.png>` saves a picture of the Verstack window only. Do not take a picture of the full screen: it shows private things of the owner.
- Do not send keys through System Events: they go to the program that the owner uses.
- The driver of the kit sends keys and takes pictures without focus. Build with `scripts/heavy cargo build --bin verstack --features gpui-kit/driver`. Then write commands to the standard input:

```bash
(printf 'key cmd-w\nscreenshot /path/file.png\n'; sleep 8) | GPUI_KIT_DRIVER=stdin target/debug/verstack
```

- The program with the driver stops when the input closes. Its pictures have no title bar. Its keys do not go through the menu of macOS.
- Find the process with `pgrep -x verstack`. Stop it when you finish.

## Documentation

- Guides and components: https://gpui-kit.com/docs/getting-started, https://gpui-kit.com/component
- Skills of the kit for agents: https://github.com/longbridge/gpui-kit/tree/main/skills. Read `skills/gpui-kit/references/gpui/element*.md` before you write an element.
- GPUI: https://github.com/zed-industries/gpui, with `AGENTS.md` and `.agents/skills`.
- The exact source of our versions is in `~/.cargo/registry/src`. Trust it more than the documentation.

When you learn something here that cost you time, add it to this file.
