use reqwest::Client;

use super::innertube::InnerTube;
use super::{Provider, BROWSER_USER_AGENT};
use crate::track::{StreamInfo, Track};

/// YouTube Music, through InnerTube, YouTube's undocumented internal API.
#[derive(Clone)]
pub struct YouTubeMusic {
    client: Client,
    innertube: InnerTube,
}

impl Default for YouTubeMusic {
    fn default() -> Self {
        Self::new()
    }
}

impl YouTubeMusic {
    pub fn new() -> Self {
        let client = Client::builder()
            .user_agent(BROWSER_USER_AGENT)
            .build()
            .unwrap_or_default();
        let innertube = InnerTube::new(client.clone());
        Self { client, innertube }
    }
}

impl Provider for YouTubeMusic {
    fn name(&self) -> &'static str {
        "youtube-music"
    }

    /// Not `youtube-music`: this is the folder the tool wrote to before the merge, so existing libraries keep working.
    fn dir_name(&self) -> &'static str {
        "ShazamLive"
    }

    fn http(&self) -> &Client {
        &self.client
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<Track>, String> {
        self.innertube.search_songs(query, limit).await
    }

    async fn track_by_id(&self, video_id: &str) -> Result<Track, String> {
        // Query search with exact video ID or title
        let results = self.search(video_id, 5).await?;
        if let Some(song) = results.into_iter().find(|s| s.id == video_id) {
            return Ok(song);
        }

        // Fallback default placeholder if search didn't index video ID directly
        let mut track = Track::new(
            video_id,
            format!("YouTube Track ({})", video_id),
            "YouTube Artist",
        );
        track.thumbnail = Some(format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", video_id));
        Ok(track)
    }

    async fn stream(&self, track: &Track) -> Result<StreamInfo, String> {
        self.innertube.get_stream_url(&track.id).await
    }

    fn cover_url(&self, track: &Track) -> Option<String> {
        track.thumbnail.as_ref().map(|url| {
            // Google usercontent thumbnail transformation: replace resolution specifiers
            if url.contains("googleusercontent.com") {
                if let Some(resized) = resize(url, is_width_height, "=w800-h800-l90-rj") {
                    return resized;
                }
                if let Some(resized) = resize(url, is_square, "=s800") {
                    return resized;
                }
            } else if url.contains("i.ytimg.com") {
                return url
                    .replace("hqdefault.jpg", "maxresdefault.jpg")
                    .replace("sddefault.jpg", "maxresdefault.jpg")
                    .replace("default.jpg", "maxresdefault.jpg");
            }
            url.clone()
        })
    }
}

fn digits(s: &str) -> usize {
    s.bytes().take_while(u8::is_ascii_digit).count()
}

/// True if `s` starts with `w<digits>-h<digits>`.
fn is_width_height(s: &str) -> bool {
    let Some(rest) = s.strip_prefix('w') else {
        return false;
    };
    let width = digits(rest);
    match rest[width..].strip_prefix("-h") {
        Some(rest) => width > 0 && digits(rest) > 0,
        None => false,
    }
}

/// True if `s` starts with `s<digits>`.
fn is_square(s: &str) -> bool {
    s.strip_prefix('s').is_some_and(|rest| digits(rest) > 0)
}

/// Replaces the first `=<size spec>` in `url`, through the next `?` or the end, with `replacement`.
fn resize(url: &str, is_spec: fn(&str) -> bool, replacement: &str) -> Option<String> {
    let start = url
        .match_indices('=')
        .map(|(i, _)| i)
        .find(|&i| is_spec(&url[i + 1..]))?;
    let end = url[start..].find('?').map_or(url.len(), |n| start + n);
    Some(format!("{}{}{}", &url[..start], replacement, &url[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cover(url: &str) -> String {
        let mut song = Track::new("id", "t", "a");
        song.thumbnail = Some(url.to_string());
        YouTubeMusic::new().cover_url(&song).unwrap()
    }

    #[test]
    fn google_covers_are_requested_at_800px() {
        let host = "https://lh3.googleusercontent.com/abc";
        assert_eq!(
            cover(&format!("{host}=w60-h60-l90-rj")),
            format!("{host}=w800-h800-l90-rj")
        );
        assert_eq!(
            cover(&format!("{host}=s88-c-k-c0x00ffffff-no-rj")),
            format!("{host}=s800")
        );
        assert_eq!(
            cover(&format!("{host}=w60-h60-l90-rj?x=1")),
            format!("{host}=w800-h800-l90-rj?x=1")
        );
        assert_eq!(cover(&format!("{host}=w60")), format!("{host}=w60"));
    }
}
