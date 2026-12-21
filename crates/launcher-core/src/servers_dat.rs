use std::fs;
use std::path::Path;

use anyhow::Result;

use crate::packwiz::{Manifest, hash_bytes};

const TAG_END: u8 = 0;
const TAG_BYTE: u8 = 1;
const TAG_STRING: u8 = 8;
const TAG_LIST: u8 = 9;
const TAG_COMPOUND: u8 = 10;
const MANIFEST_KEY: &str = "servers.dat";

fn write_name(out: &mut Vec<u8>, name: &str) {
    out.extend_from_slice(&(name.len() as u16).to_be_bytes());
    out.extend_from_slice(name.as_bytes());
}

fn write_string(out: &mut Vec<u8>, name: &str, value: &str) {
    out.push(TAG_STRING);
    write_name(out, name);
    write_name(out, value);
}

pub fn encode(name: &str, address: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(TAG_COMPOUND);
    write_name(&mut out, "");
    out.push(TAG_LIST);
    write_name(&mut out, "servers");
    out.push(TAG_COMPOUND);
    out.extend_from_slice(&1i32.to_be_bytes());
    write_string(&mut out, "name", name);
    write_string(&mut out, "ip", address);
    out.push(TAG_BYTE);
    write_name(&mut out, "acceptTextures");
    out.push(1);
    out.push(TAG_END);
    out.push(TAG_END);
    out
}

pub fn ensure(game_dir: &Path, name: &str, address: &str) -> Result<()> {
    let path = game_dir.join("servers.dat");
    let mut manifest = Manifest::load(game_dir);
    let previous = manifest.extras.get(MANIFEST_KEY).cloned();

    let untouched_by_user = match fs::read(&path) {
        Ok(bytes) => previous.as_deref() == Some(hash_bytes("sha1", &bytes)?.as_str()),
        Err(_) => true,
    };
    if !untouched_by_user {
        return Ok(());
    }

    let bytes = encode(name, address);
    fs::create_dir_all(game_dir)?;
    fs::write(&path, &bytes)?;
    manifest
        .extras
        .insert(MANIFEST_KEY.to_string(), hash_bytes("sha1", &bytes)?);
    manifest.save(game_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_respects_user_changes() {
        let dir = tempfile::tempdir().unwrap();
        ensure(dir.path(), "PaulinSMP", "localhost").unwrap();
        let first = fs::read(dir.path().join("servers.dat")).unwrap();
        assert_eq!(first, encode("PaulinSMP", "localhost"));

        ensure(dir.path(), "PaulinSMP", "novo.ip").unwrap();
        assert_eq!(
            fs::read(dir.path().join("servers.dat")).unwrap(),
            encode("PaulinSMP", "novo.ip")
        );

        fs::write(dir.path().join("servers.dat"), b"editado").unwrap();
        ensure(dir.path(), "PaulinSMP", "outro.ip").unwrap();
        assert_eq!(
            fs::read(dir.path().join("servers.dat")).unwrap(),
            b"editado"
        );
    }
}
