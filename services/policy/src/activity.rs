use crate::api::Api;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde_json::Value;
use std::path::Path;

pub type Seen = Vec<(String, Timestamp)>;

const AURRAL: &str = "select lower(trim(u.username)), max(seen.at) from users u
  join (select user_id, last_used_at as at from sessions
        union all select user_id, played_at from play_events) seen on seen.user_id = u.id
  where seen.at is not null group by 1 order by 1";
const AUTHELIA: &str = "select lower(trim(username)), time from authentication_logs
  where successful = 1 order by 1";

fn open(database: &Path) -> Result<rusqlite::Connection, String> {
    let location = database.display().to_string().replace('\\', "/");
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI;
    let mut last = format!("{location}: cannot be opened");
    for mode in ["mode=ro", "immutable=1"] {
        let opened =
            rusqlite::Connection::open_with_flags(format!("file:{location}?{mode}"), flags)
                .and_then(|connection| {
                    connection.query_row("select count(*) from sqlite_master", [], |_| Ok(()))?;
                    Ok(connection)
                });
        match opened {
            Ok(connection) => return Ok(connection),
            Err(error) => last = format!("{}: {error}", database.display()),
        }
    }
    Err(last)
}

fn rows<T: rusqlite::types::FromSql>(
    database: &Path,
    sql: &str,
) -> Result<Vec<(String, T)>, String> {
    let fail = |error: rusqlite::Error| format!("{}: {error}", database.display());
    let connection = open(database)?;
    let mut statement = connection.prepare(sql).map_err(fail)?;
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(fail)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(fail)
}

pub fn aurral(database: &Path) -> Result<Seen, String> {
    Ok(rows::<i64>(database, AURRAL)?
        .into_iter()
        .filter_map(|(name, at)| Some((name, Timestamp::from_millisecond(at).ok()?)))
        .collect())
}

pub fn authelia(database: &Path) -> Result<Seen, String> {
    let mut seen: Seen = vec![];
    for (name, time) in rows::<String>(database, AUTHELIA)? {
        let Some(time) = moment(&time) else {
            continue;
        };
        match seen.last_mut() {
            Some((last, latest)) if *last == name => *latest = (*latest).max(time),
            _ => seen.push((name, time)),
        }
    }
    Ok(seen)
}

pub fn moment(text: &str) -> Option<Timestamp> {
    text.parse::<Timestamp>().ok().or_else(|| {
        text.parse::<DateTime>()
            .ok()
            .and_then(|time| TimeZone::UTC.to_timestamp(time).ok())
    })
}

fn listed(users: &Value, name: &str, time: &str) -> Seen {
    users
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|user| {
            let name = user[name].as_str()?.trim().to_lowercase();
            let time = moment(user[time].as_str()?)?;
            (!name.is_empty()).then_some((name, time))
        })
        .collect()
}

pub fn jellyfin(api: &impl Api) -> Result<Seen, String> {
    Ok(listed(&api.get("/Users")?, "Name", "LastActivityDate"))
}

pub fn kavita(api: &impl Api) -> Result<Seen, String> {
    Ok(listed(&api.get("/users")?, "username", "lastActiveUtc"))
}

pub fn seerr(api: &impl Api) -> Result<Seen, String> {
    let users = api.get("/user?take=1000")?;
    let mut seen = vec![];
    for user in users["results"]
        .as_array()
        .ok_or("Seerr sent no list of users")?
    {
        let (Some(id), Some(name)) = (user["id"].as_u64(), user["jellyfinUsername"].as_str())
        else {
            continue;
        };
        let latest = api.get(&format!("/request?take=1&sort=added&requestedBy={id}"))?;
        if let Some(time) = latest["results"][0]["createdAt"].as_str().and_then(moment) {
            seen.push((name.trim().to_lowercase(), time));
        }
    }
    Ok(seen)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn jellyfin_gives_the_last_activity_of_each_user() {
        let pages = BTreeMap::from([(
            "/Users".to_string(),
            json!([
                {"Name": "Theo", "LastActivityDate": "2026-12-09T06:21:26.1260815Z"},
                {"Name": "nima"},
            ]),
        )]);
        assert_eq!(
            Ok(vec![(
                "theo".to_string(),
                at("2026-12-09T06:21:26.1260815Z")
            )]),
            jellyfin(&Fake::new(pages))
        );
    }

    #[test]
    fn kavita_gives_its_last_activity_in_utc_without_an_offset() {
        let pages = BTreeMap::from([(
            "/users".to_string(),
            json!([{"username": "pascal", "lastActiveUtc": "2026-12-08T00:40:07.4568105"}]),
        )]);
        assert_eq!(
            Ok(vec![(
                "pascal".to_string(),
                at("2026-12-08T00:40:07.4568105Z")
            )]),
            kavita(&Fake::new(pages))
        );
    }

    #[test]
    fn seerr_gives_the_latest_request_of_each_user() {
        let pages = BTreeMap::from([
            (
                "/user?take=1000".to_string(),
                json!({"results": [
                    {"id": 1, "jellyfinUsername": "amaroke"},
                    {"id": 7, "jellyfinUsername": "yann"},
                ]}),
            ),
            (
                "/request?take=1&sort=added&requestedBy=1".to_string(),
                json!({"results": [{"createdAt": "2026-12-07T10:10:13.000Z"}]}),
            ),
            (
                "/request?take=1&sort=added&requestedBy=7".to_string(),
                json!({"results": []}),
            ),
        ]);
        assert_eq!(
            Ok(vec![("amaroke".to_string(), at("2026-12-07T10:10:13Z"))]),
            seerr(&Fake::new(pages))
        );
    }

    fn database(sql: &str) -> tempfile::TempDir {
        let folder = tempfile::TempDir::new().unwrap();
        rusqlite::Connection::open(folder.path().join("app.db"))
            .unwrap()
            .execute_batch(sql)
            .unwrap();
        folder
    }

    #[test]
    fn aurral_gives_the_latest_session_or_play_of_each_user() {
        let folder = database(
            "create table users (id integer primary key, username text);
             create table sessions (user_id integer, last_used_at integer);
             create table play_events (user_id integer, played_at integer);
             insert into users values (1, 'Moutondu'), (2, 'yann'), (3, 'nima');
             insert into sessions values (1, 1796200000000), (2, null), (2, 1795600000000);
             insert into play_events values (1, 1796768924000);",
        );
        assert_eq!(
            Ok(vec![
                (
                    "moutondu".to_string(),
                    Timestamp::from_millisecond(1796768924000).unwrap()
                ),
                (
                    "yann".to_string(),
                    Timestamp::from_millisecond(1795600000000).unwrap()
                ),
            ]),
            aurral(&folder.path().join("app.db"))
        );
    }

    #[test]
    fn authelia_gives_the_last_successful_sign_in_of_each_user() {
        let folder = database(
            "create table authentication_logs (time datetime, successful boolean, username text);
             insert into authentication_logs values
               ('2026-11-21 17:24:20.668611208+01:00', 1, 'Moutondu'),
               ('2026-12-01 09:00:00+01:00', 0, 'moutondu'),
               ('2026-11-19 20:06:18.502343953+01:00', 1, 'yann');",
        );
        assert_eq!(
            Ok(vec![
                ("moutondu".to_string(), at("2026-11-21T16:24:20.668611208Z")),
                ("yann".to_string(), at("2026-11-19T19:06:18.502343953Z")),
            ]),
            authelia(&folder.path().join("app.db"))
        );
    }

    #[test]
    fn a_missing_database_fails() {
        let folder = tempfile::TempDir::new().unwrap();
        assert!(aurral(&folder.path().join("none.db")).is_err());
        assert!(authelia(&folder.path().join("none.db")).is_err());
    }

    #[test]
    fn a_source_that_cannot_be_read_fails() {
        let empty = Fake::new(BTreeMap::new());
        assert!(jellyfin(&empty).is_err());
        assert!(kavita(&empty).is_err());
        assert!(seerr(&empty).is_err());
    }
}
