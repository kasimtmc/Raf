//! The desktop's tabs: each one a folder with its way back and forward, its entries read as it is shown.

use crate::places::{Top, TopKind, list_folder};
use raf_vfs::Entry;
use std::path::{Path, PathBuf};

/// One tab: the folders it went through, the one shown, its entries and the entries selected in it.
pub struct Tab {
    history: Vec<PathBuf>,
    at: usize,
    /// The folder's entries as last read; the system's message where it can't be read.
    pub entries: Result<Vec<Entry>, String>,
    /// The entries selected, in the order they were.
    pub selection: Vec<PathBuf>,
    /// Where a range selected with Shift starts: the entry last clicked without it.
    pub anchor: Option<PathBuf>,
    /// A search under its folder, while the search box has text: its entries are shown in place of the folder's.
    pub search: Option<TabSearch>,
}

/// A tab's search: what is looked for, the search running, what it found so far.
pub struct TabSearch {
    pub query: String,
    /// Hidden entries looked at too (as the tabs show them).
    hidden: bool,
    running: raf_vfs::search::Search,
    pub found: raf_vfs::search::Found,
}

/// Whether `path` is one of Raf's own pages a tab shows (the files used lately, the Settings), not a folder: nothing
/// goes into it, and it has no folder above it.
pub fn is_page(path: &Path) -> bool {
    crate::recent::is_place(path) || crate::settingsview::is_place(path)
}

/// The folder `path` is in (a device's folder: up to the one it shares).
pub fn parent_of(path: &Path) -> Option<PathBuf> {
    if crate::konrul::is_remote(path) {
        return crate::konrul::parent(path);
    }
    path.parent().map(Path::to_path_buf)
}

/// What a tab shows at `path`: a folder's entries, or for the recent files' place the files used lately (the
/// latest first).
fn read(path: &Path) -> Result<Vec<Entry>, String> {
    if crate::recent::is_place(path) {
        return Ok(crate::recent::list().into_iter().map(|r| raf_vfs::entry_of(&r.path)).collect());
    }
    if crate::settingsview::is_place(path) {
        return Ok(Vec::new());
    }
    list_folder(path)
}

impl Tab {
    pub fn new(path: PathBuf) -> Tab {
        let entries = read(&path);
        Tab { history: vec![path], at: 0, entries, selection: Vec::new(), anchor: None, search: None }
    }

    /// The folder shown.
    pub fn path(&self) -> &Path {
        &self.history[self.at]
    }

    /// Its name, as a tab shows it (the whole path for a root).
    pub fn name(&self) -> String {
        let path = self.path();
        if crate::konrul::is_remote(path) {
            return crate::konrul::name_of(path);
        }
        path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
    }

    /// Goes to `path`: what was ahead is dropped, as a browser does.
    pub fn go(&mut self, path: PathBuf) {
        if path == self.path() {
            return;
        }
        self.history.truncate(self.at + 1);
        self.history.push(path);
        self.at += 1;
        self.search = None;
        self.clear_selection();
        self.reload();
    }

    pub fn can_go_back(&self) -> bool {
        self.at > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.at + 1 < self.history.len()
    }

    /// Back to the folder before, the one it came from selected.
    pub fn back(&mut self) {
        if self.can_go_back() {
            let from = self.path().to_path_buf();
            self.at -= 1;
            self.search = None;
            self.reload();
            self.clear_selection();
            if parent_of(&from).as_deref() == Some(self.path()) {
                self.select(from);
            }
        }
    }

    pub fn forward(&mut self) {
        if self.can_go_forward() {
            self.at += 1;
            self.search = None;
            self.clear_selection();
            self.reload();
        }
    }

    pub fn can_go_up(&self) -> bool {
        !is_page(self.path()) && parent_of(self.path()).is_some()
    }

    /// To the folder it is in, itself selected there.
    pub fn up(&mut self) {
        let from = self.path().to_path_buf();
        if let Some(parent) = parent_of(&from) {
            self.go(parent);
            self.select(from);
        }
    }

    pub fn is_selected(&self, path: &Path) -> bool {
        self.selection.iter().any(|p| p == path)
    }

    /// Only `path` selected (a click).
    pub fn select(&mut self, path: PathBuf) {
        self.selection = vec![path.clone()];
        self.anchor = Some(path);
    }

    /// `path` added to the selection, or taken out of it (a click with Ctrl).
    pub fn toggle(&mut self, path: PathBuf) {
        if let Some(i) = self.selection.iter().position(|p| *p == path) {
            self.selection.remove(i);
        } else {
            self.selection.push(path.clone());
        }
        self.anchor = Some(path);
    }

    /// Every entry from the anchor to `path` selected, in `order` (the folder as it is shown; a click with Shift).
    /// Without an anchor, `path` alone.
    pub fn select_range(&mut self, path: PathBuf, order: &[PathBuf]) {
        let at = |p: &PathBuf| order.iter().position(|o| o == p);
        match (self.anchor.as_ref().and_then(at), at(&path)) {
            (Some(a), Some(b)) => self.selection = order[a.min(b)..=a.max(b)].to_vec(),
            _ => self.select(path),
        }
    }

    /// Every entry of `order` selected (Ctrl+A).
    pub fn select_all(&mut self, order: &[PathBuf]) {
        self.selection = order.to_vec();
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.anchor = None;
    }

    /// `paths` selected, those in its folder (what an operation put there).
    pub fn select_these(&mut self, paths: &[PathBuf]) {
        self.selection = paths.iter().filter(|p| p.parent() == Some(self.path())).cloned().collect();
        self.anchor = self.selection.first().cloned();
    }

    /// Reads its folder again (a search, looked for again); what went from it is no longer selected.
    pub fn reload(&mut self) {
        self.entries = read(self.path());
        if let Some(search) = self.search.take() {
            // (what was found and is still there stays shown until the search finds it again)
            let mut found = search.found.clone();
            found.entries.retain(|e| crate::konrul::is_remote(&e.path) || std::fs::symlink_metadata(&e.path).is_ok());
            found.done = false;
            let running = start_search(self.path(), &search.query, search.hidden);
            self.search = Some(TabSearch { found, running, ..search });
        }
        if self.entries.is_ok() {
            let shown: Vec<PathBuf> = self.shown().iter().map(|e| e.path.clone()).collect();
            self.selection.retain(|s| shown.contains(s));
            if self.anchor.as_ref().is_some_and(|a| !self.selection.contains(a)) {
                self.anchor = None;
            }
        }
    }

    /// Reads its folder again as something changed in it (a search goes on: not looked for again); what went from it
    /// is no longer selected.
    pub fn refresh(&mut self) {
        self.entries = read(self.path());
        if self.entries.is_ok() && self.search.is_none() {
            let shown: Vec<PathBuf> = self.shown().iter().map(|e| e.path.clone()).collect();
            self.selection.retain(|s| shown.contains(s));
            if self.anchor.as_ref().is_some_and(|a| !self.selection.contains(a)) {
                self.anchor = None;
            }
        }
    }

    /// The entries shown: a search's, while there is one, else the folder's.
    pub fn shown(&self) -> &[Entry] {
        match &self.search {
            Some(search) => &search.found.entries,
            None => self.entries.as_ref().map(|e| e.as_slice()).unwrap_or_default(),
        }
    }

    /// Looks under its folder for `query` (hidden entries too with `hidden`); an empty query ends the search. The
    /// selection is let go: the entries shown change.
    pub fn search(&mut self, query: &str, hidden: bool) {
        self.clear_selection();
        if query.is_empty() {
            self.search = None;
            return;
        }
        let running = start_search(self.path(), query, hidden);
        let found = raf_vfs::search::Found::new();
        self.search = Some(TabSearch { query: query.to_string(), hidden, running, found });
    }

    /// Reads what its search found so far; whether there is a search still looking.
    pub fn follow_search(&mut self) -> bool {
        match &mut self.search {
            Some(search) if !search.found.done => {
                // (a search started again after a change keeps what was shown until it found as much, or ended)
                let now = search.running.found();
                if now.done || now.entries.len() >= search.found.entries.len() {
                    search.found = now;
                }
                !search.found.done
            }
            _ => false,
        }
    }
}

/// A search under `folder`: by Konrul on its device for a device's folder, else here.
fn start_search(folder: &std::path::Path, query: &str, hidden: bool) -> raf_vfs::search::Search {
    if crate::konrul::is_remote(folder) {
        let (folder, query) = (folder.to_path_buf(), query.to_string());
        return raf_vfs::search::Search::run(move |sink| crate::konrul::search(&folder, &query, hidden, &sink));
    }
    raf_vfs::search::Search::start(folder.to_path_buf(), query, hidden)
}

/// How the tabs show a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// Icons and names, a file's size.
    #[default]
    List,
    /// Columns: name, size, type (and the date, once KompozR formats dates).
    Details,
    /// Big icons in a grid, each with its name and a file's size under it.
    Grid,
}

/// The tabs, one of them shown; there is always one. They show their folders all the same way.
pub struct Tabs {
    pub list: Vec<Tab>,
    pub active: usize,
    pub mode: ViewMode,
    /// Whether the details panel is shown at the right.
    pub details: bool,
    /// Whether the places are shown whole (else as a narrow strip of their icons).
    pub places_open: bool,
    /// The places' width (dp) as last dragged; none: the window's.
    pub places_width: Option<f32>,
}

impl Tabs {
    pub fn new(path: PathBuf) -> Tabs {
        Tabs { list: vec![Tab::new(path)], active: 0, mode: ViewMode::default(), details: false, places_open: true, places_width: None }
    }

    pub fn active(&self) -> &Tab {
        &self.list[self.active]
    }

    pub fn active_mut(&mut self) -> &mut Tab {
        &mut self.list[self.active]
    }

    /// A new tab of `path`, shown.
    pub fn open(&mut self, path: PathBuf) {
        self.list.push(Tab::new(path));
        self.active = self.list.len() - 1;
    }

    /// Closes a tab (not the last one); the one shown stays shown, or its neighbour if it was this one.
    pub fn close(&mut self, index: usize) {
        if self.list.len() < 2 || index >= self.list.len() {
            return;
        }
        self.list.remove(index);
        if self.active > index || self.active == self.list.len() {
            self.active -= 1;
        }
    }

    /// The folders of the disk the tabs show, each once (not a list's page, nor a device's): those watched.
    pub fn folders(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = Vec::new();
        for path in self.list.iter().map(|t| t.path()) {
            if !is_page(path) && !crate::konrul::is_remote(path) && !folders.iter().any(|f| f == path) {
                folders.push(path.to_path_buf());
            }
        }
        folders
    }

    /// The tabs showing `folder` read again, as something changed in it.
    pub fn refresh(&mut self, folder: &Path) {
        self.list.iter_mut().filter(|t| t.path() == folder).for_each(Tab::refresh);
    }

    /// The tabs showing `folder` or a folder in it shown `to` instead (a drive's, as it is unmounted).
    pub fn leave(&mut self, folder: &Path, to: &Path) {
        self.list.iter_mut().filter(|t| t.path().starts_with(folder)).for_each(|t| t.go(to.to_path_buf()));
    }

    /// Reads every tab's folder again (after the app was given access to the files, say).
    pub fn reload(&mut self) {
        self.list.iter_mut().for_each(Tab::reload);
    }
}

/// A piece of the path bar: a folder's name and where it goes, the first one a place's (with its kind) when the path
/// is in one.
#[derive(Clone, Debug, PartialEq)]
pub struct Crumb {
    pub label: String,
    pub path: PathBuf,
    pub place: Option<TopKind>,
}

/// The path bar's pieces for `path`: from the place it is in (the home folder, a drive; a bookmark only when it is
/// in no other), or from the root, down to the folder itself.
pub fn crumbs(path: &Path, tops: &[Top]) -> Vec<Crumb> {
    if crate::konrul::is_remote(path) {
        let kind = tops.iter().find(|t| path.starts_with(&t.path)).map(|t| t.kind).unwrap_or(TopKind::Computer);
        return crate::konrul::steps(path)
            .into_iter()
            .enumerate()
            .map(|(i, (label, path))| Crumb { label, path, place: (i == 0).then_some(kind) })
            .collect();
    }
    let within = |t: &&Top| path.starts_with(&t.path);
    let deepest = |bookmarks: bool| {
        tops.iter()
            .filter(within)
            .filter(|t| bookmarks || !matches!(t.kind, TopKind::Bookmark | TopKind::Picked))
            .max_by_key(|t| t.path.components().count())
    };
    let mut crumbs = Vec::new();
    let mut at = match deepest(false).or_else(|| deepest(true)) {
        Some(top) => {
            crumbs.push(Crumb { label: top.label.clone(), path: top.path.clone(), place: Some(top.kind) });
            top.path.clone()
        }
        None => {
            let root: PathBuf = path.ancestors().last().unwrap_or(path).to_path_buf();
            crumbs.push(Crumb { label: root.display().to_string(), path: root.clone(), place: None });
            root
        }
    };
    if let Ok(rest) = path.strip_prefix(&at) {
        for part in rest.components() {
            at = at.join(part);
            crumbs.push(Crumb { label: part.as_os_str().to_string_lossy().into_owned(), path: at.clone(), place: None });
        }
    }
    crumbs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn the_folders_watched_are_the_tabs_own_once_and_a_change_reads_theirs() {
        let dir = std::env::temp_dir().join(format!("raf-watched-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a")).unwrap();
        let mut tabs = Tabs::new(dir.clone());
        tabs.open(dir.join("a"));
        tabs.open(dir.clone());
        tabs.open(crate::konrul::device_path("phone"));
        assert_eq!(tabs.folders(), [dir.clone(), dir.join("a")]);
        tabs.list[0].selection = vec![dir.join("a")];
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        tabs.refresh(&dir);
        let names = |t: &Tab| {
            let mut names: Vec<_> = t.shown().iter().map(|e| e.name.clone()).collect();
            names.sort();
            names
        };
        assert_eq!(names(&tabs.list[0]), ["a", "b.txt"]);
        assert_eq!(names(&tabs.list[2]), ["a", "b.txt"]);
        assert_eq!(tabs.list[0].selection, [dir.join("a")]);
        assert!(names(&tabs.list[1]).is_empty());
        std::fs::remove_dir(dir.join("a")).unwrap();
        tabs.refresh(&dir);
        assert!(tabs.list[0].selection.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_drive_unmounted_takes_the_tabs_in_it_home() {
        let mut tabs = Tabs::new(p("/media/usb/photos"));
        tabs.open(p("/home/me/docs"));
        tabs.open(p("/media/usb"));
        tabs.open(p("/media/usb2"));
        tabs.leave(Path::new("/media/usb"), Path::new("/home/me"));
        let paths: Vec<_> = tabs.list.iter().map(|t| t.path().to_path_buf()).collect();
        assert_eq!(paths, [p("/home/me"), p("/home/me/docs"), p("/home/me"), p("/media/usb2")]);
    }

    #[test]
    fn back_and_forward_as_a_browser() {
        let mut tab = Tab::new(p("/"));
        tab.go(p("/usr"));
        tab.go(p("/usr/share"));
        tab.back();
        assert_eq!(tab.path(), Path::new("/usr"));
        assert_eq!(tab.selection, [p("/usr/share")]);
        assert!(tab.can_go_forward());
        tab.go(p("/etc"));
        assert!(!tab.can_go_forward());
        tab.back();
        tab.back();
        assert_eq!(tab.path(), Path::new("/"));
        assert!(!tab.can_go_back());
        tab.forward();
        assert_eq!(tab.path(), Path::new("/usr"));
    }

    #[test]
    fn up_selects_where_it_came_from() {
        let mut tab = Tab::new(p("/usr/share"));
        tab.up();
        assert_eq!(tab.path(), Path::new("/usr"));
        assert_eq!(tab.selection, [p("/usr/share")]);
        assert!(tab.can_go_back());
        tab.up();
        tab.up();
        assert_eq!(tab.path(), Path::new("/"));
        assert!(!tab.can_go_up());
    }

    fn top(path: &str, label: &str, kind: TopKind) -> Top {
        Top { path: p(path), label: label.into(), kind, space: None, volume: None }
    }

    #[test]
    fn crumbs_start_at_the_place_the_folder_is_in() {
        let tops = [top("/home/k/Müzik", "Müzik", TopKind::Bookmark), top("/home/k", "Ev", TopKind::Home)];
        let labels = |path: &str| crumbs(Path::new(path), &tops).into_iter().map(|c| c.label).collect::<Vec<_>>();
        assert_eq!(labels("/home/k/Müzik/Rock"), ["Ev", "Müzik", "Rock"]);
        assert_eq!(labels("/home/k"), ["Ev"]);
        assert_eq!(labels("/etc/ssh"), ["/", "etc", "ssh"]);
        let last = crumbs(Path::new("/home/k/Müzik/Rock"), &tops).pop().unwrap();
        assert_eq!(last.path, p("/home/k/Müzik/Rock"));
        assert_eq!(crumbs(Path::new("/home/k"), &tops)[0].place, Some(TopKind::Home));
    }

    #[test]
    fn selecting_with_ctrl_shift_and_all() {
        let order: Vec<PathBuf> = ["/a", "/b", "/c", "/d", "/e"].map(p).to_vec();
        let mut tab = Tab::new(p("/"));
        tab.select(p("/b"));
        tab.select_range(p("/d"), &order);
        assert_eq!(tab.selection, [p("/b"), p("/c"), p("/d")]);
        tab.select_range(p("/a"), &order);
        assert_eq!(tab.selection, [p("/a"), p("/b")]);
        tab.toggle(p("/e"));
        tab.toggle(p("/a"));
        assert_eq!(tab.selection, [p("/b"), p("/e")]);
        // (the anchor moved to the last one clicked with Ctrl)
        tab.select_range(p("/c"), &order);
        assert_eq!(tab.selection, [p("/a"), p("/b"), p("/c")]);
        tab.select_all(&order);
        assert_eq!(tab.selection.len(), 5);
        tab.clear_selection();
        assert!(tab.selection.is_empty());
        tab.select_range(p("/c"), &order);
        assert_eq!(tab.selection, [p("/c")]);
        tab.go(p("/usr"));
        assert!(tab.selection.is_empty());
    }

    #[test]
    fn closing_keeps_a_tab_and_what_is_shown() {
        let mut tabs = Tabs::new(p("/"));
        tabs.close(0);
        assert_eq!(tabs.list.len(), 1);
        tabs.open(p("/usr"));
        tabs.open(p("/etc"));
        tabs.active = 1;
        tabs.close(0);
        assert_eq!(tabs.active().path(), Path::new("/usr"));
        tabs.close(0);
        assert_eq!(tabs.active().path(), Path::new("/etc"));
        tabs.open(p("/var"));
        tabs.close(1);
        assert_eq!(tabs.active().path(), Path::new("/etc"));
    }
}
