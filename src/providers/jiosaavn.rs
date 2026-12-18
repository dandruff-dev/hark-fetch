use reqwest::Client;
use serde::{Deserialize, Serialize};

use super::{Provider, BROWSER_USER_AGENT};
use crate::track::{StreamInfo, Track};

const API_ENDPOINT: &str = "https://www.jiosaavn.com/api.php";
const REFERER: &str = "https://www.jiosaavn.com/";
const BITRATE_WATERFALL: &[&str] = &["320", "160", "128", "96"];

#[derive(Debug, Clone, Deserialize, Serialize)]
struct SearchResultsResponse {
    results: Option<Vec<JioSaavnSong>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct JioSaavnSong {
    id: Option<String>,
    song: Option<String>,
    album: Option<String>,
    year: Option<String>,
    primary_artists: Option<String>,
    singers: Option<String>,
    duration: Option<String>,
    #[serde(rename = "320kbps")]
    is_320kbps: Option<String>,
    image: Option<String>,
    encrypted_media_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct AuthTokenResponse {
    auth_url: Option<String>,
}

impl From<JioSaavnSong> for Track {
    fn from(s: JioSaavnSong) -> Self {
        Track {
            id: s.id.unwrap_or_default(),
            title: s.song.unwrap_or_else(|| "Unknown Title".into()),
            artist: s
                .primary_artists
                .or(s.singers)
                .unwrap_or_else(|| "Unknown Artist".into()),
            album: s.album,
            year: s.year,
            duration: s.duration,
            thumbnail: s.image,
            high_bitrate: s.is_320kbps.as_deref() == Some("true"),
            stream_ref: s.encrypted_media_url,
        }
    }
}

/// JioSaavn, through the same `api.php` its website calls.
#[derive(Clone)]
pub struct JioSaavn {
    client: Client,
}

impl Default for JioSaavn {
    fn default() -> Self {
        Self::new()
    }
}

impl JioSaavn {
    pub fn new() -> Self {
        let client = Client::builder()
            .user_agent(BROWSER_USER_AGENT)
            .build()
            .unwrap_or_default();
        Self { client }
    }
}

impl Provider for JioSaavn {
    fn name(&self) -> &'static str {
        "jiosaavn"
    }

    fn dir_name(&self) -> &'static str {
        "jiosaavn"
    }

    fn http(&self) -> &Client {
        &self.client
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<Track>, String> {
        let n_str = limit.to_string();
        let resp = self
            .client
            .get(API_ENDPOINT)
            .query(&[
                ("__call", "search.getResults"),
                ("_format", "json"),
                ("_marker", "0"),
                ("cc", "in"),
                ("includeMetaTags", "1"),
                ("q", query),
                ("n", &n_str),
            ])
            .send()
            .await
            .map_err(|e| format!("Search request failed: {}", e))?;

        let json_text = resp
            .text()
            .await
            .map_err(|e| format!("Failed to read search body: {}", e))?;

        let parsed: SearchResultsResponse = serde_json::from_str(&json_text)
            .map_err(|e| format!("JSON parse error (search.getResults): {}", e))?;

        Ok(parsed
            .results
            .unwrap_or_default()
            .into_iter()
            .map(Track::from)
            .collect())
    }

    /// Tries 320, 160, 128 and 96 kbps in that order and returns the first the API will sign.
    async fn stream(&self, track: &Track) -> Result<StreamInfo, String> {
        let enc_url = track
            .stream_ref
            .as_deref()
            .ok_or_else(|| "Track has no encrypted_media_url".to_string())?;

        for &bitrate in BITRATE_WATERFALL {
            let resp = self
                .client
                .post(API_ENDPOINT)
                .form(&[
                    ("__call", "song.generateAuthToken"),
                    ("url", enc_url),
                    ("bitrate", bitrate),
                    ("api_version", "4"),
                    ("_format", "json"),
                    ("ctx", "web6dot0"),
                    ("_marker", "0"),
                ])
                .send()
                .await;

            let Ok(resp) = resp else { continue };
            let Ok(text) = resp.text().await else {
                continue;
            };
            let Ok(auth) = serde_json::from_str::<AuthTokenResponse>(&text) else {
                continue;
            };
            if let Some(url) = auth.auth_url.filter(|u| !u.is_empty()) {
                return Ok(StreamInfo {
                    url,
                    bitrate_kbps: bitrate.parse().unwrap_or(320),
                    format: "m4a".into(),
                    itag: None,
                    user_agent: None,
                    referer: Some(REFERER.into()),
                    ranged: false,
                });
            }
        }

        Err(format!(
            "Failed to resolve stream URL for track: {}",
            track.clean_title()
        ))
    }

    fn cover_url(&self, track: &Track) -> Option<String> {
        track.thumbnail.as_ref().map(|u| {
            u.replace("150x150.jpg", "500x500.jpg")
                .replace("50x50.jpg", "500x500.jpg")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(json: &str) -> Track {
        serde_json::from_str::<JioSaavnSong>(json).unwrap().into()
    }

    #[test]
    fn a_result_becomes_a_track() {
        let t = raw(
            r#"{"id":"abc","song":"Wavy &amp; Co","primary_artists":"Karan Aujla","singers":"Other",
                "album":"Four You","year":"2024","320kbps":"true","encrypted_media_url":"enc"}"#,
        );
        assert_eq!(t.id, "abc");
        assert_eq!(t.clean_title(), "Wavy & Co");
        assert_eq!(t.artist, "Karan Aujla");
        assert!(t.high_bitrate);
        assert_eq!(t.stream_ref.as_deref(), Some("enc"));
    }

    #[test]
    fn missing_fields_fall_back_like_before_the_merge() {
        let t = raw(r#"{"singers":"Solo Singer"}"#);
        assert_eq!(t.title, "Unknown Title");
        assert_eq!(t.artist, "Solo Singer");
        assert!(!t.high_bitrate);

        let nobody = raw("{}");
        assert_eq!(nobody.artist, "Unknown Artist");
        assert_eq!(nobody.stream_ref, None);
    }

    #[test]
    fn covers_are_requested_at_500px() {
        let p = JioSaavn::new();
        let mut t = Track::new("id", "t", "a");
        t.thumbnail = Some("https://c.saavncdn.com/x/y-150x150.jpg".into());
        assert_eq!(
            p.cover_url(&t).as_deref(),
            Some("https://c.saavncdn.com/x/y-500x500.jpg")
        );
        t.thumbnail = Some("https://c.saavncdn.com/x/y-50x50.jpg".into());
        assert_eq!(
            p.cover_url(&t).as_deref(),
            Some("https://c.saavncdn.com/x/y-500x500.jpg")
        );
    }
}
