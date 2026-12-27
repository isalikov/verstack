use gpui_kit::component::Theme;
use gpui_kit::component::empty::{Empty, EmptyHeader, EmptyTitle};
use gpui_kit::component::v_flex;
use gpui_kit::*;

gpui_kit::actions!(verstack, [Quit, CloseWindow]);

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);

            cx.on_action(|_: &Quit, cx| cx.quit());
            // The menu shows the keys, so bind them before the menu is set.
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-w", CloseWindow, None),
            ]);
            cx.set_menus([
                Menu::new("Verstack").items([MenuItem::action("Quit Verstack", Quit)]),
                Menu::new("File").items([MenuItem::action("Close Window", CloseWindow)]),
            ]);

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
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| MainWindow::new(window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

struct MainWindow {
    focus_handle: FocusHandle,
    _appearance: Subscription,
}

impl MainWindow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Actions go up from the focused element. Without focus they reach only
        // the root of the window, and the handlers of this view do not run.
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        Theme::sync_system_appearance(Some(window), cx);
        let _appearance = cx.observe_window_appearance(window, |_, window, cx| {
            Theme::sync_system_appearance(Some(window), cx);
        });

        Self {
            focus_handle,
            _appearance,
        }
    }
}

impl Render for MainWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .child(
                Empty::new().header(
                    EmptyHeader::new().title(EmptyTitle::new().child("No project is open")),
                ),
            )
    }
}
