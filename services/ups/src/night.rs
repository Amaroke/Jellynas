use serde_json::{Value, json};

fn seconds(date: &Value) -> Option<u64> {
    date["$date"].as_u64().map(|millis| millis / 1000)
}

fn scrub(pool: &str, scan: &Value) -> Value {
    json!({
        "pool": pool,
        "function": scan["function"],
        "state": scan["state"],
        "start": seconds(&scan["start_time"]),
        "end": seconds(&scan["end_time"]),
        "errors": scan["errors"],
    })
}

pub fn summary(tasks: &Value, pools: &Value, boot: &Value) -> Value {
    let snapshots: Vec<Value> = tasks
        .as_array()
        .into_iter()
        .flatten()
        .map(|task| {
            json!({
                "dataset": task["dataset"],
                "state": task["state"]["state"],
                "at": seconds(&task["state"]["datetime"]),
            })
        })
        .collect();
    let scrubs: Vec<Value> = pools
        .as_array()
        .into_iter()
        .flatten()
        .map(|pool| scrub(pool["name"].as_str().unwrap_or_default(), &pool["scan"]))
        .chain(boot.get("scan").map(|scan| scrub("boot-pool", scan)))
        .collect();
    json!({"snapshots": snapshots, "scrubs": scrubs})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_night_of_truenas_gives_its_snapshots_and_scrubs_in_seconds() {
        let tasks = json!([{
            "id": 1,
            "dataset": "tank/appdata",
            "state": {"state": "FINISHED", "datetime": {"$date": 1796770800000_u64}},
        }]);
        let pools = json!([{
            "name": "tank",
            "scan": {
                "function": "SCRUB",
                "state": "FINISHED",
                "start_time": {"$date": 1795530014000_u64},
                "end_time": {"$date": 1795531907000_u64},
                "errors": 0,
            },
        }]);
        let boot = json!({"scan": {
            "function": "SCRUB",
            "state": "FINISHED",
            "start_time": {"$date": 1796697902000_u64},
            "end_time": {"$date": 1796697907000_u64},
            "errors": 0,
        }});
        assert_eq!(
            json!({
                "snapshots": [{"dataset": "tank/appdata", "state": "FINISHED", "at": 1796770800}],
                "scrubs": [
                    {"pool": "tank", "function": "SCRUB", "state": "FINISHED", "start": 1795530014, "end": 1795531907, "errors": 0},
                    {"pool": "boot-pool", "function": "SCRUB", "state": "FINISHED", "start": 1796697902, "end": 1796697907, "errors": 0},
                ],
            }),
            summary(&tasks, &pools, &boot)
        );
    }

    #[test]
    fn a_pool_never_scrubbed_has_no_times() {
        let pools = json!([{"name": "tank", "scan": null}]);
        let found = summary(&json!([]), &pools, &json!({}));
        assert_eq!(json!(null), found["scrubs"][0]["start"]);
        assert_eq!(1, found["scrubs"].as_array().unwrap().len());
    }
}
