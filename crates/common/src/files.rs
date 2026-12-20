use std::path::Path;
use std::{fs, io};

pub fn replace(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    let mut name = path
        .file_name()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?
        .to_os_string();
    name.push(".tmp");
    let written = path.with_file_name(name);
    fs::write(&written, contents)?;
    fs::rename(&written, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replaced_file_holds_the_new_contents_and_leaves_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        replace(&path, "a longer first version").unwrap();
        replace(&path, "second").unwrap();
        assert_eq!("second", fs::read_to_string(&path).unwrap());
        assert_eq!(1, fs::read_dir(folder.path()).unwrap().count());
    }

    #[test]
    fn a_write_that_fails_keeps_the_former_contents() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        replace(&path, "kept").unwrap();
        fs::create_dir(folder.path().join("state.json.tmp")).unwrap();
        assert!(replace(&path, "lost").is_err());
        assert_eq!("kept", fs::read_to_string(&path).unwrap());
    }

    #[test]
    fn a_path_without_a_file_name_is_refused() {
        assert!(replace(Path::new("/"), "x").is_err());
    }
}
