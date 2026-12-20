//! BakaSwipe : UI Slint + contrôleur, partagés entre Linux (bin `bakaswipe`) et Android (crate `bakaswipe-android`).

slint::include_modules!();

mod app;
mod images;
pub mod view;

use std::path::PathBuf;

pub use app::run;

/// Ce qui diffère entre Linux et Android.
pub trait Platform {
    /// `config.json` (tokens, Client ID, filtres).
    fn config_path(&self) -> PathBuf;
    /// `skipped.json` (les « Pas vu », même format que la v1).
    fn skipped_path(&self) -> PathBuf;
    /// Ouvre une URL dans le navigateur.
    fn open_url(&self, url: &str) -> Result<(), String>;
    /// Redirection OAuth reçue (`bakaswipe://oauth?...`), interrogée régulièrement.
    fn take_redirect(&self) -> Option<String>;
    /// Ancien fichier SharedPreferences de la v1 (Android), pour la migration.
    fn legacy_prefs(&self) -> Option<String> {
        None
    }
    /// Raccourcis clavier affichés, fenêtre redimensionnable…
    fn desktop(&self) -> bool;
    /// Retour sur l'écran principal (Android : app en arrière-plan, comme le fait Android 12+).
    fn minimize(&self) {}
}

/// Client ID MAL intégré au build (`MAL_CLIENT_ID=... cargo build`), sinon saisi au login.
pub const BUILTIN_CLIENT_ID: &str = match option_env!("MAL_CLIENT_ID") {
    Some(id) => id,
    None => "",
};
