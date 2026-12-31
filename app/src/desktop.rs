//! The wide screen's layout (a desktop's window, a tablet): the places on the left (the bookmarks, the home folder,
//! the drives), and on the right the tabs, each a folder shown as a list, with the way back, forward and up.

use crate::tabs::{Crumb, Tabs, ViewMode, crumbs};
use raf_ops::trash::{self, Trash, Trashed};
use crate::places::{Top, TopKind, shown};
use crate::opsview::{Ops, OpsBar, OpsDialogs, files_clip, files_of_clip};
use crate::thumbs::icon_of;
use crate::looks::{Look, Looks};
use asks::Naming;

mod asks;
use crate::ui::{CutName, Marks, Tip, top_icon};
use crate::{Res, format};
use kompoz::prelude::*;
use raf_vfs::{Entry, Kind, Sort, SortKey};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// How wide the places are.
/// The places' width, open, at the narrowest window and at the widest (it grows with the window between).
const PLACES_WIDTH: (f32, f32) = (240.0, 280.0);
/// How wide the places are when narrowed to their icons.
const RAIL_WIDTH: f32 = 80.0;
/// How wide the details' size and type columns are.
const SIZE_WIDTH: f32 = 96.0;
const TYPE_WIDTH: f32 = 150.0;
const DATE_WIDTH: f32 = 140.0;
/// How wide a grid's cell is at least, and how big its icon.
const CELL_WIDTH: f32 = 112.0;
const CELL_ICON: f32 = 56.0;
/// How big a picture's thumbnail is in the grid (an icon's room around it, as tall for every cell).
const CELL_PICTURE: f32 = 80.0;
/// How big the pictures made of files are (a video's frame, a PDF's page), their longer side, px.
const THUMB_SIZE: i32 = 256;
/// The compact layout's grid: how many cells across, a cell's icon, its picture.
const COMPACT_COLUMNS: i32 = 4;
const COMPACT_ICON: f32 = 40.0;
const COMPACT_PICTURE: f32 = 56.0;
/// How wide the details panel is.
const DETAILS_WIDTH: (f32, f32) = (256.0, 360.0);
/// The toolbar's own room: its sides' padding and the back, forward and up buttons.
const TOOLBAR_FIXED: f32 = 4.0 + 16.0 + 3.0 * 48.0;
/// The path's least width: a piece or two of it always shows.
const PATH_LEAST: f32 = 160.0;
/// The search box's width in the toolbar, in dp.
const SEARCH_WIDTH: f32 = 260.0;

/// What the layout's parts do to the tabs: each change bumps the shared version, so the screen reads them again.
#[derive(Clone)]
struct Act {
    tabs: Rc<RefCell<Tabs>>,
    version: MutableState<u64>,
    ops: Ops,
    clipboard: kompoz::ui::platform::Clipboard,
    /// The folder a drag is over (it shows it), if any.
    drop_over: MutableState<Option<(Spot, PathBuf)>>,
    /// The trashes there are (none on a phone: its trash is the system's media store's).
    trashes: Rc<Vec<Trash>>,
    /// The Settings page's choices (Delete asks before the trash or not).
    prefs: MutableState<crate::settings::Prefs>,
    /// What is asked before it is done: entries put in the trash, or deleted for good.
    asking: MutableState<Option<Asking>>,
    /// The search box's focus (Ctrl+F takes it).
    search_focus: FocusRequester,
    /// Where what waits for the system runs (a file opened by its app).
    scope: kompoz::coroutines::CoroutineScope,
    /// The compact layout (a phone held upright): a tap opens, a long press selects; the places in `drawer`, the
    /// details in a sheet (`sheet` open or not), a grid of four across.
    compact: bool,
    /// What a menu's action is for, while it runs, when not the selection (a phone's long press on an entry not
    /// selected: the menu is that entry's, the selection kept).
    target: Rc<RefCell<Option<Vec<PathBuf>>>>,
    drawer: Option<DrawerState>,
    sheet: MutableState<bool>,
    /// The bookmarks (a folder's menu adds or removes one).
    marks: Marks,
    /// The folders' own colors and icons (a folder's menu's Customize).
    looks: Looks,
}

/// The folders the tabs show watched (KompozR's folder watching): what another app (or Raf elsewhere) creates, removes,
/// renames or changes in one shows at once, in the tabs showing it; a folder renamed there takes its look and its
/// bookmark along, as one renamed here does.
#[kompozable]
fn WatchFolders(act: Act) {
    act.version.get();
    let folders = act.tabs.borrow().folders();
    // (the latest act: the looks and bookmarks as they are when a rename is told)
    let current = remember_updated_state!(act.clone());
    DisposableEffect(folders.clone(), move || {
        let watchers: Vec<FolderWatcher> = folders
            .iter()
            .filter_map(|folder| {
                let (current, at) = (current.clone(), folder.clone());
                let options = FolderWatchOptions { recursive: false, debounce_ms: 200 };
                FolderWatcher::start(folder, options, move |events| {
                    let act = current.get();
                    for event in &events {
                        if let FolderEvent::Renamed { from, to } = event {
                            act.looks.moved(from, to);
                            if act.marks.has(from) {
                                (act.marks.set)(from.clone(), false);
                                (act.marks.set)(to.clone(), true);
                            }
                        }
                    }
                    act.run(&|t: &mut Tabs| t.refresh(&at));
                })
                .ok()
            })
            .collect();
        let watchers = Rc::new(RefCell::new(watchers));
        on_dispose(move || watchers.borrow_mut().clear())
    });
}

/// The device folders the tabs asked for since the last pass, read off the UI thread, the tabs read again as each
/// one comes.
#[kompozable]
fn FollowDevices(act: Act) {
    // (each change of the tabs may ask for one)
    act.version.get();
    SideEffect(move || {
        for path in crate::konrul::take_wanted() {
            let act = act.clone();
            act.scope.clone().launch(async move {
                let at = path.clone();
                let read = with_context_background(Dispatchers::IO, move || async move { crate::konrul::fetch(&at) }).await;
                crate::konrul::store(path, read);
                act.run(&|t: &mut Tabs| t.reload());
            });
        }
    });
}

/// What Konrul's error `code` means, as the user is told it.
#[kompozable]
pub(crate) fn konrul_message(code: &str) -> String {
    match code {
        "konrul_missing" => string_resource(Res::string::konrul_missing()),
        "device_offline" | "no_device" | "not_paired" => string_resource(Res::string::konrul_offline()),
        "not_shared" => string_resource(Res::string::konrul_not_shared()),
        "no_permission" => string_resource(Res::string::konrul_no_permission()),
        "not_found" | "read_failed" => string_resource(Res::string::konrul_not_found()),
        "timeout" => string_resource(Res::string::konrul_timeout()),
        "too_big" => string_resource(Res::string::konrul_too_big()),
        "unknown_method" => string_resource(Res::string::konrul_old()),
        "two_devices" => string_resource(Res::string::konrul_two_devices()),
        "not_allowed" => string_resource(Res::string::konrul_not_allowed()),
        elsewhere if elsewhere.starts_with("elsewhere:") => {
            string_resource_formatted(Res::string::konrul_elsewhere(), &[&elsewhere["elsewhere:".len()..].to_string()])
        }
        other => string_resource_formatted(Res::string::konrul_other(), &[&other.to_string()]),
    }
}

impl Act {
    /// `volume` mounted (a locked one's passphrase asked first, `Asking::Unlock`) and its folder shown (`new_tab`: in
    /// a new tab). The system may ask the user to authenticate meanwhile; what went wrong is told.
    fn mount(&self, volume: kompoz::storage_volumes::StorageVolume, new_tab: bool) {
        use kompoz::storage_volumes::{StorageManager, StorageVolumeAction};
        if volume.can(StorageVolumeAction::Unlock) {
            self.asking.set(Some(Asking::Unlock(volume, new_tab)));
            return;
        }
        let act = self.clone();
        self.scope.launch(async move {
            match StorageManager::default().mount(&volume).await {
                Ok(dir) => act.show_mounted(PathBuf::from(dir), new_tab),
                Err(error) => volume_error(&volume.description, &error).into_iter().for_each(|m| act.ops.tell(m)),
            }
        });
    }

    /// A volume's folder, mounted now, shown.
    fn show_mounted(&self, dir: PathBuf, new_tab: bool) {
        self.run(&move |t: &mut Tabs| if new_tab { t.open(dir.clone()) } else { t.active_mut().go(dir.clone()) });
    }

    /// `volume` unmounted (`eject`: its drive made safe to take out, every volume on it unmounted first), a tab
    /// showing a folder of it taken home first; what went wrong told (who keeps it busy, where the system says).
    fn unmount(&self, volume: kompoz::storage_volumes::StorageVolume, eject: bool) {
        use kompoz::storage_volumes::StorageManager;
        if let (Some(dir), Some(home)) = (volume.directory.clone().map(PathBuf::from), std::env::home_dir()) {
            self.run(&move |t: &mut Tabs| t.leave(&dir, &home));
        }
        let act = self.clone();
        self.scope.launch(async move {
            let storage = StorageManager::default();
            let done = if eject { storage.eject(&volume).await } else { storage.unmount(&volume).await };
            match done {
                Ok(()) if eject => act.ops.tell(string_resource_formatted(Res::string::volume_ejected(), &[&volume.description])),
                Ok(()) => {}
                Err(error) => volume_error(&volume.description, &error).into_iter().for_each(|m| act.ops.tell(m)),
            }
        });
    }
}

/// What went wrong doing something to the volume `name`, told: who keeps it busy, a passphrase that isn't its, the
/// system's words; nothing told of a prompt dismissed.
fn volume_error(name: &str, error: &kompoz::storage_volumes::StorageVolumeError) -> Option<String> {
    use kompoz::storage_volumes::StorageVolumeError as E;
    Some(match error {
        E::Busy(processes) if !processes.is_empty() => {
            let mut names: Vec<&str> = processes.iter().map(|p| p.name.as_str()).collect();
            names.dedup();
            string_resource_formatted(Res::string::volume_busy(), &[&name, &names.join(", ")])
        }
        E::Busy(_) => string_resource_formatted(Res::string::volume_busy_unknown(), &[&name]),
        E::NotAuthorized(_) => string_resource_formatted(Res::string::volume_not_authorized(), &[&name]),
        E::WrongPassphrase => string_resource_formatted(Res::string::volume_wrong_passphrase(), &[&name]),
        E::Locked => string_resource_formatted(Res::string::volume_locked(), &[&name]),
        E::Cancelled => return None,
        other => string_resource_formatted(Res::string::volume_failed(), &[&name, &other.to_string()]),
    })
}

/// What a dialog asks before it is done.
#[derive(Clone, PartialEq)]
enum Asking {
    Trash(Vec<PathBuf>),
    Delete(Vec<PathBuf>),
    /// A name for what is made or renamed.
    Name(Naming),
    /// The entries' properties shown.
    Properties(Vec<PathBuf>),
    /// A locked (encrypted) volume's passphrase, to unlock it, and the folder it shows once mounted (in a new tab).
    Unlock(kompoz::storage_volumes::StorageVolume, bool),
}

impl Act {
    fn on(&self, change: impl Fn(&mut Tabs) + 'static) -> Rc<dyn Fn()> {
        let me = self.clone();
        Rc::new(move || me.run(&change))
    }

    /// As `on`, for a change that takes a value.
    fn on_value<T: 'static>(&self, change: impl Fn(&mut Tabs, T) + 'static) -> Rc<dyn Fn(T)> {
        let me = self.clone();
        Rc::new(move |value: T| {
            change(&mut me.tabs.borrow_mut(), value);
            me.version.set(me.version.get() + 1);
        })
    }

    fn run(&self, change: &dyn Fn(&mut Tabs)) {
        change(&mut self.tabs.borrow_mut());
        self.version.set(self.version.get() + 1);
    }

    /// An entry opened: a folder (or a link to one) shown in the tab, a file by the app the system has for it; what
    /// went wrong told.
    fn open(&self, entry: &Entry) {
        if entry.is_dir_like() {
            let path = entry.path.clone();
            self.run(&move |t: &mut Tabs| t.active_mut().go(path.clone()));
            return;
        }
        // (a device's file: fetched into Raf's cache first, as an operation that shows how far it is; opened as it
        // ends)
        if crate::konrul::is_remote(&entry.path) {
            let Some(target) = crate::konrul::opening_dir() else { return };
            let job = raf_ops::Job { kind: raf_ops::Kind::Copy, sources: vec![entry.path.clone()], target };
            // (a song handed to Tını here, a picture or a video to Sergi, which read it from its device themselves,
            // if they are here)
            use kompoz::file_icons::FileType;
            let kind = crate::thumbs::type_of(entry);
            if !matches!(kind, FileType::Audio | FileType::Image | FileType::Video) {
                self.ops.add(job);
                return;
            }
            let (path, size, ops) = (entry.path.clone(), entry.size, self.ops.clone());
            self.scope.launch(async move {
                let handed = with_context_background(Dispatchers::IO, move || async move {
                    match kind {
                        FileType::Audio => crate::konrul::play_in_tini(&[path], 0),
                        _ => crate::konrul::show_in_sergi(&path, size, kind == FileType::Video),
                    }
                })
                .await;
                // (on a phone Sergi, started behind Raf, brought to the front by Raf, which is there)
                let shown = !cfg!(target_os = "android")
                    || kind == FileType::Audio
                    || kompoz::ui::shell::open_app(crate::konrul::SERGI) == kompoz::ui::shell::OpenAppResult::Opened;
                if !handed || !shown {
                    ops.add(job);
                }
            });
            return;
        }
        let (path, ops) = (entry.path.clone(), self.ops.clone());
        self.scope.launch(async move {
            if let Err(error) = kompoz::ui::shell::open_uri_for_result(path.to_string_lossy().into_owned()).await {
                ops.tell(format!("{}: {error}", path.display()));
            }
        });
    }

    /// The one entry selected opened (Enter); whether there was one.
    fn open_selection(&self) -> bool {
        let entry = {
            let tabs = self.tabs.borrow();
            let tab = tabs.active();
            match tab.selection.as_slice() {
                [one] => tab.shown().iter().find(|e| &e.path == one).cloned(),
                _ => None,
            }
        };
        entry.map(|e| self.open(&e)).is_some()
    }

    /// A path put on the clipboard as text.
    fn copy_path(&self, path: &Path) {
        use kompoz::ui::clipboard::{ClipEntry, ClipItem, ClipValue};
        let text = ClipValue::Text(path.display().to_string());
        self.clipboard.set_clip_entry_now(Some(ClipEntry::new(vec![ClipItem::of(vec![("text/plain".to_string(), text)])])));
    }

    /// The folder a search found `path` in shown, `path` selected in it.
    fn go_to_found(&self, path: &Path) {
        let (Some(parent), path) = (path.parent().map(Path::to_path_buf), path.to_path_buf()) else {
            return;
        };
        self.run(&move |t: &mut Tabs| {
            let tab = t.active_mut();
            tab.go(parent.clone());
            tab.select(path.clone());
        });
    }

    /// What the selection's actions are for: a menu's target while its action runs, else the selection.
    fn chosen(&self) -> Vec<PathBuf> {
        self.target.borrow().clone().unwrap_or_else(|| self.tabs.borrow().active().selection.clone())
    }

    /// The selected entries put on the clipboard, copied or cut (Ctrl+C, Ctrl+X); whether there were any.
    fn copy_selection(&self, cut: bool) -> bool {
        let selection = self.chosen();
        if selection.is_empty() {
            return false;
        }
        self.clipboard.set_clip_entry_now(Some(files_clip(&selection, cut)));
        true
    }

    /// The selected entries put in the trash (Delete); whether there were any.
    fn trash_selection(&self) -> bool {
        let selection = self.chosen();
        if selection.is_empty() {
            return false;
        }
        // (a device's files go to that device's own trash, by Konrul)
        let remote = selection.iter().any(|p| crate::konrul::is_remote(p));
        if self.trashes.is_empty() && !remote {
            return false;
        }
        if self.prefs.get().ask_trash {
            self.asking.set(Some(Asking::Trash(selection)));
            return true;
        }
        self.put_in_trash(&selection)
    }

    /// The selected entries deleted for good, once the user says so (Shift+Delete); whether there were any.
    fn delete_selection(&self) -> bool {
        let selection = self.chosen();
        // (a device's files can't be: Konrul puts them in that device's trash)
        if selection.is_empty() || selection.iter().any(|p| crate::konrul::is_remote(p)) {
            return false;
        }
        self.asking.set(Some(Asking::Delete(selection)));
        true
    }

    /// `paths` removed for good (a device's put in its trash), the folders shown read again; what couldn't be told,
    /// and stops the rest.
    fn delete(&self, paths: &[PathBuf]) {
        // (a device's files: put in its trash there by Konrul, off the UI thread)
        let remote: Vec<(String, String)> = paths.iter().filter_map(|p| crate::konrul::split(p)).collect();
        if !remote.is_empty() {
            let me = self.clone();
            self.scope.launch(async move {
                let done = with_context_background(Dispatchers::IO, move || async move {
                    let id = remote[0].0.clone();
                    let theres: Vec<String> = remote.into_iter().filter(|(d, _)| *d == id).map(|(_, t)| t).collect();
                    crate::konrul::delete(&id, &theres)
                })
                .await;
                // (put in words as it is shown)
                if let Err(code) = done {
                    me.ops.tell(format!("konrul:{code}"));
                }
                me.run(&|t: &mut Tabs| t.reload());
            });
            return;
        }
        for path in paths {
            let removed = match std::fs::symlink_metadata(path) {
                Ok(m) if m.is_dir() => std::fs::remove_dir_all(path),
                Ok(_) => std::fs::remove_file(path),
                Err(e) => Err(e),
            };
            if let Err(error) = removed {
                self.ops.tell(format!("{}: {error}", path.display()));
                break;
            }
        }
        self.run(&|t: &mut Tabs| t.reload());
    }

    /// `paths` put in the trash, the folders shown read again; whether there was a trash to put them in. What
    /// couldn't be put there is told, and stops the rest.
    fn put_in_trash(&self, paths: &[PathBuf]) -> bool {
        if paths.is_empty() {
            return false;
        }
        // (a device's: into its own trash, by Konrul)
        if paths.iter().any(|p| crate::konrul::is_remote(p)) {
            self.delete(paths);
            return true;
        }
        let Some(home) = self.trashes.first() else { return false };
        let now = format::trash_date(std::time::SystemTime::now());
        for path in paths {
            if let Err(error) = trash::move_to_trash(path, home, &now) {
                self.ops.tell(format!("{}: {error}", path.display()));
                break;
            }
        }
        self.run(&|t: &mut Tabs| t.reload());
        true
    }

    /// The trash whose list `path` is (its `files/` folder), if it is one.
    fn trash_at(&self, path: &Path) -> Option<Trash> {
        self.trashes.iter().find(|t| t.files() == path).cloned()
    }

    /// The pieces of the path shown for `path`: one, the trash's, for a trash's list.
    fn crumbs_of(&self, path: &Path, tops: &[Top]) -> Vec<Crumb> {
        if crate::recent::is_place(path) {
            return vec![Crumb { label: string_resource(Res::string::places_recent()), path: path.to_path_buf(), place: Some(TopKind::Recent) }];
        }
        if crate::settingsview::is_place(path) {
            return vec![Crumb { label: string_resource(Res::string::places_settings()), path: path.to_path_buf(), place: Some(TopKind::Settings) }];
        }
        match self.trash_at(path) {
            Some(trash) => vec![Crumb { label: string_resource(Res::string::places_trash()), path: trash.files(), place: Some(TopKind::Trash) }],
            None => crumbs(path, tops),
        }
    }

    /// `items` put back where they were, the folders shown read again; what couldn't be (something of its name is
    /// there now) told.
    fn restore(&self, items: &[Trashed]) {
        for item in items {
            if let Err(error) = trash::restore(item) {
                let message = if error.kind() == std::io::ErrorKind::AlreadyExists {
                    string_resource_formatted(Res::string::trash_restore_taken(), &[&item.name, &item.original.display().to_string()])
                } else {
                    format!("{}: {error}", item.original.display())
                };
                self.ops.tell(message);
                break;
            }
        }
        self.run(&|t: &mut Tabs| t.reload());
    }

    /// `items` removed for good, the folders shown read again.
    fn erase(&self, items: &[Trashed]) {
        for item in items {
            if let Err(error) = trash::erase(item) {
                self.ops.tell(format!("{}: {error}", item.name));
                break;
            }
        }
        self.run(&|t: &mut Tabs| t.reload());
    }

    /// The files on the clipboard copied, or moved when they were cut, into the folder shown (Ctrl+V); a cut's
    /// files once taken, the clipboard is emptied (they are no longer where it says).
    fn paste(&self) -> bool {
        let target = self.tabs.borrow().active().path().to_path_buf();
        self.paste_into(&target)
    }

    /// What the clipboard holds copied or moved into `target` (a cut's files into a trash put in it); whether
    /// anything was.
    fn paste_into(&self, target: &Path) -> bool {
        let Some((kind, sources)) = self.clipboard.get_clip_entry_now().as_ref().and_then(files_of_clip) else {
            return false;
        };
        // (into the trash: a cut's files put in it; a copy's are not, a copy can't be thrown away)
        let target = target.to_path_buf();
        // (the files used lately are a list, not a folder: nothing goes into it)
        if crate::tabs::is_page(&target) {
            return false;
        }
        if self.trash_at(&target).is_some() {
            if kind != raf_ops::Kind::Move || sources.iter().any(|s| crate::konrul::is_remote(s)) {
                return false;
            }
            self.clipboard.set_clip_entry_now(None);
            return self.put_in_trash(&sources);
        }
        if kind == raf_ops::Kind::Move {
            self.clipboard.set_clip_entry_now(None);
        }
        self.ops.add(raf_ops::Job { kind, sources, target });
        true
    }

    /// The files a drag carries copied or moved into `target`: copied with Ctrl (or when the source said so),
    /// otherwise moved within a disk and copied to another, as file managers do; a link asked for is not taken.
    fn drop_into(&self, target: &Path, event: &DragAndDropEvent) -> bool {
        let Some((_, sources)) = event.clip_entry().and_then(files_of_clip) else { return false };
        // (a folder dropped on itself: left out)
        let sources: Vec<PathBuf> = sources.into_iter().filter(|s| s != target).collect();
        if sources.is_empty() || crate::tabs::is_page(target) {
            return false;
        }
        // (dropped on the trash: put in it, whatever the drag asked)
        if self.trash_at(target).is_some() {
            if sources.iter().any(|s| crate::konrul::is_remote(s)) {
                return false;
            }
            return self.put_in_trash(&sources);
        }
        let kind = match event.action {
            Some(action) if action == DragAndDropTransferAction::Copy => raf_ops::Kind::Copy,
            Some(action) if action == DragAndDropTransferAction::Link => return false,
            _ if same_disk(&sources[0], target) => raf_ops::Kind::Move,
            _ => raf_ops::Kind::Copy,
        };
        self.ops.add(raf_ops::Job { kind, sources, target: target.to_path_buf() });
        true
    }

    fn is_drop_over(&self, spot: Spot, path: &Path) -> bool {
        self.drop_over.get().is_some_and(|(s, p)| s == spot && p == path)
    }
}

/// Whether two paths are on one disk (a move between them is a rename).
fn same_disk(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::symlink_metadata(a), std::fs::metadata(b)) {
            (Ok(a), Ok(b)) => a.dev() == b.dev(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        a.components().next() == b.components().next()
    }
}

/// Where a folder a drag can be dropped on is shown (a folder may be in several at once: a place, a tab and a
/// piece of the path); only the one under the drag shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Entry,
    Place,
    Tab,
    Crumb,
}

/// A folder a drag can be dropped on: it shows the drag over it (the list itself, the folder shown, doesn't: an
/// entry in it would be hidden by it), and takes the files it carries.
struct DropInto {
    path: PathBuf,
    spot: Option<Spot>,
    act: Act,
}

impl DragAndDropTarget for DropInto {
    fn on_entered(&self, _event: &DragAndDropEvent) {
        if let Some(spot) = self.spot {
            self.act.drop_over.set(Some((spot, self.path.clone())));
        }
    }
    fn on_exited(&self, _event: &DragAndDropEvent) {
        if let Some(spot) = self.spot
            && self.act.is_drop_over(spot, &self.path)
        {
            self.act.drop_over.set(None);
        }
    }
    fn on_ended(&self, _event: &DragAndDropEvent) {
        if self.act.drop_over.get().is_some() {
            self.act.drop_over.set(None);
        }
    }
    fn on_drop(&self, event: &DragAndDropEvent) -> bool {
        self.act.drop_over.set(None);
        self.act.drop_into(&self.path, event)
    }
}

/// `modifier` taking drags of files into the folder `path`, shown as `spot` (none: not shown). The target is
/// remembered: a new one would take the place of the one a drag under way was told about (showing it recomposes),
/// and the drag would end without it.
#[kompozable]
fn drop_into(modifier: Modifier, path: &Path, spot: Option<Spot>, act: &Act) -> Modifier {
    let target: Rc<DropInto> = remember_keyed((spot, path.to_path_buf()), || {
        Rc::new(DropInto { path: path.to_path_buf(), spot, act: act.clone() })
    });
    modifier.drag_and_drop_target(|event: &DragAndDropEvent| event.has_mime_type("text/uri-list"), target)
}

/// `modifier` starting drags of the entry at `path`, with the others selected when it is (an entry not selected is
/// selected as it is dragged): their files, copied or moved where they are dropped, in Raf or another app.
fn drag_files(modifier: Modifier, path: &Path, act: &Act) -> Modifier {
    let (path, act) = (path.to_path_buf(), act.clone());
    modifier.drag_and_drop_source(move |start: Offset| {
        let selection = act.tabs.borrow().active().selection.clone();
        let paths = if selection.contains(&path) {
            selection
        } else {
            let one = path.clone();
            act.run(&move |t: &mut Tabs| t.active_mut().select(one.clone()));
            vec![path.clone()]
        };
        Some(DragAndDropTransferData {
            clip_entry: files_clip(&paths, false),
            supported_actions: vec![DragAndDropTransferAction::Copy, DragAndDropTransferAction::Move],
            // (held where it was taken, not by its middle: a row is as wide as the list)
            drag_decoration_offset: Some(start),
            ..Default::default()
        })
    })
}

#[kompozable]
#[allow(clippy::too_many_arguments)]
pub fn Desktop(
    tabs: Rc<RefCell<Tabs>>,
    tops: Vec<Top>,
    show_hidden: bool,
    sort: Sort,
    set_view: Rc<dyn Fn(bool, Sort)>,
    marks: Marks,
    looks: Looks,
    version: MutableState<u64>,
    ops: Ops,
    prefs: MutableState<crate::settings::Prefs>,
    compact: bool,
) {
    let _ = version.get();
    let asking = remember(|| mutable_state_of(None::<Asking>));
    let sheet = remember(|| mutable_state_of(false));
    let drawer = remember_drawer_state(DrawerValue::Closed);
    let search_focus = remember(FocusRequester::new);
    let drop_over = remember(|| mutable_state_of(None::<(Spot, PathBuf)>));
    let trashes: Rc<Vec<Trash>> = {
        let mounts: Vec<PathBuf> = tops.iter().filter(|t| !matches!(t.kind, TopKind::Bookmark | TopKind::Picked | TopKind::Home | TopKind::Phone | TopKind::Computer) && crate::places::unmounted_id(&t.path).is_none()).map(|t| t.path.clone()).collect();
        let home = if cfg!(target_os = "android") { None } else { Trash::home() };
        Rc::new(home.map(|h| trash::trashes(&h, &mounts)).unwrap_or_default())
    };
    let scope = remember_coroutine_scope();
    let act = Act {
        tabs: tabs.clone(),
        version,
        ops: ops.clone(),
        clipboard: LocalClipboard.current(),
        drop_over,
        trashes,
        prefs,
        asking,
        search_focus,
        scope,
        compact,
        target: remember(|| Rc::new(RefCell::new(None))),
        drawer: compact.then(|| drawer.clone()),
        sheet,
        marks: marks.clone(),
        looks,
    };
    FollowSearch(act.clone());
    FollowDevices(act.clone());
    WatchFolders(act.clone());
    OpsDialogs(ops.clone());
    AskingDialog(act.clone());
    // (Ctrl+F anywhere in the window: to the search box)
    let find = act.search_focus.clone();
    let root_keys = move |event: &KeyEvent| {
        let command = event.is_ctrl_pressed() || event.is_meta_pressed();
        if event.r#type == KeyEventType::KeyDown && command && event.key == kompoz::ui::input::Key::F {
            find.request_focus();
            true
        } else {
            false
        }
    };
    // (the tabs, the toolbar, the folder shown and the panel of what is selected: right of the places, or alone)
    let shown = {
        let (act, marks, tabs, set_view, tops) = (act.clone(), marks.clone(), tabs.clone(), set_view.clone(), tops.clone());
        Rc::new(move |modifier: Modifier| {
        let (act, marks, tabs, set_view, tops) = (act.clone(), marks.clone(), tabs.clone(), set_view.clone(), tops.clone());
        Column(modifier = modifier, content = move || {
            TabBar(act.clone());
            Toolbar(act.clone(), tops.clone(), show_hidden);
            // (on a phone, while something is selected: what is done to it most, at hand)
            if act.compact {
                SelectionBar(act.clone());
            }
            // (the compact layout shows a grid only, its details in a sheet)
            let (mode, details) = (tabs.borrow().mode, tabs.borrow().details);
            let (mode, details) = if act.compact { (ViewMode::Grid, false) } else { (mode, details) };
            let (act, marks, tabs, set_view, tops) = (act.clone(), marks.clone(), tabs.clone(), set_view.clone(), tops.clone());
            Row(modifier = Modifier.fill_max_width().weight(1.0), content = move || {
                let (act, marks, tabs, set_view) = (act.clone(), marks.clone(), tabs.clone(), set_view.clone());
                let title = act.crumbs_of(tabs.borrow().active().path(), &tops).pop().map(|c| c.label).unwrap_or_default();
                // (the details' columns shown as the list's width has room for them, read as it changes)
                let width = remember(|| mutable_state_of(f32::INFINITY));
                let columns = Columns::for_width(width.get());
                let density = LocalDensity.current();
                let measured = Modifier.on_size_changed({
                    let width = width.clone();
                    move |size: IntSize| width.set(density.to_dp(size.width as f32).0)
                });
                Column(modifier = measured.weight(1.0).fill_max_height(), content = move || {
                    let shown_path = tabs.borrow().active().path().to_path_buf();
                    if crate::settingsview::is_place(&shown_path) {
                        Text(
                            title.clone(),
                            style = MaterialTheme::typography().headline_small,
                            font_size = fluid_sp(20.sp(), 28.sp()),
                            modifier = Modifier.padding_sides(start = 24.dp(), top = 12.dp()),
                        );
                        let set_mode = act.on_value(|t: &mut Tabs, mode: ViewMode| t.mode = mode);
                        let views = (!act.compact).then_some((mode, set_mode));
                        crate::settingsview::SettingsPage(show_hidden, sort, set_view.clone(), views, act.prefs.clone());
                        return;
                    }
                    if let Some(trash) = act.trash_at(&shown_path) {
                        let selection = tabs.borrow().active().selection.clone();
                        TrashView(title.clone(), trash, selection, columns, act.clone());
                        return;
                    }
                    // (a search's results in place of the folder's entries)
                    let searching = tabs.borrow().active().search.as_ref().map(|s| (s.query.clone(), s.found.clone()));
                    if let Some((query, found)) = searching {
                        let title = string_resource_formatted(Res::string::search_title(), &[&query]);
                        FolderHeader(title, show_hidden, Some(sort), set_view.clone());
                        if mode == ViewMode::Details {
                            let set_view = set_view.clone();
                            Header(sort, columns, Some(Rc::new(move |key: SortKey| {
                                let descending = if sort.key == key { !sort.descending } else { false };
                                set_view(show_hidden, Sort { key, descending, ..sort });
                            }) as Rc<dyn Fn(SortKey)>));
                        }
                        if let Some(code) = &found.failed {
                            Note(konrul_message(code));
                            return;
                        }
                        if !found.done {
                            IndeterminateLinearProgressIndicator(modifier = Modifier.fill_max_width().height(2.dp()));
                        } else if found.cut {
                            Note(string_resource_formatted(Res::string::search_cut(), &[&raf_vfs::search::LIMIT.to_string()]));
                        }
                        if found.done && found.entries.is_empty() {
                            Note(string_resource(Res::string::search_none()));
                        } else {
                            let selection = tabs.borrow().active().selection.clone();
                            FileList(shown(&found.entries, true, sort), selection, mode, columns, act.clone(), marks.clone(), Some(shown_path.clone()));
                        }
                        return;
                    }
                    // (the files used lately keep their order, the latest first: no sorting there)
                    let recent = crate::recent::is_place(&shown_path);
                    FolderHeader(title.clone(), show_hidden, (!recent).then_some(sort), set_view.clone());
                    if mode == ViewMode::Details {
                        let set_view = set_view.clone();
                        // (a column's title sorts by it; again, the other way)
                        let sort_by: Option<Rc<dyn Fn(SortKey)>> = (!recent).then(|| {
                            Rc::new(move |key: SortKey| {
                                let descending = if sort.key == key { !sort.descending } else { false };
                                set_view(show_hidden, Sort { key, descending, ..sort });
                            }) as Rc<dyn Fn(SortKey)>
                        });
                        Header(sort, columns, sort_by);
                    }
                    let tab = &tabs.borrow().list[tabs.borrow().active];
                    match &tab.entries {
                        Ok(entries) if recent => {
                            let entries = raf_vfs::visible(entries.clone(), show_hidden);
                            if entries.is_empty() {
                                Note(string_resource(Res::string::recent_none()));
                            } else {
                                FileList(entries, tab.selection.clone(), mode, columns, act.clone(), marks.clone(), None);
                            }
                        }
                        Ok(entries) => FileList(shown(entries, show_hidden, sort), tab.selection.clone(), mode, columns, act.clone(), marks.clone(), None),
                        Err(message) if message == crate::konrul::LOADING => Note(string_resource(Res::string::konrul_loading())),
                        Err(message) if crate::konrul::is_remote(&shown_path) => Note(konrul_message(message)),
                        Err(message) => Note(string_resource_formatted(Res::string::folder_unreadable(), &[message])),
                    }
                });
                // (Raf's own pages are no folder to tell of: the panel only for what is selected in them)
                let page = crate::tabs::is_page(tabs.borrow().active().path());
                if details && !(page && tabs.borrow().active().selection.is_empty()) {
                    VerticalDivider();
                    Panel(act.clone(), show_hidden);
                }
            });
            OpsBar(act.ops.clone());
        });
        }) as Rc<dyn Fn(Modifier)>
    };
    if compact {
        Compact(tops.clone(), act.clone(), show_hidden, shown);
        return;
    }
    Row(modifier = Modifier.fill_max_size().on_key_event(root_keys), content = move || {
        Places(tops.clone(), tabs.borrow().active().path().to_path_buf(), act.clone());
        VerticalDivider();
        shown(Modifier.weight(1.0).fill_max_height());
    });
}

/// The compact layout (a phone held upright): the places in a drawer dragged in from the left edge (or opened by the
/// toolbar's ☰; closed as a place is gone to, by a tap outside it or the back gesture), the folder shown filling
/// the screen, what is selected told in a sheet from the bottom; the back gesture goes back in the tab's history.
#[kompozable]
fn Compact(tops: Vec<Top>, act: Act, show_hidden: bool, shown: Rc<dyn Fn(Modifier)>) {
    let Some(drawer) = act.drawer.clone() else { return };
    let here = act.tabs.borrow().active().path().to_path_buf();
    // (a place gone to: the drawer closes)
    LaunchedEffect(here.clone(), {
        let drawer = drawer.clone();
        async move { drawer.close().await }
    });
    let can_go_back = act.tabs.borrow().active().can_go_back();
    BackHandler(enabled = can_go_back, on_back = {
        let back = act.on(back_bare);
        move || back()
    });
    BackHandler(enabled = drawer.is_open(), on_back = {
        let (drawer, scope) = (drawer.clone(), act.scope.clone());
        move || {
            let drawer = drawer.clone();
            scope.launch(async move { drawer.close().await });
        }
    });
    // (plyGround's glass: the drawer frosted, as the menus are)
    let shape = DrawerDefaults::shape();
    let glass = crate::look::frosted(shape.clone());
    let frost = crate::look::frost(MaterialTheme::color_scheme().surface_container_low);
    let places_act = act.clone();
    ModalNavigationDrawer(
        drawer_content = move || {
            let (tops, act, here) = (tops.clone(), places_act.clone(), here.clone());
            ModalDrawerSheet(modifier = glass.clone(), drawer_shape = shape.clone(), drawer_container_color = frost, content = move || {
                Places(tops.clone(), here.clone(), act.clone());
            });
        },
        drawer_state = Some(drawer.clone()),
        content = move || {
            shown(Modifier.fill_max_size());
        },
    );
    DetailsSheet(act.clone(), show_hidden);
}

/// The user's own folders the places list, in this order (as a file manager's side shows them).
const USER_FOLDERS: [(UserDirectory, fn() -> ImageVector); 6] = [
    (UserDirectory::Pictures, || crate::icons::image()),
    (UserDirectory::Videos, || crate::icons::film()),
    (UserDirectory::Music, || crate::icons::music()),
    (UserDirectory::Downloads, || crate::icons::download()),
    (UserDirectory::Documents, || crate::icons::text()),
    (UserDirectory::Desktop, || crate::icons::desktop()),
];

/// A place in the list: where it goes, its name and icon.
#[derive(Clone)]
struct Place {
    path: PathBuf,
    label: String,
    icon: ImageVector,
    /// A drive's free and total bytes, where known.
    space: Option<(u64, u64)>,
    /// What kind of place (none: one of the user's own folders).
    kind: Option<TopKind>,
    /// The storage volume it is (a drive's).
    volume: Option<kompoz::storage_volumes::StorageVolume>,
}

impl Place {
    fn of(top: &Top) -> Place {
        Place { path: top.path.clone(), label: top.label.clone(), icon: top_icon(top.kind), space: top.space, kind: Some(top.kind), volume: top.volume.clone() }
    }

    /// Whether it is a folder things can go into (not a list: the files used lately, the Settings, a trash).
    fn is_folder(&self) -> bool {
        !matches!(self.kind, Some(TopKind::Recent | TopKind::Settings | TopKind::Trash))
    }
}

/// The places, in groups: the home folder and the user's own folders (where the system says they are, those there
/// are), the bookmarks, the drives under "Storage", each with how full it is. A click opens one in the tab shown.
#[kompozable]
fn Places(tops: Vec<Top>, shown: PathBuf, act: Act) {
    let scroll = remember_scroll_state();
    let home = tops.iter().find(|t| t.kind == TopKind::Home).map(Place::of);
    let mut own: Vec<Place> = home.clone().into_iter().collect();
    own.extend(USER_FOLDERS.iter().filter_map(|(dir, icon)| {
        let path = user_directory_path(*dir).filter(|p| p.is_dir() && Some(p) != home.as_ref().map(|h| &h.path))?;
        let label = path.file_name()?.to_string_lossy().into_owned();
        Some(Place { path, label, icon: icon(), space: None, kind: None, volume: None })
    }));
    // (the files used lately, after the home folder: the desktop's apps keep their list, a phone has none)
    if !cfg!(target_os = "android") {
        let at = own.len().min(1);
        own.insert(at, Place {
            path: PathBuf::from(crate::recent::PLACE),
            label: string_resource(Res::string::places_recent()),
            icon: top_icon(TopKind::Recent),
            space: None,
            kind: Some(TopKind::Recent),
            volume: None,
        });
    }
    let marks: Vec<Place> = tops.iter().filter(|t| matches!(t.kind, TopKind::Bookmark | TopKind::Picked)).map(Place::of).collect();
    let drives: Vec<Place> = tops
        .iter()
        .filter(|t| !matches!(t.kind, TopKind::Bookmark | TopKind::Picked | TopKind::Home | TopKind::Phone | TopKind::Computer))
        .map(Place::of)
        .collect();
    // (the devices paired with Konrul, under "Devices")
    let devices: Vec<Place> = tops.iter().filter(|t| matches!(t.kind, TopKind::Phone | TopKind::Computer)).map(Place::of).collect();
    // (the home trash's list: its folders made if there are none yet, so it can be shown)
    let bin: Vec<Place> = act
        .trashes
        .first()
        .map(|t| {
            let _ = std::fs::create_dir_all(t.files());
            let _ = std::fs::create_dir_all(t.dir.join("info"));
            Place { path: t.files(), label: string_resource(Res::string::places_trash()), icon: top_icon(TopKind::Trash), space: None, kind: Some(TopKind::Trash), volume: None }
        })
        .into_iter()
        .collect();
    // (the Settings, kept at the bottom whatever scrolls above it)
    let settings = vec![Place {
        path: PathBuf::from(crate::settingsview::PLACE),
        label: string_resource(Res::string::places_settings()),
        icon: top_icon(TopKind::Settings),
        space: None,
        kind: Some(TopKind::Settings),
        volume: None,
    }];
    // (in the compact layout's drawer always open, as wide as it)
    let compact = act.compact;
    let open = compact || act.tabs.borrow().places_open;
    let toggle = act.on(|t: &mut Tabs| t.places_open = !t.places_open);
    let width = if compact {
        Modifier.fill_max_width()
    } else if open {
        // (as wide as last dragged, else as the window makes them)
        match act.tabs.borrow().places_width {
            Some(dragged) => Modifier.width(dragged.min(places_widest()).dp()),
            None => Modifier.width(fluid(PLACES_WIDTH.0.dp(), PLACES_WIDTH.1.dp())),
        }
    } else {
        Modifier.width(RAIL_WIDTH.dp())
    };
    // (plyGround's sidebar: a darker glass than the content's; the drawer's sheet has its own)
    let side = if compact {
        Color::Transparent
    } else {
        let scheme = MaterialTheme::color_scheme();
        let dark = scheme.surface.luminance() < 0.5;
        let tint = crate::look::tint(&scheme, dark, act.prefs.get().wallpaper);
        crate::look::panel_layer(tint, scheme.surface_container, crate::look::behind())
    };
    // (their width now, px: where a drag starts from)
    let measured = remember(|| Rc::new(std::cell::Cell::new(0)));
    let width = width.on_size_changed({
        let measured = measured.clone();
        move |size: IntSize| measured.set(size.width)
    });
    let edge_act = act.clone();
    Box(modifier = width.fill_max_height().background(side), content = move || {
    let (own, marks, drives, devices, bin, shown, act, settings) = (own.clone(), marks.clone(), drives.clone(), devices.clone(), bin.clone(), shown.clone(), act.clone(), settings.clone());
    Column(modifier = Modifier.fill_max_size(), content = move || {
        if compact {
            Text(crate::TITLE, style = MaterialTheme::typography().title_large, modifier = Modifier.padding_sides(start = 28.dp(), top = 20.dp(), bottom = 8.dp()));
        } else {
            Spacer(modifier = Modifier.height(8.dp()));
        }
        let (own, marks, drives, devices, bin, shown, act) = (own.clone(), marks.clone(), drives.clone(), devices.clone(), bin.clone(), shown.clone(), act.clone());
        let (settings, settings_shown, settings_act) = (settings.clone(), shown.clone(), act.clone());
        Column(
            modifier = Modifier.weight(1.0).vertical_scroll(&scroll).padding_hv(if open { 12.dp() } else { 0.dp() }, 4.dp()),
            horizontal_alignment = Alignment::CenterHorizontally,
            content = move || {
                if open {
                    PlaceGroup(None, own.clone(), shown.clone(), act.clone());
                    PlaceGroup(Some(string_resource(Res::string::places_bookmarks())), marks.clone(), shown.clone(), act.clone());
                    PlaceGroup(Some(string_resource(Res::string::places_storage())), drives.clone(), shown.clone(), act.clone());
                    PlaceGroup(Some(string_resource(Res::string::places_devices())), devices.clone(), shown.clone(), act.clone());
                    // (its own group at the end, with a line above it and no title)
                    PlaceGroup(Some(String::new()), bin.clone(), shown.clone(), act.clone());
                } else {
                    for (index, group) in [own.clone(), marks.clone(), drives.clone(), devices.clone(), bin.clone()].into_iter().enumerate() {
                        if index > 0 && !group.is_empty() {
                            HorizontalDivider(modifier = Modifier.padding_hv(16.dp(), 8.dp()));
                        }
                        for place in group {
                            let go = place_go(&place, &act, false);
                            let icon = place.icon.clone();
                            let label = place.label.clone();
                            let (menu, at) = (remember(|| mutable_state_of(false)), remember(|| Rc::new(std::cell::Cell::new(Offset::Zero))));
                            let clicks = place_clicks(drop_into(Modifier, &place.path, Some(Spot::Place), &act), &place, &act, &menu, &at);
                            let selected = shown == place.path || act.is_drop_over(Spot::Place, &place.path);
                            let act = act.clone();
                            Box(content = move || {
                                let (go, icon, label, clicks) = (go.clone(), icon.clone(), label.clone(), clicks.clone());
                                Tip(label.clone(), move || {
                                    let (go, icon, label) = (go.clone(), icon.clone(), label.clone());
                                    NavigationRailItem(
                                        selected,
                                        on_click = move || go(),
                                        icon = move || VectorIcon(icon.clone(), Some(label.clone())),
                                        modifier = clicks.clone(),
                                        always_show_label = false,
                                    );
                                });
                                PlaceMenu(menu.clone(), at.get(), place.clone(), act.clone());
                            });
                        }
                    }
                }
            },
        );
        Column(
            modifier = Modifier.padding_hv(if open { 12.dp() } else { 0.dp() }, 8.dp()),
            horizontal_alignment = Alignment::CenterHorizontally,
            content = move || {
                if open {
                    PlaceGroup(None, settings.clone(), settings_shown.clone(), settings_act.clone());
                } else {
                    let place = settings[0].clone();
                    let go = settings_act.on({
                        let path = place.path.clone();
                        move |t: &mut Tabs| t.active_mut().go(path.clone())
                    });
                    let (icon, label) = (place.icon.clone(), place.label.clone());
                    let selected = settings_shown == place.path;
                    Tip(label.clone(), move || {
                        let (go, icon, label) = (go.clone(), icon.clone(), label.clone());
                        NavigationRailItem(
                            selected,
                            on_click = move || go(),
                            icon = move || VectorIcon(icon.clone(), Some(label.clone())),
                            always_show_label = false,
                        );
                    });
                }
            },
        );
    });
    if !compact && open {
        PlacesEdge(edge_act.clone(), measured.clone());
    }
    if !compact {
        let toggle = toggle.clone();
        Box(modifier = Modifier.align(Alignment::CenterEnd), content = move || PlacesHandle(open, toggle.clone()));
    }
    });
}

/// How narrow and how wide the places can be dragged (dp).
const PLACES_DRAGGED: (f32, f32) = (200.0, 440.0);

/// The widest the places can be in this window (dp): their most, and no more than 40% of it, so the folder keeps its
/// room (a phone turned wide has little of it).
#[kompozable]
fn places_widest() -> f32 {
    let window = LocalDensity.current().to_dp(LocalWindowInfo.current().container_size().width as f32).0;
    PLACES_DRAGGED.1.min(window * 0.4)
}

/// The places' right edge, the whole height: dragged, it makes them wider or narrower (kept across restarts); a
/// double click gives them back the window's width.
#[kompozable]
fn PlacesEdge(act: Act, measured: Rc<std::cell::Cell<i32>>) {
    let density = LocalDensity.current();
    let widest = places_widest();
    let drag = remember_draggable_state({
        let act = act.clone();
        move |delta: f32| {
            // (a press's own drag, still: nothing dragged, so a double click's width isn't kept)
            if delta == 0.0 {
                return;
            }
            let now = act.tabs.borrow().places_width.unwrap_or_else(|| density.to_dp(measured.get() as f32).0);
            let next = (now + density.to_dp(delta).0).clamp(PLACES_DRAGGED.0, widest.max(PLACES_DRAGGED.0));
            act.run(&move |t: &mut Tabs| t.places_width = Some(next));
        }
    });
    // (a double click: two presses within the system's double-click time; the drag takes the presses, so they are
    // counted as they come)
    let reset = act.on(|t: &mut Tabs| t.places_width = None);
    let last = remember(|| Rc::new(std::cell::Cell::new(i64::MIN / 2)));
    let timeout = LocalViewConfiguration.current().double_tap_timeout_millis();
    Box(
        modifier = Modifier
            .align(Alignment::CenterEnd)
            .fill_max_height()
            .width(6.dp())
            .pointer_hover_icon(kompoz::ui::platform::PointerIcon::ResizeHorizontal)
            .on_pointer_event(kompoz::ui::input::PointerEventType::Press, move |_, event| {
                if let Some(change) = event.changes.first() {
                    if change.uptime_millis - last.get() <= timeout {
                        last.set(i64::MIN / 2);
                        reset();
                    } else {
                        last.set(change.uptime_millis);
                    }
                }
            })
            .draggable(drag, Orientation::Horizontal, start_drag_immediately = true),
        content = || {},
    );
}

/// The handle at the places' right edge, halfway down: a click opens them to their names or narrows them to their
/// icons, its arrow turning to point the way they go.
#[kompozable]
fn PlacesHandle(open: bool, toggle: Rc<dyn Fn()>) {
    let colors = MaterialTheme::color_scheme();
    let turn = animate_float_as_state(if open { 0.0 } else { 180.0 }).get();
    let label = string_resource(if open { Res::string::places_close() } else { Res::string::places_open() });
    Tip(label.clone(), move || {
    let (toggle, label) = (toggle.clone(), label.clone());
    let shape: Arc<dyn Shape> = Arc::new(RoundedCornerShape(12.dp()));
    Box(
        modifier = Modifier
            .padding_sides(end = 2.dp())
            .size_wh(20.dp(), 48.dp())
            .clip(RoundedCornerShape(12.dp()))
            .background(colors.surface_container_highest, shape)
            .clickable(move || toggle())
            .semantics(move |s| s.set_content_description(label.clone())),
        content_alignment = Alignment::Center,
        content = move || {
            VectorIcon(crate::icons::chevron_left(), None, modifier = Modifier.size(18.dp()).rotate(turn), tint = colors.on_surface_variant);
        },
    );
    });
}

/// A group of places, under its title (the first group has none).
#[kompozable]
fn PlaceGroup(title: Option<String>, places: Vec<Place>, shown: PathBuf, act: Act) {
    if places.is_empty() {
        return;
    }
    let colors = MaterialTheme::color_scheme();
    if let Some(title) = title {
        HorizontalDivider(modifier = Modifier.padding_hv(12.dp(), 8.dp()));
        if title.is_empty() {
            // (a group of its own, with only the line above it)
        } else {
        Text(title, style = MaterialTheme::typography().title_small, color = colors.on_surface_variant, modifier = Modifier.padding_hv(16.dp(), 8.dp()));
        }
    }
    for place in places {
        let go = place_go(&place, &act, false);
        let icon = place.icon.clone();
        let space = place.space;
        let (menu, at) = (remember(|| mutable_state_of(false)), remember(|| Rc::new(std::cell::Cell::new(Offset::Zero))));
        let clicks = place_clicks(drop_into(Modifier, &place.path, Some(Spot::Place), &act), &place, &act, &menu, &at);
        let (menu_place, menu_act) = (place.clone(), act.clone());
        let (shown, act) = (shown.clone(), act.clone());
        Box(content = move || {
        let (place, go, icon, shown, act) = (place.clone(), go.clone(), icon.clone(), shown.clone(), act.clone());
        NavigationDrawerItem(
            label = move || {
                let label = place.label.clone();
                Column(content = move || {
                    let label = label.clone();
                    CutName(label.clone(), Modifier, move |modifier, on_layout| {
                        Text(label.clone(), max_lines = 1, overflow = TextOverflow::Ellipsis, modifier = modifier, on_text_layout = on_layout);
                    });
                    if let Some((free, total)) = space {
                        DriveSpace(free, total);
                    }
                });
            },
            selected = shown == place.path || act.is_drop_over(Spot::Place, &place.path),
            on_click = move || go(),
            icon = Some(Rc::new(move || VectorIcon(icon.clone(), None)) as Rc<dyn Fn()>),
            modifier = clicks.clone().height(if space.is_some() { 64.dp() } else { 44.dp() }),
        );
        PlaceMenu(menu.clone(), at.get(), menu_place.clone(), menu_act.clone());
        });
    }
}

/// What a click on `place` does: it shown in the tab (`new_tab`: in a new one); a volume that isn't mounted mounted
/// first, a locked one's passphrase asked.
fn place_go(place: &Place, act: &Act, new_tab: bool) -> Rc<dyn Fn()> {
    if let Some(volume) = place.volume.clone().filter(|_| crate::places::unmounted_id(&place.path).is_some()) {
        let act = act.clone();
        return Rc::new(move || act.mount(volume.clone(), new_tab));
    }
    let path = place.path.clone();
    if new_tab { act.on(move |t: &mut Tabs| t.open(path.clone())) } else { act.on(move |t: &mut Tabs| t.active_mut().go(path.clone())) }
}

/// A place's menu: the platform's own (a right click, a long press, the Menu key), else Raf's (`menu`) where it was
/// asked for (`at`).
#[kompozable]
fn place_clicks(modifier: Modifier, place: &Place, act: &Act, menu: &MutableState<bool>, at: &Rc<std::cell::Cell<Offset>>) -> Modifier {
    let actions = Rc::new(place_actions(place, act));
    let look = menu_look();
    let fallback: Rc<dyn Fn(Offset)> = {
        let (menu, at) = (menu.clone(), at.clone());
        Rc::new(move |where_: Offset| {
            at.set(where_);
            menu.set(true);
        })
    };
    modifier.platform_context_menu(fallback = Some(fallback), items = move |scope: &MenuScope| menu_items(scope, &actions, look))
}

/// What can be done to a place: opened here or in a new tab; a folder's also something pasted into it, bookmarked
/// (or no longer), its path copied.
#[kompozable]
fn place_actions(place: &Place, act: &Act) -> Vec<Action> {
    use kompoz::storage_volumes::StorageVolumeAction as Do;
    let mut list = Vec::new();
    let path = place.path.clone();
    list.push(Action::item(string_resource(Res::string::details_open()), crate::icons::external(), place_go(place, act, false)));
    list.push(Action::item(string_resource(Res::string::details_new_tab()), crate::icons::tab(), place_go(place, act, true)));
    // (a drive's: mounted, unlocked, unmounted, ejected as it can be now)
    if let Some(volume) = &place.volume {
        let mut first = true;
        for (action, label, icon) in [
            (Do::Unlock, Res::string::volume_unlock(), crate::icons::key()),
            (Do::Mount, Res::string::volume_mount(), crate::icons::hard_drive()),
            (Do::Unmount, Res::string::volume_unmount(), crate::icons::close()),
            (Do::Eject, Res::string::volume_eject(), crate::icons::arrow_up()),
        ] {
            if !volume.can(action) {
                continue;
            }
            let (act, volume) = (act.clone(), volume.clone());
            let item = Action::item(string_resource(label), icon, Rc::new(move || match action {
                Do::Mount | Do::Unlock => act.mount(volume.clone(), false),
                _ => act.unmount(volume.clone(), action == Do::Eject),
            }));
            list.push(if std::mem::take(&mut first) { item.apart() } else { item });
        }
        if crate::places::unmounted_id(&path).is_some() {
            return list;
        }
    }
    if place.is_folder() {
        let (paster, target) = (act.clone(), path.clone());
        list.push(Action { label: string_resource(Res::string::action_paste()), icon: crate::icons::paste(), button: false, bar: false, children: Vec::new(), apart: false, swatch: None, run: Rc::new(move || {
            paster.paste_into(&target);
        }) });
    }
    // (a device: no bookmark, no path of its own to copy)
    if place.is_folder() && !crate::konrul::is_remote(&path) {
        let on = act.marks.has(&path);
        let (set, marked) = (act.marks.set.clone(), path.clone());
        let text = string_resource(if on { Res::string::bookmark_remove() } else { Res::string::bookmark_add() });
        list.push(Action { label: text, icon: crate::icons::star(), button: false, bar: false, run: Rc::new(move || set(marked.clone(), !on)), children: Vec::new(), apart: false, swatch: None });
        let (copier, copied) = (act.clone(), path.clone());
        list.push(Action { label: string_resource(Res::string::details_copy_path()), icon: crate::icons::link(), button: false, bar: false, run: Rc::new(move || copier.copy_path(&copied)), children: Vec::new(), apart: false, swatch: None });
    }
    list
}

/// A place's menu, while `open`, at `at` in its box.
#[kompozable]
fn PlaceMenu(open: MutableState<bool>, at: Offset, place: Place, act: Act) {
    if !open.get() {
        return;
    }
    let actions = place_actions(&place, &act);
    MenuAt(open, at, actions);
}

/// How full a drive is, under its name: a thin bar and its used space of its size.
#[kompozable]
fn DriveSpace(free: u64, total: u64) {
    let colors = MaterialTheme::color_scheme();
    let used = total.saturating_sub(free);
    let part = if total == 0 { 0.0 } else { used as f32 / total as f32 };
    LinearProgressIndicator(move || part, modifier = Modifier.width(120.dp()).padding_hv(0.dp(), 4.dp()));
    Text(
        string_resource_formatted(Res::string::space_used(), &[&format::size(used), &format::size(total)]),
        style = MaterialTheme::typography().label_small,
        color = colors.on_surface_variant,
    );
}

/// The tabs, one of them shown, closed by their ×; a + opens a tab of the folder shown.
#[kompozable]
fn TabBar(act: Act) {
    let (names, active) = {
        let tabs = act.tabs.borrow();
        (
            tabs.list
                .iter()
                .map(|t| {
                    // (a trash's list under the trash's name, not its folder's)
                    let name = if act.trash_at(t.path()).is_some() {
                        string_resource(Res::string::places_trash())
                    } else if crate::recent::is_place(t.path()) {
                        string_resource(Res::string::places_recent())
                    } else if crate::settingsview::is_place(t.path()) {
                        string_resource(Res::string::places_settings())
                    } else {
                        t.name()
                    };
                    (name, t.path().to_path_buf())
                })
                .collect::<Vec<_>>(),
            tabs.active,
        )
    };
    Row(modifier = Modifier.fill_max_width(), vertical_alignment = Alignment::CenterVertically, content = move || {
        let (names, act2) = (names.clone(), act.clone());
        Box(modifier = Modifier.weight(1.0), content = move || {
            let (names, act) = (names.clone(), act2.clone());
            PrimaryScrollableTabRow(active as i32, edge_padding = 0.dp(), container_color = Color::Transparent, tabs = move || {
                let many = names.len() > 1;
                for (index, (name, path)) in names.iter().cloned().enumerate() {
                    let show = act.on(move |t: &mut Tabs| t.active = index);
                    let close = act.on(move |t: &mut Tabs| t.close(index));
                    // (a drag dropped on a tab: into its folder)
                    let over = act.is_drop_over(Spot::Tab, &path);
                    let target = drop_into(Modifier, &path, Some(Spot::Tab), &act);
                    Tab(index == active, on_click = move || show(), content = move || {
                        let close = close.clone();
                        let colors = MaterialTheme::color_scheme();
                        Row(
                            modifier = target
                                .clone()
                                .background(if over { colors.primary_container } else { Color::Transparent })
                                .padding_sides(start = 16.dp(), end = if many { 4.dp() } else { 16.dp() })
                                .height(48.dp()),
                            vertical_alignment = Alignment::CenterVertically,
                            content = move || {
                                Text(name.clone(), max_lines = 1);
                                if many {
                                    let close = close.clone();
                                    Tip(string_resource(Res::string::tab_close()), move || {
                                        let close = close.clone();
                                        IconButton(on_click = move || close(), modifier = Modifier.size(32.dp()), content = || {
                                            VectorIcon(crate::icons::close(), Some(string_resource(Res::string::tab_close())), modifier = Modifier.size(16.dp()));
                                        });
                                    });
                                }
                            },
                        );
                    });
                }
            });
        });
        let add = act.on(|t: &mut Tabs| {
            let path = t.active().path().to_path_buf();
            t.open(path);
        });
        Tip(string_resource(Res::string::tab_new()), move || {
            let add = add.clone();
            IconButton(on_click = move || add(), content = || {
                VectorIcon(crate::icons::add(), Some(string_resource(Res::string::tab_new())));
            });
        });
    });
}

/// Back, forward and up, the folder's path as pieces to click, and how the folder is shown.
#[kompozable]
fn Toolbar(act: Act, tops: Vec<Top>, show_hidden: bool) {
    if act.compact {
        CompactToolbar(act, tops, show_hidden);
        return;
    }
    let (back, forward, up, path) = {
        let tabs = act.tabs.borrow();
        let tab = tabs.active();
        let up = tab.can_go_up() && act.trash_at(tab.path()).is_none();
        (tab.can_go_back(), tab.can_go_forward(), up, act.crumbs_of(tab.path(), &tops))
    };
    // (the toolbar's width, read as it changes: the buttons at its end get what the path leaves them)
    let width = remember(|| mutable_state_of(f32::INFINITY));
    let density = LocalDensity.current();
    // (the search box only where there is a folder to look in)
    let searchable = !crate::tabs::is_page(act.tabs.borrow().active().path()) && act.trash_at(act.tabs.borrow().active().path()).is_none();
    let search_room = if searchable { SEARCH_WIDTH + 8.0 } else { 0.0 };
    let buttons_room = (width.get() - TOOLBAR_FIXED - PATH_LEAST - search_room).max(48.0);
    Row(
        modifier = Modifier
            .fill_max_width()
            .on_size_changed({
                let width = width.clone();
                move |size: IntSize| width.set(density.to_dp(size.width as f32).0)
            })
            .height(48.dp())
            .padding_sides(start = 4.dp(), end = 16.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            let go_back = act.on(|t: &mut Tabs| t.active_mut().back());
            Tip(string_resource(Res::string::go_back()), move || {
                let go_back = go_back.clone();
                IconButton(on_click = move || go_back(), enabled = back, content = || {
                    VectorIcon(crate::icons::arrow_back(), Some(string_resource(Res::string::go_back())));
                });
            });
            let go_forward = act.on(|t: &mut Tabs| t.active_mut().forward());
            Tip(string_resource(Res::string::go_forward()), move || {
                let go_forward = go_forward.clone();
                IconButton(on_click = move || go_forward(), enabled = forward, content = || {
                    VectorIcon(crate::icons::arrow_forward(), Some(string_resource(Res::string::go_forward())));
                });
            });
            let go_up = act.on(|t: &mut Tabs| t.active_mut().up());
            Tip(string_resource(Res::string::go_up()), move || {
                let go_up = go_up.clone();
                IconButton(on_click = move || go_up(), enabled = up, content = || {
                    VectorIcon(crate::icons::arrow_up(), Some(string_resource(Res::string::go_up())));
                });
            });
            PathBar(path.clone(), act.clone(), PATH_LEAST);
            if searchable {
                SearchBox(act.clone(), show_hidden, Modifier.padding_sides(start = 8.dp()).width(SEARCH_WIDTH.dp()), None);
            }
            // (what doesn't fit in a narrow window goes into a ⋮ menu: the details panel's button last, the views
            // before it)
            let act = act.clone();
            AdaptiveRow(
                modifier = Modifier.width_in(max = buttons_room.dp()),
                overflow = Overflow::Menu,
                horizontal_arrangement = Arrangement::spaced_by(0.dp()),
                content = move || {
            let mode = act.tabs.borrow().mode;
            for (m, icon, label) in [
                (ViewMode::List, crate::icons::list(), string_resource(Res::string::view_list())),
                (ViewMode::Details, crate::icons::rows(), string_resource(Res::string::view_details())),
                (ViewMode::Grid, crate::icons::grid(), string_resource(Res::string::view_grid())),
            ] {
                let set = act.on(move |t: &mut Tabs| t.mode = m);
                // (the view shown on plyGround's peach, a tonal button's)
                let tint = MaterialTheme::color_scheme().on_surface_variant;
                let selected = mode == m;
                Tip(label.clone(), move || {
                    let (set, icon, label) = (set.clone(), icon.clone(), label.clone());
                    if selected {
                        FilledTonalIconButton(on_click = move || set(), content = move || VectorIcon(icon.clone(), Some(label.clone())));
                    } else {
                        IconButton(on_click = move || set(), content = move || VectorIcon(icon.clone(), Some(label.clone()), tint = tint));
                    }
                });
            }
            let details = act.tabs.borrow().details;
            let toggle = act.on(|t: &mut Tabs| t.details = !t.details);
            let tint = if details { MaterialTheme::color_scheme().primary } else { MaterialTheme::color_scheme().on_surface_variant };
            Box(modifier = Modifier.overflow_priority(1).padding_sides(start = 12.dp()), content = move || {
                let toggle = toggle.clone();
                Tip(string_resource(Res::string::details_panel()), move || {
                    let toggle = toggle.clone();
                    IconButton(on_click = move || toggle(), content = move || {
                        VectorIcon(crate::icons::info(), Some(string_resource(Res::string::details_panel())), tint = tint);
                    });
                });
            });
            });
        },
    );
}

/// The compact layout's toolbar: ☰ (the places' drawer), back, up and the path, and a 🔍 that opens the search box
/// over all of it (closed by its ×, or the back gesture), and ⓘ for the details' sheet.
#[kompozable]
fn CompactToolbar(act: Act, tops: Vec<Top>, show_hidden: bool) {
    let (back, up, path, query) = {
        let tabs = act.tabs.borrow();
        let tab = tabs.active();
        let up = tab.can_go_up() && act.trash_at(tab.path()).is_none();
        (tab.can_go_back(), up, act.crumbs_of(tab.path(), &tops), tab.search.as_ref().map(|s| s.query.clone()).unwrap_or_default())
    };
    let searchable = !crate::tabs::is_page(act.tabs.borrow().active().path());
    let asked = remember(|| mutable_state_of(false));
    let searching = searchable && (asked.get() || !query.is_empty());
    let close: Rc<dyn Fn()> = {
        let (act, asked) = (act.clone(), asked.clone());
        Rc::new(move || {
            act.run(&|t: &mut Tabs| t.active_mut().search("", false));
            asked.set(false);
        })
    };
    BackHandler(enabled = searching, on_back = {
        let close = close.clone();
        move || close()
    });
    // (opened: the keyboard comes up for it)
    LaunchedEffect(searching, {
        let focus = act.search_focus.clone();
        async move {
            if searching {
                focus.request_focus();
            }
        }
    });
    Row(
        modifier = Modifier.fill_max_width().height(48.dp()).padding_sides(start = 4.dp(), end = 4.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            if searching {
                SearchBox(act.clone(), show_hidden, Modifier.weight(1.0).padding_sides(start = 4.dp()), Some(close.clone()));
                return;
            }
            let (drawer, scope) = (act.drawer.clone(), act.scope.clone());
            Tip(string_resource(Res::string::places_open()), move || {
                let (drawer, scope) = (drawer.clone(), scope.clone());
                IconButton(on_click = move || {
                    if let Some(drawer) = drawer.clone() {
                        scope.launch(async move { drawer.open().await });
                    }
                }, content = || {
                    VectorIcon(crate::icons::menu(), Some(string_resource(Res::string::places_open())));
                });
            });
            let go_back = act.on(back_bare);
            Tip(string_resource(Res::string::go_back()), move || {
                let go_back = go_back.clone();
                IconButton(on_click = move || go_back(), enabled = back, content = || {
                    VectorIcon(crate::icons::arrow_back(), Some(string_resource(Res::string::go_back())));
                });
            });
            let go_up = act.on(up_bare);
            Tip(string_resource(Res::string::go_up()), move || {
                let go_up = go_up.clone();
                IconButton(on_click = move || go_up(), enabled = up, content = || {
                    VectorIcon(crate::icons::arrow_up(), Some(string_resource(Res::string::go_up())));
                });
            });
            PathBar(path.clone(), act.clone(), 0.0);
            if searchable {
                let asked = asked.clone();
                Tip(string_resource(Res::string::search_hint()), move || {
                    let asked = asked.clone();
                    IconButton(on_click = move || asked.set(true), content = || {
                        VectorIcon(crate::icons::search(), Some(string_resource(Res::string::search_hint())));
                    });
                });
            }
            let sheet = act.sheet.clone();
            Tip(string_resource(Res::string::details_panel()), move || {
                let sheet = sheet.clone();
                IconButton(on_click = move || sheet.set(!sheet.get()), content = || {
                    VectorIcon(crate::icons::info(), Some(string_resource(Res::string::details_panel())));
                });
            });
        },
    );
}

/// The search box: what is typed looked for at once under the folder shown, in its subfolders too (the results in
/// place of its entries); × or Esc ends the search, Ctrl+F comes to it from anywhere in the window.
#[kompozable]
fn SearchBox(act: Act, show_hidden: bool, modifier: Modifier, close: Option<Rc<dyn Fn()>>) {
    let colors = MaterialTheme::color_scheme();
    let query = act.tabs.borrow().active().search.as_ref().map(|s| s.query.clone()).unwrap_or_default();
    let shape: Arc<dyn Shape> = Arc::new(CircleShape);
    let look = {
        let act = act.clone();
        Rc::new(move |text: String| act.run(&move |t: &mut Tabs| t.active_mut().search(&text, show_hidden))) as Rc<dyn Fn(String)>
    };
    Row(
        modifier = modifier
            .height(36.dp())
            .background(colors.surface_container_high, shape)
            .padding_sides(start = 12.dp(), end = 4.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            VectorIcon(crate::icons::search(), None, modifier = Modifier.size(18.dp()), tint = colors.on_surface_variant);
            let (query, look, focus) = (query.clone(), look.clone(), act.search_focus.clone());
            Box(modifier = Modifier.weight(1.0).padding_sides(start = 8.dp()), content_alignment = Alignment::CenterStart, content = move || {
                if query.is_empty() {
                    Text(string_resource(Res::string::search_hint()), max_lines = 1, style = MaterialTheme::typography().body_medium, color = colors.on_surface_variant);
                }
                let (typed, escape) = (look.clone(), look.clone());
                BasicTextFieldString(
                    query.clone(),
                    move |text: String| typed(text),
                    modifier = Modifier.fill_max_width().focus_requester(&focus).on_key_event(move |event: &KeyEvent| {
                        if event.r#type == KeyEventType::KeyDown && event.key == kompoz::ui::input::Key::Escape {
                            escape(String::new());
                            true
                        } else {
                            false
                        }
                    }),
                    text_style = TextStyle { color: colors.on_surface, ..MaterialTheme::typography().body_medium },
                    single_line = true,
                    cursor_brush = SolidColor(colors.primary),
                );
            });
            if query.is_empty() && close.is_none() {
                Text(
                    "Ctrl + F".to_string(),
                    style = MaterialTheme::typography().label_small,
                    color = colors.outline,
                    modifier = Modifier.padding_sides(start = 8.dp(), end = 8.dp()),
                );
            } else {
                // (the compact layout's × closes the box too)
                let clear: Rc<dyn Fn()> = match close.clone() {
                    Some(close) => close,
                    None => {
                        let look = look.clone();
                        Rc::new(move || look(String::new()))
                    }
                };
                KompozitionLocalProvider(&[LocalMinimumInteractiveComponentSize.provides(Dp(0.0))], move || {
                    let clear = clear.clone();
                    Tip(string_resource(Res::string::search_clear()), move || {
                        let clear = clear.clone();
                        IconButton(on_click = move || clear(), modifier = Modifier.size(28.dp()), content = || {
                            VectorIcon(crate::icons::close(), Some(string_resource(Res::string::search_clear())), modifier = Modifier.size(18.dp()));
                        });
                    });
                });
            }
        },
    );
}

/// The shown tab's search followed: what it found read a few times a second until it went through everything.
#[kompozable]
fn FollowSearch(act: Act) {
    let key = {
        let tabs = act.tabs.borrow();
        (tabs.active, tabs.active().search.as_ref().map(|s| (s.query.clone(), s.found.done)))
    };
    LaunchedEffect(key, async move {
        loop {
            let more = act.tabs.borrow_mut().active_mut().follow_search();
            act.version.set(act.version.get() + 1);
            if !more {
                break;
            }
            kompoz::coroutines::delay_ms(150).await;
        }
    });
}

/// The folder's path, a piece for each folder from its place down (a click goes there); scrolled to its end when
/// it doesn't fit.
#[kompozable]
fn PathBar(crumbs: Vec<crate::tabs::Crumb>, act: Act, least: f32) {
    let colors = MaterialTheme::color_scheme();
    let scroll = remember_scroll_state();
    let last = crumbs.len().saturating_sub(1);
    Row(
        // (never narrower than a piece or two of it: the window's least width keeps room for them)
        modifier = Modifier
            .weight(1.0)
            .width_in(min = least.dp())
            .padding_sides(start = 8.dp(), end = 8.dp())
            .then(fade_start(scroll.clone()))
            .horizontal_scroll(&scroll, reverse_scrolling = true),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            for (index, crumb) in crumbs.iter().cloned().enumerate() {
                if index > 0 {
                    Text("/".to_string(), style = MaterialTheme::typography().body_medium, color = colors.outline);
                }
                let go = act.on({
                    let path = crumb.path.clone();
                    move |t: &mut Tabs| t.active_mut().go(path.clone())
                });
                let here = index == last;
                let over = act.is_drop_over(Spot::Crumb, &crumb.path);
                let shape: Arc<dyn Shape> = Arc::new(MaterialTheme::shapes().small);
                Row(
                    modifier = drop_into(Modifier, &crumb.path, Some(Spot::Crumb), &act)
                        .background(if over { colors.primary_container } else { Color::Transparent }, shape)
                        .clickable(on_click = move || go())
                        .padding_hv(6.dp(), 6.dp()),
                    vertical_alignment = Alignment::CenterVertically,
                    content = move || {
                        if let Some(kind) = crumb.place {
                            VectorIcon(top_icon(kind), None, modifier = Modifier.padding_sides(end = 6.dp()).size(18.dp()), tint = colors.on_surface_variant);
                        }
                        Text(
                            crumb.label.clone(),
                            max_lines = 1,
                            style = MaterialTheme::typography().body_medium,
                            color = if here { colors.on_surface } else { colors.on_surface_variant },
                        );
                    },
                );
            }
        },
    );
}

/// The path's start faded out where the path, scrolled to its end, is cut there (as much as is cut, up to
/// [`FADE`]): no letter cut in half at the edge.
fn fade_start(scroll: ScrollState) -> Modifier {
    let density = LocalDensity.current();
    Modifier
        .graphics_layer_block(|layer| layer.compositing_strategy = kompoz::ui::layout::CompositingStrategy::Offscreen)
        .draw_with_content(move |d| {
            d.draw_content();
            // (scrolled the other way: what is cut, the start, is what is left to scroll)
            let cut = (scroll.max_value() - scroll.value()).max(0) as f32;
            let width = cut.min(density.to_px(FADE.dp()));
            if width <= 0.0 {
                return;
            }
            let mask = Brush::horizontal_gradient(&[Color::Transparent, Color::Black], 0.0, width, TileMode::Clamp);
            let band = Size::new(width, d.size().height);
            d.draw_rect_with(mask, Offset::Zero, band, 1.0, DrawStyle::Fill, None, BlendMode::DstIn);
        })
}

/// How wide the path's faded start is at most (dp).
const FADE: f32 = 28.0;

/// Above the folder's entries: its name, big, and how they are sorted, a menu to change it (by name, size, date or
/// extension, reversed, folders first).
#[kompozable]
fn FolderHeader(title: String, show_hidden: bool, sorting: Option<Sort>, set_view: Rc<dyn Fn(bool, Sort)>) {
    // (no menu where the order is the list's own: the files used lately)
    let sorts = sorting.is_some();
    let sort = sorting.unwrap_or_default();
    let open = remember(|| mutable_state_of(false));
    let keys = [
        (SortKey::Name, string_resource(Res::string::sort_name())),
        (SortKey::Size, string_resource(Res::string::sort_size())),
        (SortKey::Modified, string_resource(Res::string::sort_modified())),
        (SortKey::Extension, string_resource(Res::string::sort_extension())),
    ];
    let current = keys.iter().find(|(k, _)| *k == sort.key).map(|(_, t)| t.clone()).unwrap_or_default();
    let label = string_resource_formatted(Res::string::sort_by(), &[&current]);
    Row(
        modifier = Modifier.fill_max_width().padding_sides(start = 24.dp(), end = 12.dp(), top = 12.dp(), bottom = 4.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            Text(
                title.clone(),
                max_lines = 1,
                overflow = TextOverflow::Ellipsis,
                style = MaterialTheme::typography().headline_small,
                font_size = fluid_sp(20.sp(), 28.sp()),
                modifier = Modifier.weight(1.0),
            );
            if !sorts {
                return;
            }
            let (open, set_view, keys, label) = (open.clone(), set_view.clone(), keys.clone(), label.clone());
            Box(content = move || {
                let shown = open.clone();
                let label = label.clone();
                TextButton(on_click = move || shown.set(true), content = move || {
                    Text(label.clone());
                    VectorIcon(crate::icons::caret_down(), None);
                });
                let (closer, set_view, keys) = (open.clone(), set_view.clone(), keys.clone());
                let (glass, frost) = crate::look::menu_glass();
                DropdownMenu(open.get(), modifier = glass, container_color = frost, shape = crate::look::menu_shape(), border = crate::look::menu_edge(), on_dismiss_request = move || closer.set(false), content = move || {
                    let item = |text: String, on: bool, then: Sort| {
                        let (set_view, open) = (set_view.clone(), open.clone());
                        DropdownMenuItem(
                            text = move || Text(text.clone()),
                            on_click = move || {
                                set_view(show_hidden, then);
                                open.set(false);
                            },
                            trailing_icon = on.then(|| Rc::new(|| VectorIcon(crate::icons::check(), None)) as Rc<dyn Fn()>),
                        );
                    };
                    for (key, text) in keys.iter().cloned() {
                        item(text, sort.key == key, Sort { key, ..sort });
                    }
                    HorizontalDivider();
                    item(string_resource(Res::string::sort_descending()), sort.descending, Sort { descending: !sort.descending, ..sort });
                    item(string_resource(Res::string::dirs_first()), sort.dirs_first, Sort { dirs_first: !sort.dirs_first, ..sort });
                });
            });
        },
    );
}

/// What a list's entries share: the folder's order as shown (for a range selected with Shift) and the list's
/// focus (taken by a click, so its keys reach it).
#[derive(Clone)]
struct ListCx {
    order: Rc<Vec<PathBuf>>,
    focus: FocusRequester,
    columns: Columns,
    /// A search's folder: each entry shows where it is under it.
    base: Option<PathBuf>,
}

/// The details' columns besides the name and the size, as the list's width has room for them: the type goes first,
/// then the date, so the name always keeps a readable width.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Columns {
    date: bool,
    kind: bool,
}

impl Columns {
    /// The rows' start, the name's least width, the size's and the end, in dp.
    const BASE: f32 = 66.0 + 200.0 + SIZE_WIDTH + 16.0;

    fn for_width(width: f32) -> Columns {
        let date = width >= Self::BASE + DATE_WIDTH;
        Columns { date, kind: date && width >= Self::BASE + DATE_WIDTH + TYPE_WIDTH }
    }
}

/// A folder's entries as a list: a click selects one (with Ctrl adds it or takes it out, with Shift selects up to
/// it), a double click goes into a folder, a right click on a folder (on a phone or tablet a long press) opens its menu; Ctrl+A selects
/// them all, Esc none.
#[kompozable]
fn FileList(entries: Vec<Entry>, selection: Vec<PathBuf>, mode: ViewMode, columns: Columns, act: Act, marks: Marks, base: Option<PathBuf>) {
    let cx = ListCx { order: Rc::new(entries.iter().map(|e| e.path.clone()).collect()), focus: remember(FocusRequester::new), columns, base };
    let keys = {
        let (act, order) = (act.clone(), cx.order.clone());
        move |event: &KeyEvent| {
            use kompoz::ui::input::Key;
            if event.r#type != KeyEventType::KeyDown {
                return false;
            }
            let command = event.is_ctrl_pressed() || event.is_meta_pressed();
            if command && event.key == Key::A {
                let order = order.clone();
                act.run(&move |t: &mut Tabs| t.active_mut().select_all(&order));
                true
            } else if command && (event.key == Key::C || event.key == Key::X) {
                act.copy_selection(event.key == Key::X)
            } else if command && event.key == Key::V {
                act.paste()
            } else if event.key == Key::Delete && event.is_shift_pressed() {
                act.delete_selection()
            } else if event.key == Key::Delete && !cfg!(target_os = "android") {
                // (the phone's trash is the system's media store's: not here yet)
                act.trash_selection()
            } else if event.key == Key::Enter || event.key == Key::NumPadEnter {
                act.open_selection()
            } else if event.key == Key::Escape {
                act.run(&|t: &mut Tabs| t.active_mut().clear_selection());
                true
            } else {
                false
            }
        }
    };
    let here = act.tabs.borrow().active().path().to_path_buf();
    let list_modifier = drop_into(Modifier.fill_max_size(), &here, None, &act).focus_requester(&cx.focus).focusable().on_key_event(keys);
    // (a right click on its empty space: the folder's menu, where the click was; nothing selected then)
    let menu = remember(|| mutable_state_of(false));
    let at: At = remember(|| Rc::new(std::cell::Cell::new(Offset::Zero)));
    let area = Modifier.fill_max_size().on_pointer_event(kompoz::ui::input::PointerEventType::Press, {
        let at = at.clone();
        move |_, event| {
            if let Some(change) = event.changes.first() {
                at.set(change.position);
            }
        }
    });
    let actions = Rc::new(folder_actions(&act));
    let look = menu_look();
    let fallback: Rc<dyn Fn(Offset)> = {
        let (act, menu, at) = (act.clone(), menu.clone(), at.clone());
        Rc::new(move |where_: Offset| {
            act.run(&|t: &mut Tabs| t.active_mut().clear_selection());
            at.set(where_);
            menu.set(true);
        })
    };
    let area = area.platform_context_menu(fallback = Some(fallback), items = {
        let act = act.clone();
        move |scope: &MenuScope| {
            act.run(&|t: &mut Tabs| t.active_mut().clear_selection());
            menu_items(scope, &actions, look);
        }
    });
    Box(modifier = area, content = move || {
        FolderEntries(entries.clone(), selection.clone(), mode, act.clone(), marks.clone(), cx.clone(), list_modifier.clone());
        if menu.get() {
            MenuAt(menu.clone(), at.get(), folder_actions(&act));
        }
    });
}

/// The entries of [`FileList`], in its grid or its list (`list_modifier` theirs).
#[kompozable]
fn FolderEntries(entries: Vec<Entry>, selection: Vec<PathBuf>, mode: ViewMode, act: Act, marks: Marks, cx: ListCx, list_modifier: Modifier) {
    let here = act.tabs.borrow().active().path().to_path_buf();
    // (shown anew — another folder, another view —, the list takes the focus, so its keys reach it; not a search's
    // results as they change: the search box keeps the focus while something is typed)
    let searching = cx.base.is_some();
    LaunchedEffect((mode as u8, here.clone(), searching), {
        let focus = cx.focus.clone();
        async move {
            if !searching {
                focus.request_focus_with(kompoz::ui::focus::FocusDirection::Enter);
            }
        }
    });
    if entries.is_empty() {
        // (an empty folder still takes the keys: something pasted into it)
        Box(modifier = list_modifier, content = || Note(string_resource(Res::string::folder_empty())));
        return;
    }
    let selection = Rc::new(selection);
    if mode == ViewMode::Grid {
        // (the compact layout's: four across, whatever the phone's width)
        let (cells, gap) = if act.compact { (GridCells::Fixed(COMPACT_COLUMNS), 4.0) } else { (GridCells::Adaptive(CELL_WIDTH.dp()), 8.0) };
        LazyVerticalGrid(
            cells,
            modifier = list_modifier,
            content_padding = PaddingValues::new((gap + 4.0).dp(), (gap + 4.0).dp(), (gap + 4.0).dp(), (gap + 4.0).dp()),
            vertical_arrangement = Some(Arrangement::spaced_by(gap.dp())),
            horizontal_arrangement = Arrangement::spaced_by(gap.dp()),
            content = move |this: &mut LazyGridScope| {
                let (selection, act, marks, cx) = (selection.clone(), act.clone(), marks.clone(), cx.clone());
                this.items_list(
                    entries.clone(),
                    key = Some(Rc::new(|e: &Entry| LazyKey::new(e.path.display().to_string()))),
                    item_content = move |entry: &Entry| {
                        FileCell(entry.clone(), selection.contains(&entry.path), act.clone(), marks.clone(), cx.clone());
                    },
                );
            },
        );
        return;
    }
    LazyColumn(modifier = list_modifier, content = move |this: &mut LazyListScope| {
        let (selection, act, marks, cx) = (selection.clone(), act.clone(), marks.clone(), cx.clone());
        this.items_list(
            entries.clone(),
            key = Some(Rc::new(|e: &Entry| LazyKey::new(e.path.display().to_string()))),
            item_content = move |entry: &Entry| {
                FileRow(entry.clone(), selection.contains(&entry.path), mode, act.clone(), marks.clone(), cx.clone());
            },
        );
    });
}

/// An entry's clicks, a row's or a cell's: a click selects it (with Ctrl or ⌘ adds it to the selection or takes it
/// out, with Shift selects every entry up to it), a double click opens it (goes into a folder, opens a file by its app), a right click on a folder opens
/// its menu (`menu`), and on a phone or tablet a long press too (a computer's mouse has its right button). The keys held are the press's: a folder's click comes only once it is sure not
/// to be a double click, when they may be let go already.
///
/// `held` is the row's own, remembered: the row may be composed again between the press and the click (as the window
/// notes a mouse's press), and the click must read the keys the press left.
#[allow(clippy::too_many_arguments)]
fn entry_clicks(modifier: Modifier, entry: &Entry, act: &Act, menu: &MutableState<bool>, held: &Held, at: &At, cx: &ListCx, menus: Option<&EntryMenus>) -> Modifier {
    use kompoz::ui::input::PointerEventType;
    let folder = entry.is_dir_like();
    let held = held.clone();
    // (the menu's: an entry not in the selection selected alone first, as file managers do)
    let pick: Rc<dyn Fn()> = {
        let (act, path) = (act.clone(), entry.path.clone());
        Rc::new(move || {
            if !act.tabs.borrow().active().is_selected(&path) {
                let path = path.clone();
                act.run(&move |t: &mut Tabs| t.active_mut().select(path.clone()));
            }
        })
    };
    // (the platform's own menu, where it has one: a right click, a long press, the Menu key; elsewhere Raf's, where
    // it was asked for)
    let platform_menu = |modifier: Modifier| -> Modifier {
        let Some(menus) = menus.cloned() else {
            return modifier;
        };
        let fallback: Rc<dyn Fn(Offset)> = {
            let (pick, menu, at) = (pick.clone(), menu.clone(), at.clone());
            Rc::new(move |where_: Offset| {
                pick();
                at.set(where_);
                menu.set(true);
            })
        };
        let (pick, act, path) = (pick.clone(), act.clone(), entry.path.clone());
        named_args!(modifier.platform_context_menu(fallback = Some(fallback), move |scope: &MenuScope| {
            // (a phone's long press leaves the selection as it is: on an entry not in it, the menu is for it alone)
            if cfg!(target_os = "android") && !act.tabs.borrow().active().is_selected(&path) {
                menu_items_for(scope, &menus.one, menus.look, Some((act.clone(), vec![path.clone()])));
                return;
            }
            pick();
            let one = act.tabs.borrow().active().selection.len() <= 1;
            menu_items(scope, if one { &menus.one } else { &menus.many }, menus.look);
        }))
    };
    // (the drag source before the clicks: a finger's tap still selects, as a mouse's drag still drags; a finger's
    // long press is a folder's menu, not a drag)
    let mut modifier = drag_files(modifier, &entry.path, act);
    if folder {
        modifier = drop_into(modifier, &entry.path, Some(Spot::Entry), act);
    }
    let modifier = modifier.on_pointer_event(PointerEventType::Press, {
        let (held, at) = (held.clone(), at.clone());
        move |_, event| {
            held.set(event.keyboard_modifiers);
            if let Some(change) = event.changes.first() {
                at.set(change.position);
            }
        }
    });
    let select = {
        let (act, path, cx) = (act.clone(), entry.path.clone(), cx.clone());
        move || {
            let keys = held.get();
            let (path, order) = (path.clone(), cx.order.clone());
            if keys.is_ctrl_pressed() || keys.is_meta_pressed() {
                act.run(&move |t: &mut Tabs| t.active_mut().toggle(path.clone()));
            } else if keys.is_shift_pressed() {
                act.run(&move |t: &mut Tabs| t.active_mut().select_range(path.clone(), &order));
            } else {
                act.run(&move |t: &mut Tabs| t.active_mut().select(path.clone()));
            }
            cx.focus.request_focus_with(kompoz::ui::focus::FocusDirection::Enter);
        }
    };
    let enter: Option<Rc<dyn Fn()>> = (entry.kind != Kind::Other).then(|| {
        let (act, entry) = (act.clone(), entry.clone());
        Rc::new(move || act.open(&entry)) as Rc<dyn Fn()>
    });
    // (the compact layout, a finger's: a tap opens; the check box at its corner selects it; a long press selects it
    // too)
    if act.compact {
        let toggle = {
            let (act, path) = (act.clone(), entry.path.clone());
            move || {
                let path = path.clone();
                act.run(&move |t: &mut Tabs| t.active_mut().toggle(path.clone()));
            }
        };
        let tap = move || {
            if let Some(enter) = &enter {
                enter();
            }
        };
        // (a long press: the menu where there is one, else it selects)
        let long: Option<Rc<dyn Fn()>> = if menus.is_some() { None } else { Some(Rc::new(toggle)) };
        return platform_menu(modifier).combined_clickable_with(true, None, None, None, long, None, true, None, tap);
    }
    if menus.is_some() {
        return platform_menu(modifier).combined_clickable_with(true, None, None, None, None, enter, true, None, select);
    }
    // (no menu of its own: a right click selects it, as for a menu)
    let open_menu: Rc<dyn Fn()> = {
        let (pick, menu) = (pick.clone(), menu.clone());
        Rc::new(move || {
            pick();
            menu.set(true);
        })
    };
    let right = open_menu.clone();
    let modifier = modifier.on_click_with(
        true,
        None,
        PointerMatcher::mouse(kompoz::ui::input::PointerButton::Secondary),
        None,
        None,
        None,
        move || right(),
    );
    modifier.combined_clickable_with(
        true,
        None,
        None,
        None,
        cfg!(target_os = "android").then(|| open_menu.clone()),
        enter,
        true,
        None,
        select,
    )
}

/// The keys held at an entry's last press.
type Held = Rc<std::cell::Cell<kompoz::ui::input::PointerKeyboardModifiers>>;

/// Where an entry's (or the folder's) last press was, in its own layout: where its menu opens.
type At = Rc<std::cell::Cell<Offset>>;

#[kompozable]
fn FileRow(entry: Entry, selected: bool, mode: ViewMode, act: Act, marks: Marks, cx: ListCx) {
    let colors = MaterialTheme::color_scheme();
    let menu = remember(|| mutable_state_of(false));
    let held: Held = remember(|| Rc::new(std::cell::Cell::new(Default::default())));
    let at: At = remember(|| Rc::new(std::cell::Cell::new(Offset::Zero)));
    let hover = remember(MutableInteractionSource::new);
    let hovered = hover.collect_is_hovered_as_state().get();
    let folder = entry.is_dir_like();
    let menus = entry_menus(&entry, &act);
    let modifier = entry_clicks(Modifier.fill_max_width(), &entry, &act, &menu, &held, &at, &cx, Some(&menus))
        .hoverable(hover.clone())
        .background(row_color(selected, act.is_drop_over(Spot::Entry, &entry.path)))
        .padding_sides(start = 6.dp(), end = 16.dp())
        .height(36.dp());
    let detail = (!folder && entry.kind != Kind::Other).then(|| format::size(entry.size));
    // (in a box: the menu opens where the right click was)
    Box(modifier = modifier, content_alignment = Alignment::CenterStart, content = move || {
    Row(modifier = Modifier.fill_max_size(), vertical_alignment = Alignment::CenterVertically, content = move || {
        // (the check box's room kept when it is hidden: the names don't move as the pointer goes over them)
        Box(modifier = Modifier.size(28.dp()), content_alignment = Alignment::Center, content = {
            let (path, act) = (entry.path.clone(), act.clone());
            move || {
                if hovered || selected {
                    EntryCheck(selected, path.clone(), act.clone());
                }
            }
        });
        let look = act.looks.of(&entry.path);
        VectorIcon(entry_icon(&entry, look), None, modifier = Modifier.size(20.dp()), tint = tint_of(&entry, colors, look));
        // (in a search's results, where each one is under the folder searched)
        let place = cx.base.as_ref().and_then(|base| {
            let parent = entry.path.parent()?.strip_prefix(base).ok()?;
            (!parent.as_os_str().is_empty()).then(|| parent.display().to_string())
        });
        Row(modifier = Modifier.weight(1.0).padding_sides(start = 12.dp(), end = 12.dp()), vertical_alignment = Alignment::CenterVertically, content = {
            let (name, hidden) = (entry.name.clone(), entry.hidden);
            move || {
                let name = name.clone();
                CutName(name.clone(), Modifier.weight(1.0, fill = false), move |modifier, on_layout| {
                    Text(
                        name.clone(),
                        max_lines = 1,
                        overflow = TextOverflow::Ellipsis,
                        color = if hidden { colors.on_surface_variant } else { colors.on_surface },
                        modifier = modifier,
                        on_text_layout = on_layout,
                    );
                });
                if let Some(place) = place.clone() {
                    Text(
                        place,
                        max_lines = 1,
                        overflow = TextOverflow::Ellipsis,
                        style = MaterialTheme::typography().body_small,
                        color = colors.on_surface_variant,
                        modifier = Modifier.weight(1.0, fill = false).padding_sides(start = 12.dp()),
                    );
                }
            }
        });
        if folder && marks.has(&entry.path) {
            VectorIcon(crate::icons::star(), None, modifier = Modifier.size(16.dp()), tint = colors.primary);
        }
        if mode == ViewMode::Details {
            let size = detail.clone().unwrap_or_default();
            Box(modifier = Modifier.width(SIZE_WIDTH.dp()), content_alignment = Alignment::CenterEnd, content = move || {
                Text(size.clone(), style = MaterialTheme::typography().body_small, color = colors.on_surface_variant);
            });
            if cx.columns.date {
                Text(
                    entry.modified.map(format::date).unwrap_or_default(),
                    max_lines = 1,
                    style = MaterialTheme::typography().body_small,
                    color = colors.on_surface_variant,
                    modifier = Modifier.width(DATE_WIDTH.dp()).padding_sides(start = 24.dp()),
                );
            }
            if cx.columns.kind {
            Text(
                kind_name(&entry),
                max_lines = 1,
                overflow = TextOverflow::Ellipsis,
                style = MaterialTheme::typography().body_small,
                color = colors.on_surface_variant,
                modifier = Modifier.width(TYPE_WIDTH.dp()).padding_sides(start = 24.dp()),
            );
            }
        } else if let Some(detail) = detail.clone() {
            Text(detail, style = MaterialTheme::typography().body_small, color = colors.on_surface_variant);
        }
    });
    EntryMenu(menu.clone(), at.get(), entry.clone(), act.clone());
    });
}

/// An entry in the grid: a picture's thumbnail or its icon big, its name under it (two lines at most), a file's size under that.
#[kompozable]
fn FileCell(entry: Entry, selected: bool, act: Act, marks: Marks, cx: ListCx) {
    let colors = MaterialTheme::color_scheme();
    let menu = remember(|| mutable_state_of(false));
    let held: Held = remember(|| Rc::new(std::cell::Cell::new(Default::default())));
    let at: At = remember(|| Rc::new(std::cell::Cell::new(Offset::Zero)));
    let hover = remember(MutableInteractionSource::new);
    let hovered = hover.collect_is_hovered_as_state().get();
    let folder = entry.is_dir_like();
    let shape: Arc<dyn Shape> = Arc::new(MaterialTheme::shapes().medium);
    // (a selected card's edge drawn in plyGround's blue)
    let edge = if selected { crate::look::blue(colors.surface.luminance() < 0.5) } else { Color::Transparent };
    // (clipped to its rounded shape: a press's ripple and the hover's shade too)
    let menus = entry_menus(&entry, &act);
    let modifier = entry_clicks(Modifier.fill_max_width().clip(MaterialTheme::shapes().medium), &entry, &act, &menu, &held, &at, &cx, Some(&menus))
        .hoverable(hover.clone())
        .background(row_color(selected, act.is_drop_over(Spot::Entry, &entry.path)), shape.clone())
        .border(1.5.dp(), edge, shape);
    let size = (!folder && entry.kind != Kind::Other).then(|| format::size(entry.size));
    let (path, check_act) = (entry.path.clone(), act.clone());
    Box(modifier = modifier, content = move || {
    let (entry, marks, menu, size) = (entry.clone(), marks.clone(), menu.clone(), size.clone());
    // (the compact layout's smaller: four fit across a phone)
    let compact = act.compact;
    let (picture, icon, pad) = if compact { (COMPACT_PICTURE, COMPACT_ICON, 4.0) } else { (CELL_PICTURE, CELL_ICON, 8.0) };
    Column(modifier = Modifier.fill_max_width().padding_hv(pad.dp(), (pad + 4.0).dp()), horizontal_alignment = Alignment::CenterHorizontally, content = move || {
        // (a picture's own thumbnail, square and rounded, where the others have their icon: every cell as tall)
        Box(modifier = Modifier.size(picture.dp()), content_alignment = Alignment::Center, content = {
            let entry = entry.clone();
            let marked = folder && marks.has(&entry.path);
            let look = act.looks.of(&entry.path);
            move || {
                Picture(
                    entry.clone(),
                    look,
                    Modifier.size(icon.dp()),
                    Modifier.fill_max_size(),
                    Modifier.fill_max_size().clip(RoundedCornerShape(12.dp())),
                    ContentScale::Crop,
                    false,
                );
                if marked {
                    VectorIcon(crate::icons::star(), None, modifier = Modifier.size(16.dp()).align(Alignment::BottomEnd), tint = colors.tertiary);
                }
            }
        });
        let (name, hidden) = (entry.name.clone(), entry.hidden);
        CutName(entry.name.clone(), Modifier.padding_sides(top = if compact { 4.dp() } else { 6.dp() }), move |modifier, on_layout| {
            Text(
                name.clone(),
                max_lines = 2,
                overflow = TextOverflow::Ellipsis,
                text_align = Some(TextAlign::Center),
                // (bold, as the Yurt design line's cards have it)
                style = if compact { MaterialTheme::typography().label_medium } else { MaterialTheme::typography().body_medium },
                font_weight = Some(FontWeight::SemiBold),
                color = if hidden { colors.on_surface_variant } else { colors.on_surface },
                modifier = modifier,
                on_text_layout = on_layout,
            );
        });
        if let Some(size) = size.clone() {
            Text(size, style = if compact { MaterialTheme::typography().label_small } else { MaterialTheme::typography().body_small }, color = colors.on_surface_variant);
        }
    });
    EntryMenu(menu.clone(), at.get(), entry.clone(), check_act.clone());
    if hovered || selected || compact {
        // (at the card's top right, as plyGround's grid has it; a list's row has it at its left; on a phone always
        // there, what selects)
        // (on a phone kept clear of the card's rounded corner, which clips it)
        Box(modifier = Modifier.align(Alignment::TopEnd).padding(if compact { 5.dp() } else { 6.dp() }), content = {
            let (path, act) = (path.clone(), check_act.clone());
            move || EntryCheck(selected, path.clone(), act.clone())
        });
    }
    });
}

/// Something a menu does: its words, its icon, whether the details panel has a button for it already, what it does;
/// or a menu of its own (`children`, `run` then nothing).
#[derive(Clone)]
pub(crate) struct Action {
    pub label: String,
    pub icon: ImageVector,
    pub button: bool,
    /// Whether it is in the row of Android's floating toolbar (the rest behind its ⋮).
    pub bar: bool,
    pub run: Rc<dyn Fn()>,
    /// What its own menu holds (none: it is done as it is clicked).
    pub children: Vec<Action>,
    /// A line before it: the menu's groups parted.
    pub apart: bool,
    /// A color drawn in place of its icon (a folder's color to choose).
    pub swatch: Option<Color>,
}

impl Action {
    /// An item of a menu, done as it is clicked.
    fn item(label: String, icon: ImageVector, run: Rc<dyn Fn()>) -> Action {
        Action { label, icon, button: false, bar: false, run, children: Vec::new(), apart: false, swatch: None }
    }

    /// A menu of its own, of `children`.
    fn menu(label: String, icon: ImageVector, children: Vec<Action>) -> Action {
        Action { children, ..Action::item(label, icon, Rc::new(|| {})) }
    }

    /// The same, with a line before it.
    fn apart(self) -> Action {
        Action { apart: true, ..self }
    }
}

/// A color as a menu's icon: a round spot of it.
struct SwatchIcon(Color, Density);

impl Painter for SwatchIcon {
    fn intrinsic_size(&self) -> Size {
        let side = self.1.to_px(24.dp());
        Size::new(side, side)
    }
    fn on_draw(&self, scope: &mut kompoz::ui::draw::DrawScope<'_>) {
        let radius = scope.size().min_dimension() * 0.35;
        named_args!(scope.draw_circle(SolidColor(self.0), radius = radius));
    }
}

/// An icon of the platform's menu: drawn in the color the menu draws its texts in (`tint`), as the platform asks
/// (its own when it says none).
struct MenuIcon {
    vector: VectorPainter,
    tint: Option<ColorFilter>,
}

impl Painter for MenuIcon {
    fn intrinsic_size(&self) -> Size {
        self.vector.intrinsic_size()
    }
    fn on_draw(&self, scope: &mut kompoz::ui::draw::DrawScope<'_>) {
        let size = scope.size();
        self.vector.draw(scope, size, 1.0, self.tint.as_ref());
    }
}

/// How the platform's menu draws icons: at the screen's density, in its text color (none: as they are).
#[derive(Clone, Copy)]
struct MenuLook {
    density: Density,
    tint: Option<ColorFilter>,
}

/// The platform's menu's look, as it is now.
#[kompozable]
fn menu_look() -> MenuLook {
    let tint = LocalPlatformContextMenu
        .current()
        .content_color(kompoz::ui::context_menu::PlatformContextMenuStyle::Menu)
        .map(|color| ColorFilter::tint(color, BlendMode::SrcIn));
    MenuLook { density: LocalDensity.current(), tint }
}

/// `actions` as the items of the platform's own menu (their icons as `look` says).
fn menu_items(scope: &MenuScope, actions: &[Action], look: MenuLook) {
    menu_items_for(scope, actions, look, None);
}

/// [`menu_items`], each action run for `target`'s paths instead of the selection, where there is one.
fn menu_items_for(scope: &MenuScope, actions: &[Action], look: MenuLook, target: Option<(Act, Vec<PathBuf>)>) {
    let MenuLook { density, tint } = look;
    for action in actions {
        let run: Rc<dyn Fn()> = match &target {
            None => action.run.clone(),
            Some((act, paths)) => {
                let (run, act, paths) = (action.run.clone(), act.clone(), paths.clone());
                Rc::new(move || {
                    *act.target.borrow_mut() = Some(paths.clone());
                    run();
                    *act.target.borrow_mut() = None;
                })
            }
        };
        if action.apart {
            scope.Separator();
        }
        if !action.children.is_empty() {
            let (children, target) = (action.children.clone(), target.clone());
            named_args!(scope.Menu(action.label.clone(), move |sub: &MenuScope| menu_items_for(sub, &children, look, target.clone())));
            continue;
        }
        let placement = if action.bar { MenuItemPlacement::Action } else { MenuItemPlacement::Overflow };
        let icon = match action.swatch {
            Some(color) => Rc::new(SwatchIcon(color, density)) as Rc<dyn Painter>,
            None => Rc::new(MenuIcon { vector: VectorPainter::new(action.icon.clone(), density), tint }) as Rc<dyn Painter>,
        };
        named_args!(scope.Item(action.label.clone(), icon = Some(icon), placement = placement, move || run()));
    }
}

/// An entry's menus: what can be done to it alone, and to it among others selected.
#[derive(Clone)]
struct EntryMenus {
    one: Rc<Vec<Action>>,
    many: Rc<Vec<Action>>,
    look: MenuLook,
}

/// The entry's menus, made as it is composed (their words are the app's resources).
#[kompozable]
fn entry_menus(entry: &Entry, act: &Act) -> EntryMenus {
    let found = {
        let tabs = act.tabs.borrow();
        let tab = tabs.active();
        tab.search.is_some() || crate::tabs::is_page(tab.path())
    };
    EntryMenus {
        one: Rc::new(entry_actions_as(entry, act, true, found)),
        many: Rc::new(entry_actions_as(entry, act, false, found)),
        look: menu_look(),
    }
}

/// What can be done to the entries selected (`entry` among them), in the order the menus show them: opened, cut,
/// copied, bookmarked, found where it is, its path copied, put in the trash, deleted; on a phone its details.
#[kompozable]
fn entry_actions(entry: &Entry, act: &Act) -> Vec<Action> {
    let (one, found) = {
        let tabs = act.tabs.borrow();
        let tab = tabs.active();
        (tab.selection.len() <= 1, tab.search.is_some() || crate::tabs::is_page(tab.path()))
    };
    entry_actions_as(entry, act, one, found)
}

/// [`entry_actions`] for `one` entry selected or more, the folder shown a search's or a list's (`found`): opened (a
/// folder also in a new tab); cut, copied, renamed, compressed, a folder customized; bookmarked, found where it is,
/// its path copied; put in the trash, deleted; its properties (on a phone its details).
#[kompozable]
fn entry_actions_as(entry: &Entry, act: &Act, one: bool, found: bool) -> Vec<Action> {
    let mut list = Vec::new();
    // (in the floating toolbar's row: opened, cut, copied, put in the trash, the details)
    let add = |list: &mut Vec<Action>, label: String, icon: ImageVector, button: bool, bar: bool, run: Rc<dyn Fn()>| {
        list.push(Action { button, bar, ..Action::item(label, icon, run) });
    };
    if one && entry.kind != Kind::Other {
        let (act, entry) = (act.clone(), entry.clone());
        add(&mut list, string_resource(Res::string::details_open()), crate::icons::external(), true, true, Rc::new(move || act.open(&entry)));
    }
    if one && entry.is_dir_like() {
        let path = entry.path.clone();
        add(&mut list, string_resource(Res::string::details_new_tab()), crate::icons::tab(), false, false, act.on(move |t: &mut Tabs| t.open(path.clone())));
    }
    if one && entry.kind == Kind::File && !crate::konrul::is_remote(&entry.path) {
        list.extend(open_with_menu(act, &entry.path));
    }
    let opened = list.len();
    let (cutter, copier) = (act.clone(), act.clone());
    add(&mut list, string_resource(Res::string::action_cut()), crate::icons::cut(), false, true, Rc::new(move || {
        cutter.copy_selection(true);
    }));
    add(&mut list, string_resource(Res::string::action_copy()), crate::icons::copy(), false, true, Rc::new(move || {
        copier.copy_selection(false);
    }));
    // (a device's entry: no bookmark, no path of its own to copy, no trash here; not renamed, compressed or
    // customized here either)
    let remote = crate::konrul::is_remote(&entry.path);
    if one && !remote && entry.path.parent().is_some() {
        let (act, path) = (act.clone(), entry.path.clone());
        add(&mut list, string_resource(Res::string::action_rename()), crate::icons::pencil(), false, false, Rc::new(move || {
            act.asking.set(Some(Asking::Name(Naming::Rename(path.clone()))));
        }));
    }
    if !remote && entry.kind != Kind::Other {
        list.push(compress_menu(act));
        // (archives among those chosen unpacked beside them)
        if !entry.is_dir_like() && raf_archive::is_archive(&entry.path) {
            let act = act.clone();
            add(&mut list, string_resource(Res::string::action_extract()), crate::icons::archive(), false, false, Rc::new(move || {
                let sources: Vec<PathBuf> = act.chosen().into_iter().filter(|p| raf_archive::is_archive(p) && p.is_file()).collect();
                let Some(dir) = sources.first().and_then(|p| p.parent()).map(Path::to_path_buf) else { return };
                act.ops.add(raf_ops::Job { kind: raf_ops::Kind::Extract, sources, target: dir });
            }));
        }
        if let Some(send) = konrul_menu(act) {
            list.push(send);
        }
    }
    if one && !remote && entry.kind == Kind::Dir {
        list.extend(konrul_paste(act, &entry.path));
    }
    // (more than one selected: those that are folders given it, as it is chosen)
    if !remote && entry.is_dir_like() {
        list.push(customize_menu(act, &entry.path));
    }
    if opened > 0 && list.len() > opened {
        list[opened].apart = true;
    }
    let kept = list.len();
    if one && entry.is_dir_like() && !remote {
        let on = act.marks.has(&entry.path);
        let (set, path) = (act.marks.set.clone(), entry.path.clone());
        let text = string_resource(if on { Res::string::bookmark_remove() } else { Res::string::bookmark_add() });
        add(&mut list, text, crate::icons::star(), false, false, Rc::new(move || set(path.clone(), !on)));
    }
    if one && found {
        let (act, path) = (act.clone(), entry.path.clone());
        add(&mut list, string_resource(Res::string::details_go_to()), crate::icons::folder_open(), false, false, Rc::new(move || act.go_to_found(&path)));
    }
    if one && !remote {
        let (act, path) = (act.clone(), entry.path.clone());
        add(&mut list, string_resource(Res::string::details_copy_path()), crate::icons::link(), false, false, Rc::new(move || act.copy_path(&path)));
    }
    if list.len() > kept {
        list[kept].apart = true;
    }
    let kept = list.len();
    // (the phone's trash is the system's media store's: not here yet; a device's its own, by Konrul)
    if (!act.trashes.is_empty() || remote) && entry.kind != Kind::Other {
        let trasher = act.clone();
        add(&mut list, string_resource(Res::string::trash_ask_confirm()), crate::icons::trash(), true, true, Rc::new(move || {
            trasher.trash_selection();
        }));
    }
    // (a device's: Konrul only puts them in its trash)
    if !remote {
        let deleter = act.clone();
        add(&mut list, string_resource(Res::string::trash_erase()), crate::icons::trash_forever(), false, false, Rc::new(move || {
            deleter.delete_selection();
        }));
    }
    if list.len() > kept {
        list[kept].apart = true;
    }
    if act.compact {
        // (the details shown are the selection's: the entry selected for them, if it isn't)
        let (sheet, act, path) = (act.sheet.clone(), act.clone(), entry.path.clone());
        list.push(Action { button: true, bar: true, ..Action::item(string_resource(Res::string::action_details()), crate::icons::info(), Rc::new(move || {
            if !act.tabs.borrow().active().is_selected(&path) {
                let path = path.clone();
                act.run(&move |t: &mut Tabs| t.active_mut().select(path.clone()));
            }
            sheet.set(true);
        })) }.apart());
    } else if !remote {
        let act = act.clone();
        list.push(Action::item(string_resource(Res::string::action_properties()), crate::icons::info(), Rc::new(move || {
            act.asking.set(Some(Asking::Properties(act.chosen())));
        })).apart());
    }
    list
}

/// Open with: the apps the system has for `file` (the default first, marked), `file` opened with the one chosen; the
/// system's own dialog of the others where it has one; one of them made the default for files of its type where the
/// system lets an app do so (not on Windows and Android). Not there while the apps are being looked for, or the
/// system has none of it (the headless platform). What went wrong is told.
#[kompozable]
fn open_with_menu(act: &Act, file: &Path) -> Option<Action> {
    use kompoz::open_with::{self as ow, OpenWithError, OpenWithFeature};
    let apps = remember_keyed(file.to_path_buf(), || mutable_state_of(Vec::<ow::AppInfo>::new()));
    // (counted up as a default is made: the apps read again, the mark on the new one)
    let again = remember_keyed(file.to_path_buf(), || mutable_state_of(0u32));
    LaunchedEffect((file.to_path_buf(), again.get()), {
        let (apps, file) = (apps.clone(), file.to_path_buf());
        async move {
            if ow::is_open_with_available(OpenWithFeature::AppsFor) {
                apps.set(ow::apps_for(file).await.unwrap_or_default());
            }
        }
    });
    let apps = apps.get();
    let other = ow::is_open_with_available(OpenWithFeature::ChooseApp);
    if apps.is_empty() && !other {
        return None;
    }
    let told = |ops: Ops, file: PathBuf, done: Result<(), OpenWithError>| {
        if let Err(error) = done
            && error != OpenWithError::Cancelled
        {
            ops.tell(format!("{}: {error}", file.display()));
        }
    };
    let mut children: Vec<Action> = apps
        .iter()
        .map(|app| {
            let label = if app.is_default { format!("{}  ✓", app.name) } else { app.name.clone() };
            let (scope, ops, file, id) = (act.scope.clone(), act.ops.clone(), file.to_path_buf(), app.id.clone());
            Action::item(label, crate::icons::external(), Rc::new(move || {
                let (ops, file, id) = (ops.clone(), file.clone(), id.clone());
                scope.launch(async move { told(ops, file.clone(), ow::open_with(id, [file]).await) });
            }))
        })
        .collect();
    if other {
        let (scope, ops, file) = (act.scope.clone(), act.ops.clone(), file.to_path_buf());
        let mut item = Action::item(string_resource(Res::string::open_with_other()), crate::icons::external(), Rc::new(move || {
            let (ops, file) = (ops.clone(), file.clone());
            scope.launch(async move { told(ops, file.clone(), ow::choose_app_for(file).await) });
        }));
        item.apart = !children.is_empty();
        children.push(item);
    }
    let others: Vec<_> = apps.iter().filter(|a| !a.is_default).cloned().collect();
    if ow::is_open_with_available(OpenWithFeature::SetDefault) && !others.is_empty() {
        let mime = ow::mime_type_of(file);
        let made: Vec<Action> = others
            .into_iter()
            .map(|app| {
                let (scope, ops, file, mime, id) = (act.scope.clone(), act.ops.clone(), file.to_path_buf(), mime.clone(), app.id.clone());
                let again = again.clone();
                Action::item(app.name.clone(), crate::icons::external(), Rc::new(move || {
                    let (ops, file, mime, id, again) = (ops.clone(), file.clone(), mime.clone(), id.clone(), again.clone());
                    scope.launch(async move {
                        let done = ow::set_default_app(id, mime).await;
                        again.set(again.get() + 1);
                        told(ops, file, done);
                    });
                }))
            })
            .collect();
        children.push(Action::menu(string_resource(Res::string::open_with_default()), crate::icons::star(), made).apart());
    }
    Some(Action::menu(string_resource(Res::string::open_with()), crate::icons::external(), children))
}

/// Compress: the entries the menu is for into a zip, a tar.gz, a tar.xz or a tar.zst beside them, its name asked first.
#[kompozable]
fn compress_menu(act: &Act) -> Action {
    let as_kind = |label: String, kind: raf_ops::Kind| {
        let act = act.clone();
        Action::item(label, crate::icons::archive(), Rc::new(move || {
            let sources = act.chosen();
            let Some(dir) = sources.first().and_then(|p| p.parent()).map(Path::to_path_buf) else { return };
            act.asking.set(Some(Asking::Name(Naming::Compress { sources, dir, kind })));
        }))
    };
    Action::menu(
        string_resource(Res::string::action_compress()),
        crate::icons::archive(),
        vec![
            as_kind(string_resource(Res::string::compress_zip()), raf_ops::Kind::Zip),
            as_kind(string_resource(Res::string::compress_tar_gz()), raf_ops::Kind::TarGz),
            as_kind(string_resource(Res::string::compress_tar_xz()), raf_ops::Kind::TarXz),
            as_kind(string_resource(Res::string::compress_tar_zst()), raf_ops::Kind::TarZst),
        ],
    )
}

/// Send with Konrul: the entries the menu is for sent to one of the devices paired with Konrul that are online
/// (none while Konrul isn't running, or no device is: then not there). Konrul shows the transfer; what went wrong
/// asking for it is told.
#[kompozable]
fn konrul_menu(act: &Act) -> Option<Action> {
    let devices: Vec<_> = crate::konrul::known_devices().into_iter().filter(|d| d.online).collect();
    if devices.is_empty() {
        return None;
    }
    let children = devices
        .into_iter()
        .map(|device| {
            let icon = if device.is_phone() { crate::icons::mobile() } else { crate::icons::desktop() };
            let act = act.clone();
            Action::item(device.name.clone(), icon, Rc::new(move || {
                let (paths, id, ops) = (act.chosen(), device.id.clone(), act.ops.clone());
                act.scope.launch(async move {
                    let sent = with_context_background(Dispatchers::IO, move || async move { crate::konrul::send_to(&id, &paths) }).await;
                    if let Err(code) = sent {
                        ops.tell(format!("konrul:{code}"));
                    }
                });
            }))
        })
        .collect();
    Some(Action::menu(string_resource(Res::string::send_with_konrul()), crate::icons::network(), children))
}

/// Paste from Konrul: what Konrul would paste (files copied or cut on another device, or those that came last) pasted
/// by it into `dir`; not there while there is nothing, or Konrul can't. Konrul tells when it's done; what went wrong
/// asking is told.
fn konrul_paste(act: &Act, dir: &Path) -> Option<Action> {
    let clip = crate::konrul::clip()?;
    let label = format!("{} ({})", string_resource(Res::string::paste_from_konrul()), clip.count);
    let (dir, ops) = (dir.to_path_buf(), act.ops.clone());
    let scope = act.scope.clone();
    Some(Action::item(label, crate::icons::paste(), Rc::new(move || {
        let (dir, ops) = (dir.clone(), ops.clone());
        scope.launch(async move {
            let pasted = with_context_background(Dispatchers::IO, move || async move { crate::konrul::paste_into(&dir) }).await;
            if let Err(code) = pasted {
                ops.tell(format!("konrul:{code}"));
            }
        });
    })))
}

/// Customize: the folders the menu is for given a color, an icon of their own, or their own taken back (`entry` the
/// one clicked, whose look is marked).
#[kompozable]
fn customize_menu(act: &Act, entry: &Path) -> Action {
    let now = act.looks.of(entry);
    let set = |change: Rc<dyn Fn(Look) -> Look>| -> Rc<dyn Fn()> {
        let act = act.clone();
        Rc::new(move || {
            for path in act.chosen() {
                if !std::fs::metadata(&path).is_ok_and(|m| m.is_dir()) {
                    continue;
                }
                let look = change(act.looks.of(&path));
                (act.looks.set)(path, look);
            }
            act.run(&|_: &mut Tabs| {});
        })
    };
    let check = |on: bool, label: String| if on { format!("{label}  ✓") } else { label };
    let mut colors = vec![Action::item(
        check(now.color.is_none(), string_resource(Res::string::look_default())),
        crate::icons::folder(),
        set(Rc::new(|l: Look| Look { color: None, ..l })),
    )];
    for (name, _) in crate::looks::COLORS {
        let mut item = Action::item(
            check(now.color == Some(name), string_resource(color_name(name))),
            crate::icons::folder(),
            set(Rc::new(move |l: Look| Look { color: Some(name), ..l })),
        );
        item.swatch = crate::looks::color_of(name);
        colors.push(item);
    }
    colors[1].apart = true;
    let mut icons = vec![Action::item(
        check(now.icon.is_none(), string_resource(Res::string::look_default())),
        crate::icons::folder(),
        set(Rc::new(|l: Look| Look { icon: None, ..l })),
    )];
    for name in crate::looks::ICONS {
        icons.push(Action::item(
            check(now.icon == Some(name), string_resource(icon_name(name))),
            crate::looks::icon_of(name).unwrap_or_else(crate::icons::folder),
            set(Rc::new(move |l: Look| Look { icon: Some(name), ..l })),
        ));
    }
    icons[1].apart = true;
    let mut children = vec![
        Action::menu(string_resource(Res::string::customize_color()), crate::icons::swatches(), colors),
        Action::menu(string_resource(Res::string::customize_icon()), crate::icons::sparkles(), icons),
    ];
    if !now.is_plain() {
        children.push(Action::item(string_resource(Res::string::customize_reset()), crate::icons::close(), set(Rc::new(|_| Look::default()))).apart());
    }
    Action::menu(string_resource(Res::string::action_customize()), crate::icons::palette(), children)
}

/// A folder color's name, as the menu says it.
fn color_name(name: &str) -> StringResource {
    match name {
        "red" => Res::string::color_red(),
        "orange" => Res::string::color_orange(),
        "yellow" => Res::string::color_yellow(),
        "green" => Res::string::color_green(),
        "teal" => Res::string::color_teal(),
        "blue" => Res::string::color_blue(),
        "purple" => Res::string::color_purple(),
        "pink" => Res::string::color_pink(),
        _ => Res::string::color_gray(),
    }
}

/// A folder icon's name, as the menu says it.
fn icon_name(name: &str) -> StringResource {
    match name {
        "star" => Res::string::icon_star(),
        "heart" => Res::string::icon_heart(),
        "briefcase" => Res::string::icon_briefcase(),
        "code" => Res::string::icon_code(),
        "camera" => Res::string::icon_camera(),
        "music" => Res::string::icon_music(),
        "image" => Res::string::icon_image(),
        "film" => Res::string::icon_film(),
        "book" => Res::string::icon_book(),
        "download" => Res::string::icon_download(),
        "gamepad" => Res::string::icon_gamepad(),
        "globe" => Res::string::icon_globe(),
        "lock" => Res::string::icon_lock(),
        "cloud" => Res::string::icon_cloud(),
        "home" => Res::string::icon_home(),
        _ => Res::string::icon_user(),
    }
}

/// The phone's row of what is done to the selection most (the menus' floating toolbar's: opened, cut, copied, put in
/// the trash, its details; a folder alone bookmarked instead of opened, more than one deleted for good too), under
/// the toolbar while something is selected, on a tone of its own to be seen.
#[kompozable]
fn SelectionBar(act: Act) {
    let entry = {
        let tabs = act.tabs.borrow();
        let tab = tabs.active();
        tab.selection.first().and_then(|first| tab.shown().iter().find(|e| &e.path == first).cloned())
    };
    let Some(entry) = entry else { return };
    let one = act.tabs.borrow().active().selection.len() == 1;
    let all = entry_actions(&entry, &act);
    let named = |labels: &[String]| all.iter().find(|a| labels.contains(&a.label)).cloned();
    let open = string_resource(Res::string::details_open());
    let marks = [string_resource(Res::string::bookmark_add()), string_resource(Res::string::bookmark_remove())];
    let mut actions: Vec<Action> = all.iter().filter(|a| a.bar).cloned().collect();
    // (a folder alone: bookmarked rather than opened, a tap opens it already)
    if one && entry.is_dir_like()
        && let Some(mark) = named(&marks)
        && let Some(at) = actions.iter().position(|a| a.label == open)
    {
        actions[at] = mark;
    }
    // (more than one: deleted for good too, last, asked first)
    if !one && let Some(erase) = named(&[string_resource(Res::string::trash_erase())]) {
        actions.push(erase);
    }
    let colors = MaterialTheme::color_scheme();
    Row(
        modifier = Modifier
            .fill_max_width()
            .padding_hv(12.dp(), 4.dp())
            .background(colors.secondary_container, Arc::new(RoundedCornerShape(16.dp())))
            .padding_hv(4.dp(), 2.dp()),
        horizontal_arrangement = Arrangement::SpaceEvenly,
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            for action in actions.iter() {
                let (run, label, icon) = (action.run.clone(), action.label.clone(), action.icon.clone());
                crate::ui::Tip(label.clone(), move || {
                    let (run, label, icon) = (run.clone(), label.clone(), icon.clone());
                    IconButton(on_click = move || run(), content = move || {
                        VectorIcon(icon.clone(), Some(label.clone()), tint = colors.on_secondary_container);
                    });
                });
            }
        },
    );
}

/// What can be done in the folder shown, on its empty space: something made in it (a folder, a text file, an empty
/// file, a link to a file or a folder), something pasted into it, all of it selected, its path copied, its
/// properties.
#[kompozable]
fn folder_actions(act: &Act) -> Vec<Action> {
    let (here, order) = {
        let tabs = act.tabs.borrow();
        let tab = tabs.active();
        (tab.path().to_path_buf(), tab.shown().iter().map(|e| e.path.clone()).collect::<Vec<_>>())
    };
    // (a folder of the disk's own: not a list, a trash's, a device's)
    let own = !crate::tabs::is_page(&here) && act.trash_at(&here).is_none() && !crate::konrul::is_remote(&here);
    let mut list = Vec::new();
    if own {
        let asking = |naming: Naming| -> Rc<dyn Fn()> {
            let asking = act.asking.clone();
            Rc::new(move || asking.set(Some(Asking::Name(naming.clone()))))
        };
        let mut made = vec![
            Action::item(string_resource(Res::string::new_folder()), crate::icons::folder_plus(), asking(Naming::Folder(here.clone()))),
            Action::item(string_resource(Res::string::new_text()), crate::icons::text(), asking(Naming::File { dir: here.clone(), text: true })),
            Action::item(string_resource(Res::string::new_empty()), crate::icons::file_plus(), asking(Naming::File { dir: here.clone(), text: false })),
        ];
        // (a link: where the system has them — not a phone's shared storage)
        if cfg!(unix) && !cfg!(target_os = "android") {
            for (label, dir) in [(string_resource(Res::string::new_link_file()), false), (string_resource(Res::string::new_link_folder()), true)] {
                let (act, here) = (act.clone(), here.clone());
                made.push(Action::item(label, crate::icons::link(), Rc::new(move || act.make_link(&here, dir))));
            }
            made[3].apart = true;
        }
        list.push(Action::menu(string_resource(Res::string::menu_new()), crate::icons::add(), made));
    }
    if !crate::tabs::is_page(&here) {
        let paster = act.clone();
        list.push(Action::item(string_resource(Res::string::action_paste()), crate::icons::paste(), Rc::new(move || {
            paster.paste();
        })).apart());
    }
    if own {
        list.extend(konrul_paste(act, &here));
    }
    if !order.is_empty() {
        let order = Rc::new(order);
        list.push(Action::item(string_resource(Res::string::action_select_all()), crate::icons::select_all(), act.on(move |t: &mut Tabs| t.active_mut().select_all(&order))));
    }
    if own {
        let (copier, copied) = (act.clone(), here.clone());
        list.push(Action::item(string_resource(Res::string::details_copy_path()), crate::icons::link(), Rc::new(move || copier.copy_path(&copied))).apart());
        if !act.compact {
            let (asking, here) = (act.asking.clone(), here.clone());
            list.push(Action::item(string_resource(Res::string::action_properties()), crate::icons::info(), Rc::new(move || {
                asking.set(Some(Asking::Properties(vec![here.clone()])));
            })).apart());
        }
    }
    list
}

/// An entry's menu, while `open`: what can be done to the selection, at `at` (where the right click or the long
/// press was) in the entry's box.
#[kompozable]
fn EntryMenu(open: MutableState<bool>, at: Offset, entry: Entry, act: Act) {
    if !open.get() {
        return;
    }
    let actions = entry_actions(&entry, &act);
    MenuAt(open, at, actions);
}

/// A menu of `actions` while `open`, its corner at `at` in the box it is in (plyGround's frosted glass).
#[kompozable]
fn MenuAt(open: MutableState<bool>, at: Offset, actions: Vec<Action>) {
    let density = LocalDensity.current();
    // (a menu of an item's own shown in its place, the way back to the one it is in first)
    let inside = remember(|| mutable_state_of(Vec::<usize>::new()));
    Box(modifier = Modifier.align(Alignment::TopStart).offset(density.to_dp(at.x), density.to_dp(at.y)), content = move || {
        let closer = {
            let (open, inside) = (open.clone(), inside.clone());
            move || {
                inside.set(Vec::new());
                open.set(false);
            }
        };
        let (glass, frost) = crate::look::menu_glass();
        let (open, actions, inside) = (open.clone(), actions.clone(), inside.clone());
        let close = closer.clone();
        DropdownMenu(open.get(), modifier = glass, container_color = frost, shape = crate::look::menu_shape(), border = crate::look::menu_edge(), on_dismiss_request = move || closer(), content = move || {
            let path = inside.get();
            let mut shown: &[Action] = &actions;
            let mut title = None;
            for &i in &path {
                let Some(action) = shown.get(i) else { break };
                title = Some(action.label.clone());
                shown = &action.children;
            }
            if let Some(title) = title {
                let inside = inside.clone();
                DropdownMenuItem(
                    text = move || Text(title.clone(), style = MaterialTheme::typography().title_small),
                    on_click = move || {
                        let mut path = inside.get();
                        path.pop();
                        inside.set(path);
                    },
                    leading_icon = Some(Rc::new(|| VectorIcon(crate::icons::arrow_back(), None)) as Rc<dyn Fn()>),
                );
                HorizontalDivider();
            }
            for (index, action) in shown.iter().enumerate() {
                if action.apart {
                    HorizontalDivider();
                }
                let (close, run, label, icon, swatch) = (close.clone(), action.run.clone(), action.label.clone(), action.icon.clone(), action.swatch);
                let opens = !action.children.is_empty();
                let inside = inside.clone();
                DropdownMenuItem(
                    text = move || Text(label.clone()),
                    on_click = move || {
                        if opens {
                            let mut path = inside.get();
                            path.push(index);
                            inside.set(path);
                            return;
                        }
                        close();
                        run();
                    },
                    leading_icon = Some(Rc::new(move || match swatch {
                        Some(color) => Box(modifier = Modifier.size(24.dp()).padding(4.dp()).background(color, Arc::new(CircleShape))),
                        None => VectorIcon(icon.clone(), None),
                    }) as Rc<dyn Fn()>),
                    trailing_icon = opens.then(|| Rc::new(|| VectorIcon(crate::icons::chevron_right(), None)) as Rc<dyn Fn()>),
                );
            }
        });
    });
}

/// The selection's check box of an entry (shown while the pointer is over it, or while it is selected): a click on
/// it selects the entry or takes it out of the selection, the others staying as they are (as Ctrl with a click).
#[kompozable]
fn EntryCheck(selected: bool, path: PathBuf, act: Act) {
    // (as small as the row: a mouse's target; a finger's 40 dp in the compact layout)
    let least = if act.compact { 40.0 } else { 0.0 };
    KompozitionLocalProvider(&[LocalMinimumInteractiveComponentSize.provides(Dp(least))], move || {
        let (path, act) = (path.clone(), act.clone());
        // (plyGround's checks blue)
        let blue = crate::look::blue(MaterialTheme::color_scheme().surface.luminance() < 0.5);
        Checkbox(
            selected,
            Some(Rc::new(move |_: bool| {
                let path = path.clone();
                act.run(&move |t: &mut Tabs| t.active_mut().toggle(path.clone()));
            }) as Rc<dyn Fn(bool)>),
            // (on a phone smaller: one on every entry)
            modifier = if act.compact { Modifier.size(18.dp()).scale(0.75) } else { Modifier.size(20.dp()) },
            // (on a phone, where every entry has one, the empty ones faint)
            colors = if act.compact {
                CheckboxDefaults.colors(checked_color = blue, unchecked_color = MaterialTheme::color_scheme().outline_variant)
            } else {
                CheckboxDefaults.colors(checked_color = blue)
            },
        );
    });
}

/// An entry's background: a drag over it, selected, or neither.
#[kompozable]
fn row_color(selected: bool, drop_over: bool) -> Color {
    let colors = MaterialTheme::color_scheme();
    if drop_over {
        colors.primary_container
    } else if selected {
        colors.secondary_container
    } else {
        Color::Transparent
    }
}

/// Back, in the compact layout: nothing selected where it comes back to.
fn back_bare(tabs: &mut Tabs) {
    tabs.active_mut().back();
    tabs.active_mut().clear_selection();
}

/// Up, the same.
fn up_bare(tabs: &mut Tabs) {
    tabs.active_mut().up();
    tabs.active_mut().clear_selection();
}

/// An entry's icon's colour: its type's, a folder's the theme's primary, an unknown kind's grey.
/// An entry's icon: a folder's own where it was given one.
fn entry_icon(entry: &Entry, look: Look) -> ImageVector {
    if entry.is_dir_like() && let Some(icon) = look.vector() {
        return icon;
    }
    icon_of(entry)
}

/// The color an entry's icon is drawn in: a folder's own where it was given one, else the theme's.
fn tint_of(entry: &Entry, colors: ColorScheme, look: Look) -> Color {
    let kind = crate::thumbs::type_of(entry);
    if kind == kompoz::file_icons::FileType::Folder {
        return look.tint().unwrap_or(colors.primary);
    }
    crate::thumbs::tint_of(kind, colors.surface.luminance() < 0.5).unwrap_or(colors.on_surface_variant)
}

/// The details panel: the entry selected (or the folder shown, when none is), a picture's preview (else its icon big),
/// its name, its size and date in grey; for an entry selected what can be done to it (open it, put it in the trash,
/// more); then what is known of it: what it is, its size or how many entries it shows, where a link leads, where it
/// is.
#[kompozable]
fn DetailsPanel(entry: Entry, look: Look, show_hidden: bool, act: Option<Act>, compact: bool) {
    let colors = MaterialTheme::color_scheme();
    let scroll = remember_scroll_state();
    let folder = entry.is_dir_like();
    let kind = kind_name(&entry);
    let count = folder.then(|| crate::places::list_folder(&entry.path).ok().map(|e| e.iter().filter(|e| show_hidden || !e.hidden).count())).flatten();
    let amount = if folder {
        count.map(|n| (string_resource(Res::string::info_items()), string_resource_formatted(Res::string::items_count(), &[&n.to_string()])))
    } else {
        (entry.kind != Kind::Other).then(|| (string_resource(Res::string::column_size()), format::size(entry.size)))
    };
    // (under the name: its size, or how many entries, and when it was changed)
    let summary = [amount.as_ref().map(|(_, value)| value.clone()), entry.modified.map(format::date)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    let target = matches!(entry.kind, Kind::Link { .. })
        .then(|| std::fs::read_link(&entry.path).ok())
        .flatten()
        .map(|t| t.display().to_string());
    let location = entry.path.parent().map(|p| p.display().to_string());
    Column(
        modifier = panel_frame(compact).vertical_scroll(&scroll).padding(20.dp()),
        horizontal_alignment = Alignment::CenterHorizontally,
        content = move || {
            Preview(entry.clone(), look);
            Text(
                entry.name.clone(),
                max_lines = 3,
                overflow = TextOverflow::Ellipsis,
                text_align = Some(TextAlign::Center),
                style = MaterialTheme::typography().title_medium.copy(font_weight = Some(FontWeight::SemiBold)),
            );
            if !summary.is_empty() {
                Text(
                    summary.clone(),
                    text_align = Some(TextAlign::Center),
                    style = MaterialTheme::typography().body_small,
                    color = colors.on_surface_variant,
                    modifier = Modifier.padding_sides(top = 4.dp()),
                );
            }
            if let Some(act) = act.clone() {
                EntryButtons(entry.clone(), act);
            }
            HorizontalDivider(modifier = Modifier.padding_hv(0.dp(), 16.dp()));
            Text(
                string_resource(Res::string::info_title()),
                style = MaterialTheme::typography().title_small,
                modifier = Modifier.fill_max_width().padding_sides(bottom = 8.dp()),
            );
            InfoLine(string_resource(Res::string::column_type()), kind.clone(), false);
            if let Some((label, value)) = amount.clone() {
                InfoLine(label, value, false);
            }
            if let Some(target) = target.clone() {
                InfoLine(string_resource(Res::string::info_target()), target, true);
            }
            if let Some(created) = entry.created {
                InfoLine(string_resource(Res::string::info_created()), format::date(created), false);
            }
            if let Some(modified) = entry.modified {
                InfoLine(string_resource(Res::string::column_modified()), format::date(modified), false);
            }
            if let Some(location) = location.clone() {
                InfoLine(string_resource(Res::string::info_location()), location, true);
            }
        },
    );
}


/// The details panel's picture: a picture file's preview, rounded, as wide as the panel (its icon big while it is read,
/// or if it can't be); any other entry's icon big.
#[kompozable]
fn Preview(entry: Entry, look: Look) {
    let area = Modifier.fill_max_width().padding_sides(bottom = 16.dp()).height_in(max = 240.dp());
    Picture(entry, look, Modifier.padding_hv(0.dp(), 12.dp()).size(96.dp()), area, Modifier.clip(RoundedCornerShape(16.dp())), ContentScale::Fit, true);
}

/// A picture file shown in `area` (`image` its own modifier, `scale` how it fills it), its icon (`icon` its modifier)
/// while it is read or if it can't be; any other entry's icon alone.
#[kompozable]
fn Picture(entry: Entry, look: Look, icon: Modifier, area: Modifier, image: Modifier, scale: ContentScale, whole: bool) {
    let colors = MaterialTheme::color_scheme();
    let thumb = crate::thumbs::thumb_of(&entry);
    let (big, tint) = (entry_icon(&entry, look), tint_of(&entry, colors, look));
    let draw_icon = move || {
        VectorIcon(big.clone(), None, modifier = icon.clone(), tint = tint);
    };
    // (a picture's state its own: another one in its place starts again)
    let key: crate::thumbs::Key = (entry.path.clone(), entry.modified);
    let shown = remember_keyed(key.clone(), || mutable_state_of(false));
    let failed = remember_keyed(key.clone(), || mutable_state_of(false));
    if thumb == crate::thumbs::Thumb::None || failed.get() {
        draw_icon();
        return;
    }
    // (a picture file itself where it is shown whole, read by the image loader)
    if whole && thumb == crate::thumbs::Thumb::Picture {
        let path = entry.path.to_string_lossy().into_owned();
        Box(modifier = area, content_alignment = Alignment::Center, content = move || {
            if !shown.get() {
                draw_icon();
            }
            let (loaded, broken) = (shown.clone(), failed.clone());
            AsyncImage(
                ImageRequest::Builder(&LocalPlatformContext.current()).data(path.clone()).allow_jpeg_dct_scaling(true).build(),
                None,
                modifier = image.clone(),
                on_success = Some(Rc::new(move |_: &AsyncImagePainterState| loaded.set(true)) as kompoz::coil::StateListener),
                on_error = Some(Rc::new(move |_: &AsyncImagePainterState| broken.set(true)) as kompoz::coil::StateListener),
                content_scale = scale,
            );
        });
        return;
    }
    // (else the small one: made once, kept in memory and on disk)
    let made = remember_keyed(key.clone(), || mutable_state_of(crate::thumbs::kept(&key)));
    LaunchedEffect(key.clone(), {
        let (made, entry) = (made.clone(), entry.clone());
        async move {
            if made.get().is_none() {
                made.set(Some(crate::thumbs::make(entry, thumb, THUMB_SIZE).await));
            }
        }
    });
    match made.get() {
        Some(Some(bitmap)) => {
            let video = thumb == crate::thumbs::Thumb::Video;
            Box(modifier = area, content_alignment = Alignment::Center, content = move || {
                Image(Rc::new(BitmapPainter(bitmap.clone())) as Rc<dyn Painter>, None, modifier = image.clone(), content_scale = scale);
                // (a video's frame marked as one: a play sign over it)
                if video {
                    VectorIcon(crate::icons::play(), None, modifier = Modifier.size(24.dp()), tint = named_args!(Color::White.copy(alpha = 0.9)));
                }
            });
        }
        _ => draw_icon(),
    }
}

/// What can be done to the entry selected, as round buttons under its name: open it (a folder in the tab, a file by
/// its app), put it in the trash (where there is one), and more in a menu: a folder in a new tab, a search's find in
/// its folder, its path copied, deleted for good.
#[kompozable]
fn EntryButtons(entry: Entry, act: Act) {
    let more = remember_keyed(entry.path.clone(), || mutable_state_of(false));
    let trash = (!act.trashes.is_empty() || crate::konrul::is_remote(&entry.path)) && entry.kind != Kind::Other;
    Row(
        modifier = Modifier.padding_sides(top = 16.dp()),
        horizontal_arrangement = Arrangement::spaced_by(12.dp()),
        content = move || {
            let (opener, target) = (act.clone(), entry.clone());
            RoundButton(crate::icons::external(), string_resource(Res::string::details_open()), Rc::new(move || opener.open(&target)));
            if trash {
                let trasher = act.clone();
                RoundButton(crate::icons::trash(), string_resource(Res::string::trash_ask_confirm()), Rc::new(move || {
                    trasher.trash_selection();
                }));
            }
            let (opened, act, entry) = (more.clone(), act.clone(), entry.clone());
            Box(content = move || {
                let shower = opened.clone();
                RoundButton(crate::icons::more(), string_resource(Res::string::menu_more()), Rc::new(move || shower.set(true)));
                let closer = opened.clone();
                let (opened, act, entry) = (opened.clone(), act.clone(), entry.clone());
                let (glass, frost) = crate::look::menu_glass();
                let actions: Vec<Action> = entry_actions(&entry, &act).into_iter().filter(|a| !a.button).collect();
                DropdownMenu(opened.get(), modifier = glass, container_color = frost, shape = crate::look::menu_shape(), border = crate::look::menu_edge(), on_dismiss_request = move || closer.set(false), content = move || {
                    for action in actions.iter() {
                        let (opened, run, label, icon) = (opened.clone(), action.run.clone(), action.label.clone(), action.icon.clone());
                        DropdownMenuItem(
                            text = move || Text(label.clone()),
                            on_click = move || {
                                opened.set(false);
                                run();
                            },
                            leading_icon = Some(Rc::new(move || VectorIcon(icon.clone(), None)) as Rc<dyn Fn()>),
                        );
                    }
                });
            });
        },
    );
}

/// A round button of the details panel: an icon on a tonal circle, what it does said to a screen reader.
#[kompozable]
fn RoundButton(icon: ImageVector, label: String, on_click: Rc<dyn Fn()>) {
    Tip(label.clone(), move || {
        let (icon, label, on_click) = (icon.clone(), label.clone(), on_click.clone());
        FilledTonalIconButton(on_click = move || on_click(), content = move || {
            VectorIcon(icon.clone(), Some(label.clone()));
        });
    });
}

/// The details panel of what is selected: of the folder shown when nothing is, of one entry with its buttons, or
/// of many together.
#[kompozable]
fn Panel(act: Act, show_hidden: bool) {
    let selected: Vec<Entry> = {
        let tabs = act.tabs.borrow();
        let tab = tabs.active();
        let entries = tab.shown();
        tab.selection.iter().filter_map(|s| entries.iter().find(|e| &e.path == s).cloned()).collect()
    };
    let compact = act.compact;
    match selected.len() {
        0 => {
            let here = act.tabs.borrow().active().path().to_path_buf();
            DetailsPanel(raf_vfs::entry_of(&here), act.looks.of(&here), show_hidden, None, compact)
        }
        1 => DetailsPanel(selected[0].clone(), act.looks.of(&selected[0].path), show_hidden, Some(act.clone()), compact),
        _ => SelectionPanel(selected, compact),
    }
}

/// The compact layout's details: the panel in a frosted sheet from the bottom while `act.sheet` is open (the
/// toolbar's ⓘ), dragged down, tapped outside or the back gesture to close.
#[kompozable]
fn DetailsSheet(act: Act, show_hidden: bool) {
    if !act.sheet.get() {
        return;
    }
    let closer = act.sheet.clone();
    let shape = BottomSheetDefaults::ExpandedShape();
    // (as tall as the panel holds, never stopping half way)
    let state = remember_bottom_sheet_state(SheetValue::Hidden, enabled_values = kompoz::runtime::kt::set_of([SheetValue::Hidden, SheetValue::Expanded]));
    let glass = crate::look::frosted(shape.clone());
    let colors = MaterialTheme::color_scheme();
    ModalBottomSheet(
        on_dismiss_request = move || closer.set(false),
        sheet_state = Some(state),
        shape = shape,
        container_color = crate::look::frost(BottomSheetDefaults::ContainerColor()),
        // (its handle drawn in the frosted content: the glass is the sheet's own, the window's above it stays sharp)
        drag_handle = None,
        content = move || {
            let act = act.clone();
            Column(modifier = glass.clone().fill_max_width(), horizontal_alignment = Alignment::CenterHorizontally, content = move || {
                let pill: Arc<dyn Shape> = Arc::new(RoundedCornerShape(2.dp()));
                Box(modifier = Modifier.padding_hv(0.dp(), 16.dp()).size_wh(32.dp(), 4.dp()).background(named_args!(colors.on_surface_variant.copy(alpha = 0.4)), pill), content = || {});
                Panel(act.clone(), show_hidden);
            });
        },
    );
}

/// A details panel's frame: as wide as the panel's place and as tall as the window, or in a sheet as wide as it
/// and as tall as it holds (`compact`).
fn panel_frame(compact: bool) -> Modifier {
    if compact { Modifier.fill_max_width() } else { Modifier.width(fluid(DETAILS_WIDTH.0.dp(), DETAILS_WIDTH.1.dp())).fill_max_height() }
}

/// The details panel for many entries selected: how many, how many folders and files of them, the files' size
/// together.
#[kompozable]
fn SelectionPanel(selected: Vec<Entry>, compact: bool) {
    let colors = MaterialTheme::color_scheme();
    let folders = selected.iter().filter(|e| e.is_dir_like()).count();
    let files = selected.len() - folders;
    let bytes: u64 = selected.iter().filter(|e| !e.is_dir_like() && e.kind != Kind::Other).map(|e| e.size).sum();
    let count = selected.len();
    Column(
        modifier = panel_frame(compact).padding(20.dp()),
        horizontal_alignment = Alignment::CenterHorizontally,
        content = move || {
            VectorIcon(
                crate::icons::copy_check(),
                None,
                modifier = Modifier.padding_hv(0.dp(), 12.dp()).size(96.dp()),
                tint = colors.primary,
            );
            Text(
                string_resource_formatted(Res::string::selected_count(), &[&count.to_string()]),
                text_align = Some(TextAlign::Center),
                style = MaterialTheme::typography().title_medium,
            );
            HorizontalDivider(modifier = Modifier.padding_hv(0.dp(), 16.dp()));
            Text(
                string_resource(Res::string::info_title()),
                style = MaterialTheme::typography().title_small,
                modifier = Modifier.fill_max_width().padding_sides(bottom = 8.dp()),
            );
            InfoLine(
                string_resource(Res::string::info_items()),
                string_resource_formatted(Res::string::folders_and_files(), &[&folders.to_string(), &files.to_string()]),
                false,
            );
            if files > 0 {
                InfoLine(string_resource(Res::string::info_files_size()), format::size(bytes), false);
            }
        },
    );
}

/// A line of the details panel: what it is and its value, side by side, or the value under it when it is long (a
/// path).
#[kompozable]
fn InfoLine(label: String, value: String, long: bool) {
    let colors = MaterialTheme::color_scheme();
    let label_text = move || Text(label.clone(), style = MaterialTheme::typography().body_small, color = colors.on_surface_variant);
    if long {
        Column(modifier = Modifier.fill_max_width().padding_hv(0.dp(), 6.dp()), content = move || {
            label_text();
            Text(value.clone(), style = MaterialTheme::typography().body_small);
        });
    } else {
        Row(modifier = Modifier.fill_max_width().padding_hv(0.dp(), 6.dp()), content = move || {
            label_text();
            Text(
                value.clone(),
                style = MaterialTheme::typography().body_small,
                text_align = Some(TextAlign::End),
                modifier = Modifier.weight(1.0).padding_sides(start = 12.dp()),
            );
        });
    }
}

/// The details' column titles: a click sorts by the column (again: the other way), the sorted one marked by an arrow.
#[kompozable]
fn Header(sort: Sort, columns: Columns, sort_by: Option<Rc<dyn Fn(SortKey)>>) {
    let colors = MaterialTheme::color_scheme();
    let sorts = sort_by.is_some();
    let title = move |key: SortKey, text: String, modifier: Modifier, end: bool| {
        let modifier = match sort_by.clone() {
            Some(sort_by) => modifier.clickable(on_click = move || sort_by(key)),
            None => modifier,
        };
        Row(
            modifier = modifier.height(32.dp()),
            vertical_alignment = Alignment::CenterVertically,
            horizontal_arrangement = if end { Arrangement::End } else { Arrangement::Start },
            content = move || {
                Text(text.clone(), style = MaterialTheme::typography().label_medium, color = colors.on_surface_variant, max_lines = 1);
                if sorts && sort.key == key {
                    let arrow = if sort.descending { crate::icons::chevron_down() } else { crate::icons::arrow_up() };
                    VectorIcon(arrow, None, modifier = Modifier.size(16.dp()), tint = colors.on_surface_variant);
                }
            },
        );
    };
    // (the rows' start: 6 dp, the check box's 28, the icon's 20 and 12 after it)
    Row(modifier = Modifier.fill_max_width().padding_sides(start = 66.dp(), end = 16.dp()), content = move || {
        title(SortKey::Name, string_resource(Res::string::column_name()), Modifier.weight(1.0), false);
        title(SortKey::Size, string_resource(Res::string::column_size()), Modifier.width(SIZE_WIDTH.dp()), true);
        if columns.date {
            title(SortKey::Modified, string_resource(Res::string::column_modified()), Modifier.width(DATE_WIDTH.dp()).padding_sides(start = 24.dp()), false);
        }
        if columns.kind {
            title(SortKey::Extension, string_resource(Res::string::column_type()), Modifier.width(TYPE_WIDTH.dp()).padding_sides(start = 24.dp()), false);
        }
    });
    HorizontalDivider();
}

/// What an entry is, as the details' type column says it: a folder, a link, a file by its extension.
#[kompozable]
fn kind_name(entry: &Entry) -> String {
    match entry.kind {
        Kind::Dir => string_resource(Res::string::kind_folder()),
        Kind::Link { .. } => string_resource(Res::string::kind_link()),
        _ => match entry.extension() {
            Some(ext) if !ext.is_empty() => string_resource_formatted(Res::string::kind_file_of(), &[&ext.to_uppercase()]),
            _ => string_resource(Res::string::kind_file()),
        },
    }
}

/// What is asked before something is removed for good.
#[derive(Clone, PartialEq)]
enum Erasing {
    /// The selected entries of the trash.
    These(Vec<Trashed>),
    /// All of it.
    All(Vec<Trashed>),
}

/// A trash's list (the home trash's with the drives' in it): its title and what can be done (put the selected entries back, remove them for good, empty it),
/// then its entries, the latest put there first, each with where it was and when it was put there. A click selects
/// (with Ctrl or Shift as in a folder), Delete removes the selected for good once asked.
#[kompozable]
fn TrashView(title: String, trash: Trash, selection: Vec<PathBuf>, columns: Columns, act: Act) {
    let colors = MaterialTheme::color_scheme();
    // (the home trash's list shows the drives' trashes too: one trash, as file managers show it)
    let listed: Vec<Trash> = if act.trashes.first() == Some(&trash) { act.trashes.to_vec() } else { vec![trash.clone()] };
    let items: Rc<Vec<Trashed>> = Rc::new(trash::list(&listed));
    let chosen: Vec<Trashed> = items.iter().filter(|t| selection.contains(&t.file())).cloned().collect();
    let erasing = remember(|| mutable_state_of(None::<Erasing>));
    let cx = ListCx { order: Rc::new(items.iter().map(Trashed::file).collect()), focus: remember(FocusRequester::new), columns, base: None };
    ErasingDialog(erasing.clone(), act.clone());
    Row(
        modifier = Modifier.fill_max_width().padding_sides(start = 24.dp(), end = 12.dp(), top = 12.dp(), bottom = 4.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = {
            let (act, chosen, items, erasing) = (act.clone(), chosen.clone(), items.clone(), erasing.clone());
            move || {
                Text(
                    title.clone(),
                    max_lines = 1,
                    overflow = TextOverflow::Ellipsis,
                    style = MaterialTheme::typography().headline_small,
                    font_size = fluid_sp(20.sp(), 28.sp()),
                    modifier = Modifier.weight(1.0),
                );
                let (act2, these) = (act.clone(), chosen.clone());
                TextButton(on_click = move || act2.restore(&these), enabled = !chosen.is_empty(), content = || {
                    Text(string_resource(Res::string::trash_restore()));
                });
                let (asked, these) = (erasing.clone(), chosen.clone());
                TextButton(on_click = move || asked.set(Some(Erasing::These(these.clone()))), enabled = !chosen.is_empty(), content = || {
                    Text(string_resource(Res::string::trash_erase()));
                });
                let (asked, all) = (erasing.clone(), items.clone());
                TextButton(on_click = move || asked.set(Some(Erasing::All(all.to_vec()))), enabled = !items.is_empty(), content = || {
                    Text(string_resource(Res::string::trash_empty()));
                });
            }
        },
    );
    if items.is_empty() {
        Note(string_resource(Res::string::trash_is_empty()));
        return;
    }
    // (the columns' titles: what an entry was, where, when)
    Row(modifier = Modifier.fill_max_width().padding_sides(start = 66.dp(), end = 16.dp(), top = 4.dp(), bottom = 4.dp()), content = move || {
        let label = |text: String, modifier: Modifier| {
            Text(text, style = MaterialTheme::typography().label_medium, color = colors.on_surface_variant, max_lines = 1, modifier = modifier);
        };
        label(string_resource(Res::string::column_name()), Modifier.weight(1.0));
        if columns.kind {
            label(string_resource(Res::string::column_original()), Modifier.width(TYPE_WIDTH.dp()).padding_sides(start = 24.dp()));
        }
        if columns.date {
            label(string_resource(Res::string::column_deleted()), Modifier.width(DATE_WIDTH.dp()).padding_sides(start = 24.dp()));
        }
    });
    HorizontalDivider();
    let keys = {
        let (act, order, chosen, erasing) = (act.clone(), cx.order.clone(), chosen.clone(), erasing.clone());
        move |event: &KeyEvent| {
            use kompoz::ui::input::Key;
            if event.r#type != KeyEventType::KeyDown {
                return false;
            }
            let command = event.is_ctrl_pressed() || event.is_meta_pressed();
            if command && event.key == Key::A {
                let order = order.clone();
                act.run(&move |t: &mut Tabs| t.active_mut().select_all(&order));
                true
            } else if event.key == Key::Delete && !chosen.is_empty() {
                erasing.set(Some(Erasing::These(chosen.clone())));
                true
            } else if event.key == Key::Escape {
                act.run(&|t: &mut Tabs| t.active_mut().clear_selection());
                true
            } else {
                false
            }
        }
    };
    let list_modifier = drop_into(Modifier.fill_max_size(), &trash.files(), None, &act).focus_requester(&cx.focus).focusable().on_key_event(keys);
    LazyColumn(modifier = list_modifier, content = move |this: &mut LazyListScope| {
        let (selection, act, cx) = (selection.clone(), act.clone(), cx.clone());
        this.items_list(
            items.to_vec(),
            key = Some(Rc::new(|t: &Trashed| LazyKey::new(t.name.clone()))),
            item_content = move |item: &Trashed| TrashRow(item.clone(), selection.contains(&item.file()), act.clone(), cx.clone()),
        );
    });
}

/// An entry of the trash: its name, the folder it was in and when it was put there.
#[kompozable]
fn TrashRow(item: Trashed, selected: bool, act: Act, cx: ListCx) {
    let colors = MaterialTheme::color_scheme();
    let entry = raf_vfs::entry_of(&item.file());
    // (no menu here: a folder in the trash isn't bookmarked)
    let menu = remember(|| mutable_state_of(false));
    let held: Held = remember(|| Rc::new(std::cell::Cell::new(Default::default())));
    let at: At = remember(|| Rc::new(std::cell::Cell::new(Offset::Zero)));
    let hover = remember(MutableInteractionSource::new);
    let hovered = hover.collect_is_hovered_as_state().get();
    let modifier = entry_clicks(Modifier.fill_max_width(), &entry, &act, &menu, &held, &at, &cx, None)
        .hoverable(hover.clone())
        .background(row_color(selected, false))
        .padding_sides(start = 6.dp(), end = 16.dp())
        .height(36.dp());
    let place = item.original.parent().map(|p| p.display().to_string()).unwrap_or_default();
    let when = format::trash_date_shown(&item.deleted).unwrap_or_else(|| item.deleted.clone());
    let shown_name = item.original.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| item.name.clone());
    Row(modifier = modifier, vertical_alignment = Alignment::CenterVertically, content = move || {
        Box(modifier = Modifier.size(28.dp()), content_alignment = Alignment::Center, content = {
            let (path, act) = (item.file(), act.clone());
            move || {
                if hovered || selected {
                    EntryCheck(selected, path.clone(), act.clone());
                }
            }
        });
        VectorIcon(icon_of(&entry), None, modifier = Modifier.size(20.dp()), tint = tint_of(&entry, colors, Look::default()));
        let name = shown_name.clone();
        CutName(shown_name.clone(), Modifier.weight(1.0).padding_sides(start = 12.dp(), end = 12.dp()), move |modifier, on_layout| {
            Text(name.clone(), max_lines = 1, overflow = TextOverflow::Ellipsis, modifier = modifier, on_text_layout = on_layout);
        });
        if cx.columns.kind {
            Text(
                place.clone(),
                max_lines = 1,
                overflow = TextOverflow::Ellipsis,
                style = MaterialTheme::typography().body_small,
                color = colors.on_surface_variant,
                modifier = Modifier.width(TYPE_WIDTH.dp()).padding_sides(start = 24.dp()),
            );
        }
        if cx.columns.date {
            Text(
                when.clone(),
                max_lines = 1,
                style = MaterialTheme::typography().body_small,
                color = colors.on_surface_variant,
                modifier = Modifier.width(DATE_WIDTH.dp()).padding_sides(start = 24.dp()),
            );
        }
    });
}

/// The question before something is removed from the trash for good: how many, and that it can't be undone.
#[kompozable]
fn ErasingDialog(erasing: MutableState<Option<Erasing>>, act: Act) {
    let Some(asked) = erasing.get() else { return };
    let (items, text) = match &asked {
        Erasing::These(items) => (items.clone(), string_resource_formatted(Res::string::trash_erase_text(), &[&items.len().to_string()])),
        Erasing::All(items) => (items.clone(), string_resource_formatted(Res::string::trash_empty_text(), &[&items.len().to_string()])),
    };
    let close = {
        let erasing = erasing.clone();
        move || erasing.set(None)
    };
    let (glass, frost) = crate::look::dialog_glass();
    AlertDialog(
        modifier = glass,
        container_color = frost,
        on_dismiss_request = close.clone(),
        confirm_button = {
            let (erasing, act) = (erasing.clone(), act.clone());
            move || {
                let (erasing, act, items) = (erasing.clone(), act.clone(), items.clone());
                TextButton(on_click = move || {
                    erasing.set(None);
                    act.erase(&items);
                }, content = || Text(string_resource(Res::string::trash_erase_confirm())));
            }
        },
        dismiss_button = Some(Rc::new({
            let close = close.clone();
            move || {
                let close = close.clone();
                TextButton(on_click = move || close(), content = || Text(string_resource(Res::string::cancel())));
            }
        }) as Rc<dyn Fn()>),
        title = Some(Rc::new(|| Text(string_resource(Res::string::trash_erase_title()))) as Rc<dyn Fn()>),
        text = Some(Rc::new(move || Text(text.clone())) as Rc<dyn Fn()>),
    );
}

/// What Delete (when the Settings say to ask) or Shift+Delete asks before it is done.
#[kompozable]
fn AskingDialog(act: Act) {
    let Some(asked) = act.asking.get() else { return };
    let (title, text, confirm) = match &asked {
        Asking::Name(naming) => return asks::NameDialog(act.clone(), naming.clone()),
        Asking::Properties(paths) => return asks::PropertiesDialog(act.clone(), paths.clone()),
        Asking::Unlock(volume, new_tab) => return asks::UnlockDialog(act.clone(), volume.clone(), *new_tab),
        Asking::Trash(paths) => (
            string_resource(Res::string::trash_ask_title()),
            string_resource_formatted(Res::string::trash_ask_text(), &[&what(paths)]),
            string_resource(Res::string::trash_ask_confirm()),
        ),
        Asking::Delete(paths) => (
            string_resource(Res::string::delete_title()),
            string_resource_formatted(Res::string::delete_text(), &[&what(paths)]),
            string_resource(Res::string::trash_erase_confirm()),
        ),
    };
    let close = {
        let asking = act.asking.clone();
        move || asking.set(None)
    };
    let (glass, frost) = crate::look::dialog_glass();
    AlertDialog(
        modifier = glass,
        container_color = frost,
        on_dismiss_request = close.clone(),
        confirm_button = {
            let act = act.clone();
            move || {
                let (act, asked, confirm) = (act.clone(), asked.clone(), confirm.clone());
                TextButton(on_click = move || {
                    act.asking.set(None);
                    match &asked {
                        Asking::Trash(paths) => {
                            act.put_in_trash(paths);
                        }
                        Asking::Delete(paths) => act.delete(paths),
                        Asking::Name(_) | Asking::Properties(_) | Asking::Unlock(..) => {}
                    }
                }, content = move || Text(confirm.clone()));
            }
        },
        dismiss_button = Some(Rc::new({
            let close = close.clone();
            move || {
                let close = close.clone();
                TextButton(on_click = move || close(), content = || Text(string_resource(Res::string::cancel())));
            }
        }) as Rc<dyn Fn()>),
        title = Some(Rc::new(move || Text(title.clone())) as Rc<dyn Fn()>),
        text = Some(Rc::new(move || Text(text.clone())) as Rc<dyn Fn()>),
    );
}

/// The entries a dialog names: one by its name, more by how many.
fn what(paths: &[PathBuf]) -> String {
    match paths {
        [one] => format!("\u{201c}{}\u{201d}", one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
        _ => string_resource_formatted(Res::string::items_count(), &[&paths.len().to_string()]),
    }
}

/// A line in place of the list: an empty folder, one that couldn't be read.
#[kompozable]
fn Note(text: String) {
    let colors = MaterialTheme::color_scheme();
    Text(
        text,
        style = MaterialTheme::typography().body_medium,
        color = colors.on_surface_variant,
        modifier = Modifier.padding(24.dp()),
    );
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_type_goes_before_the_date_as_the_list_narrows() {
        let wide = Columns::BASE + DATE_WIDTH + TYPE_WIDTH;
        assert_eq!(Columns::for_width(wide), Columns { date: true, kind: true });
        assert_eq!(Columns::for_width(wide - 1.0), Columns { date: true, kind: false });
        assert_eq!(Columns::for_width(Columns::BASE + DATE_WIDTH - 1.0), Columns { date: false, kind: false });
        assert_eq!(Columns::for_width(f32::INFINITY), Columns { date: true, kind: true });
    }
}
