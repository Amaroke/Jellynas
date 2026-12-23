use crate::compose::{caddyfile, root, service_blocks};

fn public_site() -> String {
    let caddyfile = caddyfile();
    let start = caddyfile.find("\n*.{$DOMAIN} {").unwrap();
    let end = caddyfile.find("\n*.lan.{$DOMAIN} {").unwrap();
    caddyfile[start..end].to_string()
}

fn lan_site() -> String {
    let caddyfile = caddyfile();
    let start = caddyfile.find("\n*.lan.{$DOMAIN} {").unwrap();
    caddyfile[start..].to_string()
}

#[test]
fn the_public_sites_write_an_access_log_that_rotates() {
    let site = public_site();
    assert!(site.contains("output file /var/log/caddy/public.log {"));
    assert!(site.contains("roll_size 10MiB"));
    assert!(site.contains("roll_keep 10"));
}

#[test]
fn the_access_log_drops_the_query_and_the_headers() {
    let site = public_site();
    assert!(site.contains(r#"request>uri regexp \?.*$ """#));
    assert!(site.contains("request>headers delete"));
    assert!(site.contains("resp_headers delete"));
}

#[test]
fn a_title_of_the_sagas_opens_in_seerr_on_the_same_side() {
    let link = "handle_path /go/seerr/* {";
    for (site, host) in [(public_site(), "seerr"), (lan_site(), "seerr.lan")] {
        let start = site.find(link).unwrap();
        assert!(
            site[start + link.len()..]
                .trim_start()
                .starts_with(&format!(
                    "redir https://{host}.{{$DOMAIN}}:{{$CADDY_HTTPS_PORT}}{{uri}}"
                ))
        );
    }
}

#[test]
fn lldap_has_no_public_name() {
    let caddyfile = caddyfile();
    let public = caddyfile.split("*.lan.{$DOMAIN}").next().unwrap();
    assert!(!public.contains("lldap"));
}

#[test]
fn the_lan_sites_write_no_access_log() {
    assert!(!lan_site().contains("log {"));
}

#[test]
fn the_access_log_stays_on_the_appdata_of_caddy() {
    let caddy = service_blocks(&root().join("services/caddy/compose.yaml"))
        .remove("caddy")
        .unwrap();
    assert!(
        caddy
            .iter()
            .any(|line| line.trim() == "- ${APPDATA_ROOT}/caddy/logs:/var/log/caddy")
    );
}
