//! Raf as a desktop program: one window showing the app.
//!
//! ```text
//! cargo run -p raf
//! cargo run -p raf -- ~/Downloads       (a folder opened; a Raf already running opens it instead)
//! KOMPOZ_HEADLESS=1 KOMPOZ_SCRIPT="wait 30; shot shot.png; quit" cargo run -p raf    (without a display)
//! ```

use kompoz::prelude::*;
use std::process::ExitCode;

fn main() -> ExitCode {
    // (its id Cargo.toml's: the one its packages have, so the desktop shows their name and icon for its window; one
    // Raf at a time: a later launch hands its folder to the running one)
    App::new(raf::TITLE).id(kompoz::app_id!()).single_instance(true).application(|app: &ApplicationScope| {
        let closer = app.clone();
        // (plyGround's glass: a transparent window the system blurs behind, its own title bar and buttons kept)
        kompozable_block!({
            Window(
                on_close_request = move || closer.exit_application(),
                state = remember_window_state(size = DpSize(960.dp(), 720.dp())),
                title = raf::TITLE.to_string(),
                transparent = true,
                backdrop = WindowBackdrop::Blur,
                // (its own frame where the desktop asks for one, Yurt's: the tabs go up into its title bar)
                own_frame = true,
                content = |_: &FrameWindowScope| raf::App(),
            );
        });
    })
}
