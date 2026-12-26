use crate::accounts::{Account, Directory};
use crate::api::Http;
use crate::watching::{self, Watching};
use crate::{alerts, arr, aurral, beszel, jellyfin, kavita, lazylibrarian, nyaa, seerr};

pub enum App {
    Jellyfin(Http, Option<Watching>),
    Kavita(Http, String),
    Arr(arr::Arr, Http, Option<String>),
    Prowlarr(Http, Option<String>),
    Aurral(Http),
    Seerr(Http),
    LazyLibrarian(Http),
    Beszel(beszel::Beszel),
}

impl App {
    pub fn name(&self) -> &'static str {
        match self {
            App::Jellyfin(..) => "Jellyfin",
            App::Kavita(..) => "Kavita",
            App::Arr(arr, ..) => arr.name,
            App::Prowlarr(..) => "Prowlarr",
            App::Aurral(_) => "Aurral",
            App::Seerr(_) => "Seerr",
            App::LazyLibrarian(_) => "LazyLibrarian",
            App::Beszel(_) => "Beszel",
        }
    }

    pub fn enforce(&self, every: Option<&[Account]>) -> Result<usize, String> {
        let active: Option<Vec<Account>> = every.map(|accounts| {
            accounts
                .iter()
                .filter(|account| !account.disabled)
                .cloned()
                .collect()
        });
        let known = active.as_deref();
        let accounts = known.unwrap_or_default();
        match self {
            App::Jellyfin(api, watching) => {
                let settings = jellyfin::enforce(api, every.unwrap_or_default());
                let playbacks = match (watching, known) {
                    (Some(watching), Some(accounts)) => watching::enforce(api, accounts, watching),
                    (Some(_), None) => Err("cannot tell the Friends without the Accounts".into()),
                    (None, _) => Ok(0),
                };
                both(settings, playbacks)
            }
            App::Kavita(api, authority) => kavita::enforce(api, accounts, authority),
            App::Arr(arr, api, webhook) => {
                let settings = arr::enforce(arr, api, accounts);
                let alerts = match webhook {
                    Some(webhook) => alerts::enforce(arr.name, api, webhook),
                    None => Ok(0),
                };
                both(settings, alerts)
            }
            App::Prowlarr(api, Some(_)) => alerts::retire("Prowlarr", api),
            App::Prowlarr(_, None) => Ok(0),
            App::Aurral(api) => aurral::enforce(api),
            App::Seerr(api) => seerr::enforce(api),
            App::LazyLibrarian(api) => lazylibrarian::enforce(api),
            App::Beszel(beszel) => beszel.enforce(),
        }
    }

    pub fn search(&self) -> Result<(), String> {
        match self {
            App::Arr(arr, api, _) => arr::search_missing(arr, api),
            _ => Ok(()),
        }
    }

    pub fn reserve(&self, nyaa_only: bool) -> Result<usize, String> {
        match self {
            App::Arr(arr, api, _) => nyaa::reserve(arr, api, nyaa_only),
            App::Seerr(api) => seerr::reserve(api, nyaa_only),
            _ => Ok(0),
        }
    }

    pub fn housekeep(&self) -> Result<(), String> {
        match self {
            App::Arr(arr, api, _) => arr::housekeep(arr.name, api, arr.daily),
            App::Prowlarr(api, _) => arr::housekeep("Prowlarr", api, &arr::PROWLARR_DAILY),
            _ => Ok(()),
        }
    }
}

fn both(first: Result<usize, String>, second: Result<usize, String>) -> Result<usize, String> {
    match (first, second) {
        (Ok(first), Ok(second)) => Ok(first + second),
        (Err(error), Ok(_)) | (Ok(_), Err(error)) => Err(error),
        (Err(first), Err(second)) => Err(format!("{first}, {second}")),
    }
}

fn alerts_webhook(vars: impl Fn(&str) -> Option<String>) -> Option<String> {
    let read = |name: &str| {
        vars(name)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    match (
        read("DISCORD_ALERTS_WEBHOOK_ID"),
        read("DISCORD_ALERTS_WEBHOOK_TOKEN"),
    ) {
        (Some(id), Some(token)) => Some(alerts::webhook(&id, &token)),
        _ => None,
    }
}

pub fn nyaa_only(vars: impl Fn(&str) -> Option<String>) -> bool {
    vars("NYAA_ONLY").is_none_or(|value| value.trim() != "false")
}

pub fn apps(vars: impl Fn(&str) -> Option<String>) -> Vec<App> {
    let read = |name: &str| {
        vars(name)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let mut apps = vec![];
    let port = read("CADDY_HTTPS_PORT").unwrap_or_else(|| "443".into());
    let alerts = alerts_webhook(&vars);
    if let (Some(domain), Some(key)) = (read("DOMAIN"), read("JELLYFIN_API_KEY")) {
        let base = format!("https://jellyfin.{domain}:{port}");
        let watching = match (
            read("DISCORD_PLAYBACK_WEBHOOK_ID"),
            read("DISCORD_PLAYBACK_WEBHOOK_TOKEN"),
        ) {
            (Some(id), Some(token)) => Some(Watching::new(&id, &token, &base)),
            _ => None,
        };
        apps.push(App::Jellyfin(
            Http {
                base,
                header: Some(("Authorization", format!("MediaBrowser Token=\"{key}\""))),
            },
            watching,
        ));
    }
    if let (Some(domain), Some(key)) = (read("DOMAIN"), read("KAVITA_API_KEY")) {
        apps.push(App::Kavita(
            Http {
                base: format!("https://kavita.{domain}:{port}/api"),
                header: Some(("x-api-key", key)),
            },
            format!("https://auth.{domain}:{port}"),
        ));
    }
    for (arr, base, variable) in [
        (arr::radarr(), "http://radarr:7878/api/v3", "RADARR_API_KEY"),
        (arr::sonarr(), "http://sonarr:8989/api/v3", "SONARR_API_KEY"),
    ] {
        if let Some(key) = read(variable) {
            let api = Http {
                base: base.into(),
                header: Some(("X-Api-Key", key)),
            };
            apps.push(App::Arr(arr, api, alerts.clone()));
        }
    }
    if let Some(key) = read("PROWLARR_API_KEY") {
        apps.push(App::Prowlarr(
            Http {
                base: "http://prowlarr:9696/api/v1".into(),
                header: Some(("X-Api-Key", key)),
            },
            alerts.clone(),
        ));
    }
    if let (Some(domain), Some(key)) = (read("DOMAIN"), read("AURRAL_API_KEY")) {
        apps.push(App::Aurral(Http {
            base: format!("https://aurral.{domain}:{port}/api"),
            header: Some(("X-Api-Key", key)),
        }));
    }
    if let (Some(domain), Some(key)) = (read("DOMAIN"), read("SEERR_API_KEY")) {
        apps.push(App::Seerr(Http {
            base: format!("https://seerr.{domain}:{port}/api/v1"),
            header: Some(("X-Api-Key", key)),
        }));
    }
    if let Some(key) = read("LAZYLIBRARIAN_API_KEY") {
        apps.push(App::LazyLibrarian(Http {
            base: format!("http://lazylibrarian:5299/api?apikey={key}"),
            header: None,
        }));
    }
    if let (Some(email), Some(password), Some(id), Some(token)) = (
        read("BESZEL_EMAIL"),
        read("BESZEL_PASSWORD"),
        read("DISCORD_ALERTS_WEBHOOK_ID"),
        read("DISCORD_ALERTS_WEBHOOK_TOKEN"),
    ) {
        apps.push(App::Beszel(beszel::Beszel {
            base: "http://beszel:8090/api".into(),
            email,
            password,
            webhook: beszel::webhook(&id, &token),
            disk: read("BESZEL_DISK_ALERT_PERCENT"),
            temperature: read("BESZEL_TEMPERATURE_ALERT_CELSIUS"),
            memory: read("BESZEL_MEMORY_ALERT_PERCENT"),
        }));
    }
    apps
}

pub fn directory(vars: impl Fn(&str) -> Option<String>) -> Option<Directory> {
    vars("LLDAP_POLICY_PASSWORD")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(|password| Directory {
            base: "http://lldap:17170".into(),
            ldap: "lldap:3890".into(),
            base_dn: "dc=jellynas".into(),
            password,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    fn secret(api: &Http) -> Option<&str> {
        api.header.as_ref().map(|(_, value)| value.as_str())
    }

    #[test]
    fn the_anime_keep_to_nyaa_unless_told_otherwise() {
        assert!(nyaa_only(vars(&[])));
        assert!(nyaa_only(vars(&[("NYAA_ONLY", "")])));
        assert!(nyaa_only(vars(&[("NYAA_ONLY", "true")])));
        assert!(!nyaa_only(vars(&[("NYAA_ONLY", "false")])));
    }

    #[test]
    fn every_app_with_a_key_is_kept() {
        let found = apps(vars(&[
            ("DOMAIN", "example.org"),
            ("CADDY_HTTPS_PORT", "50000"),
            ("JELLYFIN_API_KEY", "j"),
            ("DISCORD_PLAYBACK_WEBHOOK_ID", "w"),
            ("DISCORD_PLAYBACK_WEBHOOK_TOKEN", "t"),
            ("KAVITA_API_KEY", "k"),
            ("RADARR_API_KEY", "r"),
            ("SONARR_API_KEY", "s"),
            ("PROWLARR_API_KEY", "p"),
            ("DISCORD_ALERTS_WEBHOOK_ID", "1"),
            ("DISCORD_ALERTS_WEBHOOK_TOKEN", "secret"),
            ("AURRAL_API_KEY", "a"),
            ("SEERR_API_KEY", "e"),
            ("LAZYLIBRARIAN_API_KEY", "l"),
            ("BESZEL_EMAIL", "admin@example.org"),
            ("BESZEL_PASSWORD", "b"),
            ("BESZEL_DISK_ALERT_PERCENT", "90"),
            ("BESZEL_MEMORY_ALERT_PERCENT", ""),
        ]));
        let names: Vec<&str> = found.iter().map(App::name).collect();
        let expected = [
            "Jellyfin",
            "Kavita",
            "Radarr",
            "Sonarr",
            "Prowlarr",
            "Aurral",
            "Seerr",
            "LazyLibrarian",
            "Beszel",
        ];
        assert_eq!(expected.to_vec(), names);
        let App::Jellyfin(api, watching) = &found[0] else {
            panic!("Jellyfin comes first")
        };
        let watching = watching.as_ref().unwrap();
        assert_eq!("https://discord.com/api/webhooks/w/t", watching.webhook);
        assert_eq!("https://jellyfin.example.org:50000", watching.server);
        assert_eq!("https://jellyfin.example.org:50000", api.base);
        assert_eq!(Some("MediaBrowser Token=\"j\""), secret(api));
        let App::Kavita(api, authority) = &found[1] else {
            panic!("Kavita comes second")
        };
        assert_eq!("https://kavita.example.org:50000/api", api.base);
        assert_eq!(Some("k"), secret(api));
        assert_eq!("https://auth.example.org:50000", authority);
        let hook = "https://discord.com/api/webhooks/1/secret";
        let App::Arr(_, api, alerts) = &found[2] else {
            panic!("Radarr comes third")
        };
        assert_eq!("http://radarr:7878/api/v3", api.base);
        assert_eq!(Some("r"), secret(api));
        assert_eq!(Some(hook), alerts.as_deref());
        let App::Prowlarr(api, alerts) = &found[4] else {
            panic!("Prowlarr comes fifth")
        };
        assert_eq!("http://prowlarr:9696/api/v1", api.base);
        assert_eq!(Some("p"), secret(api));
        assert_eq!(Some(hook), alerts.as_deref());
        let App::Aurral(api) = &found[5] else {
            panic!("Aurral comes sixth")
        };
        assert_eq!("https://aurral.example.org:50000/api", api.base);
        assert_eq!(Some("a"), secret(api));
        let App::Seerr(api) = &found[6] else {
            panic!("Seerr comes seventh")
        };
        assert_eq!("https://seerr.example.org:50000/api/v1", api.base);
        assert_eq!(Some("e"), secret(api));
        let App::LazyLibrarian(api) = &found[7] else {
            panic!("LazyLibrarian comes eighth")
        };
        assert_eq!("http://lazylibrarian:5299/api?apikey=l", api.base);
        assert_eq!(None, secret(api));
        let App::Beszel(beszel) = &found[8] else {
            panic!("Beszel comes ninth")
        };
        assert_eq!("http://beszel:8090/api", beszel.base);
        assert_eq!("discord://secret@1", beszel.webhook);
        assert_eq!(Some("90"), beszel.disk.as_deref());
        assert_eq!(None, beszel.memory);
    }

    #[test]
    fn an_app_without_a_key_is_skipped() {
        let found = apps(vars(&[("DOMAIN", "example.org"), ("SONARR_API_KEY", " ")]));
        assert!(found.is_empty());
    }

    #[test]
    fn prowlarr_without_the_alerts_webhook_keeps_nothing() {
        let found = apps(vars(&[("PROWLARR_API_KEY", "p"), ("RADARR_API_KEY", "r")]));
        let names: Vec<&str> = found.iter().map(App::name).collect();
        assert_eq!(vec!["Radarr", "Prowlarr"], names);
        assert_eq!(Ok(0), found[1].enforce(Some(&[])));
    }

    #[test]
    fn beszel_needs_the_alerts_webhook() {
        let found = apps(vars(&[("BESZEL_EMAIL", "e"), ("BESZEL_PASSWORD", "p")]));
        assert!(found.is_empty());
    }

    #[test]
    fn jellyfin_defaults_to_the_https_port() {
        let found = apps(vars(&[
            ("DOMAIN", "example.org"),
            ("JELLYFIN_API_KEY", "j"),
        ]));
        let App::Jellyfin(api, watching) = &found[0] else {
            panic!("Jellyfin is kept")
        };
        assert_eq!("https://jellyfin.example.org:443", api.base);
        assert!(watching.is_none());
    }

    #[test]
    fn the_private_libraries_need_the_password_of_policy_in_lldap() {
        assert!(directory(vars(&[("LLDAP_POLICY_PASSWORD", " ")])).is_none());
        let found = directory(vars(&[("LLDAP_POLICY_PASSWORD", "p")])).unwrap();
        assert_eq!("http://lldap:17170", found.base);
        assert_eq!("lldap:3890", found.ldap);
        assert_eq!("dc=jellynas", found.base_dn);
        assert_eq!("p", found.password);
    }
}
