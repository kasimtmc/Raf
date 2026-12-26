//! Raf: plyGround's file manager. Its UI (KompozR), shown by the desktop's program (main.rs) and by Android's
//! activity (`android_app!`: the library Android loads).

#![allow(non_snake_case)]

pub mod format;
pub mod tree;
pub mod ui;

use kompoz::prelude::*;

kompoz_resources!();

/// The app's name: its window's title.
pub const TITLE: &str = "Raf";

#[kompozable]
pub fn App() {
    let scheme = if is_system_in_dark_theme() { dark_color_scheme() } else { light_color_scheme() };
    MaterialTheme(color_scheme = scheme, content = move || {
        Surface(modifier = Modifier.fill_max_size(), content = move || ui::Panes());
    });
}

kompoz::android_app!(kompoz::platform::App::new(TITLE), App);
