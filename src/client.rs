use reqwest::Client;
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

use crate::innertube::InnerTube;
use crate::matching::select_best_match;
use crate::models::{StreamInfo, YouTubeSong};
use crate::tagger::tag_m4a_file;

/// File name, without extension, that `download_song` writes for `song`.
fn file_stem(song: &YouTubeSong) -> String {
    let safe = |s: String| s.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
    format!(
        "{} - {}",
        safe(song.clean_title()),
        safe(song.clean_artist())
    )
}

/// The file `download_song` already wrote for `song` in `dir`, if any.
fn cached_path(song: &YouTubeSong, dir: &Path) -> Option<PathBuf> {
    let stem = file_stem(song);
    ["m4a", "webm"]
        .iter()
        .map(|ext| dir.join(format!("{stem}.{ext}")))
        .find(|path| path.is_file())
}

/// `path` as MPD names it: relative to the music directory.
fn mpd_uri<'a>(path: &'a Path, music_root: &Path) -> Option<&'a str> {
    path.strip_prefix(music_root).ok()?.to_str()
}

#[derive(Clone)]
pub struct YouTubeMusicClient {
    client: Client,
    innertube: InnerTube,
}

impl Default for YouTubeMusicClient {
    fn default() -> Self {
        Self::new()
    }
}

impl YouTubeMusicClient {
    pub fn new() -> Self {
        let client = Client::builder()
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36")
            .build()
            .unwrap_or_default();
        let innertube = InnerTube::new(client.clone());
        Self { client, innertube }
    }

    /// Searches YouTube Music catalog and returns up to `limit` candidates.
    pub async fn search(&self, query: &str, limit: usize) -> Result<Vec<YouTubeSong>, String> {
        self.innertube.search_songs(query, limit).await
    }

    /// Finds the best matching song in the catalog using candidate similarity scoring.
    pub async fn find_best_match(&self, title: &str, artist: &str) -> Result<YouTubeSong, String> {
        let query = format!("{} {}", title, artist);
        let candidates = self.search(&query, 10).await?;

        select_best_match(candidates, title, artist)
            .ok_or_else(|| format!("No matching track found for '{} - {}'", title, artist))
    }

    /// Fetches song information directly by YouTube video ID.
    pub async fn get_song_by_id(&self, video_id: &str) -> Result<YouTubeSong, String> {
        // Query search with exact video ID or title
        let results = self.search(video_id, 5).await?;
        if let Some(song) = results.into_iter().find(|s| s.id == video_id) {
            return Ok(song);
        }

        // Fallback default placeholder if search didn't index video ID directly
        Ok(YouTubeSong {
            id: video_id.to_string(),
            title: format!("YouTube Track ({})", video_id),
            artist: "YouTube Artist".to_string(),
            album: None,
            year: None,
            duration: None,
            thumbnail: Some(format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", video_id)),
        })
    }

    /// Resolves the direct audio stream URL with bitrate and container format.
    pub async fn get_stream_url(&self, song: &YouTubeSong) -> Result<StreamInfo, String> {
        self.innertube.get_stream_url(&song.id).await
    }

    /// Downloads and tags a song atomically into `download_dir`.
    pub async fn download_song(
        &self,
        song: &YouTubeSong,
        download_dir: &Path,
    ) -> Result<PathBuf, String> {
        let stream_info = self.get_stream_url(song).await?;

        tokio::fs::create_dir_all(download_dir).await.map_err(|e| {
            format!(
                "Failed to create download dir {}: {}",
                download_dir.display(),
                e
            )
        })?;

        let extension = if stream_info.format == "webm" {
            "webm"
        } else {
            "m4a"
        };
        let filename = format!("{}.{}", file_stem(song), extension);
        let part_filename = format!("{}.part", filename);

        let final_path = download_dir.join(&filename);
        let part_path = download_dir.join(&part_filename);

        // Determine total content length via quick Content-Range query (inspired by BloomeeTunes)
        let mut total_length: Option<u64> = None;
        let test_resp = self
            .client
            .get(&stream_info.url)
            .header("User-Agent", &stream_info.user_agent)
            .header("Range", "bytes=0-0")
            .send()
            .await;

        if let Ok(resp) = test_resp {
            if let Some(cr) = resp
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
            {
                if let Some((_, total_str)) = cr.split_once('/') {
                    total_length = total_str.trim().parse::<u64>().ok();
                }
            }
        }

        let mut file = tokio::fs::File::create(&part_path)
            .await
            .map_err(|e| format!("Failed to create temp file {}: {e}", part_path.display()))?;

        if let Some(total_bytes) = total_length {
            const CHUNK_SIZE: u64 = 512 * 1024; // Unmeasured. yt-dlp uses 10 MiB (CHUNK_SIZE in extractor/youtube/_video.py).
            let mut start: u64 = 0;
            while start < total_bytes {
                let end = (start + CHUNK_SIZE - 1).min(total_bytes - 1);
                let range_hdr = format!("bytes={}-{}", start, end);
                let resp = self
                    .client
                    .get(&stream_info.url)
                    .header("User-Agent", &stream_info.user_agent)
                    .header("Range", &range_hdr)
                    .send()
                    .await
                    .map_err(|e| format!("Download chunk request failed: {e}"))?;

                if !resp.status().is_success() && resp.status().as_u16() != 206 {
                    return Err(format!("Stream CDN returned HTTP {}", resp.status()));
                }

                let chunk_bytes = resp
                    .bytes()
                    .await
                    .map_err(|e| format!("Failed to read chunk bytes: {e}"))?;

                file.write_all(&chunk_bytes)
                    .await
                    .map_err(|e| format!("Failed to write chunk: {e}"))?;

                start = end + 1;
            }
        } else {
            // Fallback to streaming download if Content-Range is not available
            let resp = self
                .client
                .get(&stream_info.url)
                .header("User-Agent", &stream_info.user_agent)
                .send()
                .await
                .map_err(|e| format!("Failed to fetch stream: {e}"))?;

            if !resp.status().is_success() && resp.status().as_u16() != 206 {
                return Err(format!("Stream CDN returned HTTP {}", resp.status()));
            }

            let mut resp = resp;
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|e| format!("Download stream error: {e}"))?
            {
                file.write_all(&chunk)
                    .await
                    .map_err(|e| format!("Failed to write chunk: {e}"))?;
            }
        }

        file.flush()
            .await
            .map_err(|e| format!("Failed to flush temp file: {e}"))?;
        drop(file);

        // Fetch Cover Art (High-Res)
        let mut cover_bytes = None;
        if let Some(hq_cover_url) = song.high_res_cover_url() {
            if let Ok(resp) = self.client.get(&hq_cover_url).send().await {
                if resp.status().is_success() {
                    if let Ok(bytes) = resp.bytes().await {
                        cover_bytes = Some(bytes.to_vec());
                    }
                }
            }
        }

        // Apply metadata tags to .part file for m4a files
        if extension == "m4a" {
            tag_m4a_file(&part_path, song, cover_bytes.as_deref())
                .map_err(|e| format!("Tagging failed for {}: {e}", part_path.display()))?;
        }

        // Atomically rename .part to final destination
        tokio::fs::rename(&part_path, &final_path)
            .await
            .map_err(|e| {
                format!(
                    "Failed to rename {} to {}: {e}",
                    part_path.display(),
                    final_path.display()
                )
            })?;

        Ok(final_path)
    }

    /// Returns the file for the best match of `title` and `artist`, downloading it if missing.
    pub async fn ensure_song(
        &self,
        title: &str,
        artist: &str,
        download_dir: &Path,
    ) -> Result<PathBuf, String> {
        let song = self.find_best_match(title, artist).await?;
        self.ensure_downloaded(&song, download_dir).await
    }

    /// Returns the file for `video_id`, downloading it if missing.
    pub async fn ensure_song_by_id(
        &self,
        video_id: &str,
        download_dir: &Path,
    ) -> Result<PathBuf, String> {
        let song = self.get_song_by_id(video_id).await?;
        self.ensure_downloaded(&song, download_dir).await
    }

    async fn ensure_downloaded(
        &self,
        song: &YouTubeSong,
        download_dir: &Path,
    ) -> Result<PathBuf, String> {
        match cached_path(song, download_dir) {
            Some(path) => Ok(path),
            None => self.download_song(song, download_dir).await,
        }
    }

    /// Dispatches the track to the user's default player (MPD / mpc), falling back to xdg-open.
    pub async fn play_in_default_player(&self, path: &Path) -> Result<String, String> {
        // MPD names files relative to its music directory, assumed to be the XDG music directory.
        if let Some(uri) = mpd_uri(path, &Self::music_root()) {
            let _ = tokio::process::Command::new("mpc")
                .args(["update", "--wait", uri])
                .status()
                .await;

            let insert_ok = tokio::process::Command::new("mpc")
                .args(["insert", uri])
                .status()
                .await
                .map(|s| s.success())
                .unwrap_or(false);

            if insert_ok {
                let _ = tokio::process::Command::new("mpc")
                    .arg("next")
                    .status()
                    .await;
                return Ok(format!("Sent to default player (MPD): {}", uri));
            }
        }

        let opened = tokio::process::Command::new("xdg-open")
            .arg(path)
            .status()
            .await;
        match opened {
            Ok(status) if status.success() => {
                Ok(format!("Sent to default player: {}", path.display()))
            }
            _ => Err(format!(
                "no player started: install mpc (for MPD) or xdg-open (xdg-utils), or open {} yourself",
                path.display()
            )),
        }
    }

    /// The default download directory: `ShazamLive` inside the XDG music directory.
    pub fn get_music_dir() -> PathBuf {
        Self::music_root().join("ShazamLive")
    }

    fn music_root() -> PathBuf {
        dirs::audio_dir().unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
            PathBuf::from(home).join("Music")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_stem_replaces_path_and_reserved_characters() {
        let song = YouTubeSong::new("id", "A/B: C?", "D|E");
        assert_eq!(file_stem(&song), "A_B_ C_ - D_E");
    }

    #[test]
    fn mpd_uri_is_relative_to_the_music_directory() {
        let root = Path::new("/home/u/Music");
        assert_eq!(
            mpd_uri(Path::new("/home/u/Music/Other/a.m4a"), root),
            Some("Other/a.m4a")
        );
        assert_eq!(mpd_uri(Path::new("/srv/a.m4a"), root), None);
    }

    #[test]
    fn cache_hit_needs_the_exact_title_and_artist() {
        let dir = std::env::temp_dir().join(format!("ytmusic_cache_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Glovelove - Other Artist.m4a"), b"x").unwrap();
        let song = YouTubeSong::new("id", "Love", "Someone Else");
        assert_eq!(cached_path(&song, &dir), None);

        std::fs::write(dir.join("Love - Someone Else.webm"), b"x").unwrap();
        assert_eq!(
            cached_path(&song, &dir),
            Some(dir.join("Love - Someone Else.webm"))
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
