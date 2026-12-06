//! Twir Desktop — native GPUI companion for Twir.

mod config;
mod discord_rpc;
mod oauth;
mod player;
mod twir_api;
mod ui;
mod updater;

use std::sync::Arc;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use tracing_subscriber::EnvFilter;

fn main() {
    // Velopack MUST run before any application initialization so install/update hooks work.
    updater::init_velopack();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("twir_desktop=info")),
        )
        .init();

    let store = match config::AppStore::open_default() {
        Ok(store) => store,
        Err(err) => {
            tracing::error!(error = %err, "failed to open application config store");
            return;
        }
    };

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => Arc::new(rt),
        Err(err) => {
            tracing::error!(error = %err, "failed to start tokio runtime");
            return;
        }
    };

    let app_rt = Arc::clone(&rt);
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);

            let bounds = Bounds::centered(None, size(px(1080.), px(720.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(860.), px(580.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Twir Desktop".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            let store = store.clone();
            let rt = Arc::clone(&app_rt);
            if let Err(err) = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| ui::TwirDesktopApp::new(store, rt, window, cx))
            }) {
                tracing::error!(error = %err, "failed to open main window");
            }
            cx.activate(true);
        });
}
