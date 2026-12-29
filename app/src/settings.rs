//! What Raf keeps across restarts, in the app's preferences store (`settings`): the bookmarks, the folders' own colors
//! and icons (`looks`), the folders picked in
//! the system's picker (on a phone, those of its storage as the accesses the picker gave), how folders are shown (hidden files, the order), and on a wide screen the view (list,
//! details or grid), the details panel and whether the places are narrowed, and the Settings page's theme and
//! whether Delete asks before the trash.
//!
//! Lists of paths are kept as one string, the paths parted by NUL (a character no path has), in their order.

use crate::tabs::ViewMode;
use kompoz::prelude::*;
use raf_vfs::{Sort, SortKey};
use std::path::PathBuf;

/// The settings, as Raf has them.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub bookmarks: Vec<PathBuf>,
    /// The folders given a color or an icon of their own (`looks`).
    pub looks: Vec<(PathBuf, crate::looks::Look)>,
    pub picked: Vec<PathBuf>,
    /// The accesses to folders of the phone's storage picked (their trees' URIs).
    pub grants: Vec<String>,
    pub show_hidden: bool,
    pub sort: Sort,
    pub mode: ViewMode,
    pub details: bool,
    pub places_open: bool,
    /// The places' width (dp) as last dragged; none: as wide as the window makes them.
    pub places_width: Option<f32>,
    /// What the Settings page sets besides the view: the theme, asking before the trash.
    pub prefs: Prefs,
}

/// The theme: the system's (light or dark as it is), or always light or dark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// The language Raf shows itself in: the system's (Turkish where it is Turkish, else English), or always Turkish
/// or English.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    System,
    Turkish,
    English,
}

impl Language {
    /// Its language code; none: the system's.
    pub fn code(self) -> Option<&'static str> {
        match self {
            Language::System => None,
            Language::Turkish => Some("tr"),
            Language::English => Some("en"),
        }
    }
}

/// The Settings page's own choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub theme: Theme,
    pub language: Language,
    /// The colors taken from the wallpaper (where the system lets them be read; else its accent's), not Raf's own.
    pub wallpaper: bool,
    /// Delete asks before it puts the selected entries in the trash.
    pub ask_trash: bool,
    /// Raf looks for its own updates by itself (`updates`).
    pub auto_update: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { theme: Theme::System, language: Language::System, wallpaper: true, ask_trash: false, auto_update: true }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            bookmarks: Vec::new(),
            looks: Vec::new(),
            picked: Vec::new(),
            grants: Vec::new(),
            show_hidden: false,
            sort: Sort::default(),
            mode: ViewMode::default(),
            details: false,
            places_open: true,
            places_width: None,
            prefs: Prefs::default(),
        }
    }
}

/// The store's name: its file `settings.preferences_pb` in the app's stores' folder.
pub const STORE: &str = "settings";

const BOOKMARKS: &str = "bookmarks";
const LOOKS: &str = "folder_looks";
const PICKED: &str = "picked";
const GRANTS: &str = "grants";
const SHOW_HIDDEN: &str = "show_hidden";
const SORT_KEY: &str = "sort_key";
const SORT_DESCENDING: &str = "sort_descending";
const SORT_DIRS_FIRST: &str = "sort_dirs_first";
const VIEW: &str = "view";
const DETAILS: &str = "details_panel";
const PLACES_OPEN: &str = "places_open";
const PLACES_WIDTH: &str = "places_width";
const THEME: &str = "theme";
const LANGUAGE: &str = "language";
const ASK_TRASH: &str = "ask_trash";
const AUTO_UPDATE: &str = "update_check";
const WALLPAPER: &str = "wallpaper_colors";

/// The settings in `prefs`; what isn't there, its default.
pub fn read(prefs: &Preferences) -> Settings {
    let d = Settings::default();
    let flag = |name: &str, default: bool| prefs.get(&boolean_preferences_key(name)).unwrap_or(default);
    let text = |name: &str| prefs.get(&string_preferences_key(name));
    let paths = |name: &str| text(name).map(|t| paths_of(&t)).unwrap_or_default();
    Settings {
        bookmarks: paths(BOOKMARKS),
        looks: text(LOOKS).map(|t| crate::looks::looks_of(&t)).unwrap_or_default(),
        picked: paths(PICKED),
        grants: text(GRANTS).map(|t| t.split('\0').filter(|u| !u.is_empty()).map(str::to_string).collect()).unwrap_or_default(),
        show_hidden: flag(SHOW_HIDDEN, d.show_hidden),
        sort: Sort {
            key: text(SORT_KEY).and_then(|t| sort_key_of(&t)).unwrap_or(d.sort.key),
            descending: flag(SORT_DESCENDING, d.sort.descending),
            dirs_first: flag(SORT_DIRS_FIRST, d.sort.dirs_first),
        },
        mode: text(VIEW).and_then(|t| mode_of(&t)).unwrap_or(d.mode),
        details: flag(DETAILS, d.details),
        places_open: flag(PLACES_OPEN, d.places_open),
        // (0: none dragged)
        places_width: prefs.get(&float_preferences_key(PLACES_WIDTH)).filter(|w| *w > 0.0),
        prefs: Prefs {
            theme: text(THEME).and_then(|t| theme_of(&t)).unwrap_or(d.prefs.theme),
            language: text(LANGUAGE).and_then(|t| language_of(&t)).unwrap_or(d.prefs.language),
            wallpaper: flag(WALLPAPER, d.prefs.wallpaper),
            ask_trash: flag(ASK_TRASH, d.prefs.ask_trash),
            auto_update: flag(AUTO_UPDATE, d.prefs.auto_update),
        },
    }
}

/// `settings` written into `prefs`.
pub fn write(settings: &Settings, prefs: &mut MutablePreferences) {
    prefs.set(&float_preferences_key(PLACES_WIDTH), settings.places_width.unwrap_or(0.0));
    let mut flag = |name: &str, on: bool| prefs.set(&boolean_preferences_key(name), on);
    flag(SHOW_HIDDEN, settings.show_hidden);
    flag(SORT_DESCENDING, settings.sort.descending);
    flag(SORT_DIRS_FIRST, settings.sort.dirs_first);
    flag(DETAILS, settings.details);
    flag(PLACES_OPEN, settings.places_open);
    flag(ASK_TRASH, settings.prefs.ask_trash);
    flag(AUTO_UPDATE, settings.prefs.auto_update);
    flag(WALLPAPER, settings.prefs.wallpaper);
    let mut text = |name: &str, value: String| prefs.set(&string_preferences_key(name), value);
    text(BOOKMARKS, text_of(&settings.bookmarks));
    text(LOOKS, crate::looks::text_of(&settings.looks));
    text(PICKED, text_of(&settings.picked));
    text(GRANTS, settings.grants.join("\0"));
    text(SORT_KEY, sort_key_name(settings.sort.key).to_string());
    text(VIEW, mode_name(settings.mode).to_string());
    text(THEME, theme_name(settings.prefs.theme).to_string());
    text(LANGUAGE, settings.prefs.language.code().unwrap_or("system").to_string());
}

fn theme_name(theme: Theme) -> &'static str {
    match theme {
        Theme::System => "system",
        Theme::Light => "light",
        Theme::Dark => "dark",
    }
}

fn language_of(name: &str) -> Option<Language> {
    [Language::System, Language::Turkish, Language::English].into_iter().find(|l| l.code().unwrap_or("system") == name)
}

fn theme_of(name: &str) -> Option<Theme> {
    [Theme::System, Theme::Light, Theme::Dark].into_iter().find(|t| theme_name(*t) == name)
}

/// Paths as one string (those that aren't text left out: a store's strings are).
fn text_of(paths: &[PathBuf]) -> String {
    paths.iter().filter_map(|p| p.to_str()).collect::<Vec<_>>().join("\0")
}

fn paths_of(text: &str) -> Vec<PathBuf> {
    text.split('\0').filter(|p| !p.is_empty()).map(PathBuf::from).collect()
}

fn sort_key_name(key: SortKey) -> &'static str {
    match key {
        SortKey::Name => "name",
        SortKey::Size => "size",
        SortKey::Modified => "modified",
        SortKey::Extension => "extension",
    }
}

fn sort_key_of(name: &str) -> Option<SortKey> {
    [SortKey::Name, SortKey::Size, SortKey::Modified, SortKey::Extension].into_iter().find(|k| sort_key_name(*k) == name)
}

fn mode_name(mode: ViewMode) -> &'static str {
    match mode {
        ViewMode::List => "list",
        ViewMode::Details => "details",
        ViewMode::Grid => "grid",
    }
}

fn mode_of(name: &str) -> Option<ViewMode> {
    [ViewMode::List, ViewMode::Details, ViewMode::Grid].into_iter().find(|m| mode_name(*m) == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_go_through_the_store_as_they_were() {
        let settings = Settings {
            bookmarks: vec![PathBuf::from("/home/k/Belgeler"), PathBuf::from("/home/k/Müzik/Eski şarkılar")],
            looks: vec![(PathBuf::from("/home/k/Müzik"), crate::looks::Look { color: Some("purple"), icon: Some("music") })],
            picked: vec![PathBuf::from("content://com.google.android.apps.docs.storage/tree/acc%3D1")],
            grants: vec!["content://com.android.externalstorage.documents/tree/primary%3ADCIM".to_string()],
            show_hidden: true,
            sort: Sort { key: SortKey::Modified, descending: true, dirs_first: false },
            mode: ViewMode::Grid,
            details: true,
            places_open: false,
            places_width: Some(312.0),
            prefs: Prefs { theme: Theme::Dark, language: Language::English, wallpaper: false, ask_trash: true, auto_update: false },
        };
        let mut prefs = empty_preferences().to_mutable_preferences();
        write(&settings, &mut prefs);
        assert_eq!(read(&prefs.to_preferences()), settings);
    }

    #[test]
    fn nothing_kept_is_the_defaults() {
        assert_eq!(read(&empty_preferences()), Settings::default());
    }
}
