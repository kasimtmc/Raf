//! plyGround's look, shared by its apps: what is behind the window (the system's frosted glass on a desktop that
//! blurs, a picture of only colours on a phone, else nothing: opaque surfaces), a warm peach for what is selected and
//! a blue for checks.

use crate::Res;
use kompoz::prelude::*;
use kompoz::ui::draw::{BlurType, BlurredEdgeTreatment};

/// What the window's surfaces lie over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Behind {
    /// Nothing: the surfaces opaque (a desktop that doesn't blur, a window seen in a test).
    Opaque,
    /// The system blurs what is behind the window: the surfaces let it through.
    Blurred,
    /// Raf's own ground, a picture blurred to its colours (on Android, whose windows have no glass).
    Ground,
}

/// What the window's surfaces lie over now (followed live: the compositor's blur turned off or on).
#[kompozable]
pub fn behind() -> Behind {
    if cfg!(target_os = "android") {
        Behind::Ground
    } else if LocalWindowBackdrop.current().is_blurred() {
        Behind::Blurred
    } else {
        Behind::Opaque
    }
}

/// A surface's `color` as it lies over `behind`: opaque over nothing, `glass` of it over a blur, half that over the
/// ground (its veil already tints it).
pub fn pane(color: Color, behind: Behind, glass: f32) -> Color {
    match behind {
        Behind::Opaque => color,
        Behind::Blurred => named_args!(color.copy(alpha = glass)),
        Behind::Ground => named_args!(color.copy(alpha = glass * 0.5)),
    }
}

/// The colour the Yurt design line soaks into the window's glass: a little white in a light theme, a little black in a
/// dark one, the wallpaper's own (the scheme's background) where the colours come from it.
pub fn tint(scheme: &ColorScheme, dark: bool, wallpaper: bool) -> Color {
    if wallpaper {
        scheme.background
    } else if dark {
        Color::Black
    } else {
        Color::White
    }
}

/// The window's own ground over `behind`: the tint at 75 % (light) or 65 % (dark) over the system's blur, at 92 % where
/// there is none (to be read); on a phone the surface lightly over Raf's ground picture, whose veil tints it already.
pub fn window_ground(tint: Color, surface: Color, behind: Behind, dark: bool) -> Color {
    match behind {
        Behind::Blurred => named_args!(tint.copy(alpha = if dark { 0.65 } else { 0.75 })),
        Behind::Opaque => named_args!(tint.copy(alpha = 0.92)),
        Behind::Ground => pane(surface, behind, 0.55),
    }
}

/// A panel's layer over the window's ground (the places): the same tint, lightly (15 %); on a phone `surface` as
/// before.
pub fn panel_layer(tint: Color, surface: Color, behind: Behind) -> Color {
    match behind {
        Behind::Ground => pane(surface, behind, 0.5),
        _ => named_args!(tint.copy(alpha = 0.15)),
    }
}

/// The warm peach of what is selected, and what is written on it.
pub fn peach(dark: bool) -> (Color, Color) {
    if dark { (Color::from_argb(0xFF5E3520), Color::from_argb(0xFFFFDBC8)) } else { (Color::from_argb(0xFFFFDBC8), Color::from_argb(0xFF3B1E0E)) }
}

/// The blue of checks.
pub fn blue(dark: bool) -> Color {
    if dark { Color::from_argb(0xFF8DB2FF) } else { Color::from_argb(0xFF2B6BE6) }
}

/// A color scheme with plyGround's selection: its secondary container (what the places, the rows, the tonal buttons
/// show what is selected with) the peach.
pub fn plyground(scheme: ColorScheme, dark: bool) -> ColorScheme {
    let (container, on) = peach(dark);
    named_args!(scheme.copy(secondary_container = container, on_secondary_container = on))
}

/// Raf's own ground, under everything on Android: a picture small and blurred so only its colours are left (dark
/// glows in the dark, or pale sky, sea green and sand), filling the screen, under a veil of the theme's background.
#[kompozable]
pub fn Ground(dark: bool) {
    let veil = MaterialTheme::color_scheme().background;
    let photo = if dark { Res::drawable::ground_night() } else { Res::drawable::ground_day() };
    Box(modifier = Modifier.fill_max_size(), content = move || {
        Image(painter_resource(photo.clone()), None, modifier = Modifier.fill_max_size(), content_scale = ContentScale::Crop);
        Box(modifier = Modifier.fill_max_size().background(veil.copy(alpha = 0.3)));
    });
}

/// How much of a frosted surface's own color shows over what it blurs behind it (menus, dialogs).
const FROST: f32 = 0.6;

/// How far a frosted surface blurs what is behind it.
const FROST_BLUR: f32 = 24.0;

/// A frosted surface's color: `color` see-through, so what it blurs behind it shows (menus, dialogs).
pub fn frost(color: Color) -> Color {
    named_args!(color.copy(alpha = color.alpha() * FROST))
}

/// Frosted glass (plyGround's menus and dialogs): what the window drew behind it blurred within `shape`, what it
/// holds drawn sharp over that.
pub fn frosted(shape: std::sync::Arc<dyn Shape>) -> Modifier {
    Modifier.blur_xy_with(FROST_BLUR.dp(), FROST_BLUR.dp(), BlurredEdgeTreatment::Shape(shape), BlurType::Morph)
}

/// A menu's corners' radius (dp): rounded as the Yurt line's surfaces.
const MENU_RADIUS: f32 = 12.0;

/// A menu's shape: its corners rounded.
pub fn menu_shape() -> std::sync::Arc<dyn Shape> {
    std::sync::Arc::new(RoundedCornerShape(MENU_RADIUS.dp()))
}

/// A menu's frosted look: what goes to its `modifier` and its `container_color`.
#[kompozable]
pub fn menu_glass() -> (Modifier, Color) {
    (frosted(menu_shape()), frost(MenuDefaults::container_color()))
}

/// A menu's edge: a thin line, so the frosted glass ends crisply on what is behind it.
#[kompozable]
pub fn menu_edge() -> Option<BorderStroke> {
    let colors = MaterialTheme::color_scheme();
    Some(BorderStroke(1.dp(), colors.outline_variant.copy(alpha = 0.7)))
}

/// A dialog's frosted look: what goes to its `modifier` and its `container_color`.
#[kompozable]
pub fn dialog_glass() -> (Modifier, Color) {
    (frosted(AlertDialogDefaults.shape()), frost(AlertDialogDefaults.container_color()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfaces_are_opaque_over_nothing_and_let_the_glass_through() {
        let white = Color::from_argb(0xFFFFFFFF);
        assert_eq!(pane(white, Behind::Opaque, 0.6).alpha(), 1.0);
        assert!((pane(white, Behind::Blurred, 0.6).alpha() - 0.6).abs() < 0.01);
        assert!((pane(white, Behind::Ground, 0.6).alpha() - 0.3).abs() < 0.01);
    }
}
