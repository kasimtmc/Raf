//! What the menus ask before they make or rename something — a name ([`NameDialog`]) — and the properties they show
//! ([`PropertiesDialog`]); a link made to a file or folder picked in the system's picker.

use super::{Act, InfoLine, kind_name};
use crate::making::{self, NameProblem};
use crate::tabs::Tabs;
use crate::{Res, format};
use kompoz::prelude::*;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// What a name is asked for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Naming {
    /// A new folder in this one.
    Folder(PathBuf),
    /// A new empty file in this folder (a text file: named `.txt`).
    File { dir: PathBuf, text: bool },
    /// The entry renamed.
    Rename(PathBuf),
    /// An archive of `sources` in `dir`.
    Compress { sources: Vec<PathBuf>, dir: PathBuf, kind: raf_ops::Kind },
}

impl Naming {
    /// The folder the name is in.
    fn dir(&self) -> PathBuf {
        match self {
            Naming::Folder(dir) | Naming::File { dir, .. } | Naming::Compress { dir, .. } => dir.clone(),
            Naming::Rename(path) => path.parent().map(Path::to_path_buf).unwrap_or_default(),
        }
    }

    /// The entry renamed, if it is a rename.
    fn was(&self) -> Option<&Path> {
        match self {
            Naming::Rename(path) => Some(path),
            _ => None,
        }
    }
}

impl Act {
    /// What `naming` asked for done under `name`: the entry made (or renamed) selected in the folder shown; an
    /// archive's operation queued. What couldn't be done is told.
    fn named(&self, naming: &Naming, name: &str) {
        let made = match naming {
            Naming::Folder(dir) => making::new_folder(dir, name),
            Naming::File { dir, .. } => making::new_file(dir, name),
            Naming::Rename(path) => making::rename(path, name).inspect(|to| {
                // (its own look and its bookmark follow it)
                self.looks.moved(path, to);
                if self.marks.has(path) {
                    (self.marks.set)(path.clone(), false);
                    (self.marks.set)(to.clone(), true);
                }
            }),
            Naming::Compress { sources, dir, kind } => {
                self.ops.add(raf_ops::Job { kind: *kind, sources: sources.clone(), target: dir.join(name) });
                return;
            }
        };
        match made {
            Ok(path) => self.run(&move |t: &mut Tabs| {
                t.reload();
                t.active_mut().select(path.clone());
            }),
            Err(error) => self.ops.tell(format!("{name}: {error}")),
        }
    }

    /// A link in `dir` to a file (or with `to_dir` a folder) picked in the system's picker, selected once made.
    pub(super) fn make_link(&self, dir: &Path, to_dir: bool) {
        #[cfg(unix)]
        {
            use kompoz::filekit::{FileKit, FileKitDialogSettings, FileKitMode, FileKitType, PlatformFile};
            let (me, dir) = (self.clone(), dir.to_path_buf());
            self.scope.launch(async move {
                let from = Some(PlatformFile::new(dir.to_string_lossy().into_owned()));
                let picked = if to_dir {
                    FileKit::open_directory_picker(from, FileKitDialogSettings::createDefault()).await
                } else {
                    FileKit::open_file_picker(FileKitType::File(Vec::<String>::new()), FileKitMode::Single, from, FileKitDialogSettings::createDefault()).await
                };
                let Some(target) = picked else { return };
                match making::new_link(&dir, Path::new(&target.path())) {
                    Ok(link) => me.run(&move |t: &mut Tabs| {
                        t.reload();
                        t.active_mut().select(link.clone());
                    }),
                    Err(error) => me.ops.tell(format!("{}: {error}", target.path())),
                }
            });
        }
        #[cfg(not(unix))]
        let _ = (dir, to_dir);
    }
}

/// A name asked for what `naming` makes or renames, the name it starts with given (a free one; an entry's own),
/// what can be changed of it picked (a file's name without its extension). What can't be a name there is told under
/// it, and can't be given.
#[kompozable]
pub(super) fn NameDialog(act: Act, naming: Naming) {
    let dir = naming.dir();
    let (title, confirm, start, is_dir) = match &naming {
        Naming::Folder(_) => {
            let name = string_resource(Res::string::new_folder_name());
            (name.clone(), string_resource(Res::string::create()), making::free_in(&dir, &name), true)
        }
        Naming::File { text, .. } => {
            let name = string_resource(if *text { Res::string::new_text_name() } else { Res::string::new_empty_name() });
            let title = string_resource(if *text { Res::string::new_text_title() } else { Res::string::new_empty_title() });
            (title, string_resource(Res::string::create()), making::free_in(&dir, &name), false)
        }
        Naming::Rename(path) => {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let is_dir = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
            (string_resource(Res::string::action_rename()), string_resource(Res::string::action_rename()), name, is_dir)
        }
        Naming::Compress { sources, kind, .. } => {
            let stem = making::archive_stem(sources, &string_resource(Res::string::archive_name()));
            let ext = kind.extension().unwrap_or(".zip");
            (string_resource(Res::string::action_compress()), string_resource(Res::string::action_compress()), making::free_in(&dir, &format!("{stem}{ext}")), false)
        }
    };
    let picked = making::stem_len(&start, is_dir);
    let state = remember(move || TextFieldState::with_selection(&start, TextRange::new(0, picked)));
    let focus = remember(FocusRequester::new);
    LaunchedEffect((), {
        let focus = focus.clone();
        async move {
            focus.request_focus();
        }
    });
    let typed = state.text();
    let problem = making::check_name(&dir, &typed, naming.was()).err();
    let close = {
        let asking = act.asking.clone();
        move || asking.set(None)
    };
    let give: Rc<dyn Fn()> = {
        let (act, naming, state) = (act.clone(), naming.clone(), state.clone());
        Rc::new(move || {
            let name = state.text();
            if making::check_name(&naming.dir(), &name, naming.was()).is_err() {
                return;
            }
            act.asking.set(None);
            act.named(&naming, &name);
        })
    };
    let told = problem.map(|p| {
        string_resource(match p {
            NameProblem::Empty => Res::string::name_empty(),
            NameProblem::NotAName => Res::string::name_invalid(),
            NameProblem::Taken => Res::string::name_taken(),
        })
    });
    let (glass, frost) = crate::look::dialog_glass();
    AlertDialog(
        modifier = glass,
        container_color = frost,
        on_dismiss_request = close.clone(),
        confirm_button = {
            let give = give.clone();
            move || {
                let give = give.clone();
                TextButton(on_click = move || give(), enabled = problem.is_none(), content = {
                    let confirm = confirm.clone();
                    move || Text(confirm.clone())
                });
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
        text = Some(Rc::new(move || {
            let (state, give, told) = (state.clone(), give.clone(), told.clone());
            let enter = move |event: &KeyEvent| {
                use kompoz::ui::input::Key;
                if event.r#type == KeyEventType::KeyDown && (event.key == Key::Enter || event.key == Key::NumPadEnter) {
                    give();
                    true
                } else {
                    false
                }
            };
            OutlinedTextField(
                state,
                modifier = Modifier.fill_max_width().focus_requester(&focus).on_key_event(enter),
                label = Some(Rc::new(|_: &dyn TextFieldLabelScope| Text(string_resource(Res::string::name_label()))) as TextFieldLabel),
                supporting_text = told.clone().map(|t| Rc::new(move || Text(t.clone())) as TextFieldSlot),
                is_error = told.is_some(),
                line_limits = TextFieldLineLimits::SingleLine,
            );
        }) as Rc<dyn Fn()>),
    );
}

/// The properties of `paths`: of one, what it is, its size (a folder's added up, with how many entries it holds),
/// where a link leads, where it is, its dates and its permissions; of more, how many folders and files and their
/// size all together.
#[kompozable]
pub(super) fn PropertiesDialog(act: Act, paths: Vec<PathBuf>) {
    // (a folder's size added up off the UI thread: entries and bytes)
    let measured = remember(|| mutable_state_of(None::<(u64, u64)>));
    LaunchedEffect((), {
        let (measured, paths) = (measured.clone(), paths.clone());
        async move {
            let sum = with_context_background(Dispatchers::IO, move || async move {
                paths.iter().map(|p| raf_ops::measure(p)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
            })
            .await;
            measured.set(Some(sum));
        }
    });
    let close = {
        let asking = act.asking.clone();
        move || asking.set(None)
    };
    let counting = string_resource(Res::string::props_counting());
    let size_of = move |done: Option<(u64, u64)>| done.map_or_else(|| counting.clone(), |(_, bytes)| format::size(bytes));
    let lines: Vec<(String, String, bool)> = match paths.as_slice() {
        [one] => {
            let entry = raf_vfs::entry_of(one);
            let meta = std::fs::symlink_metadata(one).ok();
            let mut lines = vec![(string_resource(Res::string::column_type()), kind_name(&entry), false)];
            lines.push((string_resource(Res::string::column_size()), size_of(measured.get()), false));
            if entry.is_dir_like()
                && let Some((items, _)) = measured.get()
            {
                lines.push((string_resource(Res::string::info_items()), string_resource_formatted(Res::string::items_count(), &[&items.saturating_sub(1).to_string()]), false));
            }
            if let Ok(target) = std::fs::read_link(one) {
                lines.push((string_resource(Res::string::info_target()), target.display().to_string(), true));
            }
            if let Some(parent) = one.parent() {
                lines.push((string_resource(Res::string::info_location()), parent.display().to_string(), true));
            }
            if let Some(created) = entry.created {
                lines.push((string_resource(Res::string::info_created()), format::date(created), false));
            }
            if let Some(modified) = entry.modified {
                lines.push((string_resource(Res::string::column_modified()), format::date(modified), false));
            }
            if let Some(accessed) = meta.as_ref().and_then(|m| m.accessed().ok()) {
                lines.push((string_resource(Res::string::props_accessed()), format::date(accessed), false));
            }
            if let Some(mode) = meta.as_ref().and_then(permissions) {
                lines.push((string_resource(Res::string::props_permissions()), mode, false));
            }
            lines
        }
        many => {
            let folders = many.iter().filter(|p| std::fs::metadata(p).is_ok_and(|m| m.is_dir())).count();
            let files = many.len() - folders;
            let mut lines = vec![(
                string_resource(Res::string::info_items()),
                string_resource_formatted(Res::string::folders_and_files(), &[&folders.to_string(), &files.to_string()]),
                false,
            )];
            lines.push((string_resource(Res::string::column_size()), size_of(measured.get()), false));
            if let Some(parent) = many.first().and_then(|p| p.parent()) {
                lines.push((string_resource(Res::string::info_location()), parent.display().to_string(), true));
            }
            lines
        }
    };
    let title = match paths.as_slice() {
        [one] => one.file_name().map_or_else(|| one.display().to_string(), |n| n.to_string_lossy().into_owned()),
        many => string_resource_formatted(Res::string::items_count(), &[&many.len().to_string()]),
    };
    let (glass, frost) = crate::look::dialog_glass();
    AlertDialog(
        modifier = glass,
        container_color = frost,
        on_dismiss_request = close.clone(),
        confirm_button = move || {
            let close = close.clone();
            TextButton(on_click = move || close(), content = || Text(string_resource(Res::string::ok())));
        },
        title = Some(Rc::new(move || Text(title.clone(), max_lines = 2, overflow = TextOverflow::Ellipsis)) as Rc<dyn Fn()>),
        text = Some(Rc::new(move || {
            let lines = lines.clone();
            Column(modifier = Modifier.width_in(min = 320.dp()), content = move || {
                for (label, value, long) in lines.iter().cloned() {
                    InfoLine(label, value, long);
                }
            });
        }) as Rc<dyn Fn()>),
    );
}

/// An entry's permissions as `ls` shows them, and in octal ("rwxr-xr-x (755)").
#[cfg(unix)]
fn permissions(meta: &std::fs::Metadata) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    let mode = meta.permissions().mode();
    let bits: String = (0..9)
        .rev()
        .map(|i| if mode & (1 << i) != 0 { ['x', 'w', 'r'][i % 3] } else { '-' })
        .collect();
    Some(format!("{bits} ({:o})", mode & 0o777))
}

#[cfg(not(unix))]
fn permissions(_: &std::fs::Metadata) -> Option<String> {
    None
}

/// A locked (encrypted) volume's passphrase asked, the volume unlocked with it, then mounted and its folder shown
/// (`new_tab`: in a new tab). A wrong one is told under the field, the dialog left open to try again.
#[kompozable]
pub(super) fn UnlockDialog(act: Act, volume: kompoz::storage_volumes::StorageVolume, new_tab: bool) {
    use kompoz::storage_volumes::{StorageManager, StorageVolumeError};
    let state = remember(TextFieldState::default);
    let wrong = remember(|| mutable_state_of(false));
    let busy = remember(|| mutable_state_of(false));
    let focus = remember(FocusRequester::new);
    LaunchedEffect((), {
        let focus = focus.clone();
        async move {
            focus.request_focus();
        }
    });
    let close = {
        let asking = act.asking.clone();
        move || asking.set(None)
    };
    let give: Rc<dyn Fn()> = {
        let (act, volume, state, wrong, busy) = (act.clone(), volume.clone(), state.clone(), wrong.clone(), busy.clone());
        Rc::new(move || {
            let passphrase = state.text();
            if passphrase.is_empty() || busy.get() {
                return;
            }
            busy.set(true);
            let (act, volume, wrong, busy) = (act.clone(), volume.clone(), wrong.clone(), busy.clone());
            act.scope.clone().launch(async move {
                let storage = StorageManager::default();
                let opened = match storage.unlock(&volume, &passphrase).await {
                    Ok(opened) => opened,
                    Err(StorageVolumeError::WrongPassphrase) => {
                        busy.set(false);
                        wrong.set(true);
                        return;
                    }
                    Err(error) => {
                        act.asking.set(None);
                        super::volume_error(&volume.description, &error).into_iter().for_each(|m| act.ops.tell(m));
                        return;
                    }
                };
                act.asking.set(None);
                // (unlocked: mounted where it isn't yet)
                match opened.directory.clone().filter(|_| opened.is_mounted()) {
                    Some(dir) => act.show_mounted(PathBuf::from(dir), new_tab),
                    None => act.mount(opened, new_tab),
                }
            });
        })
    };
    let title = string_resource_formatted(Res::string::volume_unlock_title(), &[&volume.description]);
    let confirm = string_resource(Res::string::volume_unlock()).trim_end_matches('…').to_string();
    let told = wrong.get().then(|| string_resource_formatted(Res::string::volume_wrong_passphrase(), &[&volume.description]));
    let enabled = !busy.get();
    let (glass, frost) = crate::look::dialog_glass();
    AlertDialog(
        modifier = glass,
        container_color = frost,
        on_dismiss_request = close.clone(),
        confirm_button = {
            let give = give.clone();
            move || {
                let give = give.clone();
                TextButton(on_click = move || give(), enabled = enabled, content = {
                    let confirm = confirm.clone();
                    move || Text(confirm.clone())
                });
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
        text = Some(Rc::new(move || {
            let (state, give, told) = (state.clone(), give.clone(), told.clone());
            let enter = move |event: &KeyEvent| {
                use kompoz::ui::input::Key;
                if event.r#type == KeyEventType::KeyDown && (event.key == Key::Enter || event.key == Key::NumPadEnter) {
                    give();
                    true
                } else {
                    false
                }
            };
            OutlinedSecureTextField(
                state,
                modifier = Modifier.fill_max_width().focus_requester(&focus).on_key_event(enter),
                label = Some(Rc::new(|_: &dyn TextFieldLabelScope| Text(string_resource(Res::string::volume_passphrase()))) as TextFieldLabel),
                supporting_text = told.clone().map(|t| Rc::new(move || Text(t.clone())) as TextFieldSlot),
                is_error = told.is_some(),
            );
        }) as Rc<dyn Fn()>),
    );
}
