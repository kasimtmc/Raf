//! How a folder is drawn when the user customized it (its menu's Customize): a color of its own, an icon of its own,
//! kept in Raf's own settings by the folder's path (not in the folder: a phone's folders and other file managers stay
//! as they are).

use kompoz::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The colors a folder can be given, by the names they are kept under.
pub const COLORS: [(&str, u32); 9] = [
    ("red", 0xFFE5484D),
    ("orange", 0xFFF76B15),
    ("yellow", 0xFFE2A336),
    ("green", 0xFF30A46C),
    ("teal", 0xFF12A594),
    ("blue", 0xFF0090FF),
    ("purple", 0xFF8E4EC6),
    ("pink", 0xFFD6409F),
    ("gray", 0xFF8B8D98),
];

/// The icons a folder can be given, by the names they are kept under.
pub const ICONS: [&str; 16] = [
    "star", "heart", "briefcase", "code", "camera", "music", "image", "film", "book", "download", "gamepad", "globe",
    "lock", "cloud", "home", "user",
];

/// A folder's own look: its color, its icon (none: the theme's, the folder's).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub color: Option<&'static str>,
    pub icon: Option<&'static str>,
}

impl Look {
    pub fn is_plain(&self) -> bool {
        self.color.is_none() && self.icon.is_none()
    }

    /// Its color, if it has one.
    pub fn tint(&self) -> Option<Color> {
        self.color.and_then(color_of)
    }

    /// Its icon, if it has one.
    pub fn vector(&self) -> Option<ImageVector> {
        self.icon.and_then(icon_of)
    }
}

/// The color kept under `name`.
pub fn color_of(name: &str) -> Option<Color> {
    COLORS.iter().find(|(n, _)| *n == name).map(|(_, argb)| Color::from_argb(*argb))
}

/// The folder icon kept under `name`: a folder with that icon on it.
pub fn icon_of(name: &str) -> Option<ImageVector> {
    crate::icons::badged_folder(match name {
        "music" => "music-note",
        "home" => "house",
        other => ICONS.iter().copied().find(|n| *n == other)?,
    })
}

/// The folders customized, as the rows see them, and how to change one.
#[derive(Clone)]
pub(crate) struct Looks {
    pub(crate) map: Rc<HashMap<PathBuf, Look>>,
    pub(crate) set: Rc<dyn Fn(PathBuf, Look)>,
}

impl Looks {
    pub(crate) fn of(&self, path: &Path) -> Look {
        self.map.get(path).copied().unwrap_or_default()
    }

    /// A folder renamed or moved from `from` to `to`: its look, and those of the folders in it, follow it.
    pub(crate) fn moved(&self, from: &Path, to: &Path) {
        let followed: Vec<(PathBuf, Look)> = self.map.iter().filter(|(p, _)| p.starts_with(from)).map(|(p, l)| (p.clone(), *l)).collect();
        for (path, look) in followed {
            let Ok(rest) = path.strip_prefix(from) else { continue };
            (self.set)(path.clone(), Look::default());
            (self.set)(to.join(rest), look);
        }
    }
}

/// The looks as kept: each folder's path, color and icon parted by U+001F, the folders by NUL.
pub fn text_of(looks: &[(PathBuf, Look)]) -> String {
    looks
        .iter()
        .filter(|(_, l)| !l.is_plain())
        .filter_map(|(p, l)| Some(format!("{}\u{1f}{}\u{1f}{}", p.to_str()?, l.color.unwrap_or(""), l.icon.unwrap_or(""))))
        .collect::<Vec<_>>()
        .join("\0")
}

/// [`text_of`]'s looks read back (names not known any more left out).
pub fn looks_of(text: &str) -> Vec<(PathBuf, Look)> {
    text.split('\0')
        .filter_map(|one| {
            let mut parts = one.split('\u{1f}');
            let (path, color, icon) = (parts.next()?, parts.next()?, parts.next()?);
            let color = COLORS.iter().map(|(n, _)| *n).find(|n| *n == color);
            let icon = ICONS.iter().copied().find(|n| *n == icon);
            let look = Look { color, icon };
            (!path.is_empty() && !look.is_plain()).then(|| (PathBuf::from(path), look))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_go_through_their_text_as_they_were() {
        let looks = vec![
            (PathBuf::from("/home/k/Müzik"), Look { color: Some("purple"), icon: Some("music") }),
            (PathBuf::from("/home/k/İş"), Look { color: None, icon: Some("briefcase") }),
            (PathBuf::from("/home/k/Kırmızı"), Look { color: Some("red"), icon: None }),
        ];
        assert_eq!(looks_of(&text_of(&looks)), looks);
        assert_eq!(looks_of(""), vec![]);
        assert_eq!(looks_of("/a\u{1f}nope\u{1f}nope"), vec![]);
    }

    #[test]
    fn every_icon_and_color_kept_is_drawn() {
        assert!(ICONS.iter().all(|n| icon_of(n).is_some()));
        assert!(COLORS.iter().all(|(n, _)| color_of(n).is_some()));
    }
}
