use crate::api::{Api, report, rules, settle};
use serde_json::json;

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
    Ok(report("Seerr", "network", &[&changes]) + schedule(api)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use serde_json::Value;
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

    #[test]
    fn an_unreadable_seerr_is_an_error() {
        assert!(enforce(&Fake::new(BTreeMap::new())).is_err());
    }
}
