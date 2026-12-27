mod documents;
mod keymap;
mod tool_window;
mod tree;
mod workspace;

use gpui_kit::*;

use crate::workspace::{CloseWindow, Quit, Start, Workspace};

fn main() {
    // Warnings and errors by default; RUST_LOG gives more.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let (start, split) = Start::from_args(std::env::args_os().skip(1));
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);

            // Each window saves first and closes only if no unsaved text is left. Verstack quits
            // when the last window closes. The handler runs inside the update of the active window,
            // so it defers the loop.
            cx.on_action(|_: &Quit, cx| {
                cx.defer(|cx| {
                    for window in cx.windows() {
                        window
                            .update(cx, |_, window, cx| {
                                window.dispatch_action(Box::new(CloseWindow), cx)
                            })
                            .ok();
                    }
                })
            });
            keymap::init(cx);

            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Verstack".into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::centered(None, size(px(1280.), px(800.)), cx)),
                window_min_size: Some(size(px(640.), px(400.))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| Workspace::new(start, split, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
