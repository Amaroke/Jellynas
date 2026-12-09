use serde_json::{Value, json};
use std::collections::HashMap;

fn tag(
    people: &HashMap<String, HashMap<String, String>>,
    section: &str,
    keys: &[&str],
) -> Option<String> {
    let entries = people.get(section)?;
    keys.iter().find_map(|key| {
        entries
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, id)| id.clone())
    })
}

const MONTHS: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

fn french(date: &str) -> Option<String> {
    let mut parts = date.split('-').map(str::parse::<usize>);
    let (Some(Ok(year)), Some(Ok(month)), Some(Ok(day)), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let month = MONTHS.get(month.checked_sub(1)?)?;
    (1..=31)
        .contains(&day)
        .then(|| format!("{day} {month} {year}"))
}

pub fn message(
    asked: &Value,
    people: &HashMap<String, HashMap<String, String>>,
) -> Result<Value, String> {
    let text = |key: &str| asked[key].as_str().unwrap_or_default().trim().to_string();
    let account = text("account");
    if account.is_empty() {
        return Err("the notice names no account".into());
    }
    let name = Some(text("name"))
        .filter(|name| !name.is_empty())
        .unwrap_or(account.clone());
    let id = tag(people, "friends", &[&account, &name]);
    let who = id.as_ref().map(|id| format!("<@{id}>")).unwrap_or(name);
    let mut tagged: Vec<String> = id.into_iter().collect();
    let content = match text("kind").as_str() {
        "disabled" => format!(
            "{who}, ton compte Jellynas est désactivé après un mois sans connexion. Demande à l'Admin si tu veux revenir."
        ),
        "warning" => {
            let day = french(&text("date")).ok_or("the warning gives no valid date")?;
            format!(
                "{who}, ton compte Jellynas sera supprimé le {day} faute de connexion. Demande à l'Admin si tu veux le garder."
            )
        }
        "delete" => {
            let admin = people
                .get("admin")
                .and_then(|admins| admins.values().min().cloned());
            let to = admin
                .as_ref()
                .map(|id| format!("<@{id}>"))
                .unwrap_or("Admin".into());
            tagged.splice(0..0, admin);
            format!(
                "{to}, le compte de {who} est inactif depuis six mois. Tu peux le supprimer de lldap, Jellyfin, Seerr, Aurral, Kavita, ratio et friends.toml."
            )
        }
        other => return Err(format!("{other} is no kind of notice")),
    };
    Ok(json!({
        "content": content,
        "allowed_mentions": {"parse": [], "users": tagged},
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn people() -> HashMap<String, HashMap<String, String>> {
        HashMap::from([
            (
                "admin".to_string(),
                HashMap::from([("amaroke".to_string(), "1".to_string())]),
            ),
            (
                "friends".to_string(),
                HashMap::from([("Elvarya".to_string(), "2".to_string())]),
            ),
        ])
    }

    #[test]
    fn a_disabled_friend_is_tagged_and_told_to_ask_the_admin() {
        let asked = json!({"kind": "disabled", "account": "elvarya", "name": "Elvarya"});
        let found = message(&asked, &people()).unwrap();
        assert_eq!(
            json!(
                "<@2>, ton compte Jellynas est désactivé après un mois sans connexion. Demande à l'Admin si tu veux revenir."
            ),
            found["content"]
        );
        assert_eq!(
            json!({"parse": [], "users": ["2"]}),
            found["allowed_mentions"]
        );
    }

    #[test]
    fn a_warning_gives_the_day_of_the_deletion_in_french() {
        let asked = json!({"kind": "warning", "account": "elvarya", "name": "Elvarya", "date": "2027-05-19"});
        assert_eq!(
            json!(
                "<@2>, ton compte Jellynas sera supprimé le 19 mai 2027 faute de connexion. Demande à l'Admin si tu veux le garder."
            ),
            message(&asked, &people()).unwrap()["content"]
        );
    }

    #[test]
    fn the_deletion_tags_the_admin_and_the_friend() {
        let asked = json!({"kind": "delete", "account": "elvarya", "name": "Elvarya"});
        let found = message(&asked, &people()).unwrap();
        assert_eq!(
            json!(
                "<@1>, le compte de <@2> est inactif depuis six mois. Tu peux le supprimer de lldap, Jellyfin, Seerr, Aurral, Kavita, ratio et friends.toml."
            ),
            found["content"]
        );
        assert_eq!(json!(["1", "2"]), found["allowed_mentions"]["users"]);
    }

    #[test]
    fn a_friend_missing_from_the_table_is_named_without_a_tag() {
        let asked = json!({"kind": "disabled", "account": "yann", "name": "Yann"});
        let found = message(&asked, &people()).unwrap();
        assert!(
            found["content"]
                .as_str()
                .unwrap()
                .starts_with("Yann, ton compte")
        );
        assert_eq!(json!([]), found["allowed_mentions"]["users"]);
    }

    #[test]
    fn a_warning_without_a_day_is_refused() {
        let asked = json!({"kind": "warning", "account": "elvarya"});
        assert!(message(&asked, &people()).is_err());
    }
}
