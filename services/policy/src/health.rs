use crate::api::Api;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub const LASTING: Duration = Duration::from_secs(2 * 3600);
pub const QUIET: Duration = Duration::from_secs(10 * 60);
const ORANGE: u32 = 0xF5_A6_23;
const RED: u32 = 0xE7_4C_3C;
const GREEN: u32 = 0x2E_CC_71;

#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub source: String,
    pub message: String,
    pub error: bool,
}

#[derive(Debug, PartialEq)]
pub enum News {
    Lasting(Issue),
    Gone(Issue),
}

struct Open {
    issue: Issue,
    since: Instant,
    seen: Instant,
    told: bool,
}

pub struct Watch {
    app: &'static str,
    open: BTreeMap<String, Open>,
    last_error: Option<String>,
}

pub fn parse(health: &Value) -> Vec<Issue> {
    health
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let error = match item["type"].as_str()? {
                "warning" => false,
                "error" => true,
                _ => return None,
            };
            Some(Issue {
                source: item["source"].as_str()?.into(),
                message: item["message"].as_str().unwrap_or_default().into(),
                error,
            })
        })
        .collect()
}

fn lasting() -> String {
    let minutes = LASTING.as_secs() / 60;
    match minutes {
        60 => "1 hour".into(),
        _ if minutes.is_multiple_of(60) => format!("{} hours", minutes / 60),
        _ => format!("{minutes} minutes"),
    }
}

pub fn message(app: &str, news: &News) -> Value {
    let (title, issue, color) = match news {
        News::Lasting(issue) => (
            format!("{} for {}", issue.source, lasting()),
            issue,
            if issue.error { RED } else { ORANGE },
        ),
        News::Gone(issue) => (format!("{} resolved", issue.source), issue, GREEN),
    };
    json!({
        "username": app,
        "allowed_mentions": {"parse": []},
        "embeds": [{"title": title, "description": issue.message, "color": color}],
    })
}

impl Watch {
    pub fn new(app: &'static str) -> Self {
        Watch {
            app,
            open: BTreeMap::new(),
            last_error: None,
        }
    }

    pub fn step(&mut self, issues: Vec<Issue>, now: Instant) -> Vec<News> {
        for issue in issues {
            let open = self.open.entry(issue.source.clone()).or_insert(Open {
                issue: issue.clone(),
                since: now,
                seen: now,
                told: false,
            });
            open.issue = issue;
            open.seen = now;
        }
        let mut news = vec![];
        self.open.retain(|_, open| {
            let gone = now.duration_since(open.seen) >= QUIET;
            if gone && open.told {
                news.push(News::Gone(open.issue.clone()));
            }
            !gone
        });
        for open in self.open.values_mut() {
            if !open.told && open.seen == now && now.duration_since(open.since) >= LASTING {
                open.told = true;
                news.push(News::Lasting(open.issue.clone()));
            }
        }
        news
    }

    pub fn tend(&mut self, app: &impl Api, discord: &impl Api, now: Instant) {
        let issues = match app.get("/health") {
            Ok(health) => {
                self.last_error = None;
                parse(&health)
            }
            Err(error) => {
                if self.last_error.as_ref() != Some(&error) {
                    eprintln!("Cannot read the health of {}: {error}", self.app);
                    self.last_error = Some(error);
                }
                return;
            }
        };
        for news in self.step(issues, now) {
            match discord.send("POST", "", &message(self.app, &news)) {
                Ok(()) => println!("{} health: told {news:?}", self.app),
                Err(error) => eprintln!("Cannot tell the health of {}: {error}", self.app),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use std::collections::BTreeMap;

    const MINUTE: Duration = Duration::from_secs(60);
    const HOURS_2: u32 = 120;

    fn indexers(names: &str) -> Value {
        json!({
            "source": "IndexerStatusCheck",
            "type": "warning",
            "message": format!("Indexers unavailable due to failures: {names}"),
        })
    }

    fn issue(names: &str) -> Issue {
        parse(&json!([indexers(names)])).remove(0)
    }

    fn told(news: &[News]) -> Vec<String> {
        news.iter()
            .map(|news| match news {
                News::Lasting(issue) => format!("lasting {}", issue.message),
                News::Gone(issue) => format!("gone {}", issue.message),
            })
            .collect()
    }

    #[test]
    fn only_warnings_and_errors_count() {
        let health = json!([
            {"source": "UpdateCheck", "type": "notice", "message": "n"},
            {"source": "Ok", "type": "ok", "message": "o"},
            indexers("ALPHA"),
            {"source": "ApplicationStatusCheck", "type": "error", "message": "e"},
        ]);
        let found = parse(&health);
        assert_eq!(2, found.len());
        assert!(!found[0].error);
        assert_eq!("ApplicationStatusCheck", found[1].source);
        assert!(found[1].error);
    }

    #[test]
    fn an_issue_is_told_once_after_two_hours() {
        let start = Instant::now();
        let mut watch = Watch::new("Radarr");
        for minute in 0..HOURS_2 {
            assert!(
                watch
                    .step(vec![issue("ALPHA")], start + MINUTE * minute)
                    .is_empty()
            );
        }
        let news = watch.step(vec![issue("ALPHA")], start + MINUTE * HOURS_2);
        assert_eq!(
            vec!["lasting Indexers unavailable due to failures: ALPHA"],
            told(&news)
        );
        for minute in HOURS_2 + 1..HOURS_2 * 2 {
            assert!(
                watch
                    .step(vec![issue("ALPHA")], start + MINUTE * minute)
                    .is_empty()
            );
        }
    }

    #[test]
    fn an_issue_shorter_than_two_hours_is_never_told() {
        let start = Instant::now();
        let mut watch = Watch::new("Sonarr");
        for minute in 0..HOURS_2 - 1 {
            assert!(
                watch
                    .step(vec![issue("BETA")], start + MINUTE * minute)
                    .is_empty()
            );
        }
        for minute in HOURS_2 - 1..HOURS_2 * 2 {
            assert!(watch.step(vec![], start + MINUTE * minute).is_empty());
        }
    }

    #[test]
    fn an_issue_that_flips_every_minute_is_still_told_once() {
        let start = Instant::now();
        let mut watch = Watch::new("Prowlarr");
        let mut all = vec![];
        for minute in 0..HOURS_2 * 2 {
            let issues = if minute % 2 == 0 {
                vec![issue("ALPHA")]
            } else {
                vec![]
            };
            all.extend(watch.step(issues, start + MINUTE * minute));
        }
        assert_eq!(
            vec!["lasting Indexers unavailable due to failures: ALPHA"],
            told(&all)
        );
    }

    #[test]
    fn an_issue_told_is_resolved_once_quiet_for_ten_minutes() {
        let start = Instant::now();
        let mut watch = Watch::new("Prowlarr");
        for minute in 0..=HOURS_2 {
            watch.step(vec![issue("ALPHA")], start + MINUTE * minute);
        }
        for minute in HOURS_2 + 1..HOURS_2 + 10 {
            assert!(watch.step(vec![], start + MINUTE * minute).is_empty());
        }
        let news = watch.step(vec![], start + MINUTE * (HOURS_2 + 10));
        assert_eq!(
            vec!["gone Indexers unavailable due to failures: ALPHA"],
            told(&news)
        );
        assert!(
            watch
                .step(vec![], start + MINUTE * (HOURS_2 + 11))
                .is_empty()
        );
    }

    #[test]
    fn the_latest_message_of_an_issue_is_told() {
        let start = Instant::now();
        let mut watch = Watch::new("Prowlarr");
        for minute in 0..HOURS_2 {
            watch.step(vec![issue("ALPHA")], start + MINUTE * minute);
        }
        let news = watch.step(vec![issue("ALPHA, BETA")], start + MINUTE * HOURS_2);
        assert_eq!(
            vec!["lasting Indexers unavailable due to failures: ALPHA, BETA"],
            told(&news)
        );
    }

    #[test]
    fn tending_posts_each_news_to_discord_under_the_name_of_the_app() {
        let start = Instant::now();
        let sonarr = Fake::new(BTreeMap::from([(
            "/health".into(),
            json!([indexers("BETA (Prowlarr)")]),
        )]));
        let discord = Fake::new(BTreeMap::new());
        let mut watch = Watch::new("Sonarr");
        for minute in 0..=HOURS_2 {
            watch.tend(&sonarr, &discord, start + MINUTE * minute);
        }
        assert_eq!(vec!["POST "], discord.paths());
        let posted = discord.body(0);
        assert_eq!(json!("Sonarr"), posted["username"]);
        let embed = &posted["embeds"][0];
        assert_eq!(json!("IndexerStatusCheck for 2 hours"), embed["title"]);
        assert_eq!(
            json!("Indexers unavailable due to failures: BETA (Prowlarr)"),
            embed["description"]
        );
        assert_eq!(json!(ORANGE), embed["color"]);
    }

    #[test]
    fn an_unreachable_app_tells_nothing() {
        let start = Instant::now();
        let prowlarr = Fake::new(BTreeMap::new());
        let discord = Fake::new(BTreeMap::new());
        let mut watch = Watch::new("Prowlarr");
        for minute in 0..HOURS_2 * 2 {
            watch.tend(&prowlarr, &discord, start + MINUTE * minute);
        }
        assert!(discord.paths().is_empty());
    }

    #[test]
    fn a_resolved_issue_is_green() {
        let posted = message("Prowlarr", &News::Gone(issue("ALPHA")));
        assert_eq!(
            json!("IndexerStatusCheck resolved"),
            posted["embeds"][0]["title"]
        );
        assert_eq!(json!(GREEN), posted["embeds"][0]["color"]);
    }
}
