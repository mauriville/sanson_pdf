mod glass;
mod theme;
mod workspace;

use std::path::PathBuf;

use gpui_kit::{AppContext as _, WindowBackgroundAppearance, component::TitleBar};
use tracing_subscriber::fmt;
use workspace::Workspace;

fn main() {
    fmt().with_target(false).init();

    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    let (engine, pdfium_error) = match sanson_core::Engine::start() {
        Ok(engine) => (Some(engine), None),
        Err(error) => (None, Some(error.to_string())),
    };

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);

            let mut options = TitleBar::window_options();
            #[cfg(target_os = "windows")]
            {
                options.window_background = WindowBackgroundAppearance::MicaAltBackdrop;
            }
            #[cfg(target_os = "macos")]
            {
                options.window_background = WindowBackgroundAppearance::Blurred;
            }

            if let Err(error) = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(move |cx| Workspace::new(window, engine, pdfium_error, initial_path, cx))
            }) {
                tracing::error!(%error, "could not open Sanson PDF window");
            }
        });
}
