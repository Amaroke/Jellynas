use crate::api::{Api, Http};
use jiff::Timestamp;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

pub const PRIVATE_ROOT: &str = "/data/media/private";
const SERVICE_ACCOUNT: &str = "policy";
const ADMINS: &str = "jellynas_admins";
pub const USERS: &str = "jellynas_users";
pub const DISABLED: &str = "jellynas_disabled";
const QUERY: &str = "{ users(filters: {any: [{memberOf: \"jellynas_users\"}, {memberOf: \"jellynas_disabled\"}]}) { id displayName creationDate groups { displayName } } }";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub admin: bool,
    pub disabled: bool,
    pub created: Option<Timestamp>,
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

#[derive(Debug, Default, PartialEq)]
pub struct Shelves<Id> {
    pub public: Vec<Id>,
    pub private: Vec<(String, Id)>,
}

impl<Id: Clone + Ord> Shelves<Id> {
    pub fn keep_admins(&mut self, accounts: &[Account]) {
        self.private.retain(|(owner, _)| {
            accounts
                .iter()
                .any(|account| account.admin && account.id == *owner)
        });
    }

    pub fn of(&self, user: &str) -> Vec<Id> {
        let user = user.to_lowercase();
        let mut ids = self.public.clone();
        ids.extend(
            self.private
                .iter()
                .filter(|(owner, _)| *owner == user)
                .map(|(_, id)| id.clone()),
        );
        ids.sort_unstable();
        ids.dedup();
        ids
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
    pub ldap: String,
    pub base_dn: String,
    pub password: String,
}

impl Directory {
    fn api(&self) -> Result<Http, String> {
        let login = Http {
            base: self.base.clone(),
            header: None,
        };
        let token = token(&login, &self.password)?;
        Ok(Http {
            base: self.base.clone(),
            header: Some(("Authorization", format!("Bearer {token}"))),
        })
    }

    pub fn accounts(&self) -> Result<Vec<Account>, String> {
        members(&self.api()?)
    }

    fn dn(&self, user: &str) -> String {
        format!("uid={user},ou=people,{}", self.base_dn)
    }
}

impl crate::idle::Directory for Directory {
    fn disable(&self, id: &str) -> Result<(), String> {
        crate::ldap::change_password(
            &self.ldap,
            &self.dn(SERVICE_ACCOUNT),
            &self.password,
            &self.dn(id),
            &crate::ldap::random_password()?,
        )?;
        move_to_disabled(&self.api()?, id)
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

fn graphql(api: &impl Api, query: &str, variables: Value) -> Result<Value, String> {
    let reply = api.post(
        "/api/graphql",
        &json!({"query": query, "variables": variables}),
    )?;
    if let Some(errors) = reply["errors"]
        .as_array()
        .filter(|errors| !errors.is_empty())
    {
        return Err(format!("lldap refused: {}", Value::Array(errors.clone())));
    }
    Ok(reply["data"].clone())
}

pub fn move_to_disabled(api: &impl Api, user: &str) -> Result<(), String> {
    let groups = graphql(
        api,
        "query($user: String!) { groups { id displayName } user(userId: $user) { groups { id } } }",
        json!({"user": user}),
    )?;
    let member = |group: i64| {
        groups["user"]["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|joined| joined["id"] == json!(group))
    };
    let id = |name: &str| {
        groups["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|group| group["displayName"] == json!(name))
            .and_then(|group| group["id"].as_i64())
    };
    let users = id(USERS).ok_or("lldap has no group jellynas_users")?;
    let disabled = match id(DISABLED) {
        Some(group) => group,
        None => graphql(
            api,
            "mutation($name: String!) { createGroup(name: $name) { id } }",
            json!({"name": DISABLED}),
        )?["createGroup"]["id"]
            .as_i64()
            .ok_or("lldap gave no id to the group jellynas_disabled")?,
    };
    if !member(disabled) {
        graphql(
            api,
            "mutation($user: String!, $group: Int!) { addUserToGroup(userId: $user, groupId: $group) { ok } }",
            json!({"user": user, "group": disabled}),
        )?;
    }
    if member(users) {
        graphql(
            api,
            "mutation($user: String!, $group: Int!) { removeUserFromGroup(userId: $user, groupId: $group) { ok } }",
            json!({"user": user, "group": users}),
        )?;
    }
    Ok(())
}

fn account(user: &Value) -> Option<Account> {
    let id = user["id"].as_str().filter(|id| safe(id))?;
    let name = user["displayName"]
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(id);
    let member = |name: &str| {
        user["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|group| group["displayName"] == json!(name))
    };
    Some(Account {
        id: id.to_string(),
        name: name.to_string(),
        admin: member(ADMINS),
        disabled: member(DISABLED) && !member(USERS),
        created: user["creationDate"]
            .as_str()
            .and_then(|date| date.parse().ok()),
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

    fn léna() -> Account {
        Account {
            id: "lena_t".into(),
            name: "Léna".into(),
            admin: true,
            ..Default::default()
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
                {"id": "moss", "displayName": "Oscar"},
                {"id": "lena_t", "displayName": "Léna"},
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
            vec!["lena_t", "moss"],
            accounts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>()
        );
        assert_eq!("/data/media/private/lena_t", accounts[0].folder());
        assert_eq!("/data/media/private/lena_t/videos", accounts[0].videos());
        assert_eq!("/data/media/private/lena_t/books", accounts[0].books());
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
                {"id": "lena_t", "displayName": "Léna", "groups": [{"displayName": "jellynas_users"}]},
                {"id": "renee", "displayName": "Renée"},
            ]}}),
        );
        let fake = Fake::new(pages);
        let accounts = members(&fake).unwrap();
        assert_eq!(
            vec![("amaroke", true), ("lena_t", false), ("renee", false)],
            accounts
                .iter()
                .map(|a| (a.id.as_str(), a.admin))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_disabled_account_is_read_with_the_day_it_was_created() {
        let mut pages = BTreeMap::new();
        pages.insert(
            "/api/graphql".into(),
            json!({"data": {"users": [
                {"id": "zack", "displayName": "Zack", "creationDate": "2026-11-19T19:00:00.123456+00:00", "groups": [{"displayName": "jellynas_disabled"}]},
                {"id": "renee", "displayName": "Renee", "creationDate": "2026-11-19T19:00:00+00:00", "groups": [{"displayName": "jellynas_users"}]},
            ]}}),
        );
        let fake = Fake::new(pages);
        let accounts = members(&fake).unwrap();
        assert!(
            fake.body(0)["query"]
                .as_str()
                .unwrap()
                .contains("jellynas_disabled")
        );
        assert_eq!(
            vec![("renee", false), ("zack", true)],
            accounts
                .iter()
                .map(|a| (a.id.as_str(), a.disabled))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            Some("2026-11-19T19:00:00.123456Z".parse().unwrap()),
            accounts[1].created
        );
    }

    #[test]
    fn a_disabled_account_moves_from_jellynas_users_to_jellynas_disabled() {
        let mut pages = BTreeMap::new();
        pages.insert(
            "/api/graphql".into(),
            json!({"data": {
                "groups": [
                    {"id": 3, "displayName": "jellynas_users"},
                    {"id": 5, "displayName": "jellynas_disabled"},
                ],
                "user": {"groups": [{"id": 3}]},
                "addUserToGroup": {"ok": true},
                "removeUserFromGroup": {"ok": true},
            }}),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(()), move_to_disabled(&fake, "zack"));
        let sent: Vec<Value> = (0..3).map(|index| fake.body(index)).collect();
        assert!(
            sent[1]["query"]
                .as_str()
                .unwrap()
                .contains("addUserToGroup")
        );
        assert_eq!(json!({"user": "zack", "group": 5}), sent[1]["variables"]);
        assert!(
            sent[2]["query"]
                .as_str()
                .unwrap()
                .contains("removeUserFromGroup")
        );
        assert_eq!(json!({"user": "zack", "group": 3}), sent[2]["variables"]);
    }

    #[test]
    fn an_account_already_moved_is_left_as_it_is() {
        let mut pages = BTreeMap::new();
        pages.insert(
            "/api/graphql".into(),
            json!({"data": {
                "groups": [
                    {"id": 3, "displayName": "jellynas_users"},
                    {"id": 5, "displayName": "jellynas_disabled"},
                ],
                "user": {"groups": [{"id": 5}]},
            }}),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(()), move_to_disabled(&fake, "zack"));
        assert_eq!(json!({"user": "zack"}), fake.body(0)["variables"]);
        assert_eq!(1, fake.paths().len());
    }

    #[test]
    fn the_group_of_disabled_accounts_is_created_when_missing() {
        let mut pages = BTreeMap::new();
        pages.insert(
            "/api/graphql".into(),
            json!({"data": {
                "groups": [{"id": 3, "displayName": "jellynas_users"}],
                "createGroup": {"id": 8},
                "addUserToGroup": {"ok": true},
                "removeUserFromGroup": {"ok": true},
            }}),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(()), move_to_disabled(&fake, "zack"));
        assert!(
            fake.body(1)["query"]
                .as_str()
                .unwrap()
                .contains("createGroup")
        );
        assert_eq!(
            json!({"user": "zack", "group": 8}),
            fake.body(2)["variables"]
        );
    }

    #[test]
    fn an_error_of_lldap_stops_the_move() {
        let mut pages = BTreeMap::new();
        pages.insert(
            "/api/graphql".into(),
            json!({"errors": [{"message": "denied"}]}),
        );
        let fake = Fake::new(pages);
        assert!(
            move_to_disabled(&fake, "zack")
                .unwrap_err()
                .contains("denied")
        );
        assert_eq!(1, fake.paths().len());
    }

    #[test]
    fn an_account_without_display_name_is_named_after_its_id() {
        assert_eq!(
            Some(Account {
                id: "renee".into(),
                name: "renee".into(),
                admin: false,
                ..Default::default()
            }),
            account(&json!({"id": "renee", "displayName": " "}))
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
        assert_eq!(Ok(3), shelve(&root, &[léna()]));
        assert!(root.join("lena_t/videos").is_dir());
        assert!(root.join("lena_t/books").is_dir());
        assert_eq!(Ok(0), shelve(&root, &[léna()]));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_friend_gets_no_private_folder() {
        let root = scratch("friend");
        let friend = Account {
            admin: false,
            ..léna()
        };
        assert_eq!(Ok(0), shelve(&root, &[friend]));
        assert!(!root.join("lena_t").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_existing_folder_gets_its_missing_videos_and_books() {
        let root = scratch("split");
        fs::create_dir_all(root.join("lena_t/videos")).unwrap();
        assert_eq!(Ok(1), shelve(&root, &[léna()]));
        assert!(root.join("lena_t/books").is_dir());
        fs::remove_dir_all(&root).unwrap();
    }
}
