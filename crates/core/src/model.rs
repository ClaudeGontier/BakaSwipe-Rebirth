//! Modèles. Les animes sont (dé)sérialisés au format « node » de l'API MAL, ce qui permet de
//! relire tel quel le `skipped.json` écrit par la v1 (Kotlin).

use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq)]
pub struct Anime {
    pub id: u32,
    pub title: String,
    pub title_en: Option<String>,
    pub picture: Option<String>,
    pub year: Option<i32>,
    pub season: Option<String>,
    pub mean: Option<f64>,
    pub episodes: u32,
    pub media_type: Option<String>,
    pub genres: Vec<String>,
    pub synopsis: Option<String>,
    pub studios: Vec<String>,
}

fn non_blank(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn names(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|g| non_blank(g.get("name"))).collect()).unwrap_or_default()
}

impl Anime {
    /// Lit un « node » MAL. `None` si l'id est absent.
    pub fn from_node(o: &Value) -> Option<Anime> {
        let id = u32::try_from(o.get("id")?.as_u64()?).ok()?;
        let pic = o.get("main_picture");
        let ss = o.get("start_season");
        Some(Anime {
            id,
            title: o.get("title").and_then(Value::as_str).unwrap_or_default().to_owned(),
            title_en: non_blank(o.get("alternative_titles").and_then(|t| t.get("en"))),
            picture: non_blank(pic.and_then(|p| p.get("large")))
                .or_else(|| non_blank(pic.and_then(|p| p.get("medium")))),
            year: ss.and_then(|s| s.get("year")).and_then(Value::as_i64).filter(|y| *y > 0).map(|y| y as i32),
            season: non_blank(ss.and_then(|s| s.get("season"))),
            mean: o.get("mean").and_then(Value::as_f64),
            episodes: o.get("num_episodes").and_then(Value::as_u64).unwrap_or(0) as u32,
            media_type: non_blank(o.get("media_type")),
            genres: names(o.get("genres")),
            synopsis: non_blank(o.get("synopsis")),
            studios: names(o.get("studios")),
        })
    }

    /// Sérialise au format « node » MAL (relu par [`Anime::from_node`]).
    pub fn to_node(&self, with_synopsis: bool) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("title".into(), json!(self.title));
        if let Some(en) = &self.title_en {
            m.insert("alternative_titles".into(), json!({ "en": en }));
        }
        if let Some(p) = &self.picture {
            m.insert("main_picture".into(), json!({ "large": p }));
        }
        if let Some(y) = self.year {
            m.insert("start_season".into(), json!({ "year": y, "season": self.season.clone().unwrap_or_default() }));
        }
        if let Some(mean) = self.mean {
            m.insert("mean".into(), json!(mean));
        }
        m.insert("num_episodes".into(), json!(self.episodes));
        if let Some(t) = &self.media_type {
            m.insert("media_type".into(), json!(t));
        }
        let named = |v: &[String]| Value::Array(v.iter().map(|n| json!({ "name": n })).collect());
        m.insert("genres".into(), named(&self.genres));
        if with_synopsis && let Some(s) = &self.synopsis {
            m.insert("synopsis".into(), json!(s));
        }
        m.insert("studios".into(), named(&self.studios));
        Value::Object(m)
    }

    pub fn display_title(&self, english: bool) -> &str {
        match &self.title_en {
            Some(en) if english => en,
            _ => &self.title,
        }
    }

    /// Titre secondaire à afficher sous le titre principal (l'autre langue), s'il diffère.
    pub fn alt_title(&self, english: bool) -> Option<&str> {
        let alt = if english { Some(self.title.as_str()) } else { self.title_en.as_deref() };
        alt.filter(|a| *a != self.display_title(english))
    }

    /// Clé de format normalisée pour les filtres (tv, movie, ova, ona, special, music).
    pub fn type_key(&self) -> &str {
        match self.media_type.as_deref() {
            Some("tv_special") => "special",
            Some("cm" | "pv") => "music",
            None | Some("" | "unknown") => "tv",
            Some(t) => t,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MalStatus {
    Completed,
    Watching,
    PlanToWatch,
    OnHold,
    Dropped,
}

impl MalStatus {
    pub const ALL: [MalStatus; 5] =
        [MalStatus::Completed, MalStatus::Watching, MalStatus::PlanToWatch, MalStatus::OnHold, MalStatus::Dropped];

    pub fn api(self) -> &'static str {
        match self {
            MalStatus::Completed => "completed",
            MalStatus::Watching => "watching",
            MalStatus::PlanToWatch => "plan_to_watch",
            MalStatus::OnHold => "on_hold",
            MalStatus::Dropped => "dropped",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MalStatus::Completed => "Completed",
            MalStatus::Watching => "Watching",
            MalStatus::PlanToWatch => "Plan to Watch",
            MalStatus::OnHold => "On-Hold",
            MalStatus::Dropped => "Dropped",
        }
    }

    pub fn from_api(s: &str) -> Option<MalStatus> {
        Self::ALL.into_iter().find(|m| m.api() == s)
    }
}

/// Entrée de liste. `status == None` => entrée locale « Pas vu » (rien sur MAL).
#[derive(Debug, Clone, PartialEq)]
pub struct ListEntry {
    pub anime: Anime,
    pub status: Option<MalStatus>,
    pub score: u8,
    pub watched: u32,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeckMode {
    Popular,
    #[default]
    Mix,
    Random,
}

impl DeckMode {
    pub const ALL: [DeckMode; 3] = [DeckMode::Popular, DeckMode::Mix, DeckMode::Random];

    pub fn key(self) -> &'static str {
        match self {
            DeckMode::Popular => "POPULAR",
            DeckMode::Mix => "MIX",
            DeckMode::Random => "RANDOM",
        }
    }

    pub fn from_key(s: &str) -> Option<DeckMode> {
        Self::ALL.into_iter().find(|m| m.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            DeckMode::Popular => "Populaires",
            DeckMode::Mix => "Mix",
            DeckMode::Random => "Full random",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            DeckMode::Popular => "Que des animes connus (top popularité).",
            DeckMode::Mix => "Populaires + moins connus, bon équilibre.",
            DeckMode::Random => "N'importe quoi du catalogue MAL, obscur inclus.",
        }
    }
}

pub const ALL_TYPES: [&str; 6] = ["tv", "movie", "ova", "ona", "special", "music"];

#[derive(Debug, Clone, PartialEq)]
pub struct Filters {
    pub mode: DeckMode,
    pub year_filter: bool,
    pub year_min: i32,
    pub year_max: i32,
    pub media_types: BTreeSet<String>,
    pub nsfw: bool,
    pub english_titles: bool,
}

impl Filters {
    pub fn with_year_max(year_max: i32) -> Filters {
        Filters {
            mode: DeckMode::Mix,
            year_filter: false,
            year_min: 2000,
            year_max,
            media_types: ["tv", "movie", "ova", "ona", "special"].into_iter().map(String::from).collect(),
            nsfw: false,
            english_titles: false,
        }
    }

    /// Intervalle d'années normalisé (min ≤ max).
    pub fn years(&self) -> (i32, i32) {
        (self.year_min.min(self.year_max), self.year_min.max(self.year_max))
    }
}

pub fn season_fr(s: Option<&str>) -> &'static str {
    match s {
        Some("winter") => "Hiver",
        Some("spring") => "Printemps",
        Some("summer") => "Été",
        Some("fall") => "Automne",
        _ => "",
    }
}

pub fn score_label(s: u8) -> &'static str {
    match s {
        10 => "Chef-d'œuvre",
        9 => "Excellent",
        8 => "Très bon",
        7 => "Bon",
        6 => "Correct",
        5 => "Moyen",
        4 => "Mauvais",
        3 => "Très mauvais",
        2 => "Horrible",
        1 => "Catastrophique",
        _ => "Sans note",
    }
}

/// Année courante (UTC), sans dépendance : suffisant pour borner les filtres.
pub fn current_year() -> i32 {
    let secs =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    year_from_unix(secs)
}

/// Algorithme « civil from days » (Howard Hinnant).
pub fn year_from_unix(secs: i64) -> i32 {
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node() -> Value {
        serde_json::from_str(
            r#"{"id":5114,"title":"Hagane no Renkinjutsushi: Fullmetal Alchemist",
             "alternative_titles":{"en":"Fullmetal Alchemist: Brotherhood","ja":"鋼の錬金術師"},
             "main_picture":{"medium":"https://cdn/m.jpg","large":"https://cdn/l.jpg"},
             "start_season":{"year":2009,"season":"spring"},"mean":9.1,
             "genres":[{"id":1,"name":"Action"},{"id":2,"name":"Adventure"}],
             "num_episodes":64,"media_type":"tv","synopsis":"Deux frères…",
             "studios":[{"id":4,"name":"Bones"}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn from_node_lit_tous_les_champs() {
        let a = Anime::from_node(&node()).unwrap();
        assert_eq!(a.id, 5114);
        assert_eq!(a.display_title(true), "Fullmetal Alchemist: Brotherhood");
        assert_eq!(a.display_title(false), "Hagane no Renkinjutsushi: Fullmetal Alchemist");
        assert_eq!(a.alt_title(false), Some("Fullmetal Alchemist: Brotherhood"));
        assert_eq!(a.picture.as_deref(), Some("https://cdn/l.jpg"));
        assert_eq!(a.year, Some(2009));
        assert_eq!(a.season.as_deref(), Some("spring"));
        assert_eq!(a.mean, Some(9.1));
        assert_eq!(a.episodes, 64);
        assert_eq!(a.genres, ["Action", "Adventure"]);
        assert_eq!(a.studios, ["Bones"]);
        assert_eq!(a.synopsis.as_deref(), Some("Deux frères…"));
    }

    #[test]
    fn from_node_champs_absents() {
        let a = Anime::from_node(&json!({"id":1,"title":"X","main_picture":{"medium":"m.jpg"}})).unwrap();
        assert_eq!(a.picture.as_deref(), Some("m.jpg"));
        assert_eq!(
            (a.year, a.mean, a.title_en.as_deref(), a.synopsis.as_deref(), a.episodes),
            (None, None, None, None, 0)
        );
        assert_eq!(a.display_title(true), "X");
        assert_eq!(a.alt_title(true), None);
        assert!(Anime::from_node(&json!({"title":"sans id"})).is_none());
    }

    #[test]
    fn aller_retour() {
        let a = Anime::from_node(&node()).unwrap();
        assert_eq!(Anime::from_node(&a.to_node(true)).unwrap(), a);
        let sans = a.to_node(false);
        assert!(sans.get("synopsis").is_none());
        assert_eq!(Anime::from_node(&sans).unwrap(), Anime { synopsis: None, ..a.clone() });
    }

    #[test]
    fn type_key_normalise() {
        let key = |t: &str| Anime::from_node(&json!({"id":1,"media_type":t})).unwrap().type_key().to_owned();
        for (t, k) in [
            ("tv", "tv"),
            ("", "tv"),
            ("unknown", "tv"),
            ("tv_special", "special"),
            ("cm", "music"),
            ("pv", "music"),
            ("movie", "movie"),
            ("ona", "ona"),
        ] {
            assert_eq!(key(t), k, "{t}");
        }
    }

    #[test]
    fn statuts_et_modes() {
        for s in MalStatus::ALL {
            assert_eq!(MalStatus::from_api(s.api()), Some(s));
        }
        for m in DeckMode::ALL {
            assert_eq!(DeckMode::from_key(m.key()), Some(m));
        }
        assert_eq!(MalStatus::from_api("nope"), None);
    }

    #[test]
    fn annee_depuis_timestamp() {
        assert_eq!(year_from_unix(0), 1970);
        assert_eq!(year_from_unix(1_798_761_599), 2026); // 2026-12-31T23:59:59Z
        assert_eq!(year_from_unix(1_798_761_600), 2027);
        assert_eq!(year_from_unix(951_782_400), 2000); // 2000-02-29
    }
}
