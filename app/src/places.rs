//! The places Raf goes to (the home folder, bookmarks, picked folders, the storage volumes) and how a folder's
//! entries are read and shown. Kept apart from the UI so it is tested without a screen.

use kompoz::storage_volumes::StorageVolume;
use raf_vfs::{Entry, Sort, entry_of, list_dir, sort_entries, visible};
use std::path::{Path, PathBuf};

/// What a place is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopKind {
    /// A folder the user bookmarked.
    Bookmark,
    /// A folder picked in the system's picker (on a phone without all files access).
    Picked,
    Home,
    Internal,
    SdCard,
    Usb,
    Network,
    Optical,
    Other,
    /// The trash (a place of the wide layout, not a tree's top).
    Trash,
    /// The files used lately (a place of the wide layout, not a tree's top).
    Recent,
    /// The Settings page (a place of the wide layout, not a tree's top).
    Settings,
    /// A phone paired with Konrul: the folder it shares.
    Phone,
    /// A computer paired with Konrul: the folder it shares.
    Computer,
}

/// A top of the tree: a folder the tree starts from, under its own name.
#[derive(Clone, Debug, PartialEq)]
pub struct Top {
    pub path: PathBuf,
    /// As the system names it ("Internal storage", a drive's label), or the home folder's name.
    pub label: String,
    pub kind: TopKind,
    /// Free and total bytes, where known.
    pub space: Option<(u64, u64)>,
    /// The storage volume it is, for what can be done to it (mounted, unmounted, ejected, unlocked).
    pub volume: Option<StorageVolume>,
}

/// The start of the path of a volume that isn't mounted (it has no folder yet): its id after it.
pub const UNMOUNTED: &str = "raf-volume:";

/// The volume an unmounted volume's path names, by its id.
pub fn unmounted_id(path: &Path) -> Option<&str> {
    path.to_str()?.strip_prefix(UNMOUNTED)
}

/// A folder's entries, as they are now: a path's, one in a folder picked in the system's picker through its access,
/// or a picked folder's that isn't on the phone's storage; the system's message where it can't be read.
pub fn list_folder(path: &Path) -> Result<Vec<Entry>, String> {
    if crate::konrul::is_remote(path) {
        return crate::konrul::list(path);
    }
    if let Some(entries) = crate::content::list_granted(path) {
        Ok(entries)
    } else if crate::content::is_content(path) {
        Ok(crate::content::list(path))
    } else {
        list_dir(path).map_err(|e| e.to_string())
    }
}

/// What a folder shows of its entries: hidden ones or not, in `sort`'s order.
pub fn shown(entries: &[Entry], show_hidden: bool, sort: Sort) -> Vec<Entry> {
    let mut shown = visible(entries.to_vec(), show_hidden);
    sort_entries(&mut shown, sort);
    shown
}

/// A top for a plain folder, under its own name (a test's, a folder given on the command line).
pub fn folder_top(path: PathBuf, kind: TopKind) -> Top {
    let label = entry_of(&path).name;
    Top { path, label, kind, space: None, volume: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use raf_vfs::{Kind, SortKey};

    fn entry(name: &str, kind: Kind, hidden: bool) -> Entry {
        Entry { name: name.to_string(), path: PathBuf::from(name), kind, size: 0, modified: None, created: None, hidden }
    }

    #[test]
    fn a_folder_shows_its_entries_in_order_hidden_ones_when_asked() {
        let entries = [entry("b", Kind::File, false), entry(".a", Kind::File, true), entry("c", Kind::Dir, false)];
        let sort = Sort { key: SortKey::Name, descending: false, dirs_first: true };
        let names = |show: bool| shown(&entries, show, sort).into_iter().map(|e| e.name).collect::<Vec<_>>();
        assert_eq!(names(false), ["c", "b"]);
        assert_eq!(names(true), ["c", ".a", "b"]);
    }
}
