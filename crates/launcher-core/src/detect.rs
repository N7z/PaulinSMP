use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::sklauncher;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LauncherKind {
    Official,
    Prism,
    SkLauncher,
    SkLauncher4,
}

impl LauncherKind {
    pub fn label(self) -> &'static str {
        match self {
            LauncherKind::Official => "Minecraft Launcher (oficial)",
            LauncherKind::Prism => "Prism Launcher",
            LauncherKind::SkLauncher => "SKlauncher",
            LauncherKind::SkLauncher4 => "SKlauncher 4",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaunchTarget {
    Exe(PathBuf),
    Flatpak(String),
    StoreApp(String),
    JavaJar { java: PathBuf, jar: PathBuf },
}

impl LaunchTarget {
    pub fn describe(&self) -> String {
        match self {
            LaunchTarget::Exe(path) => path.display().to_string(),
            LaunchTarget::Flatpak(id) => format!("flatpak: {id}"),
            LaunchTarget::StoreApp(id) => format!("Microsoft Store: {id}"),
            LaunchTarget::JavaJar { jar, .. } => jar.display().to_string(),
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
    pub fn repaired(self) -> Option<Self> {
        match &self.target {
            LaunchTarget::Exe(path) if is_java_binary(&file_name_lower(path)) => {
                from_manual_path(path.clone()).ok()
            }
            LaunchTarget::Exe(path)
                if self.kind == LauncherKind::SkLauncher
                    && (is_sklauncher4(path) || is_installer(&file_name_lower(path))) =>
            {
                from_manual_path(path.clone()).ok()
            }
            LaunchTarget::Exe(path)
                if self.kind == LauncherKind::SkLauncher4 && !path.is_file() =>
            {
                path.parent()
                    .and_then(|dir| newest_sklauncher_appimage(&[dir.to_path_buf()]))
                    .map(sklauncher4)
                    .or(Some(self))
            }
            _ => Some(self),
        }
    }

    pub fn still_exists(&self) -> bool {
        match &self.target {
            LaunchTarget::Exe(path) => path.is_file(),
            LaunchTarget::Flatpak(id) => flatpak_installed(id),
            LaunchTarget::StoreApp(_) => store_app_installed(),
            LaunchTarget::JavaJar { java, jar } => jar.is_file() && java_available(java),
        }
    }
}

pub fn detect_all() -> Vec<DetectedLauncher> {
    let mut found = Vec::new();
    found.extend(detect_official());
    found.extend(detect_prism());
    found.extend(detect_sklauncher4());
    found.extend(detect_sklauncher());
    found
}

fn file_name_lower(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn is_java_binary(name: &str) -> bool {
    matches!(name, "java" | "javaw" | "java.exe" | "javaw.exe")
}

fn find_sklauncher_jar_above(start: &Path) -> Option<PathBuf> {
    start.ancestors().take(5).find_map(|dir| {
        let jar = dir.join(SKLAUNCHER_JAR);
        jar.is_file().then_some(jar)
    })
}

fn java_beside_jar(jar: &Path) -> PathBuf {
    let bundled = jar
        .parent()
        .map(|dir| dir.join("jre").join("bin").join(JAVAW))
        .filter(|path| path.is_file());
    bundled
        .or_else(|| find_in_path(JAVAW.trim_end_matches(".exe")))
        .unwrap_or_else(|| PathBuf::from(JAVAW))
}

fn sklauncher3(java: PathBuf, jar: PathBuf) -> DetectedLauncher {
    DetectedLauncher {
        kind: LauncherKind::SkLauncher,
        target: LaunchTarget::JavaJar { java, jar },
        data_dir: official_data_dir(),
    }
}

fn sklauncher4(exe: PathBuf) -> DetectedLauncher {
    DetectedLauncher {
        kind: LauncherKind::SkLauncher4,
        target: LaunchTarget::Exe(exe),
        data_dir: sklauncher::home_dir(),
    }
}

fn is_installer(name: &str) -> bool {
    name.ends_with(".exe") && name.contains("setup")
}

fn is_sklauncher_appimage(name: &str) -> bool {
    name.starts_with("sklauncher") && name.ends_with(".appimage")
}

fn is_sklauncher4(exe: &Path) -> bool {
    is_sklauncher_appimage(&file_name_lower(exe))
        || exe
            .parent()
            .is_some_and(|dir| dir.join("resources").join("app.asar").is_file())
}

fn appimage_version(name: &str) -> Vec<u32> {
    name.trim_start_matches("sklauncher")
        .trim_start_matches(['-', '_', ' '])
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .next()
        .unwrap_or_default()
        .split('.')
        .map_while(|part| part.parse().ok())
        .collect()
}

fn newest_sklauncher_appimage(dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| is_sklauncher_appimage(&file_name_lower(path)) && path.is_file())
        .max_by_key(|path| appimage_version(&file_name_lower(path)))
}

fn detect_sklauncher4() -> Option<DetectedLauncher> {
    #[cfg(windows)]
    let found = {
        let programs = dirs::data_local_dir().map(|local| local.join("Programs"));
        let machine_wide = std::env::var_os("ProgramFiles").map(PathBuf::from);
        [programs, machine_wide]
            .into_iter()
            .flatten()
            .map(|dir| dir.join("sklauncher").join("sklauncher.exe"))
            .find(|exe| exe.is_file())
    };
    #[cfg(not(windows))]
    let found = {
        let home = dirs::home_dir().unwrap_or_default();
        let mut folders = vec![
            home.join("Applications"),
            home.join("AppImages"),
            home.join(".local").join("bin"),
            home,
        ];
        folders.extend(dirs::download_dir());
        folders.extend(dirs::desktop_dir());
        newest_sklauncher_appimage(&folders).or_else(|| {
            find_in_path("sklauncher")
                .and_then(|exe| exe.canonicalize().ok())
                .filter(|exe| is_sklauncher4(exe))
        })
    };
    found.map(sklauncher4)
}

pub fn from_manual_path(exe: PathBuf) -> Result<DetectedLauncher, String> {
    let name = file_name_lower(&exe);

    if is_java_binary(&name) {
        return match find_sklauncher_jar_above(&exe) {
            Some(jar) => Ok(sklauncher3(exe, jar)),
            None => Err(
                "Esse arquivo é o Java, não um launcher. Escolha o executável do launcher.".into(),
            ),
        };
    }

    if name.contains("sklauncher") {
        if name.ends_with(".jar") {
            let java = java_beside_jar(&exe);
            return Ok(sklauncher3(java, exe));
        }
        if is_installer(&name) {
            return Err(
                "Esse é o instalador do SKlauncher. Instale ele primeiro e depois escolha o SKlauncher instalado.".into(),
            );
        }
        if is_sklauncher4(&exe) {
            return Ok(sklauncher4(exe));
        }
        return Ok(DetectedLauncher {
            kind: LauncherKind::SkLauncher,
            target: LaunchTarget::Exe(exe),
            data_dir: official_data_dir(),
        });
    }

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
        _ => official_data_dir(),
    };

    Ok(DetectedLauncher {
        kind,
        target: LaunchTarget::Exe(exe),
        data_dir,
    })
}

const SKLAUNCHER_JAR: &str = "SKlauncher.jar";

#[cfg(windows)]
const JAVAW: &str = "javaw.exe";
#[cfg(not(windows))]
const JAVAW: &str = "java";

fn java_available(java: &Path) -> bool {
    java.is_file() || java.components().count() == 1
}

fn detect_sklauncher() -> Vec<DetectedLauncher> {
    let mut candidates = vec![
        dirs::data_dir().unwrap_or_default().join("sklauncher"),
        official_data_dir(),
    ];
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".minecraft"));
    }
    candidates.dedup();
    candidates
        .into_iter()
        .map(|dir| dir.join(SKLAUNCHER_JAR))
        .find(|jar| jar.is_file())
        .map(|jar| sklauncher3(java_beside_jar(&jar), jar))
        .into_iter()
        .collect()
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
        let launcher = from_manual_path(PathBuf::from("/algum/lugar/PrismLauncher.exe")).unwrap();
        assert_eq!(launcher.kind, LauncherKind::Prism);
    }

    #[test]
    fn manual_path_defaults_to_official() {
        let launcher =
            from_manual_path(PathBuf::from("/algum/lugar/MinecraftLauncher.exe")).unwrap();
        assert_eq!(launcher.kind, LauncherKind::Official);
    }

    #[test]
    fn manual_java_inside_sklauncher_becomes_sklauncher() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("sklauncher");
        let bin = root.join("jre").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(root.join("SKlauncher.jar"), b"").unwrap();
        let javaw = bin.join("javaw.exe");
        std::fs::write(&javaw, b"").unwrap();

        let launcher = from_manual_path(javaw.clone()).unwrap();
        assert_eq!(launcher.kind, LauncherKind::SkLauncher);
        assert_eq!(
            launcher.target,
            LaunchTarget::JavaJar {
                java: javaw,
                jar: root.join("SKlauncher.jar")
            }
        );
    }

    #[test]
    fn repairs_java_saved_as_official() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("sklauncher");
        let bin = root.join("jre").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(root.join("SKlauncher.jar"), b"").unwrap();
        let javaw = bin.join("javaw.exe");
        std::fs::write(&javaw, b"").unwrap();

        let saved = DetectedLauncher {
            kind: LauncherKind::Official,
            target: LaunchTarget::Exe(javaw),
            data_dir: PathBuf::from("/x"),
        };
        assert_eq!(saved.repaired().unwrap().kind, LauncherKind::SkLauncher);
    }

    #[test]
    fn manual_plain_java_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let java = dir.path().join("java.exe");
        std::fs::write(&java, b"").unwrap();
        assert!(from_manual_path(java).is_err());
    }

    #[test]
    fn manual_sklauncher_jar_uses_bundled_java() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("jre").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(JAVAW), b"").unwrap();
        let jar = dir.path().join("SKlauncher.jar");
        std::fs::write(&jar, b"").unwrap();

        let launcher = from_manual_path(jar.clone()).unwrap();
        assert_eq!(launcher.kind, LauncherKind::SkLauncher);
        assert_eq!(
            launcher.target,
            LaunchTarget::JavaJar {
                java: bin.join(JAVAW),
                jar
            }
        );
    }

    #[test]
    fn manual_sklauncher4_is_recognized() {
        let appimage = PathBuf::from("/x/SKlauncher-4.0.59-x86_64.AppImage");
        assert_eq!(
            from_manual_path(appimage).unwrap().kind,
            LauncherKind::SkLauncher4
        );

        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("sklauncher.exe");
        std::fs::write(&exe, b"").unwrap();
        assert_eq!(
            from_manual_path(exe.clone()).unwrap().kind,
            LauncherKind::SkLauncher
        );
        std::fs::create_dir(dir.path().join("resources")).unwrap();
        std::fs::write(dir.path().join("resources").join("app.asar"), b"").unwrap();
        assert_eq!(
            from_manual_path(exe).unwrap().kind,
            LauncherKind::SkLauncher4
        );
    }

    #[test]
    fn manual_sklauncher_installer_is_rejected() {
        assert!(from_manual_path(PathBuf::from("/x/SKlauncher-4.0.59-setup.exe")).is_err());
    }

    #[test]
    fn follows_appimage_renamed_by_update() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "SKlauncher-4.0.9-x86_64.AppImage",
            "SKlauncher-4.0.60-x86_64.AppImage",
            "Outro-9.0.0.AppImage",
        ] {
            std::fs::write(dir.path().join(name), b"").unwrap();
        }
        let saved = sklauncher4(dir.path().join("SKlauncher-4.0.59-x86_64.AppImage"));
        assert_eq!(
            saved.repaired().unwrap().target,
            LaunchTarget::Exe(dir.path().join("SKlauncher-4.0.60-x86_64.AppImage"))
        );
    }

    #[test]
    fn repairs_appimage_saved_as_old_sklauncher() {
        let saved = DetectedLauncher {
            kind: LauncherKind::SkLauncher,
            target: LaunchTarget::Exe(PathBuf::from("/x/SKlauncher-4.0.59-x86_64.AppImage")),
            data_dir: PathBuf::from("/x"),
        };
        assert_eq!(saved.repaired().unwrap().kind, LauncherKind::SkLauncher4);
    }

    #[test]
    fn detect_does_not_panic() {
        let _ = detect_all();
    }
}
