use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Section {
    Status,
    Watch,
    Downloads,
    Automation,
    Discord,
    Observation,
    Hosting,
    Farm,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Card {
    pub service: String,
    pub name: String,
    pub section: Section,
    pub icon: Option<String>,
    pub icon_dark: Option<String>,
    pub href: Option<String>,
    pub switchable: bool,
    pub description: Option<String>,
    pub widget: Option<String>,
    pub monitor: Option<String>,
    pub parent: Option<String>,
    pub order: Option<u32>,
}

impl Section {
    pub const ALL: [Section; 8] = [
        Section::Status,
        Section::Watch,
        Section::Downloads,
        Section::Automation,
        Section::Discord,
        Section::Observation,
        Section::Hosting,
        Section::Farm,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::Status => "Status",
            Section::Watch => "Watch",
            Section::Downloads => "Downloads",
            Section::Farm => "Farm",
            Section::Automation => "Automation",
            Section::Discord => "Discord",
            Section::Observation => "Observation",
            Section::Hosting => "Hosting",
        }
    }

    fn parse(title: &str) -> Option<Section> {
        Section::ALL
            .into_iter()
            .find(|section| section.title() == title)
    }
}

pub fn icon_file(file: &str) -> bool {
    let Some((name, extension)) = file.rsplit_once('.') else {
        return false;
    };
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && matches!(extension, "svg" | "png" | "webp")
}

pub fn card(labels: &HashMap<String, String>) -> Option<Card> {
    let label = |key: &str| {
        labels
            .get(key)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(String::from)
    };
    let service = label("com.docker.compose.service")?;
    let section = Section::parse(&label("dashboard.section")?)?;
    Some(Card {
        name: label("dashboard.name").unwrap_or_else(|| service.clone()),
        section,
        icon: label("dashboard.icon").filter(|icon| icon_file(icon)),
        icon_dark: label("dashboard.icon-dark").filter(|icon| icon_file(icon)),
        href: label("dashboard.href"),
        switchable: label("dashboard.switchable").as_deref() == Some("true"),
        description: label("dashboard.description"),
        widget: label("dashboard.widget"),
        monitor: label("dashboard.monitor"),
        parent: label("dashboard.parent"),
        order: label("dashboard.order").and_then(|order| order.parse().ok()),
        service,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Running,
    Stopped,
    Unhealthy,
    Restarting,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Service {
    #[serde(flatten)]
    pub card: Card,
    pub id: String,
    pub state: State,
    pub shutdown: bool,
    #[serde(skip)]
    pub borrowed_network: bool,
}

fn state(container: &Value) -> State {
    let status = container["Status"].as_str().unwrap_or_default();
    match container["State"].as_str() {
        Some("running") if status.contains("(unhealthy)") => State::Unhealthy,
        Some("running") => State::Running,
        Some("restarting") => State::Restarting,
        _ => State::Stopped,
    }
}

pub fn services(containers: &Value, shutdown: &BTreeSet<String>) -> Vec<Service> {
    let mut found: Vec<Service> = containers
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|container| {
            let labels: HashMap<String, String> =
                serde_json::from_value(container["Labels"].clone()).ok()?;
            let card = card(&labels)?;
            Some(Service {
                id: container["Id"].as_str()?.to_string(),
                state: state(container),
                shutdown: card.switchable && shutdown.contains(&card.service),
                borrowed_network: container["HostConfig"]["NetworkMode"]
                    .as_str()
                    .is_some_and(|mode| mode.starts_with("container:")),
                card,
            })
        })
        .collect();
    found.sort_by_key(|service| {
        let order = Section::ALL
            .iter()
            .position(|section| *section == service.card.section);
        (
            order,
            service.card.order.unwrap_or(u32::MAX),
            service.card.name.to_lowercase(),
        )
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn labels(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn a_labelled_service_becomes_a_card() {
        let found = card(&labels(&[
            ("com.docker.compose.service", "jellyfin"),
            ("dashboard.name", "Jellyfin"),
            ("dashboard.section", "Watch"),
            ("dashboard.icon", "jellyfin.svg"),
            ("dashboard.icon-dark", "jellyfin-light.svg"),
            ("dashboard.href", "https://jellyfin.lan.example.org:443"),
            ("dashboard.switchable", "true"),
            ("dashboard.description", "Streams the Library"),
            ("dashboard.widget", "jellyfin"),
            ("dashboard.monitor", "https://jellyfin.example.org/health"),
            ("dashboard.parent", "media"),
            ("dashboard.order", "3"),
        ]));
        let expected = Card {
            parent: Some("media".into()),
            order: Some(3),
            service: "jellyfin".into(),
            name: "Jellyfin".into(),
            section: Section::Watch,
            icon: Some("jellyfin.svg".into()),
            icon_dark: Some("jellyfin-light.svg".into()),
            href: Some("https://jellyfin.lan.example.org:443".into()),
            switchable: true,
            description: Some("Streams the Library".into()),
            widget: Some("jellyfin".into()),
            monitor: Some("https://jellyfin.example.org/health".into()),
        };
        assert_eq!(Some(expected), found);
    }

    #[test]
    fn an_icon_outside_the_icon_names_is_dropped() {
        for icon in [
            "../shutdown.json",
            "jellyfin",
            "Jellyfin.svg",
            "a/b.svg",
            "x.exe",
        ] {
            let found = card(&labels(&[
                ("com.docker.compose.service", "jellyfin"),
                ("dashboard.section", "Watch"),
                ("dashboard.icon", icon),
                ("dashboard.icon-dark", icon),
            ]));
            let found = found.unwrap();
            assert_eq!(None, found.icon, "{icon}");
            assert_eq!(None, found.icon_dark, "{icon}");
        }
    }

    fn container(service: &str, section: &str, state: &str, status: &str) -> Value {
        json!({
            "Id": format!("id-{service}"),
            "State": state,
            "Status": status,
            "Labels": {
                "com.docker.compose.service": service,
                "dashboard.section": section,
                "dashboard.switchable": "true",
            },
        })
    }

    #[test]
    fn the_services_come_in_section_order_with_their_live_state() {
        let containers = json!([
            container("caddy", "Hosting", "running", "Up 2 hours (healthy)"),
            container(
                "sonarr",
                "Automation",
                "running",
                "Up 5 minutes (unhealthy)"
            ),
            container(
                "radarr",
                "Automation",
                "restarting",
                "Restarting (1) 3 seconds ago"
            ),
            container("seerr", "Watch", "exited", "Exited (0) 1 hour ago"),
            container(
                "jellyfin",
                "Watch",
                "running",
                "Up 3 days (health: starting)"
            ),
            container("helper", "Nowhere", "running", "Up 1 hour"),
            json!({"Id": "id-bare", "State": "running", "Status": "Up", "Labels": {}}),
        ]);
        let shutdown = BTreeSet::from(["seerr".to_string()]);
        let listed = services(&containers, &shutdown);
        let found: Vec<(&str, &str, State, bool)> = listed
            .iter()
            .map(|service| {
                (
                    service.card.service.as_str(),
                    service.id.as_str(),
                    service.state,
                    service.shutdown,
                )
            })
            .collect();
        let expected = vec![
            ("jellyfin", "id-jellyfin", State::Running, false),
            ("seerr", "id-seerr", State::Stopped, true),
            ("radarr", "id-radarr", State::Restarting, false),
            ("sonarr", "id-sonarr", State::Unhealthy, false),
            ("caddy", "id-caddy", State::Running, false),
        ];
        assert_eq!(expected, found);
    }

    #[test]
    fn an_order_that_is_not_a_number_is_dropped() {
        let found = card(&labels(&[
            ("com.docker.compose.service", "jellyfin"),
            ("dashboard.section", "Watch"),
            ("dashboard.order", "first"),
        ]));
        assert_eq!(None, found.unwrap().order);
    }

    #[test]
    fn the_sections_end_with_the_farm_and_leave_out_the_pull_requests() {
        let titles: Vec<&str> = Section::ALL.iter().map(|section| section.title()).collect();
        assert_eq!(
            vec![
                "Status",
                "Watch",
                "Downloads",
                "Automation",
                "Discord",
                "Observation",
                "Hosting",
                "Farm",
            ],
            titles
        );
        assert_eq!(None, Section::parse("Pull requests"));
    }

    #[test]
    fn within_a_section_the_order_comes_first_then_the_name() {
        let ordered = |service: &str, order: Option<&str>| {
            let mut found = container(service, "Watch", "running", "Up 1 hour");
            if let Some(order) = order {
                found["Labels"]["dashboard.order"] = json!(order);
            }
            found
        };
        let containers = json!([
            ordered("aurral", None),
            ordered("seerr", Some("2")),
            ordered("kavita", None),
            ordered("jellyfin", Some("1")),
        ]);
        let found: Vec<String> = services(&containers, &BTreeSet::new())
            .into_iter()
            .map(|service| service.card.service)
            .collect();
        assert_eq!(vec!["jellyfin", "seerr", "aurral", "kavita"], found);
    }

    #[test]
    fn a_listed_service_that_is_no_longer_switchable_is_not_shut_down() {
        let mut fixed = container("lazylibrarian", "Automation", "running", "Up 1 hour");
        fixed["Labels"]
            .as_object_mut()
            .unwrap()
            .remove("dashboard.switchable");
        let shutdown = BTreeSet::from(["lazylibrarian".to_string()]);
        let listed = services(&json!([fixed]), &shutdown);
        assert!(!listed[0].shutdown);
    }

    #[test]
    fn a_service_on_the_network_of_another_container_borrows_it() {
        let mut behind = container("qbittorrent", "Downloads", "running", "Up 1 hour");
        behind["HostConfig"] = json!({"NetworkMode": "container:id-gluetun"});
        let mut own = container("gluetun", "Downloads", "running", "Up 1 hour");
        own["HostConfig"] = json!({"NetworkMode": "jellynas_default"});
        let listed = services(&json!([behind, own]), &BTreeSet::new());
        let found: Vec<(&str, bool)> = listed
            .iter()
            .map(|service| (service.card.service.as_str(), service.borrowed_network))
            .collect();
        assert_eq!(vec![("gluetun", false), ("qbittorrent", true)], found);
    }
}
