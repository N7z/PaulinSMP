use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::http;

pub const DEFAULT_CONFIG_URL: &str =
    "https://raw.githubusercontent.com/N7z/PaulinSMP/main/launcher.json";
pub const DEFAULT_SERVER_NAME: &str = "PaulinSMP";
pub const DEFAULT_SERVER_ADDRESS: &str = "enx-cirion-98.enx.host:10005";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteConfig {
    pub pack_url: String,
    pub server_name: String,
    pub server_address: String,
    #[serde(default = "default_memory")]
    pub memory_mb: u32,
}

fn default_memory() -> u32 {
    4096
}

pub fn config_url() -> String {
    std::env::var("PAULINSMP_CONFIG_URL").unwrap_or_else(|_| DEFAULT_CONFIG_URL.to_string())
}

pub fn fetch() -> Result<RemoteConfig> {
    let url = config_url();
    let text = http::get_text(&url)?;
    serde_json::from_str(&text).with_context(|| format!("launcher.json inválido em {url}"))
}
