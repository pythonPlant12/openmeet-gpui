// A release build on Windows is a GUI app: no console window opens next to it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod camera;
mod meeting;
mod motion;
mod theme;

use gpui_kit::*;

use crate::assets::AppAssets;
use crate::meeting::MeetingView;

fn main() {
    application().with_assets(AppAssets).run(|cx| {
        gpui_kit::init(cx);
        theme::install(cx);

        // macOS keeps an app running after its last window closes; a call app ends with its call.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(720.), px(480.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("OpenMeet".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(18.), px(18.))),
                }),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| MeetingView::new(window, cx)),
        )
        .expect("failed to open the call window");
        cx.activate(true);
    });
}
