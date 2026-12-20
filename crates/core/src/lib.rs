//! Cœur de BakaSwipe, sans UI : modèles, client MyAnimeList (API v2), tirage du deck,
//! configuration et stockage local. Tout est bloquant : à appeler depuis des threads de travail.

pub mod config;
pub mod deck;
pub mod legacy;
pub mod mal;
pub mod model;
pub mod rng;
pub mod skipped;
