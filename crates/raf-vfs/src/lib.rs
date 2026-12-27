//! Raf's locations. For now the local file system: a folder's entries ([`list_dir`]) and the order they are shown
//! in ([`sort_entries`]). Other locations (archives, network, Konrul's devices) come in later phases.

use std::cmp::Ordering;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

mod natural;
pub mod search;
pub use natural::natural_cmp;

/// What an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dir,
    File,
    /// A symbolic link; `to_dir` when it leads to a folder (such a link opens like one).
    Link { to_dir: bool },
    /// A device, socket or pipe.
    Other,
}

/// One entry of a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub kind: Kind,
    /// Bytes (a folder's own entry size, not its contents').
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// When it was made, where the file system keeps it.
    pub created: Option<SystemTime>,
    /// A dot file, or (Windows) one with the hidden attribute.
    pub hidden: bool,
}

impl Entry {
    /// Opens like a folder: a folder, or a link to one.
    pub fn is_dir_like(&self) -> bool {
        matches!(self.kind, Kind::Dir | Kind::Link { to_dir: true })
    }

    /// The name's extension, lowercase, without its dot (none for folders and for `.bashrc`-like names).
    pub fn extension(&self) -> Option<String> {
        if self.is_dir_like() {
            return None;
        }
        let dot = self.name.rfind('.')?;
        (dot > 0 && dot + 1 < self.name.len()).then(|| self.name[dot + 1..].to_lowercase())
    }
}

/// A folder's entries, in no particular order. An entry whose details can't be read is still listed, as
/// [`Kind::Other`] of size 0.
pub fn list_dir(path: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in fs::read_dir(path)? {
        let Ok(item) = item else { continue };
        let name = item.file_name().to_string_lossy().into_owned();
        entries.push(entry_named(name, item.path()));
    }
    Ok(entries)
}

/// The entry of one path (a folder shown at the top of a tree, say); its name is the path's last part, or the whole
/// path for a root such as `/`.
pub fn entry_of(path: &Path) -> Entry {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
    entry_named(name, path.to_path_buf())
}

fn entry_named(name: String, path: PathBuf) -> Entry {
    let meta = fs::symlink_metadata(&path);
    let created = meta.as_ref().ok().and_then(|m| m.created().ok());
    let (kind, size, modified) = match &meta {
        Ok(m) if m.file_type().is_symlink() => {
            let to_dir = fs::metadata(&path).map(|t| t.is_dir()).unwrap_or(false);
            (Kind::Link { to_dir }, m.len(), m.modified().ok())
        }
        Ok(m) if m.is_dir() => (Kind::Dir, m.len(), m.modified().ok()),
        Ok(m) if m.is_file() => (Kind::File, m.len(), m.modified().ok()),
        Ok(m) => (Kind::Other, m.len(), m.modified().ok()),
        Err(_) => (Kind::Other, 0, None),
    };
    let hidden = name.starts_with('.') || meta.as_ref().map(hidden_attribute).unwrap_or(false);
    Entry { name, path, kind, size, modified, created, hidden }
}

#[cfg(windows)]
fn hidden_attribute(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}

#[cfg(not(windows))]
fn hidden_attribute(_: &fs::Metadata) -> bool {
    false
}

/// What entries are ordered by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Name,
    Size,
    Modified,
    Extension,
}

/// The order a folder's entries are shown in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub key: SortKey,
    pub descending: bool,
    /// Folders (and links to folders) before files, whatever the key.
    pub dirs_first: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Sort { key: SortKey::Name, descending: false, dirs_first: true }
    }
}

/// Sorts entries by `sort`. Ties are broken by name (natural order: "file2" before "file10", case ignored), so the
/// order is always the same.
pub fn sort_entries(entries: &mut [Entry], sort: Sort) {
    entries.sort_by(|a, b| {
        if sort.dirs_first {
            match (a.is_dir_like(), b.is_dir_like()) {
                (true, false) => return Ordering::Less,
                (false, true) => return Ordering::Greater,
                _ => {}
            }
        }
        let by_key = match sort.key {
            SortKey::Name => Ordering::Equal,
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Modified => a.modified.cmp(&b.modified),
            SortKey::Extension => a.extension().cmp(&b.extension()),
        };
        let ordered = by_key.then_with(|| natural_cmp(&a.name, &b.name));
        if sort.descending { ordered.reverse() } else { ordered }
    });
}

/// The entries shown: hidden ones only when `show_hidden`.
pub fn visible(entries: Vec<Entry>, show_hidden: bool) -> Vec<Entry> {
    if show_hidden { entries } else { entries.into_iter().filter(|e| !e.hidden).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering as AtomicOrdering};

    /// A fresh, empty folder under the system's temporary folder, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> TempDir {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let n = NEXT.fetch_add(1, AtomicOrdering::Relaxed);
            let dir = std::env::temp_dir().join(format!("raf-vfs-test-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    fn entry(name: &str, kind: Kind, size: u64) -> Entry {
        Entry { name: name.into(), path: PathBuf::from(name), kind, size, modified: None, created: None, hidden: name.starts_with('.') }
    }

    #[test]
    fn lists_files_folders_and_hidden_entries() {
        let dir = TempDir::new();
        fs::create_dir(dir.0.join("Docs")).unwrap();
        fs::write(dir.0.join("a.txt"), b"hello").unwrap();
        fs::write(dir.0.join(".hidden"), b"").unwrap();

        let mut entries = list_dir(&dir.0).unwrap();
        sort_entries(&mut entries, Sort::default());

        assert_eq!(names(&entries), ["Docs", ".hidden", "a.txt"]);
        assert_eq!(entries[0].kind, Kind::Dir);
        assert_eq!(entries[2].kind, Kind::File);
        assert_eq!(entries[2].size, 5);
        assert_eq!(entries[2].path, dir.0.join("a.txt"));
        assert!(entries[1].hidden && !entries[2].hidden);
        assert!(entries[2].modified.is_some());
    }

    #[cfg(unix)]
    #[test]
    fn links_to_folders_open_like_folders() {
        let dir = TempDir::new();
        fs::create_dir(dir.0.join("real")).unwrap();
        fs::write(dir.0.join("file"), b"").unwrap();
        std::os::unix::fs::symlink(dir.0.join("real"), dir.0.join("to-real")).unwrap();
        std::os::unix::fs::symlink(dir.0.join("file"), dir.0.join("to-file")).unwrap();
        std::os::unix::fs::symlink(dir.0.join("gone"), dir.0.join("broken")).unwrap();

        let mut entries = list_dir(&dir.0).unwrap();
        sort_entries(&mut entries, Sort::default());

        assert_eq!(names(&entries), ["real", "to-real", "broken", "file", "to-file"]);
        assert_eq!(entries[1].kind, Kind::Link { to_dir: true });
        assert_eq!(entries[2].kind, Kind::Link { to_dir: false });
        assert_eq!(entries[4].kind, Kind::Link { to_dir: false });
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        let dir = TempDir::new();
        assert!(list_dir(&dir.0.join("nope")).is_err());
    }

    #[test]
    fn hidden_entries_are_left_out_unless_asked_for() {
        let entries = vec![entry(".config", Kind::Dir, 0), entry("b", Kind::File, 0)];
        assert_eq!(names(&visible(entries.clone(), false)), ["b"]);
        assert_eq!(names(&visible(entries, true)), [".config", "b"]);
    }

    #[test]
    fn sorts_by_size_and_extension_with_folders_first() {
        let mut entries = vec![
            entry("big.zip", Kind::File, 900),
            entry("small.txt", Kind::File, 10),
            entry("Music", Kind::Dir, 4096),
            entry("mid.TXT", Kind::File, 50),
        ];
        sort_entries(&mut entries, Sort { key: SortKey::Size, descending: false, dirs_first: true });
        assert_eq!(names(&entries), ["Music", "small.txt", "mid.TXT", "big.zip"]);

        sort_entries(&mut entries, Sort { key: SortKey::Size, descending: true, dirs_first: false });
        assert_eq!(names(&entries), ["Music", "big.zip", "mid.TXT", "small.txt"]);

        sort_entries(&mut entries, Sort { key: SortKey::Extension, descending: false, dirs_first: true });
        assert_eq!(names(&entries), ["Music", "mid.TXT", "small.txt", "big.zip"]);
    }

    #[test]
    fn extensions_ignore_leading_dots_and_folders() {
        assert_eq!(entry("Photo.JPG", Kind::File, 0).extension().as_deref(), Some("jpg"));
        assert_eq!(entry(".bashrc", Kind::File, 0).extension(), None);
        assert_eq!(entry("trailing.", Kind::File, 0).extension(), None);
        assert_eq!(entry("my.folder", Kind::Dir, 0).extension(), None);
    }
}
