use crate::api::{Api, fetch};
use crate::input::Input;
use crate::report::{Report, Severity, trimmed};
use claxon::frame::FrameReader;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const LIMIT: usize = 200;
const TAIL: usize = 1024 * 1024;
const RULES: u32 = 1;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum Problem {
    Id3BeforeFlac,
    PictureWithoutType,
    NotFlac,
    Truncated,
    FramesAfterAudio,
}

impl Problem {
    fn name(&self) -> &'static str {
        match self {
            Problem::Id3BeforeFlac => "ID3 tag before the FLAC stream",
            Problem::PictureWithoutType => "embedded picture without a type",
            Problem::NotFlac => "not a FLAC file",
            Problem::Truncated => "truncated metadata",
            Problem::FramesAfterAudio => "leftover frames after the audio",
        }
    }

    fn repairable(&self) -> bool {
        matches!(
            self,
            Problem::Id3BeforeFlac | Problem::PictureWithoutType | Problem::FramesAfterAudio
        )
    }
}

struct Block {
    kind: u8,
    body: Vec<u8>,
}

struct Flac {
    blocks: Vec<Block>,
    audio: usize,
}

fn id3_length(data: &[u8]) -> Option<usize> {
    if data.len() < 10 || &data[..3] != b"ID3" {
        return None;
    }
    let size = data[6..10]
        .iter()
        .fold(0usize, |size, byte| (size << 7) | usize::from(byte & 0x7f));
    let footer = if data[5] & 0x10 != 0 { 10 } else { 0 };
    Some(10 + size + footer)
}

fn parse(data: &[u8], start: usize) -> Result<Flac, Problem> {
    if data.get(start..start + 4) != Some(b"fLaC") {
        return Err(Problem::NotFlac);
    }
    let mut position = start + 4;
    let mut blocks = vec![];
    loop {
        let header = data.get(position..position + 4).ok_or(Problem::Truncated)?;
        let last = header[0] & 0x80 != 0;
        let length =
            usize::from(header[1]) << 16 | usize::from(header[2]) << 8 | usize::from(header[3]);
        let body = data
            .get(position + 4..position + 4 + length)
            .ok_or(Problem::Truncated)?;
        blocks.push(Block {
            kind: header[0] & 0x7f,
            body: body.to_vec(),
        });
        position += 4 + length;
        if last {
            return Ok(Flac {
                blocks,
                audio: position,
            });
        }
    }
}

fn word(body: &[u8], at: usize) -> Option<usize> {
    body.get(at..at + 4)
        .map(|bytes| u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
}

fn picture_type(body: &[u8]) -> Option<&'static [u8]> {
    let description = word(body, 8)?;
    let image = body.get(8 + 4 + description + 16 + 4..)?;
    if image.starts_with(&[0xff, 0xd8]) {
        Some(b"image/jpeg")
    } else if image.starts_with(b"\x89PNG") {
        Some(b"image/png")
    } else {
        None
    }
}

fn untyped(block: &Block) -> bool {
    block.kind == 6 && word(&block.body, 4) == Some(0)
}

fn samples(streaminfo: &[u8]) -> u64 {
    streaminfo
        .get(10..18)
        .and_then(|bytes| bytes.try_into().ok())
        .map_or(0, |bytes| u64::from_be_bytes(bytes) & 0xf_ffff_ffff)
}

fn frame(data: &[u8]) -> Option<(usize, u64, u64)> {
    let mut reader = FrameReader::new(Cursor::new(data));
    let block = reader.read_next_or_eof(vec![]).ok()??;
    let (time, duration) = (block.time(), u64::from(block.duration()));
    Some((reader.into_inner().position() as usize, time, duration))
}

fn sync(data: &[u8]) -> Option<usize> {
    data.windows(2)
        .position(|pair| pair[0] == 0xff && pair[1] & 0xfe == 0xf8)
}

fn leftover(audio: &[u8], total: u64) -> usize {
    let tail = &audio[audio.len().saturating_sub(TAIL)..];
    let mut from = 0;
    while let Some(offset) = sync(&tail[from..]) {
        let start = from + offset;
        let mut end = start;
        let mut played = None;
        while let Some((length, time, duration)) = frame(&tail[end..]) {
            end += length;
            let position = played.unwrap_or(time) + duration;
            if position == total {
                let rest = &tail[end..];
                return sync(rest).map_or(0, |_| rest.len());
            }
            played = Some(position);
        }
        from = end.max(start + 1);
    }
    0
}

#[cfg(test)]
fn problems(data: &[u8]) -> Vec<Problem> {
    let start = id3_length(data).unwrap_or(0);
    let flac = match parse(data, start) {
        Ok(flac) => flac,
        Err(problem) => return vec![problem],
    };
    let mut found = vec![];
    if start > 0 {
        found.push(Problem::Id3BeforeFlac);
    }
    if flac.blocks.iter().any(untyped) {
        found.push(Problem::PictureWithoutType);
    }
    if leftover(&data[flac.audio..], samples(&flac.blocks[0].body)) > 0 {
        found.push(Problem::FramesAfterAudio);
    }
    found
}

pub fn repaired(data: &[u8]) -> Option<Vec<u8>> {
    let start = id3_length(data).unwrap_or(0);
    let flac = parse(data, start).ok()?;
    let audio = &data[flac.audio..];
    let extra = leftover(audio, samples(&flac.blocks[0].body));
    let mut changed = start > 0 || extra > 0;
    let mut out = b"fLaC".to_vec();
    let count = flac.blocks.len();
    for (index, block) in flac.blocks.iter().enumerate() {
        let mut body = block.body.clone();
        if untyped(block) {
            let kind = picture_type(&body)?;
            let mut typed = body[..4].to_vec();
            typed.extend_from_slice(&(kind.len() as u32).to_be_bytes());
            typed.extend_from_slice(kind);
            typed.extend_from_slice(&body[8..]);
            body = typed;
            changed = true;
        }
        let last = if index + 1 == count { 0x80 } else { 0 };
        out.push(block.kind | last);
        out.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]);
        out.extend_from_slice(&body);
    }
    out.extend_from_slice(&audio[..audio.len() - extra]);
    changed.then_some(out)
}

fn flacs(root: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => flacs(&path, found),
            Ok(kind)
                if kind.is_file()
                    && path
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("flac")) =>
            {
                found.push(path)
            }
            _ => {}
        }
    }
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
struct Stamp {
    size: u64,
    modified_seconds: Option<u64>,
    modified_nanoseconds: Option<u32>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
struct CachedFile {
    stamp: Stamp,
    problems: Vec<Problem>,
}

#[derive(Default, Deserialize, PartialEq, Serialize)]
struct ScanCache {
    #[serde(default)]
    rules: u32,
    files: BTreeMap<String, CachedFile>,
}

fn stamp(path: &Path) -> io::Result<Stamp> {
    let metadata = fs::metadata(path)?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    Ok(Stamp {
        size: metadata.len(),
        modified_seconds: modified.map(|duration| duration.as_secs()),
        modified_nanoseconds: modified.map(|duration| duration.subsec_nanos()),
    })
}

fn read_cache(path: &Path) -> ScanCache {
    fs::read(path)
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .filter(|cache: &ScanCache| cache.rules == RULES)
        .unwrap_or_default()
}

fn write_cache(path: &Path, cache: &ScanCache) -> io::Result<()> {
    fs::write(path, serde_json::to_vec(cache)?)
}

struct Scan {
    broken: Vec<(PathBuf, Vec<Problem>)>,
    saved: io::Result<()>,
}

fn scan(root: &Path, cache_path: &Path) -> Scan {
    let cached = read_cache(cache_path);
    let mut paths = vec![];
    flacs(root, &mut paths);
    paths.sort();
    let mut files = BTreeMap::new();
    let mut broken = vec![];

    for path in paths {
        let Ok(stamp) = stamp(&path) else {
            continue;
        };
        let key = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        let Some(problems) = cached
            .files
            .get(&key)
            .filter(|file| file.stamp == stamp)
            .map(|file| file.problems.clone())
            .or_else(|| file_problems(&path).ok())
        else {
            continue;
        };
        files.insert(
            key,
            CachedFile {
                stamp,
                problems: problems.clone(),
            },
        );
        if !problems.is_empty() {
            broken.push((path, problems));
        }
    }

    let next = ScanCache {
        rules: RULES,
        files,
    };
    let saved = if next == cached {
        Ok(())
    } else {
        write_cache(cache_path, &next)
    };
    Scan { broken, saved }
}

fn exact(file: &mut fs::File, size: usize) -> io::Result<Option<Vec<u8>>> {
    let mut buffer = vec![0; size];
    match file.read_exact(&mut buffer) {
        Ok(()) => Ok(Some(buffer)),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        Err(error) => Err(error),
    }
}

fn file_problems(path: &Path) -> io::Result<Vec<Problem>> {
    let mut file = fs::File::open(path)?;
    let Some(head) = exact(&mut file, 10)? else {
        return Ok(vec![Problem::NotFlac]);
    };
    let start = id3_length(&head).unwrap_or(0);
    file.seek(SeekFrom::Start(start as u64))?;
    if exact(&mut file, 4)?.as_deref() != Some(b"fLaC") {
        return Ok(vec![Problem::NotFlac]);
    }
    let mut found = vec![];
    if start > 0 {
        found.push(Problem::Id3BeforeFlac);
    }
    let mut total = 0;
    loop {
        let Some(header) = exact(&mut file, 4)? else {
            return Ok(vec![Problem::Truncated]);
        };
        let length =
            usize::from(header[1]) << 16 | usize::from(header[2]) << 8 | usize::from(header[3]);
        let mut skipped = length;
        if header[0] & 0x7f == 0 {
            let Some(body) = exact(&mut file, length)? else {
                return Ok(vec![Problem::Truncated]);
            };
            total = samples(&body);
            skipped = 0;
        }
        if header[0] & 0x7f == 6 && length >= 8 {
            let Some(start) = exact(&mut file, 8)? else {
                return Ok(vec![Problem::Truncated]);
            };
            if word(&start, 4) == Some(0) && !found.contains(&Problem::PictureWithoutType) {
                found.push(Problem::PictureWithoutType);
            }
            skipped -= 8;
        }
        let next = file.stream_position()? + skipped as u64;
        if next > file.metadata()?.len() {
            return Ok(vec![Problem::Truncated]);
        }
        file.seek(SeekFrom::Start(next))?;
        if header[0] & 0x80 != 0 {
            let size = file.metadata()?.len();
            file.seek(SeekFrom::Start(next.max(size.saturating_sub(TAIL as u64))))?;
            let mut tail = vec![];
            file.read_to_end(&mut tail)?;
            if leftover(&tail, total) > 0 {
                found.push(Problem::FramesAfterAudio);
            }
            return Ok(found);
        }
    }
}

pub fn repair(root: &Path, cache_path: &Path) -> Result<Value, String> {
    let mut fixed = vec![];
    let mut left = vec![];
    let scan = scan(root, cache_path);
    for (path, found) in scan.broken {
        let shown = path.display().to_string();
        if !found.iter().all(Problem::repairable) {
            left.push(shown);
            continue;
        }
        let data = fs::read(&path).map_err(|error| format!("{shown}: {error}"))?;
        let Some(out) = repaired(&data) else {
            left.push(shown);
            continue;
        };
        let temporary = path.with_extension("flac.repair");
        fs::write(&temporary, &out).map_err(|error| format!("{shown}: {error}"))?;
        let permissions = fs::metadata(&path)
            .map_err(|error| format!("{shown}: {error}"))?
            .permissions();
        fs::set_permissions(&temporary, permissions)
            .map_err(|error| format!("{shown}: {error}"))?;
        fs::rename(&temporary, &path).map_err(|error| format!("{shown}: {error}"))?;
        fixed.push(shown);
    }
    Ok(json!({
        "repaired": fixed,
        "left": left,
        "historyError": scan.saved.err().map(|error| error.to_string()),
    }))
}

fn job(line: &str) -> Value {
    let fields: Vec<&str> = line.split('|').collect();
    let field = |index: usize| fields.get(index).copied().unwrap_or("");
    json!({
        "id": field(1),
        "artist": field(2),
        "track": field(3),
        "album": field(4),
        "format": field(5),
        "error": field(6),
    })
}

fn rows(input: &Input, state: &str) -> Vec<Value> {
    input
        .jobs
        .iter()
        .filter(|line| line.split('|').next() == Some(state))
        .map(|line| job(line))
        .collect()
}

fn lossy(input: &Input) -> Value {
    let found = rows(input, "lossy");
    let mut formats: BTreeMap<String, u64> = BTreeMap::new();
    for track in &found {
        let format = track["format"].as_str().unwrap_or_default().to_string();
        *formats.entry(format).or_default() += 1;
    }
    let mut fact = trimmed(&json!(found), LIMIT);
    fact["formats"] = json!(formats);
    fact
}

pub fn check(
    report: &mut Report,
    api: &impl Api,
    input: &Input,
    library: &Path,
    cache_path: &Path,
) {
    if let Some(status) = fetch(report, api, "/playlists/status") {
        let worker = &status["worker"]["settings"];
        if worker["paused"] == json!(true) {
            report.flag(
                Severity::High,
                "aurral",
                "The download worker of Aurral is paused",
            );
        }
        if status["slskd"]["configured"] != json!(true) {
            report.flag(
                Severity::High,
                "aurral",
                "slskd is not configured in Aurral",
            );
        }
        report.fact(
            "status",
            json!({
                "worker": worker,
                "stats": status["staticStats"],
                "reviewCount": status["reviewCount"],
            }),
        );
    }
    let failed = rows(input, "failed");
    if !failed.is_empty() {
        report.flag(
            Severity::Medium,
            "aurral",
            format!("{} tracks failed to download", failed.len()),
        );
    }
    report.fact("failed", trimmed(&json!(failed), LIMIT));
    report.fact("lossy", lossy(input));
    let scan = scan(library, cache_path);
    if let Err(error) = scan.saved {
        report.flag(
            Severity::High,
            "check",
            format!("The history of the checked tracks is not saved: {error}"),
        );
    }
    let broken: Vec<Value> = scan
        .broken
        .into_iter()
        .map(|(path, found)| {
            json!({
                "path": path.display().to_string(),
                "problems": found.iter().map(Problem::name).collect::<Vec<_>>(),
                "repairable": found.iter().all(Problem::repairable),
            })
        })
        .collect();
    if !broken.is_empty() {
        report.flag(
            Severity::High,
            "aurral",
            format!(
                "{} files of the Library cannot play in a browser",
                broken.len()
            ),
        );
    }
    report.fact("broken", json!(broken));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;

    fn block(kind: u8, last: bool, body: &[u8]) -> Vec<u8> {
        let mut out = vec![kind | if last { 0x80 } else { 0 }];
        out.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]);
        out.extend_from_slice(body);
        out
    }

    fn picture(kind: &[u8], image: &[u8]) -> Vec<u8> {
        let mut body = 3u32.to_be_bytes().to_vec();
        body.extend_from_slice(&(kind.len() as u32).to_be_bytes());
        body.extend_from_slice(kind);
        body.extend_from_slice(&0u32.to_be_bytes());
        body.extend_from_slice(&[0; 16]);
        body.extend_from_slice(&(image.len() as u32).to_be_bytes());
        body.extend_from_slice(image);
        body
    }

    fn flac(picture_kind: &[u8]) -> Vec<u8> {
        let mut out = b"fLaC".to_vec();
        out.extend(block(0, false, &[1; 34]));
        out.extend(block(
            6,
            true,
            &picture(picture_kind, &[0xff, 0xd8, 0xff, 0xe0]),
        ));
        out.extend_from_slice(b"AUDIO");
        out
    }

    fn id3(inner: &[u8]) -> Vec<u8> {
        let mut out = b"ID3\x04\x00\x00\x00\x00\x00\x03TAG".to_vec();
        out.extend_from_slice(inner);
        out
    }

    #[test]
    fn a_clean_file_has_no_problem() {
        assert!(problems(&flac(b"image/jpeg")).is_empty());
        assert_eq!(None, repaired(&flac(b"image/jpeg")));
    }

    #[test]
    fn cached_scan_reuses_clean_results_and_rescans_changed_files() {
        let root = std::env::temp_dir().join(format!("check-aurral-cache-{}", std::process::id()));
        let cache = root.join("cache.json");
        fs::create_dir_all(&root).unwrap();
        let track = root.join("track.flac");
        fs::write(&track, flac(b"image/jpeg")).unwrap();

        assert!(scan(&root, &cache).broken.is_empty());

        let modified = fs::metadata(&track).unwrap().modified().unwrap();
        let mut invalid = fs::read(&track).unwrap();
        invalid[0] = b'x';
        fs::write(&track, invalid).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&track)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(modified))
            .unwrap();
        assert!(scan(&root, &cache).broken.is_empty());

        fs::write(&track, flac(b"")).unwrap();
        assert_eq!(1, scan(&root, &cache).broken.len());

        fs::write(&track, flac(b"image/jpeg")).unwrap();
        assert!(scan(&root, &cache).broken.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_picture_without_type_gets_the_type_of_its_image() {
        let broken = flac(b"");
        assert_eq!(vec![Problem::PictureWithoutType], problems(&broken));
        assert_eq!(Some(flac(b"image/jpeg")), repaired(&broken));
    }

    #[test]
    fn an_id3_tag_before_the_stream_is_cut() {
        let broken = id3(&flac(b"image/jpeg"));
        assert_eq!(vec![Problem::Id3BeforeFlac], problems(&broken));
        assert_eq!(Some(flac(b"image/jpeg")), repaired(&broken));
    }

    fn crc(data: &[u8], width: u32, polynomial: u32) -> u32 {
        let top = 1 << (width - 1);
        data.iter().fold(0, |crc, byte| {
            (0..8).fold(crc ^ (u32::from(*byte) << (width - 8)), |crc, _| {
                let shifted = crc << 1;
                (if crc & top != 0 {
                    shifted ^ polynomial
                } else {
                    shifted
                }) & ((top << 1) - 1)
            })
        })
    }

    fn silence(number: u8, samples: u8) -> Vec<u8> {
        let mut out = vec![0xff, 0xf8, 0x69, 0x18, number, samples - 1];
        out.push(crc(&out, 8, 0x07) as u8);
        out.extend_from_slice(&[0; 6]);
        let check = crc(&out, 16, 0x8005) as u16;
        out.extend_from_slice(&check.to_be_bytes());
        out
    }

    fn song() -> Vec<u8> {
        let mut info = [0; 34];
        info[10..18].copy_from_slice(&(100u64 + 100 + 40).to_be_bytes());
        let mut out = b"fLaC".to_vec();
        out.extend(block(0, true, &info));
        out.extend(silence(0, 100));
        out.extend(silence(1, 100));
        out.extend(silence(2, 40));
        out
    }

    #[test]
    fn old_frames_left_after_the_audio_are_cut() {
        let mut stale = song();
        stale.extend_from_slice(b"junk");
        stale.extend(silence(1, 100));
        stale.extend_from_slice(&silence(2, 40)[..9]);
        assert_eq!(vec![Problem::FramesAfterAudio], problems(&stale));
        assert_eq!(Some(song()), repaired(&stale));
    }

    #[test]
    fn a_tag_after_the_audio_plays_and_is_left_alone() {
        let tagged = [song(), b"TAGThe title".to_vec()].concat();
        assert!(problems(&song()).is_empty());
        assert!(problems(&tagged).is_empty());
        assert_eq!(None, repaired(&tagged));
    }

    #[test]
    fn audio_with_a_damaged_frame_is_never_cut() {
        let mut damaged = song();
        let last = damaged.len() - 1;
        damaged[last] ^= 1;
        damaged.extend(silence(1, 100));
        assert_eq!(None, repaired(&damaged));
    }

    #[test]
    fn a_history_of_older_rules_is_dropped_and_an_unsaved_one_is_told() {
        let root = std::env::temp_dir().join(format!("check-aurral-rules-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a.flac"), flac(b"")).unwrap();
        let cache = root.join("cache.json");
        scan(&root, &cache).saved.unwrap();
        let mut old: Value = serde_json::from_slice(&fs::read(&cache).unwrap()).unwrap();
        old["rules"] = json!(0);
        old["files"]["a.flac"]["problems"] = json!([]);
        fs::write(&cache, old.to_string()).unwrap();
        assert_eq!(1, scan(&root, &cache).broken.len());
        let mut report = Report::default();
        let input = crate::input::parse("");
        let missing = root.join("missing/cache.json");
        check(&mut report, &Fake::new(&[]), &input, &root, &missing);
        assert!(report.flagged(Severity::High, "history of the checked tracks"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn both_problems_are_repaired_at_once() {
        let broken = id3(&flac(b""));
        assert_eq!(Some(flac(b"image/jpeg")), repaired(&broken));
    }

    #[test]
    fn another_format_is_reported_and_left_alone() {
        let mp3 = id3(b"\xff\xfbAUDIO");
        assert_eq!(vec![Problem::NotFlac], problems(&mp3));
        assert_eq!(None, repaired(&mp3));
    }

    #[test]
    fn cut_metadata_is_truncated() {
        let mut short = b"fLaC".to_vec();
        short.extend_from_slice(&[0x80, 0, 0, 34, 1, 2]);
        assert_eq!(vec![Problem::Truncated], problems(&short));
    }

    #[test]
    fn repair_rewrites_only_the_broken_files() {
        let root = std::env::temp_dir().join(format!("check-aurral-{}", std::process::id()));
        let album = root.join("Artist/Album");
        fs::create_dir_all(&album).unwrap();
        fs::write(album.join("01.flac"), flac(b"")).unwrap();
        fs::write(album.join("02.flac"), flac(b"image/jpeg")).unwrap();
        fs::write(album.join("03.flac"), id3(b"\xff\xfb")).unwrap();
        let cache = root.join("cache.json");
        let out = repair(&root, &cache).unwrap();
        assert_eq!(1, out["repaired"].as_array().unwrap().len());
        assert_eq!(1, out["left"].as_array().unwrap().len());
        assert_eq!(
            flac(b"image/jpeg"),
            fs::read(album.join("01.flac")).unwrap()
        );
        assert_eq!(1, scan(&root, &cache).broken.len());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reading_a_file_finds_what_parsing_it_finds() {
        let root = std::env::temp_dir().join(format!("check-aurral-read-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let mut cut = flac(b"");
        cut.truncate(20);
        let cases = [
            flac(b"image/jpeg"),
            flac(b""),
            id3(&flac(b"")),
            id3(b"\xff\xfbAUDIO"),
            cut,
            song(),
            [song(), silence(1, 100)].concat(),
        ];
        for (index, data) in cases.iter().enumerate() {
            let path = root.join(format!("{index}.flac"));
            fs::write(&path, data).unwrap();
            assert_eq!(
                problems(data),
                file_problems(&path).unwrap(),
                "case {index}"
            );
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn failed_tracks_and_broken_files_are_flagged() {
        let root = std::env::temp_dir().join(format!("check-aurral-report-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a.flac"), flac(b"")).unwrap();
        let api = Fake::new(&[(
            "/playlists/status",
            json!({"worker": {"settings": {"paused": false}}, "slskd": {"configured": true}, "staticStats": {"failed": 1}}),
        )]);
        let input = crate::input::parse(
            "job|aurral|failed|j1|Artist|Song|Album||no match\njob|aurral|lossy|j2|Artist|Other|Album|mp3|\n",
        );
        let mut report = Report::default();
        check(&mut report, &api, &input, &root, &root.join("cache.json"));
        assert!(report.flagged(Severity::Medium, "1 tracks failed"));
        assert!(report.flagged(Severity::High, "1 files of the Library"));
        assert_eq!(report.facts["failed"]["items"][0]["track"], "Song");
        assert_eq!(report.facts["lossy"]["items"][0]["format"], "mp3");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_lossy_tracks_count_by_format_past_the_limit() {
        let lines: String = (0..LIMIT + 5)
            .map(|index| {
                let format = if index % 3 == 0 { "m4a" } else { "mp3" };
                format!("job|aurral|lossy|j{index}|Artist|Song {index}|Album|{format}|\n")
            })
            .collect();
        let found = lossy(&crate::input::parse(&lines));
        assert_eq!(LIMIT, found["items"].as_array().map_or(0, Vec::len));
        let all = LIMIT as u64 + 5;
        let m4a = all.div_ceil(3);
        assert_eq!(json!({"m4a": m4a, "mp3": all - m4a}), found["formats"]);
    }
}
