use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LauncherKind {
    Official,
    Prism,
}

impl LauncherKind {
    pub fn label(self) -> &'static str {
        match self {
            LauncherKind::Official => "Minecraft Launcher (oficial)",
            LauncherKind::Prism => "Prism Launcher",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaunchTarget {
    Exe(PathBuf),
    Flatpak(String),
    StoreApp(String),
}

impl LaunchTarget {
    pub fn describe(&self) -> String {
        match self {
            LaunchTarget::Exe(path) => path.display().to_string(),
            LaunchTarget::Flatpak(id) => format!("flatpak: {id}"),
            LaunchTarget::StoreApp(id) => format!("Microsoft Store: {id}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedLauncher {
    pub kind: LauncherKind,
    pub target: LaunchTarget,
    pub data_dir: PathBuf,
}

impl DetectedLauncher {
    pub fn still_exists(&self) -> bool {
        match &self.target {
            LaunchTarget::Exe(path) => path.is_file(),
            LaunchTarget::Flatpak(id) => flatpak_installed(id),
            LaunchTarget::StoreApp(_) => store_app_installed(),
        }
    }
}

pub fn detect_all() -> Vec<DetectedLauncher> {
    let mut found = Vec::new();
    found.extend(detect_official());
    found.extend(detect_prism());
    found
}

pub fn from_manual_path(exe: PathBuf) -> DetectedLauncher {
    let name = exe
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let kind = if name.contains("prism") {
        LauncherKind::Prism
    } else {
        LauncherKind::Official
    };

    let portable_dir = exe.parent().map(Path::to_path_buf);
    let data_dir = match kind {
        LauncherKind::Prism => portable_dir
            .filter(|dir| dir.join("instances").is_dir())
            .unwrap_or_else(prism_data_dir),
        LauncherKind::Official => official_data_dir(),
    };

    DetectedLauncher {
        kind,
        target: LaunchTarget::Exe(exe),
        data_dir,
    }
}

#[cfg(windows)]
const STORE_PACKAGE: &str = "Microsoft.4297127D64EC6_8wekyb3d8bbwe";

fn official_data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        dirs::data_dir().unwrap_or_default().join(".minecraft")
    }
    #[cfg(not(windows))]
    {
        dirs::home_dir().unwrap_or_default().join(".minecraft")
    }
}

fn detect_official() -> Vec<DetectedLauncher> {
    let mut found = Vec::new();

    #[cfg(windows)]
    {
        let mut candidates = Vec::new();
        for var in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Some(dir) = std::env::var_os(var) {
                candidates.push(
                    PathBuf::from(dir)
                        .join("Minecraft Launcher")
                        .join("MinecraftLauncher.exe"),
                );
            }
        }
        if let Some(exe) = candidates.into_iter().find(|p| p.is_file()) {
            found.push(DetectedLauncher {
                kind: LauncherKind::Official,
                target: LaunchTarget::Exe(exe),
                data_dir: official_data_dir(),
            });
        } else if store_app_installed() {
            found.push(DetectedLauncher {
                kind: LauncherKind::Official,
                target: LaunchTarget::StoreApp(format!("{STORE_PACKAGE}!Minecraft")),
                data_dir: official_data_dir(),
            });
        }
    }

    #[cfg(not(windows))]
    {
        let exe = find_in_path("minecraft-launcher").or_else(|| {
            let opt = PathBuf::from("/opt/minecraft-launcher/minecraft-launcher");
            opt.is_file().then_some(opt)
        });
        if let Some(exe) = exe {
            found.push(DetectedLauncher {
                kind: LauncherKind::Official,
                target: LaunchTarget::Exe(exe),
                data_dir: official_data_dir(),
            });
        } else if flatpak_installed("com.mojang.Minecraft") {
            found.push(DetectedLauncher {
                kind: LauncherKind::Official,
                target: LaunchTarget::Flatpak("com.mojang.Minecraft".into()),
                data_dir: dirs::home_dir()
                    .unwrap_or_default()
                    .join(".var/app/com.mojang.Minecraft/.minecraft"),
            });
        }
    }

    found
}

fn prism_data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_default().join("PrismLauncher")
}

fn detect_prism() -> Vec<DetectedLauncher> {
    let mut found = Vec::new();

    #[cfg(windows)]
    {
        let mut candidates = Vec::new();
        if let Some(local) = dirs::data_local_dir() {
            candidates.push(
                local
                    .join("Programs")
                    .join("PrismLauncher")
                    .join("prismlauncher.exe"),
            );
        }
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(dir) = std::env::var_os(var) {
                candidates.push(
                    PathBuf::from(dir)
                        .join("PrismLauncher")
                        .join("prismlauncher.exe"),
                );
            }
        }
        if let Some(home) = dirs::home_dir() {
            candidates.push(home.join("scoop/apps/prismlauncher/current/prismlauncher.exe"));
        }
        if let Some(exe) = candidates.into_iter().find(|p| p.is_file()) {
            found.push(DetectedLauncher {
                kind: LauncherKind::Prism,
                target: LaunchTarget::Exe(exe),
                data_dir: prism_data_dir(),
            });
        }
    }

    #[cfg(not(windows))]
    {
        const FLATPAK_ID: &str = "org.prismlauncher.PrismLauncher";
        if let Some(exe) = find_in_path("prismlauncher") {
            found.push(DetectedLauncher {
                kind: LauncherKind::Prism,
                target: LaunchTarget::Exe(exe),
                data_dir: prism_data_dir(),
            });
        } else if flatpak_installed(FLATPAK_ID) {
            found.push(DetectedLauncher {
                kind: LauncherKind::Prism,
                target: LaunchTarget::Flatpak(FLATPAK_ID.into()),
                data_dir: dirs::home_dir()
                    .unwrap_or_default()
                    .join(".var/app")
                    .join(FLATPAK_ID)
                    .join("data/PrismLauncher"),
            });
        }
    }

    found
}

#[allow(dead_code)]
fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|dir| {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let exe = dir.join(format!("{name}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
        None
    })
}

#[allow(unused_variables)]
fn flatpak_installed(id: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        let system = Path::new("/var/lib/flatpak/app").join(id);
        let user = dirs::data_dir()
            .unwrap_or_default()
            .join("flatpak/app")
            .join(id);
        system.is_dir() || user.is_dir()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

fn store_app_installed() -> bool {
    #[cfg(windows)]
    {
        dirs::data_local_dir()
            .map(|local| local.join("Packages").join(STORE_PACKAGE).is_dir())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_path_guesses_prism() {
        let launcher = from_manual_path(PathBuf::from("/algum/lugar/PrismLauncher.exe"));
        assert_eq!(launcher.kind, LauncherKind::Prism);
    }

    #[test]
    fn manual_path_defaults_to_official() {
        let launcher = from_manual_path(PathBuf::from("/algum/lugar/MinecraftLauncher.exe"));
        assert_eq!(launcher.kind, LauncherKind::Official);
    }

    #[test]
    fn detect_does_not_panic() {
        let _ = detect_all();
    }
}
