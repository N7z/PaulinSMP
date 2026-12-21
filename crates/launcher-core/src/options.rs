use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

use anyhow::Result;

const DEFAULT_OPTIONS: &str = "lang:pt_br\n";

pub fn ensure_defaults(game_dir: &Path) -> Result<()> {
    let path = game_dir.join("options.txt");
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut file) => {
            file.write_all(DEFAULT_OPTIONS.as_bytes())?;
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_portuguese_only_the_first_time() {
        let dir = tempfile::tempdir().unwrap();
        ensure_defaults(dir.path()).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("options.txt")).unwrap(),
            "lang:pt_br\n"
        );

        fs::write(dir.path().join("options.txt"), "lang:en_us\nfov:0.5\n").unwrap();
        ensure_defaults(dir.path()).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("options.txt")).unwrap(),
            "lang:en_us\nfov:0.5\n"
        );
    }
}
