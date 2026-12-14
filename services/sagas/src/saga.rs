use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const FILES: [(&str, &str); 26] = [
    ("marvel", include_str!("../sagas/marvel.json")),
    ("harry-potter", include_str!("../sagas/harry-potter.json")),
    ("middle-earth", include_str!("../sagas/middle-earth.json")),
    ("star-wars", include_str!("../sagas/star-wars.json")),
    ("westeros", include_str!("../sagas/westeros.json")),
    ("breaking-bad", include_str!("../sagas/breaking-bad.json")),
    ("hannibal", include_str!("../sagas/hannibal.json")),
    ("mad-max", include_str!("../sagas/mad-max.json")),
    (
        "planet-of-the-apes",
        include_str!("../sagas/planet-of-the-apes.json"),
    ),
    ("dune", include_str!("../sagas/dune.json")),
    ("pirates", include_str!("../sagas/pirates.json")),
    ("shrek", include_str!("../sagas/shrek.json")),
    ("kingsman", include_str!("../sagas/kingsman.json")),
    ("poirot", include_str!("../sagas/poirot.json")),
    ("hunger-games", include_str!("../sagas/hunger-games.json")),
    ("blade-runner", include_str!("../sagas/blade-runner.json")),
    ("the-boys", include_str!("../sagas/the-boys.json")),
    (
        "sword-art-online",
        include_str!("../sagas/sword-art-online.json"),
    ),
    ("psycho-pass", include_str!("../sagas/psycho-pass.json")),
    ("slime", include_str!("../sagas/slime.json")),
    ("konosuba", include_str!("../sagas/konosuba.json")),
    ("danmachi", include_str!("../sagas/danmachi.json")),
    (
        "hayao-miyazaki",
        include_str!("../sagas/hayao-miyazaki.json"),
    ),
    (
        "mads-mikkelsen",
        include_str!("../sagas/mads-mikkelsen.json"),
    ),
    (
        "leonardo-dicaprio",
        include_str!("../sagas/leonardo-dicaprio.json"),
    ),
    (
        "joaquin-phoenix",
        include_str!("../sagas/joaquin-phoenix.json"),
    ),
];
const TMDB_IMAGES: &str = "https://image.tmdb.org/t/p";

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Movie,
    Tv,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Branch {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub parallel: bool,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Character {
    pub name: String,
    pub actor: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Special {
    pub show: u64,
    pub episodes: Vec<u32>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Node {
    #[serde(rename = "id")]
    pub key: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub tmdb: u64,
    pub title: String,
    pub released: String,
    pub branch: String,
    pub group: String,
    #[serde(default)]
    pub season: Option<u32>,
    #[serde(default)]
    pub special: Option<Special>,
    #[serde(default)]
    pub joins: Vec<String>,
    #[serde(default)]
    pub introduces: Vec<Character>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Saga {
    pub id: String,
    pub name: String,
    pub accent: String,
    #[serde(default)]
    pub filmography: bool,
    pub branches: Vec<Branch>,
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub story: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Owned {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OwnedSeason {
    pub id: String,
    pub episodes: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Show {
    pub id: String,
    pub name: String,
    pub seasons: BTreeMap<u32, OwnedSeason>,
    pub specials: BTreeMap<u32, String>,
}

#[derive(Clone, Debug, Default)]
pub struct Library {
    pub movies: BTreeMap<u64, Owned>,
    pub shows: BTreeMap<u64, Show>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeasonDetail {
    pub poster: Option<String>,
    pub date: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detail {
    pub title: Option<String>,
    pub poster: Option<String>,
    pub date: Option<String>,
    pub seasons: BTreeMap<u32, SeasonDetail>,
    pub cast: BTreeMap<String, String>,
}

pub type Details = BTreeMap<(Kind, u64), Detail>;

pub fn load() -> Result<Vec<Saga>, String> {
    FILES
        .iter()
        .map(|(id, text)| {
            let saga: Saga =
                serde_json::from_str(text).map_err(|error| format!("{id}: {error}"))?;
            check(&saga).map_err(|error| format!("{id}: {error}"))?;
            Ok(saga)
        })
        .collect()
}

fn is_date(text: &str) -> bool {
    text.parse::<jiff::civil::Date>().is_ok()
}

pub fn check(saga: &Saga) -> Result<(), String> {
    let branches: BTreeSet<&str> = saga
        .branches
        .iter()
        .map(|branch| branch.id.as_str())
        .collect();
    if saga.branches.first().is_none_or(|branch| branch.parallel) {
        return Err("the first branch must be the main line".into());
    }
    let mut keys = BTreeSet::new();
    for node in &saga.nodes {
        if !keys.insert(node.key.as_str()) {
            return Err(format!("{} comes twice", node.key));
        }
        if !branches.contains(node.branch.as_str()) {
            return Err(format!(
                "{} sits on the unknown branch {}",
                node.key, node.branch
            ));
        }
        if !is_date(&node.released) {
            return Err(format!("{} has no release date", node.key));
        }
        match (node.kind, node.season) {
            (Kind::Tv, None) => return Err(format!("{} is a show without a season", node.key)),
            (Kind::Movie, Some(_)) => return Err(format!("{} is a movie with a season", node.key)),
            _ => {}
        }
        if let Some(special) = &node.special
            && (node.kind == Kind::Tv || special.episodes.is_empty())
        {
            return Err(format!("{} is no movie filed as a special", node.key));
        }
    }
    for node in &saga.nodes {
        if let Some(lost) = node.joins.iter().find(|key| !keys.contains(key.as_str())) {
            return Err(format!("{} joins the unknown step {lost}", node.key));
        }
    }
    if saga.filmography {
        return if saga.story.is_empty() {
            Ok(())
        } else {
            Err("a filmography has no story order".into())
        };
    }
    let story: BTreeSet<&str> = saga.story.iter().map(String::as_str).collect();
    if story.len() != saga.story.len() {
        return Err("the story order holds a step twice".into());
    }
    if story != keys {
        let missing: Vec<&str> = keys.symmetric_difference(&story).copied().collect();
        return Err(format!(
            "the story order and the steps differ on {}",
            missing.join(", ")
        ));
    }
    Ok(())
}

impl Saga {
    pub fn wanted(&self) -> impl Iterator<Item = (Kind, u64)> + '_ {
        self.nodes.iter().map(|node| (node.kind, node.tmdb))
    }

    pub fn shows(&self) -> impl Iterator<Item = u64> + '_ {
        self.nodes.iter().filter_map(|node| match &node.special {
            Some(special) => Some(special.show),
            None => (node.kind == Kind::Tv).then_some(node.tmdb),
        })
    }
}

fn image(size: &str, path: &Option<String>) -> Value {
    match path {
        Some(path) => json!(format!("{TMDB_IMAGES}/{size}{path}")),
        None => Value::Null,
    }
}

fn season_title(name: &str, season: u32) -> String {
    format!("{name} · Saison {season}")
}

fn parts(node: &Node, library: &Library) -> Vec<String> {
    let Some(special) = &node.special else {
        return vec![];
    };
    if library.movies.contains_key(&node.tmdb) {
        return vec![];
    }
    let held = library.shows.get(&special.show).map(|show| &show.specials);
    special
        .episodes
        .iter()
        .map(|number| held?.get(number).cloned())
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

struct Step {
    value: Value,
    date: String,
    title: String,
}

fn step(node: &Node, library: &Library, details: &Details, today: &str) -> Step {
    let detail = details
        .get(&(node.kind, node.tmdb))
        .cloned()
        .unwrap_or_default();
    let season = node
        .season
        .and_then(|number| detail.seasons.get(&number))
        .cloned();
    let tmdb_poster = image(
        "w342",
        &season
            .as_ref()
            .and_then(|season| season.poster.clone())
            .or(detail.poster.clone()),
    );
    let date = match node.kind {
        Kind::Movie => detail.date.clone(),
        Kind::Tv => season.as_ref().and_then(|season| season.date.clone()),
    }
    .filter(|date| is_date(date))
    .unwrap_or_else(|| node.released.clone());
    let fallback = detail.title.clone().unwrap_or_else(|| node.title.clone());
    let parts = parts(node, library);
    let (item, episodes, title) = match (node.kind, node.season) {
        (Kind::Movie, _) => match library.movies.get(&node.tmdb) {
            Some(owned) => (Some(owned.id.clone()), None, owned.name.clone()),
            None => (parts.first().cloned(), None, fallback),
        },
        (Kind::Tv, Some(number)) => match library.shows.get(&node.tmdb) {
            Some(show) => match show.seasons.get(&number) {
                Some(owned) => (
                    Some(owned.id.clone()),
                    Some(owned.episodes),
                    season_title(&show.name, number),
                ),
                None => (None, None, season_title(&show.name, number)),
            },
            None => (None, None, season_title(&fallback, number)),
        },
        (Kind::Tv, None) => (None, None, fallback),
    };
    let poster = match &item {
        Some(_) if !parts.is_empty() && !tmdb_poster.is_null() => tmdb_poster.clone(),
        Some(id) => json!(format!(
            "/Items/{id}/Images/Primary?fillHeight=360&quality=90"
        )),
        None => tmdb_poster.clone(),
    };
    let characters: Vec<Value> = node
        .introduces
        .iter()
        .map(|character| {
            json!({
                "name": character.name,
                "actor": character.actor,
                "photo": image("w185", &detail.cast.get(&character.actor.to_lowercase()).cloned()),
            })
        })
        .collect();
    let kind = match node.kind {
        Kind::Movie => "movie",
        Kind::Tv => "tv",
    };
    let value = json!({
        "key": node.key,
        "title": title,
        "kind": if node.kind == Kind::Movie { "movie" } else { "season" },
        "season": node.season,
        "branch": node.branch,
        "group": node.group,
        "joins": node.joins,
        "item": item,
        "parts": parts,
        "seerr": format!("/go/seerr/{kind}/{}", node.tmdb),
        "episodes": episodes,
        "poster": poster,
        "fallback": tmdb_poster,
        "date": date,
        "out": date.as_str() <= today,
        "characters": characters,
    });
    Step { value, date, title }
}

pub fn resolve(saga: &Saga, library: &Library, details: &Details, today: &str) -> Value {
    let steps: Vec<(String, Step)> = saga
        .nodes
        .iter()
        .map(|node| (node.key.clone(), step(node, library, details, today)))
        .collect();
    let next = steps
        .iter()
        .filter(|(_, step)| step.date.as_str() > today)
        .min_by(|a, b| a.1.date.cmp(&b.1.date))
        .map(|(key, step)| json!({"key": key, "title": step.title, "date": step.date}));
    let mut release: Vec<(&str, &str)> = steps
        .iter()
        .map(|(key, step)| (step.date.as_str(), key.as_str()))
        .collect();
    release.sort_by(|a, b| a.0.cmp(b.0));
    let release: Vec<&str> = release.into_iter().map(|(_, key)| key).collect();
    let by_key: serde_json::Map<String, Value> = steps
        .iter()
        .map(|(key, step)| (key.clone(), step.value.clone()))
        .collect();
    json!({
        "id": saga.id,
        "name": saga.name,
        "accent": saga.accent,
        "filmography": saga.filmography,
        "branches": saga.branches.iter().map(|branch| json!({"id": branch.id, "name": branch.name, "parallel": branch.parallel})).collect::<Vec<_>>(),
        "orders": {"release": release, "story": saga.story},
        "next": next,
        "steps": by_key,
    })
}

pub fn summary(saga: &Saga, library: &Library, details: &Details, today: &str) -> Value {
    let whole = resolve(saga, library, details, today);
    let steps = whole["steps"].as_object().cloned().unwrap_or_default();
    let items: Vec<&Value> = steps
        .values()
        .map(|step| &step["item"])
        .filter(|item| !item.is_null())
        .collect();
    let episodes: serde_json::Map<String, Value> = steps
        .values()
        .filter(|step| !step["episodes"].is_null())
        .map(|step| {
            (
                step["item"].as_str().unwrap_or_default().to_string(),
                step["episodes"].clone(),
            )
        })
        .collect();
    let parts: serde_json::Map<String, Value> = steps
        .values()
        .filter(|step| {
            step["parts"]
                .as_array()
                .is_some_and(|parts| parts.len() > 1)
        })
        .map(|step| {
            (
                step["item"].as_str().unwrap_or_default().to_string(),
                step["parts"].clone(),
            )
        })
        .collect();
    let posters: Vec<Value> = whole["orders"]["release"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|key| steps.get(key.as_str().unwrap_or_default()))
        .filter(|step| {
            (step["kind"] == "movie" || step["season"] == 1)
                && step["out"] == true
                && !step["poster"].is_null()
        })
        .map(|step| step["poster"].clone())
        .take(5)
        .collect();
    json!({
        "id": saga.id,
        "name": saga.name,
        "accent": saga.accent,
        "filmography": saga.filmography,
        "steps": steps.len(),
        "items": items,
        "episodes": episodes,
        "parts": parts,
        "posters": posters,
        "next": whole["next"],
    })
}

pub fn library_from(items: &Value, episodes: &BTreeMap<String, Value>) -> Library {
    let mut library = Library::default();
    for item in items["Items"].as_array().into_iter().flatten() {
        let (Some(id), Some(name)) = (item["Id"].as_str(), item["Name"].as_str()) else {
            continue;
        };
        let Some(tmdb) = item["ProviderIds"]["Tmdb"]
            .as_str()
            .and_then(|tmdb| tmdb.parse::<u64>().ok())
        else {
            continue;
        };
        match item["Type"].as_str() {
            Some("Movie") => {
                library.movies.entry(tmdb).or_insert(Owned {
                    id: id.into(),
                    name: name.into(),
                });
            }
            Some("Series") => {
                let mut show = Show {
                    id: id.into(),
                    name: name.into(),
                    ..Show::default()
                };
                for episode in episodes
                    .get(id)
                    .and_then(|found| found["Items"].as_array())
                    .into_iter()
                    .flatten()
                {
                    let (Some(season_id), Some(number)) = (
                        episode["SeasonId"].as_str(),
                        episode["ParentIndexNumber"].as_u64(),
                    ) else {
                        continue;
                    };
                    if let (0, Some(special), Some(episode_id)) = (
                        number,
                        episode["IndexNumber"].as_u64(),
                        episode["Id"].as_str(),
                    ) {
                        show.specials.insert(special as u32, episode_id.into());
                    }
                    show.seasons
                        .entry(number as u32)
                        .or_insert(OwnedSeason {
                            id: season_id.into(),
                            episodes: 0,
                        })
                        .episodes += 1;
                }
                library.shows.entry(tmdb).or_insert(show);
            }
            _ => {}
        }
    }
    library
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

pub fn detail_from(kind: Kind, found: &Value) -> Detail {
    let cast = found["credits"]["cast"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|member| {
            Some((
                member["name"].as_str()?.to_lowercase(),
                text(&member["profilePath"])?,
            ))
        })
        .fold(BTreeMap::new(), |mut cast, (actor, photo)| {
            cast.entry(actor).or_insert(photo);
            cast
        });
    let seasons = found["seasons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|season| {
            Some((
                season["seasonNumber"].as_u64()? as u32,
                SeasonDetail {
                    poster: text(&season["posterPath"]),
                    date: text(&season["airDate"]),
                },
            ))
        })
        .collect();
    match kind {
        Kind::Movie => Detail {
            title: text(&found["title"]),
            poster: text(&found["posterPath"]),
            date: text(&found["releaseDate"]),
            seasons,
            cast,
        },
        Kind::Tv => Detail {
            title: text(&found["name"]),
            poster: text(&found["posterPath"]),
            date: text(&found["firstAirDate"]),
            seasons,
            cast,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(key: &str, kind: Kind, tmdb: u64, season: Option<u32>, released: &str) -> Node {
        Node {
            key: key.into(),
            kind,
            tmdb,
            title: format!("{key} title"),
            released: released.into(),
            branch: "main".into(),
            group: "Phase 1".into(),
            season,
            special: None,
            joins: vec![],
            introduces: vec![],
        }
    }

    fn saga() -> Saga {
        let mut first = node("first", Kind::Movie, 1, None, "2010-01-01");
        first.introduces = vec![Character {
            name: "Hero".into(),
            actor: "Jane Doe".into(),
        }];
        Saga {
            id: "test".into(),
            name: "Test".into(),
            accent: "#000000".into(),
            filmography: false,
            branches: vec![
                Branch {
                    id: "main".into(),
                    name: "Main".into(),
                    parallel: false,
                },
                Branch {
                    id: "remake".into(),
                    name: "Remake".into(),
                    parallel: true,
                },
            ],
            nodes: vec![
                first,
                node("show-1", Kind::Tv, 2, Some(1), "2012-01-01"),
                node("later", Kind::Movie, 3, None, "2030-01-01"),
                node("soon", Kind::Movie, 4, None, "2027-01-01"),
            ],
            story: vec![
                "show-1".into(),
                "first".into(),
                "soon".into(),
                "later".into(),
            ],
        }
    }

    fn library() -> Library {
        let items = json!({"Items": [
            {"Id": "m1", "Name": "Premier", "Type": "Movie", "ProviderIds": {"Tmdb": "1"}},
            {"Id": "s2", "Name": "La série", "Type": "Series", "ProviderIds": {"Tmdb": "2"}},
            {"Id": "x", "Name": "No id", "Type": "Movie", "ProviderIds": {}},
        ]});
        let episodes = BTreeMap::from([(
            "s2".to_string(),
            json!({"Items": (1..=10)
                .map(|index| json!({"SeasonId": "s2-1", "ParentIndexNumber": 1, "IndexNumber": index}))
                .chain([json!({"Name": "No season"})])
                .collect::<Vec<_>>()}),
        )]);
        library_from(&items, &episodes)
    }

    #[test]
    fn every_saga_of_the_repo_loads() {
        let sagas = load().unwrap();
        assert_eq!(FILES.len(), sagas.len());
        assert_eq!(
            vec!["marvel", "harry-potter", "middle-earth"],
            sagas
                .iter()
                .take(3)
                .map(|saga| saga.id.as_str())
                .collect::<Vec<_>>()
        );
        assert!(
            FILES
                .iter()
                .zip(&sagas)
                .all(|((file, _), saga)| *file == saga.id)
        );
    }

    #[test]
    fn a_story_order_must_hold_every_step_once() {
        let mut broken = saga();
        broken.story.pop();
        assert!(check(&broken).unwrap_err().contains("later"));
        let mut twice = saga();
        twice.story.push("first".into());
        assert!(check(&twice).is_err());
    }

    #[test]
    fn a_filmography_has_no_story_order() {
        let mut films = saga();
        films.filmography = true;
        assert!(check(&films).unwrap_err().contains("no story order"));
        films.story.clear();
        assert!(check(&films).is_ok());
        let resolved = resolve(&films, &library(), &Details::new(), "2026-12-10");
        assert_eq!(json!(true), resolved["filmography"]);
        assert_eq!(
            json!(["first", "show-1", "soon", "later"]),
            resolved["orders"]["release"]
        );
        let card = summary(&films, &library(), &Details::new(), "2026-12-10");
        assert_eq!(json!(true), card["filmography"]);
        films.filmography = false;
        assert!(check(&films).is_err());
    }

    #[test]
    fn a_show_needs_a_season_and_a_known_branch() {
        let mut broken = saga();
        broken.nodes[1].season = None;
        assert!(check(&broken).is_err());
        let mut lost = saga();
        lost.nodes[0].branch = "nowhere".into();
        assert!(check(&lost).is_err());
    }

    #[test]
    fn a_parallel_branch_is_told_apart_and_never_leads() {
        let resolved = resolve(&saga(), &library(), &Details::new(), "2026-12-10");
        assert_eq!(json!(false), resolved["branches"][0]["parallel"]);
        assert_eq!(json!(true), resolved["branches"][1]["parallel"]);
        let mut led = saga();
        led.branches.swap(0, 1);
        assert!(check(&led).unwrap_err().contains("main line"));
    }

    #[test]
    fn a_step_joins_only_a_known_step() {
        let mut crossed = saga();
        crossed.nodes[3].joins = vec!["first".into()];
        assert!(check(&crossed).is_ok());
        let resolved = resolve(&crossed, &library(), &Details::new(), "2026-12-10");
        assert_eq!(json!(["first"]), resolved["steps"]["soon"]["joins"]);
        crossed.nodes[3].joins = vec!["nowhere".into()];
        assert!(check(&crossed).unwrap_err().contains("nowhere"));
    }

    #[test]
    fn the_library_keeps_movies_and_the_seasons_that_hold_episodes() {
        let library = library();
        assert_eq!(
            Some("m1"),
            library.movies.get(&1).map(|owned| owned.id.as_str())
        );
        let show = &library.shows[&2];
        assert_eq!(vec![1], show.seasons.keys().copied().collect::<Vec<_>>());
        assert_eq!(10, show.seasons[&1].episodes);
        assert_eq!(1, library.movies.len());
    }

    #[test]
    fn an_owned_step_shows_the_name_and_the_poster_of_jellyfin() {
        let resolved = resolve(&saga(), &library(), &Details::new(), "2026-12-10");
        let first = &resolved["steps"]["first"];
        assert_eq!(json!("Premier"), first["title"]);
        assert_eq!(json!("m1"), first["item"]);
        assert!(
            first["poster"]
                .as_str()
                .unwrap()
                .starts_with("/Items/m1/Images/Primary")
        );
        let season = &resolved["steps"]["show-1"];
        assert_eq!(json!("La série · Saison 1"), season["title"]);
        assert_eq!(json!(10), season["episodes"]);
    }

    fn with_specials(numbers: &[u32]) -> Library {
        let items = json!({"Items": [
            {"Id": "s2", "Name": "La série", "Type": "Series", "ProviderIds": {"Tmdb": "2"}},
        ]});
        let episodes = BTreeMap::from([(
            "s2".to_string(),
            json!({"Items": numbers
                .iter()
                .map(|number| json!({"Id": format!("e{number}"), "SeasonId": "s2-0",
                    "ParentIndexNumber": 0, "IndexNumber": number}))
                .collect::<Vec<_>>()}),
        )]);
        library_from(&items, &episodes)
    }

    fn filed_as_specials(episodes: &[u32]) -> Saga {
        let mut filed = saga();
        filed.nodes[0].special = Some(Special {
            show: 2,
            episodes: episodes.to_vec(),
        });
        filed
    }

    #[test]
    fn a_movie_filed_as_specials_opens_them_under_its_own_title_and_poster() {
        let details = Details::from([(
            (Kind::Movie, 1),
            detail_from(
                Kind::Movie,
                &json!({"title": "Le film", "posterPath": "/p.jpg"}),
            ),
        )]);
        let filed = filed_as_specials(&[16, 17]);
        let library = with_specials(&[12, 16, 17]);
        let resolved = resolve(&filed, &library, &details, "2026-12-10");
        let first = &resolved["steps"]["first"];
        assert_eq!(json!("e16"), first["item"]);
        assert_eq!(json!(["e16", "e17"]), first["parts"]);
        assert_eq!(json!("Le film"), first["title"]);
        assert_eq!(
            json!("https://image.tmdb.org/t/p/w342/p.jpg"),
            first["poster"]
        );
        let card = summary(&filed, &library, &details, "2026-12-10");
        assert_eq!(json!({"e16": ["e16", "e17"]}), card["parts"]);
    }

    #[test]
    fn a_movie_lacking_one_of_its_specials_is_missing() {
        let resolved = resolve(
            &filed_as_specials(&[16, 17]),
            &with_specials(&[16]),
            &Details::new(),
            "2026-12-10",
        );
        assert_eq!(Value::Null, resolved["steps"]["first"]["item"]);
    }

    #[test]
    fn a_movie_of_the_library_wins_over_its_special() {
        let mut both = library();
        both.shows
            .get_mut(&2)
            .unwrap()
            .specials
            .insert(16, "e16".into());
        let resolved = resolve(
            &filed_as_specials(&[16]),
            &both,
            &Details::new(),
            "2026-12-10",
        );
        assert_eq!(json!("m1"), resolved["steps"]["first"]["item"]);
        assert_eq!(json!([]), resolved["steps"]["first"]["parts"]);
    }

    #[test]
    fn only_a_movie_is_filed_as_a_special() {
        assert!(check(&filed_as_specials(&[16])).is_ok());
        assert!(check(&filed_as_specials(&[])).is_err());
        let mut broken = saga();
        broken.nodes[1].special = Some(Special {
            show: 2,
            episodes: vec![1],
        });
        assert!(check(&broken).is_err());
    }

    #[test]
    fn a_missing_step_takes_the_title_and_poster_of_seerr() {
        let details = Details::from([(
            (Kind::Movie, 3),
            detail_from(
                Kind::Movie,
                &json!({"title": "Plus tard", "posterPath": "/p.jpg", "releaseDate": "2029-05-01"}),
            ),
        )]);
        let resolved = resolve(&saga(), &library(), &details, "2026-12-10");
        let later = &resolved["steps"]["later"];
        assert_eq!(json!("Plus tard"), later["title"]);
        assert_eq!(Value::Null, later["item"]);
        assert_eq!(
            json!("https://image.tmdb.org/t/p/w342/p.jpg"),
            later["poster"]
        );
        assert_eq!(json!("2029-05-01"), later["date"]);
        assert_eq!(json!(false), later["out"]);
    }

    #[test]
    fn a_step_links_to_its_page_in_seerr() {
        let resolved = resolve(&saga(), &library(), &Details::new(), "2026-12-10");
        assert_eq!(
            json!("/go/seerr/movie/3"),
            resolved["steps"]["later"]["seerr"]
        );
        assert_eq!(
            json!("/go/seerr/tv/2"),
            resolved["steps"]["show-1"]["seerr"]
        );
    }

    #[test]
    fn the_release_order_follows_the_dates_and_the_story_order_the_file() {
        let resolved = resolve(&saga(), &library(), &Details::new(), "2026-12-10");
        assert_eq!(
            json!(["first", "show-1", "soon", "later"]),
            resolved["orders"]["release"]
        );
        assert_eq!(
            json!(["show-1", "first", "soon", "later"]),
            resolved["orders"]["story"]
        );
    }

    #[test]
    fn the_countdown_aims_at_the_next_title_to_come_out() {
        let resolved = resolve(&saga(), &library(), &Details::new(), "2026-12-10");
        assert_eq!(json!("soon"), resolved["next"]["key"]);
        assert_eq!(json!("2027-01-01"), resolved["next"]["date"]);
        let after = resolve(&saga(), &library(), &Details::new(), "2031-01-01");
        assert_eq!(Value::Null, after["next"]);
    }

    #[test]
    fn a_character_gets_the_photo_of_its_actor() {
        let details = Details::from([(
            (Kind::Movie, 1),
            detail_from(
                Kind::Movie,
                &json!({"credits": {"cast": [{"name": "JANE DOE", "profilePath": "/jane.jpg"}, {"name": "Other", "profilePath": null}]}}),
            ),
        )]);
        let resolved = resolve(&saga(), &library(), &details, "2026-12-10");
        assert_eq!(
            json!("https://image.tmdb.org/t/p/w185/jane.jpg"),
            resolved["steps"]["first"]["characters"][0]["photo"]
        );
    }

    #[test]
    fn a_season_takes_its_own_poster_and_date_from_seerr() {
        let detail = detail_from(
            Kind::Tv,
            &json!({"name": "Show", "posterPath": "/show.jpg", "seasons": [{"seasonNumber": 1, "posterPath": "/s1.jpg", "airDate": "2012-03-04"}]}),
        );
        let resolved = resolve(
            &saga(),
            &Library::default(),
            &Details::from([((Kind::Tv, 2), detail)]),
            "2026-12-10",
        );
        let season = &resolved["steps"]["show-1"];
        assert_eq!(json!("Show · Saison 1"), season["title"]);
        assert_eq!(
            json!("https://image.tmdb.org/t/p/w342/s1.jpg"),
            season["poster"]
        );
        assert_eq!(json!("2012-03-04"), season["date"]);
    }

    #[test]
    fn the_summary_lists_the_items_and_their_episodes() {
        let summary = summary(&saga(), &library(), &Details::new(), "2026-12-10");
        assert_eq!(json!(4), summary["steps"]);
        assert_eq!(json!({"s2-1": 10}), summary["episodes"]);
        assert_eq!(2, summary["items"].as_array().unwrap().len());
        assert!(summary["posters"].as_array().unwrap().len() <= 5);
    }
}
