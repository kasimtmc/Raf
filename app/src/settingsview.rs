//! The Settings page: how folders are shown, the theme, deleting, and about Raf. On a wide screen a tab shows it
//! (its place at the bottom of the places); on a phone the top bar's menu opens it over the panes.

use crate::Res;
use crate::settings::{Language, Prefs, Theme};
use crate::tabs::ViewMode;
use kompoz::prelude::*;
use raf_vfs::Sort;
use std::path::Path;
use std::rc::Rc;

/// The tabs' view as the page shows it, and what sets it.
type ModeChoice = (ViewMode, Rc<dyn Fn(ViewMode)>);

/// A choice's option: its label, whether it is the one chosen, what choosing it does.
type Pick = (String, bool, Rc<dyn Fn()>);

/// The path a tab is at while it shows the Settings page.
pub const PLACE: &str = "raf:settings";

/// Whether `path` is the Settings page's place.
pub fn is_place(path: &Path) -> bool {
    path == Path::new(PLACE)
}

/// Raf's source code, shown under About.
/// The icons' licence (coolicons, MIT), carried in the app as it asks.
const ICONS_LICENSE: &str = include_str!("../icons/coolicons/LICENSE");

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The page: `view` sets hidden files and the order, as the menus do; `mode` (on a wide screen) the tabs' view.
#[kompozable]
pub fn SettingsPage(
    show_hidden: bool,
    sort: Sort,
    set_view: Rc<dyn Fn(bool, Sort)>,
    mode: Option<ModeChoice>,
    prefs: MutableState<Prefs>,
) {
    let scroll = remember_scroll_state();
    let now = prefs.get();
    Column(
        modifier = Modifier.fill_max_size().vertical_scroll(&scroll).padding_sides(start = 24.dp(), end = 24.dp(), bottom = 24.dp()),
        content = move || {
            // (folders)
            Section(string_resource(Res::string::settings_folders()));
            let flip_hidden = { let set_view = set_view.clone(); Rc::new(move || set_view(!show_hidden, sort)) as Rc<dyn Fn()> };
            SwitchLine(string_resource(Res::string::show_hidden()), None, show_hidden, flip_hidden);
            let flip_first = { let set_view = set_view.clone(); Rc::new(move || set_view(show_hidden, Sort { dirs_first: !sort.dirs_first, ..sort })) as Rc<dyn Fn()> };
            SwitchLine(string_resource(Res::string::dirs_first()), None, sort.dirs_first, flip_first);
            if let Some((mode, set_mode)) = mode.clone() {
                Choice(
                    string_resource(Res::string::settings_view()),
                    vec![
                        (string_resource(Res::string::view_list()), mode == ViewMode::List, { let s = set_mode.clone(); Rc::new(move || s(ViewMode::List)) as Rc<dyn Fn()> }),
                        (string_resource(Res::string::view_details()), mode == ViewMode::Details, { let s = set_mode.clone(); Rc::new(move || s(ViewMode::Details)) as Rc<dyn Fn()> }),
                        (string_resource(Res::string::view_grid()), mode == ViewMode::Grid, { let s = set_mode.clone(); Rc::new(move || s(ViewMode::Grid)) as Rc<dyn Fn()> }),
                    ],
                );
            }
            // (theme)
            Section(string_resource(Res::string::settings_theme()));
            let theme = |t: Theme| {
                let prefs = prefs.clone();
                Rc::new(move || prefs.set(Prefs { theme: t, ..prefs.get() })) as Rc<dyn Fn()>
            };
            Choice(
                string_resource(Res::string::settings_theme_text()),
                vec![
                    (string_resource(Res::string::theme_system()), now.theme == Theme::System, theme(Theme::System)),
                    (string_resource(Res::string::theme_light()), now.theme == Theme::Light, theme(Theme::Light)),
                    (string_resource(Res::string::theme_dark()), now.theme == Theme::Dark, theme(Theme::Dark)),
                ],
            );
            let flip_wallpaper = { let prefs = prefs.clone(); Rc::new(move || prefs.set(Prefs { wallpaper: !now.wallpaper, ..now })) as Rc<dyn Fn()> };
            SwitchLine(
                string_resource(Res::string::settings_wallpaper()),
                Some(string_resource(Res::string::settings_wallpaper_text())),
                now.wallpaper,
                flip_wallpaper,
            );
            // (language)
            Section(string_resource(Res::string::settings_language()));
            let language = |l: Language| {
                let prefs = prefs.clone();
                Rc::new(move || prefs.set(Prefs { language: l, ..prefs.get() })) as Rc<dyn Fn()>
            };
            Choice(
                string_resource(Res::string::settings_language_text()),
                vec![
                    (string_resource(Res::string::language_system()), now.language == Language::System, language(Language::System)),
                    // (each language in its own words)
                    ("Türkçe".to_string(), now.language == Language::Turkish, language(Language::Turkish)),
                    ("English".to_string(), now.language == Language::English, language(Language::English)),
                ],
            );
            // (deleting: the phone has no trash yet, nor Delete)
            if !cfg!(target_os = "android") {
                Section(string_resource(Res::string::settings_delete()));
                let flip_ask = { let prefs = prefs.clone(); Rc::new(move || prefs.set(Prefs { ask_trash: !now.ask_trash, ..now })) as Rc<dyn Fn()> };
                SwitchLine(string_resource(Res::string::settings_ask_trash()), None, now.ask_trash, flip_ask);
                Text(
                    string_resource(Res::string::settings_shift_delete()),
                    style = MaterialTheme::typography().body_small,
                    color = MaterialTheme::color_scheme().on_surface_variant,
                    modifier = Modifier.padding_sides(top = 4.dp()),
                );
            }
            // (about)
            Section(string_resource(Res::string::settings_about()));
            Text(format!("{} {}", crate::TITLE, env!("CARGO_PKG_VERSION")), style = MaterialTheme::typography().body_large);
            Text(
                string_resource(Res::string::settings_license()),
                style = MaterialTheme::typography().body_medium,
                color = MaterialTheme::color_scheme().on_surface_variant,
                modifier = Modifier.padding_sides(top = 4.dp()),
            );
            let links = LocalUriHandler.current();
            TextButton(
                on_click = move || links.open_uri(REPOSITORY),
                modifier = Modifier.padding_sides(top = 4.dp()),
                content = || Text(REPOSITORY.trim_start_matches("https://").to_string()),
            );
            // (the icons' licence, which goes with every copy: its words shown here, in full on asking)
            Text(
                string_resource(Res::string::settings_icons()),
                style = MaterialTheme::typography().body_medium,
                color = MaterialTheme::color_scheme().on_surface_variant,
                modifier = Modifier.padding_sides(top = 8.dp()),
            );
            let shown = remember(|| mutable_state_of(false));
            let opener = shown.clone();
            TextButton(on_click = move || opener.set(true), content = || Text(string_resource(Res::string::settings_icons_license())));
            if shown.get() {
                let (closer, done) = (shown.clone(), shown.clone());
                let (glass, frost) = crate::look::dialog_glass();
                AlertDialog(
                    on_dismiss_request = move || closer.set(false),
                    confirm_button = move || {
                        let done = done.clone();
                        TextButton(on_click = move || done.set(false), content = || Text(string_resource(Res::string::ok())));
                    },
                    modifier = glass,
                    container_color = frost,
                    title = Some(Rc::new(|| Text("coolicons".to_string())) as Rc<dyn Fn()>),
                    text = Some(Rc::new(|| {
                        let scroll = remember_scroll_state();
                        Text(ICONS_LICENSE.to_string(), style = MaterialTheme::typography().body_small, modifier = Modifier.vertical_scroll(&scroll));
                    }) as Rc<dyn Fn()>),
                );
            }
        },
    );
}

/// A section's title, with room above it.
#[kompozable]
fn Section(title: String) {
    Text(
        title,
        style = MaterialTheme::typography().title_small,
        color = MaterialTheme::color_scheme().primary,
        modifier = Modifier.padding_sides(top = 24.dp(), bottom = 8.dp()),
    );
}

/// A line with a switch at its end; a click anywhere on it flips it.
#[kompozable]
fn SwitchLine(text: String, detail: Option<String>, on: bool, flip: Rc<dyn Fn()>) {
    let click = flip.clone();
    Row(
        modifier = Modifier.fill_max_width().clickable(on_click = move || click()).padding_hv(0.dp(), 8.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            Column(modifier = Modifier.weight(1.0), content = {
                let (text, detail) = (text.clone(), detail.clone());
                move || {
                    Text(text.clone(), style = MaterialTheme::typography().body_large);
                    if let Some(detail) = detail.clone() {
                        Text(detail, style = MaterialTheme::typography().body_small, color = MaterialTheme::color_scheme().on_surface_variant);
                    }
                }
            });
            let flip = flip.clone();
            Switch(on, Some(Rc::new(move |_: bool| flip()) as Rc<dyn Fn(bool)>));
        },
    );
}

/// A line naming a choice, the options under it as a row of segmented buttons, the chosen one marked.
#[kompozable]
fn Choice(text: String, options: Vec<Pick>) {
    Text(text, style = MaterialTheme::typography().body_large, modifier = Modifier.padding_sides(top = 8.dp(), bottom = 8.dp()));
    SingleChoiceSegmentedButtonRow(content = move |row: &SingleChoiceSegmentedButtonRowScope| {
        let count = options.len() as i32;
        for (index, (label, chosen, pick)) in options.iter().cloned().enumerate() {
            row.SegmentedButton(
                chosen,
                move || pick(),
                SegmentedButtonDefaults.item_shape(index as i32, count),
                label = move || Text(label.clone()),
            );
        }
    });
}
