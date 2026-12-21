use std::io;
use std::process::{Command, Stdio};

use crate::{DetectedLauncher, INSTANCE_NAME, LaunchTarget, LauncherKind, prism};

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

    let mut command = match &launcher.target {
        LaunchTarget::Exe(exe) => {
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
