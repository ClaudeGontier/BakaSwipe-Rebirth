# BakaSwipe

Tinder-like pour ta liste MyAnimeList, sur **Android** et **Linux** (Wayland natif).

| Geste | Clavier (PC) | Action MAL |
|---|---|---|
| → droite | → | Completed + note (1–10 ou sans note) |
| ← gauche | ← | Pas vu : aucun statut sur MAL, gardé en local pour ne plus le revoir |
| ↑ haut | ↑ | Choix Watching / Plan to Watch / On-Hold / Dropped |
| tap carte | clic | Déplie le synopsis |
| ↶ Annuler | Ctrl+Z | Annule le dernier swipe |

Onglets : **Swipe**, **Listes** (un onglet par statut + Pas vu, recherche, tri, édition), **Stats**, **Réglages**
(mode de tirage, années, formats, titres anglais, NSFW).

## Installation

- **Android 8+** : `BakaSwipe-vX.Y.Z.apk` dans les [releases](https://github.com/ClaudeGontier/BakaSwipe-Rebirth/releases).
  La v2 se met à jour par-dessus la v1 (même signature) et reprend connexion, filtres et « Pas vu ».
- **Arch Linux (AUR)** : paquet `bakaswipe-bin` (`yay -S bakaswipe-bin`), binaire de l'archive de la release.
- **Autres distributions** : archive `bakaswipe-X.Y.Z-x86_64-linux.tar.gz`, puis `./install.sh`
  (`PREFIX=~/.local ./install.sh` sans sudo). Le `.desktop` enregistre `bakaswipe://` pour le retour de connexion.

Linux : Wayland uniquement (pas de X11/XWayland), OpenGL ES 2 / EGL.

## Client ID MAL
1. https://myanimelist.net/apiconfig → **Create ID**
2. App Type : **Android** (pas de secret ; marche aussi pour la version Linux)
3. App Redirect URL : `bakaswipe://oauth`
4. Copie le **Client ID**

Tu le tapes au premier lancement, ou tu l'intègres au build avec la variable `MAL_CLIENT_ID`.

## Build

Rust stable (≥ 1.100).

```sh
cargo test --workspace                 # tests (cœur + mise en forme)
cargo run -p bakaswipe                 # app Linux (dépendances : fontconfig, libxkbcommon, wayland, EGL)
cargo build --release -p bakaswipe     # -> target/release/bakaswipe
```

**APK** (sans Gradle) : JDK, Android SDK (plateforme 37, build-tools, NDK), `cargo install cargo-ndk`,
`rustup target add aarch64-linux-android x86_64-linux-android`, puis :
```sh
ANDROID_HOME=~/Android/Sdk android/build-apk.sh   # -> dist/BakaSwipe-vX.Y.Z.apk
```
Sans `SIGNING_KEYSTORE`, l'APK est signé avec la clé debug : installable, mais pas de mise à jour par-dessus une version CI.

**Tester sans compte MAL** : `tools/fakemal.py` simule l'API (catalogue, liste, OAuth) :
```sh
python3 tools/fakemal.py &
BAKASWIPE_API_BASE=http://127.0.0.1:8765/v2 BAKASWIPE_OAUTH_BASE=http://127.0.0.1:8765/v1/oauth2 cargo run -p bakaswipe
```
(Android : mêmes variables au build de l'APK + `adb reverse tcp:8765 tcp:8765`.)

**CI** (GitHub Actions) : chaque push lance les tests et produit l'APK et l'archive Linux en artifacts.
Un push sur `main` avec une version (`Cargo.toml`) pas encore taguée crée la release `vX.Y.Z` : APK, archive Linux,
et la section correspondante de `CHANGELOG.md` en description.
Aussi possible : pousser un tag `vX.Y.Z`, ou lancer le workflow à la main avec `release=vX.Y.Z`.
Ensuite `aur.yml` remplit `packaging/aur/PKGBUILD` (version + sha256 de l'archive) et pousse `bakaswipe-bin` sur l'AUR ;
lançable à la main avec `tag=vX.Y.Z` pour republier une release.
Secrets : `SIGNING_KEYSTORE_B64`, `SIGNING_STORE_PASSWORD`, `SIGNING_KEY_ALIAS`, `AUR_SSH_KEY` (clé SSH privée
du compte AUR ; sans elle rien n'est poussé), et optionnellement `MAL_CLIENT_ID`.

## Tirage semi-aléatoire
- **Populaires** : top ~500 en popularité (ou top 25 de la saison si filtre d'années)
- **Mix** : top ~3000 (ou top 80 de la saison)
- **Full random** : jusqu'à ~14000 / toute la saison
- Seulement certains formats classés (TV, film, OVA, spécial) : pioche dans leurs classements
- Filtre d'années : tire une saison au hasard dans l'intervalle
- Les animes déjà dans ta liste MAL ou marqués « Pas vu » sont exclus

## Stack
Rust, [Slint](https://slint.dev) (UI, rendu OpenGL femtovg), ureq + rustls (HTTP), serde_json, image.
- `crates/core` : API MAL (OAuth PKCE, réessais, refresh), tirage du deck, config, « Pas vu », migration v1.
- `crates/app` : UI Slint (`ui/`), contrôleur, chargement des affiches, binaire Linux.
- `crates/android` : point d'entrée NativeActivity, `android/` : manifeste, ressources, script d'APK.

## Licence
Copyright (C) 2026 ClaudeGontier

Ce programme est un logiciel libre : tu peux le redistribuer et/ou le modifier selon les termes de la
[GNU General Public License version 3](LICENSE) (GPL-3.0-only) telle que publiée par la Free Software Foundation.
Il est distribué SANS AUCUNE GARANTIE.

### Icône
L'icône n'est pas couverte par la GPL :
- **Image de fond** : par [@picociko_cr](https://x.com/picociko_cr), placée par son auteur dans le domaine public.
- **Logo au premier plan** : logo officiel MyAnimeList, propriété de MyAnimeList (à remplacer avant toute diffusion publique).

Les icônes d'interface (`crates/app/ui/icons`) viennent de Material Icons (Apache 2.0).
