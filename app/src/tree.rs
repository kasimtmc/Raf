//! The tree a pane shows (X-plore's way): its tops (the home folder, the storage volumes), and every folder opened
//! in place under its parent, indented by its depth. Kept apart from the UI so it is tested without a screen.

use raf_vfs::{Entry, Sort, entry_of, list_dir, sort_entries, visible};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// What a top of the tree is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopKind {
    Home,
    Internal,
    SdCard,
    Usb,
    Network,
    Optical,
    Other,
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
}

/// One row of the tree.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// A top of the tree (depth 0).
    Top { top: Top, open: bool },
    /// A folder or a file, `depth` levels under its top.
    Entry { entry: Entry, depth: usize, open: bool },
    /// An open folder that has nothing to show.
    Empty { depth: usize },
    /// An open folder that couldn't be read (no permission, say): the system's message.
    Error { depth: usize, message: String },
}

/// The open folders of a tree, their entries read when opened.
pub struct Tree {
    tops: Vec<Top>,
    open: HashSet<PathBuf>,
    listed: HashMap<PathBuf, Result<Vec<Entry>, String>>,
    pub show_hidden: bool,
    pub sort: Sort,
}

impl Tree {
    /// A tree of `tops`, the first one opened.
    pub fn new(tops: Vec<Top>) -> Tree {
        let first = tops.first().map(|t| t.path.clone());
        let mut tree = Tree { tops, open: HashSet::new(), listed: HashMap::new(), show_hidden: false, sort: Sort::default() };
        if let Some(first) = first {
            tree.open(&first);
        }
        tree
    }

    pub fn tops(&self) -> &[Top] {
        &self.tops
    }

    /// The tops changed (a drive plugged in or taken out, the space on one): the folders open under a top that is
    /// still there stay open, the others are closed.
    pub fn set_tops(&mut self, tops: Vec<Top>) {
        let under_a_top = |p: &Path| tops.iter().any(|t| p.starts_with(&t.path));
        self.open.retain(|p| under_a_top(p));
        self.listed.retain(|p, _| under_a_top(p));
        self.tops = tops;
    }

    pub fn is_open(&self, path: &Path) -> bool {
        self.open.contains(path)
    }

    /// Opens a folder: its entries are read again, so an opened folder always shows what is there now.
    pub fn open(&mut self, path: &Path) {
        let listed = list_dir(path).map_err(|e| e.to_string());
        self.listed.insert(path.to_path_buf(), listed);
        self.open.insert(path.to_path_buf());
    }

    /// Closes a folder, and the folders open under it.
    pub fn close(&mut self, path: &Path) {
        self.open.retain(|p| !p.starts_with(path));
        self.listed.retain(|p, _| !p.starts_with(path));
    }

    /// Opens a closed folder, closes an open one.
    pub fn toggle(&mut self, path: &Path) {
        if self.is_open(path) { self.close(path) } else { self.open(path) }
    }

    /// Reads every open folder again (after the app was given access to the files, say).
    pub fn refresh(&mut self) {
        let open: Vec<PathBuf> = self.open.iter().cloned().collect();
        for path in open {
            self.open(&path);
        }
    }

    /// The rows to show, top to bottom.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for top in &self.tops {
            let open = self.is_open(&top.path);
            rows.push(Row::Top { top: top.clone(), open });
            if open {
                self.push_children(&top.path, 1, &mut rows);
            }
        }
        rows
    }

    fn push_children(&self, path: &Path, depth: usize, rows: &mut Vec<Row>) {
        match self.listed.get(path) {
            Some(Ok(entries)) => {
                let mut shown = visible(entries.clone(), self.show_hidden);
                sort_entries(&mut shown, self.sort);
                if shown.is_empty() {
                    rows.push(Row::Empty { depth });
                }
                for child in shown {
                    let open = child.is_dir_like() && self.is_open(&child.path);
                    let path = child.path.clone();
                    rows.push(Row::Entry { entry: child, depth, open });
                    if open {
                        self.push_children(&path, depth + 1, rows);
                    }
                }
            }
            Some(Err(message)) => rows.push(Row::Error { depth, message: message.clone() }),
            // (an open folder is always listed)
            None => {}
        }
    }
}

/// A top for a plain folder, under its own name (a test's, a folder given on the command line).
pub fn folder_top(path: PathBuf, kind: TopKind) -> Top {
    let label = entry_of(&path).name;
    Top { path, label, kind, space: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> TempDir {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir()
                .join(format!("raf-tree-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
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

    /// Rows as "depth name" strings ("+" an open folder, "(empty)", "(error)").
    fn outline(tree: &Tree) -> Vec<String> {
        tree.rows()
            .into_iter()
            .map(|row| match row {
                Row::Top { top, open } => format!("0 {}{}", top.label, if open { " +" } else { "" }),
                Row::Entry { entry, depth, open } => format!("{depth} {}{}", entry.name, if open { " +" } else { "" }),
                Row::Empty { depth } => format!("{depth} (empty)"),
                Row::Error { depth, .. } => format!("{depth} (error)"),
            })
            .collect()
    }

    fn sample() -> TempDir {
        let dir = TempDir::new();
        fs::create_dir_all(dir.0.join("Music/Rock")).unwrap();
        fs::create_dir(dir.0.join("Empty")).unwrap();
        fs::write(dir.0.join("Music/song.mp3"), b"").unwrap();
        fs::write(dir.0.join("note.txt"), b"").unwrap();
        fs::write(dir.0.join(".secret"), b"").unwrap();
        dir
    }

    #[test]
    fn the_top_folder_starts_open() {
        let dir = sample();
        let tree = Tree::new(vec![folder_top(dir.0.clone(), TopKind::Home)]);
        let top = dir.0.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(outline(&tree), [format!("0 {top} +"), "1 Empty".into(), "1 Music".into(), "1 note.txt".into()]);
    }

    #[test]
    fn folders_open_in_place_and_close_again() {
        let dir = sample();
        let mut tree = Tree::new(vec![folder_top(dir.0.clone(), TopKind::Home)]);
        tree.toggle(&dir.0.join("Music"));
        tree.toggle(&dir.0.join("Empty"));
        assert_eq!(
            outline(&tree)[1..],
            ["1 Empty +", "2 (empty)", "1 Music +", "2 Rock", "2 song.mp3", "1 note.txt"]
        );

        tree.toggle(&dir.0.join("Music"));
        assert_eq!(outline(&tree)[1..], ["1 Empty +", "2 (empty)", "1 Music", "1 note.txt"]);
    }

    #[test]
    fn closing_a_folder_closes_the_folders_under_it() {
        let dir = sample();
        let mut tree = Tree::new(vec![folder_top(dir.0.clone(), TopKind::Home)]);
        tree.toggle(&dir.0.join("Music"));
        tree.toggle(&dir.0.join("Music/Rock"));
        tree.toggle(&dir.0.join("Music"));
        tree.toggle(&dir.0.join("Music"));
        assert_eq!(outline(&tree)[2..5], ["1 Music +", "2 Rock", "2 song.mp3"]);
    }

    #[test]
    fn a_reopened_folder_shows_what_is_there_now() {
        let dir = sample();
        let mut tree = Tree::new(vec![folder_top(dir.0.clone(), TopKind::Home)]);
        tree.toggle(&dir.0.join("Empty"));
        tree.toggle(&dir.0.join("Empty"));
        fs::write(dir.0.join("Empty/new.txt"), b"").unwrap();
        tree.toggle(&dir.0.join("Empty"));
        assert_eq!(outline(&tree)[1..3], ["1 Empty +", "2 new.txt"]);
    }

    #[test]
    fn hidden_entries_when_asked_for() {
        let dir = sample();
        let mut tree = Tree::new(vec![folder_top(dir.0.clone(), TopKind::Home)]);
        tree.show_hidden = true;
        assert_eq!(outline(&tree)[1..], ["1 Empty", "1 Music", "1 .secret", "1 note.txt"]);
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_folder_says_so() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new();
        let locked = dir.0.join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let mut tree = Tree::new(vec![folder_top(dir.0.clone(), TopKind::Home)]);
        tree.toggle(&locked);
        let rows = outline(&tree);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(rows[1..], ["1 locked +", "2 (error)"]);
    }

    #[test]
    fn several_tops_only_the_first_opened() {
        let (a, b) = (sample(), sample());
        let tree = Tree::new(vec![
            Top { path: a.0.clone(), label: "Home".into(), kind: TopKind::Home, space: None },
            Top { path: b.0.clone(), label: "USB".into(), kind: TopKind::Usb, space: Some((1, 2)) },
        ]);
        assert_eq!(outline(&tree), ["0 Home +", "1 Empty", "1 Music", "1 note.txt", "0 USB"]);
    }

    #[test]
    fn a_top_taken_out_closes_what_was_open_in_it() {
        let (a, b) = (sample(), sample());
        let home = Top { path: a.0.clone(), label: "Home".into(), kind: TopKind::Home, space: None };
        let usb = Top { path: b.0.clone(), label: "USB".into(), kind: TopKind::Usb, space: None };
        let mut tree = Tree::new(vec![home.clone(), usb.clone()]);
        tree.toggle(&b.0);
        tree.toggle(&b.0.join("Music"));
        tree.set_tops(vec![home.clone()]);
        assert!(!tree.is_open(&b.0) && !tree.is_open(&b.0.join("Music")));
        assert!(tree.is_open(&a.0));
        tree.set_tops(vec![home, usb]);
        assert_eq!(outline(&tree).last().unwrap(), "0 USB");
    }

    #[test]
    fn refresh_reads_open_folders_again() {
        let dir = sample();
        let mut tree = Tree::new(vec![folder_top(dir.0.clone(), TopKind::Home)]);
        fs::write(dir.0.join("later.txt"), b"").unwrap();
        assert!(!outline(&tree).contains(&"1 later.txt".to_string()));
        tree.refresh();
        assert!(outline(&tree).contains(&"1 later.txt".to_string()));
    }

    #[test]
    fn rows_follow_the_trees_order() {
        let dir = sample();
        let mut tree = Tree::new(vec![folder_top(dir.0.clone(), TopKind::Home)]);
        tree.sort = Sort { key: raf_vfs::SortKey::Name, descending: true, dirs_first: false };
        let names: Vec<String> = outline(&tree).into_iter().skip(1).collect();
        assert_eq!(names, ["1 note.txt", "1 Music", "1 Empty"]);
        tree.sort.dirs_first = true;
        let names: Vec<String> = outline(&tree).into_iter().skip(1).collect();
        assert_eq!(names, ["1 Music", "1 Empty", "1 note.txt"]);
    }
}
