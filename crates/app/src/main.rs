mod close;
mod documents;
mod keymap;
mod layout;
mod macos;
mod new_file;
mod split;
mod tab;
mod tool_window;
mod tree;
mod workspace;

use std::borrow::Cow;

use gpui_kit::*;

use crate::workspace::{Quit, Start, Workspace};

gpui_kit::assets::icon_assets!(MoreIcons, [Lock]);

/// The icons of the kit, and the ones that the kit does not bundle by default.
struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match MoreIcons.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut list = gpui_kit::assets::Assets.list(path)?;
        list.extend(MoreIcons.list(path)?);
        Ok(list)
    }
}

fn main() {
    // Warnings and errors by default; RUST_LOG gives more.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let start = Start::from_args(std::env::args_os().skip(1));
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);

        // The windows close one after another, and each asks about its unsaved text. Verstack
        // quits when the last window closes.
        cx.on_action(|_: &Quit, cx| close::quit(cx));
        // Quit in the Dock menu, a log out and a shut down do the same.
        macos::take_quit_event(close::quit, cx);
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
            cx.new(|cx| Workspace::new(start, window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
