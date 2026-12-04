use crate::aurral::{Found, items, text};
use crate::links::POPULAR;
use crate::matching::from_video;
use crate::player::{Source, Track};
use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::process::Command;

const TIMEOUT: Duration = Duration::from_secs(90);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const FORMAT: &str = "bestaudio[ext=webm]/bestaudio[ext=m4a]/bestaudio";
const VIDEO: &str = "https://www.youtube.com/watch?v=";

pub struct Audio {
    pub id: String,
    pub url: String,
    pub size: Option<u64>,
    pub headers: Vec<(String, String)>,
}

async fn run(args: &[&str], target: &str) -> Result<Value, String> {
    let output = Command::new("yt-dlp")
        .args([
            "--ignore-config",
            "--no-cache-dir",
            "--no-warnings",
            "--js-runtimes",
            "node",
        ])
        .args(args)
        .args(["--", target])
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(TIMEOUT, output)
        .await
        .map_err(|_| "yt-dlp took too long")?
        .map_err(|error| format!("cannot run yt-dlp: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().into());
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "YouTube has no such track".into())
}

async fn single(target: &str) -> Result<Value, String> {
    run(&["--no-playlist", "-j", "-f", FORMAT], target).await
}

fn track(entry: &Value) -> Track {
    let channel = ["channel", "uploader"]
        .map(|key| text(entry, key))
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or_default();
    let (title, artist) = from_video(&text(entry, "title"), &channel);
    Track {
        title,
        artist,
        album: String::new(),
        source: Source::YouTube(text(entry, "id")),
    }
}

pub async fn video(id: &str) -> Result<Found, String> {
    let track = track(&single(&format!("{VIDEO}{id}")).await?);
    Ok(Found {
        name: track.label(),
        tracks: vec![track],
    })
}

pub async fn list(id: &str) -> Result<Found, String> {
    let url = if id.starts_with("MPREb_") {
        format!("https://music.youtube.com/browse/{id}")
    } else {
        format!("https://www.youtube.com/playlist?list={id}")
    };
    let list = run(&["--flat-playlist", "-J"], &url).await?;
    Ok(Found {
        name: text(&list, "title"),
        tracks: items(&list, "entries").iter().map(track).collect(),
    })
}

fn artist(channel: &str) -> &str {
    channel.strip_suffix(" - Topic").unwrap_or(channel)
}

fn most_viewed(found: &Value, name: &str) -> Vec<Track> {
    let mut videos: Vec<&Value> = items(found, "entries")
        .iter()
        .filter(|video| artist(&text(video, "channel")).to_lowercase() == name.to_lowercase())
        .collect();
    videos.sort_by_key(|video| std::cmp::Reverse(video["view_count"].as_u64()));
    videos.into_iter().map(track).collect()
}

pub async fn channel(path: &str) -> Result<Found, String> {
    let url = format!("https://www.youtube.com/{path}");
    let about = run(&["--flat-playlist", "-J", "--playlist-items", "0"], &url).await?;
    let channel = text(&about, "channel");
    let name = artist(&channel).to_string();
    let id = text(&about, "channel_id");
    let popular = format!(
        "https://www.youtube.com/playlist?list=UULP{}",
        id.strip_prefix("UC").unwrap_or(&id)
    );
    let last = POPULAR.to_string();
    let args = ["--flat-playlist", "-J", "--playlist-end", &last];
    let tracks = match run(&args, &popular).await {
        Ok(list) => items(&list, "entries").iter().map(track).collect(),
        Err(_) => {
            let search = format!("ytsearch{POPULAR}:{name}");
            most_viewed(&run(&["--flat-playlist", "-J"], &search).await?, &name)
        }
    };
    Ok(Found { name, tracks })
}

fn audio_of(found: &Value) -> Audio {
    Audio {
        id: text(found, "id"),
        url: text(found, "url"),
        size: found["filesize"].as_u64(),
        headers: found["http_headers"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.into())))
            .collect(),
    }
}

fn wait(found: &Value, now: Duration) -> Duration {
    let opens = Duration::from_secs(found["available_at"].as_u64().unwrap_or_default());
    opens.saturating_sub(now).min(LONGEST_WAIT)
}

pub async fn audio(track: &Track) -> Result<Audio, String> {
    let target = match &track.source {
        Source::YouTube(id) => format!("{VIDEO}{id}"),
        _ => format!("ytsearch1:{}", track.label()),
    };
    let found = single(&target).await?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    tokio::time::sleep(wait(&found, now)).await;
    Ok(audio_of(&found))
}

pub fn thumbnail(id: &str) -> String {
    format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_video_becomes_a_track() {
        let found = track(&json!({
            "id": "abc", "title": "Air - Sexy Boy (Official Video)", "channel": null, "uploader": "x"
        }));
        assert_eq!("Air - Sexy Boy", found.label());
        assert_eq!(Source::YouTube("abc".into()), found.source);
    }

    #[test]
    fn a_channel_without_a_popular_list_gives_its_most_viewed_videos() {
        let found = json!({"entries": [
            {"id": "a", "title": "Numb", "channel": "Linkin Park", "view_count": 1},
            {"id": "b", "title": "Faint", "channel": "Someone", "view_count": 9},
            {"id": "c", "title": "Lost", "channel": "Linkin Park - Topic", "view_count": 5},
        ]});
        let titles: Vec<String> = most_viewed(&found, "linkin park")
            .into_iter()
            .map(|track| track.title)
            .collect();
        assert_eq!(vec!["Lost", "Numb"], titles);
    }

    #[test]
    fn the_audio_waits_until_youtube_opens_it() {
        let now = Duration::from_secs(100);
        assert_eq!(
            Duration::from_secs(14),
            wait(&json!({"available_at": 114}), now)
        );
        assert_eq!(Duration::ZERO, wait(&json!({"available_at": 98}), now));
        assert_eq!(Duration::ZERO, wait(&json!({}), now));
        assert_eq!(LONGEST_WAIT, wait(&json!({"available_at": 9000}), now));
    }

    #[test]
    fn the_audio_keeps_its_headers_and_size() {
        let found = audio_of(&json!({
            "id": "abc", "url": "https://x/y", "filesize": 12, "http_headers": {"Accept": "*/*"}
        }));
        assert_eq!(
            ("abc", "https://x/y", Some(12)),
            (found.id.as_str(), found.url.as_str(), found.size)
        );
        assert_eq!(
            vec![("Accept".to_string(), "*/*".to_string())],
            found.headers
        );
    }
}
