# BakaSwipe

Tinder-like for your MyAnimeList list, on **Android** and **Linux** (native Wayland).

| Gesture | Keyboard (PC) | MAL action |
|---|---|---|
| → right | → | Completed + score (1–10 or no score) |
| ← left | ← | Not watched: no status on MAL, kept locally so it won't show up again |
| ↑ up | ↑ | Pick Watching / Plan to Watch / On-Hold / Dropped |
| tap card | click | Expands the synopsis |
| ↶ Undo | Ctrl+Z | Undoes the last swipe |

Tabs: **Swipe**, **Lists** (one tab per status + Not watched, search, sorting, editing), **Stats**, **Settings**
(picking mode, years, formats, English titles, NSFW).

## Installation

- **Android 8+**: `BakaSwipe-vX.Y.Z.apk` from the [releases](https://github.com/ClaudeGontier/BakaSwipe-Rebirth/releases).
  v2 updates over v1 (same signature) and keeps your session, filters and Not watched list.
- **Arch Linux (AUR)**: [`bakaswipe-bin`](https://aur.archlinux.org/packages/bakaswipe-bin) (`yay -S bakaswipe-bin`).
- **Other distributions**: `bakaswipe-X.Y.Z-x86_64-linux.tar.gz` archive, then `./install.sh`
  (`PREFIX=~/.local ./install.sh` without sudo). The `.desktop` file registers `bakaswipe://` for the sign-in redirect.

Linux: Wayland only (no X11/XWayland), OpenGL ES 2 / EGL.

## MAL Client ID
1. https://myanimelist.net/apiconfig → **Create ID**
2. App Type: **Android** (no secret; also works for the Linux version)
3. App Redirect URL: `bakaswipe://oauth`
4. Copy the **Client ID**

Enter it on first launch, or bake it into the build with the `MAL_CLIENT_ID` variable.

## Build

Rust stable (≥ 1.100).

```sh
cargo test --workspace                 # tests (core + formatting)
cargo run -p bakaswipe                 # Linux app (dependencies: fontconfig, libxkbcommon, wayland, EGL)
cargo build --release -p bakaswipe     # -> target/release/bakaswipe
```

**APK** (no Gradle): JDK, Android SDK (platform 37, build-tools, NDK), `cargo install cargo-ndk`,
`rustup target add aarch64-linux-android x86_64-linux-android`, then:
```sh
ANDROID_HOME=~/Android/Sdk android/build-apk.sh   # -> dist/BakaSwipe-vX.Y.Z.apk
```
Without `SIGNING_KEYSTORE`, the APK is signed with the debug key: installable, but it can't update a CI build.

**Testing without a MAL account**: `tools/fakemal.py` simulates the API (catalog, list, OAuth):
```sh
python3 tools/fakemal.py &
BAKASWIPE_API_BASE=http://127.0.0.1:8765/v2 BAKASWIPE_OAUTH_BASE=http://127.0.0.1:8765/v1/oauth2 cargo run -p bakaswipe
```
(Android: same variables when building the APK + `adb reverse tcp:8765 tcp:8765`.)

**Debugging MAL issues**: `BAKASWIPE_DEBUG=1 bakaswipe` prints every MAL request and answer (tokens excluded).

**CI** (GitHub Actions): every push runs the tests and builds the APK and the Linux archive as artifacts.
A push to `main` with a version (`Cargo.toml`) that isn't tagged yet creates the `vX.Y.Z` release: APK, Linux archive,
and the matching `CHANGELOG.md` section as description.
Also possible: push a `vX.Y.Z` tag, or run the workflow manually with `release=vX.Y.Z`.
Then `aur.yml` fills in `packaging/aur/PKGBUILD` (version + archive sha256) and pushes `bakaswipe-bin` to the AUR;
it can be run manually with `tag=vX.Y.Z` to republish a release.
Secrets: `SIGNING_KEYSTORE_B64`, `SIGNING_STORE_PASSWORD`, `SIGNING_KEY_ALIAS`, `AUR_SSH_KEY` (private SSH key
of the AUR account; without it nothing is pushed), and optionally `MAL_CLIENT_ID`.

## Semi-random picking
- **Popular**: top ~500 by popularity (or top 25 of the season with a year filter)
- **Mix**: top ~3000 (or top 80 of the season)
- **Full random**: up to ~14000 / the whole season
- Only some ranked formats (TV, movie, OVA, special): picks from their own rankings
- Year filter: picks a random season within the range
- Anime already in your MAL list or marked Not watched are excluded

## Stack
Rust, [Slint](https://slint.dev) (UI, femtovg OpenGL renderer), ureq + rustls (HTTP), serde_json, image.
- `crates/core`: MAL API (OAuth PKCE, retries, refresh), deck picking, config, Not watched list, v1 migration.
- `crates/app`: Slint UI (`ui/`), controller, poster loading, Linux binary.
- `crates/android`: NativeActivity entry point; `android/`: manifest, resources, APK script.

## License
Copyright (C) 2026 ClaudeGontier

This program is free software: you can redistribute it and/or modify it under the terms of the
[GNU General Public License version 3](LICENSE) (GPL-3.0-only) as published by the Free Software Foundation.
It is distributed WITHOUT ANY WARRANTY.

### Icon
The icon is not covered by the GPL:
- **Background image**: by [@picociko_cr](https://x.com/picociko_cr), released into the public domain by its author.
- **Foreground logo**: official MyAnimeList logo, property of MyAnimeList.

The UI icons (`crates/app/ui/icons`) come from Material Icons (Apache 2.0).
