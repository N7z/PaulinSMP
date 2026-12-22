pub mod config;
pub mod detect;
pub mod game;
pub mod http;
pub mod launch;
pub mod official;
pub mod options;
pub mod packwiz;
pub mod prism;
pub mod remote;
pub mod server;
pub mod servers_dat;
pub mod sklauncher;

use std::path::PathBuf;

use anyhow::Result;

pub use config::Config;
pub use detect::{DetectedLauncher, LaunchTarget, LauncherKind, detect_all, from_manual_path};
pub use game::GameWatcher;
pub use launch::launch;
pub use packwiz::{ModEntry, ModSide};
pub use remote::RemoteConfig;
pub use server::ServerStatus;

pub const INSTANCE_NAME: &str = "PaulinSMP";

#[derive(Debug, Clone)]
pub enum Progress {
    Step(String),
    Reading {
        done: usize,
        total: usize,
    },
    Downloading {
        done: usize,
        total: usize,
        name: String,
    },
}

#[derive(Debug, Clone)]
pub struct Prepared {
    pub remote: RemoteConfig,
    pub pack_version: Option<String>,
    pub game_dir: PathBuf,
}

pub fn game_dir_for(launcher: &DetectedLauncher) -> PathBuf {
    match launcher.kind {
        LauncherKind::Prism => prism::game_dir(&launcher.data_dir),
        LauncherKind::Official | LauncherKind::SkLauncher => official::game_dir(),
        LauncherKind::SkLauncher4 => sklauncher::game_dir(&launcher.data_dir),
    }
}

pub fn prepare(
    launcher: &DetectedLauncher,
    memory_override: Option<u32>,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<Prepared> {
    progress(Progress::Step(
        "Buscando configuração do servidor...".into(),
    ));
    let remote = remote::fetch()?;

    progress(Progress::Step("Lendo o modpack...".into()));
    let pack = packwiz::fetch_pack(&remote.pack_url)?;

    progress(Progress::Step(format!(
        "Preparando Minecraft {}...",
        pack.versions.minecraft
    )));
    let memory_mb = memory_override.unwrap_or(remote.memory_mb);
    let game_dir = match launcher.kind {
        LauncherKind::Prism => prism::prepare(&launcher.data_dir, &pack.versions, memory_mb)?,
        LauncherKind::Official | LauncherKind::SkLauncher => {
            official::prepare(&launcher.data_dir, &pack.versions, memory_mb)?
        }
        LauncherKind::SkLauncher4 => {
            sklauncher::prepare(&launcher.data_dir, &pack.versions, memory_mb)?
        }
    };

    packwiz::sync(&remote.pack_url, &pack, &game_dir, progress)?;

    progress(Progress::Step("Adicionando o servidor na lista...".into()));
    servers_dat::ensure(&game_dir, &remote.server_name, &remote.server_address)?;
    options::ensure_defaults(&game_dir)?;

    Ok(Prepared {
        remote,
        pack_version: pack.version,
        game_dir,
    })
}

#[derive(Debug, Clone)]
pub struct ModList {
    pub minecraft: String,
    pub fabric: Option<String>,
    pub pack_version: Option<String>,
    pub mods: Vec<ModEntry>,
}

pub fn fetch_mods(progress: &(dyn Fn(Progress) + Sync)) -> Result<ModList> {
    progress(Progress::Step("Buscando o modpack...".into()));
    let remote = remote::fetch()?;
    let pack = packwiz::fetch_pack(&remote.pack_url)?;
    let mods = packwiz::list_mods(&remote.pack_url, &pack, progress)?;
    Ok(ModList {
        minecraft: pack.versions.minecraft,
        fabric: pack.versions.fabric,
        pack_version: pack.version,
        mods,
    })
}

#[derive(Debug, Clone)]
pub struct ServerOverview {
    pub name: String,
    pub address: String,
    pub status: std::result::Result<ServerStatus, String>,
}

pub fn server_overview() -> ServerOverview {
    let (name, address) = match remote::fetch() {
        Ok(config) => (config.server_name, config.server_address),
        Err(_) => (
            remote::DEFAULT_SERVER_NAME.to_string(),
            remote::DEFAULT_SERVER_ADDRESS.to_string(),
        ),
    };
    let status = server::ping(&address).map_err(|error| format!("{error:#}"));
    ServerOverview {
        name,
        address,
        status,
    }
}
