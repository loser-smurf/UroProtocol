//! Writes the shared test vectors (JSON + binary companions)
//! and the Tolk constants file.
//! Usage: `cargo run -p common --bin gen-vectors -- <out_dir> <tolk_constants_file>`
//! The committed files live in `crates/common/vectors/`; a test checks they are current.

use std::{fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let usage = "usage: gen-vectors <out_dir> <tolk_constants_file>";
    let out: PathBuf = std::env::args().nth(1).ok_or(usage)?.into();
    let tolk: PathBuf = std::env::args().nth(2).ok_or(usage)?.into();
    fs::create_dir_all(&out)?;
    for (name, bytes) in common::vectors::all_files() {
        fs::write(out.join(&name), bytes)?;
        println!("wrote {}", out.join(&name).display());
    }
    fs::write(&tolk, common::vectors::tolk_constants())?;
    println!("wrote {}", tolk.display());
    Ok(())
}
