use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::{DetectedLauncher, INSTANCE_NAME, LaunchTarget, LauncherKind, prism, sklauncher};

#[cfg(unix)]
fn ensure_executable(exe: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let is_appimage = exe
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("appimage"));
    if !is_appimage {
        return Ok(());
    }
    let mut permissions = exe.metadata()?.permissions();
    if permissions.mode() & 0o100 == 0 {
        permissions.set_mode(permissions.mode() | 0o100);
        std::fs::set_permissions(exe, permissions)?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn ensure_executable(_exe: &Path) -> io::Result<()> {
    Ok(())
}

pub fn launch(launcher: &DetectedLauncher, server_address: Option<&str>) -> io::Result<()> {
    let mut args: Vec<String> = Vec::new();
    if launcher.kind == LauncherKind::Prism && prism::instance_dir(&launcher.data_dir).is_dir() {
        args.push("--launch".into());
        args.push(INSTANCE_NAME.into());
        if let Some(address) = server_address {
            args.push("--server".into());
            args.push(address.into());
        }
    }

    if launcher.kind == LauncherKind::SkLauncher4 && sklauncher::has_instance(&launcher.data_dir) {
        args.push("--launch-instance".into());
        args.push(sklauncher::INSTANCE_ID.into());
    }

    let mut command = match &launcher.target {
        LaunchTarget::Exe(exe) => {
            ensure_executable(exe)?;
            let mut c = Command::new(exe);
            if let Some(dir) = exe.parent() {
                c.current_dir(dir);
            }
            c.args(&args);
            c
        }
        LaunchTarget::Flatpak(id) => {
            let mut c = Command::new("flatpak");
            c.arg("run").arg(id).args(&args);
            c
        }
        LaunchTarget::JavaJar { java, jar } => {
            let mut c = Command::new(java);
            if let Some(dir) = jar.parent() {
                c.current_dir(dir);
            }
            c.arg("-Xmx512M").arg("-jar").arg(jar);
            c
        }
        LaunchTarget::StoreApp(app_id) => {
            let mut c = Command::new("explorer.exe");
            c.arg(format!("shell:AppsFolder\\{app_id}"));
            c
        }
    };

    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        command.creation_flags(DETACHED_PROCESS);
    }

    command.spawn().map(|_child| ())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn makes_downloaded_appimage_executable() {
        let dir = tempfile::tempdir().unwrap();
        let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
        for (name, expected) in [("SKlauncher.AppImage", 0o744), ("outro", 0o644)] {
            let exe = dir.path().join(name);
            std::fs::write(&exe, b"").unwrap();
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o644)).unwrap();
            ensure_executable(&exe).unwrap();
            assert_eq!(mode(&exe), expected);
        }
    }
}
