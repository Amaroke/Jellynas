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

fn gigabytes(asked: &Value) -> Option<String> {
    let size = asked["credit_gb"].as_f64().filter(|size| *size >= 0.05)?;
    Some(format!("{size:.1}").replace('.', ","))
}

fn admin(people: &HashMap<String, HashMap<String, String>>) -> Option<String> {
    people
        .get("admin")
        .and_then(|admins| admins.values().min().cloned())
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
        "disabled" => {
            let admin = admin(people);
            let to = admin
                .as_ref()
                .map(|id| format!("<@{id}>"))
                .unwrap_or("l'Admin".into());
            tagged.splice(0..0, admin);
            let handed = gigabytes(asked)
                .map(|size| {
                    format!(
                        " Ton crédit de {size} Go revient à {to}, tu le retrouves si tu reviens."
                    )
                })
                .unwrap_or_default();
            format!(
                "{who}, ton compte Jellynas est désactivé après un mois sans connexion.{handed} Demande à {to} si tu veux revenir."
            )
        }
        "warning" => {
            let day = french(&text("date")).ok_or("the warning gives no valid date")?;
            let admin = admin(people);
            let to = admin
                .as_ref()
                .map(|id| format!("<@{id}>"))
                .unwrap_or("l'Admin".into());
            tagged.splice(0..0, admin);
            format!(
                "{who}, ton compte Jellynas sera supprimé le {day} faute de connexion. Demande à {to} si tu veux le garder."
            )
        }
        "unused" => {
            let admin = admin(people);
            let to = admin
                .as_ref()
                .map(|id| format!("<@{id}>"))
                .unwrap_or("Admin".into());
            tagged.splice(0..0, admin);
            let handed = gigabytes(asked)
                .map(|size| format!(" Son crédit de {size} Go te revient."))
                .unwrap_or_default();
            format!(
                "{to}, le compte de {who} n'a jamais servi depuis sa création, il est désactivé après un mois.{handed} Tu peux le supprimer dès maintenant de lldap, Jellyfin, Seerr, Aurral, Kavita, ratio et friends.toml."
            )
        }
        "removed" => {
            let handed = gigabytes(asked)
                .map(|size| {
                    let admin = admin(people);
                    let to = admin
                        .as_ref()
                        .map(|id| format!("<@{id}>"))
                        .unwrap_or("l'Admin".into());
                    tagged.splice(0..0, admin);
                    format!(" Ton crédit de {size} Go revient à {to}.")
                })
                .unwrap_or_default();
            format!("{who}, ton compte Jellynas est désactivé et supprimé.{handed}")
        }
        "delete" => {
            let admin = admin(people);
            let to = admin
                .as_ref()
                .map(|id| format!("<@{id}>"))
                .unwrap_or("Admin".into());
            tagged.splice(0..0, admin);
            format!(
                "{to}, le compte de {who} est inactif depuis trois mois. Tu peux le supprimer de lldap, Jellyfin, Seerr, Aurral, Kavita, ratio et friends.toml."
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
                "<@2>, ton compte Jellynas est désactivé après un mois sans connexion. Demande à <@1> si tu veux revenir."
            ),
            found["content"]
        );
        assert_eq!(
            json!({"parse": [], "users": ["1", "2"]}),
            found["allowed_mentions"]
        );
    }

    #[test]
    fn a_warning_gives_the_day_of_the_deletion_in_french() {
        let asked = json!({"kind": "warning", "account": "elvarya", "name": "Elvarya", "date": "2027-05-19"});
        assert_eq!(
            json!(
                "<@2>, ton compte Jellynas sera supprimé le 19 mai 2027 faute de connexion. Demande à <@1> si tu veux le garder."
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
                "<@1>, le compte de <@2> est inactif depuis trois mois. Tu peux le supprimer de lldap, Jellyfin, Seerr, Aurral, Kavita, ratio et friends.toml."
            ),
            found["content"]
        );
        assert_eq!(json!(["1", "2"]), found["allowed_mentions"]["users"]);
    }

    #[test]
    fn a_disabled_friend_learns_how_much_credit_went_back_to_the_admin() {
        let asked = json!({"kind": "disabled", "account": "elvarya", "name": "Elvarya", "credit_gb": 12.34});
        assert_eq!(
            json!(
                "<@2>, ton compte Jellynas est désactivé après un mois sans connexion. Ton crédit de 12,3 Go revient à <@1>, tu le retrouves si tu reviens. Demande à <@1> si tu veux revenir."
            ),
            message(&asked, &people()).unwrap()["content"]
        );
    }

    #[test]
    fn an_account_never_used_tags_the_admin_to_delete_it_now() {
        let asked =
            json!({"kind": "unused", "account": "elvarya", "name": "Elvarya", "credit_gb": 0.0});
        let found = message(&asked, &people()).unwrap();
        assert_eq!(
            json!(
                "<@1>, le compte de <@2> n'a jamais servi depuis sa création, il est désactivé après un mois. Tu peux le supprimer dès maintenant de lldap, Jellyfin, Seerr, Aurral, Kavita, ratio et friends.toml."
            ),
            found["content"]
        );
        assert_eq!(json!(["1", "2"]), found["allowed_mentions"]["users"]);
    }

    #[test]
    fn a_flagged_friend_is_told_its_account_is_removed_and_its_credit_goes_to_the_admin() {
        let asked =
            json!({"kind": "removed", "account": "elvarya", "name": "Elvarya", "credit_gb": 12.34});
        let found = message(&asked, &people()).unwrap();
        assert_eq!(
            json!(
                "<@2>, ton compte Jellynas est désactivé et supprimé. Ton crédit de 12,3 Go revient à <@1>."
            ),
            found["content"]
        );
        assert_eq!(json!(["1", "2"]), found["allowed_mentions"]["users"]);
    }

    #[test]
    fn a_flagged_friend_without_credit_tags_nobody_else() {
        let asked =
            json!({"kind": "removed", "account": "elvarya", "name": "Elvarya", "credit_gb": 0.0});
        let found = message(&asked, &people()).unwrap();
        assert_eq!(
            json!("<@2>, ton compte Jellynas est désactivé et supprimé."),
            found["content"]
        );
        assert_eq!(json!(["2"]), found["allowed_mentions"]["users"]);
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
        assert_eq!(json!(["1"]), found["allowed_mentions"]["users"]);
    }

    #[test]
    fn a_warning_without_a_day_is_refused() {
        let asked = json!({"kind": "warning", "account": "elvarya"});
        assert!(message(&asked, &people()).is_err());
    }
}
