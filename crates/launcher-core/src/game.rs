use std::ffi::OsString;
use std::path::{Path, PathBuf};

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

pub struct GameWatcher {
    system: Option<System>,
}

impl Default for GameWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl GameWatcher {
    pub fn new() -> Self {
        Self {
            system: System::new().ok(),
        }
    }

    pub fn is_running(&mut self, game_dir: &Path) -> bool {
        let Some(system) = self.system.as_mut() else {
            return false;
        };
        let Ok(game_dir) = game_dir.canonicalize() else {
            return false;
        };
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_cwd(UpdateKind::OnlyIfNotSet),
        );
        system.processes().values().any(|process| {
            is_java(&process.name().to_string_lossy())
                && belongs_to(&game_dir, process.cwd(), process.cmd())
        })
    }
}

fn is_java(name: &str) -> bool {
    let name = name.to_lowercase();
    name == "java" || name == "javaw" || name.starts_with("java.") || name.starts_with("javaw.")
}

fn belongs_to(game_dir: &Path, cwd: Option<&Path>, cmd: &[OsString]) -> bool {
    let in_game_dir = cwd
        .map(|cwd| {
            cwd.canonicalize()
                .unwrap_or_else(|_| PathBuf::from(cwd))
                .starts_with(game_dir)
        })
        .unwrap_or(false);
    if in_game_dir {
        return true;
    }
    let needle = game_dir.to_string_lossy();
    cmd.iter()
        .any(|argument| argument.to_string_lossy().contains(needle.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_java_names() {
        assert!(is_java("java"));
        assert!(is_java("javaw.exe"));
        assert!(is_java("java.exe"));
        assert!(!is_java("javascript"));
        assert!(!is_java("prismlauncher"));
    }

    #[test]
    fn matches_by_working_directory() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().canonicalize().unwrap();
        assert!(belongs_to(&game, Some(&game), &[]));
        assert!(!belongs_to(&game, Some(Path::new("/")), &[]));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn detects_a_real_java_process() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("minecraft");
        std::fs::create_dir_all(&game).unwrap();
        let fake_java = dir.path().join("java");
        std::fs::copy("/bin/sh", &fake_java).unwrap();

        let mut watcher = GameWatcher::new();
        assert!(!watcher.is_running(&game));

        let mut child = std::process::Command::new(&fake_java)
            .arg("-c")
            .arg("sleep 30; true")
            .current_dir(&game)
            .spawn()
            .unwrap();
        let detected = (0..30).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            watcher.is_running(&game)
        });
        assert!(detected);

        child.kill().unwrap();
        child.wait().unwrap();
        assert!(!watcher.is_running(&game));
    }

    #[test]
    fn matches_by_game_dir_argument() {
        let game = Path::new("/jogos/PaulinSMP/minecraft");
        let cmd = vec![
            OsString::from("java"),
            OsString::from("--gameDir"),
            OsString::from("/jogos/PaulinSMP/minecraft"),
        ];
        assert!(belongs_to(game, None, &cmd));
        assert!(!belongs_to(game, None, &[OsString::from("java")]));
    }
}
