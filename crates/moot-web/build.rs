//! Puts the files of `ui/dist` into the crate, as `npm run build` left them. Without that folder the list is empty.
#![allow(clippy::unwrap_used)] // a build that cannot read or write its files has to stop

use std::path::{Path, PathBuf};
use std::{env, fs};

fn walk(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() { walk(&path, files) } else { files.push(path) }
    }
}

fn content_type(file: &Path) -> &'static str {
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

#[allow(clippy::disallowed_macros)] // So a build script speaks to Cargo.
fn main() {
    let dist = Path::new(&env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("ui/dist");
    // Cargo takes a folder that is missing for a change, and would build again every time.
    fs::create_dir_all(&dist).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", dist.display());

    let mut files = Vec::new();
    if env::var_os("CARGO_FEATURE_NO_UI").is_none() {
        walk(&dist, &mut files);
    }
    files.sort();
    let mut list = String::from("&[\n");
    for file in files.iter().filter(|file| file.extension().is_none_or(|e| e != "gz")) {
        // `npm run build` writes app.js.gz next to app.js. Only the small one goes in.
        let packed = PathBuf::from(format!("{}.gz", file.display()));
        let gzip = files.contains(&packed);
        let path = format!("/{}", file.strip_prefix(&dist).unwrap().display());
        let (kind, from) = (content_type(file), if gzip { &packed } else { file });
        list +=
            &format!("Asset {{ path: {path:?}, kind: {kind:?}, gzip: {gzip}, bytes: include_bytes!({from:?}) }},\n");
    }
    list += "]\n";
    fs::write(Path::new(&env::var_os("OUT_DIR").unwrap()).join("assets.rs"), list).unwrap();
}
