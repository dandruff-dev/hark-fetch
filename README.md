# youtube-music

A small Rust library and command-line tool that searches YouTube Music, resolves stream URLs, and downloads tagged `.m4a` files with cover art.

It integrates YouTube Music's InnerTube API (`WEB_REMIX` client with dedicated songs filter) along with tokenless player streaming techniques, diacritic-folding matching, and atomic ranged chunk downloads adapted from [Musify](https://github.com/gokadzev/Musify) and [BloomeeTunes](https://github.com/HemantKArya/BloomeeTunes).

## Install

```sh
cargo install --path .
```

## Usage

```sh
youtube-music search "wavy karan aujla" --limit 5
youtube-music stream-url "Wavy" "Karan Aujla"    # print the direct stream URL and bitrate
youtube-music stream "Wavy" "Karan Aujla"        # play it through mpv
youtube-music download "Wavy" "Karan Aujla"      # save a tagged .m4a
youtube-music play "Wavy" "Karan Aujla"          # download if needed, then queue it in MPD (mpc), else xdg-open
```

Downloads go to `$XDG_MUSIC_DIR/ShazamLive/` unless you pass `--out DIR`.

### By YouTube Video ID

You can also target a specific YouTube video ID using `--id`:

```sh
youtube-music stream-url --id qlOwSBYKD6g
youtube-music download --id qlOwSBYKD6g
```

### With hark

`stream-url`, `stream`, `download` and `play` all accept `--current` instead of a title and artist. It uses whatever [hark](https://github.com/omsingh02/hark) has identified:

```sh
youtube-music download --current
```

The song is read from `playerctl -p hark metadata` when playerctl is installed, and otherwise from `$XDG_RUNTIME_DIR/hark/current`.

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
cargo test                      # offline tests only
cargo test -- --ignored         # also runs the live YouTube Music test
```

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
