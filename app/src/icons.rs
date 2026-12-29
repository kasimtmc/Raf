//! Raf's icons: coolicons' bulk-round style (MIT, Kryston Schwarze: its licence beside them in `app/icons/coolicons/`),
//! as every plyGround app draws them. Each is a 24 × 24 picture in one colour, its body at 40 % of it and its details
//! whole, tinted with the colour it is drawn in (the theme's, or a file type's). The SVGs are kept as they came; their
//! paths are read into an [`ImageVector`] the first time one is drawn, and kept.

use kompoz::graphics::vector::{ImageVectorBuilder, add_path_nodes};
use kompoz::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    /// The icons read so far, by name.
    static READ: RefCell<HashMap<&'static str, ImageVector>> = RefCell::new(HashMap::new());
}

/// The paths of an SVG (`<path … d="…"/>`), each with its alpha: 0.4 for a body (`fill-opacity=".4"`), else 1.
fn paths_of(svg: &str) -> Vec<(f32, String)> {
    svg.split("<path").skip(1).filter_map(|path| {
        let tag = &path[..path.find('>')?];
        let d = tag.split(" d=\"").nth(1)?.split('"').next()?;
        let alpha = tag
            .split("fill-opacity=\"")
            .nth(1)
            .and_then(|o| o.split('"').next()?.parse::<f32>().ok())
            .unwrap_or(1.0);
        Some((alpha, d.to_string()))
    })
    .collect()
}

/// The icon `name`, of the SVG `svg`: read once.
fn icon(name: &'static str, svg: &'static str) -> ImageVector {
    READ.with(|read| {
        read.borrow_mut()
            .entry(name)
            .or_insert_with(|| {
                let mut builder = ImageVectorBuilder::new(24.dp(), 24.dp(), 24.0, 24.0);
                for (alpha, d) in paths_of(svg) {
                    named_args!(builder.add_path(add_path_nodes(&d), fill = Some(SolidColor(Color::Black)), fill_alpha = alpha));
                }
                builder.build()
            })
            .clone()
    })
}

macro_rules! icons {
    ($($(#[$doc:meta])* $fun:ident = $file:literal;)*) => {
        $(
            $(#[$doc])*
            pub fn $fun() -> ImageVector {
                icon($file, include_str!(concat!("../icons/coolicons/", $file, ".svg")))
            }
        )*

        /// The SVG of the icon kept as `file`.
        fn svg_of(file: &str) -> Option<&'static str> {
            match file {
                $($file => Some(include_str!(concat!("../icons/coolicons/", $file, ".svg"))),)*
                _ => None,
            }
        }
    };
}

thread_local! {
    /// The folders with an icon on them made so far, by the icon's file.
    static BADGED: RefCell<HashMap<&'static str, ImageVector>> = RefCell::new(HashMap::new());
}

/// A folder with the icon kept as `file` on it, half as big, on its body (a folder given an icon of its own: still a
/// folder); none for an icon not kept.
pub fn badged_folder(file: &'static str) -> Option<ImageVector> {
    let badge = svg_of(file)?;
    let folder = svg_of("folder")?;
    Some(BADGED.with(|made| {
        made.borrow_mut()
            .entry(file)
            .or_insert_with(|| {
                let mut builder = ImageVectorBuilder::new(24.dp(), 24.dp(), 24.0, 24.0);
                for (alpha, d) in paths_of(folder) {
                    named_args!(builder.add_path(add_path_nodes(&d), fill = Some(SolidColor(Color::Black)), fill_alpha = alpha));
                }
                // (on the folder's body, below its tab: 6 to 18 across, 8.5 to 20.5 down)
                named_args!(builder.add_group(pivot_x = 12.0, pivot_y = 12.0, scale_x = 0.5, scale_y = 0.5, translation_y = 2.5));
                for (alpha, d) in paths_of(badge) {
                    named_args!(builder.add_path(add_path_nodes(&d), fill = Some(SolidColor(Color::Black)), fill_alpha = alpha.max(0.85)));
                }
                builder.clear_group();
                builder.build()
            })
            .clone()
    }))
}

icons! {
    add = "plus";
    android = "android";
    archive = "file-zip";
    arrow_back = "arrow-left";
    arrow_forward = "arrow-right";
    arrow_up = "arrow-up";
    audio = "file-music-note";
    book = "book";
    box_3d = "box";
    briefcase = "briefcase";
    calendar = "calendar";
    camera = "camera";
    captions = "captions";
    caret_down = "caret-down";
    check = "check";
    chevron_down = "chevron-down";
    chevron_left = "chevron-left";
    chevron_right = "chevron-right";
    close = "close";
    cloud = "cloud";
    code = "file-code";
    code_brackets = "code";
    contacts = "contacts";
    copy = "copy";
    copy_check = "copy-check";
    cut = "scissors";
    database = "database";
    desktop = "desktop";
    document = "file-doc";
    download = "download";
    external = "external-link";
    file = "file";
    file_plus = "file-plus";
    film = "film";
    folder = "folder";
    folder_open = "folder-open";
    folder_plus = "folder-plus";
    font = "font";
    gamepad = "gamepad";
    globe = "globe";
    grid = "grid";
    hard_drive = "hard-drive";
    heart = "heart";
    history = "history";
    home = "house";
    image = "image";
    image_file = "file-image";
    info = "circle-info";
    key = "key";
    link = "link";
    list = "list-unordered";
    lock = "lock";
    mail = "mail";
    menu = "menu";
    mobile = "mobile";
    more = "more-vertical";
    music = "music-note";
    network = "network";
    palette = "palette";
    paste = "paste";
    pdf = "file-pdf";
    pencil = "pencil";
    play = "circle-play";
    presentation = "file-presentation";
    rows = "rows";
    sd_card = "sd-card";
    search = "search";
    select_all = "square-dashed";
    settings = "settings";
    sparkles = "sparkles";
    spreadsheet = "file-spreadsheet";
    star = "star";
    swatches = "swatches";
    tab = "window";
    terminal = "terminal";
    text = "file-text";
    trash = "trash";
    trash_forever = "trash-close";
    usb = "usb";
    user = "user";
    video = "file-play";
    vinyl = "vinyl";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_is_at_forty_percent_and_its_details_whole() {
        let svg = r#"<svg><g fill="currentColor"><path fill-opacity=".4" d="M1 1h2"/><path d="M3 3h4Z"/></g></svg>"#;
        assert_eq!(paths_of(svg), [(0.4, "M1 1h2".to_string()), (1.0, "M3 3h4Z".to_string())]);
    }

    #[test]
    fn every_icon_kept_has_paths() {
        for svg in [include_str!("../icons/coolicons/folder.svg"), include_str!("../icons/coolicons/file-pdf.svg")] {
            let paths = paths_of(svg);
            assert!(!paths.is_empty() && paths.iter().all(|(_, d)| d.starts_with('M') || d.starts_with('m')));
        }
    }
}
