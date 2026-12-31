//! The file operations on the screen: the queue they wait in ([`Ops`]), followed a few times a second while one runs
//! ([`FollowOps`]); a bar telling how far it is, with a way to stop it ([`OpsBar`]); the questions it asks — a name
//! taken, an entry that couldn't be read or written — and how one ended short ([`OpsDialogs`]). Copying and cutting
//! go through the system's clipboard as a file manager's do (`text/uri-list`, with GNOME's and KDE's mark of a cut),
//! so files copied in another file manager paste here and the other way round.

use crate::jobs::{Ended, Question, Queue, Reply, Status};
use crate::{Res, format};
use kompoz::prelude::*;
use kompoz::ui::clipboard::{ClipValue, file_uri};
use raf_ops::{Answer, Decision, ErrorAnswer, Job, Kind, Report};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The operations: those waiting, the one running and what the screen shows of it.
#[derive(Clone)]
pub(crate) struct Ops {
    queue: Rc<RefCell<Queue>>,
    status: MutableState<Option<Status>>,
    /// Bumped as each operation starts: what follows it starts anew.
    started: MutableState<u64>,
    /// How the last one ended short, told until the user has seen it.
    told: MutableState<Option<String>>,
}

impl Ops {
    pub fn new() -> Ops {
        Ops {
            queue: Rc::new(RefCell::new(Queue::default())),
            status: mutable_state_of(None),
            started: mutable_state_of(0),
            told: mutable_state_of(None),
        }
    }

    /// `message` told as an operation's end is (something that couldn't be done).
    pub fn tell(&self, message: String) {
        self.told.set(Some(message));
    }

    /// `job` queued, and started if none runs.
    pub fn add(&self, job: Job) {
        if job.sources.is_empty() {
            return;
        }
        self.queue.borrow_mut().waiting.push_back(job);
        self.next();
    }

    fn next(&self) {
        if self.queue.borrow_mut().start_next() {
            self.started.set(self.started.get() + 1);
        }
    }

    fn reply(&self, reply: Reply) {
        if let Some((_, running)) = &self.queue.borrow().running {
            running.reply(reply);
        }
        if let Some(mut status) = self.status.get() {
            status.question = None;
            self.status.set(Some(status));
        }
    }

    fn cancel(&self) {
        if let Some((_, running)) = &self.queue.borrow().running {
            running.cancel();
        }
    }
}

/// What starts a message told of a folder copied or moved into itself (then `copy:` or `move:`, and its name).
const INTO_ITSELF: &str = "\u{1}into:";
/// What parts an entry's name from Konrul's error in a message told (`<name>` this `konrul:<code>`).
const KONRUL: &str = "\u{1}";

/// A message told, in words: what was kept of it off the composition (a folder into itself, Konrul's error code)
/// put in the user's language now.
#[kompozable]
fn told_text(message: &str) -> String {
    if let Some(rest) = message.strip_prefix(INTO_ITSELF) {
        let (kind, name) = rest.split_once(':').unwrap_or(("copy", rest));
        let res = if kind == "copy" { Res::string::ops_into_itself_copy() } else { Res::string::ops_into_itself_move() };
        return string_resource_formatted(res, &[&name.to_string()]);
    }
    let (name, rest) = message.split_once(KONRUL).map_or(("", message), |(n, r)| (n, r));
    match crate::konrul::code_of(rest) {
        Some(code) if name.is_empty() => crate::desktop::konrul_message(code),
        Some(code) => format!("{name}: {}", crate::desktop::konrul_message(code)),
        None => message.to_string(),
    }
}

/// What is told as an operation ends: the job, and what it did when it went through.
pub(crate) type OnEnd = Rc<dyn Fn(&Job, Option<&Report>)>;

/// Follows the running operation: what it shows read a few times a second; once it ended, `on_end` told (the job,
/// and what it did when it went through) and the next one started.
#[kompozable]
pub(crate) fn FollowOps(ops: Ops, on_end: OnEnd) {
    let started = ops.started.get();
    LaunchedEffect(started, async move {
        loop {
            let running = ops.queue.borrow().running.as_ref().map(|(job, running)| (job.clone(), running.clone()));
            let Some((job, running)) = running else {
                ops.status.set(None);
                break;
            };
            let (progress, question, end) = running.look();
            if let Some(end) = end {
                ops.queue.borrow_mut().running = None;
                ops.status.set(None);
                let report = match end {
                    Ended::Done(report) => Some(report),
                    Ended::Cancelled => None,
                    Ended::IntoItself(path) => {
                        // (put in words as it is shown: a string resource is read only while composing)
                        let kind = if job.kind == Kind::Copy { "copy" } else { "move" };
                        ops.told.set(Some(format!("{INTO_ITSELF}{kind}:{}", name_of(&path))));
                        None
                    }
                    Ended::Failed { path, message } => {
                        let told = match crate::konrul::code_of(&message) {
                            Some(_) => format!("{}{KONRUL}{message}", name_of(&path)),
                            None => format!("{}: {message}", path.display()),
                        };
                        ops.told.set(Some(told));
                        None
                    }
                };
                on_end(&job, report.as_ref());
                ops.next();
                break;
            }
            let waiting = ops.queue.borrow().waiting.len();
            ops.status.set(Some(Status { kind: job.kind, progress, question, waiting }));
            kompoz::coroutines::delay_ms(100).await;
        }
    });
}

/// The running operation: what it does and to what, how far it is (a bar, the entries and bytes done), how many wait
/// after it, and a button that stops it.
#[kompozable]
pub(crate) fn OpsBar(ops: Ops) {
    let Some(status) = ops.status.get() else { return };
    let p = status.progress.clone();
    let fraction = if p.bytes_total > 0 {
        p.bytes_done as f32 / p.bytes_total as f32
    } else if p.items_total > 0 {
        p.items_done as f32 / p.items_total as f32
    } else {
        0.0
    };
    let doing = string_resource(match status.kind {
        Kind::Copy => Res::string::ops_copying(),
        Kind::Move => Res::string::ops_moving(),
        Kind::Zip | Kind::TarGz | Kind::TarXz | Kind::TarZst => Res::string::ops_compressing(),
        Kind::Extract => Res::string::ops_extracting(),
    });
    let title = match &p.current {
        Some(path) => format!("{doing}: {}", name_of(path)),
        None => doing,
    };
    let mut line = string_resource_formatted(
        Res::string::ops_progress(),
        &[&p.items_done.to_string(), &p.items_total.to_string(), &format::size(p.bytes_done), &format::size(p.bytes_total)],
    );
    if status.waiting > 0 {
        line = format!("{line} · {}", string_resource_formatted(Res::string::ops_waiting(), &[&status.waiting.to_string()]));
    }
    HorizontalDivider();
    Row(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 8.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            let (title, line) = (title.clone(), line.clone());
            Column(modifier = Modifier.weight(1.0), content = move || {
                Text(title.clone(), max_lines = 1, overflow = TextOverflow::Ellipsis, style = MaterialTheme::typography().body_medium);
                LinearProgressIndicator(move || fraction, modifier = Modifier.fill_max_width().padding_hv(0.dp(), 6.dp()));
                Text(line.clone(), style = MaterialTheme::typography().body_small, color = MaterialTheme::color_scheme().on_surface_variant);
            });
            let ops = ops.clone();
            crate::ui::Tip(string_resource(Res::string::ops_cancel()), move || {
                let ops = ops.clone();
                IconButton(on_click = move || ops.cancel(), content = || {
                    VectorIcon(crate::icons::close(), Some(string_resource(Res::string::ops_cancel())));
                });
            });
        },
    );
}

/// The running operation's question, and how the last one ended short.
#[kompozable]
pub(crate) fn OpsDialogs(ops: Ops) {
    if let Some(message) = ops.told.get() {
        let told = ops.told.clone();
        let close = move || told.set(None);
        let (glass, frost) = crate::look::dialog_glass();
        AlertDialog(
            modifier = glass,
            container_color = frost,
            on_dismiss_request = close.clone(),
            confirm_button = move || {
                let close = close.clone();
                TextButton(on_click = move || close(), content = || Text(string_resource(Res::string::ok())));
            },
            title = Some(Rc::new(|| Text(string_resource(Res::string::ops_stopped())))),
            text = Some(Rc::new(move || Text(told_text(&message)))),
        );
        return;
    }
    match ops.status.get().and_then(|s| s.question) {
        Some(Question::Conflict(conflict)) => ConflictDialog(ops.clone(), conflict),
        Some(Question::Error { path, message }) => ErrorDialog(ops.clone(), path, message),
        None => {}
    }
}

/// A name taken: replace what is there, keep both, skip it, or (two folders) merge them; for this one or all of
/// its kind; or stop.
#[kompozable]
fn ConflictDialog(ops: Ops, conflict: raf_ops::Conflict) {
    let for_all = remember(|| mutable_state_of(false));
    let answer = {
        let (ops, for_all) = (ops.clone(), for_all.clone());
        Rc::new(move |answer: Answer| ops.reply(Reply::Conflict(Decision { answer, for_all: for_all.get() })))
    };
    let title = string_resource(if conflict.folders { Res::string::conflict_folder() } else { Res::string::conflict_file() });
    let folder = conflict.existing.parent().map(name_of).unwrap_or_default();
    let what = string_resource_formatted(Res::string::conflict_text(), &[&name_of(&conflict.existing), &folder]);
    let sizes = (!conflict.folders).then(|| {
        let size = |p: &Path| std::fs::symlink_metadata(p).map(|m| format::size(m.len())).unwrap_or_default();
        string_resource_formatted(Res::string::conflict_sizes(), &[&size(&conflict.source), &size(&conflict.existing)])
    });
    let folders = conflict.folders;
    let (glass, frost) = crate::look::dialog_glass();
    AlertDialog(
        modifier = glass,
        container_color = frost,
        on_dismiss_request = || {},
        confirm_button = move || {
            let answer = answer.clone();
            FlowRow(horizontal_arrangement = Arrangement::spaced_by(4.dp()), content = move || {
                let button = |label: String, a: Answer| {
                    let answer = answer.clone();
                    TextButton(on_click = move || answer(a), content = move || Text(label.clone()));
                };
                if folders {
                    button(string_resource(Res::string::conflict_merge()), Answer::Merge);
                }
                button(string_resource(Res::string::conflict_replace()), Answer::Replace);
                button(string_resource(Res::string::conflict_keep_both()), Answer::KeepBoth);
                button(string_resource(Res::string::conflict_skip()), Answer::Skip);
            });
        },
        dismiss_button = Some(Rc::new({
            let ops = ops.clone();
            move || {
                let ops = ops.clone();
                TextButton(on_click = move || ops.cancel(), content = || Text(string_resource(Res::string::ops_cancel())));
            }
        })),
        title = Some(Rc::new(move || Text(title.clone()))),
        text = Some(Rc::new(move || {
            let (what, sizes, for_all) = (what.clone(), sizes.clone(), for_all.clone());
            Column(vertical_arrangement = Arrangement::spaced_by(8.dp()), content = move || {
                Text(what.clone());
                if let Some(sizes) = &sizes {
                    Text(sizes.clone(), style = MaterialTheme::typography().body_small);
                }
                let for_all = for_all.clone();
                Row(vertical_alignment = Alignment::CenterVertically, content = move || {
                    let set = for_all.clone();
                    Checkbox(for_all.get(), Some(Rc::new(move |on: bool| set.set(on))));
                    Text(string_resource(Res::string::conflict_for_all()));
                });
            });
        })),
    );
}

/// An entry that couldn't be read or written: try again, skip it, or stop.
#[kompozable]
fn ErrorDialog(ops: Ops, path: PathBuf, message: String) {
    let reply = {
        let ops = ops.clone();
        Rc::new(move |answer: ErrorAnswer| ops.reply(Reply::Error(answer)))
    };
    let text = format!("{}\n{message}", path.display());
    let (glass, frost) = crate::look::dialog_glass();
    AlertDialog(
        modifier = glass,
        container_color = frost,
        on_dismiss_request = || {},
        confirm_button = {
            let reply = reply.clone();
            move || {
                let reply = reply.clone();
                Row(content = move || {
                    let (retry, skip) = (reply.clone(), reply.clone());
                    TextButton(on_click = move || retry(ErrorAnswer::Retry), content = || Text(string_resource(Res::string::error_retry())));
                    TextButton(on_click = move || skip(ErrorAnswer::Skip), content = || Text(string_resource(Res::string::conflict_skip())));
                });
            }
        },
        dismiss_button = Some(Rc::new(move || {
            let reply = reply.clone();
            TextButton(on_click = move || reply(ErrorAnswer::Abort), content = || Text(string_resource(Res::string::ops_cancel())));
        })),
        title = Some(Rc::new(|| Text(string_resource(Res::string::error_title())))),
        text = Some(Rc::new(move || Text(text.clone()))),
    );
}

fn name_of(path: &Path) -> String {
    if crate::konrul::is_remote(path) {
        return crate::konrul::name_of(path);
    }
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

/// Raf's own list of a device's files copied or cut (their `konrul:` paths, a line each): no other app reads them.
const RAF_DEVICE_FILES: &str = "application/x-raf-konrul";

/// KDE's mark of files cut, and GNOME's list of files copied or cut.
const KDE_CUT: &str = "application/x-kde-cutselection";
const GNOME_FILES: &str = "x-special/gnome-copied-files";

/// Files copied (`cut`: cut) as the clipboard holds them: their `file://` URIs, GNOME's list with "copy" or "cut",
/// KDE's mark of a cut, and their paths as text.
pub(crate) fn files_clip(paths: &[PathBuf], cut: bool) -> ClipEntry {
    let (remote, local): (Vec<&PathBuf>, Vec<&PathBuf>) = paths.iter().partition(|p| crate::konrul::is_remote(p));
    let uris: Vec<String> = local.iter().map(|p| file_uri(&p.to_string_lossy())).collect();
    let mut representations = vec![
        ("text/uri-list".to_string(), ClipValue::Text(uris.iter().map(|u| format!("{u}\r\n")).collect())),
        (GNOME_FILES.to_string(), ClipValue::Text(format!("{}\n{}", if cut { "cut" } else { "copy" }, uris.join("\n")))),
        ("text/plain".to_string(), ClipValue::Text(paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"))),
    ];
    if !remote.is_empty() {
        let list = remote.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n");
        representations.push((RAF_DEVICE_FILES.to_string(), ClipValue::Text(list)));
    }
    if cut {
        representations.push((KDE_CUT.to_string(), ClipValue::Bytes(Rc::from(&b"1"[..]))));
    }
    ClipEntry::new(vec![ClipItem::of(representations)])
}

/// The files a clip holds and whether they were cut (moved when pasted) or copied; none when it holds no files.
pub(crate) fn files_of_clip(entry: &ClipEntry) -> Option<(Kind, Vec<PathBuf>)> {
    let mut files: Vec<PathBuf> = entry.items().iter().flat_map(|i| i.files()).map(PathBuf::from).collect();
    for item in entry.items() {
        if let Some(list) = item.bytes(RAF_DEVICE_FILES) {
            files.extend(String::from_utf8_lossy(&list).lines().filter(|l| !l.is_empty()).map(PathBuf::from));
        }
    }
    if files.is_empty() {
        return None;
    }
    let cut = entry.items().iter().any(|i| {
        i.bytes(KDE_CUT).is_some_and(|b| b.starts_with(b"1")) || i.bytes(GNOME_FILES).is_some_and(|b| b.starts_with(b"cut"))
    });
    Some((if cut { Kind::Move } else { Kind::Copy }, files))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_go_through_the_clipboard_copied_or_cut() {
        let paths = vec![PathBuf::from("/home/k/Belgeler/a b.txt"), PathBuf::from("/home/k/Müzik")];
        assert_eq!(files_of_clip(&files_clip(&paths, false)), Some((Kind::Copy, paths.clone())));
        assert_eq!(files_of_clip(&files_clip(&paths, true)), Some((Kind::Move, paths)));
        assert_eq!(files_of_clip(&ClipEntry::with_plain_text("merhaba")), None);
    }
}
