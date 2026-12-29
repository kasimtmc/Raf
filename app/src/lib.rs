//! Raf: plyGround's file manager. Its UI (KompozR), shown by the desktop's program (main.rs) and by Android's
//! activity (`android_app!`: the library Android loads).

#![allow(non_snake_case)]

mod content;
mod desktop;
pub mod jobs;
pub mod konrul;
mod opsview;
pub mod icons;
pub mod look;
pub mod looks;
pub mod making;
pub mod thumbs;
pub mod recent;
pub mod format;
pub mod settings;
mod settingsview;
pub mod updates;
pub mod tabs;
pub mod places;
pub mod ui;

use kompoz::prelude::*;

kompoz_resources!();

/// The app's name: its window's title.
pub const TITLE: &str = "Raf";

#[kompozable]
pub fn App() {
    // (the Settings page's theme: the system's, or always light or dark)
    let prefs = remember(|| mutable_state_of(settings::Prefs::default()));
    // (the choice is the app's night mode, so what the platform draws, its menus, toolbars, frames and bars, takes
    // it too; is_system_in_dark_theme then answers it)
    let theme = prefs.get().theme;
    LaunchedEffect(theme, async move {
        set_default_night_mode(match theme {
            settings::Theme::System => NightMode::FollowSystem,
            settings::Theme::Light => NightMode::No,
            settings::Theme::Dark => NightMode::Yes,
        });
    });
    let dark = match theme {
        settings::Theme::System => is_system_in_dark_theme(),
        settings::Theme::Light => false,
        settings::Theme::Dark => true,
    };
    // (the wallpaper's colors where the system lets them be read, else its accent's; Raf's own when turned off)
    let scheme = match (prefs.get().wallpaper, dark) {
        (true, true) => wallpaper_dark_color_scheme(),
        (true, false) => wallpaper_light_color_scheme(),
        (false, true) => dark_color_scheme(),
        (false, false) => light_color_scheme(),
    };
    // (plyGround's selection: a warm peach)
    let scheme = look::plyground(scheme, dark);
    // (the Settings page's language: the system's, or always Turkish or English; Raf's texts and the framework's
    // follow it)
    // (always provided, the system's own texts when it is the system's: the tree below stays the same as it changes)
    let system = kompoz::ui::strings::LocalStrings.current();
    let strings = prefs.get().language.code().map(kompoz::ui::strings::Strings::for_language).unwrap_or(system);
    let themed = move || {
        let prefs = prefs.clone();
        // (what the window lies over: the system's glass, Raf's own ground on a phone, or nothing)
        let behind = look::behind();
        if behind == look::Behind::Ground {
            look::Ground(dark);
        }
        // (the Yurt design line's glass: a colour soaked into the blur)
        let scheme_now = MaterialTheme::color_scheme();
        let tint = look::tint(&scheme_now, dark, prefs.get().wallpaper);
        let color = look::window_ground(tint, scheme_now.surface, behind, dark);
        // (its text the surface's own: a see-through surface can't tell it from its color)
        let text = MaterialTheme::color_scheme().on_surface;
        // (the window never narrower or shorter than its content needs: the platform's least window size, from what
        // the layout takes)
        SmoothScaling(policy = SmoothScalingDefaults::for_platform(), content = move || {
            let prefs = prefs.clone();
            Surface(modifier = Modifier.fill_max_size(), color = color, content_color = text, content = move || ui::Panes(prefs.clone()));
        });
    };
    let content = move || MaterialTheme(color_scheme = scheme, content = themed.clone());
    KompozitionLocalProvider(&[kompoz::ui::strings::LocalStrings.provides(strings)], content);
}

kompoz::android_app!(kompoz::platform::App::new(TITLE), App);
