//! Writes the shared test vectors (JSON + binary companions).
//! Usage: `cargo run -p common --bin gen-vectors -- <out_dir>`
//! The committed files live in `crates/common/vectors/`; a test checks they are current.

use std::{fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out: PathBuf = std::env::args().nth(1).ok_or("usage: gen-vectors <out_dir>")?.into();
    fs::create_dir_all(&out)?;
    for (name, bytes) in common::vectors::all_files() {
        fs::write(out.join(&name), bytes)?;
        println!("wrote {}", out.join(&name).display());
    }
    Ok(())
}
