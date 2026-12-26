use crate::compose::{
    Services, all_services, check_compose, holds_docker_socket, re, read, root, service_blocks,
    texts, yaml,
};
use serde_json::json;
use std::collections::BTreeSet;

const REGISTRY: &str = "ghcr.io/amaroke/jellynas-";

fn images_of_the_repo(services: &Services) -> BTreeSet<String> {
    services
        .values()
        .filter_map(|service| service["image"].as_str())
        .filter(|image| image.starts_with(REGISTRY))
        .map(str::to_string)
        .collect()
}

fn builders(services: &Services) -> Vec<&String> {
    services
        .iter()
        .filter(|(_, service)| !service["build"].is_null())
        .map(|(name, _)| name)
        .collect()
}

#[test]
fn no_service_of_the_stack_builds_on_the_nas() {
    assert_eq!(Vec::<&String>::new(), builders(&all_services()));
}

#[test]
fn the_images_build_with_the_rust_of_the_toolchain() {
    let toolchain = read(&root().join("rust-toolchain.toml"));
    let wanted = &re(r#"(?m)^channel = "(.+)"$"#)
        .captures(&toolchain)
        .unwrap()[1];
    let dockerfile = read(&root().join("Dockerfile"));
    let used: Vec<&str> = re(r"(?m)^FROM rust:([^-\s]+)")
        .captures_iter(&dockerfile)
        .map(|found| found.get(1).unwrap().as_str())
        .collect();
    assert_eq!(vec![wanted], used);
}

#[test]
fn the_images_build_with_the_rust_of_the_toolchain() {
    let toolchain = read(&root().join("rust-toolchain.toml"));
    let wanted = &re(r#"(?m)^channel = "(.+)"$"#)
        .captures(&toolchain)
        .unwrap()[1];
    let dockerfile = read(&root().join("Dockerfile"));
    let used: Vec<&str> = re(r"(?m)^FROM rust:([^-\s]+)")
        .captures_iter(&dockerfile)
        .map(|found| found.get(1).unwrap().as_str())
        .collect();
    assert_eq!(vec![wanted], used);
}

#[test]
fn the_check_tool_builds_nowhere_on_the_nas() {
    let services = service_blocks(&check_compose());
    assert_eq!(Vec::<&String>::new(), builders(&services));
}

#[test]
fn doco_cd_pulls_a_newer_image_under_the_same_tag() {
    let config = yaml(&root().join(".doco-cd.yml"));
    assert_eq!(json!(true), config["force_image_pull"]);
}

#[test]
fn the_ci_builds_every_image_of_the_repo_that_a_service_runs() {
    let mut services = all_services();
    services.extend(service_blocks(&check_compose()));
    let tag = re(&format!(r#""({}[a-z-]+:main)""#, regex::escape(REGISTRY)));
    let built: BTreeSet<String> = tag
        .captures_iter(&read(&root().join("docker-bake.hcl")))
        .map(|found| found[1].to_string())
        .collect();
    assert!(!built.is_empty());
    assert_eq!(built, images_of_the_repo(&services));
}

#[test]
fn only_the_on_demand_verify_of_the_check_tool_holds_the_docker_socket() {
    let services = service_blocks(&check_compose());
    let holders: Vec<&str> = services
        .iter()
        .filter(|(_, service)| holds_docker_socket(service))
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(vec!["verify"], holders);
    assert_eq!(["verify"], *texts(&services["verify"]["profiles"]));
}
