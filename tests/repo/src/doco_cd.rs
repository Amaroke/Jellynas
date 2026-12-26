use crate::backup::backup_hour;
use crate::compose::{all_services, doco_cd, root, service_blocks, text, texts, volumes, yaml};
use serde_json::{Value, json};

const REPO: &str = "https://github.com/Amaroke/Jellynas.git";

fn service() -> Value {
    service_blocks(&doco_cd()).remove("doco-cd").unwrap()
}

#[test]
fn the_services_of_the_trackers_receive_the_env_file_doco_cd_reads() {
    let env = "/jellynas/.env";
    assert!(
        volumes(&service())
            .iter()
            .any(|volume| volume.ends_with(&format!(":{env}:ro")))
    );
    let config = yaml(&root().join(".doco-cd.yml"));
    assert!(texts(&config["env_files"]).contains(&env.to_string()));
    let services = all_services();
    for service in ["ratio", "dashboard", "cross-seed"] {
        assert_eq!(
            json!([{"path": env, "required": false}]),
            services[service]["env_file"],
            "{service}"
        );
    }
}

#[test]
fn polls_main_of_the_repo_every_minute_but_in_the_hour_of_the_backup() {
    let config = text(&service()["environment"]["POLL_CONFIG"]).unwrap();
    let targets: Vec<Value> = serde_saphyr::from_str(&config).unwrap();
    let main: Vec<&Value> = targets
        .iter()
        .filter(|target| target["url"] == REPO && target["reference"] == "main")
        .collect();
    assert_eq!(1, main.len(), "{targets:?}");
    assert_eq!(Value::Null, main[0]["interval"]);
    let schedule = main[0]["schedule"].as_str().unwrap();
    let fields: Vec<&str> = schedule.split(' ').collect();
    assert_eq!(
        ["*", "*", "*", "*"],
        [fields[0], fields[2], fields[3], fields[4]]
    );
    let polled: Vec<u32> = fields[1]
        .split(',')
        .flat_map(|range| {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            first.parse::<u32>().unwrap()..=last.parse().unwrap()
        })
        .collect();
    let others: Vec<u32> = (0..24).filter(|hour| *hour != backup_hour()).collect();
    assert_eq!(others, polled);
}

#[test]
fn doco_cd_reads_its_schedule_in_the_time_of_the_nas() {
    let service = service();
    assert!(volumes(&service).contains(&"/etc/localtime:/etc/localtime:ro".to_string()));
    assert_eq!("/etc/localtime", service["environment"]["TZ"]);
}
