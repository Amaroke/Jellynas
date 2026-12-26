use crate::compose::{re, read, root, services_with_doco_cd, set};
use std::collections::BTreeSet;

const NOT_DRAWN: [&str; 3] = ["autokuma", "beszel-agent", "gluetun"];

#[test]
fn every_service_has_its_box_in_the_architecture() {
    let script = read(&root().join("tools/architecture/draw.js"));
    let boxes: BTreeSet<String> = re(r#"(?m)^  "?([a-z-]+)"?: \[\s*"card""#)
        .captures_iter(&script)
        .map(|found| found[1].to_string())
        .collect();
    let services: BTreeSet<String> = services_with_doco_cd()
        .into_keys()
        .filter(|service| !service.ends_with("socket-proxy"))
        .collect();
    let drawn: BTreeSet<String> = services.difference(&set(NOT_DRAWN)).cloned().collect();
    assert_eq!(drawn, boxes);
    let views: String = re(r"(?s)groups: \{(.*?)\}")
        .captures_iter(&script)
        .map(|found| found[1].to_string())
        .collect();
    for name in drawn {
        assert!(
            views.contains(&format!("\"{name}\"")),
            "{name} is in no view"
        );
    }
}
