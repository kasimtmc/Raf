//! The two panes, each a tree of the home folder and the storage volumes whose folders open in place by a tap;
//! above them a bar with the menu of how they show folders (hidden files, the order), and on a phone without all
//! files access, a card that asks for it.

use crate::tree::{Row, Top, TopKind, Tree};
use crate::{Res, format};
use kompoz::prelude::*;
use kompoz::storage_volumes::{StorageVolume, StorageVolumeKind};
use raf_vfs::{Entry, Kind, Sort, SortKey};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// How far each level is indented.
const INDENT: f32 = 20.0;

/// The tree's tops: on the desktop the home folder first, then every mounted volume (the system's disk, drives,
/// shares); on a phone its volumes (its shared storage, an SD card, a USB drive). Without a volume list, the phone's
/// shared storage (`$EXTERNAL_STORAGE`) or the home folder.
fn tops_of(volumes: &[StorageVolume], home_label: String) -> Vec<Top> {
    let home = (!cfg!(target_os = "android")).then(std::env::home_dir).flatten();
    let mut tops: Vec<Top> = home.iter().map(|h| Top { path: h.clone(), label: home_label.clone(), kind: TopKind::Home, space: None }).collect();
    for v in volumes.iter().filter(|v| v.is_mounted()) {
        let Some(dir) = v.directory.as_ref().map(PathBuf::from) else { continue };
        if home.as_ref() == Some(&dir) {
            continue;
        }
        let kind = match v.kind {
            StorageVolumeKind::Internal => TopKind::Internal,
            StorageVolumeKind::SdCard => TopKind::SdCard,
            StorageVolumeKind::Usb => TopKind::Usb,
            StorageVolumeKind::Network => TopKind::Network,
            StorageVolumeKind::Optical => TopKind::Optical,
            StorageVolumeKind::Other => TopKind::Other,
        };
        let space = (v.total_bytes > 0).then(|| (v.free_bytes.max(0) as u64, v.total_bytes as u64));
        tops.push(Top { path: dir, label: v.description.clone(), kind, space });
    }
    if tops.is_empty() {
        let shared = cfg!(target_os = "android").then(|| std::env::var_os("EXTERNAL_STORAGE")).flatten().map(PathBuf::from);
        if let Some(path) = shared.or_else(std::env::home_dir) {
            tops.push(crate::tree::folder_top(path, TopKind::Internal));
        }
    }
    tops
}

/// From this width on (a desktop's window, a tablet, a phone on its side) the two panes are side by side; under it
/// one fills the screen and a swipe goes to the other.
const SIDE_BY_SIDE: f32 = 720.0;

/// The two panes (X-plore's), and above them, on a phone without all files access, the card that asks for it. The
/// volumes and the access are theirs together; each pane has its own tree.
#[kompozable]
pub fn Panes() {
    let volumes = remember_storage_volumes();
    let tops = tops_of(&volumes.get(), string_resource(Res::string::home_folder()));
    // The pane things are done in (the one last touched; on a phone the one shown).
    let active = remember(|| mutable_state_of(0usize));
    // The panes' trees, kept here: a phone's pager lets go of the pane it doesn't show, and a window going from wide
    // to narrow lays them out anew.
    let trees = remember({
        let tops = tops.clone();
        move || Rc::new([RefCell::new(Tree::new(tops.clone())), RefCell::new(Tree::new(tops))])
    });
    // (the trees change in place: a change bumps this, so the panes read their rows again)
    let version = remember(|| mutable_state_of(0u64));

    // All files access: read again as the app comes back (the user may have switched it in the settings).
    let permissions = LocalPermissions.current();
    let access = remember({
        let p = permissions.clone();
        move || mutable_state_of(p.is_external_storage_manager())
    });
    // (once given, the open folders are read again, now with their files)
    let granted: Rc<dyn Fn()> = {
        let (access, version, trees) = (access.clone(), version.clone(), trees.clone());
        Rc::new(move || {
            access.set(true);
            trees.iter().for_each(|t| t.borrow_mut().refresh());
            version.set(version.get() + 1);
        })
    };
    LifecycleEventEffect(LifecycleEvent::OnResume, on_event = {
        let (p, granted, access) = (permissions.clone(), granted.clone(), access.clone());
        move || {
            if !access.get() && p.is_external_storage_manager() {
                granted();
            }
        }
    });
    let scope = remember_coroutine_scope();
    let ask: Rc<dyn Fn()> = Rc::new(move || {
        let (p, granted) = (permissions.clone(), granted.clone());
        scope.launch(async move {
            if p.request_all_files_access().await {
                granted();
            }
        });
    });
    let pager = remember_pager_state(page_count = || 2);
    // How both panes show folders: hidden entries or not, and their order.
    let view = remember(|| mutable_state_of((false, Sort::default())));
    let set_view: Rc<dyn Fn(bool, Sort)> = {
        let (view, version, trees) = (view.clone(), version.clone(), trees.clone());
        Rc::new(move |show_hidden: bool, sort: Sort| {
            view.set((show_hidden, sort));
            for t in trees.iter() {
                let mut t = t.borrow_mut();
                t.show_hidden = show_hidden;
                t.sort = sort;
            }
            version.set(version.get() + 1);
        })
    };

    // (clear of the phone's status and navigation bars, and of a camera cut-out)
    Column(modifier = Modifier.fill_max_size().window_insets_padding(WindowInsets::safe_drawing()), content = move || {
        let (show_hidden, sort) = view.get();
        TopBar(show_hidden, sort, set_view.clone());
        if !access.get() {
            AccessCard(ask.clone());
        }
        let (tops, active, pager, trees, version) = (tops.clone(), active.clone(), pager.clone(), trees.clone(), version.clone());
        BoxWithConstraints(modifier = Modifier.fill_max_size(), content = move |room: &BoxWithConstraintsScope| {
            let (tops, active, pager, trees, version) = (tops.clone(), active.clone(), pager.clone(), trees.clone(), version.clone());
            if room.max_width().0 >= SIDE_BY_SIDE {
                Row(modifier = Modifier.fill_max_size(), content = move || {
                    for index in 0..2 {
                        if index == 1 {
                            VerticalDivider();
                        }
                        let (tops, active, trees, version) = (tops.clone(), active.clone(), trees.clone(), version.clone());
                        Box(modifier = Modifier.weight(1.0).fill_max_height(), content = move || {
                            Pane(trees.clone(), index, tops.clone(), version.clone(), active.get() == index, {
                                let active = active.clone();
                                Rc::new(move || active.set(index))
                            });
                        });
                    }
                });
            } else {
                // (on a phone the pane shown is the active one)
                let shown = pager.current_page() as usize;
                if active.get() != shown {
                    active.set(shown);
                }
                Column(modifier = Modifier.fill_max_size(), content = move || {
                    PageDots(shown);
                    let (tops, trees, version) = (tops.clone(), trees.clone(), version.clone());
                    HorizontalPager(pager.clone(), modifier = Modifier.fill_max_size(), page_content = move |page: i32| {
                        Pane(trees.clone(), page as usize, tops.clone(), version.clone(), false, Rc::new(|| {}));
                    });
                });
            }
        });
    });
}

/// One pane: its tree (`trees[index]`) of the tops, its folders opened in place. Side by side, a tap in it makes it
/// the active pane, which a line along its top shows (a phone's dots show its own).
#[kompozable]
fn Pane(trees: Rc<[RefCell<Tree>; 2]>, index: usize, tops: Vec<Top>, version: MutableState<u64>, active: bool, activate: Rc<dyn Fn()>) {
    let _ = version.get();
    if trees[index].borrow().tops() != tops.as_slice() {
        trees[index].borrow_mut().set_tops(tops);
    }
    let rows = trees[index].borrow().rows();
    let toggle: Rc<dyn Fn(PathBuf)> = Rc::new(move |path: PathBuf| {
        activate();
        trees[index].borrow_mut().toggle(&path);
        version.set(version.get() + 1);
    });
    let colors = MaterialTheme::color_scheme();
    Column(modifier = Modifier.fill_max_size(), content = move || {
        Box(
            modifier = Modifier
                .fill_max_width()
                .height(2.dp())
                .background(if active { colors.primary } else { Color::Transparent }),
            content = || {},
        );
        let (rows, toggle) = (rows.clone(), toggle.clone());
        LazyColumn(modifier = Modifier.fill_max_size(), content = move |this: &mut LazyListScope| {
            let toggle = toggle.clone();
            this.items_list(rows.clone(), item_content = move |row: &Row| TreeRow(row.clone(), toggle.clone()));
        });
    });
}

/// The bar above the panes: the app's name, and a menu of how folders are shown (hidden files, the order).
#[kompozable]
fn TopBar(show_hidden: bool, sort: Sort, set_view: Rc<dyn Fn(bool, Sort)>) {
    let open = remember(|| mutable_state_of(false));
    Row(
        modifier = Modifier.fill_max_width().height(48.dp()).padding_sides(start = 16.dp(), end = 4.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            Text(crate::TITLE, style = MaterialTheme::typography().title_medium, modifier = Modifier.weight(1.0));
            let (open, set_view) = (open.clone(), set_view.clone());
            Box(content = move || {
                let shown = open.clone();
                IconButton(on_click = move || shown.set(true), content = || {
                    VectorIcon(Icons::Filled::MoreVert(), Some(string_resource(Res::string::menu_more())));
                });
                let (closer, set_view) = (open.clone(), set_view.clone());
                DropdownMenu(open.get(), on_dismiss_request = move || closer.set(false), content = move || {
                    let item = |text: String, on: bool, then: (bool, Sort)| {
                        let (set_view, open) = (set_view.clone(), open.clone());
                        DropdownMenuItem(
                            text = move || Text(text.clone()),
                            on_click = move || {
                                set_view(then.0, then.1);
                                open.set(false);
                            },
                            trailing_icon = on.then(|| Rc::new(|| VectorIcon(Icons::Filled::Check(), None)) as Rc<dyn Fn()>),
                        );
                    };
                    item(string_resource(Res::string::show_hidden()), show_hidden, (!show_hidden, sort));
                    HorizontalDivider();
                    for (key, text) in [
                        (SortKey::Name, string_resource(Res::string::sort_name())),
                        (SortKey::Size, string_resource(Res::string::sort_size())),
                        (SortKey::Modified, string_resource(Res::string::sort_modified())),
                        (SortKey::Extension, string_resource(Res::string::sort_extension())),
                    ] {
                        item(text, sort.key == key, (show_hidden, Sort { key, ..sort }));
                    }
                    HorizontalDivider();
                    item(string_resource(Res::string::sort_descending()), sort.descending, (show_hidden, Sort { descending: !sort.descending, ..sort }));
                    item(string_resource(Res::string::dirs_first()), sort.dirs_first, (show_hidden, Sort { dirs_first: !sort.dirs_first, ..sort }));
                });
            });
        },
    );
}

/// Which of the two panes a phone shows: two dots, the shown one filled.
#[kompozable]
fn PageDots(shown: usize) {
    let colors = MaterialTheme::color_scheme();
    Row(
        modifier = Modifier.fill_max_width().padding_hv(0.dp(), 6.dp()),
        horizontal_arrangement = Arrangement::spaced_by_aligned(8.dp(), Alignment::CenterHorizontally),
        content = move || {
            for page in 0..2 {
                Box(
                    modifier = Modifier
                        .size(8.dp())
                        .clip(CircleShape)
                        .background(if page == shown { colors.primary } else { colors.outline_variant }),
                    content = || {},
                );
            }
        },
    );
}

/// Asks for all files access: without it a phone shows only the folders of its shared storage, not their files.
#[kompozable]
fn AccessCard(ask: Rc<dyn Fn()>) {
    Card(modifier = Modifier.fill_max_width().padding_hv(16.dp(), 8.dp()), content = move || {
        let ask = ask.clone();
        Column(modifier = Modifier.padding(16.dp()), content = move || {
            Text(string_resource(Res::string::access_title()), style = MaterialTheme::typography().title_medium);
            Text(
                string_resource(Res::string::access_body()),
                style = MaterialTheme::typography().body_medium,
                modifier = Modifier.padding_sides(top = 4.dp(), bottom = 12.dp()),
            );
            let ask = ask.clone();
            Button(on_click = move || ask(), content = || Text(string_resource(Res::string::access_allow())));
        });
    });
}

#[kompozable]
fn TreeRow(row: Row, toggle: Rc<dyn Fn(PathBuf)>) {
    let colors = MaterialTheme::color_scheme();
    match row {
        Row::Top { top, .. } => {
            let path = top.path.clone();
            let detail = top.space.map(|(free, total)| {
                string_resource_formatted(Res::string::space_free(), &[&format::size(free), &format::size(total)])
            });
            Row(
                modifier = Modifier
                    .fill_max_width()
                    .clickable(on_click = move || toggle(path.clone()))
                    .padding_hv(16.dp(), 0.dp())
                    .height(48.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    VectorIcon(top_icon(top.kind), None, modifier = Modifier.size(24.dp()), tint = colors.primary);
                    Text(
                        top.label.clone(),
                        style = MaterialTheme::typography().title_small,
                        max_lines = 1,
                        modifier = Modifier.weight(1.0).padding_sides(start = 12.dp()),
                    );
                    if let Some(detail) = detail.clone() {
                        Text(detail, style = MaterialTheme::typography().body_small, color = colors.on_surface_variant);
                    }
                },
            );
        }
        Row::Entry { entry, depth, open } => {
            let folder = entry.is_dir_like();
            let path = entry.path.clone();
            let detail = (!folder && entry.kind != Kind::Other).then(|| format::size(entry.size));
            let modifier = if folder {
                Modifier.fill_max_width().clickable(on_click = move || toggle(path.clone()))
            } else {
                Modifier.fill_max_width()
            };
            Row(
                modifier = modifier.padding_sides(start = (16.0 + INDENT * depth as f32).dp(), end = 16.dp()).height(40.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    VectorIcon(
                        icon_of(&entry, open),
                        None,
                        modifier = Modifier.size(22.dp()),
                        tint = if folder { colors.primary } else { colors.on_surface_variant },
                    );
                    Text(
                        entry.name.clone(),
                        max_lines = 1,
                        color = if entry.hidden { colors.on_surface_variant } else { colors.on_surface },
                        modifier = Modifier.weight(1.0).padding_sides(start = 12.dp()),
                    );
                    if let Some(detail) = detail.clone() {
                        Text(detail, style = MaterialTheme::typography().body_small, color = colors.on_surface_variant);
                    }
                },
            );
        }
        Row::Empty { depth } => Note(depth, string_resource(Res::string::folder_empty())),
        Row::Error { depth, message } => {
            Note(depth, string_resource_formatted(Res::string::folder_unreadable(), &[&message]))
        }
    }
}

/// A line of text in a folder's place (it is empty, it couldn't be read).
#[kompozable]
fn Note(depth: usize, text: String) {
    Text(
        text,
        style = MaterialTheme::typography().body_small,
        color = MaterialTheme::color_scheme().on_surface_variant,
        modifier = Modifier.padding_sides(start = (16.0 + INDENT * depth as f32 + 34.0).dp(), end = 16.dp()).height(32.dp()),
    );
}

/// A top's icon: the home folder, the phone or disk itself, a card, a drive, a share.
fn top_icon(kind: TopKind) -> ImageVector {
    match kind {
        TopKind::Home => Icons::Outlined::Home(),
        TopKind::Internal if cfg!(target_os = "android") => Icons::Outlined::PhoneAndroid(),
        TopKind::Internal | TopKind::Other => Icons::Outlined::Storage(),
        TopKind::SdCard => Icons::Outlined::SdCard(),
        TopKind::Usb => Icons::Outlined::Usb(),
        TopKind::Network => Icons::Outlined::Lan(),
        TopKind::Optical => Icons::Outlined::Album(),
    }
}

/// An entry's icon: an open or closed folder, a link, or a file by its extension.
fn icon_of(entry: &Entry, open: bool) -> ImageVector {
    match entry.kind {
        Kind::Dir if open => Icons::Outlined::FolderOpen(),
        Kind::Dir => Icons::Outlined::Folder(),
        Kind::Link { to_dir: true } if open => Icons::Outlined::FolderOpen(),
        Kind::Link { .. } => Icons::Outlined::Link(),
        Kind::Other => Icons::AutoMirrored::Outlined::InsertDriveFile(),
        Kind::File => match entry.extension().as_deref() {
            Some("jpg" | "jpeg" | "png" | "webp" | "gif" | "heic" | "heif" | "avif" | "bmp" | "svg") => Icons::Outlined::Image(),
            Some("mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "3gp") => Icons::Outlined::Movie(),
            Some("mp3" | "flac" | "ogg" | "opus" | "m4a" | "wav" | "aac") => Icons::Outlined::AudioFile(),
            Some("zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" | "bz2") => Icons::Outlined::FolderZip(),
            Some("apk") => Icons::Outlined::Android(),
            Some("txt" | "md" | "pdf" | "doc" | "docx" | "odt" | "rtf") => Icons::Outlined::Description(),
            _ => Icons::AutoMirrored::Outlined::InsertDriveFile(),
        },
    }
}
