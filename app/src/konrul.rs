//! Konrul's paired devices (the phone, the other computers) and their files, through Konrul's local API: one JSON
//! request a line, its answer a line — over a Unix socket on Linux and macOS, a named pipe on Windows, a content
//! provider call on Android. Raf is one of plyGround's apps, so Konrul lets it in without asking.
//!
//! A device's folder is shown at a path of its own, `konrul:<device id>` and then the folder's path there (a
//! Windows path written with `/`, as `/C:/Users/…`); the folder Konrul shares of it (its home, a phone's storage) is
//! `konrul:<device id>` alone. Such a folder is read off the UI thread: [`list`] gives what was read last (or
//! [`LOADING`]) and asks for it again, [`take_wanted`] hands the asks to the screen, which reads each with [`fetch`]
//! and keeps it with [`store`].
//!
//! Every request here may wait for the other device (seconds): never on the UI thread.

use kompoz::prelude::*;
use raf_vfs::{Entry, Kind};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// What a device's path starts with.
const SCHEME: &str = "konrul:";

/// What [`list`] gives while a folder is being read for the first time.
pub const LOADING: &str = "\u{0}konrul:loading";

/// How long what was read of a folder is shown before it is read again, as it is shown again.
const FRESH: Duration = Duration::from_secs(2);

/// How long a request waits for its answer (as long as Konrul's Android provider lets a call wait).
const TIMEOUT: Duration = Duration::from_secs(25);

/// A paired device.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// `android`, `linux` or `windows`.
    pub platform: String,
    pub online: bool,
}

impl Device {
    pub fn is_phone(&self) -> bool {
        self.platform == "android"
    }
}

/// What went wrong: Konrul's error code (`not_shared`, `device_offline` …), or `konrul_missing` when Konrul isn't
/// running (or isn't installed), `bad_answer` for an answer that isn't one.
pub type Error = String;

// ---------- requests ----------

/// One request and its answer's `result`; the error's code otherwise.
pub fn request(method: &str, params: JsonElement) -> Result<JsonElement, Error> {
    // (on a phone, room kept for the answer: all the answers an app is waiting for share 1 MiB, and a call that
    // doesn't fit comes back empty)
    #[cfg(target_os = "android")]
    let _room = Room::take(match method {
        "files.read" => 720,
        "files.list" | "files.search" => 600,
        "files.thumb" => 150,
        _ => 30,
    });
    let id = next_id();
    result_of(&send(&line_of(id, method, params))?, id)
}

/// A request's own number, which its answer carries back: on a phone all of an app's requests go to Konrul as one
/// connection, whose answers are told apart by it only (one number for all, two at once got each other's answers).
fn next_id() -> i64 {
    use std::sync::atomic::{AtomicI64, Ordering};
    static NEXT: AtomicI64 = AtomicI64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Room for answers (KB, as a phone's app gets them: base64 in UTF-16), taken while a request waits for its answer,
/// all of them kept under Android's 1 MiB.
#[cfg(target_os = "android")]
struct Room(usize);

#[cfg(target_os = "android")]
static ROOM: (Mutex<usize>, std::sync::Condvar) = (Mutex::new(0), std::sync::Condvar::new());

#[cfg(target_os = "android")]
impl Room {
    /// How much room there is, a little under 1 MiB.
    const ALL: usize = 900;

    /// `kb` of room, waited for (all of it, when nothing else is waiting).
    fn take(kb: usize) -> Room {
        let mut used = ROOM.0.lock().unwrap_or_else(|e| e.into_inner());
        while *used > 0 && *used + kb > Self::ALL {
            used = ROOM.1.wait(used).unwrap_or_else(|e| e.into_inner());
        }
        *used += kb;
        Room(kb)
    }
}

#[cfg(target_os = "android")]
impl Drop for Room {
    fn drop(&mut self) {
        *ROOM.0.lock().unwrap_or_else(|e| e.into_inner()) -= self.0;
        ROOM.1.notify_all();
    }
}

fn line_of(id: i64, method: &str, params: JsonElement) -> String {
    json_of!({ "id": id, "method": method, "params": params }).to_string()
}

/// An answer line's `result` (the answer to request `id`: another's is none); its error's code otherwise.
fn result_of(answer: &str, id: i64) -> Result<JsonElement, Error> {
    let answer = Json.try_parse_to_json_element(answer).map_err(|_| "bad_answer".to_string())?;
    if !answer.is_object() || answer["id"].long_or_null().is_some_and(|its| its != id) {
        return Err("bad_answer".into());
    }
    if !answer["error"].is_null() {
        return Err(answer["error"]["code"].content_or_null().unwrap_or_else(|| "bad_answer".into()));
    }
    Ok(answer["result"].clone())
}

/// A request line sent, its answer line read (on Android: one provider call).
#[cfg(target_os = "android")]
fn send(line: &str) -> Result<String, Error> {
    use kompoz::ui::content_resolver::{ContentResolver, ContentResolverError};
    use kompoz::ui::uri::Uri;
    // (Konrul's release build's provider, else its debug build's)
    for authority in ["com.plyg.airlink.api", "com.plyg.airlink.debug.api"] {
        let uri = Uri::parse(&format!("content://{authority}"));
        match ContentResolver::default().try_call(&uri, "request", Some(line), None) {
            Ok(Some(bundle)) => return bundle.get_string("response").ok_or_else(|| "bad_answer".into()),
            Ok(None) => return Err("bad_answer".into()),
            Err(ContentResolverError::UnknownAuthority(_)) => continue,
            // (Konrul is there and doesn't let Raf in: not the same as Konrul missing)
            Err(ContentResolverError::Security(_)) => return Err("not_allowed".into()),
            Err(_) => return Err("konrul_missing".into()),
        }
    }
    Err("konrul_missing".into())
}

/// A request line sent, its answer line read: a connection of its own (Konrul answers on the one that asked).
#[cfg(not(target_os = "android"))]
fn send(line: &str) -> Result<String, Error> {
    exchange(line).map(|(answer, _)| answer)
}

/// A connection to Konrul, read a line at a time.
#[cfg(unix)]
#[cfg(not(target_os = "android"))]
type Connection = std::io::BufReader<std::os::unix::net::UnixStream>;
#[cfg(windows)]
type Connection = std::io::BufReader<std::fs::File>;

/// A request line sent on a connection of its own, its answer line read; the connection kept for what Konrul tells
/// on it later (a download's `files.got`).
#[cfg(not(target_os = "android"))]
fn exchange(line: &str) -> Result<(String, Connection), Error> {
    use std::io::{BufRead, BufReader, Write};
    let mut stream = connect().map_err(|_| "konrul_missing".to_string())?;
    stream.write_all(format!("{line}\n").as_bytes()).map_err(|_| "konrul_missing".to_string())?;
    let mut reader = BufReader::new(stream);
    let started = Instant::now();
    loop {
        let mut answer = String::new();
        match reader.read_line(&mut answer) {
            Ok(0) | Err(_) => return Err("konrul_missing".into()),
            Ok(_) => {}
        }
        // (an event, with no id, isn't the answer)
        if answer.contains("\"id\"") && !answer.trim_start().starts_with("{\"event\"") {
            return Ok((answer, reader));
        }
        if started.elapsed() > TIMEOUT {
            return Err("timeout".into());
        }
    }
}

/// Konrul's socket (`$XDG_RUNTIME_DIR/airlink-api.sock`, else `/tmp/airlink-api-<uid>.sock`).
#[cfg(unix)]
#[cfg(not(target_os = "android"))]
fn connect() -> std::io::Result<std::os::unix::net::UnixStream> {
    let path = match std::env::var_os("XDG_RUNTIME_DIR").filter(|r| !r.is_empty()) {
        Some(r) => PathBuf::from(r).join("airlink-api.sock"),
        None => {
            use std::os::unix::fs::MetadataExt;
            let uid = std::env::home_dir().and_then(|h| std::fs::metadata(h).ok()).map_or(0, |m| m.uid());
            PathBuf::from(format!("/tmp/airlink-api-{uid}.sock"))
        }
    };
    let stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    Ok(stream)
}

/// Konrul's named pipe (`\\.\pipe\airlink-api-<user name>`).
#[cfg(windows)]
fn connect() -> std::io::Result<std::fs::File> {
    let user = std::env::var("USERNAME").unwrap_or_default();
    std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\airlink-api-{user}"))
}

// ---------- devices ----------

/// The paired devices, as Konrul knows them now.
pub fn devices() -> Result<Vec<Device>, Error> {
    let result = request("devices", json_of!({}))?;
    let devices = result.as_array().map(|a| a.iter().filter_map(device_of).collect()).unwrap_or_default();
    Ok(devices)
}

fn device_of(e: &JsonElement) -> Option<Device> {
    Some(Device {
        id: e["id"].content_or_null()?,
        name: text(&e["name"]),
        platform: text(&e["platform"]),
        online: e["online"].boolean_or_null().unwrap_or(false),
    })
}

/// The devices last read, by id: their names for the path shown, kept as [`devices`] is read on the screen.
static KNOWN: Mutex<Vec<Device>> = Mutex::new(Vec::new());

/// Each device's shared folder (its path there), as its first listing told: a folder at it is the device's own path.
static ROOTS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// The devices kept as known (the places list them).
pub fn remember_devices(devices: &[Device]) {
    *KNOWN.lock().unwrap_or_else(|e| e.into_inner()) = devices.to_vec();
}

/// The devices kept as known, as they were last read.
pub fn known_devices() -> Vec<Device> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Files and folders here sent to device `id` by Konrul (it shows the transfer, and its user may have to accept it):
/// the transfer's id.
pub fn send_to(id: &str, paths: &[PathBuf]) -> Result<String, Error> {
    let paths: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let result = request("send", json_of!({ "device": id, "paths": paths }))?;
    Ok(text(&result["transfer_id"]))
}

/// What "Paste from Konrul" would paste now: how many items, as `clip` told (files copied or cut in Konrul's Files on
/// another device, or the files that came last).
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub count: i64,
    pub cut: bool,
}

/// The paste last read (none: nothing to paste, or a Konrul that can't).
static CLIP: Mutex<Option<Clip>> = Mutex::new(None);

/// What Konrul would paste now, read and kept (where its `features` has `paste`: not on a phone).
pub fn read_clip() -> Option<Clip> {
    let clip = if cfg!(target_os = "android") || !features().is_ok_and(|f| f.iter().any(|f| f == "paste")) {
        None
    } else {
        request("clip", json_of!({})).ok().and_then(|c| {
            (!text(&c["source"]).is_empty()).then(|| Clip {
                count: c["count"].long_or_null().unwrap_or(0),
                cut: c["cut"].boolean_or_null().unwrap_or(false),
            })
        })
    };
    *CLIP.lock().unwrap_or_else(|e| e.into_inner()) = clip.clone();
    clip
}

/// What Konrul would paste, as last read.
pub fn clip() -> Option<Clip> {
    CLIP.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// What Konrul would paste, pasted by it into `dir` (it tells the user when it's done): how many items.
pub fn paste_into(dir: &Path) -> Result<i64, Error> {
    let result = request("paste", json_of!({ "dir": dir.to_string_lossy().into_owned() }))?;
    *CLIP.lock().unwrap_or_else(|e| e.into_inner()) = None;
    Ok(result["count"].long_or_null().unwrap_or(0))
}

/// A device's name, if it is known.
pub fn device_name(id: &str) -> Option<String> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|d| d.id == id).map(|d| d.name.clone())
}

// ---------- paths ----------

/// Whether `path` is a device's (one of its folders or files).
pub fn is_remote(path: &Path) -> bool {
    path.to_string_lossy().starts_with(SCHEME)
}

/// A device's own path: the folder it shares.
pub fn device_path(id: &str) -> PathBuf {
    PathBuf::from(format!("{SCHEME}{id}"))
}

/// Whether `path` is a device's shared folder (nothing above it can be reached).
pub fn is_device_top(path: &Path) -> bool {
    split(path).is_some_and(|(_, there)| there.is_empty())
}

/// The path of `there` (a path on device `id`, as Konrul gives it).
pub fn path_of(id: &str, there: &str) -> PathBuf {
    let root = ROOTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|r| r.get(id).cloned());
    if there.is_empty() || root.as_deref() == Some(there) {
        return device_path(id);
    }
    let written = there.replace('\\', "/");
    let written = if written.starts_with('/') { written } else { format!("/{written}") };
    PathBuf::from(format!("{SCHEME}{id}{written}"))
}

/// The device and the path there of a device's `path` (`""` for its shared folder).
pub fn split(path: &Path) -> Option<(String, String)> {
    let text = path.to_string_lossy();
    let rest = text.strip_prefix(SCHEME)?;
    let (id, written) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, ""),
    };
    if id.is_empty() {
        return None;
    }
    let written = written.trim_end_matches('/');
    if written.is_empty() {
        return Some((id.to_string(), String::new()));
    }
    // (a Windows path: `/C:/Users` is `C:\Users`)
    let inner = &written[1..];
    let windows = inner.len() >= 2 && inner.as_bytes()[1] == b':' && inner.as_bytes()[0].is_ascii_alphabetic();
    let there = if windows { inner.replace('/', "\\") } else { written.to_string() };
    Some((id.to_string(), there))
}

/// The folder `path` is in, as Raf shows it (the device's own path for its shared folder); none above that.
pub fn parent(path: &Path) -> Option<PathBuf> {
    if is_device_top(path) {
        return None;
    }
    let (id, there) = split(path.parent()?)?;
    Some(path_of(&id, &there))
}

/// The path bar's pieces of a device's `path`: the device, then each folder below the one it shares.
pub fn steps(path: &Path) -> Vec<(String, PathBuf)> {
    let Some((id, there)) = split(path) else { return Vec::new() };
    let mut steps = vec![(device_name(&id).unwrap_or_else(|| id.clone()), device_path(&id))];
    let root = ROOTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|r| r.get(&id).cloned()).unwrap_or_default();
    let (mut at, rest) = match there.strip_prefix(root.as_str()) {
        Some(rest) if !root.is_empty() => (root.clone(), rest.to_string()),
        _ => (String::new(), there.clone()),
    };
    for part in rest.split(['/', '\\']).filter(|p| !p.is_empty()) {
        at = match at.is_empty() {
            true if there.starts_with('/') => format!("/{part}"),
            true => part.to_string(),
            false => child_of(&at, part),
        };
        steps.push((part.to_string(), path_of(&id, &at)));
    }
    steps
}

/// A child's path there: `there` joined with `name` (by `\` on Windows).
fn child_of(there: &str, name: &str) -> String {
    let sep = if there.contains('\\') { '\\' } else { '/' };
    if there.ends_with(sep) { format!("{there}{name}") } else { format!("{there}{sep}{name}") }
}

/// What a device path's last part is called (a device's own path: its name).
pub fn name_of(path: &Path) -> String {
    match split(path) {
        Some((id, there)) if there.is_empty() => device_name(&id).unwrap_or(id),
        _ => path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

// ---------- folders ----------

/// What was read of a folder, and when.
type Read = (Instant, Result<Vec<Entry>, Error>);

thread_local! {
    /// What was read of each folder, and when.
    static READ: RefCell<HashMap<PathBuf, Read>> = RefCell::new(HashMap::new());
    /// The folders asked for, to be read off the UI thread.
    static WANTED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    /// The folders being read now (not asked for again meanwhile).
    static READING: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// A device folder's entries as last read (read again if that was a while ago), or [`LOADING`] while it is read
/// for the first time.
pub fn list(path: &Path) -> Result<Vec<Entry>, Error> {
    let kept = READ.with(|r| r.borrow().get(path).cloned());
    if kept.as_ref().is_none_or(|(at, _)| at.elapsed() > FRESH) {
        let reading = READING.with(|r| r.borrow().iter().any(|p| p == path));
        WANTED.with(|w| {
            let mut w = w.borrow_mut();
            if !reading && !w.iter().any(|p| p == path) {
                w.push(path.to_path_buf());
            }
        });
    }
    match kept {
        Some((_, entries)) => entries,
        None => Err(LOADING.into()),
    }
}

/// The folders asked for since last time.
pub fn take_wanted() -> Vec<PathBuf> {
    let wanted = WANTED.with(|w| std::mem::take(&mut *w.borrow_mut()));
    READING.with(|r| r.borrow_mut().extend(wanted.iter().cloned()));
    wanted
}

/// What was read of `path` kept (shown as the folder is read again).
pub fn store(path: PathBuf, entries: Result<Vec<Entry>, Error>) {
    READING.with(|r| r.borrow_mut().retain(|p| *p != path));
    READ.with(|r| r.borrow_mut().insert(path, (Instant::now(), entries)));
}

/// A device folder's entries, read now (off the UI thread): a page at a time, as Konrul gives them (a phone's
/// provider answer must stay under 1 MiB), until all `total` are in.
pub fn fetch(path: &Path) -> Result<Vec<Entry>, Error> {
    let (id, there) = split(path).ok_or_else(|| "bad_request".to_string())?;
    let mut all = Vec::new();
    loop {
        let offset = all.len() as i64;
        let result = request("files.list", json_of!({ "device": &id, "path": &there, "offset": offset, "limit": LIST_PAGE }))?;
        if !result.is_object() {
            return Err("bad_answer".into());
        }
        let page = entries_of(&id, &result);
        // (a Konrul without paging tells no total: what came is all)
        let total = result["total"].long_or_null();
        let came = page.len();
        all.extend(page);
        match total {
            Some(total) if came > 0 && (all.len() as i64) < total => continue,
            _ => return Ok(all),
        }
    }
}

/// How many entries one `files.list` page asks for (Konrul gives a phone's apps 2000 at most).
const LIST_PAGE: i64 = 2000;

/// The entries of one `files.list` answer, the device's root noted.
fn entries_of(id: &str, o: &JsonElement) -> Vec<Entry> {
    let (listed, root) = (text(&o["path"]), text(&o["root"]));
    if !root.is_empty() {
        let mut roots = ROOTS.lock().unwrap_or_else(|e| e.into_inner());
        roots.get_or_insert_with(HashMap::new).insert(id.to_string(), root);
    }
    let entries = o["entries"].as_array().map(|a| a.iter().collect::<Vec<_>>()).unwrap_or_default();
    entries
        .into_iter()
        .filter_map(|e| {
            let name = e["name"].content_or_null()?;
            Some(entry_of(id, &child_of(&listed, &name), name, e))
        })
        .collect()
}

/// An entry as Konrul tells it (`{name, dir, size, mtime}`), at `there` on device `id`.
fn entry_of(id: &str, there: &str, name: String, e: &JsonElement) -> Entry {
    let dir = e["dir"].boolean_or_null().unwrap_or(false);
    let mtime = e["mtime"].long_or_null().unwrap_or(0);
    Entry {
        path: path_of(id, there),
        kind: if dir { Kind::Dir } else { Kind::File },
        size: e["size"].long_or_null().unwrap_or(0).max(0) as u64,
        modified: (mtime > 0).then(|| SystemTime::UNIX_EPOCH + Duration::from_secs(mtime as u64)),
        created: None,
        hidden: name.starts_with('.'),
        name,
    }
}

/// How many found entries one `files.search` asks for (Konrul gives a phone's apps 1000 at most).
const SEARCH_PAGE: i64 = 1000;

/// How often a running `files.search` is asked what it found since.
const SEARCH_EVERY: Duration = Duration::from_millis(300);

/// Looks under the device folder `folder` for `query` (hidden entries too with `hidden`) by Konrul on that device
/// (`files.search`), what it finds put in `sink` as it comes, until it is done or no one reads it any more (then
/// told to stop there).
pub fn search(folder: &Path, query: &str, hidden: bool, sink: &raf_vfs::search::Sink) {
    let Some((id, there)) = split(folder) else {
        return sink.fail("bad_request".into());
    };
    let ask = |offset: i64, cancel: bool| {
        let params = json_of!({
            "device": &id, "path": &there, "query": query, "hidden": hidden, "offset": offset, "limit": SEARCH_PAGE, "cancel": cancel,
        });
        request("files.search", params)
    };
    let mut offset = 0i64;
    loop {
        if sink.stopped() {
            let _ = ask(offset, true);
            return;
        }
        let result = match ask(offset, false) {
            Ok(result) => result,
            Err(code) => return sink.fail(code),
        };
        if !result.is_object() {
            return sink.fail("bad_answer".into());
        }
        let flag = |key: &str| result[key].boolean_or_null().unwrap_or(false);
        let found: Vec<Entry> = result["entries"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|e| {
                        let path = text(&e["path"]);
                        let name = Some(text(&e["name"])).filter(|n| !n.is_empty()).unwrap_or_else(|| name_of_there(&path));
                        (!path.is_empty()).then(|| entry_of(&id, &path, name, e))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let came = found.len() as i64;
        offset += came;
        sink.add(found);
        // (all it found read: done there, or nothing new yet)
        if came == 0 {
            if flag("done") {
                return sink.end(flag("cut"));
            }
            std::thread::sleep(SEARCH_EVERY);
        }
    }
}

/// The last piece of a device's own path (`/a/b` or `C:\a\b`).
fn name_of_there(there: &str) -> String {
    there.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or(there).to_string()
}

/// A primitive's content (none: empty).
fn text(e: &JsonElement) -> String {
    e.content_or_null().unwrap_or_default()
}

// ---------- files ----------

/// A device's file read into `local` (a file here), piece by piece; `on_bytes` told how far it is, `stop` asked
/// between pieces. (A phone's way: its Konrul can't write into Raf's own folders, so files.get can't bring them
/// there. One piece at a time: all the answers a phone's app is waiting for share 1 MiB, and one piece's takes about
/// 700 KB of it, so two at once fail.)
#[cfg(target_os = "android")]
pub fn read_into(path: &Path, local: &Path, on_bytes: &dyn Fn(u64, u64), stop: &dyn Fn() -> bool) -> Result<(), Error> {
    use std::io::Write;
    let (id, there) = split(path).ok_or_else(|| "bad_request".to_string())?;
    let mut file = std::fs::File::create(local).map_err(|_| "write_failed".to_string())?;
    let mut offset: u64 = 0;
    loop {
        let (size, bytes) = read_piece(&id, &there, offset)?;
        file.write_all(&bytes).map_err(|_| "write_failed".to_string())?;
        offset += bytes.len() as u64;
        on_bytes(offset, size);
        if bytes.is_empty() || offset >= size || stop() {
            return Ok(());
        }
    }
}

/// One `files.read` piece of a device's file at `offset`: the file's size and the piece's bytes.
#[cfg(target_os = "android")]
fn read_piece(id: &str, there: &str, offset: u64) -> Result<(u64, Vec<u8>), Error> {
    let result = request("files.read", json_of!({ "device": id, "path": there, "offset": offset, "length": READ_PIECE }))?;
    if !result.is_object() {
        return Err("bad_answer".into());
    }
    let size = result["size"].long_or_null().unwrap_or(0).max(0) as u64;
    Ok((size, base64(&text(&result["data"])).ok_or_else(|| "bad_answer".to_string())?))
}

/// A small picture (`size` on its longer side at most) of the picture at `path` on its device, made there by Konrul
/// (`files.thumb`): its file's bytes. Of a video (`media`), its frame about a second in, of a song its cover: asked
/// only of a Konrul here that knows them, and not again of a device that didn't answer one (too old for it).
pub fn thumb(path: &Path, size: i32, media: bool) -> Result<Vec<u8>, Error> {
    let (id, there) = split(path).ok_or_else(|| "bad_request".to_string())?;
    let silent = || SILENT.lock().unwrap_or_else(|e| e.into_inner()).contains(&id);
    if media && (!media_thumbs() || silent()) {
        return Err("unknown_method".into());
    }
    let result = request("files.thumb", json_of!({ "device": &id, "path": there, "size": size.clamp(32, 1024) }));
    if media && matches!(&result, Err(code) if code == "timeout") {
        SILENT.lock().unwrap_or_else(|e| e.into_inner()).push(id.clone());
    }
    let image = text(&result?["image"]);
    if image.is_empty() {
        return Err("no_thumb".into());
    }
    base64(&image).ok_or_else(|| "bad_answer".into())
}

/// A device's songs played by Tını here, which streams them from there itself (Konrul's `apps.send` to this
/// device's Tını, `play_remote`), `index` the one it starts with; false if it can't be (no Tını here, a Konrul
/// that can't send to this device's apps, the songs on more than one device): then they are fetched as any file.
pub fn play_in_tini(paths: &[PathBuf], index: usize) -> bool {
    let Some((device, there)) = songs_of(paths) else { return false };
    let body = json_of!({ "tini": 1, "type": "play_remote", "device": device, "paths": there, "index": index.min(paths.len() - 1) });
    send_here("tini", body)
}

/// A device's picture or video (`video`, `size` bytes) shown by Sergi here, which reads it from there itself, a
/// small one first (Konrul's `apps.send` to this device's Sergi, `view_remote`); false if it can't be (no Sergi
/// here, a Konrul that can't send to this device's apps): then it is fetched as any file. On a phone Sergi, started
/// behind Raf, can't come to the front by itself: the caller brings it there ([`SERGI`]), on the UI thread.
pub fn show_in_sergi(path: &Path, size: u64, video: bool) -> bool {
    let Some((device, there)) = split(path) else { return false };
    let view = json_of!({ "device": device, "path": there, "type": if video { "video" } else { "image" }, "size": size });
    send_here("sergi", json_of!({ "sergi": 1, "view_remote": view }))
}

/// Sergi's Android package.
pub const SERGI: &str = "com.plyg.sergi";

/// `body` sent to plyGround's `app` on this device (started if it isn't running), if this Konrul can send to its
/// own device's apps (`apps.local`) and the app is installed: whether it took it.
fn send_here(app: &str, body: JsonElement) -> bool {
    if !features().is_ok_and(|f| f.iter().any(|f| f == "apps.local")) {
        return false;
    }
    let has = request("apps.has", json_of!({ "device": "", "app": app }));
    if !has.is_ok_and(|h| h["installed"].boolean_or_null() == Some(true)) {
        return false;
    }
    request("apps.send", json_of!({ "device": "", "app": app, "open": true, "body": body })).is_ok()
}

/// The device the songs at `paths` are on and their paths there, if they are all on one.
fn songs_of(paths: &[PathBuf]) -> Option<(String, Vec<String>)> {
    let mut device = None;
    let mut there = Vec::new();
    for path in paths {
        let (id, at) = split(path)?;
        if device.get_or_insert_with(|| id.clone()) != &id {
            return None;
        }
        there.push(at);
    }
    Some((device?, there))
}

/// The devices that didn't answer a video's or a song's `files.thumb` (their Konrul too old for it), not asked again
/// while Raf runs.
static SILENT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether the Konrul here knows videos' and songs' `files.thumb` (`files.thumb.media`), as last asked (again after
/// a minute: it may have been updated).
fn media_thumbs() -> bool {
    static KNOWN: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, knows)) = *known
        && at.elapsed() < Duration::from_secs(60)
    {
        return knows;
    }
    let knows = features().is_ok_and(|f| f.iter().any(|f| f == "files.thumb.media"));
    *known = Some((Instant::now(), knows));
    knows
}

#[cfg(target_os = "android")]
/// How much of a file one `files.read` asks for (bytes): half of Konrul's most, as its answer (base64, then a Java
/// string of UTF-16 on a phone) must stay under Android's 1 MiB for a provider call's reply, which 512 KiB passes.
const READ_PIECE: i64 = 256 * 1024;

/// Standard base64 read back (padding optional); none if it isn't base64.
fn base64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let clean: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= value(c)? << (18 - 6 * i);
        }
        let take = match chunk.len() {
            4 => 3,
            3 => 2,
            2 => 1,
            _ => return None,
        };
        out.extend_from_slice(&n.to_be_bytes()[1..1 + take]);
    }
    Some(out)
}

/// What a transfer is at (`transfers`' row of it): files and bytes done of all, the file at, and its state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transfer {
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub name: String,
    /// `queued`, `running`, `done`, `failed` or `cancelled`.
    pub state: String,
    pub error: String,
}

/// Transfer `id`'s row, while Konrul lists it.
pub fn transfer(id: &str) -> Result<Option<Transfer>, Error> {
    let rows = request("transfers", json_of!({}))?;
    let Some(rows) = rows.as_array() else { return Ok(None) };
    Ok(rows.iter().find(|r| text(&r["id"]) == id).map(|r| {
        let number = |key: &str| r[key].long_or_null().unwrap_or(0).max(0) as u64;
        Transfer {
            files_done: number("files_done"),
            files_total: number("files_total"),
            bytes_done: number("bytes_done"),
            bytes_total: number("bytes_total"),
            name: text(&r["name"]),
            state: text(&r["state"]),
            error: text(&r["error"]),
        }
    }))
}

/// A device's files fetched into `dest` (a folder here) by Konrul: the transfer's id, and what tells where they
/// went once it ends.
pub fn get(id: &str, paths: &[String], dest: &Path) -> Result<(String, Got), Error> {
    let id_of = next_id();
    let line = line_of(id_of, "files.get", json_of!({ "device": id, "paths": paths, "dest": dest.to_string_lossy() }));
    // (on a computer Konrul tells `files.got` only on the connection that asked: kept open for it)
    #[cfg(not(target_os = "android"))]
    let (answer, connection) = exchange(&line)?;
    #[cfg(target_os = "android")]
    let answer = send(&line)?;
    let result = result_of(&answer, id_of)?;
    let transfer = text(&result["transfer_id"]);
    let got = Got { transfer: transfer.clone(), event: "files.got", paths: Arc::new(Mutex::new(None)) };
    #[cfg(not(target_os = "android"))]
    got.listen(connection);
    Ok((transfer, got))
}

/// Device `from`'s files sent straight into `dir` on device `to` by their Konruls (`moved`: moved), not through
/// here: the transfer's id, and what tells where they went (`files.copied`) once it ends.
pub fn relay(from: &str, paths: &[String], to: &str, dir: &str, moved: bool) -> Result<(String, Got), Error> {
    // (an older Konrul here would take the files.copy as one inside `from`: asked first whether it knows it)
    if !features()?.iter().any(|f| f == "files.relay") {
        return Err("unknown_method".into());
    }
    let id_of = next_id();
    let method = if moved { "files.move" } else { "files.copy" };
    let line = line_of(id_of, method, json_of!({ "device": from, "paths": paths, "to": to, "dir": dir }));
    #[cfg(not(target_os = "android"))]
    let (answer, connection) = exchange(&line)?;
    #[cfg(target_os = "android")]
    let answer = send(&line)?;
    let result = result_of(&answer, id_of)?;
    let transfer = text(&result["transfer_id"]);
    let got = Got { transfer: transfer.clone(), event: "files.copied", paths: Arc::new(Mutex::new(None)) };
    #[cfg(not(target_os = "android"))]
    got.listen(connection);
    Ok((transfer, got))
}

/// What this device's Konrul can be asked (`status`' `features`).
fn features() -> Result<Vec<String>, Error> {
    let result = request("status", json_of!({}))?;
    Ok(result["features"].as_array().map(|a| a.iter().filter_map(|f| f.content_or_null()).collect()).unwrap_or_default())
}

/// Where a download's files went, as Konrul's `files.got` tells (a name taken gets " (2)"; on a phone without all
/// files access they stay in Konrul's own folder).
pub struct Got {
    transfer: String,
    /// `files.got`, or a relay's `files.copied`.
    event: &'static str,
    /// (a computer's: filled by the connection's thread; a phone asks `events` instead)
    #[cfg_attr(target_os = "android", allow(dead_code))]
    paths: Arc<Mutex<Option<Vec<String>>>>,
}

impl Got {
    /// `files.got` read off the download's connection, on a thread of its own, until it comes, the connection
    /// closes or no one waits for it any more.
    #[cfg(not(target_os = "android"))]
    fn listen(&self, mut connection: Connection) {
        use std::io::{BufRead, ErrorKind};
        let (transfer, event, paths) = (self.transfer.clone(), self.event, Arc::downgrade(&self.paths));
        std::thread::spawn(move || loop {
            let mut line = String::new();
            match connection.read_line(&mut line) {
                Ok(0) => return,
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if paths.strong_count() == 0 {
                        return;
                    }
                }
                Err(_) => return,
                Ok(_) => {
                    if let Some(got) = got_of(&line, event, &transfer) {
                        if let Some(paths) = paths.upgrade() {
                            *paths.lock().unwrap_or_else(|e| e.into_inner()) = Some(got);
                        }
                        return;
                    }
                }
            }
        });
    }

    /// Where the files went, once `files.got` comes, waited for up to `wait`.
    pub fn wait(&self, wait: Duration) -> Option<Vec<String>> {
        let until = Instant::now() + wait;
        loop {
            #[cfg(not(target_os = "android"))]
            if let Some(paths) = self.paths.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                return Some(paths);
            }
            // (on a phone events aren't pushed: asked for, waiting a while for one)
            #[cfg(target_os = "android")]
            {
                let left = until.saturating_duration_since(Instant::now()).as_millis() as i64;
                let events = request("events", json_of!({ "wait_ms": left.max(1) })).ok()?;
                let found = events.as_array().and_then(|a| a.iter().find_map(|e| got_in(e, self.event, &self.transfer)));
                if found.is_some() {
                    return found;
                }
            }
            if Instant::now() >= until {
                return None;
            }
            #[cfg(not(target_os = "android"))]
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// The paths of a `files.got` (`name`) line of transfer `id`, if it is one.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn got_of(line: &str, name: &str, id: &str) -> Option<Vec<String>> {
    got_in(&Json.try_parse_to_json_element(line.trim()).ok()?, name, id)
}

/// The paths of a `files.got` (`name`) event of transfer `id`, if it is one.
fn got_in(event: &JsonElement, name: &str, id: &str) -> Option<Vec<String>> {
    if text(&event["event"]) != name || text(&event["transfer_id"]) != id {
        return None;
    }
    Some(event["paths"].as_array()?.iter().filter_map(|p| p.content_or_null()).collect())
}

/// How long `files.got` (`files.copied`) is waited for once its transfer is done (Konrul tells it just after).
const GOT_WAIT: Duration = Duration::from_secs(3);

/// Files here sent into `dir` on device `id` by Konrul: the transfer's id.
pub fn upload(id: &str, paths: &[PathBuf], dir: &str) -> Result<String, Error> {
    let paths: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let result = request("files.upload", json_of!({ "device": id, "paths": paths, "dir": dir }))?;
    Ok(text(&result["transfer_id"]))
}

/// A device's files copied (`moved`: moved) into `dir` on it.
pub fn copy_there(id: &str, paths: &[String], dir: &str, moved: bool) -> Result<(), Error> {
    request(if moved { "files.move" } else { "files.copy" }, json_of!({ "device": id, "paths": paths, "dir": dir })).map(|_| ())
}

/// A device's files deleted.
pub fn delete(id: &str, paths: &[String]) -> Result<(), Error> {
    request("files.delete", json_of!({ "device": id, "paths": paths })).map(|_| ())
}

/// A transfer stopped.
pub fn cancel(transfer_id: &str) {
    let _ = request("cancel", json_of!({ "transfer_id": transfer_id }));
}

// ---------- operations ----------

/// Where a device's file is fetched to be opened: Raf's cache's `konrul` (a folder of its own each time).
pub fn opening_dir() -> Option<PathBuf> {
    let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    crate::thumbs::cache_folder().map(|c| c.join("konrul").join(stamp.to_string()))
}

/// Whether `path` is where a device's file was fetched to be opened.
pub fn is_opening(path: &Path) -> bool {
    crate::thumbs::cache_folder().is_some_and(|c| path.starts_with(c.join("konrul")))
}

/// Whether `job` copies or moves a device's files, or into a device.
pub fn involves(job: &raf_ops::Job) -> bool {
    job.sources.iter().any(|s| is_remote(s)) || is_remote(&job.target)
}

/// A device path's folder there, its shared folder's path for the device's own.
fn there_of(id: &str, there: String) -> String {
    if !there.is_empty() {
        return there;
    }
    let root = || ROOTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|r| r.get(id).cloned());
    // (not listed yet: its listing tells it)
    if root().is_none() {
        let _ = fetch(&device_path(id));
    }
    root().unwrap_or_default()
}

/// A failure of Konrul's: its code, marked so the screen tells it as Konrul's.
fn failure(path: &Path, code: Error) -> raf_ops::Failure {
    raf_ops::Failure::Io { path: path.to_path_buf(), error: std::io::Error::other(format!("{SCHEME}{code}")) }
}

/// Konrul's code in an operation's message, if it is one of Konrul's.
pub fn code_of(message: &str) -> Option<&str> {
    message.strip_prefix(SCHEME)
}

/// A job with a device's files run (on the operation's thread): a device's files into a folder here (fetched by
/// Konrul; read piece by piece when they are to be opened), files here into a device's folder (sent by Konrul), a
/// device's files into another of its folders (copied or moved there), or into another device's folder (sent
/// straight there by their Konruls). Files of more than one place at once are not.
pub fn run_job(job: &raf_ops::Job, observer: &dyn raf_ops::Observer) -> Result<raf_ops::Report, raf_ops::Failure> {
    use raf_ops::{Failure, Kind as JobKind, Report};
    let moved = job.kind == JobKind::Move;
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let remote: Vec<Option<(String, String)>> = job.sources.iter().map(|s| split(s)).collect();
    let device = remote.first().cloned().flatten().map(|(id, _)| id);
    let all_remote = remote.iter().all(|r| r.as_ref().map(|(id, _)| Some(id)) == Some(device.as_ref()));
    let none_remote = remote.iter().all(Option::is_none);
    let theres: Vec<String> = remote.iter().flatten().map(|(_, t)| t.clone()).collect();
    match split(&job.target) {
        // A device's files into a folder here.
        None if all_remote => {
            let id = device.unwrap_or_default();
            std::fs::create_dir_all(&job.target).map_err(|error| Failure::Io { path: job.target.clone(), error })?;
            let mut placed: Vec<PathBuf> = job.sources.iter().map(|s| job.target.join(name(s))).collect();
            // (to be opened, on a phone: read here piece by piece, as its Konrul can't write into Raf's cache; a
            // computer's Konrul fetches them there, faster)
            if cfg!(target_os = "android") && is_opening(&job.target) {
                #[cfg(target_os = "android")]
                for (source, local) in job.sources.iter().zip(&placed) {
                    let current = Some(source.clone());
                    let told = |done, total| {
                        observer.progress(&raf_ops::Progress { items_done: 0, items_total: 1, bytes_done: done, bytes_total: total, current: current.clone() });
                    };
                    // (what was read of it removed when it fails: never opened half)
                    read_into(source, local, &told, &|| observer.cancelled()).map_err(|code| {
                        let _ = std::fs::remove_file(local);
                        failure(source, code)
                    })?;
                    if observer.cancelled() {
                        let _ = std::fs::remove_file(local);
                        return Err(Failure::Cancelled);
                    }
                }
            } else {
                let (transfer, got) = get(&id, &theres, &job.target).map_err(|code| failure(&job.sources[0], code))?;
                follow(&transfer, &job.target, observer)?;
                // (where they went, as Konrul tells: a taken name's " (2)", or Konrul's own folder)
                if let Some(paths) = got.wait(GOT_WAIT).filter(|p| !p.is_empty()) {
                    placed = paths.into_iter().map(PathBuf::from).collect();
                }
                if moved {
                    delete(&id, &theres).map_err(|code| failure(&job.sources[0], code))?;
                }
            }
            Ok(Report { placed, skipped: 0 })
        }
        // Files here into a device's folder.
        Some((id, there)) if none_remote => {
            let dir = there_of(&id, there);
            let transfer = upload(&id, &job.sources, &dir).map_err(|code| failure(&job.target, code))?;
            follow(&transfer, &job.target, observer)?;
            if moved {
                for source in &job.sources {
                    let removed = if source.is_dir() { std::fs::remove_dir_all(source) } else { std::fs::remove_file(source) };
                    removed.map_err(|error| Failure::Io { path: source.clone(), error })?;
                }
            }
            Ok(Report { placed: job.sources.iter().map(|s| path_of(&id, &child_of(&dir, &name(s)))).collect(), skipped: 0 })
        }
        // A device's files into another of its folders.
        Some((id, there)) if all_remote && device.as_deref() == Some(id.as_str()) => {
            let dir = there_of(&id, there);
            copy_there(&id, &theres, &dir, moved).map_err(|code| failure(&job.target, code))?;
            Ok(Report { placed: job.sources.iter().map(|s| path_of(&id, &child_of(&dir, &name(s)))).collect(), skipped: 0 })
        }
        // A device's files into another device's folder.
        Some((to, there)) if all_remote => {
            let from = device.unwrap_or_default();
            let dir = there_of(&to, there);
            let (transfer, got) = relay(&from, &theres, &to, &dir, moved).map_err(|code| failure(&job.target, code))?;
            follow(&transfer, &job.target, observer)?;
            let placed = match got.wait(GOT_WAIT).filter(|p| !p.is_empty()) {
                Some(paths) => paths.iter().map(|p| path_of(&to, p)).collect(),
                None => job.sources.iter().map(|s| path_of(&to, &child_of(&dir, &name(s)))).collect(),
            };
            Ok(Report { placed, skipped: 0 })
        }
        _ => Err(failure(&job.target, "two_devices".into())),
    }
}

/// Follows Konrul's transfer `id` to its end, telling `observer` how far it is; stopped when it is cancelled.
fn follow(id: &str, target: &Path, observer: &dyn raf_ops::Observer) -> Result<(), raf_ops::Failure> {
    let started = Instant::now();
    let mut seen = false;
    loop {
        if observer.cancelled() {
            cancel(id);
            return Err(raf_ops::Failure::Cancelled);
        }
        match transfer(id).map_err(|code| failure(target, code))? {
            Some(t) => {
                seen = true;
                observer.progress(&raf_ops::Progress {
                    items_done: t.files_done,
                    items_total: t.files_total,
                    bytes_done: t.bytes_done,
                    bytes_total: t.bytes_total,
                    current: (!t.name.is_empty()).then(|| PathBuf::from(&t.name)),
                });
                match t.state.as_str() {
                    "done" => return Ok(()),
                    "cancelled" => return Err(raf_ops::Failure::Cancelled),
                    "failed" => return Err(failure(target, if t.error.is_empty() { "failed".into() } else { t.error })),
                    _ => {}
                }
            }
            // (no longer listed: it ended a while ago; not listed yet: it is about to start)
            None if seen => return Ok(()),
            None if started.elapsed() > TIMEOUT => return Err(failure(target, "timeout".into())),
            None => {}
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_for_tini_are_all_on_one_device() {
        let at = |s: &str| PathBuf::from(s);
        assert_eq!(
            songs_of(&[at("konrul:p/Music/a.mp3"), at("konrul:p/Music/b.flac")]),
            Some(("p".to_string(), vec!["/Music/a.mp3".to_string(), "/Music/b.flac".to_string()]))
        );
        assert_eq!(songs_of(&[at("konrul:p/a.mp3"), at("konrul:q/b.mp3")]), None);
        assert_eq!(songs_of(&[at("/home/k/a.mp3")]), None);
        assert_eq!(songs_of(&[]), None);
    }

    #[test]
    fn an_answer_is_taken_only_for_its_own_request() {
        assert!(next_id() != next_id());
        assert!(result_of(r#"{"id":7,"result":{"a":1}}"#, 7).is_ok());
        assert_eq!(result_of(r#"{"id":8,"result":[]}"#, 7), Err("bad_answer".into()));
        assert_eq!(result_of(r#"{"id":7,"error":{"code":"timeout"}}"#, 7), Err("timeout".into()));
    }

    #[test]
    fn a_device_path_and_back() {
        assert_eq!(split(&device_path("abc")), Some(("abc".into(), String::new())));
        let p = path_of("abc", "/home/k/Belgeler");
        assert_eq!(p, PathBuf::from("konrul:abc/home/k/Belgeler"));
        assert_eq!(split(&p), Some(("abc".into(), "/home/k/Belgeler".into())));
        assert_eq!(p.parent().unwrap(), Path::new("konrul:abc/home/k"));
        assert!(is_remote(&p) && !is_remote(Path::new("/home/k")));
    }

    #[test]
    fn a_windows_path_is_written_with_slashes() {
        let p = path_of("w", r"C:\Users\k\Belgeler");
        assert_eq!(p, PathBuf::from("konrul:w/C:/Users/k/Belgeler"));
        assert_eq!(split(&p), Some(("w".into(), r"C:\Users\k\Belgeler".into())));
        assert_eq!(child_of(r"C:\Users\k", "a.txt"), r"C:\Users\k\a.txt");
        assert_eq!(child_of("/home/k", "a.txt"), "/home/k/a.txt");
    }

    #[test]
    fn files_got_is_told_for_its_transfer() {
        let line = r#"{"event":"files.got","transfer_id":"t1","device_id":"d","paths":["/home/k/a.txt","/home/k/b (2).txt"]}"#;
        assert_eq!(got_of(line, "files.got", "t1"), Some(vec!["/home/k/a.txt".to_string(), "/home/k/b (2).txt".to_string()]));
        assert_eq!(got_of(line, "files.got", "t2"), None);
        assert_eq!(got_of(line, "files.copied", "t1"), None);
        assert_eq!(got_of(r#"{"id":1,"result":{}}"#, "files.got", "t1"), None);
        let copied = r#"{"event":"files.copied","transfer_id":"t3","device_id":"b","from_device_id":"a","paths":["/sdcard/Download/a (2).txt"]}"#;
        assert_eq!(got_of(copied, "files.copied", "t3"), Some(vec!["/sdcard/Download/a (2).txt".to_string()]));
    }

    #[test]
    fn a_device_path_is_named_by_its_last_piece() {
        assert_eq!(name_of_there("/storage/emulated/0/DCIM/a.jpg"), "a.jpg");
        assert_eq!(name_of_there("C:\\Users\\k\\b.txt"), "b.txt");
        assert_eq!(name_of_there("/home/k/dir/"), "dir");
    }

    #[test]
    fn base64_is_read_back() {
        assert_eq!(base64("TWFu").unwrap(), b"Man");
        assert_eq!(base64("TWE=").unwrap(), b"Ma");
        assert_eq!(base64("TQ==").unwrap(), b"M");
        assert_eq!(base64("").unwrap(), b"");
        assert!(base64("T!==").is_none());
    }
}
