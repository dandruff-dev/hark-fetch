use reqwest::Client;
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::track::{StreamInfo, Track};

const YT_MUSIC_SEARCH_URL: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
const YT_PLAYER_URL: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";
const YT_WATCH_URL: &str = "https://www.youtube.com/watch?v=";

pub const VISIONOS_USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
pub const WEB_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

/// Filter params restricting YouTube Music search results to Songs
/// (from Musify / YouTube Music protobuf).
const SONGS_SEARCH_PARAMS: &str = "EgWKAQIIAWoMEA4QChADEAQQCRAF";

struct CachedSession {
    sts: u64,
    visitor_data: String,
    fetched_at: Instant,
}

static SESSION_CACHE: Mutex<Option<CachedSession>> = Mutex::new(None);

#[derive(Clone)]
pub struct InnerTube {
    client: Client,
}

impl InnerTube {
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    /// Searches YouTube Music for tracks matching `query`, returning up to `limit` songs.
    pub async fn search_songs(&self, query: &str, limit: usize) -> Result<Vec<Track>, String> {
        let body = json!({
            "context": {
                "client": {
                    "clientName": "WEB_REMIX",
                    "clientVersion": "1.20240101.01.00",
                    "hl": "en"
                }
            },
            "query": query,
            "params": SONGS_SEARCH_PARAMS
        });

        let resp = self
            .client
            .post(YT_MUSIC_SEARCH_URL)
            .header("Content-Type", "application/json")
            .header("User-Agent", WEB_USER_AGENT)
            .header("Origin", "https://music.youtube.com")
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Search request failed: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!("Search request returned HTTP {}", resp.status()));
        }

        let json_value: Value = resp
            .json()
            .await
            .map_err(|e| format!("Failed to parse search JSON: {e}"))?;

        let mut songs = Vec::new();
        self.extract_songs_from_node(&json_value, &mut songs, limit);
        Ok(songs)
    }

    fn extract_songs_from_node(&self, node: &Value, songs: &mut Vec<Track>, limit: usize) {
        if songs.len() >= limit {
            return;
        }

        if let Value::Object(map) = node {
            if let Some(item) = map.get("musicResponsiveListItemRenderer") {
                if let Some(song) = self.parse_list_item(item) {
                    if !songs.iter().any(|s: &Track| s.id == song.id) {
                        songs.push(song);
                        if songs.len() >= limit {
                            return;
                        }
                    }
                }
            }

            for val in map.values() {
                self.extract_songs_from_node(val, songs, limit);
                if songs.len() >= limit {
                    return;
                }
            }
        } else if let Value::Array(arr) = node {
            for val in arr {
                self.extract_songs_from_node(val, songs, limit);
                if songs.len() >= limit {
                    return;
                }
            }
        }
    }

    fn parse_list_item(&self, item: &Value) -> Option<Track> {
        // Extract video ID from playlistItemData or navigationEndpoint
        let video_id = item
            .pointer("/playlistItemData/videoId")
            .and_then(|v| v.as_str())
            .or_else(|| {
                item.pointer("/navigationEndpoint/watchEndpoint/videoId")
                    .and_then(|v| v.as_str())
            })?;

        let cols = item.pointer("/flexColumns")?.as_array()?;
        if cols.is_empty() {
            return None;
        }

        // Title from flexColumns[0]
        let title_runs = cols[0]
            .pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs")?
            .as_array()?;
        let title = title_runs
            .iter()
            .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("");

        if title.trim().is_empty() {
            return None;
        }

        // Subtitle information from flexColumns[1]
        let mut artist = String::new();
        let mut album = None;
        let mut year = None;
        let mut duration = None;

        if cols.len() > 1 {
            if let Some(sub_runs) = cols[1]
                .pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs")
                .and_then(|r| r.as_array())
            {
                let parts: Vec<String> = sub_runs
                    .iter()
                    .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && s != "•")
                    .collect();

                if !parts.is_empty() {
                    artist = parts[0].clone();
                }

                for part in parts.iter().skip(1) {
                    if is_duration(part) {
                        duration = Some(part.clone());
                    } else if is_year(part) {
                        year = Some(part.clone());
                    } else if album.is_none() {
                        album = Some(part.clone());
                    }
                }
            }
        }

        if artist.trim().is_empty() {
            artist = "Unknown Artist".to_string();
        }

        // Thumbnail URL
        let thumbnail = item
            .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
            .and_then(|t| t.as_array())
            .and_then(|arr| arr.last())
            .and_then(|thumb| thumb.get("url"))
            .and_then(|u| u.as_str())
            .map(|s| s.to_string());

        Some(Track {
            id: video_id.to_string(),
            title,
            artist,
            album,
            year,
            duration,
            thumbnail,
            high_bitrate: false,
            stream_ref: None,
        })
    }

    /// Resolves direct stream URL using the VisionOS client and STS/visitorData.
    /// Falls back to yt-dlp if needed.
    pub async fn get_stream_url(&self, video_id: &str) -> Result<StreamInfo, String> {
        // Attempt native InnerTube extraction first
        match self.get_stream_innertube(video_id).await {
            Ok(info) => Ok(info),
            Err(err) => {
                // Invalidate session cache if it failed
                if let Ok(mut lock) = SESSION_CACHE.lock() {
                    *lock = None;
                }
                // Fallback to yt-dlp if available
                self.get_stream_ytdlp(video_id)
                    .await
                    .map_err(|ytdlp_err| format!("{err}; fallback error: {ytdlp_err}"))
            }
        }
    }

    async fn get_stream_innertube(&self, video_id: &str) -> Result<StreamInfo, String> {
        let (sts, visitor_data) = self.get_or_fetch_session(video_id).await?;

        let body = json!({
            "context": {
                "client": {
                    "clientName": "VISIONOS",
                    "clientVersion": "1.02",
                    "deviceMake": "Apple",
                    "deviceModel": "RealityDevice17,1",
                    "userAgent": VISIONOS_USER_AGENT,
                    "osName": "visionOS",
                    "osVersion": "26.5.23O471",
                    "hl": "en",
                    "timeZone": "UTC",
                    "utcOffsetMinutes": 0
                }
            },
            "videoId": video_id,
            "playbackContext": {
                "contentPlaybackContext": {
                    "html5Preference": "HTML5_PREF_WANTS",
                    "signatureTimestamp": sts
                }
            },
            "contentCheckOk": true,
            "racyCheckOk": true
        });

        let mut req = self
            .client
            .post(YT_PLAYER_URL)
            .header("Content-Type", "application/json")
            .header("User-Agent", VISIONOS_USER_AGENT)
            .header("X-YouTube-Client-Name", "101")
            .header("X-YouTube-Client-Version", "1.02")
            .header("Origin", "https://www.youtube.com");

        if !visitor_data.is_empty() {
            req = req.header("X-Goog-Visitor-Id", &visitor_data);
        }

        let resp = req
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Player API request failed: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!("Player API returned HTTP {}", resp.status()));
        }

        let val: Value = resp
            .json()
            .await
            .map_err(|e| format!("Failed to parse player response JSON: {e}"))?;

        let status = val
            .pointer("/playabilityStatus/status")
            .and_then(|s| s.as_str())
            .unwrap_or("UNKNOWN");

        if status != "OK" {
            let reason = val
                .pointer("/playabilityStatus/reason")
                .and_then(|r| r.as_str())
                .unwrap_or("Track not playable");
            return Err(format!("YouTube playability status {status}: {reason}"));
        }

        let formats = val
            .pointer("/streamingData/adaptiveFormats")
            .and_then(|f| f.as_array())
            .ok_or_else(|| "No adaptiveFormats in player response".to_string())?;

        // Format priority waterfall:
        // 1. itag 140 (128kbps AAC m4a) or itag 141 (256kbps AAC m4a)
        // 2. itag 251 (160kbps Opus webm)
        // 3. other audio streams
        let target_itags = [141, 140, 251, 250, 249];

        for &target_itag in &target_itags {
            for f in formats {
                if f.get("itag").and_then(|i| i.as_u64()) == Some(target_itag) {
                    if let Some(url) = f.get("url").and_then(|u| u.as_str()) {
                        let bitrate = f
                            .get("bitrate")
                            .and_then(|b| b.as_u64())
                            .map(|b| (b / 1000) as u32)
                            .unwrap_or(128);

                        let format = if target_itag == 140 || target_itag == 141 {
                            "m4a".to_string()
                        } else {
                            "webm".to_string()
                        };

                        return Ok(StreamInfo {
                            url: url.to_string(),
                            bitrate_kbps: bitrate,
                            format,
                            itag: Some(target_itag as u32),
                            user_agent: Some(VISIONOS_USER_AGENT.to_string()),
                            referer: None,
                            ranged: true,
                        });
                    }
                }
            }
        }

        // Generic audio format with a URL fallback
        for f in formats {
            let mime = f.get("mimeType").and_then(|m| m.as_str()).unwrap_or("");
            if mime.starts_with("audio/") {
                if let Some(url) = f.get("url").and_then(|u| u.as_str()) {
                    let itag = f.get("itag").and_then(|i| i.as_u64()).unwrap_or(140) as u32;
                    let bitrate = f
                        .get("bitrate")
                        .and_then(|b| b.as_u64())
                        .map(|b| (b / 1000) as u32)
                        .unwrap_or(128);
                    let format = if mime.contains("mp4") {
                        "m4a".to_string()
                    } else {
                        "webm".to_string()
                    };

                    return Ok(StreamInfo {
                        url: url.to_string(),
                        bitrate_kbps: bitrate,
                        format,
                        itag: Some(itag),
                        user_agent: Some(VISIONOS_USER_AGENT.to_string()),
                        referer: None,
                        ranged: true,
                    });
                }
            }
        }

        Err("No playable audio stream with direct URL found".to_string())
    }

    /// Retrieves cached STS and visitorData or extracts them from the watch page.
    async fn get_or_fetch_session(&self, video_id: &str) -> Result<(u64, String), String> {
        if let Ok(lock) = SESSION_CACHE.lock() {
            if let Some(ref session) = *lock {
                if session.fetched_at.elapsed() < Duration::from_secs(1800) {
                    return Ok((session.sts, session.visitor_data.clone()));
                }
            }
        }

        let watch_url = format!("{}{}", YT_WATCH_URL, video_id);
        let resp = self
            .client
            .get(&watch_url)
            .header("User-Agent", WEB_USER_AGENT)
            .header("Accept-Language", "en-US,en;q=0.9")
            .send()
            .await
            .map_err(|e| format!("Failed to fetch watch page: {e}"))?;

        let html = resp
            .text()
            .await
            .map_err(|e| format!("Failed to read watch page HTML: {e}"))?;

        let sts = extract_sts(&html).unwrap_or(20740);
        let visitor_data = extract_visitor_data(&html).unwrap_or_default();

        if let Ok(mut lock) = SESSION_CACHE.lock() {
            *lock = Some(CachedSession {
                sts,
                visitor_data: visitor_data.clone(),
                fetched_at: Instant::now(),
            });
        }

        Ok((sts, visitor_data))
    }

    /// Fallback stream resolver using system yt-dlp binary if available.
    async fn get_stream_ytdlp(&self, video_id: &str) -> Result<StreamInfo, String> {
        let music_url = format!("https://music.youtube.com/watch?v={}", video_id);
        let output = tokio::process::Command::new("yt-dlp")
            .args([
                "-g",
                "-f",
                "140/bestaudio[ext=m4a]/bestaudio",
                "--no-warnings",
                &music_url,
            ])
            .output()
            .await
            .map_err(|e| format!("Failed to execute yt-dlp fallback: {e}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("yt-dlp exited with error: {}", stderr.trim()));
        }

        let url = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if url.is_empty() || !url.starts_with("http") {
            return Err("yt-dlp returned invalid stream URL".to_string());
        }

        let format = if url.contains("mime=audio%2Fwebm") {
            "webm".to_string()
        } else {
            "m4a".to_string()
        };

        Ok(StreamInfo {
            url,
            bitrate_kbps: 128,
            format,
            itag: Some(140),
            user_agent: Some(WEB_USER_AGENT.to_string()),
            referer: None,
            ranged: true,
        })
    }
}

fn is_duration(s: &str) -> bool {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return false;
    }
    parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()))
}

fn is_year(s: &str) -> bool {
    s.len() == 4
        && (s.starts_with("19") || s.starts_with("20"))
        && s.chars().all(|c| c.is_ascii_digit())
}

fn extract_sts(html: &str) -> Option<u64> {
    html.match_indices("\"STS\":").find_map(|(i, key)| {
        let rest = html[i + key.len()..].trim_start();
        rest[..rest.bytes().take_while(u8::is_ascii_digit).count()]
            .parse()
            .ok()
    })
}

fn extract_visitor_data(html: &str) -> Option<String> {
    html.match_indices("\"visitorData\":").find_map(|(i, key)| {
        let rest = html[i + key.len()..].trim_start().strip_prefix('"')?;
        let end = rest.find('"').filter(|&n| n > 0)?;
        Some(rest[..end].to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sts_and_visitor_data_from_a_watch_page() {
        let html = r#"{"STS": 20740,"x":1,"visitorData":  "CgtBYkN4"}"#;
        assert_eq!(extract_sts(html), Some(20740));
        assert_eq!(extract_visitor_data(html), Some("CgtBYkN4".to_string()));
    }

    #[test]
    fn skips_keys_without_a_usable_value() {
        let html = r#""STS":"x","STS":7,"visitorData":"","visitorData":"id""#;
        assert_eq!(extract_sts(html), Some(7));
        assert_eq!(extract_visitor_data(html), Some("id".to_string()));
        assert_eq!(extract_sts("no keys"), None);
        assert_eq!(extract_visitor_data("no keys"), None);
    }
}
