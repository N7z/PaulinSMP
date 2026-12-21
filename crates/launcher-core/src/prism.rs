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
    let mut config = fs::read_to_string(&config_path).unwrap_or_else(|_| {
        format!("[General]\nConfigVersion=1.2\nInstanceType=OneSix\nname={INSTANCE_NAME}\niconKey=default\nMinMemAlloc=1024\n")
    });
    config = set_cfg_value(&config, "OverrideMemory", "true");
    config = set_cfg_value(&config, "MaxMemAlloc", &memory_mb.to_string());
    fs::write(config_path, config)?;
    Ok(game)
}

fn set_cfg_value(text: &str, key: &str, value: &str) -> String {
    let prefix = format!("{key}=");
    let line = format!("{key}={value}");
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if let Some(existing) = lines.iter_mut().find(|l| l.starts_with(&prefix)) {
        *existing = line;
    } else if let Some(position) = lines.iter().position(|l| l.trim() == "[General]") {
        lines.insert(position + 1, line);
    } else {
        lines.insert(0, "[General]".to_string());
        lines.insert(1, line);
    }
    let mut result = lines.join("\n");
    result.push('\n');
    result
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

        prepare(dir.path(), &versions, 8192).unwrap();
        let cfg = fs::read_to_string(instance_dir(dir.path()).join("instance.cfg")).unwrap();
        assert!(cfg.contains("MaxMemAlloc=8192"));
        assert_eq!(cfg.matches("MaxMemAlloc=").count(), 1);
    }

    #[test]
    fn keeps_other_cfg_lines() {
        let text = "[General]\nname=PaulinSMP\nMaxMemAlloc=2048\nJavaPath=/java\n";
        let updated = set_cfg_value(text, "MaxMemAlloc", "6144");
        assert_eq!(
            updated,
            "[General]\nname=PaulinSMP\nMaxMemAlloc=6144\nJavaPath=/java\n"
        );
        let inserted = set_cfg_value(text, "OverrideMemory", "true");
        assert!(inserted.starts_with("[General]\nOverrideMemory=true\n"));
    }
}
