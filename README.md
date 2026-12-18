# hark-fetch

Search YouTube Music or JioSaavn, then stream a song or save it as a tagged `.m4a` with cover art. One binary, no account, no configuration.

It replaces two programs, `youtube-music` and `jiosaavn`, which turned out to be the same code written twice. What is left per catalog, once the shared part is pulled out, is its search, its stream lookup and its cover-art size behind a `Provider` trait: 229 lines for JioSaavn, 644 for YouTube Music (most of that is InnerTube).

```sh
hark-fetch --provider jiosaavn download "Wavy" "Karan Aujla"
```

The file is saved as `Title - Artist.m4a` in a folder inside your XDG music directory (`XDG_MUSIC_DIR` in `~/.config/user-dirs.dirs`, else `~/Music`): `jiosaavn/` for JioSaavn, `ShazamLive/` for YouTube Music. Pass `--out DIR` to save elsewhere.

| Fact | Re-check |
|---|---|
| 1,931 lines of Rust in 10 files (the two old crates were 2,356 lines in 13 files) | `cat src/*.rs src/providers/*.rs \| wc -l` |
| 7 direct dependencies | `cargo tree --depth 1 \| tail -n +2 \| wc -l` |
| 6,987,440-byte release binary | `cargo build --release && stat -c %s target/release/hark-fetch` |
| A download is byte-identical to what the old tool wrote (checked once, one song per catalog, 2026-12-18) | download the same song with the old binary and with this one, then `cmp` the two files |

## Unofficial, and what that means

Not affiliated with or endorsed by Google, YouTube, JioSaavn or anyone who owns the music. Both catalogs are reached through undocumented endpoints that can stop working when the service changes them. Using them this way may be against the service's terms, and the audio is someone else's work. Read the terms of the service you point this at, and only download what you are entitled to have. What you do with it is on you; the software comes with no warranty (see the license).

## Takedown requests

If you represent a rights holder or one of these services and want something in this repository changed or removed, open an issue titled "Takedown request" saying what is affected and who you are.

## Install

```sh
cargo install --path .
```

Needs Rust 1.88 or newer. Built and tested on Linux with Rust 1.100 only.

## Usage

Choose the catalog with `--provider youtube-music` or `--provider jiosaavn`, or set `HARK_FETCH_PROVIDER`. There is no default, so it never quietly picks a source for you.

```sh
hark-fetch --provider jiosaavn search "wavy karan aujla" --limit 5
hark-fetch --provider jiosaavn stream-url "Wavy" "Karan Aujla"   # print the direct stream URL and bitrate
hark-fetch --provider jiosaavn stream "Wavy" "Karan Aujla"       # play it through mpv
hark-fetch --provider jiosaavn download "Wavy" "Karan Aujla"     # save a tagged .m4a
hark-fetch --provider jiosaavn play "Wavy" "Karan Aujla"         # download if needed, queue it in MPD (mpc), else xdg-open
```

`--provider youtube-music` takes `--id qlOwSBYKD6g` in place of a title and artist to pick one specific video. JioSaavn has no such lookup and says so.

With [hark](https://github.com/omsingh02/hark), `--current` replaces the title and artist with the song hark has identified. It reads `playerctl -p hark metadata`, and otherwise `$XDG_RUNTIME_DIR/hark/current`.

### Replacing the old commands

Scripts that call `jiosaavn download ...` or `youtube-music download ...` keep working if those names are links to this binary. The catalog is taken from the name it was started as:

```sh
ln -sf "$(command -v hark-fetch)" ~/.local/bin/jiosaavn
ln -sf "$(command -v hark-fetch)" ~/.local/bin/youtube-music
```

`Successfully saved: <path>` is still the last line of `download`.

## Limits

- `search`, `stream-url` and `download` need no other program. `stream` needs mpv, `play` needs mpc (MPD) or xdg-open, and `--current` needs playerctl or hark.
- `play` assumes MPD's `music_directory` is your XDG music directory.
- YouTube Music: if YouTube's player endpoint fails and yt-dlp is installed, yt-dlp resolves the stream URL instead.
- YouTube Music: files are tagged only when YouTube serves AAC (`.m4a`). If it serves only Opus, you get an untagged `.webm`.
- JioSaavn: the stream is requested at 320, 160, 128 and 96 kbps in that order, and the first the service signs is used.
- `play` makes one search request even when the file is already downloaded.
- `cargo test` runs offline. `cargo test -- --ignored` adds one live test per catalog.

## What changed from the two old tools

Both catalogs: the command is `hark-fetch --provider ...`, and `search` prints the catalog's name on its first line and lists album, year, duration and ID. For JioSaavn, these now behave as YouTube Music already did:

- `play` matches an already-downloaded file by exact title and artist. Before, a file whose name merely contained the title counted ("Love" matched "Glovelove").
- Matching folds accents ("Café" finds "Cafe") and penalises "slowed" and "reverb" results unless you asked for them.
- `stream-url` prints the format.
- MPD gets the file's path relative to the music directory instead of a fixed `jiosaavn/` prefix, and `play` fails with a message when neither mpc nor xdg-open starts.

## Library

```rust
use hark_fetch::{fetch, JioSaavn, Provider};

let jio = JioSaavn::new();
let song = fetch::find_best_match(&jio, "Wavy", "Karan Aujla").await?;
let stream = jio.stream(&song).await?;
let path = fetch::download_song(&jio, &song, &fetch::default_dir(&jio)).await?;
```

A new catalog is one `impl Provider` (search, stream, cover size); matching, download, tagging and playback come with it.

## Development

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## License

GPL-3.0-or-later. See [LICENSE](LICENSE). The search filter, diacritic folding and ranged downloads are adapted from [Musify](https://github.com/gokadzev/Musify) and [BloomeeTunes](https://github.com/HemantKArya/BloomeeTunes).
