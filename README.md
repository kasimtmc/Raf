# Raf

<p align="center">
  <a href="https://github.com/kasimtmc/KompozR"><img src="https://raw.githubusercontent.com/kasimtmc/KompozR/main/docs/badges/kompozr-badge-animated.svg" alt="Powered by KompozR · Written in Rust"></a>
</p>

A file manager written in Rust on [KompozR](https://github.com/kasimtmc/KompozR) for the **𐰖𐰆𐰺𐱃 / Yurt** project.
It runs on Android and Linux; Windows follows. Folders are browsed in tabs beside the places, made compact on a phone
held upright, and your other devices' files with [Konrul](https://github.com/kasimtmc/Konrul) too, in two panes side
by side on a wide screen. Files can be compressed as zip or tar.gz; opening archives is to come.

Türkçe: [README.tr.md](README.tr.md).

## Status

Version 0.2.0 (see [Installing](#installing)), which updates itself. It shows the places: your home folder and drives on the desktop, the storage volumes on Android (the phone's own as "Internal storage"; with all files access, asked for on a card, or a folder picked in the system's picker without it), each with its free space. On a phone held upright it has the same layout made compact: the places in a frosted drawer dragged in from the left edge (or opened by ☰), the tabs, a toolbar with back, up, the path, a 🔍 that opens into the search box and ⓘ, the folder as a grid of four across in smaller icons and type; a tap opens an entry, the faint box at its top right corner selects it, and while something is selected a row under the toolbar, on a tone of its own, holds what is done to it most (open, or for a folder alone add to bookmarks; cut, copy, put in the trash, the details; for several, delete for good too), a long press opens the system's floating toolbar of what can be done to it (to it alone, nothing selected, unless it is selected already), nothing is left selected on coming back out of a folder, the details come up in a frosted sheet from the bottom, and the back gesture goes back in the tab's history. On a computer, and on a tablet or a phone turned wide, it has the places on the left (home and your own folders such as Pictures and Music, bookmarks, drives under Storage, each with how full it is; a handle halfway down their right edge, its arrow turning, narrows them to their icons and opens them again; their right edge dragged makes them wider or narrower, a double click on it gives them back the window's width) and tabs, each a folder under its name and a sort menu, as a list, as details (name, size, date modified, type, the date and the type left out where the list is narrow; a column's title sorts by it) or as a grid of big icons (in their place a thumbnail of a picture, a video (a frame of it), a song with a cover and a PDF (its first page); the other types an icon coloured by their kind, as in the lists; thumbnails are made once and kept in the app's cache folder, so they show at once the next time), with back, forward and up and its path in pieces to click, and a details panel at the right to show or hide (a picture's preview, else a big icon; the selected entry's name with its size and date; round buttons to open it, put it in the trash and more: a folder in a new tab, a search's find in its folder, its path copied, deleted for good; what it is, its size or contents, when it was made and changed, where a link leads, where it is); a double click or Enter goes into a folder and opens a file in the app the system has for it; Ctrl and Shift with a click, Ctrl+A and Esc select many entries or none, and a check box at an entry's top left, shown under the mouse, adds it to the selection or takes it out. On a wide screen Ctrl+C, Ctrl+X and Ctrl+V copy, cut and paste files through the system clipboard, so they also go to and from other file managers. Copies and moves run one after another in the background, with a bar showing how far they are and a button to stop them. When a name is taken, Raf asks whether to replace, keep both, skip or (for two folders) merge, for one entry or for all of them. A file is written under a hidden name until it is whole, so a stopped copy leaves no half-written file behind. On a computer Delete puts the selected entries in the trash, the one other file managers share (freedesktop.org's), as does dropping them on the Trash place; the Trash lists what is in it with where each was and when it was put there, puts the selected back, removes them for good or empties it, asking first. A search box in the toolbar (Ctrl+F comes to it) looks for what is typed in the names under the folder shown, its subfolders too, as it is typed (i and I, İ and ı alike); the results show where each one is and can be selected, copied, dragged or thrown away as the folder's entries; Esc or × ends the search. The Recent place lists the files and folders the desktop's apps used lately (the freedesktop.org list they share), the latest first. Settings, at the bottom of the places, set hidden files, folders first and the view, the theme (the system's, light or dark) and its colors (the wallpaper's, where the system lets them be read, else its accent's; or Raf's own), the language (the system's, Turkish or English), whether Delete asks before the trash, and tell Raf's version and license, with a card that checks whether a newer Raf is out (by hand, or by itself soon after Raf starts and then twice a day) and updates this copy from the release (the APK through Android's installer, the AppImage, Arch's package, the .deb, the .rpm or the .tar.gz; on a computer Restart then opens the new one; a Flatpak is updated by Flatpak), the file checked against `SHA256SUMS`; Shift+Delete removes the selected for good, after asking. Files can be dragged onto a folder, a place, a tab or a piece of the path, or into the list, and dropped there from other apps too; a drop moves them within a disk and copies them to another (with Ctrl, always copies). A menu shows hidden files or not and sets the order (by name, size, date or extension; reversed; folders first). A right click on an entry (on a tablet a long press, anywhere the Menu key or Shift+F10) opens a menu where it was (the system's own on Windows, macOS and Android; Raf's frosted one on Linux), for what is selected: open, open in a new tab, cut, copy, rename (one entry), compress (to a zip or a tar.gz, named in a dialog, in the background like a copy), send with Konrul (to one of the paired devices online), paste from Konrul into a folder, customize a folder (one of nine colors and sixteen icons, shown on its folder icon and kept in Raf's settings), add to bookmarks, show it in its folder, copy its path, put in the trash, delete permanently and, on a wide screen, properties (its type, size or contents, where a link leads, where it is, when it was made, changed and opened, its permissions; for several, how many and their size); a right click on the folder's empty space offers new (a folder, a text file, an empty file; on Linux a link to a file or a folder, picked in the system's picker), each named in a dialog that tells a taken or unusable name, paste, paste from Konrul (what was copied or cut in Konrul's Files on another device, or the files that came last; while Konrul has something to paste), select all, copy its path and, on a wide screen, properties; a right click on a place offers open, open in a new tab and, for a folder, paste into it, add to bookmarks (or remove) and copy its path; the details' ⋮ menu has the same; bookmarks are listed among the places. Every button that is only an icon tells what it does in a tooltip, and on the desktop a name cut short with "…" shows itself whole by the mouse as it rests on it. Raf follows plyGround's look: on a computer its window is frosted glass where the system blurs what is behind it (KDE Plasma, Windows 11, macOS; elsewhere its surfaces stay opaque), under the system's own title bar; on Android a picture of soft colours lies behind it; menus and dialogs are frosted glass too (menus with rounded corners and a thin edge), blurring what is under them (everywhere, the window's own blur or not); what is selected shows on a warm peach and checks are blue, a selected card of the grid edged in blue with its check at its top right. On a computer the window always keeps this wide layout and cannot be made smaller than what it shows needs; the places, the details panel and the folder's title grow with the window, and in a narrow one the view buttons fold into a ⋮ menu so the path keeps its room. Bookmarks, picked folders and how folders are shown (hidden files, the order, the view, the details panel, the places narrowed or not and their width) are kept across restarts. The devices paired with [Konrul](https://github.com/kasimtmc/Konrul) (a phone, the other computers), while they are online and Konrul runs here, are places under Devices: each opens on the folder it shares (a computer's home folder when its "Share my files with paired devices" is on, a phone's storage when Konrul has all files access there), its folders are browsed in tabs like any other (its pictures, videos (a frame of each) and songs with a cover in their thumbnails, which Konrul makes on that device; the search box looks through its subfolders there), a picture or a video opens in [Sergi](https://github.com/kasimtmc/Sergi) and a song plays in [Tını](https://github.com/kasimtmc/Tini) when they are installed here, which read it from that device themselves (Raf hands it to them through Konrul), any other file opens after it is fetched (a bar shows how far), and files are copied or cut and pasted between a device and this one, within a device, or from one device straight to another (the files don't pass through here), by Konrul's own transfers; a device's entries are put in that device's own trash (on a phone the media store's, kept 30 days), and what Konrul answers when a folder can't be read is told in words. On Android, while Raf is on screen, a fling of Konrul's takes the selected files (the shown tab's). Raf opens a folder it is started with; started again while it runs, the running one opens it.

Next: opening archives (zip, tar, 7z; RAR through an external tool); then Windows.

## Layout

```text
app/                    the app (on KompozR): the screen, the places, the tabs
  kompozResources/      texts (English, Turkish)
crates/raf-vfs/         locations: a folder's entries, their details, sorting
android/                the Android project (KompozActivity showing the app's library)
```

## Installing

The files are on the [Releases page](https://github.com/kasimtmc/Raf/releases).

- **Android** (11 or newer, arm64): `raf-<version>-android-arm64.apk`. It is signed with Konrul's key, as plyGround's
  other apps are, so it updates a Raf installed from here and talks to Konrul; one built with another key has to be
  uninstalled first.
- **Linux** (x86_64, glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Fedora 36 and later, Arch; any distribution for
  the Flatpak): the AppImage (with a `.zsync` beside it, for AppImage updaters), the Flatpak (`flatpak install --user raf-<version>-linux-x86_64.flatpak`), the .deb, the
  .rpm, Arch's package (`sudo pacman -U raf-bin-<version>-1-x86_64.pkg.tar.zst`), or the .tar.gz (its `README.txt` tells how to put it in place). It draws with Vulkan, through the computer's
  own driver.
- [Konrul](https://github.com/kasimtmc/Konrul), on each device, for your other devices' files;
  [Sergi](https://github.com/kasimtmc/Sergi) and [Tını](https://github.com/kasimtmc/Tini) open their pictures, videos
  and songs where they are installed.

`SHA256SUMS` beside them checks the files: `sha256sum -c --ignore-missing SHA256SUMS`.

## Building

Rust (stable; Cargo takes [KompozR](https://github.com/kasimtmc/KompozR) from the tag `Cargo.toml` names, or a local
copy through a `[patch]` in your own `.cargo/config.toml`), and for Android the SDK, NDK 29.0.14206865, `cargo-ndk`
and the `aarch64-linux-android` target. Gradle builds the app's Rust library itself.

```bash
cargo test --workspace
cargo run -p raf                        # the desktop
cd android && ./gradlew assembleDebug   # the phone's APK (app/build/outputs/apk/debug/)
```

Debug and release APKs alike are signed with Konrul's key, as the plyGround apps are: from `RAF_KEYSTORE`,
`RAF_KEYSTORE_PASSWORD`, `RAF_KEY_ALIAS` and `RAF_KEY_PASSWORD`, or else from `~/.android-keys/plyground.properties`
(`storeFile`, `storePassword`, `keyAlias`, `keyPassword`). Without either a release APK is unsigned and a debug one
takes Android's debug key.

Releases are built on GitHub Actions from a version tag: see [docs/releasing.md](docs/releasing.md).

## License

GPL-3.0-or-later (see [LICENSE](LICENSE)). The icons are [coolicons](https://github.com/krystonschwarze/coolicons) by Kryston Schwarze, in its bulk-round style, under the MIT licence ([app/icons/coolicons/LICENSE](app/icons/coolicons/LICENSE)); Raf shows that licence under Settings › About.
