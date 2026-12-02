use crate::api::{Api, Http};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

pub const PRIVATE_ROOT: &str = "/data/media/private";
const SERVICE_ACCOUNT: &str = "policy";
const ADMINS: &str = "jellynas_admins";
const QUERY: &str =
    "{ users(filters: {memberOf: \"jellynas_users\"}) { id displayName groups { displayName } } }";

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub admin: bool,
}

impl Account {
    pub fn folder(&self) -> String {
        format!("{PRIVATE_ROOT}/{}", self.id)
    }

    pub fn videos(&self) -> String {
        format!("{}/videos", self.folder())
    }

    pub fn books(&self) -> String {
        format!("{}/books", self.folder())
    }
}

pub fn owner(path: &str) -> Option<&str> {
    path.strip_prefix(PRIVATE_ROOT)?
        .strip_prefix('/')
        .and_then(|rest| rest.split('/').next())
        .filter(|owner| !owner.is_empty())
}

pub struct Directory {
    pub base: String,
    pub password: String,
}

impl Directory {
    pub fn accounts(&self) -> Result<Vec<Account>, String> {
        let login = Http {
            base: self.base.clone(),
            header: None,
        };
        let token = token(&login, &self.password)?;
        let api = Http {
            base: self.base.clone(),
            header: Some(("Authorization", format!("Bearer {token}"))),
        };
        members(&api)
    }
}

pub fn token(api: &impl Api, password: &str) -> Result<String, String> {
    let reply = api.post(
        "/auth/simple/login",
        &json!({"username": SERVICE_ACCOUNT, "password": password}),
    )?;
    reply["token"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| "lldap sent no token".into())
}

pub fn members(api: &impl Api) -> Result<Vec<Account>, String> {
    let reply = api.post("/api/graphql", &json!({"query": QUERY}))?;
    let users = reply["data"]["users"]
        .as_array()
        .ok_or("lldap sent no list of users")?;
    let mut accounts: Vec<Account> = users.iter().filter_map(account).collect();
    accounts.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(accounts)
}

fn account(user: &Value) -> Option<Account> {
    let id = user["id"].as_str().filter(|id| safe(id))?;
    let name = user["displayName"]
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(id);
    let admin = user["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|group| group["displayName"] == json!(ADMINS));
    Some(Account {
        id: id.to_string(),
        name: name.to_string(),
        admin,
    })
}

fn safe(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-@".contains(c))
}

pub fn shelve(root: &Path, accounts: &[Account]) -> Result<usize, String> {
    let mut created = 0;
    for account in accounts.iter().filter(|account| account.admin) {
        let home = root.join(&account.id);
        for folder in [home.clone(), home.join("videos"), home.join("books")] {
            if folder.is_dir() {
                continue;
            }
            fs::create_dir(&folder)
                .and_then(|()| restrict(&folder))
                .map_err(|error| format!("{}: {error}", folder.display()))?;
            println!("Private folders: created {}", folder.display());
            created += 1;
        }
    }
    Ok(created)
}

#[cfg(unix)]
fn restrict(folder: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o770))
}

#[cfg(not(unix))]
fn restrict(_: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use std::collections::BTreeMap;

    fn eléa() -> Account {
        Account {
            id: "elea_t".into(),
            name: "Eléa".into(),
            admin: true,
        }
    }

    #[test]
    fn the_service_account_signs_in() {
        let mut pages = BTreeMap::new();
        pages.insert("/auth/simple/login".into(), json!({"token": "t"}));
        let fake = Fake::new(pages);
        assert_eq!(Ok("t".into()), token(&fake, "secret"));
        assert_eq!(json!("policy"), fake.body(0)["username"]);
        assert_eq!(json!("secret"), fake.body(0)["password"]);
    }

    #[test]
    fn only_members_of_jellynas_users_are_read() {
        let mut pages = BTreeMap::new();
        pages.insert(
            "/api/graphql".into(),
            json!({"data": {"users": [
                {"id": "moutondu", "displayName": "Vincent"},
                {"id": "elea_t", "displayName": "Eléa"},
            ]}}),
        );
        let fake = Fake::new(pages);
        let accounts = members(&fake).unwrap();
        assert!(
            fake.body(0)["query"]
                .as_str()
                .unwrap()
                .contains("jellynas_users")
        );
        assert_eq!(
            vec!["elea_t", "moutondu"],
            accounts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>()
        );
        assert_eq!("/data/media/private/elea_t", accounts[0].folder());
        assert_eq!("/data/media/private/elea_t/videos", accounts[0].videos());
        assert_eq!("/data/media/private/elea_t/books", accounts[0].books());
    }

    #[test]
    fn only_members_of_jellynas_admins_are_admins() {
        let mut pages = BTreeMap::new();
        pages.insert(
            "/api/graphql".into(),
            json!({"data": {"users": [
                {"id": "amaroke", "displayName": "Hugo", "groups": [
                    {"displayName": "jellynas_users"},
                    {"displayName": "jellynas_admins"},
                ]},
                {"id": "elea_t", "displayName": "Eléa", "groups": [{"displayName": "jellynas_users"}]},
                {"id": "theo", "displayName": "Théo"},
            ]}}),
        );
        let fake = Fake::new(pages);
        let accounts = members(&fake).unwrap();
        assert_eq!(
            vec![("amaroke", true), ("elea_t", false), ("theo", false)],
            accounts
                .iter()
                .map(|a| (a.id.as_str(), a.admin))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn an_account_without_display_name_is_named_after_its_id() {
        assert_eq!(
            Some(Account {
                id: "theo".into(),
                name: "theo".into(),
                admin: false,
            }),
            account(&json!({"id": "theo", "displayName": " "}))
        );
    }

    #[test]
    fn an_id_that_could_leave_the_private_root_is_skipped() {
        for id in ["", "..", ".hidden", "a/b", "a b"] {
            assert_eq!(None, account(&json!({"id": id, "displayName": "x"})));
        }
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("policy-{name}-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn a_missing_folder_is_created_once_with_videos_and_books() {
        let root = scratch("shelve");
        assert_eq!(Ok(3), shelve(&root, &[eléa()]));
        assert!(root.join("elea_t/videos").is_dir());
        assert!(root.join("elea_t/books").is_dir());
        assert_eq!(Ok(0), shelve(&root, &[eléa()]));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_friend_gets_no_private_folder() {
        let root = scratch("friend");
        let friend = Account {
            admin: false,
            ..eléa()
        };
        assert_eq!(Ok(0), shelve(&root, &[friend]));
        assert!(!root.join("elea_t").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_existing_folder_gets_its_missing_videos_and_books() {
        let root = scratch("split");
        fs::create_dir_all(root.join("elea_t/videos")).unwrap();
        assert_eq!(Ok(1), shelve(&root, &[eléa()]));
        assert!(root.join("elea_t/books").is_dir());
        fs::remove_dir_all(&root).unwrap();
    }
}
