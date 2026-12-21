use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};

use crate::Progress;
use crate::http;

const PARALLEL_DOWNLOADS: usize = 6;
const MANIFEST_DIR: &str = ".paulinsmp";
const MANIFEST_FILE: &str = "manifest.json";

#[derive(Debug, Clone, Deserialize)]
pub struct Pack {
    pub name: String,
    pub version: Option<String>,
    pub index: IndexRef,
    pub versions: Versions,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IndexRef {
    pub file: String,
    #[serde(rename = "hash-format")]
    pub hash_format: String,
    pub hash: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Versions {
    pub minecraft: String,
    pub fabric: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Index {
    #[serde(rename = "hash-format")]
    hash_format: String,
    #[serde(default)]
    files: Vec<IndexFile>,
}

#[derive(Debug, Deserialize)]
struct IndexFile {
    file: String,
    hash: String,
    #[serde(rename = "hash-format")]
    hash_format: Option<String>,
    #[serde(default)]
    metafile: bool,
    #[serde(default)]
    preserve: bool,
}

#[derive(Debug, Deserialize)]
struct MetaFile {
    name: String,
    filename: String,
    #[serde(default)]
    side: Option<String>,
    download: MetaDownload,
}

#[derive(Debug, Deserialize)]
struct MetaDownload {
    url: Option<String>,
    #[serde(rename = "hash-format")]
    hash_format: String,
    hash: String,
}

#[derive(Debug, Clone)]
struct PlannedFile {
    name: String,
    relative_path: String,
    url: String,
    hash_format: String,
    hash: String,
    preserve: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub files: BTreeSet<String>,
    #[serde(default)]
    pub extras: BTreeMap<String, String>,
}

impl Manifest {
    fn path(game_dir: &Path) -> PathBuf {
        game_dir.join(MANIFEST_DIR).join(MANIFEST_FILE)
    }

    pub fn load(game_dir: &Path) -> Self {
        fs::read_to_string(Self::path(game_dir))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, game_dir: &Path) -> Result<()> {
        let path = Self::path(game_dir);
        fs::create_dir_all(path.parent().unwrap_or(game_dir))?;
        fs::write(path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}

pub fn fetch_pack(pack_url: &str) -> Result<Pack> {
    let text = http::get_text(pack_url)?;
    toml::from_str(&text).context("pack.toml inválido")
}

fn base_url(pack_url: &str) -> &str {
    match pack_url.rfind('/') {
        Some(index) => &pack_url[..=index],
        None => pack_url,
    }
}

fn join_url(base: &str, relative: &str) -> String {
    format!("{base}{}", relative.trim_start_matches('/'))
}

pub fn hash_bytes(format: &str, bytes: &[u8]) -> Result<String> {
    Ok(match format {
        "sha1" => hex::encode(Sha1::digest(bytes)),
        "sha256" => hex::encode(Sha256::digest(bytes)),
        "sha512" => hex::encode(Sha512::digest(bytes)),
        other => bail!("formato de hash não suportado: {other}"),
    })
}

fn hash_file(format: &str, path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut buffer = Vec::new();
    file.read_to_end(&mut buffer)?;
    hash_bytes(format, &buffer)
}

fn verify(format: &str, expected: &str, bytes: &[u8], what: &str) -> Result<()> {
    let actual = hash_bytes(format, bytes)?;
    if !actual.eq_ignore_ascii_case(expected) {
        bail!("hash diferente em {what}: esperado {expected}, veio {actual}");
    }
    Ok(())
}

fn safe_relative(path: &str) -> Result<PathBuf> {
    let relative = PathBuf::from(path);
    let is_safe = relative
        .components()
        .all(|component| matches!(component, std::path::Component::Normal(_)));
    if !is_safe {
        bail!("caminho inválido no pack: {path}");
    }
    Ok(relative)
}

fn plan(pack_url: &str, pack: &Pack, progress: &(dyn Fn(Progress) + Sync)) -> Result<Vec<PlannedFile>> {
    let base = base_url(pack_url);
    let index_text = http::get_text(&join_url(base, &pack.index.file))?;
    verify(
        &pack.index.hash_format,
        &pack.index.hash,
        index_text.as_bytes(),
        "index.toml",
    )?;
    let index: Index = toml::from_str(&index_text).context("index.toml inválido")?;
    let index_dir = match pack.index.file.rfind('/') {
        Some(position) => &pack.index.file[..=position],
        None => "",
    };

    let total = index.files.len();
    let mut planned = Vec::new();
    for (position, entry) in index.files.iter().enumerate() {
        progress(Progress::Reading {
            done: position + 1,
            total,
        });
        let hash_format = entry.hash_format.as_deref().unwrap_or(&index.hash_format);
        let file_url = join_url(base, &format!("{index_dir}{}", entry.file));

        if entry.metafile {
            let text = http::get_text(&file_url)?;
            verify(hash_format, &entry.hash, text.as_bytes(), &entry.file)?;
            let meta: MetaFile =
                toml::from_str(&text).with_context(|| format!("{} inválido", entry.file))?;
            if meta.side.as_deref() == Some("server") {
                continue;
            }
            let url = meta
                .download
                .url
                .ok_or_else(|| anyhow!("{} não tem URL de download", meta.name))?;
            let folder = match entry.file.rfind('/') {
                Some(position) => &entry.file[..=position],
                None => "",
            };
            planned.push(PlannedFile {
                name: meta.name,
                relative_path: format!("{folder}{}", meta.filename),
                url,
                hash_format: meta.download.hash_format,
                hash: meta.download.hash,
                preserve: entry.preserve,
            });
        } else {
            planned.push(PlannedFile {
                name: entry.file.clone(),
                relative_path: entry.file.clone(),
                url: file_url,
                hash_format: hash_format.to_string(),
                hash: entry.hash.clone(),
                preserve: entry.preserve,
            });
        }
    }
    Ok(planned)
}

fn needs_download(file: &PlannedFile, destination: &Path) -> bool {
    if !destination.is_file() {
        return true;
    }
    if file.preserve {
        return false;
    }
    match hash_file(&file.hash_format, destination) {
        Ok(actual) => !actual.eq_ignore_ascii_case(&file.hash),
        Err(_) => true,
    }
}

fn download_one(file: &PlannedFile, destination: &Path) -> Result<()> {
    http::download_to(&file.url, destination)?;
    let actual = hash_file(&file.hash_format, destination)?;
    if !actual.eq_ignore_ascii_case(&file.hash) {
        let _ = fs::remove_file(destination);
        bail!("arquivo corrompido: {}", file.name);
    }
    Ok(())
}

pub fn sync(pack_url: &str, pack: &Pack, game_dir: &Path, progress: &(dyn Fn(Progress) + Sync)) -> Result<()> {
    let planned = plan(pack_url, pack, progress)?;
    fs::create_dir_all(game_dir)?;

    let mut pending = Vec::new();
    for file in &planned {
        let destination = game_dir.join(safe_relative(&file.relative_path)?);
        if needs_download(file, &destination) {
            pending.push((file.clone(), destination));
        }
    }

    let total = pending.len();
    let done = AtomicUsize::new(0);
    let queue = Mutex::new(pending.into_iter());
    let errors = Mutex::new(Vec::new());
    let progress_lock = Mutex::new(());

    std::thread::scope(|scope| {
        for _ in 0..PARALLEL_DOWNLOADS {
            scope.spawn(|| {
                loop {
                    let next = queue.lock().ok().and_then(|mut queue| queue.next());
                    let Some((file, destination)) = next else {
                        break;
                    };
                    if let Err(error) = download_one(&file, &destination) {
                        if let Ok(mut errors) = errors.lock() {
                            errors.push(format!("{}: {error:#}", file.name));
                        }
                        continue;
                    }
                    let finished = done.fetch_add(1, Ordering::SeqCst) + 1;
                    let _guard = progress_lock.lock();
                    progress(Progress::Downloading {
                        done: finished,
                        total,
                        name: file.name.clone(),
                    });
                }
            });
        }
    });

    let errors = errors.into_inner().unwrap_or_default();
    if !errors.is_empty() {
        bail!("{} arquivo(s) falharam: {}", errors.len(), errors.join("; "));
    }

    let mut manifest = Manifest::load(game_dir);
    let current: BTreeSet<String> = planned.iter().map(|file| file.relative_path.clone()).collect();
    for stale in manifest.files.difference(&current) {
        if let Ok(relative) = safe_relative(stale) {
            let _ = fs::remove_file(game_dir.join(relative));
        }
    }
    manifest.files = current;
    manifest.save(game_dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_url_keeps_trailing_slash() {
        assert_eq!(
            base_url("https://example.com/repo/pack/pack.toml"),
            "https://example.com/repo/pack/"
        );
    }

    #[test]
    fn rejects_path_traversal() {
        assert!(safe_relative("../evil.jar").is_err());
        assert!(safe_relative("/etc/passwd").is_err());
        assert!(safe_relative("mods/ok.jar").is_ok());
    }

    #[test]
    fn hashes_match_known_values() {
        assert_eq!(
            hash_bytes("sha1", b"abc").unwrap(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }

    #[test]
    fn parses_metafile() {
        let meta: MetaFile = toml::from_str(
            r#"
name = "AppleSkin"
filename = "appleskin.jar"
side = "both"

[download]
url = "https://cdn.modrinth.com/x/appleskin.jar"
hash-format = "sha512"
hash = "abc"
"#,
        )
        .unwrap();
        assert_eq!(meta.filename, "appleskin.jar");
        assert_eq!(meta.side.as_deref(), Some("both"));
    }
}
