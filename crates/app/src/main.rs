mod chooser;
mod close;
mod documents;
mod find_action;
mod find_bar;
mod find_window;
mod group_list;
mod history;
mod icons;
mod keymap;
mod layout;
mod macos;
mod names;
mod navigate;
mod new_file;
mod problems_window;
mod services;
mod split;
mod status_bar;
mod tab;
mod theme;
mod tool_window;
mod tree;
mod trust;
mod workspace;

use std::borrow::Cow;

use gpui_kit::*;

use crate::workspace::{Quit, ShowMinimap, Start, Workspace};

gpui_kit::assets::icon_assets!(MoreIcons, [Lock, Regex, SquareDashedText]);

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
    let launcher = verstack_lsp::Launcher::new();
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        // The file icons are ready for the first frame: section 3 of `docs/specs/file-icons.md`.
        icons::init(cx);
        // Notifications at the bottom stay above the status bar.
        gpui_kit::component::Theme::global_mut(cx)
            .notification
            .margins
            .bottom = px(48.);
        cx.set_global(services::Launch(launcher));
        match services::Paths::of_home() {
            Some(paths) => cx.set_global(paths),
            None => log::warn!(
                "HOME is not set, so Verstack keeps no trusted projects and starts no language server."
            ),
        }
        // Verstack quits: the servers of closed windows get the rest of 200 ms.
        cx.on_app_quit(|cx| {
            cx.global::<services::Launch>().0.end_runs();
            let endings = futures::future::join_all(services::take_endings(cx));
            async move {
                endings.await;
            }
        })
        .detach();

        // The windows close one after another, and each asks about its unsaved text. Verstack
        // quits when the last window closes.
        cx.on_action(|_: &Quit, cx| close::quit(cx));
        // For all editors in all windows: section 8 of `docs/specs/minimap.md`.
        cx.on_action(|_: &ShowMinimap, cx| {
            verstack_editor::show_minimap(!verstack_editor::minimap_shown(cx), cx);
            cx.set_menus(names::menus(cx));
            cx.refresh_windows();
        });
        // Quit in the Dock menu, a log out and a shut down do the same.
        macos::take_quit_event(close::quit, cx);
        keymap::init(cx);

        // The window is gone at once. Verstack quits after the ends of its servers.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                let endings = futures::future::join_all(services::take_endings(cx));
                cx.spawn(async move |cx| {
                    endings.await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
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
