//! Raf's window: the places (the home folder, bookmarks, the storage volumes), tabs of folders, and on a phone
//! without all files access, a card that asks for it; what is kept across restarts, read and written here.

use crate::places::{Top, TopKind};
use crate::Res;
use kompoz::prelude::*;
use kompoz::filekit::{PlatformFile, remember_directory_picker_launcher};
use kompoz::storage_volumes::{StorageVolume, StorageVolumeAction, StorageVolumeKind};
use raf_vfs::Sort;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The tree's tops: on the desktop the home folder first, then every mounted volume (the system's disk, drives,
/// shares); on a phone its volumes (its shared storage, an SD card, a USB drive). Without a volume list, the phone's
/// shared storage (`$EXTERNAL_STORAGE`) or the home folder. A phone's own storage is named `internal_label` (the
/// system's own name for it is long: "Internal shared storage").
fn tops_of(volumes: &[StorageVolume], home_label: String, internal_label: String) -> Vec<Top> {
    let home = (!cfg!(target_os = "android")).then(std::env::home_dir).flatten();
    let mut tops: Vec<Top> = home.iter().map(|h| Top { path: h.clone(), label: home_label.clone(), kind: TopKind::Home, space: None, volume: None }).collect();
    for v in volumes {
        let kind = match v.kind {
            StorageVolumeKind::Internal => TopKind::Internal,
            StorageVolumeKind::SdCard => TopKind::SdCard,
            StorageVolumeKind::Usb => TopKind::Usb,
            StorageVolumeKind::Network => TopKind::Network,
            StorageVolumeKind::Optical => TopKind::Optical,
            StorageVolumeKind::Other => TopKind::Other,
        };
        // (one not mounted, or locked: there where it can be mounted or unlocked, its folder given as that is done)
        if !v.is_mounted() {
            if v.can(StorageVolumeAction::Mount) || v.can(StorageVolumeAction::Unlock) {
                let path = PathBuf::from(format!("{}{}", crate::places::UNMOUNTED, v.id));
                tops.push(Top { path, label: v.description.clone(), kind, space: None, volume: Some(v.clone()) });
            }
            continue;
        }
        let Some(dir) = v.directory.as_ref().map(PathBuf::from) else { continue };
        if home.as_ref() == Some(&dir) {
            continue;
        }
        let space = (v.total_bytes > 0).then(|| (v.free_bytes.max(0) as u64, v.total_bytes as u64));
        let label = if cfg!(target_os = "android") && kind == TopKind::Internal { internal_label.clone() } else { v.description.clone() };
        tops.push(Top { path: dir, label, kind, space, volume: Some(v.clone()) });
    }
    if tops.is_empty() {
        let shared = cfg!(target_os = "android").then(|| std::env::var_os("EXTERNAL_STORAGE")).flatten().map(PathBuf::from);
        if let Some(path) = shared.or_else(std::env::home_dir) {
            tops.push(crate::places::folder_top(path, TopKind::Internal));
        }
    }
    tops
}

/// How often the devices paired with Konrul are read again (ms).
const DEVICES_EVERY: u64 = 10_000;

/// Under this width (a phone held upright) the layout is the compact one: the places in a drawer, a grid of four
/// across, the details in a sheet; from it on (a computer's window, a tablet, a phone on its side) the full one.
const SIDE_BY_SIDE: f32 = 720.0;

/// Raf's window: its places, tabs and folders (compact on a phone held upright), and above them, on a phone without
/// all files access, the card that asks for it.
#[kompozable]
pub fn Panes(prefs: MutableState<crate::settings::Prefs>) {
    let volumes = remember_storage_volumes();
    // The folders the user bookmarked, first in both panes' trees (kept across restarts: `settings`).
    let bookmarks = remember(|| mutable_state_of(Vec::<PathBuf>::new()));
    let marked = bookmarks.get();
    // The folders picked in the system's picker that aren't on the phone's storage (a cloud's): tops after the
    // bookmarks (their access kept by the system, the list across restarts). A folder of the phone's storage is shown
    // where it is instead (`content::add_grant`).
    let picked = remember(|| mutable_state_of(Vec::<PathBuf>::new()));
    let mut tops: Vec<Top> = marked.iter().map(|p| bookmark_top(p)).collect();
    tops.extend(picked.get().iter().map(|p| picked_top(p)));
    tops.extend(tops_of(&volumes.get(), string_resource(Res::string::home_folder()), string_resource(Res::string::places_internal())));
    // The devices paired with Konrul that are online now, read every few seconds off the UI thread: places of their
    // own, under "Devices" (none while Konrul isn't running); what it would paste read with them.
    let devices = remember(|| mutable_state_of(Vec::<crate::konrul::Device>::new()));
    LaunchedEffect((), {
        let devices = devices.clone();
        async move {
            loop {
                let read = with_context_background(Dispatchers::IO, || async { crate::konrul::devices() }).await;
                let online: Vec<crate::konrul::Device> = read.unwrap_or_default().into_iter().filter(|d| d.online).collect();
                crate::konrul::remember_devices(&online);
                // (and what Konrul would paste, for the menus' "Paste from Konrul")
                with_context_background(Dispatchers::IO, || async { crate::konrul::read_clip() }).await;
                if devices.peek() != online {
                    devices.set(online);
                }
                kompoz::coroutines::delay_ms(DEVICES_EVERY).await;
            }
        }
    });
    // Raf's own updates, looked for by itself (the Settings page's switch): soon after it starts, then twice a day.
    let auto_update = prefs.get().auto_update;
    LaunchedEffect(auto_update, async move {
        if auto_update {
            kompoz::coroutines::delay_ms(crate::updates::FIRST_CHECK_MS).await;
            loop {
                crate::updates::check(true).await;
                kompoz::coroutines::delay_ms(crate::updates::CHECK_EVERY_MS).await;
            }
        }
    });
    tops.extend(devices.get().iter().map(|d| Top {
        path: crate::konrul::device_path(&d.id),
        label: d.name.clone(),
        kind: if d.is_phone() { TopKind::Phone } else { TopKind::Computer },
        space: None,
        volume: None,
    }));
    let mark: Rc<dyn Fn(PathBuf, bool)> = {
        let bookmarks = bookmarks.clone();
        Rc::new(move |path: PathBuf, on: bool| {
            let mut list = bookmarks.get();
            list.retain(|p| *p != path);
            if on {
                list.push(path);
            }
            bookmarks.set(list);
        })
    };
    let marks = Marks { list: Rc::new(marked), set: mark };
    // The folders given a color or an icon of their own (kept across restarts: `settings`).
    let customized = remember(|| mutable_state_of(Vec::<(PathBuf, crate::looks::Look)>::new()));
    let looks = {
        let set: Rc<dyn Fn(PathBuf, crate::looks::Look)> = {
            let customized = customized.clone();
            Rc::new(move |path: PathBuf, look: crate::looks::Look| {
                let mut list = customized.get();
                list.retain(|(p, _)| *p != path);
                if !look.is_plain() {
                    list.push((path, look));
                }
                customized.set(list);
            })
        };
        crate::looks::Looks { map: Rc::new(customized.get().into_iter().collect()), set }
    };
    // The tabs (a folder asked for from outside opens in the tab shown).
    let tabs = remember({
        let start = tops.first().map(|t| t.path.clone()).or_else(std::env::home_dir).unwrap_or_else(|| PathBuf::from("/"));
        move || Rc::new(RefCell::new(crate::tabs::Tabs::new(start)))
    });
    // (the tabs change in place: a change bumps this, so they are shown again)
    let version = remember(|| mutable_state_of(0u64));

    // All files access: read again as the app comes back (the user may have switched it in the settings).
    let permissions = LocalPermissions.current();
    let access = remember({
        let p = permissions.clone();
        move || mutable_state_of(p.is_external_storage_manager())
    });
    // (once given, the open folders are read again, now with their files)
    let granted: Rc<dyn Fn()> = {
        let (access, version, tabs) = (access.clone(), version.clone(), tabs.clone());
        Rc::new(move || {
            access.set(true);
            tabs.borrow_mut().reload();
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
    // A folder picked: its access kept, added as a place where it isn't on the phone's storage, and opened.
    let pick = {
        let (picked, version, volumes, tabs) = (picked.clone(), version.clone(), volumes.clone(), tabs.clone());
        remember_directory_picker_launcher(on_result = move |folder: Option<PlatformFile>| {
            let Some(folder) = folder else { return };
            // (the shared storage as the tree shows it: its volume's directory, not `$EXTERNAL_STORAGE`'s `/sdcard`)
            let shared = shared_storage(&volumes.get());
            if let Some(grant) = crate::content::grant_of(&folder.path(), &shared) {
                // A folder of the phone's storage: read through the access where it is, and opened down to it.
                grant.keep();
                let path = grant.path.clone();
                crate::content::add_grant(grant);
                let mut tabs = tabs.borrow_mut();
                tabs.reload();
                tabs.active_mut().go(path);
            } else {
                // (another place: a cloud's folder, a top of its own)
                folder.bookmark_data();
                let path = PathBuf::from(folder.path());
                let mut list = picked.get();
                if !list.contains(&path) {
                    list.push(path.clone());
                    picked.set(list);
                }
                tabs.borrow_mut().active_mut().go(path);
            }
            version.set(version.get() + 1);
        })
    };
    let pick: Rc<dyn Fn()> = Rc::new(move || pick.launch());
    // A folder asked for from outside (Raf started with it, or started again while it runs): opened in the tab
    // shown, and kept as a picked place where no place has it. A file: its folder.
    let open_path: Rc<dyn Fn(PathBuf)> = {
        let (picked, version, tabs, tops) = (picked.clone(), version.clone(), tabs.clone(), tops.clone());
        Rc::new(move |path: PathBuf| {
            // (a path that isn't there: nothing opened)
            let Ok(path) = std::fs::canonicalize(&path) else { return };
            let folder = if path.is_dir() { path } else { path.parent().map_or(path.clone(), Path::to_path_buf) };
            if !tops.iter().any(|t| folder.starts_with(&t.path)) {
                let mut list = picked.get();
                if !list.contains(&folder) {
                    list.push(folder.clone());
                    picked.set(list);
                }
            }
            tabs.borrow_mut().active_mut().go(folder);
            version.set(version.get() + 1);
        })
    };
    // (the folders Raf was started with, once)
    // (shared, not a copy: the composition's next pass sees it set)
    let started = remember(|| Rc::new(std::cell::Cell::new(false)));
    if !started.replace(true) {
        std::env::args().skip(1).filter(|a| !a.starts_with('-')).map(PathBuf::from).for_each(|p| open_path(p));
    }
    SecondInstanceHandler(on_second_instance = {
        let open_path = open_path.clone();
        move |launch: SecondInstance| {
            let cwd = PathBuf::from(&launch.cwd);
            for arg in launch.args.iter().skip(1).filter(|a| !a.starts_with('-')) {
                let arg = arg.strip_prefix("file://").unwrap_or(arg);
                open_path(cwd.join(arg));
            }
        }
    });
    // The file operations, run one after another; as each ends, the folders shown are read again, and the tab
    // showing where it put things selects them.
    let ops = remember(crate::opsview::Ops::new);
    let opener = remember_coroutine_scope();
    crate::opsview::FollowOps(ops.clone(), {
        let (version, tabs, told) = (version.clone(), tabs.clone(), ops.clone());
        Rc::new(move |job: &raf_ops::Job, report: Option<&raf_ops::Report>| {
            // (a device's file fetched to be opened: opened by the app the system has for it)
            if crate::konrul::is_opening(&job.target) {
                if let Some(file) = report.and_then(|r| r.placed.first()).cloned() {
                    let told = told.clone();
                    opener.launch(async move {
                        if let Err(error) = kompoz::ui::shell::open_uri_for_result(file.to_string_lossy().into_owned()).await {
                            told.tell(format!("{}: {error}", file.display()));
                        }
                    });
                }
                return;
            }
            // (a device's files Konrul left elsewhere than asked, in its own folder: told where)
            if let Some(report) = report
                && job.sources.iter().any(|s| crate::konrul::is_remote(s))
                && !crate::konrul::is_remote(&job.target)
                && let Some(away) = report.placed.iter().find(|p| !p.starts_with(&job.target))
            {
                let dir = away.parent().unwrap_or(away).display().to_string();
                told.tell(format!("konrul:elsewhere:{dir}"));
            }
            let mut tabs = tabs.borrow_mut();
            tabs.reload();
            if let Some(report) = report
                && tabs.active().path() == job.target
            {
                tabs.active_mut().select_these(&report.placed);
            }
            version.set(version.get() + 1);
        })
    });
    // How the tabs show folders: hidden entries or not, and their order.
    let view = remember(|| mutable_state_of((false, Sort::default())));
    let set_view: Rc<dyn Fn(bool, Sort)> = {
        let (view, version) = (view.clone(), version.clone());
        Rc::new(move |show_hidden: bool, sort: Sort| {
            view.set((show_hidden, sort));
            version.set(version.get() + 1);
        })
    };

    // The settings: read once as Raf starts (until then nothing is written, so the defaults shown meanwhile don't
    // take their place), written as they change.
    let store = remember(|| preferences_data_store(crate::settings::STORE));
    let loaded = remember(|| mutable_state_of(false));
    LaunchedEffect((), {
        let (store, loaded, bookmarks, picked, tabs, volumes, set_view, prefs, customized) =
            (store.clone(), loaded.clone(), bookmarks.clone(), picked.clone(), tabs.clone(), volumes.clone(), set_view.clone(), prefs.clone(), customized.clone());
        async move {
            let kept = crate::settings::read(&store.data().first().await);
            bookmarks.set(kept.bookmarks);
            customized.set(kept.looks);
            picked.set(kept.picked);
            prefs.set(kept.prefs);
            let shared = shared_storage(&volumes.get());
            for uri in &kept.grants {
                if let Some(grant) = crate::content::grant_of(uri, &shared) {
                    crate::content::add_grant(grant);
                }
            }
            {
                let mut tabs = tabs.borrow_mut();
                tabs.mode = kept.mode;
                tabs.details = kept.details;
                tabs.places_open = kept.places_open;
                tabs.places_width = kept.places_width;
                tabs.reload();
            }
            // (the view last: it bumps the version, so all of it is shown)
            set_view(kept.show_hidden, kept.sort);
            loaded.set(true);
        }
    });
    KeepSettings(store, loaded.get(), version.clone(), {
        let (bookmarks, picked, view, tabs, prefs, customized) = (bookmarks.clone(), picked.clone(), view.clone(), tabs.clone(), prefs.clone(), customized.clone());
        Rc::new(move || {
            let (show_hidden, sort) = view.get();
            let tabs = tabs.borrow();
            crate::settings::Settings {
                bookmarks: bookmarks.get(),
                looks: customized.get(),
                picked: picked.get(),
                grants: crate::content::grant_uris(),
                show_hidden,
                sort,
                mode: tabs.mode,
                details: tabs.details,
                places_open: tabs.places_open,
                places_width: tabs.places_width,
                prefs: prefs.get(),
            }
        })
    });

    // (clear of the phone's status and navigation bars, and of a camera cut-out)
    Column(modifier = Modifier.fill_max_size().window_insets_padding(WindowInsets::safe_drawing()), content = move || {
        let (show_hidden, sort) = view.get();
        let _ = version.get();
        if !access.get() {
            AccessCard(ask.clone(), pick.clone());
        }
        let (tops, version, marks, looks, tabs, ops, set_view, prefs) = (tops.clone(), version.clone(), marks.clone(), looks.clone(), tabs.clone(), ops.clone(), set_view.clone(), prefs.clone());
        BoxWithConstraints(modifier = Modifier.fill_max_size(), content = move |room: &BoxWithConstraintsScope| {
            // (a computer's window is always the full layout: SmoothScaling keeps it from getting narrower than it needs;
            // a phone's by the window's own width, not the room given: where the wide layout needs more than the
            // screen (the places dragged wide), SmoothScaling lays it out wider and scrolls it, which would keep it)
            let window = LocalDensity.current().to_dp(LocalWindowInfo.current().container_size().width as f32);
            let compact = cfg!(target_os = "android") && room.max_width().0.min(window.0) < SIDE_BY_SIDE;
            // (what a fling of Konrul's takes: the shown tab's selection)
            let _ = version.get();
            let selected = tabs.borrow().active().selection.clone();
            FlingAnswer(selected.iter().map(|p| kompoz::ui::clipboard::file_uri(&p.to_string_lossy())).collect());
            crate::desktop::Desktop(tabs.clone(), tops.clone(), show_hidden, sort, set_view.clone(), marks.clone(), looks.clone(), version.clone(), ops.clone(), prefs.clone(), compact);
        });
    });
}

/// Konrul's fling answered while Raf is on screen: Konrul sends an ordered broadcast (FLUNG; only an app holding
/// its permission reaches Raf) and Raf gives back the `selected` files' URIs at once, none when nothing is selected.
/// The receiver is there only while Raf is resumed (nothing on a computer, where there are no broadcasts).
#[kompozable]
fn FlingAnswer(selected: Vec<String>) {
    let context = LocalContext.current();
    let current = remember_updated_state!(selected);
    LifecycleResumeEffect(
        context.clone(),
        effects = move |scope: &LifecycleResumePauseEffectScope| {
            let current = current.clone();
            let receiver = BroadcastReceiver::from_fn(move |receiver: &BroadcastReceiver, _: &kompoz::ui::configuration::Context, _: &Intent| {
                receiver.set_result_code(Activity::RESULT_OK);
                let extras = Bundle::new();
                extras.put_string_array_list("com.plyg.airlink.extra.URIS", Some(current.get()));
                receiver.set_result_extras(Some(extras));
            });
            ContextCompat::register_receiver_with_permission(
                &context,
                &receiver,
                &IntentFilter::with_action("com.plyg.airlink.action.FLUNG"),
                Some("com.plyg.permission.AIRLINK_API"),
                None,
                ContextCompat::RECEIVER_EXPORTED,
            );
            let context = context.clone();
            scope.on_pause_or_dispose(move |_| context.unregister_receiver(&receiver))
        },
    );
}

/// Writes the settings (`now` gives them) to `store` each time they change, once they were read (`loaded`). A
/// change of the tabs' view bumps `version`. A write that fails is left: the settings shown stay as they are.
#[kompozable]
fn KeepSettings(store: DataStore<Preferences>, loaded: bool, version: MutableState<u64>, now: Rc<dyn Fn() -> crate::settings::Settings>) {
    let _ = version.get();
    let settings = now();
    LaunchedEffect((loaded, settings.clone()), async move {
        if loaded {
            let _ = store.try_edit(|prefs: &mut MutablePreferences| crate::settings::write(&settings, prefs)).await;
        }
    });
}

/// The bookmarks as the rows see them: which folders are bookmarked, and how to add or remove one.
#[derive(Clone)]
pub(crate) struct Marks {
    list: Rc<Vec<PathBuf>>,
    pub(crate) set: Rc<dyn Fn(PathBuf, bool)>,
}

impl Marks {
    pub(crate) fn has(&self, path: &Path) -> bool {
        self.list.iter().any(|p| p == path)
    }
}

/// A bookmarked folder as a top of the tree, under its own name (the whole path for a root).
fn bookmark_top(path: &Path) -> Top {
    let label = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    Top { path: path.to_path_buf(), label, kind: TopKind::Bookmark, space: None, volume: None }
}

/// The phone's shared storage where the volumes put it (`/storage/emulated/0`); without them `$EXTERNAL_STORAGE`,
/// its real path where that is a link (`/sdcard`).
fn shared_storage(volumes: &[StorageVolume]) -> PathBuf {
    if let Some(dir) = volumes.iter().filter(|v| v.kind == StorageVolumeKind::Internal).find_map(|v| v.directory.clone()) {
        return PathBuf::from(dir);
    }
    let env = std::env::var_os("EXTERNAL_STORAGE").map_or_else(|| PathBuf::from("/storage/emulated/0"), PathBuf::from);
    std::fs::canonicalize(&env).unwrap_or(env)
}

/// A picked folder as a top of the tree, under the name the system gives it.
fn picked_top(path: &Path) -> Top {
    Top { path: path.to_path_buf(), label: crate::content::name(path), kind: TopKind::Picked, space: None, volume: None }
}

/// A folder row's menu, opened by a long press or a right click: add the folder to the bookmarks, or remove it.
#[kompozable]
pub(crate) fn FolderMenu(open: MutableState<bool>, path: PathBuf, marks: Marks) {
    let closer = open.clone();
    let (glass, frost) = crate::look::menu_glass();
    DropdownMenu(open.get(), modifier = glass, container_color = frost, shape = crate::look::menu_shape(), border = crate::look::menu_edge(), on_dismiss_request = move || closer.set(false), content = move || {
        let on = marks.has(&path);
        let text = string_resource(if on { Res::string::bookmark_remove() } else { Res::string::bookmark_add() });
        let (open, path, set) = (open.clone(), path.clone(), marks.set.clone());
        DropdownMenuItem(
            text = move || Text(text.clone()),
            on_click = move || {
                set(path.clone(), !on);
                open.set(false);
            },
            leading_icon = Some(Rc::new(|| VectorIcon(crate::icons::star(), None)) as Rc<dyn Fn()>),
        );
    });
}

/// `content` (a button of an icon alone) with a tooltip of `text`, what it does: shown as the pointer rests on it,
/// or a finger holds it.
#[kompozable]
pub(crate) fn Tip(text: String, content: impl Fn() + 'static) {
    TooltipBox(
        position_provider = TooltipDefaults.remember_tooltip_position_provider(TooltipAnchorPosition::Below),
        tooltip = move |s: &dyn TooltipScope| {
            let text = text.clone();
            s.PlainTooltip(content = move || Text(text.clone()));
        },
        state = remember_tooltip_state(),
        content = content,
    );
}

/// A name drawn by `content` (given the modifier to put on it and what to tell its text's layout to) that, cut short
/// with an ellipsis on the desktop, shows itself whole in a tooltip by the mouse as it rests on it. A phone has no
/// pointer to rest: there `content` is drawn as it is.
#[kompozable]
pub(crate) fn CutName(text: String, modifier: Modifier, content: impl Fn(Modifier, Option<OnTextLayout>) + 'static) {
    if cfg!(target_os = "android") {
        content(modifier, None);
        return;
    }
    let cut = remember(|| mutable_state_of(false));
    let told = cut.clone();
    let on_layout: OnTextLayout = Rc::new(move |r: &TextLayoutResult| {
        if told.peek() != r.has_visual_overflow() {
            told.set(r.has_visual_overflow());
        }
    });
    if !cut.get() {
        content(modifier, Some(on_layout));
        return;
    }
    let content = Rc::new(content);
    TooltipArea(
        tooltip = move || {
            let text = text.clone();
            Surface(
                shape = TooltipDefaults::plain_tooltip_container_shape(),
                color = TooltipDefaults::plain_tooltip_container_color(),
                content = move || {
                    Text(
                        text.clone(),
                        style = MaterialTheme::typography().body_small,
                        color = TooltipDefaults::plain_tooltip_content_color(),
                        modifier = Modifier.width_in(max = NAME_TIP_WIDTH.dp()).padding_hv(8.dp(), 4.dp()),
                    );
                },
            );
        },
        modifier = modifier,
        content = move || content(Modifier, Some(on_layout.clone())),
    );
}

/// How wide a name's tooltip gets at most before it wraps (dp): wider than a plain tooltip's 200, as a file's name
/// is often long and has no spaces to wrap at.
const NAME_TIP_WIDTH: f32 = 480.0;

/// Asks for all files access: without it a phone shows only the folders of its shared storage, not their files.
#[kompozable]
fn AccessCard(ask: Rc<dyn Fn()>, pick: Rc<dyn Fn()>) {
    Card(modifier = Modifier.fill_max_width().padding_hv(16.dp(), 8.dp()), content = move || {
        let (ask, pick) = (ask.clone(), pick.clone());
        Column(modifier = Modifier.padding(16.dp()), content = move || {
            Text(string_resource(Res::string::access_title()), style = MaterialTheme::typography().title_medium);
            Text(
                string_resource(Res::string::access_body()),
                style = MaterialTheme::typography().body_medium,
                modifier = Modifier.padding_sides(top = 4.dp(), bottom = 12.dp()),
            );
            let (ask, pick) = (ask.clone(), pick.clone());
            Row(horizontal_arrangement = Arrangement::spaced_by(8.dp()), content = move || {
                let (ask, pick) = (ask.clone(), pick.clone());
                Button(on_click = move || ask(), content = || Text(string_resource(Res::string::access_allow())));
                // (without it: one folder, picked in the system's picker)
                OutlinedButton(on_click = move || pick(), content = || Text(string_resource(Res::string::access_pick())));
            });
        });
    });
}

/// A top's icon: the home folder, the phone or disk itself, a card, a drive, a share.
pub(crate) fn top_icon(kind: TopKind) -> ImageVector {
    match kind {
        TopKind::Bookmark => crate::icons::star(),
        TopKind::Picked => crate::icons::folder(),
        TopKind::Home => crate::icons::home(),
        TopKind::Internal if cfg!(target_os = "android") => crate::icons::mobile(),
        TopKind::Internal | TopKind::Other => crate::icons::hard_drive(),
        TopKind::SdCard => crate::icons::sd_card(),
        TopKind::Usb => crate::icons::usb(),
        TopKind::Network => crate::icons::network(),
        TopKind::Optical => crate::icons::vinyl(),
        TopKind::Trash => crate::icons::trash(),
        TopKind::Recent => crate::icons::history(),
        TopKind::Settings => crate::icons::settings(),
        TopKind::Phone => crate::icons::mobile(),
        TopKind::Computer => crate::icons::desktop(),
    }
}

