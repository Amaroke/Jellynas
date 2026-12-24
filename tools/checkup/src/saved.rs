use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use std::{env, fs, io};

const FRESH: Duration = Duration::from_secs(60 * 60);

fn folder() -> PathBuf {
    env::temp_dir().join("jellynas-checkup")
}

pub fn write(app: &str, text: &str) -> Result<(), String> {
    write_in(&folder(), app, text)
}

pub fn read(app: &str) -> Result<String, String> {
    read_in(&folder(), app, SystemTime::now())
}

pub fn remove(app: &str) -> Result<(), String> {
    match fs::remove_file(folder().join(app)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(format!("Cannot forget the last checkup of {app}: {error}"))
        }
        _ => Ok(()),
    }
}

fn write_in(folder: &Path, app: &str, text: &str) -> Result<(), String> {
    fs::create_dir_all(folder)
        .and_then(|()| fs::write(folder.join(app), text))
        .map_err(|error| format!("Cannot save the checkup of {app}: {error}"))
}

fn read_in(folder: &Path, app: &str, now: SystemTime) -> Result<String, String> {
    let path = folder.join(app);
    let saved = fs::metadata(&path)
        .and_then(|data| data.modified())
        .map_err(|_| format!("No checkup of {app} yet, run one first"))?;
    if now.duration_since(saved).unwrap_or_default() > FRESH {
        return Err(format!(
            "The checkup of {app} is over an hour old, run it again"
        ));
    }
    fs::read_to_string(&path).map_err(|error| format!("Cannot read {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checkup_is_read_back_for_an_hour() {
        let folder = env::temp_dir().join(format!("checkup-saved-{}", std::process::id()));
        let now = SystemTime::now();
        assert!(read_in(&folder, "radarr", now).is_err());
        write_in(&folder, "radarr", "text").unwrap();
        assert_eq!(Ok("text".into()), read_in(&folder, "radarr", now));
        let later = now + FRESH + Duration::from_secs(60);
        assert_eq!(
            Err("The checkup of radarr is over an hour old, run it again".into()),
            read_in(&folder, "radarr", later)
        );
        fs::remove_dir_all(&folder).unwrap();
    }
}
