//! The public names of one UI build, shared by both host builds.
use std::io;
use std::path::{Path, PathBuf, StripPrefixError};

pub fn walk(folder: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() { walk(&path, files)? } else { files.push(path) }
    }
    Ok(())
}

/// The `.gz` beside a file is its encoding, never a second public path.
pub fn paths<'a>(dist: &Path, files: &'a [PathBuf]) -> Result<Vec<(String, &'a Path)>, StripPrefixError> {
    files
        .iter()
        .filter(|file| file.extension().is_none_or(|e| e != "gz"))
        .map(|file| {
            let path = format!("/{}", file.strip_prefix(dist)?.display());
            Ok((path, file.as_path()))
        })
        .collect()
}
