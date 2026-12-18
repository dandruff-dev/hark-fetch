use hark_fetch::{fetch, token_similarity, unescape_html, JioSaavn, Provider, YouTubeMusic};
use std::path::PathBuf;
use std::process::Command;

#[test]
fn test_html_unescaping() {
    let raw = "Tu Hi Re (From &#039;Bombay&#039;) &amp; &quot;Special&quot;";
    let unescaped = unescape_html(raw);
    assert_eq!(unescaped, "Tu Hi Re (From 'Bombay') & \"Special\"");
}

#[test]
fn test_token_similarity() {
    let sim = token_similarity("Karan Aujla, Jay Trak", "Karan Aujla");
    assert!(sim >= 0.5);

    let sim2 = token_similarity("Wavy (Official Audio)", "Wavy");
    assert!(sim2 >= 0.3);
}

async fn live_search_and_stream_resolution<P: Provider>(provider: P, min_kbps: u32) {
    let song = fetch::find_best_match(&provider, "Wavy", "Karan Aujla").await;
    assert!(
        song.is_ok(),
        "Failed to find Wavy by Karan Aujla: {:?}",
        song.err()
    );

    let song = song.unwrap();
    assert!(song.clean_title().to_lowercase().contains("wavy"));

    let stream = provider.stream(&song).await;
    assert!(
        stream.is_ok(),
        "Failed to resolve stream URL: {:?}",
        stream.err()
    );

    let stream_info = stream.unwrap();
    assert!(stream_info.url.starts_with("http"));
    assert!(stream_info.bitrate_kbps >= min_kbps);
}

#[tokio::test]
#[ignore = "queries the live YouTube Music API; run with `cargo test -- --ignored`"]
async fn test_live_youtube_music_search_and_stream_resolution() {
    live_search_and_stream_resolution(YouTubeMusic::new(), 48).await;
}

#[tokio::test]
#[ignore = "queries the live JioSaavn API; run with `cargo test -- --ignored`"]
async fn test_live_jiosaavn_search_and_stream_resolution() {
    live_search_and_stream_resolution(JioSaavn::new(), 96).await;
}

/// An empty directory used as PATH, HOME and XDG_RUNTIME_DIR so the CLI finds no hark, no playerctl and no player.
fn empty_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hark_fetch_{tag}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_cli(
    program: &std::path::Path,
    args: &[&str],
    tmp: &std::path::Path,
) -> (Option<i32>, String) {
    let out = Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", tmp)
        .env("HOME", tmp)
        .env("XDG_RUNTIME_DIR", tmp)
        .output()
        .unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn errors_print_as_plain_text_and_exit_1() {
    let tmp = empty_dir("cli");
    let (code, stderr) = run_cli(
        std::path::Path::new(env!("CARGO_BIN_EXE_hark-fetch")),
        &["--provider", "youtube-music", "stream-url", "--current"],
        &tmp,
    );
    let _ = std::fs::remove_dir_all(&tmp);

    assert_eq!(code, Some(1));
    assert!(stderr.starts_with("error: hark is not running"), "{stderr}");
}

#[test]
fn a_catalog_must_be_chosen_when_the_program_name_does_not_say() {
    let tmp = empty_dir("nocat");
    let (code, stderr) = run_cli(
        std::path::Path::new(env!("CARGO_BIN_EXE_hark-fetch")),
        &["stream-url", "--current"],
        &tmp,
    );
    let _ = std::fs::remove_dir_all(&tmp);

    assert_eq!(code, Some(1));
    assert!(
        stderr.starts_with("error: choose a catalog with --provider"),
        "{stderr}"
    );
}

/// The old binaries are still called as `jiosaavn download ...` by other tools; a symlink with that name must pick the catalog.
#[cfg(unix)]
#[test]
fn a_symlink_named_after_the_old_tool_picks_its_catalog() {
    let tmp = empty_dir("link");
    let link = tmp.join("jiosaavn");
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_hark-fetch"), &link).unwrap();

    // --id is something only youtube-music can do, so this error proves jiosaavn was chosen, and it needs no network.
    let (code, stderr) = run_cli(&link, &["stream-url", "--id", "abc"], &tmp);
    let (code_cur, stderr_cur) = run_cli(&link, &["stream-url", "--current"], &tmp);
    let _ = std::fs::remove_dir_all(&tmp);

    assert_eq!(code, Some(1));
    assert_eq!(
        stderr.trim(),
        "error: jiosaavn cannot look a track up by --id"
    );
    assert_eq!(code_cur, Some(1));
    assert!(
        stderr_cur.starts_with("error: hark is not running"),
        "{stderr_cur}"
    );
}

#[tokio::test]
async fn play_fails_when_no_player_is_installed() {
    let empty_path = empty_dir("nopath");
    std::env::set_var("PATH", &empty_path);

    let result = fetch::play_in_default_player(&empty_path.join("Wavy - Karan Aujla.m4a")).await;
    let _ = std::fs::remove_dir_all(&empty_path);

    let err = result.unwrap_err();
    assert!(err.contains("mpc") && err.contains("xdg-open"), "{err}");
}
