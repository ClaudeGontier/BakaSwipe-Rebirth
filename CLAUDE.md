# BakaSwipe — project context

Personal app (Tinder-like) to fill your MyAnimeList list by swiping, Android + Linux.
Started in a claude.ai conversation (v1 Kotlin), rewritten in Rust + Slint in v2.0.0.
The user speaks French, direct and concise style: **reply to them in French**, no fluff.

## Language
- **Everything public is in English**: app UI, README, CHANGELOG, AUR package, code comments, identifiers,
  test names, CI messages, commit messages. Only the chat with the user is in French.
- The left-swipe list is called **"Not watched"** (French v1: « Pas vu »). MAL statuses and score labels use MAL's
  English names (Completed…, Masterpiece / Great / Very Good / Good / Fine / Average / Bad / Very Bad / Horrible / Appalling).
- No notes addressed to the user in public files (README, etc.).

## Original request (specs)
- Name: **BakaSwipe**, connects to the MyAnimeList API (v2, OAuth2).
- Shows anime **semi-randomly**, one card at a time.
- **Swipe right** → Completed + score entry.
- **Swipe left** → "Not watched" = no status on MAL.
- **Swipe up** → picker between Watching / On-Hold / Dropped / Plan to Watch.
- Menus to browse what's watched, not watched, scores, etc.
- Filters: avoid "full random", and filter before/after a year.
- Provided logo = app icon (contains the official MAL logo). User decision (2026-12-20): kept for public distribution too (AUR) — every user creates their own MAL Client ID, so there's no shared key to revoke; only replace it if MAL asks.
- License: **GPLv3 only** (GPL-3.0-only, `LICENSE` at the root). Icon outside the GPL: background by @picociko_cr (public domain), MAL logo in front (MAL property).
- v2 (Dec 2026): **Linux** port requested, **native Wayland mandatory (no XWayland)**, distribution target **AUR**.
  "Keep it simple" philosophy, few dependencies. Choice: Rust + Slint (Compose Desktop, GTK, Makepad ruled out).

## What's implemented
- Animated swipe + ✕ / ↑ / ✓ buttons, ↶ button to undo the last swipe. Card shows title + pills + genres only; tap = synopsis + studio. PC keyboard: ← → ↑, Ctrl+Z, Esc.
- Completed: score 1–10 (or no score), `num_watched_episodes` = episode count if known.
- "Not watched": MAL has no such status → stored **locally** (`skipped.json`, array of MAL nodes without synopsis, written on a dedicated thread). No DELETE on swipe; from the Lists, "Not watched (remove from MAL)" does a DELETE (404 ignored) and adds to Not watched.
- Tabs: Swipe / Lists (one tab per status + Not watched, search, sort recent/score/title/year, edit status+score or remove) / Stats / Settings (mode, years, formats, English titles, NSFW, sign out, clear Not watched).
- Anime already in the MAL list or in Not watched are excluded from the deck.

## Semi-random picking (`crates/core/src/deck.rs`, pure logic)
- No year filter: `/anime/ranking?ranking_type=bypopularity`, random offset within the top 500 / 3000 / 14000 depending on the mode.
- If only some ranked formats are checked (strict subset of tv/ova/movie/special): ranking of one of those formats. End of ranking learned on the fly (`caps`).
- With a year filter: random season, `/anime/season/{y}/{s}?sort=anime_num_list_users`, limit 25 / 80 / 400, then client-side year filter.
- Filling: up to 10 batches, at most 5 anime per batch, target 12 cards, refill below 6.

## Architecture (Cargo workspace)
- `crates/core` (lib `bakaswipe_core`, no UI): `mal.rs` (ureq 3 + rustls/aws-lc, OAuth PKCE **plain** — MAL's only mode, refresh on 401 serialized by a Mutex, refresh rejected with 4xx → `MalError::AuthExpired` = only cause of logout, backoff retries on network/429/5xx except token POST; list updates = **PUT** + form body like MAL's docs (PATCH works too; note: right after a write, the MAL **website** can keep showing an old/default state such as "Watching 11/11, no score" while the API already returns the right one — check with `BAKASWIPE_DEBUG=1` or `GET /anime/{id}?fields=my_list_status` before suspecting the app), and the stored status/score in the response is checked → `MalError::NotApplied`), `deck.rs`, `config.rs` (`config.json` 0600, atomic write, `ConfigStore` = `TokenStore`), `skipped.rs`, `legacy.rs` (reads v1 SharedPreferences), `model.rs`, `rng.rs` (`/dev/urandom`). No serde derive, no async.
- `crates/app` (package `bakaswipe`, lib `bakaswipe_app` + Linux bin `bakaswipe`):
  - `ui/*.slint`: theme, custom widgets (no styled std-widgets except ScrollView/ListView), cards, screens, dialogs. Shared state = global `AppState` (`ui/state.slint`).
  - `src/app.rs`: controller on the UI thread (`thread_local` APP), network on threads (`bg`), results via `slint::invoke_from_event_loop`; MAL writes on a single thread (ordering guaranteed); `session`/`fill_gen` counters to ignore stale responses. New card instance = new `top-cards` model.
  - `src/images.rs`: 4 threads download/decode posters (LIFO), LRU cache on the UI thread (thumbnails / cards).
  - `src/view.rs`: pure formatting (cards, rows, sorting, stats, filters), tested.
  - `src/main.rs`: Linux. XDG (`~/.config/bakaswipe/config.json`, `~/.local/share/bakaswipe/skipped.json`), single instance via socket `$XDG_RUNTIME_DIR/bakaswipe.sock` (2nd instance launched by `bakaswipe://oauth?...` forwards the URL), `xdg-open`.
  - `Platform` trait (lib.rs): paths, open_url, `take_redirect` (polled every 250 ms), v1 migration, `minimize` (Android Back).
- `crates/android` (cdylib `libbakaswipe.so`): `android_main`, JNI (jni 0.22) for `ACTION_VIEW` and `moveTaskToBack`, data in `filesDir` (= v1 location), `shared_prefs/bakaswipe.xml` migration. The process exits when the Slint loop ends (Slint can't be re-initialized in the same process).
- `android/`: `AndroidManifest.xml` (NativeActivity + `.MainActivity` alias to keep the v1 component — `lib_name` must also be on the alias), `OAuthRedirectActivity.java` (writes the URL to `filesDir/oauth_redirect`, since NativeActivity has no `onNewIntent`), `res/` (v1 icons), `build-apk.sh`.
- Package `com.bakaswipe.app`, versionCode = major*10000+minor*100+patch (v1 stopped at 5). Client ID: entered at login or `MAL_CLIENT_ID` at build time (`option_env!`).
- Non-Latin symbols: use SVGs (`ui/icons`, Material, Apache 2.0) — Android fonts lack ✕ ↶ ↻ ▶ ⏸.

## Build / tests
- Rust stable ≥ 1.100, Slint 1.19.1 (features `compat-1-2`, Linux: `backend-winit-wayland` + `renderer-femtovg` only; Android: `backend-android-activity-06`). Release profile: opt-level "s", fat LTO, strip, panic=abort.
- `cargo test --workspace` (core: fake TCP server in `tests/mal_api.rs`). `cargo fmt` (rustfmt.toml max_width 120), clean `cargo clippy`.
- APK: `android/build-apk.sh` (cargo-ndk 4.1.2, NDK 30, platform android-37.2, build-tools 37, JDK 25; `ANDROID_JAR` forced because Slint's build script doesn't recognize `android-37.x`). Signing via `SIGNING_*`, otherwise debug key.
- Testing without an account: `tools/fakemal.py` + `BAKASWIPE_API_BASE` / `BAKASWIPE_OAUTH_BASE` (runtime, or baked in at build time for Android). Emulator: targetSdk 37 blocks the local network (10.0.2.2) → `adb reverse tcp:8765 tcp:8765` and 127.0.0.1.
- Headless Linux screenshots: sway (`WLR_BACKENDS=headless`, `WLR_RENDERER=pixman`) + grim; short `XDG_RUNTIME_DIR` (Unix socket path length limit).
- CI `.github/workflows/build.yml`: jobs meta / linux (tests, archive) / android (signed APK) / release (if tag: APK + archive, notes = CHANGELOG section) / aur (calls `aur.yml`). Release refused without a keystore.
- Release: `## vX.Y.Z` section in `CHANGELOG.md`, bump `version` in `Cargo.toml` (workspace), push to `main`.
- AUR: **only `bakaswipe-bin`** (user's choice, no source package). `packaging/aur/PKGBUILD` = template (`source_x86_64` = release archive), `srcinfo.sh` (output identical to `makepkg --printsrcinfo`, verified). `.github/workflows/aur.yml` (workflow_call + `tag` dispatch) fills in pkgver/sha256 and pushes to `ssh://aur@aur.archlinux.org/bakaswipe-bin.git` with the `AUR_SSH_KEY` secret (pinned AUR host key); without the secret: artifact only. On the AUR since 2026-12-20 (v2.0.0).

## Not done yet
- No offline cache. No UI tests.
- Possible: episode entry for Watching, manual anime search, genre filter, monochrome icon, optional French translation (Slint `@tr`).
