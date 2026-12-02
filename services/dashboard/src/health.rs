use crate::widgets::epoch;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub struct Window {
    pub kind: &'static str,
    span: u64,
    points: u64,
}

pub const DAY: Window = Window {
    kind: "20m",
    span: 1200,
    points: 72,
};
pub const WEEK: Window = Window {
    kind: "120m",
    span: 7200,
    points: 84,
};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Series {
    pub label: String,
    pub unit: &'static str,
    pub day: Vec<Option<f64>>,
    pub week: Vec<Option<f64>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct View {
    pub series: Vec<Series>,
}

type Key = (u8, u32, String);

const CPU: [&str; 2] = ["coretemp_package_id_0", "k10temp_tctl"];

fn cpu_sensor(sensors: &serde_json::Map<String, Value>) -> Option<f64> {
    CPU.iter()
        .filter_map(|name| sensors.get(*name))
        .chain(
            sensors
                .iter()
                .filter(|(name, _)| {
                    name.starts_with("coretemp_package") || name.starts_with("k10temp")
                })
                .map(|(_, value)| value),
        )
        .find_map(Value::as_f64)
}

fn disk_sensor(name: &str) -> Option<Key> {
    let (kind, rest) = match name.strip_prefix("drivetemp") {
        Some(rest) => ("Drive", rest),
        None => ("NVMe", name.strip_prefix("nvme_composite")?),
    };
    let number = rest.trim_start_matches('_');
    let rank = if kind == "Drive" { 1 } else { 2 };
    Some(if number.is_empty() {
        (rank, 0, format!("{kind} temperature"))
    } else {
        (
            rank,
            number.parse().ok()?,
            format!("{kind} {number} temperature"),
        )
    })
}

fn readings(stats: &Value) -> Vec<(Key, &'static str, f64)> {
    let mut found = Vec::new();
    let sensors = stats["t"].as_object();
    if let Some(value) = sensors.and_then(cpu_sensor) {
        found.push(((0, 0, "CPU temperature".into()), "°C", value));
    }
    for (name, value) in sensors.into_iter().flatten() {
        if let (Some(key), Some(value)) = (disk_sensor(name), value.as_f64()) {
            found.push((key, "°C", value));
        }
    }
    for (index, (label, field)) in [("CPU", "cpu"), ("RAM", "mp"), ("System disk", "dp")]
        .into_iter()
        .enumerate()
    {
        if let Some(value) = stats[field].as_f64() {
            found.push(((3, index as u32, label.into()), "%", value));
        }
    }
    for (disk, usage) in stats["efs"].as_object().into_iter().flatten() {
        if let (Some(used), Some(size)) = (usage["du"].as_f64(), usage["d"].as_f64())
            && size > 0.0
        {
            found.push(((4, 0, format!("{disk} disk")), "%", used / size * 100.0));
        }
    }
    found
}

fn slots(
    records: &Value,
    window: &Window,
    now: u64,
    lines: &mut BTreeMap<Key, Series>,
    pick: fn(&mut Series) -> &mut Vec<Option<f64>>,
) -> Result<(), String> {
    let records = records["items"].as_array().ok_or("Beszel gave no items")?;
    let dated: Vec<(u64, &Value)> = records
        .iter()
        .filter_map(|record| Some((epoch(record["created"].as_str()?)?, &record["stats"])))
        .filter(|(at, _)| *at <= now)
        .collect();
    let Some(newest) = dated.iter().map(|(at, _)| *at).max() else {
        return Ok(());
    };
    let shift = (now - newest) / window.span;
    for (at, stats) in dated {
        let back = shift + ((newest - at) as f64 / window.span as f64).round() as u64;
        if back >= window.points {
            continue;
        }
        let index = (window.points - 1 - back) as usize;
        for (key, unit, value) in readings(stats) {
            let series = lines.entry(key.clone()).or_insert_with(|| Series {
                label: key.2,
                unit,
                day: vec![None; DAY.points as usize],
                week: vec![None; WEEK.points as usize],
            });
            pick(series)[index] = Some(value);
        }
    }
    Ok(())
}

pub fn view(day: &Value, week: &Value, now: u64) -> Result<View, String> {
    let mut lines = BTreeMap::new();
    slots(day, &DAY, now, &mut lines, |series| &mut series.day)?;
    slots(week, &WEEK, now, &mut lines, |series| &mut series.week)?;
    Ok(View {
        series: lines.into_values().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: u64 = 1_796_241_000;

    fn stats() -> Value {
        json!({
            "cpu": 40.79, "mp": 81.86, "dp": 0.25,
            "t": {
                "acpitz": 27.8,
                "coretemp_core_0": 61.75,
                "coretemp_package_id_0": 62.8,
                "drivetemp": 36.35,
                "drivetemp_14": 38.9,
                "drivetemp_2": 37.0,
                "enp1s0_mac_temperature": 49.05,
                "nvme_composite": 43.65,
                "nvme_sensor_1": 43.65
            },
            "efs": {"Data": {"d": 8000.0, "du": 2000.0}}
        })
    }

    fn record(created: &str, stats: Value) -> Value {
        json!({"created": created, "stats": stats})
    }

    fn known(line: &[Option<f64>]) -> Vec<f64> {
        line.iter().flatten().copied().collect()
    }

    fn series<'a>(view: &'a View, label: &str) -> &'a Series {
        view.series
            .iter()
            .find(|series| series.label == label)
            .unwrap()
    }

    #[test]
    fn a_beszel_record_gives_the_temperatures_the_load_the_ram_and_the_disks() {
        let day = json!({"items": [record("2026-12-02 19:40:00.131Z", stats())]});
        let view = view(&day, &json!({"items": []}), NOW).unwrap();
        let labels: Vec<(&str, &str)> = view
            .series
            .iter()
            .map(|series| (series.label.as_str(), series.unit))
            .collect();
        assert_eq!(
            vec![
                ("CPU temperature", "°C"),
                ("Drive temperature", "°C"),
                ("Drive 2 temperature", "°C"),
                ("Drive 14 temperature", "°C"),
                ("NVMe temperature", "°C"),
                ("CPU", "%"),
                ("RAM", "%"),
                ("System disk", "%"),
                ("Data disk", "%"),
            ],
            labels
        );
        assert_eq!(
            Some(62.8),
            *series(&view, "CPU temperature").day.last().unwrap()
        );
        assert_eq!(vec![25.0], known(&series(&view, "Data disk").day));
        assert_eq!(72, series(&view, "RAM").day.len());
        assert_eq!(84, series(&view, "RAM").week.len());
    }

    #[test]
    fn an_amd_cpu_is_read_from_its_control_temperature() {
        let amd = json!({"t": {"k10temp_tccd1": 48.0, "k10temp_tctl": 62.0}});
        let day = json!({"items": [record("2026-12-02 19:40:00.131Z", amd)]});
        let view = view(&day, &json!({"items": []}), NOW).unwrap();
        assert_eq!(
            Some(62.0),
            *series(&view, "CPU temperature").day.last().unwrap()
        );
    }

    #[test]
    fn a_missing_record_is_a_gap() {
        let day = json!({"items": [
            record("2026-12-02 19:40:00.131Z", json!({"cpu": 3.0})),
            record("2026-12-02 19:00:00.008Z", json!({"cpu": 1.0})),
        ]});
        let view = view(&day, &json!({"items": []}), NOW).unwrap();
        assert_eq!(
            &[Some(1.0), None, Some(3.0)],
            &series(&view, "CPU").day[69..]
        );
    }

    #[test]
    fn the_week_reads_its_own_records_and_drops_the_older_ones() {
        let week = json!({"items": [
            record("2026-12-02 18:40:00.004Z", json!({"mp": 50.0})),
            record("2026-12-02 16:40:00.217Z", json!({"mp": 40.0})),
            record("2026-11-25 10:00:00.000Z", json!({"mp": 99.0})),
        ]});
        let view = view(&json!({"items": []}), &week, NOW).unwrap();
        let ram = series(&view, "RAM");
        assert_eq!(&[Some(40.0), Some(50.0)], &ram.week[82..]);
        assert_eq!(vec![40.0, 50.0], known(&ram.week));
        assert!(known(&ram.day).is_empty());
    }

    #[test]
    fn a_silent_beszel_leaves_the_latest_points_empty() {
        let day = json!({"items": [record("2026-12-02 18:00:00.000Z", json!({"cpu": 3.0}))]});
        let line = &view(&day, &json!({"items": []}), NOW).unwrap().series[0].day;
        assert_eq!(Some(3.0), line[66]);
        assert!(line[67..].iter().all(Option::is_none));
    }

    #[test]
    fn a_reply_without_items_is_an_error() {
        assert_eq!(
            Err("Beszel gave no items".to_string()),
            view(&json!({}), &json!({"items": []}), NOW)
        );
    }
}
