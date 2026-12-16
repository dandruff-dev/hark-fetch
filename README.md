# youtube-music

Search YouTube Music, then stream a song or save it as a tagged `.m4a` with cover art. One binary, no account, no configuration.

Unofficial: not affiliated with or endorsed by Google or YouTube. It calls undocumented YouTube endpoints and can stop working when they change. Check YouTube's Terms of Service before you download.

```sh
youtube-music download "Wavy" "Karan Aujla"
```

The file is saved as `Title - Artist.m4a` in `ShazamLive/` inside your XDG music directory (`XDG_MUSIC_DIR` in `~/.config/user-dirs.dirs`, else `~/Music`). Pass `--out DIR` to save elsewhere.

| Fact | Re-check |
|---|---|
| 1,546 lines of Rust in 7 files | `cat src/*.rs \| wc -l` |
| 7 direct dependencies | `cargo tree --depth 1 \| tail -n +2 \| wc -l` |
| 6,563,184-byte release binary | `cargo build --release && stat -c %s target/release/youtube-music` |

## Install

```sh
cargo install --path .
```

Needs Rust 1.88 or newer. Built and tested on Linux with Rust 1.89 only.

## Usage

```sh
youtube-music search "wavy karan aujla" --limit 5
youtube-music stream-url "Wavy" "Karan Aujla"    # print the direct stream URL and bitrate
youtube-music stream "Wavy" "Karan Aujla"        # play it through mpv
youtube-music download "Wavy" "Karan Aujla"      # save a tagged .m4a
youtube-music play "Wavy" "Karan Aujla"          # download if needed, queue it in MPD (mpc), else xdg-open
```

Use `--id qlOwSBYKD6g` instead of a title and artist to pick a specific YouTube video.

With [hark](https://github.com/omsingh02/hark), `--current` replaces the title and artist with the song hark has identified. It reads `playerctl -p hark metadata`, and otherwise `$XDG_RUNTIME_DIR/hark/current`.

## Limits

- `search`, `stream-url` and `download` need no other program. `stream` needs mpv, `play` needs mpc (MPD) or xdg-open, and `--current` needs playerctl or hark.
- `play` assumes MPD's `music_directory` is your XDG music directory.
- If YouTube's player endpoint fails and yt-dlp is installed, yt-dlp resolves the stream URL instead.
- Files are tagged only when YouTube serves AAC (`.m4a`). If it serves only Opus, you get an untagged `.webm`.
- `play` makes one search request even when the file is already downloaded.
- `cargo test` runs offline. `cargo test -- --ignored` adds one live YouTube Music test.

## Library

```rust
use youtube_music::YouTubeMusicClient;

let client = YouTubeMusicClient::new();
let song = client.find_best_match("Wavy", "Karan Aujla").await?;
let stream = client.get_stream_url(&song).await?;
let path = client.download_song(&song, &YouTubeMusicClient::get_music_dir()).await?;
```

## Development

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## License

GPL-3.0-or-later. See [LICENSE](LICENSE). The search filter, diacritic folding and ranged downloads are adapted from [Musify](https://github.com/gokadzev/Musify) and [BloomeeTunes](https://github.com/HemantKArya/BloomeeTunes).
