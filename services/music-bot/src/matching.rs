use crate::player::Track;
use regex::Regex;
use std::sync::LazyLock;

static NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s*[(\[][^)\]]*\b(feat|ft|official|officiel|lyrics?|paroles|audio|video|vidéo|clip|visuali[sz]er|remaster(ed)?|hd|hq|4k)\b[^)\]]*[)\]]|\s+-\s+(\d{4}\s+)?remaster(ed)?(\s+\d{4})?$|\s+(feat|ft)\.\s.*$",
    )
    .expect("valid regex")
});
static ARTISTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*[,;/&]\s*|\s+(x|and|et|with|feat\.?|ft\.?)\s+").expect("valid regex")
});

pub fn plain(title: &str) -> String {
    NOISE.replace_all(title, "").trim().to_string()
}

fn key(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|letter| letter.is_alphanumeric())
        .collect()
}

pub fn same(wanted: &Track, found: &Track) -> bool {
    let title = key(&plain(&wanted.title));
    if title.is_empty() || title != key(&plain(&found.title)) {
        return false;
    }
    let artists = |track: &Track| -> Vec<String> {
        ARTISTS
            .split(&track.artist)
            .map(key)
            .filter(|artist| !artist.is_empty())
            .collect()
    };
    let known = artists(found);
    artists(wanted).iter().any(|artist| known.contains(artist))
}

pub fn from_video(title: &str, channel: &str) -> (String, String) {
    if let Some(artist) = channel.strip_suffix(" - Topic") {
        return (plain(title), artist.trim().into());
    }
    match title.split_once(" - ") {
        Some((artist, title)) => (plain(title), plain(artist)),
        None => (plain(title), channel.trim_end_matches("VEVO").trim().into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::Source;

    fn track(artist: &str, title: &str) -> Track {
        Track {
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            source: Source::Unknown,
        }
    }

    #[test]
    fn the_same_track_is_known_under_other_spellings() {
        for (wanted, found) in [
            (
                ("Daft Punk", "One More Time (Official Video)"),
                ("Daft Punk", "One More Time"),
            ),
            (
                ("Pitbull,\u{a0}Sensato", "Global Warming (feat. Sensato)"),
                ("Pitbull", "Global Warming"),
            ),
            (
                ("The Beatles", "Hey Jude - Remastered 2015"),
                ("The Beatles", "Hey Jude"),
            ),
            (
                ("Falling In Reverse", "God Is a Weapon"),
                ("Falling in Reverse & Marilyn Manson", "God Is A Weapon"),
            ),
        ] {
            assert!(
                same(&track(wanted.0, wanted.1), &track(found.0, found.1)),
                "{wanted:?}"
            );
        }
    }

    #[test]
    fn another_version_or_artist_is_another_track() {
        for (wanted, found) in [
            (("Air", "Sexy Boy (Remix)"), ("Air", "Sexy Boy")),
            (("Air", "Run"), ("Snow Patrol", "Run")),
            (("", "Run"), ("", "Run")),
        ] {
            assert!(
                !same(&track(wanted.0, wanted.1), &track(found.0, found.1)),
                "{wanted:?}"
            );
        }
    }

    #[test]
    fn a_video_names_its_artist_in_its_title_or_its_channel() {
        let pair = |title: &str, artist: &str| (title.to_string(), artist.to_string());
        assert_eq!(
            pair("Teardrop", "Massive Attack"),
            from_video("Massive Attack - Teardrop (Official Video)", "Virgin")
        );
        assert_eq!(
            pair("Aerodynamic", "Daft Punk"),
            from_video("Aerodynamic", "Daft Punk - Topic")
        );
        assert_eq!(
            pair("Sexy Boy - Radio Edit", "Air"),
            from_video("Sexy Boy - Radio Edit", "Air - Topic")
        );
        assert_eq!(
            pair("Love The Way You Lie", "Eminem"),
            from_video("Eminem ft. Rihanna - Love The Way You Lie", "EminemVEVO")
        );
    }
}
