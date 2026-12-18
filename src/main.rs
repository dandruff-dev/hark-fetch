use clap::{Args, Parser, Subcommand, ValueEnum};
use hark_fetch::fetch;
use hark_fetch::{JioSaavn, Provider, StreamInfo, Track, YouTubeMusic};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Parser)]
#[command(
    name = "hark-fetch",
    version,
    about = "Search, stream and download from YouTube Music or JioSaavn"
)]
struct Cli {
    /// Which catalog to use. Needed unless this program was started as `jiosaavn` or `youtube-music`
    #[arg(long, global = true, value_enum, env = "HARK_FETCH_PROVIDER")]
    provider: Option<Source>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Source {
    #[value(name = "jiosaavn")]
    JioSaavn,
    #[value(name = "youtube-music")]
    YouTubeMusic,
}

impl Source {
    /// The catalog named by the command this program was started as, so a `jiosaavn` or `youtube-music` symlink keeps old callers working.
    fn from_program_name() -> Option<Source> {
        let arg0 = std::env::args_os().next()?;
        match Path::new(&arg0).file_name()?.to_str()? {
            "jiosaavn" => Some(Source::JioSaavn),
            "youtube-music" => Some(Source::YouTubeMusic),
            _ => None,
        }
    }
}

/// Which song to act on: a title and artist, a catalog ID, or the song hark has identified.
#[derive(Args)]
struct Pick {
    /// Song title
    #[arg(required_unless_present_any = ["current", "id"])]
    title: Option<String>,

    /// Song artist
    #[arg(required_unless_present_any = ["current", "id"])]
    artist: Option<String>,

    /// The catalog's own ID for the song (youtube-music: a video ID)
    #[arg(long, conflicts_with_all = ["title", "artist", "current"])]
    id: Option<String>,

    /// Use the song hark has identified instead of a title and artist
    #[arg(long, conflicts_with_all = ["title", "artist", "id"])]
    current: bool,
}

enum Target {
    Query(String, String),
    Id(String),
}

impl Pick {
    fn resolve(self) -> Result<Target, String> {
        if self.current {
            let (title, artist) = current_track()?;
            return Ok(Target::Query(title, artist));
        }
        if let Some(id) = self.id {
            return Ok(Target::Id(id));
        }
        match (self.title, self.artist) {
            (Some(title), Some(artist)) => Ok(Target::Query(title, artist)),
            _ => Err("a title and artist, an --id, or --current is required".to_string()),
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Search the catalog and list the candidates
    Search {
        query: String,
        #[arg(short, long, default_value = "5")]
        limit: usize,
    },
    /// Resolve the direct stream URL and bitrate
    StreamUrl {
        #[command(flatten)]
        track: Pick,
    },
    /// Stream a song through mpv
    Stream {
        #[command(flatten)]
        track: Pick,
    },
    /// Download a song and tag it with full metadata and album art
    Download {
        #[command(flatten)]
        track: Pick,
        /// Directory to save into (default: the provider's folder in the XDG music directory)
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Make sure a song is downloaded, then send it to the default player (MPD via mpc, else xdg-open)
    Play {
        #[command(flatten)]
        track: Pick,
        /// Directory to save into (default: the provider's folder in the XDG music directory)
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
}

async fn resolve_song<P: Provider>(provider: &P, target: Target) -> Result<Track, String> {
    match target {
        Target::Query(title, artist) => fetch::find_best_match(provider, &title, &artist).await,
        Target::Id(id) => provider.track_by_id(&id).await,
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
    let mut cmd = Command::new("mpv");
    cmd.args(["--no-video", "--volume=85"]);
    if let Some(ua) = &info.user_agent {
        cmd.arg(format!("--http-header-fields=User-Agent: {ua}"));
    }
    let status = cmd.arg(&info.url).status().map_err(|e| {
        format!(
            "cannot start mpv ({e}); install it, or open the URL from `stream-url` in any player"
        )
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
    let source = cli.provider.or_else(Source::from_program_name).ok_or(
        "choose a catalog with --provider jiosaavn|youtube-music (or set HARK_FETCH_PROVIDER)",
    )?;

    match source {
        Source::JioSaavn => run_command(JioSaavn::new(), cli.command).await,
        Source::YouTubeMusic => run_command(YouTubeMusic::new(), cli.command).await,
    }
}

async fn run_command<P: Provider>(
    provider: P,
    command: Commands,
) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        Commands::Search { query, limit } => {
            println!("Searching {} for '{}'...", provider.name(), query);
            let results = provider.search(&query, limit).await?;
            if results.is_empty() {
                println!("No results found.");
                return Ok(());
            }

            for (i, song) in results.iter().enumerate() {
                println!(
                    "[{}] {} - {} (Album: {}, Year: {}, Duration: {}, ID: {}{})",
                    i + 1,
                    song.clean_title(),
                    song.clean_artist(),
                    song.clean_album().as_deref().unwrap_or("N/A"),
                    song.year.as_deref().unwrap_or("N/A"),
                    song.duration.as_deref().unwrap_or("N/A"),
                    song.id,
                    if song.high_bitrate { ", 320k" } else { "" }
                );
            }
        }
        Commands::StreamUrl { track } => {
            let target = track.resolve()?;
            let song = resolve_song(&provider, target).await?;
            let info = provider.stream(&song).await?;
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
            let song = resolve_song(&provider, target).await?;
            let info = provider.stream(&song).await?;
            println!(
                "Streaming '{} - {}' via mpv...",
                song.clean_title(),
                song.clean_artist()
            );

            std::process::exit(play_in_mpv(&info)?);
        }
        Commands::Download { track, out } => {
            let target = track.resolve()?;
            let out_dir = out.unwrap_or_else(|| fetch::default_dir(&provider));
            let song = resolve_song(&provider, target).await?;
            println!(
                "Downloading '{} - {}' to {}...",
                song.clean_title(),
                song.clean_artist(),
                out_dir.display()
            );
            let path = fetch::download_song(&provider, &song, &out_dir).await?;
            println!("Successfully saved: {}", path.display());
        }
        Commands::Play { track, out } => {
            let target = track.resolve()?;
            let out_dir = out.unwrap_or_else(|| fetch::default_dir(&provider));
            let path = match target {
                Target::Query(title, artist) => {
                    fetch::ensure_song(&provider, &title, &artist, &out_dir).await?
                }
                Target::Id(id) => fetch::ensure_song_by_id(&provider, &id, &out_dir).await?,
            };
            let msg = fetch::play_in_default_player(&path).await?;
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
        let runtime = std::env::temp_dir().join(format!("hark_fetch_test_{}", std::process::id()));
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
    fn rejects_lines_without_both_fields() {
        assert_eq!(parse_current(""), None);
        assert_eq!(parse_current("Just a title"), None);
        assert_eq!(parse_current(" - Artist"), None);
        assert_eq!(parse_current("Title - "), None);
    }

    #[test]
    fn missing_mpv_error_names_mpv() {
        let empty_path =
            std::env::temp_dir().join(format!("hark_fetch_nompv_{}", std::process::id()));
        std::fs::create_dir_all(&empty_path).unwrap();
        std::env::set_var("PATH", &empty_path);
        let info = StreamInfo {
            url: "http://localhost/a".into(),
            bitrate_kbps: 128,
            format: "m4a".into(),
            itag: Some(140),
            user_agent: Some("test".into()),
            referer: None,
            ranged: true,
        };

        let err = play_in_mpv(&info).unwrap_err();
        let _ = std::fs::remove_dir_all(&empty_path);
        assert!(err.starts_with("cannot start mpv"), "{err}");
    }
}
