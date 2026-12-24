mod arr;
mod aurral;
mod cross_seed;
mod cutoff;
mod diagnose;
mod downloads;
mod farm;
mod lazylibrarian;
mod menu;
mod nas;
mod nas_health;
mod report;
mod saved;
mod seerr;
mod table;

use arr::Kind;
use jiff::Timestamp;
use menu::Action;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::{env, process, thread};

const USAGE: &str =
    "Usage: checkup [all|radarr|sonarr|lazylibrarian|aurral|cross-seed|seerr|nas|farm|downloads]
       checkup run <action>...
       checkup diagnose <container>";
const LANES: usize = 2;

struct App {
    name: &'static str,
    script: fn() -> String,
    show: fn(&str),
    actions: fn(&str) -> Vec<Action>,
}

const APPS: [App; 9] = [
    App {
        name: "sonarr",
        script: || arr::script(Kind::Sonarr),
        show: |text| arr::show(Kind::Sonarr, text),
        actions: |text| arr::actions(Kind::Sonarr, text),
    },
    App {
        name: "radarr",
        script: || arr::script(Kind::Radarr),
        show: |text| arr::show(Kind::Radarr, text),
        actions: |text| arr::actions(Kind::Radarr, text),
    },
    App {
        name: "aurral",
        script: || nas::check("aurral"),
        show: aurral::show,
        actions: aurral::actions,
    },
    App {
        name: "nas",
        script: || nas::check("nas"),
        show: nas_health::show,
        actions: nas_health::actions,
    },
    App {
        name: "lazylibrarian",
        script: || nas::check("lazylibrarian"),
        show: lazylibrarian::show,
        actions: lazylibrarian::actions,
    },
    App {
        name: "farm",
        script: || nas::check("farm"),
        show: farm::show,
        actions: farm::actions,
    },
    App {
        name: "seerr",
        script: seerr::script,
        show: seerr::show,
        actions: seerr::actions,
    },
    App {
        name: "cross-seed",
        script: cross_seed::script,
        show: cross_seed::show,
        actions: cross_seed::actions,
    },
    App {
        name: "downloads",
        script: downloads::script,
        show: downloads::show,
        actions: downloads::actions,
    },
];

fn in_lanes<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = Mutex::new(0..items.len());
    let done = Mutex::new(BTreeMap::new());
    thread::scope(|scope| {
        for _ in 0..LANES {
            scope.spawn(|| {
                loop {
                    let Some(index) = next.lock().expect("no lane fails").next() else {
                        break;
                    };
                    let result = work(&items[index]);
                    done.lock().expect("no lane fails").insert(index, result);
                }
            });
        }
    });
    done.into_inner()
        .expect("no lane fails")
        .into_values()
        .collect()
}

fn check(apps: &[&App]) -> Result<(), String> {
    let start = Timestamp::now();
    let elapsed = || Timestamp::now().duration_since(start).as_secs();
    if let Err(error) = nas::update_clone() {
        println!("The Clone was not updated: {error}");
    }
    eprintln!("Clone updated after {} s", elapsed());
    let texts = in_lanes(apps, |app| {
        let text = nas::run_read(&(app.script)());
        eprintln!("{} read after {} s", app.name, elapsed());
        text
    });
    let mut actions = vec![];
    for (app, text) in apps.iter().zip(texts) {
        println!("\n==================== {} ====================", app.name);
        match text {
            Ok(text) => {
                (app.show)(&text);
                actions.extend((app.actions)(&text));
                saved::write(app.name, &text)?;
            }
            Err(error) => {
                println!("\nProblems\n  [error] {}: {error}", app.name);
                saved::remove(app.name)?;
            }
        }
    }
    menu::serve(actions, |app| follow(app, Timestamp::now()))
}

fn follow(app: &str, start: Timestamp) {
    if let Err(error) = arr::grabbed(app, start) {
        println!("Cannot follow the search: {error}");
    }
}

fn picked(
    ids: &[String],
    read: impl Fn(&str) -> Result<String, String>,
) -> Result<Vec<Action>, String> {
    ids.iter()
        .map(|id| {
            let name = id.split(':').next().unwrap_or_default();
            let app = APPS
                .iter()
                .find(|app| app.name == name)
                .ok_or(format!("No app has the action {id}"))?;
            (app.actions)(&read(name)?)
                .into_iter()
                .find(|action| action.id == *id)
                .ok_or(format!("The last checkup did not offer {id}"))
        })
        .collect()
}

fn run(ids: &[String]) -> Result<(), String> {
    if ids.is_empty() {
        return Err(USAGE.into());
    }
    let actions = picked(ids, saved::read)?;
    let start = Timestamp::now();
    let mut searched = BTreeSet::new();
    let mut failed = 0;
    for action in &actions {
        match action.run() {
            Ok(()) => searched.extend(action.follow),
            Err(error) => {
                failed += 1;
                println!("Failed: {error}");
            }
        }
    }
    let searched: Vec<&str> = searched.into_iter().collect();
    in_lanes(&searched, |app| follow(app, start));
    if failed > 0 {
        return Err(format!("{failed} of {} actions failed", actions.len()));
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("all") | None => check(&APPS.iter().collect::<Vec<_>>()),
        Some("run") => run(&args[1..]),
        Some("diagnose") => match args.get(1) {
            Some(app) => diagnose::run(app),
            None => Err(USAGE.into()),
        },
        Some(name) => match APPS.iter().find(|app| app.name == name) {
            Some(app) => check(&[app]),
            None => Err(USAGE.into()),
        },
    };
    if let Err(error) = result {
        eprintln!("{error}");
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAUSED: &str = r#"@@ stopped
[{"hash": "aa", "size": 1, "category": "movies", "name": "Heat"}, {"hash": "bb", "size": 2, "category": "movies", "name": "Dune"}]
@@ radarr
[{"hash": "AA", "id": 4, "title": "Heat"}, {"hash": "BB", "id": 12, "title": "Dune"}]
@@ sonarr
[]
"#;

    fn ids(asked: &[&str]) -> Result<Vec<String>, String> {
        let asked: Vec<String> = asked.iter().map(|id| id.to_string()).collect();
        picked(&asked, |_| Ok(PAUSED.into()))
            .map(|actions| actions.into_iter().map(|action| action.id).collect())
    }

    #[test]
    fn the_actions_are_picked_by_their_id_in_the_order_asked() {
        assert_eq!(
            Ok(vec![
                "downloads:movie-4".to_string(),
                "downloads:all".to_string()
            ]),
            ids(&["downloads:movie-4", "downloads:all"])
        );
    }

    #[test]
    fn one_action_never_offered_stops_them_all() {
        assert_eq!(
            Err("The last checkup did not offer downloads:movie-9".to_string()),
            ids(&["downloads:movie-4", "downloads:movie-9"])
        );
        assert_eq!(
            Err("No app has the action plex:all".to_string()),
            ids(&["plex:all"])
        );
    }

    #[test]
    fn the_lanes_keep_the_order_and_never_run_more_than_two_at_once() {
        let running = Mutex::new((0, 0));
        let found = in_lanes(&[30, 5, 10, 1], |wait| {
            {
                let mut running = running.lock().unwrap();
                running.0 += 1;
                running.1 = running.1.max(running.0);
            }
            thread::sleep(std::time::Duration::from_millis(*wait));
            running.lock().unwrap().0 -= 1;
            *wait
        });
        assert_eq!(vec![30, 5, 10, 1], found);
        assert_eq!(2, running.into_inner().unwrap().1);
    }
}
