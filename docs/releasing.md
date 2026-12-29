# Releasing

Releases are built by the [Release workflow](../.github/workflows/release.yml) on GitHub Actions. A version tag publishes
the release with every file and its notes; nothing is done by hand. A version with a suffix (`0.2.0-beta.1`) is
published as a pre-release, any other as the latest release.

| Job | Runs on | Makes |
|---|---|---|
| `android` | Ubuntu 24.04 | `raf-<v>-android-arm64.apk` |
| `linux` | Ubuntu 22.04 | `raf-<v>-linux-x86_64` `.tar.gz`, `.AppImage` and its `.AppImage.zsync`, `.deb`, `.rpm`, and `raf-<v>-PKGBUILD` |
| `flatpak` | Ubuntu 24.04 | `raf-<v>-linux-x86_64.flatpak` (22.04's flatpak-builder is too old for the Freedesktop SDK) |
| `arch` | Arch Linux (container) | `raf-bin-<v>-1-x86_64.pkg.tar.zst` (for `pacman -U`): the AUR package built by makepkg |
| `release` | Ubuntu 24.04 | the release with the files and `SHA256SUMS` |

Built on Ubuntu 22.04, the Linux program wants glibc 2.35 or newer (the Flatpak brings its own). The AppImage carries its
update information (`appimage_update` in `app/Cargo.toml`), so AppImage updaters find the latest release's `.zsync`.

The Linux files are made by KompozR's packager (`cargo xtask package linux`, which runs the `kompoz` tool KompozR pins;
`cargo xtask tool install` installs it) at the tag `KOMPOZR_PACKAGER` names in the workflow; the app builds with the
KompozR its `Cargo.toml` names.

## Steps

1. Put the new version in `VERSION` and `Cargo.toml` (`[workspace.package] version`). Android's `versionCode`
   follows from it (0.1.0 → 100).
2. Write the release notes in `docs/releases/v<version>.md`.
3. Commit, then tag and push the tag:

   ```bash
   git tag v0.1.0 && git push origin v0.1.0
   ```

4. The workflow builds the files and publishes the release (if a job fails, nothing is published: fix it, then
   move the tag, `git tag -f v0.1.0 && git push -f origin v0.1.0`, or tag a new version).
5. The AUR: `raf-<v>-PKGBUILD` (its source the release's .tar.gz, its maintainer the `maintainer` in
   `app/Cargo.toml`) goes to the `raf-bin` package's repository on the AUR as `PKGBUILD`:

   ```bash
   git clone ssh://aur@aur.archlinux.org/raf-bin.git && cd raf-bin
   gh release download v0.1.0 -R kasimtmc/Raf -p raf-0.1.0-PKGBUILD -O PKGBUILD --clobber
   makepkg -f && makepkg --printsrcinfo > .SRCINFO
   git add PKGBUILD .SRCINFO && git commit -m "raf-bin 0.1.0" && git push
   ```

   Pushing wants an AUR account with your SSH public key in it (My Account → SSH Public Key).

Running the workflow by hand (Actions → Release → Run workflow) builds the files as artifacts without a release.

## Android signing

The APK is signed with Konrul's key: the plyGround apps share it, since Konrul grants its API's permission
(`com.plyg.permission.AIRLINK_API`) by signature. The workflow takes it from the repository's secrets (Settings →
Secrets and variables → Actions), the same values as Konrul's and Sergi's:

- `ANDROID_KEYSTORE_BASE64`: `base64 -w0` of the .jks
- `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`

Without them the APK is unsigned (and the workflow warns). Locally, debug and release builds are signed with the
same key: from `RAF_KEYSTORE` (the .jks's path), `RAF_KEYSTORE_PASSWORD`, `RAF_KEY_ALIAS` and `RAF_KEY_PASSWORD`,
else from `~/.android-keys/plyground.properties` (`storeFile`, `storePassword`, `keyAlias`, `keyPassword`; kept on the
machine, in no repository), the file every plyGround app reads. With neither, debug builds take Android's debug key.

An APK signed with another key can't update an installed one (`INSTALL_FAILED_UPDATE_INCOMPATIBLE`): the installed
one has to be uninstalled first, and its data goes with it.
