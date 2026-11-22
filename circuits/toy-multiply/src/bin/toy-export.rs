//! Writes the INSECURE toy artifacts used by the sandbox test:
//! - `vk.json`    — input for `export-ton-verifier`
//! - `proof.json` — a real proof for a = 3, b = 11, c = 33
//! - `proof.bin`  — the same proof in the binary layout read by Tolk tests
//!
//! Usage: `cargo run -p toy-multiply --bin toy-export -- <out_dir>`

use std::{fs, path::PathBuf};

use ark_bls12_381::Fr;
use toy_multiply::{insecure_setup, proof_bin, proof_json, prove, verify, vk_json};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out: PathBuf = std::env::args().nth(1).ok_or("usage: toy-export <out_dir>")?.into();
    fs::create_dir_all(&out)?;

    let (pk, vk) = insecure_setup()?;
    let (proof, c) = prove(&pk, Fr::from(3u64), Fr::from(11u64), 1)?;
    if !verify(&vk, &[c], &proof)? {
        return Err("generated proof does not verify natively".into());
    }

    fs::write(out.join("vk.json"), serde_json::to_string_pretty(&vk_json(&vk)?)? + "\n")?;
    fs::write(out.join("proof.json"), serde_json::to_string_pretty(&proof_json(&proof, &[c])?)? + "\n")?;
    fs::write(out.join("proof.bin"), proof_bin(&proof, &[c])?)?;
    println!("wrote {}/{{vk.json,proof.json,proof.bin}}", out.display());
    Ok(())
}
