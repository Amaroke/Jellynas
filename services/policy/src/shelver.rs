use std::error::Error;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const BOOKS: &str = "/data/media/books";
const MANGA: &str = "/data/media/manga";
const HELD: [&str; 2] = [
    "name=\"calibre:series\"",
    "property=\"belongs-to-collection\"",
];

type Outcome<T> = Result<T, Box<dyn Error>>;
type Archive = ZipArchive<BufReader<File>>;

fn files(root: &Path, extension: &str) -> Vec<PathBuf> {
    let mut found = vec![];
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => found.extend(files(&path, extension)),
            Ok(_) if path.extension() == Some(OsStr::new(extension)) => found.push(path),
            _ => {}
        }
    }
    found.sort();
    found
}

fn open(path: &Path) -> Outcome<Archive> {
    Ok(ZipArchive::new(BufReader::new(File::open(path)?))?)
}

fn text(archive: &mut Archive, name: &str) -> Outcome<String> {
    let mut text = String::new();
    archive.by_name(name)?.read_to_string(&mut text)?;
    Ok(text)
}

fn copy(path: &Path, temporary: &Path, name: &str, text: &str) -> Outcome<()> {
    let mut source = open(path)?;
    let mut target = ZipWriter::new(BufWriter::new(File::create(temporary)?));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut written = false;
    for index in 0..source.len() {
        let entry = source.by_index_raw(index)?;
        if entry.name()? == name {
            target.start_file(name, options)?;
            target.write_all(text.as_bytes())?;
            written = true;
        } else {
            target.raw_copy_file(entry)?;
        }
    }
    if !written {
        target.start_file(name, options)?;
        target.write_all(text.as_bytes())?;
    }
    target.finish()?.flush()?;
    Ok(())
}

fn rewrite(path: &Path, target: &Path, name: &str, text: &str) -> Outcome<()> {
    let file = path.file_name().ok_or("no file name")?.to_string_lossy();
    let temporary = path.with_file_name(format!(".{file}.shelver"));
    let done = copy(path, &temporary, name, text)
        .and_then(|()| fs::rename(&temporary, target).map_err(Into::into));
    if done.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    done
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn sidecar_series(text: &str) -> Outcome<Option<(String, String)>> {
    let tree = roxmltree::Document::parse(text)?;
    let value = |name: &str| {
        tree.descendants()
            .filter(|node| node.tag_name().name() == "meta")
            .filter(|node| node.attribute("name") == Some(name))
            .filter_map(|node| node.attribute("content"))
            .map(|content| content.trim().to_string())
            .next_back()
            .filter(|content| !content.is_empty())
    };
    Ok(value("calibre:series").zip(value("calibre:series_index")))
}

fn sort_key(series: &str, index: &str) -> String {
    let (whole, decimals) = index.split_once('.').unwrap_or((index, ""));
    match decimals.trim_end_matches('0') {
        "" => format!("{series} {whole:0>2}"),
        decimals => format!("{series} {whole:0>2}.{decimals}"),
    }
}

fn metadata_end(package: &str) -> Option<usize> {
    package.match_indices("</").map(|(at, _)| at).find(|at| {
        package[at + 2..]
            .split_once('>')
            .is_some_and(|(tag, _)| tag.rsplit(':').next() == Some("metadata"))
    })
}

fn shelve_book(path: &Path) -> Outcome<bool> {
    let sidecar = path.with_extension("opf");
    if !sidecar.exists() {
        return Ok(false);
    }
    let Some((series, index)) = sidecar_series(&fs::read_to_string(sidecar)?)? else {
        return Ok(false);
    };
    let mut book = open(path)?;
    let container = text(&mut book, "META-INF/container.xml")?;
    let inside = container
        .split_once("full-path=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(inside, _)| inside)
        .ok_or("no package in container.xml")?;
    let mut package = text(&mut book, inside)?;
    if HELD.iter().any(|held| package.contains(held)) {
        return Ok(false);
    }
    let end = metadata_end(&package).ok_or("no metadata in the package")?;
    let lines: String = [
        ("calibre:series", series.as_str()),
        ("calibre:series_index", &index),
        ("calibre:title_sort", &sort_key(&series, &index)),
    ]
    .iter()
    .map(|(name, value)| {
        format!(
            "    <meta name=\"{name}\" content=\"{}\"/>\n",
            escape(value)
        )
    })
    .collect();
    package.insert_str(end, &lines);
    drop(book);
    rewrite(path, path, inside, &package)?;
    Ok(true)
}

fn comic_info(series: &str, number: &str) -> String {
    let series = escape(series);
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <ComicInfo>\n  \
         <Title>Tome {number}</Title>\n  \
         <Series>{series}</Series>\n  \
         <Number>{number}</Number>\n  \
         <Volume>{number}</Volume>\n  \
         <LanguageISO>fr</LanguageISO>\n  \
         <Manga>Yes</Manga>\n\
         </ComicInfo>\n"
    )
}

fn volume_number(stem: &str) -> Option<(&str, Option<&str>)> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let (series, number) = stem.rsplit_once(char::is_whitespace)?;
    let (whole, decimals) = match number.split_once('.') {
        Some((whole, decimals)) => (whole, Some(decimals)),
        None => (number, None),
    };
    (!series.trim().is_empty() && digits(whole) && decimals.is_none_or(digits))
        .then_some((whole, decimals))
}

fn shelve_volume(path: &Path) -> Outcome<Option<PathBuf>> {
    let volume = open(path)?;
    if volume
        .file_names()
        .any(|name| name.is_ok_and(|name| name.eq_ignore_ascii_case("comicinfo.xml")))
    {
        return Ok(None);
    }
    drop(volume);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let Some((whole, decimals)) = volume_number(&stem) else {
        return Ok(None);
    };
    let series = path
        .parent()
        .and_then(Path::file_name)
        .ok_or("no series folder")?
        .to_string_lossy();
    let decimals = decimals.map(|text| format!(".{text}")).unwrap_or_default();
    let short = match whole.trim_start_matches('0') {
        "" => "0",
        short => short,
    };
    let number = format!("{short}{decimals}");
    let target = path.with_file_name(format!(
        "Tome {number} ({series}, #{whole:0>2}{decimals}).cbz"
    ));
    if target.exists() {
        return Ok(None);
    }
    rewrite(
        path,
        &target,
        "ComicInfo.xml",
        &comic_info(&series, &number),
    )?;
    fs::remove_file(path)?;
    Ok(Some(target))
}

fn each<T>(
    root: &Path,
    extension: &str,
    shelve: impl Fn(&Path) -> Outcome<T>,
) -> Vec<(PathBuf, T)> {
    files(root, extension)
        .into_iter()
        .filter_map(|path| match shelve(&path) {
            Ok(done) => Some((path, done)),
            Err(error) => {
                eprintln!("Cannot shelve {}: {error}", path.display());
                None
            }
        })
        .collect()
}

fn shelve_books(root: &Path) -> Vec<PathBuf> {
    each(root, "epub", shelve_book)
        .into_iter()
        .filter_map(|(path, done)| done.then_some(path))
        .collect()
}

fn shelve_manga(root: &Path) -> Vec<PathBuf> {
    each(root, "cbz", shelve_volume)
        .into_iter()
        .filter_map(|(_, filed)| filed)
        .collect()
}

pub fn shelve() {
    for path in shelve_books(Path::new(BOOKS)) {
        println!("Wrote the series inside {}", path.display());
    }
    for path in shelve_manga(Path::new(MANGA)) {
        println!("Filed {}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::{TempDir, tempdir};

    const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#;
    const SERIES: &str = r#"        <meta content="Dune" name="calibre:series"/>
        <meta content="1" name="calibre:series_index"/>
"#;

    fn package(extra: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Dune</dc:title>
{extra}  </metadata>
</package>
"#
        )
    }

    fn archive(path: &Path, entries: &[(&str, &str, CompressionMethod)]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut target = ZipWriter::new(File::create(path).unwrap());
        for (name, text, method) in entries {
            let options = SimpleFileOptions::default().compression_method(*method);
            target.start_file(*name, options).unwrap();
            target.write_all(text.as_bytes()).unwrap();
        }
        target.finish().unwrap();
    }

    fn epub(path: &Path, extra: &str) {
        let deflated = CompressionMethod::Deflated;
        archive(
            path,
            &[
                (
                    "mimetype",
                    "application/epub+zip",
                    CompressionMethod::Stored,
                ),
                ("META-INF/container.xml", CONTAINER, deflated),
                ("OEBPS/content.opf", &package(extra), deflated),
                ("OEBPS/text.xhtml", "<html/>", deflated),
            ],
        );
    }

    fn cbz(path: &Path, comic_info: Option<&str>) {
        let stored = CompressionMethod::Stored;
        let mut entries = vec![("001.jpg", "page", stored)];
        entries.extend(comic_info.map(|info| ("ComicInfo.xml", info, stored)));
        archive(path, &entries);
    }

    fn inside(path: &Path, name: &str) -> String {
        text(&mut open(path).unwrap(), name).unwrap()
    }

    fn book(name: &str, extra: &str, sidecar: Option<&str>) -> (TempDir, PathBuf) {
        let root = tempdir().unwrap();
        let path = root.path().join(name);
        epub(&path, extra);
        if let Some(extra) = sidecar {
            fs::write(path.with_extension("opf"), package(extra)).unwrap();
        }
        (root, path)
    }

    #[test]
    fn an_epub_without_series_gets_the_series_of_its_opf() {
        let (root, path) = book("Dune/Dune (Dune, #01).epub", "", Some(SERIES));
        assert_eq!(vec![path.clone()], shelve_books(root.path()));
        let package = inside(&path, "OEBPS/content.opf");
        for line in [
            r#"<meta name="calibre:series" content="Dune"/>"#,
            r#"<meta name="calibre:series_index" content="1"/>"#,
            r#"<meta name="calibre:title_sort" content="Dune 01"/>"#,
            "<dc:title>Dune</dc:title>",
        ] {
            assert!(package.contains(line), "{package}");
        }
        assert_eq!("<html/>", inside(&path, "OEBPS/text.xhtml"));
        let mut done = open(&path).unwrap();
        let first = done.by_index(0).unwrap();
        assert_eq!("mimetype", first.name().unwrap());
        assert_eq!(CompressionMethod::Stored, first.compression());
        drop(first);
        assert_eq!(4, done.len());
        assert!(path.with_extension("opf").exists());
        assert!(shelve_books(root.path()).is_empty());
    }

    #[test]
    fn an_epub_that_holds_its_series_is_left_alone() {
        let held = "    <meta name=\"calibre:series\" content=\"Dune\"/>\n";
        let (root, path) = book("Dune/Dune (Dune, #01).epub", held, Some(SERIES));
        let before = fs::read(&path).unwrap();
        assert!(shelve_books(root.path()).is_empty());
        assert_eq!(before, fs::read(&path).unwrap());
    }

    #[test]
    fn an_epub_without_series_anywhere_is_left_alone() {
        let (root, _) = book("L'Étranger/L'Étranger.epub", "", Some(""));
        assert!(shelve_books(root.path()).is_empty());
    }

    #[test]
    fn an_epub_without_opf_beside_it_is_left_alone() {
        let (root, _) = book("Dune/Dune.epub", "", None);
        assert!(shelve_books(root.path()).is_empty());
    }

    #[test]
    fn the_recycle_bin_is_skipped() {
        let (root, _) = book(".recycle/Dune/Dune.epub", "", Some(SERIES));
        assert!(shelve_books(root.path()).is_empty());
    }

    #[test]
    fn a_decimal_index_keeps_its_decimals_in_the_sort() {
        let series = SERIES.replace("content=\"1\"", "content=\"1.5\"");
        let (root, path) = book("Dune/Dune.epub", "", Some(&series));
        shelve_books(root.path());
        assert!(inside(&path, "OEBPS/content.opf").contains("content=\"Dune 01.5\""));
        assert_eq!("Dune 02", sort_key("Dune", "2.0"));
    }

    #[test]
    fn a_broken_epub_is_kept_and_does_not_stop_the_others() {
        let (root, path) = book("Dune/Dune.epub", "", Some(SERIES));
        let broken = root.path().join("Broken/Broken.epub");
        fs::create_dir_all(broken.parent().unwrap()).unwrap();
        fs::write(&broken, "half a file").unwrap();
        fs::write(broken.with_extension("opf"), package(SERIES)).unwrap();
        assert_eq!(vec![path], shelve_books(root.path()));
        assert_eq!("half a file", fs::read_to_string(&broken).unwrap());
    }

    #[test]
    fn a_volume_without_comic_info_is_filed_with_one() {
        let root = tempdir().unwrap();
        let volume = root.path().join("Naruto/Naruto 3.cbz");
        cbz(&volume, None);
        let filed = root.path().join("Naruto/Tome 3 (Naruto, #03).cbz");
        assert_eq!(vec![filed.clone()], shelve_manga(root.path()));
        assert!(!volume.exists());
        assert_eq!("page", inside(&filed, "001.jpg"));
        let info = inside(&filed, "ComicInfo.xml");
        for tag in [
            "<Title>Tome 3</Title>",
            "<Series>Naruto</Series>",
            "<Number>3</Number>",
            "<Volume>3</Volume>",
            "<LanguageISO>fr</LanguageISO>",
            "<Manga>Yes</Manga>",
        ] {
            assert!(info.contains(tag), "{info}");
        }
        assert_eq!(1, fs::read_dir(filed.parent().unwrap()).unwrap().count());
    }

    #[test]
    fn a_series_name_is_escaped_in_comic_info() {
        let root = tempdir().unwrap();
        cbz(&root.path().join("Tom & Jerry/Tom & Jerry 12.cbz"), None);
        shelve_manga(root.path());
        let filed = root
            .path()
            .join("Tom & Jerry/Tome 12 (Tom & Jerry, #12).cbz");
        assert!(inside(&filed, "ComicInfo.xml").contains("<Series>Tom &amp; Jerry</Series>"));
    }

    #[test]
    fn a_volume_with_comic_info_is_left_alone() {
        let root = tempdir().unwrap();
        let volume = root.path().join("Naruto/Naruto 43.cbz");
        cbz(
            &volume,
            Some("<ComicInfo><Series>Naruto</Series></ComicInfo>"),
        );
        let before = fs::read(&volume).unwrap();
        assert!(shelve_manga(root.path()).is_empty());
        assert_eq!(before, fs::read(&volume).unwrap());
    }

    #[test]
    fn a_name_without_a_number_is_left_alone() {
        let root = tempdir().unwrap();
        let volume = root.path().join("Naruto/Naruto.cbz");
        cbz(&volume, None);
        assert!(shelve_manga(root.path()).is_empty());
        assert!(volume.exists());
    }

    #[test]
    fn a_volume_is_never_filed_over_another() {
        let root = tempdir().unwrap();
        cbz(
            &root.path().join("Naruto/Tome 3 (Naruto, #03).cbz"),
            Some("<ComicInfo/>"),
        );
        let volume = root.path().join("Naruto/Naruto 3.cbz");
        cbz(&volume, None);
        assert!(shelve_manga(root.path()).is_empty());
        assert!(volume.exists());
    }

    #[test]
    fn the_number_of_a_volume_ends_its_name() {
        assert_eq!(Some(("003", None)), volume_number("Naruto 003"));
        assert_eq!(Some(("3", Some("5"))), volume_number("One Piece 3.5"));
        assert_eq!(None, volume_number("Naruto 3."));
        assert_eq!(None, volume_number("Naruto v3"));
        assert_eq!(None, volume_number(" 3"));
        assert_eq!(None, volume_number("3"));
    }
}
