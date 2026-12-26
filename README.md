# Raf

<p align="center">
  <a href="https://github.com/kasimtmc/KompozR"><img src="https://raw.githubusercontent.com/kasimtmc/KompozR/main/docs/badges/kompozr-badge-animated.svg" alt="Powered by KompozR · Written in Rust"></a>
</p>

A file manager written in Rust on [KompozR](https://github.com/kasimtmc/KompozR) for the **𐰖𐰆𐰺𐱃 / Yurt** project.
Android first; Linux and Windows follow. Folders are browsed as a tree that opens in place, in two panes side by side;
archives, previews and sending files to your other devices with [Konrul](https://github.com/kasimtmc/Konrul) are to
come.

Türkçe: [README.tr.md](README.tr.md).

## Status

Just started. It shows a tree whose folders open in place: your home folder and drives on the desktop, the storage volumes on Android (with all files access, asked for on a card), each with its free space. It has two panes, each its own tree: side by side in a wide window, and on a phone one at a time, a swipe away from the other. A menu shows hidden files or not and sets the order (by name, size, date or extension; reversed; folders first).

Next: two panes, hidden files, sorting and bookmarks; then file operations, previews,
archives and Konrul.

## Layout

```text
app/                    the app (on KompozR): the screen, the tree
  kompozResources/      texts (English, Turkish)
crates/raf-vfs/         locations: a folder's entries, their details, sorting
android/                the Android project (KompozActivity showing the app's library)
```

## Building

Rust (stable; Cargo takes [KompozR](https://github.com/kasimtmc/KompozR) from the tag `Cargo.toml` names, or a local
copy through a `[patch]` in your own `.cargo/config.toml`), and for Android the SDK, NDK 29.0.14206865, `cargo-ndk`
and the `aarch64-linux-android` target. Gradle builds the app's Rust library itself.

```bash
cargo test --workspace
cargo run -p raf                        # the desktop
cd android && ./gradlew assembleDebug   # the phone's APK (app/build/outputs/apk/debug/)
```

A release APK is signed with Konrul's key, as the plyGround apps are: `RAF_KEYSTORE`, `RAF_KEYSTORE_PASSWORD`,
`RAF_KEY_ALIAS` and `RAF_KEY_PASSWORD` for `./gradlew assembleRelease`.

## License

GPL-3.0-or-later (see [LICENSE](LICENSE)).
