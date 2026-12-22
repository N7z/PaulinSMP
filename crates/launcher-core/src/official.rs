use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};

use crate::INSTANCE_NAME;
use crate::http;
use crate::packwiz::Versions;

const PROFILE_KEY: &str = "paulinsmp";
const PROFILE_FILES: [&str; 2] = [
    "launcher_profiles.json",
    "launcher_profiles_microsoft_store.json",
];

pub fn game_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_default()
        .join(INSTANCE_NAME)
        .join("minecraft")
}

pub fn version_id(versions: &Versions, fabric: &str) -> String {
    format!("fabric-loader-{fabric}-{}", versions.minecraft)
}

pub fn install_fabric_json(
    minecraft_dir: &Path,
    versions: &Versions,
    fabric: &str,
) -> Result<PathBuf> {
    let id = version_id(versions, fabric);
    let version_dir = minecraft_dir.join("versions").join(&id);
    let json_path = version_dir.join(format!("{id}.json"));
    if !json_path.is_file() {
        let url = format!(
            "https://meta.fabricmc.net/v2/versions/loader/{}/{fabric}/profile/json",
            versions.minecraft
        );
        let profile = http::get_text(&url)?;
        serde_json::from_str::<Value>(&profile).context("perfil do Fabric inválido")?;
        fs::create_dir_all(&version_dir)?;
        fs::write(&json_path, profile)?;
    }
    Ok(version_dir)
}

fn install_fabric_version(
    minecraft_dir: &Path,
    versions: &Versions,
    fabric: &str,
) -> Result<String> {
    let id = version_id(versions, fabric);
    let version_dir = install_fabric_json(minecraft_dir, versions, fabric)?;
    let jar_path = version_dir.join(format!("{id}.jar"));
    if !jar_path.exists() {
        fs::write(jar_path, [])?;
    }
    Ok(id)
}

pub fn upsert_profile(document: &mut Value, version_id: &str, game_dir: &Path, memory_mb: u32) {
    if !document.is_object() {
        *document = json!({});
    }
    let root = document.as_object_mut().expect("objeto garantido acima");
    let profiles = root
        .entry("profiles")
        .or_insert_with(|| Value::Object(Map::new()));
    if !profiles.is_object() {
        *profiles = Value::Object(Map::new());
    }
    let profiles = profiles.as_object_mut().expect("objeto garantido acima");

    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let created = profiles
        .get(PROFILE_KEY)
        .and_then(|profile| profile.get("created"))
        .cloned()
        .unwrap_or_else(|| Value::String(now.clone()));

    profiles.insert(
        PROFILE_KEY.to_string(),
        json!({
            "name": INSTANCE_NAME,
            "type": "custom",
            "icon": "Grass",
            "created": created,
            "lastUsed": now,
            "lastVersionId": version_id,
            "gameDir": game_dir.to_string_lossy(),
            "javaArgs": format!("-Xms1G -Xmx{memory_mb}M -XX:+UseG1GC")
        }),
    );

    root.entry("version").or_insert(json!(3));
    root.entry("settings").or_insert(json!({}));
}

fn write_profiles(
    minecraft_dir: &Path,
    version_id: &str,
    game_dir: &Path,
    memory_mb: u32,
) -> Result<()> {
    let existing: Vec<PathBuf> = PROFILE_FILES
        .iter()
        .map(|name| minecraft_dir.join(name))
        .filter(|path| path.is_file())
        .collect();
    let targets = if existing.is_empty() {
        vec![minecraft_dir.join(PROFILE_FILES[0])]
    } else {
        existing
    };

    for path in targets {
        let mut document = match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("{} está corrompido", path.display()))?,
            Err(_) => json!({}),
        };
        upsert_profile(&mut document, version_id, game_dir, memory_mb);
        fs::write(&path, serde_json::to_string_pretty(&document)?)?;
    }
    Ok(())
}

pub fn prepare(minecraft_dir: &Path, versions: &Versions, memory_mb: u32) -> Result<PathBuf> {
    let Some(fabric) = versions.fabric.as_deref() else {
        bail!("o pack não define a versão do Fabric");
    };
    fs::create_dir_all(minecraft_dir)?;
    let id = install_fabric_version(minecraft_dir, versions, fabric)?;
    let game = game_dir();
    fs::create_dir_all(&game)?;
    write_profiles(minecraft_dir, &id, &game, memory_mb)?;
    Ok(game)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_other_profiles_and_settings() {
        let mut document = json!({
            "profiles": { "outro": { "name": "Vanilla" } },
            "settings": { "keepLauncherOpen": true },
            "version": 3
        });
        upsert_profile(
            &mut document,
            "fabric-loader-0.20.1-1.21.1",
            Path::new("/jogo"),
            4096,
        );
        assert_eq!(document["profiles"]["outro"]["name"], "Vanilla");
        assert_eq!(document["settings"]["keepLauncherOpen"], true);
        assert_eq!(
            document["profiles"]["paulinsmp"]["lastVersionId"],
            "fabric-loader-0.20.1-1.21.1"
        );
        assert_eq!(document["profiles"]["paulinsmp"]["gameDir"], "/jogo");
    }

    #[test]
    fn keeps_creation_date_on_update() {
        let mut document = json!({});
        upsert_profile(&mut document, "a", Path::new("/jogo"), 4096);
        let created = document["profiles"]["paulinsmp"]["created"].clone();
        upsert_profile(&mut document, "b", Path::new("/jogo"), 4096);
        assert_eq!(document["profiles"]["paulinsmp"]["created"], created);
        assert_eq!(document["profiles"]["paulinsmp"]["lastVersionId"], "b");
    }
}
