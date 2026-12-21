use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use serde_json::json;

use crate::INSTANCE_NAME;
use crate::packwiz::Versions;

pub fn instance_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("instances").join(INSTANCE_NAME)
}

pub fn game_dir(data_dir: &Path) -> PathBuf {
    let instance = instance_dir(data_dir);
    let legacy = instance.join(".minecraft");
    if legacy.is_dir() {
        legacy
    } else {
        instance.join("minecraft")
    }
}

pub fn prepare(data_dir: &Path, versions: &Versions, memory_mb: u32) -> Result<PathBuf> {
    let Some(fabric) = versions.fabric.as_deref() else {
        bail!("o pack não define a versão do Fabric");
    };
    let instance = instance_dir(data_dir);
    let game = game_dir(data_dir);
    fs::create_dir_all(&game)?;

    let components = json!({
        "components": [
            {
                "cachedName": "Minecraft",
                "important": true,
                "uid": "net.minecraft",
                "version": versions.minecraft
            },
            {
                "cachedName": "Intermediary Mappings",
                "dependencyOnly": true,
                "uid": "net.fabricmc.intermediary",
                "version": versions.minecraft
            },
            {
                "cachedName": "Fabric Loader",
                "uid": "net.fabricmc.fabric-loader",
                "version": fabric
            }
        ],
        "formatVersion": 1
    });
    fs::write(
        instance.join("mmc-pack.json"),
        serde_json::to_string_pretty(&components)?,
    )?;

    let config_path = instance.join("instance.cfg");
    if !config_path.exists() {
        let config = format!(
            "[General]\nConfigVersion=1.2\nInstanceType=OneSix\nname={INSTANCE_NAME}\niconKey=default\nOverrideMemory=true\nMinMemAlloc=1024\nMaxMemAlloc={memory_mb}\n"
        );
        fs::write(config_path, config)?;
    }
    Ok(game)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_instance_files() {
        let dir = tempfile::tempdir().unwrap();
        let versions = Versions {
            minecraft: "1.21.1".into(),
            fabric: Some("0.20.1".into()),
        };
        let game = prepare(dir.path(), &versions, 4096).unwrap();
        assert!(game.ends_with("instances/PaulinSMP/minecraft"));
        let pack = fs::read_to_string(instance_dir(dir.path()).join("mmc-pack.json")).unwrap();
        assert!(pack.contains("net.fabricmc.fabric-loader"));
        assert!(pack.contains("0.20.1"));
        let cfg = fs::read_to_string(instance_dir(dir.path()).join("instance.cfg")).unwrap();
        assert!(cfg.contains("MaxMemAlloc=4096"));
    }
}
