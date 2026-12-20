//! BakaSwipe core, without UI: models, MyAnimeList client (API v2), deck picking,
//! configuration and local storage. Everything is blocking: call it from worker threads.

pub mod config;
pub mod deck;
pub mod legacy;
pub mod mal;
pub mod model;
pub mod rng;
pub mod skipped;
