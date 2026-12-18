//! What happens after a provider has found a track: pick the best match, download and tag it, hand it to a player.

use reqwest::{Client, RequestBuilder};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

use crate::matching::select_best_match;
use crate::providers::Provider;
use crate::tagger::tag_m4a_file;
use crate::track::{StreamInfo, Track};

/// Size of each `Range` request when a stream asks to be downloaded in pieces.
const CHUNK_SIZE: u64 = 512 * 1024; // Unmeasured. yt-dlp uses 10 MiB (CHUNK_SIZE in extractor/youtube/_video.py).

/// File name, without extension, that `download_song` writes for `track`.
fn file_stem(track: &Track) -> String {
    let safe = |s: String| s.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
    format!(
        "{} - {}",
        safe(track.clean_title()),
        safe(track.clean_artist())
    )
}

/// The file `download_song` already wrote for `track` in `dir`, if any.
fn cached_path(track: &Track, dir: &Path) -> Option<PathBuf> {
    let stem = file_stem(track);
    ["m4a", "webm"]
        .iter()
        .map(|ext| dir.join(format!("{stem}.{ext}")))
        .find(|path| path.is_file())
}

/// `path` as MPD names it: relative to the music directory.
fn mpd_uri<'a>(path: &'a Path, music_root: &Path) -> Option<&'a str> {
    path.strip_prefix(music_root).ok()?.to_str()
}

/// A GET for the stream carrying the headers its CDN expects.
fn stream_request(client: &Client, info: &StreamInfo) -> RequestBuilder {
    let mut req = client.get(&info.url);
    if let Some(ua) = &info.user_agent {
        req = req.header("User-Agent", ua);
    }
    if let Some(referer) = &info.referer {
        req = req.header("Referer", referer);
    }
    req
}

/// The XDG music directory, or `~/Music`.
pub fn music_root() -> PathBuf {
    dirs::audio_dir().unwrap_or_else(|| {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
        PathBuf::from(home).join("Music")
    })
}

/// Where `provider` downloads go when `--out` is not given.
pub fn default_dir<P: Provider>(provider: &P) -> PathBuf {
    music_root().join(provider.dir_name())
}

/// Finds the best matching track in the catalog using candidate similarity scoring.
pub async fn find_best_match<P: Provider>(
    provider: &P,
    title: &str,
    artist: &str,
) -> Result<Track, String> {
    let query = format!("{} {}", title, artist);
    let candidates = provider.search(&query, 10).await?;

    select_best_match(candidates, title, artist)
        .ok_or_else(|| format!("No matching track found for '{} - {}'", title, artist))
}

/// Downloads and tags a track atomically into `download_dir`.
pub async fn download_song<P: Provider>(
    provider: &P,
    track: &Track,
    download_dir: &Path,
) -> Result<PathBuf, String> {
    let stream_info = provider.stream(track).await?;
    let client = provider.http();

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
    let filename = format!("{}.{}", file_stem(track), extension);
    let part_filename = format!("{}.part", filename);

    let final_path = download_dir.join(&filename);
    let part_path = download_dir.join(&part_filename);

    // Determine total content length via quick Content-Range query (inspired by BloomeeTunes)
    let mut total_length: Option<u64> = None;
    if stream_info.ranged {
        let test_resp = stream_request(client, &stream_info)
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
    }

    let mut file = tokio::fs::File::create(&part_path)
        .await
        .map_err(|e| format!("Failed to create temp file {}: {e}", part_path.display()))?;

    if let Some(total_bytes) = total_length {
        let mut start: u64 = 0;
        while start < total_bytes {
            let end = (start + CHUNK_SIZE - 1).min(total_bytes - 1);
            let range_hdr = format!("bytes={}-{}", start, end);
            let resp = stream_request(client, &stream_info)
                .header("Range", &range_hdr)
                .send()
                .await
                .map_err(|e| format!("Download chunk request failed: {e}"))?;

            if !resp.status().is_success() {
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
        // One streamed request, written chunk by chunk to the .part file (no full buffer in RAM)
        let mut resp = stream_request(client, &stream_info)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch stream: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!("Stream CDN returned HTTP {}", resp.status()));
        }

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
    if let Some(hq_cover_url) = provider.cover_url(track) {
        if let Ok(resp) = client.get(&hq_cover_url).send().await {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes().await {
                    cover_bytes = Some(bytes.to_vec());
                }
            }
        }
    }

    // Apply metadata tags to .part file for m4a files
    if extension == "m4a" {
        tag_m4a_file(&part_path, track, cover_bytes.as_deref())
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
pub async fn ensure_song<P: Provider>(
    provider: &P,
    title: &str,
    artist: &str,
    download_dir: &Path,
) -> Result<PathBuf, String> {
    let track = find_best_match(provider, title, artist).await?;
    ensure_downloaded(provider, &track, download_dir).await
}

/// Returns the file for the catalog ID `id`, downloading it if missing.
pub async fn ensure_song_by_id<P: Provider>(
    provider: &P,
    id: &str,
    download_dir: &Path,
) -> Result<PathBuf, String> {
    let track = provider.track_by_id(id).await?;
    ensure_downloaded(provider, &track, download_dir).await
}

async fn ensure_downloaded<P: Provider>(
    provider: &P,
    track: &Track,
    download_dir: &Path,
) -> Result<PathBuf, String> {
    match cached_path(track, download_dir) {
        Some(path) => Ok(path),
        None => download_song(provider, track, download_dir).await,
    }
}

/// Dispatches the file to the user's default player (MPD / mpc), falling back to xdg-open.
pub async fn play_in_default_player(path: &Path) -> Result<String, String> {
    // MPD names files relative to its music directory, assumed to be the XDG music directory.
    if let Some(uri) = mpd_uri(path, &music_root()) {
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
        Ok(status) if status.success() => Ok(format!("Sent to default player: {}", path.display())),
        _ => Err(format!(
            "no player started: install mpc (for MPD) or xdg-open (xdg-utils), or open {} yourself",
            path.display()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_stem_replaces_path_and_reserved_characters() {
        let song = Track::new("id", "A/B: C?", "D|E");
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
        let dir = std::env::temp_dir().join(format!("hark_fetch_cache_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Glovelove - Other Artist.m4a"), b"x").unwrap();
        let song = Track::new("id", "Love", "Someone Else");
        assert_eq!(cached_path(&song, &dir), None);

        std::fs::write(dir.join("Love - Someone Else.webm"), b"x").unwrap();
        assert_eq!(
            cached_path(&song, &dir),
            Some(dir.join("Love - Someone Else.webm"))
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stream_request_carries_only_the_headers_the_provider_asked_for() {
        let client = Client::new();
        let mut info = StreamInfo {
            url: "http://localhost/a".into(),
            bitrate_kbps: 320,
            format: "m4a".into(),
            itag: None,
            user_agent: None,
            referer: Some("https://example.test/".into()),
            ranged: false,
        };
        let req = stream_request(&client, &info).build().unwrap();
        assert_eq!(req.headers()["referer"], "https://example.test/");
        assert!(req.headers().get("user-agent").is_none());

        info.user_agent = Some("ua/1".into());
        info.referer = None;
        let req = stream_request(&client, &info).build().unwrap();
        assert_eq!(req.headers()["user-agent"], "ua/1");
        assert!(req.headers().get("referer").is_none());
    }
}
