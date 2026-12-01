use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const TORRENTS: &str = "/data/torrents";

pub trait Disk {
    fn in_library(&self, paths: &[String]) -> Option<bool>;
}

type Inode = (u64, u64);

pub struct Links {
    root: PathBuf,
    counts: OnceCell<Option<HashMap<Inode, u64>>>,
}

impl Links {
    pub fn new(root: &str) -> Links {
        Links {
            root: root.into(),
            counts: OnceCell::new(),
        }
    }

    fn counts(&self) -> Option<&HashMap<Inode, u64>> {
        self.counts
            .get_or_init(|| {
                let mut counts = HashMap::new();
                match walk(&self.root, &mut counts) {
                    Ok(()) => Some(counts),
                    Err(error) => {
                        println!("Cannot read {}: {error}", self.root.display());
                        None
                    }
                }
            })
            .as_ref()
    }
}

impl Disk for Links {
    fn in_library(&self, paths: &[String]) -> Option<bool> {
        let counts = self.counts()?;
        let mut seen = false;
        for path in paths {
            let Some((inode, links)) = inode_of(Path::new(path)) else {
                continue;
            };
            seen = true;
            if links > counts.get(&inode).copied().unwrap_or(0) {
                return Some(true);
            }
        }
        seen.then_some(false)
    }
}

fn walk(folder: &Path, counts: &mut HashMap<Inode, u64>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)?.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            let _ = walk(&entry.path(), counts);
        } else if kind.is_file()
            && let Some((inode, _)) = inode_of(&entry.path())
        {
            *counts.entry(inode).or_default() += 1;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn inode_of(path: &Path) -> Option<(Inode, u64)> {
    use std::os::unix::fs::MetadataExt;
    let found = std::fs::symlink_metadata(path).ok()?;
    found
        .is_file()
        .then(|| ((found.dev(), found.ino()), found.nlink()))
}

#[cfg(not(unix))]
fn inode_of(_path: &Path) -> Option<(Inode, u64)> {
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_file_counts_in_the_library_only_while_a_link_lives_outside_the_torrents() {
        let folder = tempfile::tempdir().unwrap();
        let torrents = folder.path().join("torrents");
        let media = folder.path().join("media");
        fs::create_dir_all(torrents.join("shows/Show")).unwrap();
        fs::create_dir_all(torrents.join("cross-seed/tracker")).unwrap();
        fs::create_dir_all(&media).unwrap();
        let imported = torrents.join("shows/Show/imported.mkv");
        let deleted = torrents.join("shows/Show/deleted.mkv");
        fs::write(&imported, "a").unwrap();
        fs::write(&deleted, "b").unwrap();
        fs::hard_link(&imported, media.join("imported.mkv")).unwrap();
        fs::hard_link(&deleted, torrents.join("cross-seed/tracker/deleted.mkv")).unwrap();
        let links = Links::new(torrents.to_str().unwrap());
        let text = |path: &Path| path.to_str().unwrap().to_string();
        assert_eq!(Some(true), links.in_library(&[text(&imported)]));
        assert_eq!(Some(false), links.in_library(&[text(&deleted)]));
        assert_eq!(
            Some(true),
            links.in_library(&[text(&deleted), text(&imported)])
        );
        assert_eq!(
            None,
            links.in_library(&[text(&torrents.join("shows/missing.mkv"))])
        );
    }
}
