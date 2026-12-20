//! Semi-random deck picking (pure logic, testable without network).

use crate::model::{Anime, DeckMode, Filters};
use crate::rng::Rng;
use std::collections::HashMap;

pub const PAGE: u32 = 50;
pub const SEASONS: [&str; 4] = ["winter", "spring", "summer", "fall"];
/// Formats that have their own MAL ranking (`ona` and `music` don't).
pub const RANKED_TYPES: [&str; 4] = ["movie", "ova", "special", "tv"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeckQuery {
    Ranking { kind: String, offset: u32, limit: u32 },
    Season { year: i32, season: &'static str, limit: u32 },
}

pub fn depth(mode: DeckMode) -> u32 {
    match mode {
        DeckMode::Popular => 500,
        DeckMode::Mix => 3000,
        DeckMode::Random => 14000,
    }
}

pub fn season_limit(mode: DeckMode) -> u32 {
    match mode {
        DeckMode::Popular => 25,
        DeckMode::Mix => 80,
        DeckMode::Random => 400,
    }
}

/// Picks the next request.
/// - Year filter: random season within the range, sorted by popularity.
/// - Otherwise, if only some "ranked" formats are checked (strict subset): ranking of one of
///   those formats (sorted by score), so as not to throw away 90% of the global ranking.
/// - Otherwise: popularity ranking.
///
/// `caps` = known end of ranking per type (offset beyond which MAL returns nothing).
pub fn plan(f: &Filters, rng: &mut Rng, caps: &HashMap<String, u32>) -> DeckQuery {
    if f.year_filter {
        let (lo, hi) = f.years();
        return DeckQuery::Season {
            year: rng.range(lo.into(), i64::from(hi) + 1) as i32,
            season: rng.pick(&SEASONS).unwrap(),
            limit: season_limit(f.mode),
        };
    }
    let types: Vec<&str> = f.media_types.iter().map(String::as_str).collect(); // BTreeSet => sorted
    let kind =
        if !types.is_empty() && types.iter().all(|t| RANKED_TYPES.contains(t)) && types.len() < RANKED_TYPES.len() {
            (*rng.pick(&types).unwrap()).to_owned()
        } else {
            "bypopularity".to_owned()
        };
    let d = depth(f.mode).min(caps.get(&kind).copied().unwrap_or(u32::MAX)).max(PAGE);
    let offset = rng.range(0, i64::from(d / PAGE)) as u32 * PAGE;
    DeckQuery::Ranking { kind, offset, limit: PAGE }
}

/// End of ranking detected: an incomplete page means there is nothing beyond it.
pub fn cap_after(offset: u32, limit: u32, received: usize) -> Option<u32> {
    let received = received as u32;
    (received < limit).then_some(offset + received)
}

/// Anime from the batch that may enter the deck (no duplicates, in batch order).
pub fn fresh(batch: Vec<Anime>, f: &Filters, excluded: impl Fn(u32) -> bool) -> Vec<Anime> {
    let (lo, hi) = f.years();
    let mut seen = std::collections::HashSet::new();
    batch
        .into_iter()
        .filter(|a| {
            seen.insert(a.id)
                && !excluded(a.id)
                && f.media_types.contains(a.type_key())
                && (!f.year_filter || a.year.is_some_and(|y| (lo..=hi).contains(&y)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn filters() -> Filters {
        Filters::with_year_max(2026)
    }

    fn types(t: &[&str]) -> BTreeSet<String> {
        t.iter().map(|s| s.to_string()).collect()
    }

    fn anime(id: u32, kind: &str, year: Option<i32>) -> Anime {
        Anime {
            id,
            title: format!("A{id}"),
            title_en: None,
            picture: None,
            year,
            season: None,
            mean: None,
            episodes: 12,
            media_type: Some(kind.into()),
            genres: vec![],
            synopsis: None,
            studios: vec![],
        }
    }

    fn ranking(q: DeckQuery) -> (String, u32) {
        match q {
            DeckQuery::Ranking { kind, offset, limit } => {
                assert_eq!(limit, PAGE);
                (kind, offset)
            }
            other => panic!("expected a ranking: {other:?}"),
        }
    }

    #[test]
    fn no_filter_popularity() {
        let f = Filters { mode: DeckMode::Popular, ..filters() };
        for seed in 0..200 {
            let (kind, off) = ranking(plan(&f, &mut Rng::seeded(seed), &HashMap::new()));
            assert_eq!(kind, "bypopularity");
            assert!(off < 500 && off % PAGE == 0);
        }
    }

    #[test]
    fn depth_by_mode() {
        let f = Filters { mode: DeckMode::Random, ..filters() };
        let mut rng = Rng::seeded(7);
        let offs: Vec<u32> = (0..500).map(|_| ranking(plan(&f, &mut rng, &HashMap::new())).1).collect();
        assert!(offs.iter().any(|o| *o > 3000));
        assert!(offs.iter().all(|o| *o < 14000));
    }

    #[test]
    fn ranked_formats() {
        let f = Filters { media_types: types(&["movie"]), ..filters() };
        assert_eq!(ranking(plan(&f, &mut Rng::seeded(1), &HashMap::new())).0, "movie");

        let f = Filters { media_types: types(&["movie", "ova"]), ..filters() };
        let mut rng = Rng::seeded(3);
        let kinds: BTreeSet<String> = (0..100).map(|_| ranking(plan(&f, &mut rng, &HashMap::new())).0).collect();
        assert_eq!(kinds, types(&["movie", "ova"]));

        for t in [&["ona"][..], &["movie", "ona"], &["tv", "ova", "movie", "special"]] {
            let f = Filters { media_types: types(t), ..filters() };
            assert_eq!(ranking(plan(&f, &mut Rng::seeded(0), &HashMap::new())).0, "bypopularity", "{t:?}");
        }
    }

    #[test]
    fn respects_ranking_end() {
        let f = Filters { mode: DeckMode::Random, media_types: types(&["special"]), ..filters() };
        let caps = HashMap::from([("special".to_string(), 1234)]);
        let mut rng = Rng::seeded(9);
        for _ in 0..200 {
            assert!(ranking(plan(&f, &mut rng, &caps)).1 < 1234);
        }
        let caps = HashMap::from([("special".to_string(), 0)]);
        assert_eq!(ranking(plan(&f, &mut rng, &caps)).1, 0);
    }

    #[test]
    fn ranking_end() {
        assert_eq!(cap_after(4000, PAGE, 50), None);
        assert_eq!(cap_after(4000, PAGE, 20), Some(4020));
        assert_eq!(cap_after(4000, PAGE, 0), Some(4000));
    }

    #[test]
    fn season_in_range() {
        // Reversed range: normalized
        let f = Filters { year_filter: true, year_min: 1998, year_max: 1995, ..filters() };
        let mut rng = Rng::seeded(11);
        for _ in 0..200 {
            match plan(&f, &mut rng, &HashMap::new()) {
                DeckQuery::Season { year, season, limit } => {
                    assert!((1995..=1998).contains(&year));
                    assert!(SEASONS.contains(&season));
                    assert_eq!(limit, 80);
                }
                q => panic!("{q:?}"),
            }
        }
    }

    #[test]
    fn batch_filtering() {
        let f = Filters {
            year_filter: true,
            year_min: 2000,
            year_max: 2010,
            media_types: types(&["tv", "movie"]),
            ..filters()
        };
        let batch = vec![
            anime(1, "tv", Some(2010)),
            anime(1, "tv", Some(2010)),  // duplicate
            anime(2, "ova", Some(2005)), // excluded format
            anime(3, "tv", Some(1999)),  // too old
            anime(4, "tv", None),        // unknown year
            anime(5, "movie", Some(2000)),
            anime(6, "tv", Some(2005)), // excluded
        ];
        let ids: Vec<u32> = fresh(batch, &f, |id| id == 6).iter().map(|a| a.id).collect();
        assert_eq!(ids, [1, 5]);
        let ids: Vec<u32> = fresh(vec![anime(4, "tv", None)], &filters(), |_| false).iter().map(|a| a.id).collect();
        assert_eq!(ids, [4]);
    }
}
