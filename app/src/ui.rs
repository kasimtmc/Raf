//! A pane: the tree of the home folder and the storage volumes, their folders opened in place by a tap; above it, on
//! a phone without all files access, a card that asks for it.

use crate::tree::{Row, Top, TopKind, Tree};
use crate::{Res, format};
use kompoz::prelude::*;
use kompoz::storage_volumes::{StorageVolume, StorageVolumeKind};
use raf_vfs::{Entry, Kind};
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

#[kompozable]
pub fn Pane() {
    let volumes = remember_storage_volumes();
    let tops = tops_of(&volumes.get(), string_resource(Res::string::home_folder()));
    let tree = remember({
        let tops = tops.clone();
        move || Rc::new(RefCell::new(Tree::new(tops)))
    });
    // (the tree changes in place: a change bumps this, so the rows are read again)
    let version = remember(|| mutable_state_of(0u64));
    let _ = version.get();
    if tree.borrow().tops() != tops.as_slice() {
        tree.borrow_mut().set_tops(tops);
    }
    let rows = tree.borrow().rows();
    let toggle: Rc<dyn Fn(PathBuf)> = {
        let (tree, version) = (tree.clone(), version.clone());
        Rc::new(move |path: PathBuf| {
            tree.borrow_mut().toggle(&path);
            version.set(version.get() + 1);
        })
    };

    // All files access: read again as the app comes back (the user may have switched it in the settings); once
    // given, the open folders are read again, now with their files.
    let permissions = LocalPermissions.current();
    let access = remember({
        let p = permissions.clone();
        move || mutable_state_of(p.is_external_storage_manager())
    });
    let granted: Rc<dyn Fn()> = {
        let (tree, access) = (tree.clone(), access.clone());
        Rc::new(move || {
            access.set(true);
            tree.borrow_mut().refresh();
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

    // (clear of the phone's status and navigation bars, and of a camera cut-out)
    Column(modifier = Modifier.fill_max_size().window_insets_padding(WindowInsets::safe_drawing()), content = move || {
        if !access.get() {
            AccessCard(ask.clone());
        }
        let (rows, toggle) = (rows.clone(), toggle.clone());
        LazyColumn(modifier = Modifier.fill_max_size(), content = move |this: &mut LazyListScope| {
            let toggle = toggle.clone();
            this.items_list(rows.clone(), item_content = move |row: &Row| TreeRow(row.clone(), toggle.clone()));
        });
    });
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
