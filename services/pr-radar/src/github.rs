use crate::pulls::{Pull, Pulls, key};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde_json::{Value, json};

pub const VIEWER: &str = "query { viewer { login } }";
pub const SEARCH: &str = "query($q: String!) {
  search(query: $q, type: ISSUE, first: 100) {
    nodes {
      ... on PullRequest {
        number title url isDraft state headRefOid createdAt
        additions deletions changedFiles mergeStateStatus reviewDecision
        author { login }
        repository { nameWithOwner }
        labels(first: 5) { nodes { name } }
        commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }
      }
    }
  }
}";

pub fn queries(login: &str, since: Timestamp) -> Vec<String> {
    let day = since.to_zoned_datetime(TimeZone::UTC).date();
    vec![
        format!("is:pr is:open archived:false user:{login}"),
        format!("is:pr is:open archived:false author:{login} -user:{login}"),
        format!("is:pr is:closed archived:false user:{login} closed:>={day}"),
        format!("is:pr is:closed archived:false author:{login} -user:{login} closed:>={day}"),
    ]
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_string)
}

pub fn summarize(node: &Value) -> Result<Pull, String> {
    let required = |name: &str| {
        let found = &node[name];
        (!found.is_null())
            .then_some(found)
            .ok_or_else(|| format!("GitHub gave a pull request without {name}"))
    };
    let repo = text(&node["repository"]["nameWithOwner"])
        .ok_or("GitHub gave a pull request without repository")?;
    let number = required("number")?
        .as_u64()
        .ok_or("GitHub gave a pull request without a number")?;
    let count = |name: &str| node[name].as_u64().unwrap_or(0);
    Ok(Pull {
        repo,
        number,
        title: text(required("title")?).unwrap_or_default(),
        url: text(required("url")?).unwrap_or_default(),
        author: text(&node["author"]["login"]).unwrap_or_else(|| "ghost".into()),
        state: text(required("state")?).unwrap_or_default(),
        draft: node["isDraft"].as_bool().unwrap_or(false),
        sha: text(&node["headRefOid"]).unwrap_or_default(),
        ci: text(&node["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"]),
        created: text(&node["createdAt"]).unwrap_or_default(),
        additions: count("additions"),
        deletions: count("deletions"),
        files: count("changedFiles"),
        merge: text(&node["mergeStateStatus"]),
        review: text(&node["reviewDecision"]),
        labels: node["labels"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|label| text(&label["name"]))
            .collect(),
    })
}

pub fn answer(reply: Value) -> Result<Value, String> {
    if let Some(error) = reply["errors"].as_array().and_then(|errors| errors.first()) {
        return Err(format!(
            "GitHub answered {}",
            error["message"].as_str().unwrap_or("an error")
        ));
    }
    match reply.get("data") {
        Some(data) if !data.is_null() => Ok(data.clone()),
        _ => Err("GitHub answered without data".into()),
    }
}

pub fn fetch(
    graphql: impl Fn(&str, Value) -> Result<Value, String>,
    now: Timestamp,
) -> Result<Pulls, String> {
    let viewer = graphql(VIEWER, json!({}))?;
    let login = viewer["viewer"]["login"]
        .as_str()
        .ok_or("GitHub gave no login")?
        .to_string();
    let since = now - 48.hours();
    let mut pulls = Pulls::new();
    for query in queries(&login, since) {
        let found = graphql(SEARCH, json!({"q": query}))?;
        let nodes = found["search"]["nodes"]
            .as_array()
            .ok_or("GitHub gave no search results")?;
        for node in nodes
            .iter()
            .filter(|node| node.as_object().is_some_and(|fields| !fields.is_empty()))
        {
            let pull = summarize(node)?;
            pulls.insert(key(&pull), pull);
        }
    }
    Ok(pulls)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn a_node_of_the_search_becomes_a_pull() {
        let node = json!({
            "number": 7,
            "title": "Fix",
            "url": "https://github.com/o/r/pull/7",
            "isDraft": true,
            "state": "OPEN",
            "headRefOid": "abc",
            "author": {"login": "renovate"},
            "repository": {"nameWithOwner": "o/r"},
            "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "FAILURE"}}}]},
            "createdAt": "2026-11-17T20:00:00Z",
            "additions": 3,
            "deletions": 1,
            "changedFiles": 2,
            "mergeStateStatus": "BLOCKED",
            "reviewDecision": "REVIEW_REQUIRED",
            "labels": {"nodes": [{"name": "major"}]},
        });
        assert_eq!(
            json!({
                "repo": "o/r",
                "number": 7,
                "title": "Fix",
                "url": "https://github.com/o/r/pull/7",
                "author": "renovate",
                "state": "OPEN",
                "draft": true,
                "sha": "abc",
                "ci": "FAILURE",
                "created": "2026-11-17T20:00:00Z",
                "additions": 3,
                "deletions": 1,
                "files": 2,
                "merge": "BLOCKED",
                "review": "REVIEW_REQUIRED",
                "labels": ["major"],
            }),
            serde_json::to_value(summarize(&node).unwrap()).unwrap()
        );
    }

    #[test]
    fn a_pull_without_checks_or_author_still_reads() {
        let node = json!({
            "number": 1,
            "title": "t",
            "url": "u",
            "state": "MERGED",
            "author": null,
            "repository": {"nameWithOwner": "o/r"},
            "commits": {"nodes": [{"commit": {"statusCheckRollup": null}}]},
        });
        let summary = summarize(&node).unwrap();
        assert_eq!(("ghost", None), (summary.author.as_str(), summary.ci));
    }

    #[test]
    fn the_searches_cover_own_repos_and_pulls_sent_elsewhere() {
        let found = queries("me", "2026-11-15T23:30:00Z".parse().unwrap());
        assert!(found.contains(&"is:pr is:open archived:false user:me".to_string()));
        assert!(found.contains(&"is:pr is:open archived:false author:me -user:me".to_string()));
        assert!(
            found.contains(
                &"is:pr is:closed archived:false user:me closed:>=2026-11-15".to_string()
            )
        );
    }

    #[test]
    fn an_error_of_github_stops_the_poll() {
        assert_eq!(
            Err("GitHub answered Bad credentials".to_string()),
            answer(json!({"errors": [{"message": "Bad credentials"}]}))
        );
        assert_eq!(Ok(json!({"x": 1})), answer(json!({"data": {"x": 1}})));
    }

    #[test]
    fn the_four_searches_merge_into_one_map_and_skip_other_nodes() {
        let asked = RefCell::new(Vec::new());
        let graphql = |query: &str, variables: Value| {
            if query == VIEWER {
                return Ok(json!({"viewer": {"login": "me"}}));
            }
            asked
                .borrow_mut()
                .push(variables["q"].as_str().unwrap().to_string());
            Ok(json!({"search": {"nodes": [
                {},
                null,
                {"number": 4, "title": "t", "url": "u", "state": "OPEN",
                 "repository": {"nameWithOwner": "o/r"}},
            ]}}))
        };
        let pulls = fetch(graphql, "2026-11-17T21:00:00Z".parse().unwrap()).unwrap();
        assert_eq!(vec!["o/r#4"], pulls.keys().collect::<Vec<_>>());
        assert_eq!(4, asked.borrow().len());
        assert!(asked.borrow()[3].ends_with("closed:>=2026-11-15"));
    }
}
