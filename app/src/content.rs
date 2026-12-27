//! Folders reached through the system rather than by their paths: on Android, a folder picked in the system's
//! picker when Raf hasn't all files access. A folder of the phone's storage (Documents, a folder of the SD card) is
//! shown where it is in the tree, read through the picker's access; any other (a cloud's) is a top of its own.

use kompoz::filekit::{PlatformFile, is_content_uri};
use raf_vfs::{Entry, Kind};
use std::cell::RefCell;
use std::path::{Path, PathBuf};

/// The system's provider of the phone's storage (its shared storage, an SD card, a USB drive).
const STORAGE: &str = "content://com.android.externalstorage.documents";

/// A picked folder of the phone's storage: where it is, and the tree the picker gave access to.
#[derive(Clone, Debug, PartialEq)]
pub struct Grant {
    pub path: PathBuf,
    /// `content://…/tree/<its id>`
    tree: String,
    /// Its id (`primary:Documents`).
    id: String,
}

thread_local! {
    static GRANTS: RefCell<Vec<Grant>> = const { RefCell::new(Vec::new()) };
}

/// The picked folder `uri` (the picker's answer: its tree's root document) as a grant, if it is a folder of the
/// phone's storage; `shared` is the shared storage's path (`$EXTERNAL_STORAGE`).
pub fn grant_of(uri: &str, shared: &Path) -> Option<Grant> {
    let rest = uri.strip_prefix(STORAGE)?.strip_prefix("/tree/")?;
    let tree_id = rest.split('/').next()?;
    let id = decode(tree_id);
    let (volume, inside) = id.split_once(':')?;
    let root = if volume == "primary" { shared.to_path_buf() } else { Path::new("/storage").join(volume) };
    let path = if inside.is_empty() { root } else { root.join(inside) };
    Some(Grant { path, tree: format!("{STORAGE}/tree/{tree_id}"), id })
}

impl Grant {
    /// The document of `path`, a folder in it (or itself).
    fn document_of(&self, path: &Path) -> Option<String> {
        let inside = path.strip_prefix(&self.path).ok()?;
        let mut id = self.id.clone();
        for part in inside.components() {
            if !id.ends_with(':') {
                id.push('/');
            }
            id.push_str(&part.as_os_str().to_string_lossy());
        }
        Some(format!("{}/document/{}", self.tree, encode(&id)))
    }

    /// Its access kept after Raf ends (the tree's: what the picker gave).
    pub fn keep(&self) {
        PlatformFile::new(self.tree.clone()).bookmark_data();
    }
}

/// The picked folders' accesses, as the picker gave them (their trees' URIs: [`grant_of`] makes them again).
pub fn grant_uris() -> Vec<String> {
    GRANTS.with(|g| g.borrow().iter().map(|g| g.tree.clone()).collect())
}

/// Adds a picked folder: the folders under it are read through its access from now on.
pub fn add_grant(grant: Grant) {
    GRANTS.with(|g| {
        let mut g = g.borrow_mut();
        if !g.contains(&grant) {
            g.push(grant);
        }
    });
}

/// The entries of `path` if it is in a picked folder, read through the picker's access (by their paths: a child is
/// `path` joined with its name); none if it isn't.
pub fn list_granted(path: &Path) -> Option<Vec<Entry>> {
    let document = GRANTS.with(|g| g.borrow().iter().find(|g| path.starts_with(&g.path)).and_then(|g| g.document_of(path)))?;
    Some(entries_of(&document, |name| path.join(name)))
}

/// Whether `path` is a folder reached only through the system (a picked folder that isn't on the phone's storage).
pub fn is_content(path: &Path) -> bool {
    is_content_uri(&path.to_string_lossy())
}

/// The entries of such a folder, by their URIs.
pub fn list(path: &Path) -> Vec<Entry> {
    entries_of(&path.to_string_lossy(), |_| PathBuf::new())
}

/// Its name, as the system tells it.
pub fn name(path: &Path) -> String {
    PlatformFile::new(path.to_string_lossy().into_owned()).name()
}

/// A folder's entries through the system: files and folders (no links; a dot name is hidden); each one's path
/// `path_of` its name, or its URI where that gives an empty path.
fn entries_of(document: &str, path_of: impl Fn(&str) -> PathBuf) -> Vec<Entry> {
    PlatformFile::new(document.to_string())
        .list()
        .into_iter()
        .map(|file| {
            let name = file.name();
            let directory = file.is_directory();
            let path = path_of(&name);
            Entry {
                hidden: name.starts_with('.'),
                path: if path.as_os_str().is_empty() { PathBuf::from(file.path()) } else { path },
                kind: if directory { Kind::Dir } else { Kind::File },
                size: file.size().max(0) as u64,
                modified: Some(file.last_modified()).filter(|m| *m != std::time::UNIX_EPOCH),
                created: None,
                name,
            }
        })
        .collect()
}

/// A URI's part as Android's `Uri.encode` writes it: letters, digits and `_-!.~'()*` kept, the rest as `%XX` of
/// its UTF-8 bytes.
fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"_-!.~'()*".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A URI's part with its `%XX`s read back.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICKED: &str = "content://com.android.externalstorage.documents/tree/primary%3ADocuments/document/primary%3ADocuments";

    #[test]
    fn a_picked_folder_of_the_shared_storage_is_where_it_is() {
        let g = grant_of(PICKED, Path::new("/storage/emulated/0")).unwrap();
        assert_eq!(g.path, Path::new("/storage/emulated/0/Documents"));
        assert_eq!(g.document_of(&g.path).unwrap(), PICKED);
        assert_eq!(
            g.document_of(Path::new("/storage/emulated/0/Documents/Yeni klasör")).unwrap(),
            "content://com.android.externalstorage.documents/tree/primary%3ADocuments/document/primary%3ADocuments%2FYeni%20klas%C3%B6r"
        );
        assert_eq!(g.document_of(Path::new("/storage/emulated/0/Music")), None);
    }

    #[test]
    fn an_sd_card_and_a_whole_volume() {
        let g = grant_of("content://com.android.externalstorage.documents/tree/1A2B-3C4D%3A", Path::new("/x")).unwrap();
        assert_eq!(g.path, Path::new("/storage/1A2B-3C4D"));
        assert_eq!(
            g.document_of(Path::new("/storage/1A2B-3C4D/DCIM")).unwrap(),
            "content://com.android.externalstorage.documents/tree/1A2B-3C4D%3A/document/1A2B-3C4D%3ADCIM"
        );
    }

    #[test]
    fn another_providers_folder_is_not_a_grant() {
        assert_eq!(grant_of("content://com.google.android.apps.docs.storage/tree/abc", Path::new("/x")), None);
    }
}
