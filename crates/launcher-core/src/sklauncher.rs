use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

use crate::INSTANCE_NAME;
use crate::official;
use crate::packwiz::Versions;

pub const INSTANCE_ID: &str = "paulinsmp";
const INSTANCES_FILE: &str = "instances.json";
const MANAGED_MARKER: &str = ".sklauncher";

pub fn home_dir() -> PathBuf {
    #[cfg(windows)]
    let base = dirs::data_dir();
    #[cfg(not(windows))]
    let base = dirs::home_dir();
    base.unwrap_or_default().join(".sklauncher")
}

fn storage_dir(home: &Path) -> PathBuf {
    fs::read_to_string(home.join("location.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|location| location["dataDir"].as_str().map(str::to_string))
        .filter(|dir| !dir.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.to_path_buf())
}

pub fn game_dir(home: &Path) -> PathBuf {
    storage_dir(home).join("instances").join(INSTANCE_ID)
}

pub fn has_instance(home: &Path) -> bool {
    load_instances(home).is_ok_and(|document| find_instance(&document).is_some())
}

fn is_running() -> bool {
    let Ok(mut system) = System::new() else {
        return false;
    };
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    system
        .processes()
        .values()
        .any(|process| is_sklauncher_process(&process.name().to_string_lossy()))
}

fn is_sklauncher_process(name: &str) -> bool {
    let name = name.to_lowercase();
    name == "sklauncher" || name == "sklauncher.exe"
}

fn load_instances(home: &Path) -> Result<Value> {
    let live = home.join(INSTANCES_FILE);
    let backup = home.join(format!("{INSTANCES_FILE}.bak"));
    let readable = [&live, &backup].into_iter().find_map(|path| {
        let document: Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
        document["instances"].is_array().then_some(document)
    });
    match readable {
        Some(document) => Ok(document),
        None if live.exists() || backup.exists() => bail!("{} está corrompido", live.display()),
        None => Ok(json!({ "instances": [] })),
    }
}

fn find_instance(document: &Value) -> Option<usize> {
    document["instances"]
        .as_array()?
        .iter()
        .position(|instance| instance["id"] == INSTANCE_ID)
}

fn new_instance(game_dir: &Path) -> Map<String, Value> {
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut instance = Map::new();
    instance.insert("id".into(), json!(INSTANCE_ID));
    instance.insert("name".into(), json!(INSTANCE_NAME));
    instance.insert("type".into(), json!("custom"));
    instance.insert("icon".into(), json!("Grass"));
    instance.insert("directory".into(), json!(game_dir.to_string_lossy()));
    instance.insert("createdAt".into(), json!(now));
    instance.insert("playTime".into(), json!(0));
    instance.insert("sessionCount".into(), json!(0));
    instance
}

fn upsert_instance(
    document: &Value,
    game_dir: &Path,
    versions: &Versions,
    fabric: &str,
    memory_mb: u32,
) -> Value {
    let mut updated = document.clone();
    let position = find_instance(document);
    let Some(instances) = updated["instances"].as_array_mut() else {
        return updated;
    };
    let mut instance = position
        .and_then(|index| instances[index].as_object().cloned())
        .unwrap_or_else(|| new_instance(game_dir));

    instance.insert("gameType".into(), json!("fabric"));
    instance.insert(
        "versionId".into(),
        json!(official::version_id(versions, fabric)),
    );
    instance.insert("minecraftVersion".into(), json!(versions.minecraft));
    instance.insert("loaderVersion".into(), json!(fabric));
    instance.insert("memoryMax".into(), json!(memory_mb));

    match position {
        Some(index) => instances[index] = Value::Object(instance),
        None => instances.push(Value::Object(instance)),
    }
    updated
}

fn save_instances(home: &Path, document: &Value) -> Result<()> {
    let path = home.join(INSTANCES_FILE);
    let temporary = home.join(format!("{INSTANCES_FILE}.paulinsmp.tmp"));
    fs::write(&temporary, serde_json::to_string_pretty(document)?)?;
    fs::rename(&temporary, &path)
        .with_context(|| format!("não deu pra salvar {}", path.display()))?;
    Ok(())
}

fn register_instance(
    home: &Path,
    versions: &Versions,
    fabric: &str,
    memory_mb: u32,
    launcher_running: impl Fn() -> bool,
) -> Result<PathBuf> {
    let game = game_dir(home);
    let current = load_instances(home)?;
    let updated = upsert_instance(&current, &game, versions, fabric, memory_mb);
    if updated != current {
        if launcher_running() {
            bail!(
                "o SKlauncher está aberto (talvez escondido na bandeja, perto do relógio). Feche ele por completo e clique em Jogar de novo"
            );
        }
        fs::create_dir_all(home)?;
        save_instances(home, &updated)?;
    }
    fs::create_dir_all(&game)?;
    Ok(game)
}

pub fn prepare(home: &Path, versions: &Versions, memory_mb: u32) -> Result<PathBuf> {
    let Some(fabric) = versions.fabric.as_deref() else {
        bail!("o pack não define a versão do Fabric");
    };
    let version_dir = official::install_fabric_json(&storage_dir(home), versions, fabric)?;
    fs::write(version_dir.join(MANAGED_MARKER), [])?;
    register_instance(home, versions, fabric, memory_mb, is_running)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn versions() -> Versions {
        Versions {
            minecraft: "1.21.1".into(),
            fabric: Some("0.20.1".into()),
        }
    }

    fn read(home: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(home.join(INSTANCES_FILE)).unwrap()).unwrap()
    }

    #[test]
    fn creates_instance_on_first_run() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join(".sklauncher");
        assert!(!has_instance(&home));
        let game = register_instance(&home, &versions(), "0.20.1", 4096, || false).unwrap();
        assert_eq!(game, home.join("instances").join("paulinsmp"));
        assert!(game.is_dir());
        assert!(has_instance(&home));
        let instance = &read(&home)["instances"][0];
        assert_eq!(instance["versionId"], "fabric-loader-0.20.1-1.21.1");
        assert_eq!(instance["gameType"], "fabric");
        assert_eq!(instance["memoryMax"], 4096);
    }

    #[test]
    fn keeps_other_instances_and_user_changes() {
        let dir = tempfile::tempdir().unwrap();
        let document = json!({
            "instances": [
                { "id": "latest-release", "name": "Latest Release" },
                { "id": "paulinsmp", "name": "Meu SMP", "playTime": 120, "loaderVersion": "0.1.0" }
            ],
            "outro": true
        });
        fs::write(dir.path().join(INSTANCES_FILE), document.to_string()).unwrap();
        register_instance(dir.path(), &versions(), "0.20.1", 4096, || false).unwrap();
        let saved = read(dir.path());
        assert_eq!(saved["outro"], true);
        assert_eq!(saved["instances"].as_array().unwrap().len(), 2);
        assert_eq!(saved["instances"][0], document["instances"][0]);
        assert_eq!(saved["instances"][1]["name"], "Meu SMP");
        assert_eq!(saved["instances"][1]["playTime"], 120);
        assert_eq!(saved["instances"][1]["loaderVersion"], "0.20.1");
    }

    #[test]
    fn only_asks_to_close_when_something_changes() {
        let dir = tempfile::tempdir().unwrap();
        let register = |memory, running: bool| {
            register_instance(dir.path(), &versions(), "0.20.1", memory, move || running)
        };
        assert!(register(4096, true).is_err());
        assert!(!has_instance(dir.path()));
        register(4096, false).unwrap();
        register(4096, true).unwrap();
        assert!(register(8192, true).is_err());
    }

    #[test]
    fn recovers_from_backup_like_sklauncher() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(INSTANCES_FILE), "{quebrado").unwrap();
        assert!(register_instance(dir.path(), &versions(), "0.20.1", 4096, || false).is_err());
        let backup = json!({ "instances": [{ "id": "minha" }] });
        fs::write(dir.path().join("instances.json.bak"), backup.to_string()).unwrap();
        register_instance(dir.path(), &versions(), "0.20.1", 4096, || false).unwrap();
        assert_eq!(read(dir.path())["instances"][0]["id"], "minha");
    }

    #[test]
    fn follows_custom_data_location() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("outro-disco");
        fs::write(
            dir.path().join("location.json"),
            json!({ "dataDir": other }).to_string(),
        )
        .unwrap();
        let game = register_instance(dir.path(), &versions(), "0.20.1", 4096, || false).unwrap();
        assert_eq!(game, other.join("instances").join("paulinsmp"));
        assert!(dir.path().join(INSTANCES_FILE).is_file());
    }

    #[test]
    fn recognizes_process_name() {
        assert!(is_sklauncher_process("sklauncher"));
        assert!(is_sklauncher_process("SKlauncher.exe"));
        assert!(!is_sklauncher_process("paulinsmp-launcher"));
    }
}
