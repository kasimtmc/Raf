//! Raf as a desktop program: one window showing the app.
//!
//! ```text
//! cargo run -p raf
//! KOMPOZ_HEADLESS=1 KOMPOZ_SCRIPT="wait 30; shot shot.png; quit" cargo run -p raf    (without a display)
//! ```

use kompoz::prelude::*;
use std::process::ExitCode;

fn main() -> ExitCode {
    // (its id Cargo.toml's: the one its packages have, so the desktop shows their name and icon for its window)
    App::new(raf::TITLE).id(kompoz::app_id!()).size(960.dp(), 720.dp()).run(raf::App)
}
