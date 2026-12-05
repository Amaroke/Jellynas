use crate::api::{Api, report, rules, settle};
use serde_json::json;

const NETWORK: &str = "/settings/network";

pub fn enforce(api: &impl Api) -> Result<usize, String> {
    let current = api.get(NETWORK)?;
    let wanted = rules(json!({"trustProxy": true, "csrfProtection": false}));
    let changes = settle(api, "POST", NETWORK, &current, &wanted)?;
    Ok(report("Seerr", "network", &[&changes]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use serde_json::Value;
    use std::collections::BTreeMap;

    fn seerr(network: Value) -> Fake {
        Fake::new(BTreeMap::from([(NETWORK.to_string(), network)]))
    }

    #[test]
    fn a_seerr_in_line_needs_nothing() {
        let fake = seerr(json!({"trustProxy": true, "csrfProtection": false}));
        assert_eq!(Ok(0), enforce(&fake));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn seerr_trusts_caddy_and_keeps_its_other_network_settings() {
        let fake = seerr(json!({
            "trustProxy": false,
            "csrfProtection": false,
            "forceIpv4First": true
        }));
        assert_eq!(Ok(1), enforce(&fake));
        assert_eq!(vec!["POST /settings/network"], fake.paths());
        assert_eq!(
            json!({"trustProxy": true, "csrfProtection": false, "forceIpv4First": true}),
            fake.body(0)
        );
    }

    #[test]
    fn csrf_protection_stays_off_so_the_dashboard_can_approve_requests() {
        let fake = seerr(json!({"trustProxy": true, "csrfProtection": true}));
        assert_eq!(Ok(1), enforce(&fake));
        assert_eq!(json!(false), fake.body(0)["csrfProtection"]);
    }

    #[test]
    fn an_unreadable_seerr_is_an_error() {
        assert!(enforce(&Fake::new(BTreeMap::new())).is_err());
    }
}
