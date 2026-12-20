//! BakaSwipe: Slint UI + controller, shared between Linux (bin `bakaswipe`) and Android (crate `bakaswipe-android`).

slint::include_modules!();

mod app;
mod images;
pub mod view;

use std::path::PathBuf;

pub use app::run;

/// What differs between Linux and Android.
pub trait Platform {
    /// `config.json` (tokens, Client ID, filters).
    fn config_path(&self) -> PathBuf;
    /// `skipped.json` (Not watched entries, same format as v1).
    fn skipped_path(&self) -> PathBuf;
    /// Opens a URL in the browser.
    fn open_url(&self, url: &str) -> Result<(), String>;
    /// Received OAuth redirect (`bakaswipe://oauth?...`), polled regularly.
    fn take_redirect(&self) -> Option<String>;
    /// Old v1 SharedPreferences file (Android), for migration.
    fn legacy_prefs(&self) -> Option<String> {
        None
    }
    /// Keyboard shortcuts shown, resizable window…
    fn desktop(&self) -> bool;
    /// Back on the main screen (Android: app goes to the background, like Android 12+ does).
    fn minimize(&self) {}
}

/// MAL Client ID baked in at build time (`MAL_CLIENT_ID=... cargo build`), otherwise entered at login.
pub const BUILTIN_CLIENT_ID: &str = match option_env!("MAL_CLIENT_ID") {
    Some(id) => id,
    None => "",
};
