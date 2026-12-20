# Changelog

## v2.0.3

### Changes
- **Debug mode**: run `BAKASWIPE_DEBUG=1 bakaswipe` to print every MAL request (method, URL, form fields) and
  MAL's answer to the terminal, along with the UI action that triggered each write. Tokens are never printed.

## v2.0.2

### Fixes
- **Watched swipe saved as Watching without a score**: list updates now use `PUT`, as in MAL's documentation,
  and the status/score MAL actually stored is checked: if MAL didn't apply the change, the card comes back
  and an error is shown instead of failing silently.

### Changes
- **Cards show only the title and basic info** (season, format, episodes, genres); tap a card to see the synopsis
  and the studio.

## v2.0.1

### Changes
- **English everywhere**: the app, the docs and the AUR package are now in English
  (score labels follow MAL's: Masterpiece, Great, Very Good…).
- **Arch Linux**: published on the AUR as [`bakaswipe-bin`](https://aur.archlinux.org/packages/bakaswipe-bin),
  updated automatically on every release.

## v2.0.0

Full rewrite in **Rust + Slint**: a single codebase for Android and, new, **Linux** (native Wayland).

### New
- **Linux version**: native Wayland (no XWayland), resizable window with centered content,
  keyboard shortcuts (← → ↑ to swipe, Ctrl+Z to undo, Esc to close a dialog).
  Release archive with `install.sh`. MAL sign-in comes back to the app through `bakaswipe://`
  (single instance: the link is forwarded to the already open window).

### Updating from v1
- Same Android app (updates over v1, home screen shortcut kept).
- Automatically keeps the MAL session, the Client ID, the filters and the Not watched list.

### Technical
- Rust (2024 edition), Slint 1.19 (femtovg OpenGL renderer), ureq 3 + rustls (post-quantum key exchange),
  serde_json, image. No more Kotlin, Gradle or JVM at runtime.
- APK built without Gradle (cargo-ndk, d8, aapt2, apksigner), arm64-v8a + x86_64.
- MAL writes applied in order on a dedicated thread, posters loaded and decoded in the background with a cache.
- Tests: MAL API against a fake server (refresh, retries, 429/5xx, pagination…), deck picking,
  storage, v1 migration, list and stats formatting. `tools/fakemal.py` to test the app without an account.
- CI: tests, Linux archive, signed APK, GitHub release.

## v1.1.0

Big technical update: everything moves to the latest stable versions, and networking is more robust.

### Fixes
- **Unexpected logouts**: a network drop (or MAL being down) while renewing the token no longer logs you out. Only an explicit token rejection by MAL asks you to sign in again.
- **"Retry" after a startup failure**: reloads your MAL list first. Before, the deck could offer anime already in your list.
- **Stutter on left swipe**: the Not watched list is now written in the background, to a dedicated file and without synopses (much lighter). Automatic migration from the old storage.
- **List loading**: JSON parsing no longer happens on the UI thread.

### Improvements
- **Automatic retries**: on network errors, rate limiting (429) or MAL server errors (5xx), up to 3 attempts with increasing delays.
- **Format filter**: if you only check formats that have their own MAL ranking (TV, movie, OVA, special, but not all of them), the deck picks directly from those rankings (sorted by score) instead of throwing away most results. No more "No anime found" in movies-only mode.
- **Much smaller APK** (~2 MB) thanks to R8.
- Cancellable network requests: changing filters immediately stops the current loading.

### Technical
- Gradle 9.9.4, AGP 9.5.3 (built-in Kotlin), Kotlin 2.5.0, JDK 25, compileSdk 37.2 / targetSdk 37 (Android 17).
- Compose BOM 2026.12.00, OkHttp 5.5.1 (+ coroutines), Coil 3.7.0, coroutines 1.11.0, up-to-date AndroidX.
- Version catalog (`gradle/libs.versions.toml`), Gradle configuration cache.
- Unit tests (MAL API against a fake server, deck picking, local storage), run by the CI.
- CI: up-to-date GitHub actions (Node 24), JDK 25.

## v1.0.3

### Fixes
- **Updates impossible ("App not installed")**: the APK is now signed with a fixed key. Before, every build had a different signature and Android refused the update.

> ⚠️ To move to this version, **uninstall the old one one last time**. Later versions will install over it without any problem.

## v1.0.2

### Fixes
- **App icon**: adaptive icon (Android 8+), the logo now fills the whole circle instead of being shrunk inside a white circle.

## v1.0.1

### Fixes
- **Lists → "Not watched (remove from MAL)"**: the anime is now added to the local Not watched list, so it no longer comes back in the deck.
- **Moving a Not watched entry to a MAL status**: the entry is only removed from Not watched once the MAL write succeeds (no more loss if the call fails).
- **Undo (↶) then MAL failure**: no more duplicate card in the deck.
- **Unexpected session expiry**: token renewal is synchronized, two simultaneous requests no longer log each other out.
- **Logout**: the deck loading indicator is properly reset.
- **Swipe**: the card size is re-read on every gesture (correct thresholds after a rotation).

### Security
- `allowBackup` disabled: MAL tokens no longer end up in the Google backup.

## v1.0.0
- First release.
