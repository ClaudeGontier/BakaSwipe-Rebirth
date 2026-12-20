# BakaSwipe — contexte projet

App Android perso (Tinder-like) pour remplir sa liste MyAnimeList en swipant.
Démarré dans une conversation claude.ai ; ce fichier reprend la demande initiale et les choix faits.
L'utilisateur parle français, style direct et concis : réponds en français, pas de blabla.

## Demande initiale (specs)
- Nom : **BakaSwipe**, APK Android, se connecte à l'API MyAnimeList (v2, OAuth2).
- Affiche des animes de manière **semi-aléatoire**, une carte à la fois.
- **Swipe droite** → Completed + saisie de la note.
- **Swipe gauche** → "Pas vu" = aucun statut sur MAL.
- **Swipe haut** → sélecteur entre Watching / On-Hold / Dropped / Plan to Watch.
- Menus pour consulter ce qui est vu, pas vu, les notes, etc.
- Filtres : pouvoir éviter le "full random", et filtrer avant/après une année.
- Logo fourni = icône de l'app (c'est l'icône officielle MAL : OK en perso, à remplacer avant toute diffusion publique, licence API MAL).
- Licence : **GPLv3 uniquement** (GPL-3.0-only, `LICENSE` à la racine). Icône hors GPL : fond par @picociko_cr (domaine public), logo MAL au premier plan (propriété MAL).

## Ce qui est implémenté
- Swipe avec animation + boutons ✕ / ↑ / ✓, bouton ↶ pour annuler le dernier swipe, tap carte = synopsis déplié.
- Completed : note 1–10 (ou sans note), `num_watched_episodes` = nb d'épisodes si connu.
- "Pas vu" : MAL n'a pas ce statut → stocké **en local** (`data/SkippedStore.kt` : fichier `filesDir/skipped.json`, sans synopsis, écrit en arrière-plan ; migré depuis l'ancienne clé SharedPreferences `skipped`) pour ne plus le reproposer. Pas de DELETE au swipe (les animes du deck ne sont pas dans la liste MAL) ; depuis les Listes, « Pas vu (retirer de MAL) » fait un DELETE (404 ignoré) et ajoute aux Pas vu.
- Onglets : Swipe / Listes (un onglet par statut + Pas vu, recherche, tri récent/note/titre/année, édition statut+note ou retrait) / Stats (moyenne, répartition des notes, épisodes, genres, décennies) / Réglages.
- Réglages : mode Populaires / Mix / Full random, filtre d'années (RangeSlider + raccourcis), formats (tv, movie, ova, ona, special, music), titres anglais, NSFW, déconnexion, vider les Pas vu.
- Animes déjà dans la liste MAL ou en Pas vu exclus du deck.

## Tirage semi-aléatoire (logique pure dans `data/Deck.kt`, appelée par AppViewModel.fetchBatch)
- Sans filtre d'années : `/anime/ranking?ranking_type=bypopularity`, offset aléatoire dans le top 500 / 3000 / 14000 selon le mode.
- Si seuls certains formats classés sont cochés (sous-ensemble strict de tv/ova/movie/special) : classement de l'un de ces formats (trié par note). Fin de classement apprise à la volée (`rankingCaps`).
- Avec filtre d'années : saison aléatoire dans l'intervalle, `/anime/season/{y}/{s}?sort=anime_num_list_users`, limit 25 / 80 / 400 selon le mode, puis filtre client sur `start_season.year`.

## Architecture
- Kotlin, Jetpack Compose Material 3, OkHttp 5 (+ okhttp-coroutines), Coil 3, org.json (pas de lib de sérialisation). Pas de navigation-compose : onglet via state.
- `data/MalApi.kt` : OAuth PKCE (**MAL ne supporte que `plain`**), endpoints en `suspend`, main-safe. Refresh sur 401 sérialisé par Mutex ; refresh refusé (4xx) → `AuthExpiredException` (seule cause de déconnexion), erreur réseau → IOException. Réessais avec backoff sur IOException/429/5xx (pas sur POST token). Tokens via l'interface `TokenStore` (Prefs en prod, mémoire en test).
- `data/Prefs.kt` : tokens, client ID, filtres.
- `ui/AppViewModel.kt` : état global, deck, écritures MAL sérialisées via Mutex.
- OAuth redirect : `bakaswipe://oauth` (intent-filter sur MainActivity, singleTask).
- Client ID : saisi au login, ou via `-PMAL_CLIENT_ID=` au build (BuildConfig). App type MAL = Android (pas de secret).

## Build
- Gradle 9.9.4, AGP 9.5.3 (Kotlin intégré : pas de plugin `org.jetbrains.kotlin.android`), Kotlin 2.5.0, JDK 25 (bytecode Java 25), compileSdk 37.2 (`release(37) { minorApiLevel = 2 }`, requis par Coil 3.7), targetSdk 37, minSdk 26.
- Versions dans `gradle/libs.versions.toml`. R8 + shrinkResources activés en release.
- Tests : `./gradlew testDebugUnitTest` (pas de tâche de tests unitaires release sous AGP 9). JUnit4, MockWebServer3, kotlinx-coroutines-test, org.json réel en test.
- CI : `.github/workflows/build.yml` → `./gradlew assembleRelease`, artifact `BakaSwipe-apk`. Release signé avec une clé fixe fournie par les secrets `SIGNING_KEYSTORE_B64` / `SIGNING_STORE_PASSWORD` / `SIGNING_KEY_ALIAS` (sinon fallback clé debug jetable → mises à jour impossibles).
- Build local possible dans la sandbox depuis déc. 2026 (Google Maven joignable) : JDK 25 Temurin + Android cmdline-tools à installer, `local.properties` avec `sdk.dir`.
- CI : JDK 25, tests avant build, `setup-gradle` avec `cache-provider: basic` (le défaut "enhanced" est propriétaire).
- Release : ajouter une section `## vX.Y.Z` dans `CHANGELOG.md`, bumper `versionCode`/`versionName`, puis push sur `main` (release auto si le tag `vX.Y.Z` n'existe pas), ou lancer le workflow avec `release=vX.Y.Z`, ou pousser le tag ; la section du changelog devient le corps de la release, l'APK `BakaSwipe-vX.Y.Z.apk` y est attaché directement. Release refusée sans keystore.

## Idées pas encore faites
- Pas de cache offline. Pas de tests UI / ViewModel (seulement data/).
- Dépréciations Compose restantes : `ScrollableTabRow` (ListScreen), `RangeSlider` sans state (SettingsScreen).
- Possibles : saisie d'épisodes pour Watching, recherche manuelle d'un anime, filtre par genre, icône monochrome (thème Android 13).
