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
    };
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
    calendar = "calendar";
    captions = "captions";
    caret_down = "caret-down";
    check = "check";
    chevron_down = "chevron-down";
    chevron_left = "chevron-left";
    close = "close";
    code = "file-code";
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
    film = "film";
    folder = "folder";
    folder_open = "folder-open";
    font = "font";
    grid = "grid";
    hard_drive = "hard-drive";
    history = "history";
    home = "house";
    image = "image";
    image_file = "file-image";
    info = "circle-info";
    key = "key";
    link = "link";
    list = "list-unordered";
    mail = "mail";
    menu = "menu";
    mobile = "mobile";
    more = "more-vertical";
    music = "music-note";
    network = "network";
    paste = "paste";
    pdf = "file-pdf";
    play = "circle-play";
    presentation = "file-presentation";
    rows = "rows";
    sd_card = "sd-card";
    search = "search";
    select_all = "square-dashed";
    settings = "settings";
    spreadsheet = "file-spreadsheet";
    star = "star";
    tab = "window";
    terminal = "terminal";
    text = "file-text";
    trash = "trash";
    trash_forever = "trash-close";
    usb = "usb";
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
