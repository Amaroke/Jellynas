use std::collections::BTreeMap;

#[derive(Default)]
pub struct Input {
    pub states: BTreeMap<String, String>,
    pub mounts: BTreeMap<String, Vec<String>>,
    pub indexers: BTreeMap<String, Vec<String>>,
    pub logs: BTreeMap<String, Vec<String>>,
    pub jobs: Vec<String>,
    pub nas: BTreeMap<String, Vec<String>>,
    pub definitions: BTreeMap<String, Vec<String>>,
    pub torrents: BTreeMap<String, String>,
    pub audio: Vec<String>,
    pub devices: BTreeMap<String, String>,
}

pub fn parse(text: &str) -> Input {
    let mut input = Input::default();
    for line in text.lines() {
        let mut parts = line.splitn(3, '|');
        let (Some(kind), Some(name), Some(value)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let value = value.trim_end().to_string();
        match kind {
            "state" => {
                input.states.insert(name.into(), value);
            }
            "mount" => input.mounts.entry(name.into()).or_default().push(value),
            "indexer" => input.indexers.entry(name.into()).or_default().push(value),
            "log" => input.logs.entry(name.into()).or_default().push(value),
            "job" => input.jobs.push(value),
            "audio" => input.audio.push(value),
            "nas" => input.nas.entry(name.into()).or_default().push(value),
            "definition" => input
                .definitions
                .entry(name.into())
                .or_default()
                .push(value),
            "device" => {
                input.devices.insert(name.into(), value);
            }
            "torrent" => {
                input.torrents.insert(name.into(), value);
            }
            _ => {}
        }
    }
    input
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_each_line_by_kind_and_container() {
        let input = parse(
            "state|radarr|running healthy\nmount|lazylibrarian|/config\nindexer|radarr|1|2026-11-26 18:29:53Z\nlog|radarr|a|b\ndevice|/mnt/backup|42\nnoise\n",
        );
        assert_eq!(input.states["radarr"], "running healthy");
        assert_eq!(input.mounts["lazylibrarian"], vec!["/config"]);
        assert_eq!(input.indexers["radarr"], vec!["1|2026-11-26 18:29:53Z"]);
        assert_eq!(input.logs["radarr"], vec!["a|b"]);
        assert_eq!(input.devices["/mnt/backup"], "42");
    }
}
