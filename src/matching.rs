use crate::track::Track;

/// Folds common Latin accents to ASCII so "Café" matches "Cafe" (inspired by Musify).
pub fn fold_diacritics(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            'ç' => 'c',
            'ñ' => 'n',
            'Á' | 'À' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'A',
            'É' | 'È' | 'Ê' | 'Ë' => 'E',
            'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
            'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'O',
            'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
            'Ý' => 'Y',
            'Ç' => 'C',
            'Ñ' => 'N',
            other => other,
        })
        .collect()
}

/// Normalizes a string by converting to lowercase, folding diacritics,
/// retaining alphanumeric characters, and normalizing whitespace.
pub fn normalize(s: &str) -> String {
    let folded = fold_diacritics(s);
    folded
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Computes normalized token overlap similarity between 0.0 and 1.0.
pub fn token_similarity(a: &str, b: &str) -> f32 {
    let a_norm = normalize(a);
    let b_norm = normalize(b);

    if a_norm.is_empty() || b_norm.is_empty() {
        return 0.0;
    }

    if a_norm == b_norm {
        return 1.0;
    }

    let a_tokens: Vec<&str> = a_norm.split_whitespace().collect();
    let b_tokens: Vec<&str> = b_norm.split_whitespace().collect();

    let mut matches = 0;
    for token in &a_tokens {
        if b_tokens.contains(token) {
            matches += 1;
        }
    }

    let total = a_tokens.len().max(b_tokens.len()) as f32;
    (matches as f32) / total
}

/// Evaluates a candidate Track against the target title and artist.
/// Returns a score between 0.0 and 1.0.
pub fn score_candidate(candidate: &Track, target_title: &str, target_artist: &str) -> f32 {
    let cand_title = candidate.clean_title();
    let cand_artist = candidate.clean_artist();

    let title_sim = token_similarity(&cand_title, target_title);
    let artist_sim = token_similarity(&cand_artist, target_artist);

    // Baseline weighted score: 60% title, 40% artist
    let mut score = (title_sim * 0.6) + (artist_sim * 0.4);

    let lower_cand = format!(
        "{} {}",
        cand_title.to_lowercase(),
        cand_artist.to_lowercase()
    );
    let lower_target = format!(
        "{} {}",
        target_title.to_lowercase(),
        target_artist.to_lowercase()
    );

    // Penalty for undesirable variations (karaoke, tribute, instrumental, cover, parody)
    // unless the target specifically asked for them
    let noise_words = [
        "karaoke",
        "tribute",
        "instrumental",
        "cover",
        "recreation",
        "parody",
        "slowed",
        "reverb",
    ];
    for word in &noise_words {
        if lower_cand.contains(word) && !lower_target.contains(word) {
            score *= 0.3; // 70% penalty
        }
    }

    // Small bonus when the catalog says a 320 kbps stream exists (JioSaavn only)
    if candidate.high_bitrate {
        score += 0.05;
    }

    score.min(1.0)
}

/// Selects the best matching candidate from a list of tracks.
pub fn select_best_match(
    candidates: Vec<Track>,
    target_title: &str,
    target_artist: &str,
) -> Option<Track> {
    if candidates.is_empty() {
        return None;
    }

    let mut scored: Vec<(f32, Track)> = candidates
        .into_iter()
        .map(|c| {
            let s = score_candidate(&c, target_title, target_artist);
            (s, c)
        })
        .collect();

    // Sort descending by score
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    // Best candidate must satisfy minimum threshold
    if let Some((score, song)) = scored.into_iter().next() {
        if score >= 0.25 {
            return Some(song);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_song(title: &str, artist: &str) -> Track {
        let mut t = Track::new("test_id", title, artist);
        t.album = Some(title.into());
        t.year = Some("2024".into());
        t.duration = Some("3:15".into());
        t
    }

    #[test]
    fn test_exact_match_scores_highest() {
        let candidates = vec![
            make_song("Wavy (Karaoke Version)", "Karaoke Team"),
            make_song("Wavy", "Karan Aujla, Jay Trak"),
            make_song("Different Song", "Karan Aujla"),
        ];

        let best = select_best_match(candidates, "Wavy", "Karan Aujla");
        assert!(best.is_some());
        let s = best.unwrap();
        assert_eq!(s.title, "Wavy");
        assert_eq!(s.artist, "Karan Aujla, Jay Trak");
    }

    #[test]
    fn test_karaoke_penalized() {
        let karaoke = make_song("Taare Falak Se Aa Gaye (Karaoke)", "Karaoke Studio");
        let score = score_candidate(&karaoke, "Taare Falak Se Aa Gaye", "Bappi Lahiri");
        assert!(score < 0.35);
    }

    #[test]
    fn test_diacritic_folding() {
        assert_eq!(fold_diacritics("Café Música Señor"), "Cafe Musica Senor");
        assert_eq!(normalize("Café Música"), "cafe musica");
        assert!(token_similarity("Café", "Cafe") > 0.99);
    }

    #[test]
    fn high_bitrate_adds_a_small_bonus() {
        let plain = make_song("Wavy", "Karan Aujla");
        let mut hq = plain.clone();
        hq.high_bitrate = true;

        let a = score_candidate(&plain, "Wavy Night", "Karan Aujla");
        let b = score_candidate(&hq, "Wavy Night", "Karan Aujla");
        assert!(a < 0.9, "{a}");
        assert!((b - a - 0.05).abs() < 1e-5, "{a} vs {b}");
    }
}
