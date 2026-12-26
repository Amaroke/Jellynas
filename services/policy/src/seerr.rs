use crate::api::{Api, report, rules, settle};
use crate::arr::tag_id;
use crate::nyaa::PRIVATE;
use serde_json::{Value, json};

const NETWORK: &str = "/settings/network";
const JOBS: &str = "/settings/jobs";
const SCHEDULES: [(&str, &str); 7] = [
    ("download-sync-reset", "0 10 1 * * *"),
    ("process-blocklisted-tags", "0 40 1 */7 * *"),
    ("radarr-scan", "0 55 4 * * *"),
    ("sonarr-scan", "0 0 5 * * *"),
    ("jellyfin-full-scan", "0 5 5 * * *"),
    ("availability-sync", "0 10 5 * * *"),
    ("image-cache-cleanup", "0 15 5 * * *"),
];

fn schedule(api: &impl Api) -> Result<usize, String> {
    let mut changed = 0;
    for job in api.get(JOBS)?.as_array().into_iter().flatten() {
        let id = job["id"].as_str().unwrap_or_default();
        let Some((_, wanted)) = SCHEDULES.iter().find(|(job, _)| *job == id) else {
            continue;
        };
        if job["cronSchedule"] == json!(wanted) {
            continue;
        }
        api.send(
            "POST",
            &format!("{JOBS}/{id}/schedule"),
            &json!({"schedule": wanted}),
        )?;
        println!("Seerr jobs: set the time of {id}");
        changed += 1;
    }
    Ok(changed)
}

pub fn enforce(api: &impl Api) -> Result<usize, String> {
    let current = api.get(NETWORK)?;
    let wanted = rules(json!({"trustProxy": true, "csrfProtection": false}));
    let changes = settle(api, "POST", NETWORK, &current, &wanted)?;
    Ok(report("Seerr", "network", &[&changes]) + schedule(api)? + scan(api)?)
}

fn scan(api: &impl Api) -> Result<usize, String> {
    let mut changed = 0;
    for kind in ["radarr", "sonarr"] {
        let path = format!("/settings/{kind}");
        for server in api.get(&path)?.as_array().into_iter().flatten() {
            if server["syncEnabled"] == json!(true) {
                continue;
            }
            let mut whole = rules(server.clone());
            whole.remove("id");
            whole.insert("syncEnabled".into(), json!(true));
            api.send(
                "PUT",
                &format!("{path}/{}", server["id"]),
                &Value::Object(whole),
            )?;
            println!("Seerr {kind}: turned its scan on");
            changed += 1;
        }
    }
    Ok(changed)
}

pub fn reserve(api: &impl Api, only: bool) -> Result<usize, String> {
    let mut changed = 0;
    for (kind, lists) in [
        ("radarr", &[("tags", true)] as &[(&str, bool)]),
        ("sonarr", &[("tags", true), ("animeTags", !only)]),
    ] {
        for server in api
            .get(&format!("/settings/{kind}"))?
            .as_array()
            .into_iter()
            .flatten()
        {
            let id = &server["id"];
            let service = api.get(&format!("/service/{kind}/{id}"))?;
            let Some(tag) = tag_id(&service["tags"], PRIVATE) else {
                continue;
            };
            let mut whole = rules(server.clone());
            whole.remove("id");
            let mut drift = false;
            for (list, private) in lists {
                let mut tags = server[*list].as_array().cloned().unwrap_or_default();
                if tags.contains(&tag) == *private {
                    continue;
                }
                tags.retain(|kept| *kept != tag);
                if *private {
                    tags.push(tag.clone());
                }
                whole.insert((*list).into(), json!(tags));
                drift = true;
            }
            if drift {
                let path = format!("/settings/{kind}/{id}");
                api.send("PUT", &path, &Value::Object(whole))?;
                println!("Seerr {kind}: set the tag {PRIVATE} of the Requests");
                changed += 1;
            }
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use std::collections::BTreeMap;

    fn jobs_in_line() -> Value {
        SCHEDULES
            .iter()
            .map(|(id, cron)| json!({"id": id, "cronSchedule": cron}))
            .chain([json!({"id": "plex-full-scan", "cronSchedule": "0 0 3 * * *"})])
            .collect()
    }

    fn seerr(network: Value) -> Fake {
        seerr_with(network, jobs_in_line())
    }

    fn seerr_with(network: Value, jobs: Value) -> Fake {
        Fake::new(BTreeMap::from([
            (NETWORK.to_string(), network),
            (JOBS.to_string(), jobs),
            ("/settings/radarr".to_string(), json!([])),
            ("/settings/sonarr".to_string(), json!([])),
        ]))
    }

    fn in_line() -> Value {
        json!({"trustProxy": true, "csrfProtection": false})
    }

    #[test]
    fn a_seerr_in_line_needs_nothing() {
        let fake = seerr(in_line());
        assert_eq!(Ok(0), enforce(&fake));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn seerr_scans_radarr_and_sonarr() {
        let fake = Fake::new(BTreeMap::from([
            (NETWORK.to_string(), in_line()),
            (JOBS.to_string(), jobs_in_line()),
            (
                "/settings/radarr".to_string(),
                json!([{"id": 0, "name": "Radarr", "syncEnabled": false}]),
            ),
            (
                "/settings/sonarr".to_string(),
                json!([{"id": 0, "name": "Sonarr", "syncEnabled": true}]),
            ),
        ]));
        assert_eq!(Ok(1), enforce(&fake));
        assert_eq!(vec!["PUT /settings/radarr/0"], fake.paths());
        assert_eq!(json!({"name": "Radarr", "syncEnabled": true}), fake.body(0));
    }

    #[test]
    fn seerr_trusts_caddy_and_keeps_its_other_network_settings() {
        let fake = seerr(json!({
            "trustProxy": false,
            "csrfProtection": false,
            "forceIpv4First": true
        }));
        assert_eq!(Ok(1), enforce(&fake));
        assert_eq!(vec!["POST /settings/network"], fake.paths());
        assert_eq!(
            json!({"trustProxy": true, "csrfProtection": false, "forceIpv4First": true}),
            fake.body(0)
        );
    }

    #[test]
    fn csrf_protection_stays_off_so_the_dashboard_can_approve_requests() {
        let fake = seerr(json!({"trustProxy": true, "csrfProtection": true}));
        assert_eq!(Ok(1), enforce(&fake));
        assert_eq!(json!(false), fake.body(0)["csrfProtection"]);
    }

    #[test]
    fn a_job_moved_by_hand_goes_back_to_its_time_after_the_scans_of_the_night() {
        let mut jobs = jobs_in_line();
        jobs[4]["cronSchedule"] = json!("0 0 3 * * *");
        let fake = seerr_with(in_line(), jobs);
        assert_eq!(Ok(1), enforce(&fake));
        assert_eq!(
            vec!["POST /settings/jobs/jellyfin-full-scan/schedule"],
            fake.paths()
        );
        assert_eq!(json!({"schedule": "0 5 5 * * *"}), fake.body(0));
    }

    fn services(radarr: Value, sonarr: Value, tags: Value) -> Fake {
        Fake::new(BTreeMap::from([
            ("/settings/radarr".to_string(), json!([radarr])),
            ("/settings/sonarr".to_string(), json!([sonarr])),
            ("/service/radarr/0".to_string(), json!({"tags": tags})),
            ("/service/sonarr/0".to_string(), json!({"tags": tags})),
        ]))
    }

    #[test]
    fn a_request_gets_the_private_tag_and_keeps_the_other_settings() {
        let fake = services(
            json!({"id": 0, "name": "Radarr", "tags": [8]}),
            json!({"id": 0, "name": "Sonarr", "tags": [2], "animeTags": []}),
            json!([{"id": 8, "label": "private"}]),
        );
        assert_eq!(Ok(1), reserve(&fake, true));
        assert_eq!(vec!["PUT /settings/sonarr/0"], fake.paths());
        assert_eq!(
            json!({"name": "Sonarr", "tags": [2, 8], "animeTags": []}),
            fake.body(0)
        );
    }

    #[test]
    fn an_anime_request_keeps_to_nyaa() {
        let fake = services(
            json!({"id": 0, "tags": [8]}),
            json!({"id": 0, "tags": [8], "animeTags": [3, 8]}),
            json!([{"id": 8, "label": "private"}]),
        );
        assert_eq!(Ok(1), reserve(&fake, true));
        assert_eq!(json!({"tags": [8], "animeTags": [3]}), fake.body(0));
    }

    #[test]
    fn an_anime_request_gets_the_private_tag_once_the_rule_is_lifted() {
        let fake = services(
            json!({"id": 0, "tags": [8]}),
            json!({"id": 0, "tags": [8], "animeTags": [3]}),
            json!([{"id": 8, "label": "private"}]),
        );
        assert_eq!(Ok(1), reserve(&fake, false));
        assert_eq!(json!({"tags": [8], "animeTags": [3, 8]}), fake.body(0));
    }

    #[test]
    fn a_request_gets_no_tag_before_the_app_has_it() {
        let fake = services(json!({"id": 0}), json!({"id": 0}), json!([]));
        assert_eq!(Ok(0), reserve(&fake, true));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn an_unreadable_seerr_is_an_error() {
        assert!(enforce(&Fake::new(BTreeMap::new())).is_err());
    }
}
