use crate::compose::{all_services, doco_cd, re, read, root, service_blocks};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

fn files() -> BTreeSet<String> {
    let output = Command::new("git")
        .args(["ls-files", "-z", "--cached", "--others"])
        .arg("--exclude-standard")
        .current_dir(root())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .split('\0')
        .filter(|path| !path.is_empty() && root().join(path).is_file())
        .map(str::to_string)
        .collect()
}

fn markdown() -> BTreeMap<String, String> {
    files()
        .into_iter()
        .filter(|path| path.ends_with(".md"))
        .map(|path| {
            let text = read(&root().join(&path));
            (path, text)
        })
        .collect()
}

fn is_for_readers(path: &str) -> bool {
    path == "README.md"
        || path.starts_with("docs/")
            && !path.starts_with("docs/agents/")
            && !path.starts_with("docs/adr/")
}

fn is_known(name: &str, known: &BTreeSet<String>) -> bool {
    let name = re(r"^TRACKER_(?:N|\d+)(_|$)").replace(name, "TRACKER_1_");
    known.contains(name.as_ref())
        || name.ends_with('_') && known.iter().any(|known| known.starts_with(name.as_ref()))
}

fn resolve(page: &str, link: &str) -> Option<String> {
    let (from, link) = match link.strip_prefix('/') {
        Some(link) => (Path::new(""), link),
        None => (Path::new(page).parent().unwrap(), link),
    };
    let mut path = PathBuf::new();
    for part in from.join(link).components() {
        match part {
            Component::ParentDir => {
                if !path.pop() {
                    return None;
                }
            }
            Component::Normal(part) => path.push(part),
            _ => {}
        }
    }
    Some(path.to_str().unwrap().replace('\\', "/"))
}

fn without_code_blocks(text: &str) -> String {
    let mut fence: Option<String> = None;
    let mut kept = String::new();
    for line in text.lines() {
        let start = line.trim_start();
        let mark: String = start
            .chars()
            .take_while(|&mark| start.starts_with(mark))
            .collect();
        let is_fence = mark.starts_with("```") || mark.starts_with("~~~");
        match &fence {
            Some(open) => {
                if mark.starts_with(open) && start.trim_end() == mark {
                    fence = None;
                }
            }
            None if is_fence => fence = Some(mark),
            None => {
                kept.push_str(line);
                kept.push('\n');
            }
        }
    }
    kept
}

fn links(text: &str) -> Vec<String> {
    let text = without_code_blocks(text);
    let text = re(r"`[^`]+`").replace_all(&text, "");
    re(concat!(
        r#"\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)"#,
        r#"|\b(?:src|srcset|href)="([^"]+)""#,
        r"|(?m:^ {0,3}\[[^\]]+\]:\s+<?([^\s>]+))",
    ))
    .captures_iter(&text)
    .map(|found| {
        let link = found.iter().skip(1).flatten().next().unwrap();
        link.as_str().to_string()
    })
    .collect()
}

fn anchors(text: &str) -> BTreeSet<String> {
    let text = without_code_blocks(text);
    let link = re(r"\[([^\]]*)\]\([^)]*\)");
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut found: BTreeSet<String> = re(r#"<a (?:id|name)="([^"]+)""#)
        .captures_iter(&text)
        .map(|found| found[1].to_string())
        .collect();
    for heading in re(r"(?m)^#{1,6} +(.+?)(?: +#+)? *$").captures_iter(&text) {
        let slug: String = link
            .replace_all(&heading[1], "$1")
            .to_lowercase()
            .chars()
            .filter(|&c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
            .map(|c| if c == ' ' { '-' } else { c })
            .collect();
        let times = seen.entry(slug.clone()).or_default();
        found.insert(match *times {
            0 => slug,
            times => format!("{slug}-{times}"),
        });
        *times += 1;
    }
    found
}

#[test]
fn a_link_resolves_from_the_folder_of_its_page() {
    assert_eq!(
        Some("docs/install/1-host.md".to_string()),
        resolve("docs/modules/ratio.md", "../install/1-host.md")
    );
    assert_eq!(None, resolve("README.md", "../outside.md"));
}

#[test]
fn the_links_of_code_are_left_out() {
    let text = "[a](a.md) `[b](b.md)`\n\n```md\n[c](c.md)\n```\n\n\
                <img src=\"d.png\">\n\n[e]: e.md\n";
    assert_eq!(vec!["a.md", "d.png", "e.md"], links(text));
}

#[test]
fn the_anchors_follow_the_headings_as_github_does() {
    let text = "# The `.env` file\n\n## Set it up\n\n## Set it up\n\n\
                ```sh\n# no heading\n```\n\n## [Radarr](#x) & Sonarr\n";
    assert_eq!(
        ["radarr--sonarr", "set-it-up", "set-it-up-1", "the-env-file"]
            .map(str::to_string)
            .into_iter()
            .collect::<BTreeSet<_>>(),
        anchors(text)
    );
}

#[test]
fn every_relative_link_and_anchor_leads_somewhere() {
    let files = files();
    let pages = markdown();
    let mut dead = Vec::new();
    for (page, text) in &pages {
        for link in links(text) {
            if re(r"^([a-z][a-z0-9+.-]*:|//)").is_match(&link) {
                continue;
            }
            let (path, anchor) = link.split_once('#').unwrap_or((&link, ""));
            let target = if path.is_empty() {
                Some(page.clone())
            } else {
                resolve(page, path)
            };
            let leads = target.is_some_and(|target| {
                let folder = format!("{target}/");
                let exists = target.is_empty()
                    || files.contains(&target)
                    || files.iter().any(|file| file.starts_with(&folder));
                exists
                    && (anchor.is_empty()
                        || pages
                            .get(&target)
                            .is_none_or(|text| anchors(text).contains(anchor)))
            });
            if !leads {
                dead.push(format!("{page}: {link}"));
            }
        }
    }
    assert!(dead.is_empty(), "dead links: {dead:#?}");
}

#[test]
fn every_service_appears_in_the_docs() {
    let docs: String = markdown()
        .into_iter()
        .filter(|(path, _)| is_for_readers(path))
        .map(|(_, text)| text.to_lowercase() + "\n")
        .collect();
    let mut services = all_services();
    services.extend(service_blocks(&doco_cd()));
    let missing: Vec<&String> = services
        .keys()
        .filter(|service| !re(&format!(r"(^|[^a-z0-9_-]){service}($|[^a-z0-9_-])")).is_match(&docs))
        .collect();
    assert!(missing.is_empty(), "services out of the docs: {missing:?}");
}

#[test]
fn a_name_that_ends_open_stands_for_its_family() {
    let known = ["TRACKER_1_URL", "BACKUP_KEY"].map(str::to_string).into();
    for name in ["TRACKER_1_URL", "TRACKER_2_URL", "TRACKER_N_", "TRACKER_1"] {
        assert!(is_known(name, &known), "{name}");
    }
    for name in ["TRACKER_1_GONE", "BACKUP", "BACKUP_KEYS", "BACKUP_OLD_"] {
        assert!(!is_known(name, &known), "{name}");
    }
}

#[test]
fn every_variable_the_docs_name_exists() {
    let variable = re(r"\b[A-Z][A-Z0-9]*_[A-Z0-9_]*\b");
    let names = |text: &str| -> BTreeSet<String> {
        variable
            .find_iter(text)
            .map(|found| found.as_str().to_string())
            .collect()
    };
    let known: BTreeSet<String> = files()
        .iter()
        .filter(|path| !path.ends_with(".md") && !path.starts_with("tests/"))
        .filter_map(|path| fs::read_to_string(root().join(path)).ok())
        .flat_map(|text| names(&text))
        .collect();
    let mut unknown = Vec::new();
    for (page, text) in markdown() {
        for name in names(&text) {
            if !is_known(&name, &known) {
                unknown.push(format!("{page}: {name}"));
            }
        }
    }
    assert!(unknown.is_empty(), "unknown variables: {unknown:#?}");
}
