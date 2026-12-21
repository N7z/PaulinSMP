use std::fs;
use std::io;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result};
use ureq::Agent;

const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:144.0) Gecko/20100101 Firefox/144.0";

fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        Agent::config_builder()
            .user_agent(USER_AGENT)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_body(Some(Duration::from_secs(120)))
            .build()
            .into()
    })
}

pub fn get_text(url: &str) -> Result<String> {
    agent()
        .get(url)
        .call()
        .with_context(|| format!("falha ao acessar {url}"))?
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_string()
        .with_context(|| format!("falha ao ler {url}"))
}

pub fn download_to(url: &str, destination: &Path) -> Result<()> {
    if let Some(dir) = destination.parent() {
        fs::create_dir_all(dir)?;
    }
    let partial = destination.with_extension("part");
    let response = agent()
        .get(url)
        .call()
        .with_context(|| format!("falha ao baixar {url}"))?;
    let mut reader = response.into_body().into_reader();
    let mut file = fs::File::create(&partial)?;
    io::copy(&mut reader, &mut file).with_context(|| format!("download interrompido: {url}"))?;
    drop(file);
    fs::rename(&partial, destination)?;
    Ok(())
}
