//! Liste locale « Pas vu » (MAL ne stocke pas ce statut), plus récent en premier.
//!
//! Même fichier et même format que la v1 (`skipped.json`, tableau de « nodes » MAL), sans synopsis.
//! Écritures sur un thread dédié, regroupées (seule la dernière version compte) et atomiques :
//! un swipe ne bloque jamais l'UI.

use crate::config::write_atomic;
use crate::model::Anime;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

enum Msg {
    Save(Vec<Anime>),
    Flush(mpsc::Sender<()>),
}

pub struct SkippedStore {
    path: PathBuf,
    tx: mpsc::Sender<Msg>,
}

impl SkippedStore {
    pub fn new(path: PathBuf) -> SkippedStore {
        let (tx, rx) = mpsc::channel::<Msg>();
        let p = path.clone();
        std::thread::Builder::new()
            .name("skipped-writer".into())
            .spawn(move || {
                while let Ok(msg) = rx.recv() {
                    let mut latest = None;
                    let mut acks = Vec::new();
                    let mut handle = |m| match m {
                        Msg::Save(l) => latest = Some(l),
                        Msg::Flush(ack) => acks.push(ack),
                    };
                    handle(msg);
                    while let Ok(m) = rx.try_recv() {
                        handle(m);
                    }
                    if let Some(list) = latest
                        && let Err(e) = write_file(&p, &list)
                    {
                        eprintln!("bakaswipe: écriture de {} impossible : {e}", p.display());
                    }
                    for a in acks {
                        let _ = a.send(());
                    }
                }
            })
            .expect("thread skipped-writer");
        SkippedStore { path, tx }
    }

    /// Bloquant. `legacy` : ancien JSON (SharedPreferences v1.0.x), utilisé si le fichier n'existe pas.
    pub fn load(&self, legacy: Option<&str>) -> Vec<Anime> {
        match std::fs::read_to_string(&self.path) {
            Ok(txt) => parse(&txt),
            Err(_) => match legacy {
                Some(l) => {
                    let list = parse(l);
                    let _ = write_file(&self.path, &list);
                    list
                }
                None => Vec::new(),
            },
        }
    }

    /// Asynchrone : retourne tout de suite.
    pub fn save(&self, list: Vec<Anime>) {
        let _ = self.tx.send(Msg::Save(list));
    }

    /// Attend que les écritures en attente soient sur le disque (fermeture de l'app, tests).
    pub fn flush(&self) {
        let (ack, done) = mpsc::channel();
        if self.tx.send(Msg::Flush(ack)).is_ok() {
            let _ = done.recv();
        }
    }
}

fn parse(txt: &str) -> Vec<Anime> {
    let mut seen = std::collections::HashSet::new();
    serde_json::from_str::<Value>(txt)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(Anime::from_node)
        .filter(|a| seen.insert(a.id))
        .collect()
}

fn write_file(path: &Path, list: &[Anime]) -> std::io::Result<()> {
    let arr = Value::Array(list.iter().map(|a| a.to_node(false)).collect());
    write_atomic(path, arr.to_string().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anime(id: u32) -> Anime {
        Anime {
            id,
            title: format!("A{id}"),
            title_en: Some(format!("En{id}")),
            picture: Some(format!("p{id}.jpg")),
            year: Some(2000 + id as i32),
            season: Some("fall".into()),
            mean: Some(7.5),
            episodes: id,
            media_type: Some("tv".into()),
            genres: vec!["Drama".into()],
            synopsis: Some(format!("long synopsis {id}")),
            studios: vec!["Studio".into()],
        }
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bakaswipe-skip-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn ecriture_asynchrone_puis_relecture() {
        let d = dir("rw");
        let path = d.join("skipped.json");
        let s = SkippedStore::new(path.clone());
        assert!(s.load(None).is_empty());
        s.save(vec![anime(1)]);
        s.save(vec![anime(2), anime(1)]);
        s.flush();
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("synopsis"), "le synopsis n'est pas stocké");
        let reread = SkippedStore::new(path).load(None);
        let expected: Vec<Anime> = [anime(2), anime(1)].into_iter().map(|a| Anime { synopsis: None, ..a }).collect();
        assert_eq!(reread, expected);
        assert!(!d.join("skipped.tmp").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn migration_et_doublons() {
        let d = dir("mig");
        let path = d.join("skipped.json");
        let legacy = Value::Array([anime(1), anime(2), anime(1)].iter().map(|a| a.to_node(true)).collect()).to_string();
        let ids: Vec<u32> = SkippedStore::new(path.clone()).load(Some(&legacy)).iter().map(|a| a.id).collect();
        assert_eq!(ids, [1, 2]);
        assert!(path.exists());
        // Le fichier prime ensuite
        assert_eq!(SkippedStore::new(path).load(Some("[]")).len(), 2);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn fichier_corrompu() {
        let d = dir("bad");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("skipped.json"), "{pas du json").unwrap();
        assert!(SkippedStore::new(d.join("skipped.json")).load(None).is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn format_v1_relu() {
        // Format écrit par la v1.1.0 (Kotlin, Anime.toJson(withSynopsis = false))
        let v1 = r#"[{"id":21,"title":"One Piece","alternative_titles":{"en":"One Piece"},"main_picture":{"large":"https://cdn.myanimelist.net/images/anime/6/73245l.jpg"},"start_season":{"year":1999,"season":"fall"},"mean":8.72,"num_episodes":0,"media_type":"tv","genres":[{"name":"Action"}],"studios":[{"name":"Toei Animation"}]}]"#;
        let l = parse(v1);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].title, "One Piece");
        assert_eq!(l[0].year, Some(1999));
        assert_eq!(l[0].studios, ["Toei Animation"]);
    }
}
