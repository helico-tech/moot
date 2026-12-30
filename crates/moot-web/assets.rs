//! The public names of one UI build, shared by both host builds.
use std::io;
use std::path::{Path, PathBuf, StripPrefixError};

pub fn content_type(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        Some("webmanifest") => "application/manifest+json",
        _ => "application/octet-stream",
    }
}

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
