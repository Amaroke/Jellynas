use crate::nas::Leftover;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const ARCHIVES: [&str; 3] = ["cbz", "epub", "zip"];
const METADATA: [&str; 5] = ["opf", "ncx", "comicinfo.xml", "container.xml", "mimetype"];
const EMPTIED_ALONE: [&str; 2] = ["movies", "shows"];
const END: [u8; 4] = [0x50, 0x4b, 5, 6];
const ENTRY: [u8; 4] = [0x50, 0x4b, 1, 2];
const END_SIZE: usize = 22;
const ENTRY_SIZE: usize = 46;
const LONGEST_COMMENT: u64 = 65_535;

type Content = HashSet<(u32, u32)>;

fn extension(path: &Path) -> String {
    path.extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn short(bytes: &[u8], at: usize) -> Option<usize> {
    let pair = bytes.get(at..at + 2)?;
    Some(u16::from_le_bytes(pair.try_into().ok()?) as usize)
}

fn long(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes(four.try_into().ok()?))
}

fn content(path: &Path) -> Option<Content> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let tail = length.min(LONGEST_COMMENT + END_SIZE as u64);
    file.seek(SeekFrom::Start(length - tail)).ok()?;
    let mut end = vec![];
    file.read_to_end(&mut end).ok()?;
    let at = end.windows(END.len()).rposition(|window| window == END)?;
    let count = short(&end, at + 10)?;
    let size = long(&end, at + 12)?;
    let offset = long(&end, at + 16)?;
    if u64::from(offset) + u64::from(size) > length {
        return None;
    }
    file.seek(SeekFrom::Start(offset.into())).ok()?;
    let mut directory = vec![0; size as usize];
    file.read_exact(&mut directory).ok()?;
    let mut found = Content::new();
    let mut at = 0;
    for _ in 0..count {
        if directory.get(at..at + 4)? != ENTRY {
            return None;
        }
        let name_length = short(&directory, at + 28)?;
        let name = directory.get(at + ENTRY_SIZE..at + ENTRY_SIZE + name_length)?;
        let name = String::from_utf8_lossy(name).to_lowercase();
        let file = name.rsplit('/').next().unwrap_or_default();
        let described = METADATA.iter().any(|end| file.ends_with(end));
        if !file.is_empty() && !file.starts_with("cover") && !described {
            found.insert((long(&directory, at + 16)?, long(&directory, at + 24)?));
        }
        at += ENTRY_SIZE + name_length + short(&directory, at + 30)? + short(&directory, at + 32)?;
    }
    Some(found)
}

fn archives(folder: &Path, skipped: &dyn Fn(&str) -> bool, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => {
                if !skipped(&entry.file_name().to_string_lossy()) {
                    archives(&path, skipped, found);
                }
            }
            Ok(kind) if kind.is_file() && ARCHIVES.contains(&extension(&path).as_str()) => {
                found.push(path);
            }
            _ => {}
        }
    }
}

fn bins(media: &Path) -> Vec<PathBuf> {
    let folders = |parent: &Path| -> Vec<PathBuf> {
        fs::read_dir(parent)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.path())
            .collect()
    };
    let mut parents = vec![media.to_path_buf()];
    parents.extend(
        folders(media)
            .into_iter()
            .filter(|folder| !EMPTIED_ALONE.iter().any(|name| folder.ends_with(name))),
    );
    parents.extend(folders(&media.join("private")));
    parents
        .iter()
        .flat_map(|parent| folders(parent))
        .filter(|folder| {
            folder
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(".recycle"))
        })
        .collect()
}

pub fn leftovers(media: &Path) -> Vec<Leftover> {
    let mut spare = vec![];
    for bin in bins(media) {
        let mut thrown = vec![];
        archives(&bin, &|_| false, &mut thrown);
        let Some(parent) = bin.parent().filter(|_| !thrown.is_empty()) else {
            continue;
        };
        let shared = parent == media;
        let mut kept = vec![];
        archives(
            parent,
            &|name| name.starts_with('.') || (shared && name == "private"),
            &mut kept,
        );
        let kept: Vec<Content> = kept.iter().filter_map(|path| content(path)).collect();
        for path in thrown {
            let held = content(&path).is_some_and(|pages| {
                !pages.is_empty() && kept.iter().any(|other| pages.is_subset(other))
            });
            if held && let Some(text) = path.to_str().filter(|text| !text.contains('\n')) {
                spare.push(Leftover {
                    bytes: fs::metadata(&path).map_or(0, |metadata| metadata.len()),
                    path: text.into(),
                });
            }
        }
    }
    spare
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip(entries: &[(&str, u32)]) -> Vec<u8> {
        let mut directory = vec![];
        for (name, crc) in entries {
            let mut entry = vec![0; ENTRY_SIZE];
            entry[..4].copy_from_slice(&ENTRY);
            entry[16..20].copy_from_slice(&crc.to_le_bytes());
            entry[24..28].copy_from_slice(&9u32.to_le_bytes());
            entry[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
            directory.extend(entry);
            directory.extend(name.as_bytes());
        }
        let mut end = vec![0; END_SIZE];
        end[..4].copy_from_slice(&END);
        end[10..12].copy_from_slice(&(entries.len() as u16).to_le_bytes());
        end[12..16].copy_from_slice(&(directory.len() as u32).to_le_bytes());
        directory.extend(end);
        directory
    }

    fn found(name: &str, files: &[(&str, Vec<u8>)]) -> Vec<String> {
        let root =
            std::env::temp_dir().join(format!("check-recycled-{name}-{}", std::process::id()));
        for (path, bytes) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        let out = leftovers(&root)
            .into_iter()
            .map(|item| {
                let path = Path::new(&item.path).strip_prefix(&root).unwrap();
                path.to_str().unwrap().replace('\\', "/")
            })
            .collect();
        fs::remove_dir_all(&root).unwrap();
        out
    }

    #[test]
    fn a_volume_the_library_holds_under_another_name_is_spare() {
        let old = zip(&[("1.jpg", 1), ("2.jpg", 2)]);
        let new = zip(&[("a/1.jpg", 1), ("a/2.jpg", 2), ("ComicInfo.xml", 3)]);
        let spare = found(
            "held",
            &[
                (".recycle-originals/manga/One.cbz", old),
                ("manga/One/One (#1).cbz", new),
            ],
        );
        assert_eq!(vec![".recycle-originals/manga/One.cbz"], spare);
    }

    #[test]
    fn a_volume_with_a_page_the_library_lacks_stays() {
        let old = zip(&[("1.jpg", 1), ("2.jpg", 2)]);
        let new = zip(&[("1.jpg", 1)]);
        let files = [("manga/.recycle/One.cbz", old), ("manga/One.cbz", new)];
        assert!(found("page", &files).is_empty());
    }

    #[test]
    fn a_book_with_another_cover_is_spare() {
        let old = zip(&[("text.xhtml", 1), ("Cover.jpg", 2)]);
        let new = zip(&[("text.xhtml", 1), ("Cover.jpg", 3)]);
        let files = [
            ("private/me/.recycle/A.epub", old),
            ("private/me/books/B.epub", new),
        ];
        assert_eq!(1, found("cover", &files).len());
    }

    #[test]
    fn a_book_is_compared_by_its_text_and_not_its_pictures() {
        let old = zip(&[("1.htm", 1), ("logo.png", 2), ("Undercover.png", 4)]);
        let new = zip(&[("1.htm", 3), ("logo.png", 2)]);
        let files = [("books/.recycle/A.epub", old), ("books/B.epub", new)];
        assert!(found("text", &files).is_empty());
    }

    #[test]
    fn a_private_copy_does_not_stand_for_the_shared_library() {
        let book = zip(&[("text.xhtml", 1)]);
        let files = [
            (".recycle-originals/A.epub", book.clone()),
            ("private/me/books/A.epub", book),
        ];
        assert!(found("private", &files).is_empty());
    }

    #[test]
    fn unreadable_and_empty_files_stay() {
        let files = [
            ("manga/.recycle/a.cbz", b"not a zip".to_vec()),
            ("manga/.recycle/b.cbz", zip(&[("ComicInfo.xml", 1)])),
            ("manga/.recycle/c.mkv", vec![1]),
            ("manga/a.cbz", zip(&[("1.jpg", 1)])),
        ];
        assert!(found("broken", &files).is_empty());
    }

    #[test]
    fn the_bins_radarr_and_sonarr_empty_are_left_to_them() {
        let pages = zip(&[("1.jpg", 1)]);
        let files = [
            ("shows/.recycle/a.cbz", pages.clone()),
            ("shows/a.cbz", pages),
        ];
        assert!(found("arr", &files).is_empty());
    }
}
