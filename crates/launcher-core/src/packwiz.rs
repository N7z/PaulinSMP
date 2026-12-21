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
const PARALLEL_METADATA: usize = 16;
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
    #[serde(default)]
    update: Option<MetaUpdate>,
}

#[derive(Debug, Default, Deserialize)]
struct MetaUpdate {
    modrinth: Option<ModrinthUpdate>,
}

#[derive(Debug, Deserialize)]
struct ModrinthUpdate {
    #[serde(rename = "mod-id")]
    mod_id: String,
}

#[derive(Debug, Deserialize)]
struct MetaDownload {
    url: Option<String>,
    #[serde(rename = "hash-format")]
    hash_format: String,
    hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PlannedFile {
    name: String,
    relative_path: String,
    url: String,
    hash_format: String,
    hash: String,
    preserve: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PlanCache {
    index_hash: String,
    files: Vec<PlannedFile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct FileStamp {
    size: u64,
    modified: u128,
    hash: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub files: BTreeSet<String>,
    #[serde(default)]
    pub extras: BTreeMap<String, String>,
    #[serde(default)]
    plan: Option<PlanCache>,
    #[serde(default)]
    stamps: BTreeMap<String, FileStamp>,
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

pub fn forget_checks(game_dir: &Path) -> Result<()> {
    let mut manifest = Manifest::load(game_dir);
    manifest.plan = None;
    manifest.stamps.clear();
    manifest.save(game_dir)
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

fn parallel_map<T, R, F>(items: &[T], workers: usize, work: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(usize, &T) -> R + Sync,
{
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..workers.min(items.len().max(1)) {
            scope.spawn(|| {
                loop {
                    let position = next.fetch_add(1, Ordering::SeqCst);
                    let Some(item) = items.get(position) else {
                        break;
                    };
                    let result = work(position, item);
                    if let Ok(mut results) = results.lock() {
                        results[position] = Some(result);
                    }
                }
            });
        }
    });
    results
        .into_inner()
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .collect()
}

fn resolve_entry(
    base: &str,
    index_dir: &str,
    default_format: &str,
    entry: &IndexFile,
) -> Result<Option<PlannedFile>> {
    let hash_format = entry.hash_format.as_deref().unwrap_or(default_format);
    let file_url = join_url(base, &format!("{index_dir}{}", entry.file));

    if !entry.metafile {
        return Ok(Some(PlannedFile {
            name: entry.file.clone(),
            relative_path: entry.file.clone(),
            url: file_url,
            hash_format: hash_format.to_string(),
            hash: entry.hash.clone(),
            preserve: entry.preserve,
        }));
    }

    let text = http::get_text(&file_url)?;
    verify(hash_format, &entry.hash, text.as_bytes(), &entry.file)?;
    let meta: MetaFile =
        toml::from_str(&text).with_context(|| format!("{} inválido", entry.file))?;
    if meta.side.as_deref() == Some("server") {
        return Ok(None);
    }
    let url = meta
        .download
        .url
        .ok_or_else(|| anyhow!("{} não tem URL de download", meta.name))?;
    let folder = match entry.file.rfind('/') {
        Some(position) => &entry.file[..=position],
        None => "",
    };
    Ok(Some(PlannedFile {
        name: meta.name,
        relative_path: format!("{folder}{}", meta.filename),
        url,
        hash_format: meta.download.hash_format,
        hash: meta.download.hash,
        preserve: entry.preserve,
    }))
}

pub(crate) struct FetchedIndex {
    base: String,
    index_dir: String,
    index: Index,
}

fn fetch_index(pack_url: &str, pack: &Pack) -> Result<FetchedIndex> {
    let base = base_url(pack_url).to_string();
    let index_text = http::get_text(&join_url(&base, &pack.index.file))?;
    verify(
        &pack.index.hash_format,
        &pack.index.hash,
        index_text.as_bytes(),
        "index.toml",
    )?;
    let index: Index = toml::from_str(&index_text).context("index.toml inválido")?;
    let index_dir = match pack.index.file.rfind('/') {
        Some(position) => pack.index.file[..=position].to_string(),
        None => String::new(),
    };
    Ok(FetchedIndex {
        base,
        index_dir,
        index,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSide {
    Client,
    Server,
    Both,
}

#[derive(Debug, Clone)]
pub struct ModEntry {
    pub name: String,
    pub filename: String,
    pub side: ModSide,
    pub project_id: Option<String>,
    pub description: Option<String>,
    pub library: bool,
}

impl ModEntry {
    pub fn page_url(&self) -> Option<String> {
        self.project_id
            .as_ref()
            .map(|id| format!("https://modrinth.com/project/{id}"))
    }
}

pub fn list_mods(
    pack_url: &str,
    pack: &Pack,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<Vec<ModEntry>> {
    let fetched = fetch_index(pack_url, pack)?;
    let metafiles: Vec<&IndexFile> = fetched
        .index
        .files
        .iter()
        .filter(|entry| entry.metafile)
        .collect();

    let total = metafiles.len();
    let done = AtomicUsize::new(0);
    let progress_lock = Mutex::new(());
    let results = parallel_map(&metafiles, PARALLEL_METADATA, |_, entry| {
        let hash_format = entry
            .hash_format
            .as_deref()
            .unwrap_or(&fetched.index.hash_format);
        let url = join_url(
            &fetched.base,
            &format!("{}{}", fetched.index_dir, entry.file),
        );
        let result = http::get_text(&url).and_then(|text| {
            verify(hash_format, &entry.hash, text.as_bytes(), &entry.file)?;
            toml::from_str::<MetaFile>(&text).with_context(|| format!("{} inválido", entry.file))
        });
        let finished = done.fetch_add(1, Ordering::SeqCst) + 1;
        let _guard = progress_lock.lock();
        progress(Progress::Reading {
            done: finished,
            total,
        });
        result
    });

    let mut mods = Vec::with_capacity(results.len());
    for result in results {
        let meta = result?;
        mods.push(ModEntry {
            name: meta.name,
            filename: meta.filename,
            side: match meta.side.as_deref() {
                Some("client") => ModSide::Client,
                Some("server") => ModSide::Server,
                _ => ModSide::Both,
            },
            project_id: meta
                .update
                .and_then(|update| update.modrinth)
                .map(|modrinth| modrinth.mod_id),
            description: None,
            library: false,
        });
    }

    if let Ok(details) = modrinth_details(&mods) {
        for entry in &mut mods {
            if let Some(detail) = entry.project_id.as_ref().and_then(|id| details.get(id)) {
                entry.description = Some(detail.description.clone());
                entry.library = detail.categories.iter().any(|c| c == "library");
            }
        }
    }

    mods.sort_by_key(|entry| entry.name.to_lowercase());
    Ok(mods)
}

#[derive(Debug, Deserialize)]
struct ModrinthProject {
    id: String,
    description: String,
    #[serde(default)]
    categories: Vec<String>,
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

fn modrinth_details(mods: &[ModEntry]) -> Result<BTreeMap<String, ModrinthProject>> {
    let ids: Vec<&str> = mods
        .iter()
        .filter_map(|entry| entry.project_id.as_deref())
        .collect();
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let query = percent_encode(&serde_json::to_string(&ids)?);
    let text = http::get_text(&format!("https://api.modrinth.com/v2/projects?ids={query}"))?;
    let projects: Vec<ModrinthProject> = serde_json::from_str(&text)?;
    Ok(projects
        .into_iter()
        .map(|project| (project.id.clone(), project))
        .collect())
}

fn plan(
    pack_url: &str,
    pack: &Pack,
    cached: Option<&PlanCache>,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<Vec<PlannedFile>> {
    if let Some(cache) = cached.filter(|cache| cache.index_hash == pack.index.hash) {
        return Ok(cache.files.clone());
    }

    let FetchedIndex {
        base,
        index_dir,
        index,
    } = fetch_index(pack_url, pack)?;
    let base = base.as_str();
    let index_dir = index_dir.as_str();

    let total = index.files.len();
    let done = AtomicUsize::new(0);
    let progress_lock = Mutex::new(());
    let results = parallel_map(&index.files, PARALLEL_METADATA, |_, entry| {
        let result = resolve_entry(base, index_dir, &index.hash_format, entry);
        let finished = done.fetch_add(1, Ordering::SeqCst) + 1;
        let _guard = progress_lock.lock();
        progress(Progress::Reading {
            done: finished,
            total,
        });
        result
    });

    let mut planned = Vec::new();
    for result in results {
        if let Some(file) = result? {
            planned.push(file);
        }
    }
    Ok(planned)
}

fn stamp_of(destination: &Path) -> Option<(u64, u128)> {
    let metadata = fs::metadata(destination).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((metadata.len(), modified))
}

fn check_local(
    file: &PlannedFile,
    destination: &Path,
    known: Option<&FileStamp>,
) -> Option<FileStamp> {
    let (size, modified) = stamp_of(destination)?;
    if file.preserve {
        return Some(FileStamp {
            size,
            modified,
            hash: file.hash.clone(),
        });
    }
    if let Some(known) = known {
        if known.size == size
            && known.modified == modified
            && known.hash.eq_ignore_ascii_case(&file.hash)
        {
            return Some(known.clone());
        }
    }
    let actual = hash_file(&file.hash_format, destination).ok()?;
    actual.eq_ignore_ascii_case(&file.hash).then(|| FileStamp {
        size,
        modified,
        hash: file.hash.clone(),
    })
}

fn download_one(file: &PlannedFile, destination: &Path) -> Result<FileStamp> {
    http::download_to(&file.url, destination)?;
    let actual = hash_file(&file.hash_format, destination)?;
    if !actual.eq_ignore_ascii_case(&file.hash) {
        let _ = fs::remove_file(destination);
        bail!("arquivo corrompido: {}", file.name);
    }
    let (size, modified) =
        stamp_of(destination).ok_or_else(|| anyhow!("arquivo sumiu: {}", file.name))?;
    Ok(FileStamp {
        size,
        modified,
        hash: file.hash.clone(),
    })
}

pub fn sync(
    pack_url: &str,
    pack: &Pack,
    game_dir: &Path,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<()> {
    let mut manifest = Manifest::load(game_dir);
    let planned = plan(pack_url, pack, manifest.plan.as_ref(), progress)?;
    fs::create_dir_all(game_dir)?;

    let mut targets = Vec::with_capacity(planned.len());
    for file in &planned {
        targets.push((
            file.clone(),
            game_dir.join(safe_relative(&file.relative_path)?),
        ));
    }

    progress(Progress::Step("Conferindo os mods instalados...".into()));
    let checks = parallel_map(&targets, PARALLEL_METADATA, |_, (file, destination)| {
        check_local(file, destination, manifest.stamps.get(&file.relative_path))
    });

    let mut stamps = BTreeMap::new();
    let mut pending = Vec::new();
    for ((file, destination), check) in targets.into_iter().zip(checks) {
        match check {
            Some(stamp) => {
                stamps.insert(file.relative_path.clone(), stamp);
            }
            None => pending.push((file, destination)),
        }
    }

    let total = pending.len();
    let done = AtomicUsize::new(0);
    let progress_lock = Mutex::new(());
    let results = parallel_map(&pending, PARALLEL_DOWNLOADS, |_, (file, destination)| {
        let result = download_one(file, destination);
        if result.is_ok() {
            let finished = done.fetch_add(1, Ordering::SeqCst) + 1;
            let _guard = progress_lock.lock();
            progress(Progress::Downloading {
                done: finished,
                total,
                name: file.name.clone(),
            });
        }
        result
    });

    let mut errors = Vec::new();
    for ((file, _), result) in pending.iter().zip(results) {
        match result {
            Ok(stamp) => {
                stamps.insert(file.relative_path.clone(), stamp);
            }
            Err(error) => errors.push(format!("{}: {error:#}", file.name)),
        }
    }
    if !errors.is_empty() {
        bail!(
            "{} arquivo(s) falharam: {}",
            errors.len(),
            errors.join("; ")
        );
    }

    let current: BTreeSet<String> = planned
        .iter()
        .map(|file| file.relative_path.clone())
        .collect();
    for stale in manifest.files.difference(&current) {
        if let Ok(relative) = safe_relative(stale) {
            let _ = fs::remove_file(game_dir.join(relative));
        }
    }
    manifest.files = current;
    manifest.stamps = stamps;
    manifest.plan = Some(PlanCache {
        index_hash: pack.index.hash.clone(),
        files: planned,
    });
    manifest.save(game_dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_query() {
        assert_eq!(percent_encode(r#"["a b"]"#), "%5B%22a%20b%22%5D");
    }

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
