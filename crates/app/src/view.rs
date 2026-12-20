//! Mise en forme pure (modèle -> données d'affichage), testable sans fenêtre.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bakaswipe_core::model::{ALL_TYPES, Anime, DeckMode, Filters, ListEntry, MalStatus, score_label, season_fr};
use slint::{Image, ModelRc, SharedString, VecModel};

use crate::{BarData, CardData, EntryData, FiltersData, KV};

pub const SORTS: usize = 4; // Récent, Note, Titre, Année
/// Onglets des listes : les 5 statuts MAL puis « Pas vu ».
pub const SKIPPED_TAB: usize = MalStatus::ALL.len();

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

pub fn card(a: &Anime, en: bool, poster: Option<Image>) -> CardData {
    let title = a.display_title(en);
    let alt = a.alt_title(en).filter(|t| *t != title).unwrap_or_default();
    let mut pills: Vec<SharedString> = Vec::new();
    if let Some(y) = a.year {
        pills.push(format!("{} {y}", season_fr(a.season.as_deref())).trim().into());
    }
    if let Some(t) = a.media_type.as_deref().filter(|t| !t.is_empty()) {
        pills.push(t.to_uppercase().into());
    }
    if a.episodes > 0 {
        pills.push(format!("{} ép.", a.episodes).into());
    }
    CardData {
        id: a.id as i32,
        title: title.into(),
        alt_title: alt.into(),
        poster: poster.unwrap_or_default(),
        poster_url: a.picture.clone().unwrap_or_default().into(),
        mean: a.mean.map(|m| format!("{m:.2}")).unwrap_or_default().into(),
        pills: model(pills),
        genres: a.genres.iter().take(4).cloned().collect::<Vec<_>>().join(" · ").into(),
        synopsis: a.synopsis.clone().unwrap_or_default().into(),
        studios: a.studios.join(", ").into(),
    }
}

/// « 2009 · TV · 12/64 ép. »
pub fn entry_subtitle(e: &ListEntry) -> String {
    let a = &e.anime;
    let eps = match e.status {
        None if a.episodes > 0 => Some(format!("{} ép.", a.episodes)),
        None => None,
        Some(_) if a.episodes > 0 => Some(format!("{}/{} ép.", e.watched, a.episodes)),
        Some(_) if e.watched > 0 => Some(format!("{} ép.", e.watched)),
        Some(_) => None,
    };
    [a.year.map(|y| y.to_string()), a.media_type.as_deref().filter(|t| !t.is_empty()).map(str::to_uppercase), eps]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn entry(e: &ListEntry, en: bool, poster: Option<Image>) -> EntryData {
    EntryData {
        id: e.anime.id as i32,
        title: e.anime.display_title(en).into(),
        subtitle: entry_subtitle(e).into(),
        poster: poster.unwrap_or_default(),
        poster_url: e.anime.picture.clone().unwrap_or_default().into(),
        score: e.score.into(),
    }
}

/// Entrée locale « Pas vu » (pas de statut MAL).
pub fn skipped_entry(a: &Anime) -> ListEntry {
    ListEntry { anime: a.clone(), status: None, score: 0, watched: 0, updated_at: None }
}

/// Filtre (recherche) puis tri. `skipped_tab` : « Récent » = ordre d'ajout (déjà le plus récent d'abord).
pub fn select<'a>(
    list: impl Iterator<Item = &'a ListEntry>,
    query: &str,
    sort: usize,
    skipped_tab: bool,
    en: bool,
) -> Vec<&'a ListEntry> {
    let q = query.trim().to_lowercase();
    let mut v: Vec<&ListEntry> = list
        .filter(|e| {
            q.is_empty()
                || e.anime.title.to_lowercase().contains(&q)
                || e.anime.title_en.as_deref().is_some_and(|t| t.to_lowercase().contains(&q))
        })
        .collect();
    match sort {
        1 => v.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.anime.title.cmp(&b.anime.title))),
        2 => v.sort_by_cached_key(|e| e.anime.display_title(en).to_lowercase()),
        3 => v.sort_by_key(|e| std::cmp::Reverse(e.anime.year.unwrap_or(0))),
        _ if skipped_tab => {}
        _ => v.sort_by(|a, b| b.updated_at.cmp(&a.updated_at)),
    }
    v
}

pub struct Stats {
    pub count: String,
    pub mean: String,
    pub episodes: String,
    pub status: Vec<KV>,
    pub bars: Vec<BarData>,
    pub has_scores: bool,
    pub top_score: String,
    pub genres: Vec<KV>,
    pub decades: Vec<KV>,
}

fn kv(k: impl Into<SharedString>, v: impl ToString) -> KV {
    KV { key: k.into(), value: v.to_string().into() }
}

pub fn stats(lib: &[ListEntry], skipped: usize) -> Stats {
    let scored: Vec<u8> = lib.iter().map(|e| e.score).filter(|s| *s > 0).collect();
    let mean = if scored.is_empty() {
        "–".to_owned()
    } else {
        format!("{:.2}", scored.iter().map(|s| f64::from(*s)).sum::<f64>() / scored.len() as f64)
    };
    let episodes: u64 = lib.iter().map(|e| u64::from(e.watched)).sum();

    let mut status: Vec<KV> =
        MalStatus::ALL.iter().map(|s| kv(s.label(), lib.iter().filter(|e| e.status == Some(*s)).count())).collect();
    status.push(kv("Pas vu (local)", skipped));

    let mut dist = [0usize; 11];
    for s in &scored {
        dist[usize::from((*s).min(10))] += 1;
    }
    let max_bar = dist.iter().copied().max().unwrap_or(0).max(1);
    let bars = (1..=10)
        .rev()
        .map(|s| BarData { score: s as i32, count: dist[s] as i32, ratio: dist[s] as f32 / max_bar as f32 })
        .collect();
    // Note la plus donnée (la plus basse en cas d'égalité, comme maxBy sur 1..10)
    let top = (1..=10).fold(0, |best, s| if best == 0 || dist[s] > dist[best] { s } else { best });
    let top_score = format!("Note la plus donnée : {top} ({})", score_label(top as u8));

    let completed = || lib.iter().filter(|e| e.status == Some(MalStatus::Completed));
    let mut genres: HashMap<&str, usize> = HashMap::new();
    for g in completed().flat_map(|e| e.anime.genres.iter()) {
        *genres.entry(g).or_default() += 1;
    }
    let mut genres: Vec<(&str, usize)> = genres.into_iter().collect();
    genres.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let mut decades: BTreeMap<i32, usize> = BTreeMap::new();
    for y in completed().filter_map(|e| e.anime.year) {
        *decades.entry(y.div_euclid(10) * 10).or_default() += 1;
    }

    Stats {
        count: lib.len().to_string(),
        mean,
        episodes: episodes.to_string(),
        status,
        bars,
        has_scores: !scored.is_empty(),
        top_score,
        genres: genres.into_iter().take(8).map(|(g, n)| kv(g, n)).collect(),
        decades: decades.into_iter().map(|(d, n)| kv(format!("Années {d}"), n)).collect(),
    }
}

pub fn deck_subtitle(f: &Filters) -> String {
    let mut s = f.mode.label().to_owned();
    if f.year_filter {
        let (lo, hi) = f.years();
        s += &format!(" · {lo}–{hi}");
    }
    s
}

pub fn filters_data(f: &Filters) -> FiltersData {
    let has = |t: &str| f.media_types.contains(t);
    FiltersData {
        mode: DeckMode::ALL.iter().position(|m| *m == f.mode).unwrap_or(0) as i32,
        year_filter: f.year_filter,
        year_min: f.year_min,
        year_max: f.year_max,
        tv: has("tv"),
        movie: has("movie"),
        ova: has("ova"),
        ona: has("ona"),
        special: has("special"),
        music: has("music"),
        nsfw: f.nsfw,
        english: f.english_titles,
    }
}

pub fn filters_from(d: &FiltersData, base: &Filters) -> Filters {
    let flags = [d.tv, d.movie, d.ova, d.ona, d.special, d.music];
    let picked: BTreeSet<String> = ["tv", "movie", "ova", "ona", "special", "music"]
        .iter()
        .zip(flags)
        .filter(|(_, on)| *on)
        .map(|(t, _)| t.to_string())
        .collect();
    Filters {
        mode: DeckMode::ALL.get(d.mode as usize).copied().unwrap_or(base.mode),
        year_filter: d.year_filter,
        year_min: d.year_min.min(d.year_max),
        year_max: d.year_max.max(d.year_min),
        media_types: if picked.is_empty() { ALL_TYPES.iter().map(|t| t.to_string()).collect() } else { picked },
        nsfw: d.nsfw,
        english_titles: d.english,
    }
}

/// Coupe un message d'erreur trop long (corps HTTP…) pour un toast.
pub fn short(msg: &str) -> String {
    const MAX: usize = 180;
    if msg.chars().count() <= MAX { msg.to_owned() } else { msg.chars().take(MAX).collect::<String>() + "…" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    fn anime(id: u32, title: &str) -> Anime {
        Anime {
            id,
            title: title.into(),
            title_en: None,
            picture: Some(format!("https://cdn/{id}.jpg")),
            year: Some(2009),
            season: Some("spring".into()),
            mean: Some(9.1),
            episodes: 64,
            media_type: Some("tv".into()),
            genres: vec!["Action".into(), "Drama".into()],
            synopsis: Some("…".into()),
            studios: vec!["Bones".into()],
        }
    }

    fn entry_of(id: u32, title: &str, status: MalStatus, score: u8, updated: &str) -> ListEntry {
        ListEntry {
            anime: anime(id, title),
            status: Some(status),
            score,
            watched: 12,
            updated_at: Some(updated.into()),
        }
    }

    #[test]
    fn card_formatting() {
        let mut a = anime(1, "Hagane");
        a.title_en = Some("FMA".into());
        let c = card(&a, true, None);
        assert_eq!(c.title, "FMA");
        assert_eq!(c.alt_title, "Hagane");
        assert_eq!(c.mean, "9.10");
        let pills: Vec<SharedString> = c.pills.iter().collect();
        assert_eq!(pills, ["Printemps 2009", "TV", "64 ép."]);
        assert_eq!(c.genres, "Action · Drama");
        let c = card(&a, false, None);
        assert_eq!(c.alt_title, "FMA");
    }

    #[test]
    fn subtitles() {
        let e = entry_of(1, "A", MalStatus::Watching, 0, "");
        assert_eq!(entry_subtitle(&e), "2009 · TV · 12/64 ép.");
        assert_eq!(entry_subtitle(&skipped_entry(&e.anime)), "2009 · TV · 64 ép.");
    }

    #[test]
    fn select_sorts_and_filters() {
        let l = [
            entry_of(1, "Bleach", MalStatus::Completed, 7, "2024-01-01"),
            entry_of(2, "Akira", MalStatus::Completed, 9, "2023-01-01"),
            entry_of(3, "Cowboy", MalStatus::Completed, 9, "2025-01-01"),
        ];
        let ids = |v: Vec<&ListEntry>| v.iter().map(|e| e.anime.id).collect::<Vec<_>>();
        assert_eq!(ids(select(l.iter(), "", 0, false, false)), [3, 1, 2]);
        assert_eq!(ids(select(l.iter(), "", 1, false, false)), [2, 3, 1]);
        assert_eq!(ids(select(l.iter(), "", 2, false, false)), [2, 1, 3]);
        assert_eq!(ids(select(l.iter(), "", 0, true, false)), [1, 2, 3]);
        assert_eq!(ids(select(l.iter(), " BLE ", 0, false, false)), [1]);
    }

    #[test]
    fn stats_numbers() {
        let l = vec![
            entry_of(1, "A", MalStatus::Completed, 8, ""),
            entry_of(2, "B", MalStatus::Completed, 8, ""),
            entry_of(3, "C", MalStatus::Dropped, 5, ""),
            entry_of(4, "D", MalStatus::PlanToWatch, 0, ""),
        ];
        let s = stats(&l, 3);
        assert_eq!(s.count, "4");
        assert_eq!(s.mean, "7.00");
        assert_eq!(s.episodes, "48");
        assert_eq!(s.status.last().unwrap().value, "3");
        assert_eq!(s.bars[0].score, 10);
        assert_eq!(s.bars[2].count, 2);
        assert_eq!(s.bars[2].ratio, 1.0);
        assert!(s.top_score.starts_with("Note la plus donnée : 8"));
        assert_eq!(s.genres[0].value, "2");
        assert_eq!(s.decades[0].key, "Années 2000");
        assert_eq!(stats(&[], 0).mean, "–");
    }

    #[test]
    fn filters_roundtrip() {
        let mut f = Filters::with_year_max(2026);
        f.mode = DeckMode::Random;
        f.media_types = ["movie".to_string(), "ova".to_string()].into();
        let d = filters_data(&f);
        assert_eq!(d.mode, 2);
        assert!(d.movie && d.ova && !d.tv);
        assert_eq!(filters_from(&d, &f), f);
        let none = FiltersData { tv: false, movie: false, ova: false, ..d };
        assert_eq!(filters_from(&none, &f).media_types.len(), ALL_TYPES.len());
    }
}
