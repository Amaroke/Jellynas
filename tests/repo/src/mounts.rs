use crate::compose::{Services, all_services, check_compose, service_blocks, volumes};
use std::collections::{BTreeMap, BTreeSet};

const DATA: &[(&str, &[&str])] = &[
    ("aurral", &["media/aurral", "torrents/soulseek"]),
    ("beszel-agent", &[".beszel:ro"]),
    ("check", &["media:ro", "torrents/soulseek:ro"]),
    ("cross-seed", &["torrents"]),
    ("jellyfin", &["media:ro"]),
    (
        "kavita",
        &["media/books:ro", "media/manga:ro", "media/private:ro"],
    ),
    (
        "lazylibrarian",
        &["media/books", "media/manga", "media/private:ro", "torrents"],
    ),
    ("policy", &["media/books", "media/manga", "media/private"]),
    ("qbittorrent", &["torrents"]),
    ("radarr", &["/"]),
    (
        "ratio",
        &[
            "media/movies/.recycle:ro",
            "media/shows/.recycle:ro",
            "torrents:ro",
        ],
    ),
    ("repair", &["media/aurral", "torrents/soulseek"]),
    ("slskd", &["media/aurral:ro", "torrents/soulseek"]),
    ("sonarr", &["/"]),
];
const HOST: [&str; 6] = [
    "/dev/bus/usb",
    "/dev/dri/renderD128",
    "/dev/net/tun",
    "/etc/localtime",
    "/var/run/docker.sock",
    "${CLONE_ROOT:?is set by check.sh}",
];

fn everything() -> Services {
    let mut services = all_services();
    services.extend(service_blocks(&check_compose()));
    services
}

fn data(volume: &str) -> Option<String> {
    let mount = volume.strip_prefix("${DATA_ROOT}")?;
    let (path, target) = mount.split_once(':').unwrap();
    let path = match path.trim_matches('/') {
        "" => "/",
        path => path,
    };
    let read_only = if target.ends_with(":ro") { ":ro" } else { "" };
    Some(format!("{path}{read_only}"))
}

#[test]
fn a_mount_of_the_data_gives_its_path_and_whether_it_is_read_only() {
    assert_eq!(Some("/".into()), data("${DATA_ROOT}/:/data"));
    assert_eq!(Some("/".into()), data("${DATA_ROOT}:/data"));
    assert_eq!(
        Some("media:ro".into()),
        data("${DATA_ROOT}/media:/data/media:ro")
    );
    assert_eq!(None, data("${APPDATA_ROOT}/radarr:/config"));
}

#[test]
fn each_service_mounts_only_its_part_of_the_data() {
    let expected: BTreeMap<String, BTreeSet<String>> = DATA
        .iter()
        .map(|(service, paths)| {
            (
                service.to_string(),
                crate::compose::set(paths.iter().copied()),
            )
        })
        .collect();
    let found: BTreeMap<String, BTreeSet<String>> = everything()
        .into_iter()
        .map(|(name, service)| {
            let paths = volumes(&service)
                .iter()
                .filter_map(|volume| data(volume))
                .collect();
            (name, paths)
        })
        .filter(|(_, paths): &(String, BTreeSet<String>)| !paths.is_empty())
        .collect();
    assert_eq!(expected, found);
}

#[test]
fn no_service_reaches_the_data_through_another_path_of_the_nas() {
    for (name, service) in everything() {
        for volume in volumes(&service) {
            let known = [
                "${DATA_ROOT}",
                "${APPDATA_ROOT}/",
                "${BACKUP_ROOT}/",
                "./",
                "../",
            ]
            .iter()
            .any(|root| volume.starts_with(root))
                || HOST
                    .iter()
                    .any(|path| volume.starts_with(&format!("{path}:")))
                || !volume.starts_with(['/', '~', '$', '.']);
            assert!(known, "{name}: {volume}");
        }
    }
}
