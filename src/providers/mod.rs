//! The catalogs `hark-fetch` can talk to. Each one turns a search into [`Track`]s and a track into a [`StreamInfo`];
//! everything after that (matching, download, tagging, playback) is shared and lives in [`crate::fetch`].

mod innertube;
mod jiosaavn;
mod youtube_music;

pub use jiosaavn::JioSaavn;
pub use youtube_music::YouTubeMusic;

use crate::track::{StreamInfo, Track};

pub(crate) const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

/// A music catalog.
#[allow(async_fn_in_trait)]
pub trait Provider {
    /// The command-line name: `jiosaavn` or `youtube-music`.
    fn name(&self) -> &'static str;

    /// The folder inside the XDG music directory that downloads go to when `--out` is not given.
    fn dir_name(&self) -> &'static str;

    /// The HTTP client, shared with the download so cookies and headers stay the same.
    fn http(&self) -> &reqwest::Client;

    /// Searches the catalog and returns up to `limit` candidates.
    async fn search(&self, query: &str, limit: usize) -> Result<Vec<Track>, String>;

    /// Looks a track up by the catalog's own ID. Catalogs without that lookup say so.
    async fn track_by_id(&self, _id: &str) -> Result<Track, String> {
        Err(format!("{} cannot look a track up by --id", self.name()))
    }

    /// Resolves the direct audio stream for `track`.
    async fn stream(&self, track: &Track) -> Result<StreamInfo, String>;

    /// The cover art URL at the largest size the catalog serves.
    fn cover_url(&self, track: &Track) -> Option<String>;
}
