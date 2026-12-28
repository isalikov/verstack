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
| Tab bar, resizable panels, lists, menus, dialogs, notifications, command palette, themes, icons | GPUI Kit |
| Splits, the behaviour of tabs, the project tree | ours, in `app`, over parts of the kit |
| The code editor | ours, a GPUI element over our document |
| Documents, undo, selections, anchors | ours, without GPUI |
| Terminal | not in GPUI Kit |

We do not use the `Editor` of GPUI Kit for code. Its text, undo and selections are fields of one widget state, so two views cannot show one document. Its LSP providers are only an interface: the host starts and runs the servers.

We do not use the dock of the kit: `TabGroupEvent::ClosePanel` removes a tab at once, so there is no place to ask about unsaved text, and it activates the neighbour. We do not use its tree: `TreeState::set_items` clears the selection, and one click toggles a folder.

Only the crates `editor` and `app` know GPUI. Keep the types of GPUI Kit inside `app`.

## Rules for code that draws

- The UI thread draws and handles input. It does not read files, parse, search or wait for a server.
- Background work takes a snapshot of the document and returns a result with its version. If the version is old, drop the result or move it.
- Draw only the visible lines. The time of a frame must not depend on the length of the file.
- Take colours and sizes from the theme.
- Each function that the user can call is an action with a stable ID.

## Facts that cost us time

- `gpui_kit::init` sets the light theme, and nothing follows the system. Call `Theme::sync_system_appearance` when you make the window, and again in `cx.observe_window_appearance`.
- Verstack does not follow the system. `theme::init` loads One Dark Pro and calls `cx.set_window_appearance(Some(WindowAppearance::Dark))`, so the parts that macOS draws (the title bar, questions, menus) are dark too.
- Actions go up from the focused element. If nothing has focus, `on_action` of your view does not run. Focus a handle of the view.
- `on_focus_in` and `on_focus_out` tell the truth only in an active window. When the window becomes inactive, `on_focus_out` runs, although `is_focused` stays true. In a window that is never active, as with the driver, neither of them runs. Do not keep important state only by these events.
- `cx.active_window()` is `None` while the application is not active. Do not use it in the handler of an action.
- `cx.set_menus` reads the keymap. Bind the keys first, so that the menu shows them.
- `Window::prompt` on macOS: Return presses the first button, ⎋ presses `Cancel`, and Space presses the last button that is not `Cancel`. Only one prompt can be open in a window.
- Do not start a program in `background_spawn`. The threads of the background executor on macOS block signals, and a child of `std::process::Command` takes the signal mask of the thread that starts it. The child then ignores SIGTERM. Start it on the UI thread: this takes about 1 ms. This is important for language servers.
- `gpui_kit::open_window` puts your view in the `Root` of the kit. It paints the background, the font and the text colour.
- A frame of a view can come before the view gets the notification of another entity. If a view keeps positions of a text, it must compare the version and catch up at the start of each frame, action and mouse event.
- To give our own elements the colours of the theme, use `cx.observe_global::<Theme>`. The change of the window appearance alone is not enough.
- `ShapedLine` gives mutable access to `Arc<LineLayout>`. The fields of `LineLayout` are public, so we can move glyphs, for example to a grid of cells.
- Many quads of one element go into one `window.paint_layer`. Outside a layer, the scene finds the draw order of each quad in a tree of bounds: 3,571 quads took 0.83 ms outside a layer and 0.16 ms in one.

## Look at the result

- `scripts/screenshot <file.png>` saves a picture of the Verstack window only. Do not take a picture of the full screen: it shows private things of the owner.
- While the screen is locked or asleep, macOS draws no window, and `scripts/screenshot` gives an empty one with a title. This is not a defect. The driver draws also then.
- Do not send keys through System Events: they go to the program that the owner uses.
- The driver of the kit sends keys and takes pictures without focus. Build with `scripts/heavy cargo build --bin verstack --features gpui-kit/driver`. Then write commands to the standard input:

```bash
(printf 'key cmd-w\nscreenshot /path/file.png\n'; sleep 8) | GPUI_KIT_DRIVER=stdin target/debug/verstack
```

- The program with the driver stops when the input closes. Its pictures have no title bar. Its keys do not go through the menu of macOS. A picture takes about 0.5 s in a debug build. A script that changes the disk between commands must wait until the PNG file is complete.
- Useful commands: `click x y count=2 mods=alt+shift`, `click x y right`, `down`, `move` and `up` for a drag by words, `drag x1 y1 x2 y2`, `scroll x y dx dy pixel`, `type text`, `wait 500`, `appearance dark`. Positions are in points, and the picture has two pixels for each point.
- With `GPUI_KIT_DRIVER` the program draws only when a command asks for it, and each frame is a full one. Thus the driver measures the cost of a frame, not how many frames a person sees.
- A release build needs `--features gpui-kit/driver-in-release`. Without it the driver does not start, and a normal window opens.
- The driver uses the real clipboard of the owner. Do not send ⌘C, ⌘X or ⌘V to it. Test the clipboard on the test platform of GPUI (`gpui-kit` with `test-support`), which has its own: `TestAppContext::single()`, `add_window_view`, `dispatch_action`. There a test can also put an event between a change and the next frame.
- To cut a picture, use `ffmpeg -vf crop=w:h:0:0`. `sips --cropOffset 0 0` cuts the middle.
- Find the process with `pgrep -x verstack`. Stop it when you finish.

## Documentation

- Guides and components: https://gpui-kit.com/docs/getting-started, https://gpui-kit.com/component
- Skills of the kit for agents: https://github.com/longbridge/gpui-kit/tree/main/skills. Read `skills/gpui-kit/references/gpui/element*.md` before you write an element.
- GPUI: https://github.com/zed-industries/gpui, with `AGENTS.md` and `.agents/skills`.
- The exact source of our versions is in `~/.cargo/registry/src`. Trust it more than the documentation.

When you learn something here that cost you time, add it to this file.
