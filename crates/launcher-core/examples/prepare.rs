use std::path::PathBuf;

use launcher_core::{DetectedLauncher, LaunchTarget, LauncherKind, Progress, prepare};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let kind = match args.next().as_deref() {
        Some("official") => LauncherKind::Official,
        Some("sklauncher") => LauncherKind::SkLauncher4,
        _ => LauncherKind::Prism,
    };
    let data_dir = PathBuf::from(args.next().expect("informe a pasta de dados do launcher"));
    let launcher = DetectedLauncher {
        kind,
        target: LaunchTarget::Exe(PathBuf::from("/bin/true")),
        data_dir,
    };
    let prepared = prepare(&launcher, None, &|progress| match progress {
        Progress::Step(text) => println!("{text}"),
        Progress::Reading { done, total } if done == total => {
            println!("lidos {total} arquivos do pack")
        }
        Progress::Downloading { done, total, name } => println!("[{done}/{total}] {name}"),
        _ => {}
    })?;
    println!("pronto em {}", prepared.game_dir.display());
    Ok(())
}
