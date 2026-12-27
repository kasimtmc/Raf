//! Looking for entries by name under a folder: its subfolders gone through on a thread of their own, the shallower
//! first, what is found read as it comes (a few times a second by the screen), stopped when the search is dropped or
//! another starts.

use crate::{Entry, Kind, list_dir};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// At most this many entries are found: a search of a word that is everywhere stops there.
pub const LIMIT: usize = 5000;

/// What the search's thread and the screen share.
#[derive(Default)]
struct Shared {
    found: Vec<Entry>,
    done: bool,
    stop: bool,
    cut: bool,
    failed: Option<String>,
}

/// A search running (or ended): it stops as it is dropped.
pub struct Search {
    shared: Arc<Mutex<Shared>>,
}

/// What a search found so far, and whether it went through everything (or reached [`LIMIT`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub entries: Vec<Entry>,
    pub done: bool,
    /// It stopped at [`LIMIT`]: there may be more.
    pub cut: bool,
    /// Why it couldn't look (a search another one does, as a device's: its error's code).
    pub failed: Option<String>,
}

impl Found {
    /// Nothing found yet, still looking.
    pub fn new() -> Found {
        Found { entries: Vec::new(), done: false, cut: false, failed: None }
    }
}

impl Default for Found {
    fn default() -> Found {
        Found::new()
    }
}

/// Where a search done elsewhere (by another device) puts what it finds, read by the screen as [`Search::found`].
pub struct Sink {
    shared: Arc<Mutex<Shared>>,
}

impl Sink {
    fn with<T>(&self, f: impl FnOnce(&mut Shared) -> T) -> T {
        f(&mut self.shared.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// The search was dropped, or another one started: no one reads it any more.
    pub fn stopped(&self) -> bool {
        self.with(|s| s.stop)
    }

    /// More found (past [`LIMIT`] left out).
    pub fn add(&self, mut entries: Vec<Entry>) {
        self.with(|s| {
            entries.truncate(LIMIT.saturating_sub(s.found.len()));
            s.found.extend(entries);
        });
    }

    /// It went through everything (`cut`: it stopped at its limit, there may be more).
    pub fn end(&self, cut: bool) {
        self.with(|s| {
            s.done = true;
            s.cut = cut;
        });
    }

    /// It couldn't go on: `code` says why.
    pub fn fail(&self, code: String) {
        self.with(|s| {
            s.done = true;
            s.failed = Some(code);
        });
    }
}

impl Search {
    /// Starts looking under `root` for entries whose names hold `query` (see [`matches`]); hidden entries, and what
    /// is in hidden folders, only with `hidden`. Links to folders are listed but not gone into (no loops).
    pub fn start(root: PathBuf, query: &str, hidden: bool) -> Search {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let worker = shared.clone();
        let key = fold(query);
        std::thread::spawn(move || walk(&root, &key, hidden, &worker));
        Search { shared }
    }

    /// A search `work` does on a thread of its own, elsewhere than here (another device's), putting what it finds
    /// in its [`Sink`] until it ends or is stopped.
    pub fn run(work: impl FnOnce(Sink) + Send + 'static) -> Search {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let sink = Sink { shared: shared.clone() };
        std::thread::spawn(move || work(sink));
        Search { shared }
    }

    /// What it found so far.
    pub fn found(&self) -> Found {
        let s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        Found { entries: s.found.clone(), done: s.done, cut: s.cut || s.found.len() >= LIMIT, failed: s.failed.clone() }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).stop = true;
    }
}

fn walk(root: &Path, key: &str, hidden: bool, shared: &Mutex<Shared>) {
    let mut folders = VecDeque::from([root.to_path_buf()]);
    while let Some(folder) = folders.pop_front() {
        if shared.lock().unwrap_or_else(|e| e.into_inner()).stop {
            return;
        }
        let Ok(mut entries) = list_dir(&folder) else { continue };
        entries.retain(|e| hidden || !e.hidden);
        entries.sort_by(|a, b| crate::natural_cmp(&a.name, &b.name));
        let mut hits = Vec::new();
        for entry in entries {
            if fold(&entry.name).contains(key) {
                hits.push(entry.clone());
            }
            if entry.kind == Kind::Dir {
                folders.push_back(entry.path);
            }
        }
        if !hits.is_empty() {
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            let room = LIMIT - s.found.len();
            hits.truncate(room);
            s.found.extend(hits);
            if s.found.len() >= LIMIT {
                s.done = true;
                return;
            }
        }
    }
    shared.lock().unwrap_or_else(|e| e.into_inner()).done = true;
}

/// Whether `name` holds `query`, case left aside as Turkish and English readers expect it: `i` finds I, İ, ı and i
/// alike (a Turkish keyboard's and an English one's), the others by their lowercase.
pub fn matches(name: &str, query: &str) -> bool {
    fold(name).contains(&fold(query))
}

/// `text` lowercased, the dotted and dotless i's made one.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| *c != '\u{307}')
        .map(|c| if c == 'ı' { 'i' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, Instant};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("raf-search-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wait(search: &Search) -> Found {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let found = search.found();
            if found.done || Instant::now() > until {
                return found;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_is_of_both_alphabets_find_each_other() {
        assert!(matches("İSTANBUL.txt", "istanbul"));
        assert!(matches("ılık su", "ILIK"));
        assert!(matches("Fatura", "FAT"));
        assert!(matches("Şarkı.mp3", "şark"));
        assert!(!matches("rapor.pdf", "fatura"));
    }

    #[test]
    fn subfolders_are_gone_through_the_shallower_first() {
        let root = folder("deep");
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/b/rapor-eski.txt"), "").unwrap();
        fs::write(root.join("Rapor.txt"), "").unwrap();
        fs::write(root.join("a/not.txt"), "").unwrap();
        let found = wait(&Search::start(root.clone(), "rapor", false));
        let names: Vec<_> = found.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Rapor.txt", "rapor-eski.txt"]);
        assert!(found.done && !found.cut);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hidden_folders_are_left_out_unless_asked() {
        let root = folder("hidden");
        fs::create_dir_all(root.join(".gizli")).unwrap();
        fs::write(root.join(".gizli/not.txt"), "").unwrap();
        assert!(wait(&Search::start(root.clone(), "not", false)).entries.is_empty());
        assert_eq!(wait(&Search::start(root.clone(), "not", true)).entries.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_folder_above_is_not_gone_into() {
        let root = folder("loop");
        fs::create_dir_all(root.join("a")).unwrap();
        std::os::unix::fs::symlink(&root, root.join("a/geri")).unwrap();
        let found = wait(&Search::start(root.clone(), "geri", false));
        assert!(found.done);
        assert_eq!(found.entries.len(), 1, "the link itself, once");
        fs::remove_dir_all(root).unwrap();
    }
}
