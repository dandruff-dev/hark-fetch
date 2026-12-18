//! Search, stream and download from more than one music catalog through one [`Provider`] trait.

pub mod fetch;
pub mod matching;
pub mod providers;
pub mod tagger;
pub mod track;

pub use matching::{
    fold_diacritics, normalize, score_candidate, select_best_match, token_similarity,
};
pub use providers::{JioSaavn, Provider, YouTubeMusic};
pub use tagger::tag_m4a_file;
pub use track::{unescape_html, StreamInfo, Track};
