use crate::pulls::{Pull, Pulls, ci_label, failed};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

pub fn readiness(pull: &Pull) -> &'static str {
    let merge = pull.merge.as_deref();
    if pull.draft {
        "muted"
    } else if failed(pull.ci.as_deref()) || merge == Some("DIRTY") {
        "bad"
    } else if matches!(merge, Some("CLEAN" | "HAS_HOOKS" | "UNSTABLE"))
        && matches!(pull.ci.as_deref(), Some("SUCCESS") | None)
    {
        "ok"
    } else {
        "wait"
    }
}

fn merge_chip(merge: Option<&str>) -> Option<(&'static str, &'static str)> {
    match merge? {
        "CLEAN" | "HAS_HOOKS" => Some(("prête à merger", "ok")),
        "UNSTABLE" => Some(("prête, checks facultatifs en attente", "ok")),
        "BEHIND" => Some(("à mettre à jour avec la base", "wait")),
        "BLOCKED" => Some(("bloquée par les règles", "wait")),
        "DIRTY" => Some(("conflits", "bad")),
        "DRAFT" => Some(("brouillon", "muted")),
        _ => None,
    }
}

fn review_chip(review: Option<&str>) -> Option<&'static str> {
    match review? {
        "APPROVED" => Some("approuvée"),
        "CHANGES_REQUESTED" => Some("changements demandés"),
        "REVIEW_REQUIRED" => Some("review requise"),
        _ => None,
    }
}

fn ci_tone(ci: Option<&str>) -> &'static str {
    match ci {
        Some("SUCCESS") => "ok",
        Some("FAILURE" | "ERROR") => "bad",
        Some("PENDING" | "EXPECTED") => "wait",
        _ => "",
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(character),
        }
    }
    out
}

pub fn age(created: &str, now: Timestamp) -> String {
    let Ok(created) = created.parse::<Timestamp>() else {
        return String::new();
    };
    let seconds = now.duration_since(created).as_secs();
    for (unit, size) in [("j", 86400), ("h", 3600), ("min", 60)] {
        if seconds >= size {
            return format!("{} {unit}", seconds / size);
        }
    }
    "à l'instant".into()
}

fn row(pull: &Pull, now: Timestamp) -> String {
    let ci = pull.ci.as_deref();
    let mut chips = vec![
        format!(r#"<span class="chip">{}</span>"#, escape(&pull.repo)),
        format!(r#"<span class="chip">{}</span>"#, escape(&pull.author)),
        format!(
            r#"<span class="chip {}">CI {}</span>"#,
            ci_tone(ci),
            ci_label(ci)
        ),
    ];
    if let Some((label, tone)) = merge_chip(pull.merge.as_deref()) {
        chips.push(format!(r#"<span class="chip {tone}">{label}</span>"#));
    }
    if let Some(review) = review_chip(pull.review.as_deref()) {
        chips.push(format!(r#"<span class="chip">{review}</span>"#));
    }
    chips.extend(
        pull.labels
            .iter()
            .map(|label| format!(r#"<span class="chip">{}</span>"#, escape(label))),
    );
    chips.push(format!(
        r#"<span class="size"><span class="add">+{}</span> <span class="del">−{}</span> · {} fichier(s)</span>"#,
        pull.additions, pull.deletions, pull.files
    ));
    let when = age(&pull.created, now);
    if !when.is_empty() {
        chips.push(format!("<span>{when}</span>"));
    }
    let url = escape(&pull.url);
    format!(
        concat!(
            r#"<article class="{tone}"><div class="main">"#,
            r#"<a class="title" href="{url}" target="_blank" rel="noopener"><span>#{number}</span> {title}</a>"#,
            r#"<div class="meta">{chips}</div></div>"#,
            r#"<nav><a href="{url}/files" target="_blank" rel="noopener">Fichiers</a>"#,
            r#"<a href="{url}/checks" target="_blank" rel="noopener">Checks</a>"#,
            r#"<a href="{url}#partial-pull-merging" target="_blank" rel="noopener">Merger</a></nav></article>"#,
        ),
        tone = readiness(pull),
        url = url,
        number = pull.number,
        title = escape(&pull.title),
        chips = chips.concat(),
    )
}

fn rank(tone: &str) -> u8 {
    match tone {
        "ok" => 0,
        "wait" => 1,
        "bad" => 2,
        _ => 3,
    }
}

fn open_sorted(pulls: &Pulls) -> Vec<&Pull> {
    let mut open: Vec<&Pull> = pulls.values().filter(|pull| pull.state == "OPEN").collect();
    open.sort_by(|a, b| (rank(readiness(a)), &a.created).cmp(&(rank(readiness(b)), &b.created)));
    open
}

pub fn pulls_json(pulls: &Pulls, updated: Option<Timestamp>) -> Value {
    let listed: Vec<Value> = open_sorted(pulls)
        .into_iter()
        .map(|pull| {
            let mut item = serde_json::to_value(pull).unwrap_or_default();
            item["tone"] = json!(readiness(pull));
            item
        })
        .collect();
    json!({
        "updated": updated.map(|stamp| stamp
            .to_zoned_datetime(TimeZone::UTC)
            .strftime("%Y-%m-%dT%H:%M:%S%.f%:z")
            .to_string()),
        "pulls": listed,
    })
}

pub fn pulls_page(pulls: &Pulls, now: Timestamp, updated: Option<String>) -> String {
    let open = open_sorted(pulls);
    let tones: Vec<&str> = open.iter().map(|pull| readiness(pull)).collect();
    let count = |tone: &str| tones.iter().filter(|found| **found == tone).count();
    let summary = format!(
        "{} prête(s) · {} en attente · {} à corriger",
        count("ok"),
        count("wait"),
        count("bad")
    );
    let rows = if open.is_empty() {
        r#"<p class="empty">Aucune pull request ouverte</p>"#.to_string()
    } else {
        open.iter().map(|pull| row(pull, now)).collect()
    };
    let updated = match updated {
        Some(clock) => format!("mis à jour à {clock}"),
        None => "en attente du premier passage".into(),
    };
    format!(
        r##"<!doctype html>
<html lang="fr">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Pull requests</title>
<style>
* {{ box-sizing: border-box; }}
html, body {{ margin: 0; background: transparent; color: #e2e8f0;
  font: 13px/1.4 Manrope, ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif; }}
main {{ display: grid; gap: 8px; padding: 6px; }}
header {{ display: flex; flex-wrap: wrap; gap: 6px 16px; align-items: baseline; color: #94a3b8; font-size: 12px; padding: 0 2px 2px; }}
header b {{ color: #e2e8f0; font-size: 15px; }}
.empty {{ padding: 18px; text-align: center; color: #94a3b8; border: 1px dashed rgba(255, 255, 255, 0.12); border-radius: 10px; }}
article {{ position: relative; display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 6px 14px; align-items: center;
  padding: 9px 12px 9px 15px; border-radius: 10px; border: 1px solid rgba(255, 255, 255, 0.07);
  background: linear-gradient(160deg, rgba(255, 255, 255, 0.07), rgba(255, 255, 255, 0.025)); }}
article::before {{ content: ""; position: absolute; left: 0; top: 10px; bottom: 10px; width: 3px; border-radius: 0 3px 3px 0; background: var(--tone); }}
.ok {{ --tone: #34d399; }} .wait {{ --tone: #fbbf24; }} .bad {{ --tone: #fb7185; }} .muted {{ --tone: #64748b; }}
.main {{ display: grid; gap: 4px; min-width: 0; }}
.title {{ color: #f1f5f9; font-weight: 600; text-decoration: none; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }}
.title:hover {{ text-decoration: underline; }}
.title span {{ color: #94a3b8; font-weight: 500; }}
.meta {{ display: flex; flex-wrap: wrap; gap: 4px 6px; align-items: center; color: #94a3b8; font-size: 12px; }}
.chip {{ padding: 1px 7px; border-radius: 999px; background: rgba(255, 255, 255, 0.06); white-space: nowrap; }}
.chip.ok, .chip.wait, .chip.bad {{ color: var(--tone); background: color-mix(in srgb, var(--tone) 14%, transparent); }}
.size {{ font-variant-numeric: tabular-nums; }} .add {{ color: #34d399; }} .del {{ color: #fb7185; }}
nav {{ display: flex; gap: 6px; }}
nav a {{ color: #cbd5e1; text-decoration: none; font-size: 12px; padding: 5px 10px; border-radius: 8px; border: 1px solid rgba(255, 255, 255, 0.1); white-space: nowrap; }}
nav a:hover, nav a:focus-visible {{ border-color: var(--tone); color: #f8fafc; outline: none; }}
@media (max-width: 560px) {{ article {{ grid-template-columns: 1fr; }} }}
</style>
<main>
<header><b>{count}</b><span>{summary}</span><span>{updated}</span></header>
{rows}
</main>
"##,
        count = format_args!("{} ouverte(s)", open.len()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pulls::tests::{keyed, with};

    fn now() -> Timestamp {
        "2026-11-17T21:00:00Z".parse().unwrap()
    }

    fn merged_as(number: u64, ci: &str, merge: &str) -> Pull {
        with(number, |pull| {
            pull.ci = Some(ci.into());
            pull.merge = Some(merge.into());
        })
    }

    #[test]
    fn a_pull_is_ready_once_its_ci_is_green_and_github_allows_the_merge() {
        assert_eq!("ok", readiness(&merged_as(1, "SUCCESS", "CLEAN")));
        assert_eq!("ok", readiness(&merged_as(1, "SUCCESS", "UNSTABLE")));
        assert_eq!("wait", readiness(&merged_as(1, "PENDING", "BLOCKED")));
        assert_eq!("wait", readiness(&merged_as(1, "SUCCESS", "BEHIND")));
        assert_eq!("bad", readiness(&merged_as(1, "FAILURE", "CLEAN")));
        assert_eq!("bad", readiness(&merged_as(1, "SUCCESS", "DIRTY")));
        let mut draft = merged_as(1, "SUCCESS", "DRAFT");
        draft.draft = true;
        assert_eq!("muted", readiness(&draft));
    }

    #[test]
    fn the_age_reads_in_the_largest_unit() {
        assert_eq!("2 j", age("2026-11-15T20:00:00Z", now()));
        assert_eq!("3 h", age("2026-11-17T18:00:00Z", now()));
        assert_eq!("5 min", age("2026-11-17T20:55:00Z", now()));
        assert_eq!("à l'instant", age("2026-11-17T20:59:30Z", now()));
        assert_eq!("", age("", now()));
    }

    #[test]
    fn the_page_lists_open_pulls_ready_ones_first_with_their_links() {
        let mut ready = merged_as(2, "SUCCESS", "CLEAN");
        ready.title = "<b>ready</b>".into();
        ready.labels = vec!["major".into()];
        let pulls = keyed([
            merged_as(1, "FAILURE", "BLOCKED"),
            ready,
            with(3, |pull| pull.state = "MERGED".into()),
        ]);
        let page = pulls_page(&pulls, now(), None);
        assert!(page.find("#2</span>").unwrap() < page.find("#1</span>").unwrap());
        assert!(!page.contains("#3</span>"));
        assert!(page.contains("&lt;b&gt;ready&lt;/b&gt;"));
        assert!(page.contains(r#"href="https://github.com/Amaroke/Jellynas/pull/2/files""#));
        assert!(page.contains(r#"href="https://github.com/Amaroke/Jellynas/pull/2/checks""#));
        assert!(page.contains("prête à merger"));
        assert!(page.contains("major"));
        assert!(page.contains("2 ouverte(s)"));
        assert!(page.contains("1 prête(s) · 0 en attente · 1 à corriger"));
        assert!(page.contains("en attente du premier passage"));
        assert!(pulls_page(&pulls, now(), Some("21:00".into())).contains("mis à jour à 21:00"));
    }

    #[test]
    fn the_json_lists_open_pulls_ready_ones_first_with_their_tone() {
        let pulls = keyed([
            merged_as(1, "FAILURE", "BLOCKED"),
            merged_as(2, "SUCCESS", "CLEAN"),
            with(3, |pull| pull.state = "MERGED".into()),
        ]);
        let found = pulls_json(&pulls, Some(now()));
        assert_eq!("2026-11-17T21:00:00+00:00", found["updated"]);
        let listed: Vec<(u64, &str)> = found["pulls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                (
                    item["number"].as_u64().unwrap(),
                    item["tone"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(vec![(2, "ok"), (1, "bad")], listed);
        assert_eq!("Update thing 2", found["pulls"][0]["title"]);
        assert!(pulls_json(&Pulls::new(), None)["updated"].is_null());
    }

    #[test]
    fn an_empty_radar_says_so() {
        assert!(pulls_page(&Pulls::new(), now(), None).contains("Aucune pull request ouverte"));
    }
}
