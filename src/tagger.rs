use crate::models::YouTubeSong;
use std::path::Path;

pub fn tag_m4a_file(
    path: &Path,
    song: &YouTubeSong,
    cover_bytes: Option<&[u8]>,
) -> Result<(), String> {
    let mut tag = mp4ameta::Tag::read_from_path(path)
        .map_err(|e| format!("Failed to read MP4 tags from {}: {}", path.display(), e))?;

    tag.set_title(song.clean_title());
    tag.set_artist(song.clean_artist());

    if let Some(ref alb) = song.clean_album() {
        tag.set_album(alb);
    }

    if let Some(ref yr) = song.year {
        tag.set_year(yr);
    }

    if let Some(bytes) = cover_bytes {
        // Automatically detect PNG vs JPEG magic header
        let img = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
            mp4ameta::Img::png(bytes)
        } else {
            mp4ameta::Img::jpeg(bytes)
        };
        tag.add_artwork(img);
    }

    tag.write_to_path(path)
        .map_err(|e| format!("Failed to write MP4 tags to {}: {}", path.display(), e))?;

    Ok(())
}
