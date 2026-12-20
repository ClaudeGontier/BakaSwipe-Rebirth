# Changelog

## v2.0.0

Réécriture complète en **Rust + Slint** : une seule base de code pour Android et, nouveau, **Linux** (Wayland natif).

### Nouveau
- **Version Linux** : Wayland natif (pas de XWayland), fenêtre redimensionnable avec contenu centré,
  raccourcis clavier (← → ↑ pour swiper, Ctrl+Z pour annuler, Échap pour fermer un dialogue).
  Paquet AUR `bakaswipe`, ou archive avec `install.sh`. La connexion MAL revient dans l'app via `bakaswipe://`
  (une seule instance : le lien est transmis à la fenêtre déjà ouverte).

### Mise à jour depuis la v1
- Même application Android (mise à jour par-dessus la v1, raccourci de l'écran d'accueil conservé).
- Reprend automatiquement la connexion MAL, le Client ID, les filtres et la liste « Pas vu ».

### Technique
- Rust (édition 2024), Slint 1.19 (rendu OpenGL femtovg), ureq 3 + rustls (échange de clés post-quantique),
  serde_json, image. Plus de Kotlin, de Gradle ni de JVM à l'exécution.
- APK construit sans Gradle (cargo-ndk, d8, aapt2, apksigner), arm64-v8a + x86_64.
- Écritures MAL dans l'ordre sur un thread dédié, affiches chargées et décodées en arrière-plan avec cache.
- Tests : API MAL contre un faux serveur (refresh, réessais, 429/5xx, pagination…), tirage du deck,
  stockage, migration v1, mise en forme des listes et stats. `tools/fakemal.py` pour tester l'app sans compte.
- CI : tests, archive Linux, APK signé, release avec PKGBUILD/SRCINFO pour l'AUR.

## v1.1.0

Grosse mise à jour technique : tout passe en dernière version stable, et la partie réseau est plus robuste.

### Corrections
- **Déconnexion intempestive** : une coupure réseau (ou MAL en panne) pendant le renouvellement du token ne déconnecte plus. Seul un refus explicite du token par MAL demande de se reconnecter.
- **« Réessayer » après un échec au démarrage** : recharge d'abord ta liste MAL. Avant, le deck pouvait proposer des animes déjà dans ta liste.
- **Saccades au swipe gauche** : la liste « Pas vu » est maintenant écrite en arrière-plan, dans un fichier dédié et sans les synopsis (beaucoup plus léger). Migration automatique depuis l'ancien stockage.
- **Chargement des listes** : le parsing JSON ne se fait plus sur le thread de l'interface.

### Améliorations
- **Réessais automatiques** : en cas d'erreur réseau, de limite de requêtes (429) ou d'erreur serveur MAL (5xx), jusqu'à 3 tentatives avec attente progressive.
- **Filtre de formats** : si tu ne coches que des formats qui ont leur propre classement MAL (TV, film, OVA, spécial, mais pas tous), le deck pioche directement dans ces classements (triés par note) au lieu de jeter la plupart des résultats. Fini les « Aucun anime trouvé » en mode films uniquement.
- **APK beaucoup plus léger** (~2 Mo) grâce à R8.
- Requêtes réseau annulables : changer de filtres coupe immédiatement le chargement en cours.

### Technique
- Gradle 9.9.4, AGP 9.5.3 (Kotlin intégré), Kotlin 2.5.0, JDK 25, compileSdk 37.2 / targetSdk 37 (Android 17).
- Compose BOM 2026.12.00, OkHttp 5.5.1 (+ coroutines), Coil 3.7.0, coroutines 1.11.0, AndroidX à jour.
- Catalogue de versions (`gradle/libs.versions.toml`), configuration cache Gradle.
- Tests unitaires (API MAL contre un faux serveur, tirage du deck, stockage local), lancés par la CI.
- CI : actions GitHub à jour (Node 24), JDK 25.

## v1.0.3

### Corrections
- **Mises à jour impossibles (« App not installed »)** : l'APK est maintenant signé avec une clé fixe. Avant, chaque build avait une signature différente et Android refusait la mise à jour.

> ⚠️ Pour passer à cette version, **désinstaller une dernière fois** l'ancienne. Les versions suivantes s'installeront par-dessus sans problème.

## v1.0.2

### Corrections
- **Icône de l'app** : icône adaptive (Android 8+), le logo remplit maintenant tout le cercle au lieu d'être réduit dans un rond blanc.

## v1.0.1

### Corrections
- **Listes → « Pas vu (retirer de MAL) »** : l'anime est maintenant ajouté aux « Pas vu » locaux, il ne revient plus dans le deck.
- **Passer un « Pas vu » à un statut MAL** : l'entrée n'est retirée des « Pas vu » qu'après la réussite de l'écriture MAL (plus de perte si l'appel échoue).
- **Annuler (↶) puis échec MAL** : plus de carte en double dans le deck.
- **Session expirée intempestive** : le renouvellement du token est synchronisé, deux requêtes simultanées ne se déconnectent plus mutuellement.
- **Déconnexion** : l'indicateur de chargement du deck est bien réinitialisé.
- **Swipe** : la taille de la carte est relue à chaque geste (seuils corrects après une rotation).

### Sécurité
- `allowBackup` désactivé : les tokens MAL ne partent plus dans la sauvegarde Google.

## v1.0.0
- Première version.
