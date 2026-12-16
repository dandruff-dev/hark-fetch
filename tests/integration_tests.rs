use youtube_music::{token_similarity, unescape_html, YouTubeMusicClient};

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

#[tokio::test]
#[ignore = "queries the live YouTube Music API; run with `cargo test -- --ignored`"]
async fn test_live_search_and_stream_resolution() {
    let client = YouTubeMusicClient::new();
    let song = client.find_best_match("Wavy", "Karan Aujla").await;
    assert!(
        song.is_ok(),
        "Failed to find Wavy by Karan Aujla: {:?}",
        song.err()
    );

    let song = song.unwrap();
    assert!(song.clean_title().to_lowercase().contains("wavy"));

    let stream = client.get_stream_url(&song).await;
    assert!(
        stream.is_ok(),
        "Failed to resolve stream URL: {:?}",
        stream.err()
    );

    let stream_info = stream.unwrap();
    assert!(stream_info.url.starts_with("http"));
    assert!(stream_info.bitrate_kbps >= 48);
}

#[test]
fn errors_print_as_plain_text_and_exit_1() {
    let tmp = std::env::temp_dir().join(format!("ytmusic_cli_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_youtube-music"))
        .args(["stream-url", "--current"])
        .env_clear()
        .env("PATH", &tmp)
        .env("HOME", &tmp)
        .env("XDG_RUNTIME_DIR", &tmp)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&tmp);

    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.starts_with("error: hark is not running"), "{stderr}");
}

#[tokio::test]
async fn play_fails_when_no_player_is_installed() {
    let empty_path = std::env::temp_dir().join(format!("ytmusic_nopath_{}", std::process::id()));
    std::fs::create_dir_all(&empty_path).unwrap();
    std::env::set_var("PATH", &empty_path);

    let result = YouTubeMusicClient::new()
        .play_in_default_player(&empty_path.join("Wavy - Karan Aujla.m4a"))
        .await;
    let _ = std::fs::remove_dir_all(&empty_path);

    let err = result.unwrap_err();
    assert!(err.contains("mpc") && err.contains("xdg-open"), "{err}");
}
