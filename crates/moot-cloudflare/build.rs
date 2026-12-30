//! Build the UI before packaging Wasm. Only its catalogue goes into the Worker, never its bytes.

use std::path::Path;
use std::{env, fs};

#[path = "../moot-web/assets.rs"]
mod assets;

#[allow(clippy::disallowed_macros)] // Cargo build instructions.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../moot-web/assets.rs");
    if env::var("TARGET")? != "wasm32-unknown-unknown" {
        return Ok(());
    }
    let dist = Path::new("../moot-web/ui/dist");
    println!("cargo:rerun-if-changed={}", dist.display());
    let mut files = Vec::new();
    if dist.try_exists()? {
        assets::walk(dist, &mut files)?;
    }
    files.sort();
    let (names, kinds): (Vec<_>, Vec<_>) =
        assets::paths(dist, &files)?.into_iter().map(|(path, file)| (path, assets::content_type(file))).unzip();
    let out = env::var_os("OUT_DIR").ok_or("Missing OUT_DIR")?;
    fs::write(Path::new(&out).join("assets.rs"), format!("(&{names:?}, &{kinds:?})"))?;
    Ok(())
}
