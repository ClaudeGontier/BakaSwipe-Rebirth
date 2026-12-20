# BakaSwipe — contexte projet

App perso (Tinder-like) pour remplir sa liste MyAnimeList en swipant, Android + Linux.
Démarré dans une conversation claude.ai (v1 Kotlin), réécrite en Rust + Slint en v2.0.0.
L'utilisateur parle français, style direct et concis : réponds en français, pas de blabla.

## Demande initiale (specs)
- Nom : **BakaSwipe**, se connecte à l'API MyAnimeList (v2, OAuth2).
- Affiche des animes de manière **semi-aléatoire**, une carte à la fois.
- **Swipe droite** → Completed + saisie de la note.
- **Swipe gauche** → "Pas vu" = aucun statut sur MAL.
- **Swipe haut** → sélecteur entre Watching / On-Hold / Dropped / Plan to Watch.
- Menus pour consulter ce qui est vu, pas vu, les notes, etc.
- Filtres : pouvoir éviter le "full random", et filtrer avant/après une année.
- Logo fourni = icône de l'app (contient le logo officiel MAL). Décision de l'utilisateur (20/12/2026) : on le garde aussi en diffusion publique (AUR) — chaque utilisateur crée son propre Client ID MAL, donc pas de clé commune à révoquer ; on ne le changera que si MAL le réclame.
- Licence : **GPLv3 uniquement** (GPL-3.0-only, `LICENSE` à la racine). Icône hors GPL : fond par @picociko_cr (domaine public), logo MAL au premier plan (propriété MAL).
- v2 (déc. 2026) : portage **Linux** demandé, **Wayland natif obligatoire (pas de XWayland)**, cible de distribution **AUR**.
  Philosophie « keep it simple », peu de dépendances. Choix : Rust + Slint (Compose Desktop, GTK, Makepad écartés).

## Ce qui est implémenté
- Swipe avec animation + boutons ✕ / ↑ / ✓, bouton ↶ pour annuler le dernier swipe, tap carte = synopsis déplié. Clavier sur PC : ← → ↑, Ctrl+Z, Échap.
- Completed : note 1–10 (ou sans note), `num_watched_episodes` = nb d'épisodes si connu.
- "Pas vu" : MAL n'a pas ce statut → stocké **en local** (`skipped.json`, tableau de nodes MAL sans synopsis, écrit sur un thread dédié). Pas de DELETE au swipe ; depuis les Listes, « Pas vu (retirer de MAL) » fait un DELETE (404 ignoré) et ajoute aux Pas vu.
- Onglets : Swipe / Listes (un onglet par statut + Pas vu, recherche, tri récent/note/titre/année, édition statut+note ou retrait) / Stats / Réglages (mode, années, formats, titres anglais, NSFW, déconnexion, vider les Pas vu).
- Animes déjà dans la liste MAL ou en Pas vu exclus du deck.

## Tirage semi-aléatoire (`crates/core/src/deck.rs`, logique pure)
- Sans filtre d'années : `/anime/ranking?ranking_type=bypopularity`, offset aléatoire dans le top 500 / 3000 / 14000 selon le mode.
- Si seuls certains formats classés sont cochés (sous-ensemble strict de tv/ova/movie/special) : classement de l'un de ces formats. Fin de classement apprise à la volée (`caps`).
- Avec filtre d'années : saison aléatoire, `/anime/season/{y}/{s}?sort=anime_num_list_users`, limit 25 / 80 / 400, puis filtre client sur l'année.
- Remplissage : jusqu'à 10 lots, 5 animes max par lot, objectif 12 cartes, relance sous 6.

## Architecture (workspace Cargo)
- `crates/core` (lib `bakaswipe_core`, sans UI) : `mal.rs` (ureq 3 + rustls/aws-lc, OAuth PKCE **plain** — seul mode MAL, refresh sur 401 sérialisé par Mutex, refus du refresh 4xx → `MalError::AuthExpired` = seule cause de déconnexion, réessais backoff sur réseau/429/5xx sauf POST token), `deck.rs`, `config.rs` (`config.json` 0600, écriture atomique, `ConfigStore` = `TokenStore`), `skipped.rs`, `legacy.rs` (lecture des SharedPreferences v1), `model.rs`, `rng.rs` (`/dev/urandom`). Pas de serde derive, pas d'async.
- `crates/app` (package `bakaswipe`, lib `bakaswipe_app` + bin Linux `bakaswipe`) :
  - `ui/*.slint` : thème, widgets maison (pas de std-widgets stylés sauf ScrollView/ListView), cartes, écrans, dialogues. État partagé = global `AppState` (`ui/state.slint`).
  - `src/app.rs` : contrôleur sur le thread UI (`thread_local` APP), réseau dans des threads (`bg`), retour via `slint::invoke_from_event_loop` ; écritures MAL sur un thread unique (ordre garanti) ; compteurs `session`/`fill_gen` pour ignorer les réponses périmées. Nouvelle instance de carte = nouveau modèle `top-cards`.
  - `src/images.rs` : 4 threads téléchargent/décodent les affiches (LIFO), cache LRU sur le thread UI (vignettes / cartes).
  - `src/view.rs` : mise en forme pure (cartes, lignes, tri, stats, filtres), testée.
  - `src/main.rs` : Linux. XDG (`~/.config/bakaswipe/config.json`, `~/.local/share/bakaswipe/skipped.json`), instance unique via socket `$XDG_RUNTIME_DIR/bakaswipe.sock` (2ᵉ instance lancée par `bakaswipe://oauth?...` transmet l'URL), `xdg-open`.
  - Trait `Platform` (lib.rs) : chemins, open_url, `take_redirect` (sondé toutes les 250 ms), migration v1.
- `crates/android` (cdylib `libbakaswipe.so`) : `android_main`, JNI (jni 0.22) pour `ACTION_VIEW`, données dans `filesDir` (= emplacement v1), migration `shared_prefs/bakaswipe.xml`.
- `android/` : `AndroidManifest.xml` (NativeActivity + alias `.MainActivity` pour garder le composant v1 — le `lib_name` doit aussi être sur l'alias), `OAuthRedirectActivity.java` (écrit l'URL dans `filesDir/oauth_redirect`, NativeActivity n'ayant pas `onNewIntent`), `res/` (icônes v1), `build-apk.sh`.
- Package `com.bakaswipe.app`, versionCode = major*10000+minor*100+patch (v1 s'arrêtait à 5). Client ID : saisi au login ou `MAL_CLIENT_ID` au build (`option_env!`).
- Symboles hors Latin : utiliser des SVG (`ui/icons`, Material, Apache 2.0) — les polices Android n'ont pas ✕ ↶ ↻ ▶ ⏸.

## Build / tests
- Rust stable ≥ 1.100, Slint 1.19.1 (features `compat-1-2`, Linux : `backend-winit-wayland` + `renderer-femtovg` uniquement ; Android : `backend-android-activity-06`). Profil release : opt-level "s", LTO fat, strip, panic=abort.
- `cargo test --workspace` (core : faux serveur TCP dans `tests/mal_api.rs`). `cargo fmt` (rustfmt.toml max_width 120), `cargo clippy` propre.
- APK : `android/build-apk.sh` (cargo-ndk 4.1.2, NDK 30, plateforme android-37.2, build-tools 37, JDK 25 ; `ANDROID_JAR` forcé car le build script Slint ne reconnaît pas `android-37.x`). Signature via `SIGNING_*` sinon clé debug.
- Test sans compte : `tools/fakemal.py` + `BAKASWIPE_API_BASE` / `BAKASWIPE_OAUTH_BASE` (exécution, ou figés au build pour Android). Émulateur : targetSdk 37 bloque le réseau local (10.0.2.2) → `adb reverse tcp:8765 tcp:8765` et 127.0.0.1.
- Captures Linux headless : sway (`WLR_BACKENDS=headless`, `WLR_RENDERER=pixman`) + grim ; `XDG_RUNTIME_DIR` court (limite de longueur des sockets Unix).
- CI `.github/workflows/build.yml` : jobs meta / linux (tests, archive) / android (APK signé) / release (si tag : APK + archive, notes = section du CHANGELOG) / aur (appelle `aur.yml`). Release refusée sans keystore.
- Release : section `## vX.Y.Z` dans `CHANGELOG.md`, bumper `version` dans `Cargo.toml` (workspace), push sur `main`.
- AUR : **uniquement `bakaswipe-bin`** (choix de l'utilisateur, pas de paquet source). `packaging/aur/PKGBUILD` = modèle (`source_x86_64` = archive de la release), `srcinfo.sh` (sortie identique à `makepkg --printsrcinfo`, vérifié). `.github/workflows/aur.yml` (workflow_call + dispatch `tag`) remplit pkgver/sha256 et pousse sur `ssh://aur@aur.archlinux.org/bakaswipe-bin.git` avec le secret `AUR_SSH_KEY` (clé d'hôte AUR épinglée) ; sans secret : artifact seulement. Publié sur l'AUR depuis le 20/12/2026 (v2.0.0).

## Idées pas encore faites
- Pas de cache offline. Pas de tests UI.
- Possibles : saisie d'épisodes pour Watching, recherche manuelle d'un anime, filtre par genre, icône monochrome.
