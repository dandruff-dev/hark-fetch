use clap::{Args, Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::Command;
use youtube_music::{StreamInfo, YouTubeMusicClient, YouTubeSong};

#[derive(Parser)]
#[command(
    name = "youtube-music",
    version,
    about = "Search, stream and download from YouTube Music"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

/// Which song to act on: a title and artist, a YouTube video ID, or the song hark has identified.
#[derive(Args)]
struct Track {
    /// Song title
    #[arg(required_unless_present_any = ["current", "id"])]
    title: Option<String>,

    /// Song artist
    #[arg(required_unless_present_any = ["current", "id"])]
    artist: Option<String>,

    /// Specific YouTube video ID
    #[arg(long, conflicts_with_all = ["title", "artist", "current"])]
    id: Option<String>,

    /// Use the song hark has identified instead of a title and artist
    #[arg(long, conflicts_with_all = ["title", "artist", "id"])]
    current: bool,
}

enum TargetSong {
    Query(String, String),
    VideoId(String),
}

impl Track {
    fn resolve(self) -> Result<TargetSong, String> {
        if self.current {
            let (title, artist) = current_track()?;
            return Ok(TargetSong::Query(title, artist));
        }
        if let Some(id) = self.id {
            return Ok(TargetSong::VideoId(id));
        }
        match (self.title, self.artist) {
            (Some(title), Some(artist)) => Ok(TargetSong::Query(title, artist)),
            _ => Err("a title and artist, an --id, or --current is required".to_string()),
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Search the YouTube Music catalog and list ranked candidates
    Search {
        query: String,
        #[arg(short, long, default_value = "5")]
        limit: usize,
    },
    /// Resolve the direct stream URL and bitrate
    StreamUrl {
        #[command(flatten)]
        track: Track,
    },
    /// Stream a song through mpv
    Stream {
        #[command(flatten)]
        track: Track,
    },
    /// Download a song and tag it with full metadata and album art
    Download {
        #[command(flatten)]
        track: Track,
        /// Directory to save into (default: the XDG music directory, in ShazamLive/)
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Make sure a song is downloaded, then send it to the default player (MPD via mpc, else xdg-open)
    Play {
        #[command(flatten)]
        track: Track,
        /// Directory to save into (default: the XDG music directory, in ShazamLive/)
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
}

async fn resolve_song(
    client: &YouTubeMusicClient,
    target: TargetSong,
) -> Result<YouTubeSong, String> {
    match target {
        TargetSong::Query(title, artist) => client.find_best_match(&title, &artist).await,
        TargetSong::VideoId(id) => client.get_song_by_id(&id).await,
    }
}

/// Title and artist of the song hark currently shows.
///
/// Asks the `hark` MPRIS player through playerctl, which returns the exact fields, and falls back to
/// the `current` file hark keeps in its runtime directory (`Title - Artist`).
fn current_track() -> Result<(String, String), String> {
    if let (Some(title), Some(artist)) = (playerctl("title"), playerctl("artist")) {
        return Ok((title, artist));
    }

    let runtime = dirs::runtime_dir().unwrap_or_else(|| {
        PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into()))
    });
    current_from_file(&runtime)
}

/// Reads the `current` file hark keeps under `<runtime>/hark/`.
fn current_from_file(runtime: &Path) -> Result<(String, String), String> {
    let text = std::fs::read_to_string(runtime.join("hark").join("current"))
        .map_err(|_| "hark is not running or has not identified a song yet".to_string())?;
    parse_current(&text).ok_or_else(|| "hark has not identified a song yet".to_string())
}

/// Plays the stream in mpv and returns mpv's exit code.
fn play_in_mpv(info: &StreamInfo) -> Result<i32, String> {
    let header_arg = format!("--http-header-fields=User-Agent: {}", info.user_agent);
    let status = Command::new("mpv")
        .args(["--no-video", "--volume=85", &header_arg])
        .arg(&info.url)
        .status()
        .map_err(|e| {
            format!("cannot start mpv ({e}); install it, or open the URL from `stream-url` in any player")
        })?;
    Ok(status.code().unwrap_or(0))
}

fn playerctl(key: &str) -> Option<String> {
    let output = Command::new("playerctl")
        .args(["-p", "hark", "metadata", key])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (!value.is_empty()).then_some(value)
}

/// Splits hark's `Title - Artist` line. Titles often contain " - " (for example
/// "Song - Remastered"), so the split happens at the last separator.
fn parse_current(text: &str) -> Option<(String, String)> {
    let (title, artist) = text.trim().rsplit_once(" - ")?;
    let (title, artist) = (title.trim(), artist.trim());
    (!title.is_empty() && !artist.is_empty()).then(|| (title.to_string(), artist.to_string()))
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let client = YouTubeMusicClient::new();

    match cli.command {
        Commands::Search { query, limit } => {
            println!("Searching YouTube Music for '{}'...", query);
            let results = client.search(&query, limit).await?;
            if results.is_empty() {
                println!("No results found.");
                return Ok(());
            }

            for (i, song) in results.iter().enumerate() {
                println!(
                    "[{}] {} - {} (Album: {}, Duration: {}, ID: {})",
                    i + 1,
                    song.clean_title(),
                    song.clean_artist(),
                    song.clean_album().as_deref().unwrap_or("N/A"),
                    song.duration.as_deref().unwrap_or("N/A"),
                    song.id
                );
            }
        }
        Commands::StreamUrl { track } => {
            let target = track.resolve()?;
            let song = resolve_song(&client, target).await?;
            let info = client.get_stream_url(&song).await?;
            println!(
                "Matched Track: {} - {} (ID: {})",
                song.clean_title(),
                song.clean_artist(),
                song.id
            );
            println!("Bitrate: {}kbps", info.bitrate_kbps);
            println!("Format: {}", info.format);
            println!("Stream URL: {}", info.url);
        }
        Commands::Stream { track } => {
            let target = track.resolve()?;
            let song = resolve_song(&client, target).await?;
            let info = client.get_stream_url(&song).await?;
            println!(
                "Streaming '{} - {}' via mpv...",
                song.clean_title(),
                song.clean_artist()
            );

            std::process::exit(play_in_mpv(&info)?);
        }
        Commands::Download { track, out } => {
            let target = track.resolve()?;
            let out_dir = out.unwrap_or_else(YouTubeMusicClient::get_music_dir);
            let song = resolve_song(&client, target).await?;
            println!(
                "Downloading '{} - {}' to {}...",
                song.clean_title(),
                song.clean_artist(),
                out_dir.display()
            );
            let path = client.download_song(&song, &out_dir).await?;
            println!("Successfully saved: {}", path.display());
        }
        Commands::Play { track, out } => {
            let target = track.resolve()?;
            let out_dir = out.unwrap_or_else(YouTubeMusicClient::get_music_dir);
            let path = match target {
                TargetSong::Query(title, artist) => {
                    client.ensure_song(&title, &artist, &out_dir).await?
                }
                TargetSong::VideoId(id) => client.ensure_song_by_id(&id, &out_dir).await?,
            };
            let msg = client.play_in_default_player(&path).await?;
            println!("{}", msg);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_title_and_artist() {
        assert_eq!(
            parse_current("Digital Love - Daft Punk\n"),
            Some(("Digital Love".to_string(), "Daft Punk".to_string()))
        );
    }

    #[test]
    fn splits_at_the_last_separator() {
        assert_eq!(
            parse_current("Wavy - Remastered 2011 - Karan Aujla"),
            Some((
                "Wavy - Remastered 2011".to_string(),
                "Karan Aujla".to_string()
            ))
        );
    }

    #[test]
    fn reads_the_current_file_from_the_runtime_dir() {
        let runtime = std::env::temp_dir().join(format!("ytmusic_test_{}", std::process::id()));
        std::fs::create_dir_all(runtime.join("hark")).unwrap();
        assert!(current_from_file(&runtime).is_err());

        std::fs::write(runtime.join("hark").join("current"), "Wavy - Karan Aujla").unwrap();
        assert_eq!(
            current_from_file(&runtime),
            Ok(("Wavy".to_string(), "Karan Aujla".to_string()))
        );

        let _ = std::fs::remove_dir_all(runtime);
    }

    #[test]
    fn missing_mpv_error_names_mpv() {
        let empty_path = std::env::temp_dir().join(format!("ytmusic_nompv_{}", std::process::id()));
        std::fs::create_dir_all(&empty_path).unwrap();
        std::env::set_var("PATH", &empty_path);
        let info = StreamInfo {
            url: "http://localhost/a".into(),
            bitrate_kbps: 128,
            format: "m4a".into(),
            itag: 140,
            user_agent: "test".into(),
        };

        let err = play_in_mpv(&info).unwrap_err();
        let _ = std::fs::remove_dir_all(&empty_path);
        assert!(err.starts_with("cannot start mpv"), "{err}");
    }

    #[test]
    fn rejects_lines_without_both_fields() {
        assert_eq!(parse_current(""), None);
        assert_eq!(parse_current("Just a title"), None);
        assert_eq!(parse_current(" - Artist"), None);
        assert_eq!(parse_current("Title - "), None);
    }
}
