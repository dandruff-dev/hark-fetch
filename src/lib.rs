pub mod client;
pub mod innertube;
pub mod matching;
pub mod models;
pub mod tagger;

pub use client::YouTubeMusicClient;
pub use matching::{
    fold_diacritics, normalize, score_candidate, select_best_match, token_similarity,
};
pub use models::{unescape_html, StreamInfo, YouTubeSong};
pub use tagger::tag_m4a_file;
