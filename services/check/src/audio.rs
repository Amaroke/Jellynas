use crate::report::{Report, Severity};
use std::collections::BTreeMap;

const FRENCH: [&str; 3] = ["fre", "fra", "fr"];

fn quebec(title: &str) -> bool {
    let title = title.to_lowercase();
    title.contains("vfq") || title.contains("québec") || title.contains("quebec")
}

pub fn quebec_only(report: &mut Report, source: &str, streams: &[String]) {
    let mut files: BTreeMap<&str, (bool, bool)> = BTreeMap::new();
    for line in streams {
        let mut parts = line.rsplitn(3, '|');
        let (Some(title), Some(language), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let language = language.split('-').next().unwrap_or("").to_lowercase();
        if !FRENCH.contains(&language.as_str()) {
            continue;
        }
        let file = files.entry(path).or_default();
        if quebec(title) {
            file.0 = true;
        } else {
            file.1 = true;
        }
    }
    for (path, _) in files.iter().filter(|(_, (vfq, other))| *vfq && !*other) {
        report.flag(
            Severity::Medium,
            source,
            format!("{path} has VFQ as its only French audio"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flagged(streams: &[&str]) -> Report {
        let streams: Vec<String> = streams.iter().map(|line| (*line).to_string()).collect();
        let mut report = Report::default();
        quebec_only(&mut report, "radarr", &streams);
        report
    }

    #[test]
    fn a_file_whose_only_french_track_is_vfq_is_flagged() {
        let report = flagged(&["/m/a.mkv|fre|VFQ", "/m/a.mkv|eng|US"]);
        assert!(report.flagged(
            Severity::Medium,
            "/m/a.mkv has VFQ as its only French audio"
        ));
    }

    #[test]
    fn a_file_with_vff_next_to_vfq_is_not_flagged() {
        let report = flagged(&[
            "/m/b.mkv|fre|VFQ AAC 2.0",
            "/m/b.mkv|fre|VFF",
            "/m/b.mkv|eng|",
        ]);
        assert!(report.findings.is_empty());
    }

    #[test]
    fn a_track_named_after_quebec_counts_as_vfq() {
        let report = flagged(&["/m/c.mkv|fr-CA|Français (Québec)"]);
        assert_eq!(report.findings.len(), 1);
    }

    #[test]
    fn a_path_holding_a_bar_keeps_its_name() {
        let report = flagged(&["/m/a|b.mkv|fre|VFQ"]);
        assert!(report.flagged(Severity::Medium, "/m/a|b.mkv has VFQ"));
    }
}
