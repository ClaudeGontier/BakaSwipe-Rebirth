//! Configuration persistée : Client ID, tokens, PKCE en cours, filtres.
//! Fichier JSON écrit atomiquement (temp + rename) avec les droits 0600 (il contient les tokens).

use crate::mal::TokenStore;
use crate::model::{DeckMode, Filters};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub client_id: String,
    pub access_token: String,
    pub refresh_token: String,
    pub pkce_verifier: String,
    pub pkce_state: String,
    pub filters: Filters,
}

impl Config {
    pub fn new(year_max: i32) -> Config {
        Config {
            client_id: String::new(),
            access_token: String::new(),
            refresh_token: String::new(),
            pkce_verifier: String::new(),
            pkce_state: String::new(),
            filters: Filters::with_year_max(year_max),
        }
    }

    pub fn logged_in(&self) -> bool {
        !self.access_token.is_empty()
    }

    pub fn to_json(&self) -> Value {
        let f = &self.filters;
        json!({
            "client_id": self.client_id,
            "access_token": self.access_token,
            "refresh_token": self.refresh_token,
            "pkce_verifier": self.pkce_verifier,
            "pkce_state": self.pkce_state,
            "filters": {
                "mode": f.mode.key(),
                "year_filter": f.year_filter,
                "year_min": f.year_min,
                "year_max": f.year_max,
                "types": f.media_types.iter().collect::<Vec<_>>(),
                "nsfw": f.nsfw,
                "english": f.english_titles,
            }
        })
    }

    /// Lecture tolérante : champ absent ou invalide => valeur par défaut.
    pub fn from_json(v: &Value, year_max: i32) -> Config {
        let d = Config::new(year_max);
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
        let f = v.get("filters");
        let fb = |k: &str, def: bool| f.and_then(|f| f.get(k)).and_then(Value::as_bool).unwrap_or(def);
        let fi = |k: &str, def: i32| f.and_then(|f| f.get(k)).and_then(Value::as_i64).map(|n| n as i32).unwrap_or(def);
        let types: Option<_> = f
            .and_then(|f| f.get("types"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect::<std::collections::BTreeSet<_>>());
        Config {
            client_id: s("client_id"),
            access_token: s("access_token"),
            refresh_token: s("refresh_token"),
            pkce_verifier: s("pkce_verifier"),
            pkce_state: s("pkce_state"),
            filters: Filters {
                mode: f
                    .and_then(|f| f.get("mode"))
                    .and_then(Value::as_str)
                    .and_then(DeckMode::from_key)
                    .unwrap_or(d.filters.mode),
                year_filter: fb("year_filter", d.filters.year_filter),
                year_min: fi("year_min", d.filters.year_min),
                year_max: fi("year_max", d.filters.year_max),
                media_types: types.filter(|t| !t.is_empty()).unwrap_or(d.filters.media_types),
                nsfw: fb("nsfw", d.filters.nsfw),
                english_titles: fb("english", d.filters.english_titles),
            },
        }
    }
}

/// Écrit `bytes` dans `path` de façon atomique, droits 0600.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

/// Config partagée entre threads, sauvegardée à chaque modification.
pub struct ConfigStore {
    path: PathBuf,
    inner: Mutex<Config>,
}

impl ConfigStore {
    /// Charge le fichier s'il existe, sinon `fallback` (ex. migration depuis la v1), sinon défauts.
    pub fn open(path: PathBuf, year_max: i32, fallback: impl FnOnce() -> Option<Config>) -> ConfigStore {
        let loaded = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|v| Config::from_json(&v, year_max));

        match loaded {
            Some(c) => ConfigStore { path, inner: Mutex::new(c) },
            None => {
                let migrated = fallback();
                let store =
                    ConfigStore { path, inner: Mutex::new(migrated.clone().unwrap_or_else(|| Config::new(year_max))) };
                if migrated.is_some() {
                    store.save();
                }
                store
            }
        }
    }

    pub fn get(&self) -> Config {
        self.lock().clone()
    }

    /// Modifie puis sauvegarde.
    pub fn update<R>(&self, f: impl FnOnce(&mut Config) -> R) -> R {
        let (r, snapshot) = {
            let mut c = self.lock();
            let r = f(&mut c);
            (r, c.to_json())
        };
        self.write(&snapshot);
        r
    }

    fn save(&self) {
        let snapshot = self.lock().to_json();
        self.write(&snapshot);
    }

    fn write(&self, v: &Value) {
        if let Err(e) = write_atomic(&self.path, v.to_string().as_bytes()) {
            eprintln!("bakaswipe: écriture de {} impossible : {e}", self.path.display());
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Config> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl TokenStore for ConfigStore {
    fn tokens(&self) -> (String, String) {
        let c = self.lock();
        (c.access_token.clone(), c.refresh_token.clone())
    }

    fn save_tokens(&self, access: &str, refresh: &str) {
        self.update(|c| {
            c.access_token = access.to_owned();
            c.refresh_token = refresh.to_owned();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bakaswipe-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn aller_retour_json() {
        let mut c = Config::new(2026);
        c.client_id = "cid".into();
        c.access_token = "AT".into();
        c.filters.mode = DeckMode::Random;
        c.filters.year_filter = true;
        c.filters.year_min = 1990;
        c.filters.media_types = ["movie".to_string()].into();
        c.filters.english_titles = true;
        assert_eq!(Config::from_json(&c.to_json(), 2026), c);
    }

    #[test]
    fn lecture_tolerante() {
        let c = Config::from_json(&json!({"client_id": 3, "filters": {"mode": "NOPE", "types": []}}), 2030);
        assert_eq!(c, Config::new(2030));
    }

    #[test]
    fn store_persiste_en_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmpdir("cfg");
        let path = dir.join("sub/config.json");
        let s = ConfigStore::open(path.clone(), 2026, || None);
        assert!(!path.exists(), "rien d'écrit tant que rien ne change");
        s.save_tokens("A", "R");
        assert_eq!(s.tokens(), ("A".into(), "R".into()));
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let again = ConfigStore::open(path, 2026, || panic!("pas de migration si le fichier existe"));
        assert_eq!(again.get().access_token, "A");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn migration_ecrite_une_fois() {
        let dir = tmpdir("mig");
        let path = dir.join("config.json");
        let s = ConfigStore::open(path.clone(), 2026, || {
            let mut c = Config::new(2026);
            c.client_id = "old".into();
            Some(c)
        });
        assert_eq!(s.get().client_id, "old");
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
