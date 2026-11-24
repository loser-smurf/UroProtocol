//! `gen-keys --production-testnet | --production-mainnet`: the owner's one-time **solo** trusted
//! setup for the testnet v2 or the mainnet v1 pools (spec §1b). NOT an MPC ceremony: users trust
//! the owner not to have kept the setup randomness (open question 68).
//!
//!   cargo run --release -p withdraw --features production-setup --bin gen-keys -- --production-testnet
//!   cargo run --release -p withdraw --features production-setup --bin gen-keys -- --production-mainnet
//!
//! - Randomness: the operating system's (`getrandom`), fetched for every sampled value; no seed,
//!   no saved state. The setup's secret values never leave arkworks' setup function.
//! - Output: `keys/testnet-v2/` or `keys/mainnet-v1/` (`withdraw_pk.bin, withdraw_vk.json, keys.sha256`). These are public
//!   and are committed. Refuses if any of them exists.
//! - Refuses in CI (`CI` set), without a terminal, and without the typed confirmation.
//! - Before writing, proves a FAKE note with the new key and checks that the new verification key
//!   accepts it and the INSECURE test key does not.

use std::io::{BufRead, IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;

use common::ext_data::ExtData;
use common::merkle::MerkleTree;
use common::note::{Network, TonAddress};
use common::vectors::fake_note;
use withdraw::keys::{self, OsRandom};
use withdraw::{PrivateInputs, PublicInputs, prove, verify};

/// Tree depth of the pools (spec §29).
const DEPTH: usize = 20;
/// (flag, key set folder, what is typed to confirm, description)
const MODES: [(&str, &str, &str, &str); 2] = [
    ("--production-testnet", "testnet-v2", "generate testnet-v2 keys", "the TESTNET v2 pools"),
    ("--production-mainnet", "mainnet-v1", "generate mainnet-v1 keys", "the MAINNET v1 pools (real funds)"),
];

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gen-keys: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: gen-keys --production-testnet | --production-mainnet  (the owner's one-time setup)";
    let [flag] = args.as_slice() else { return Err(usage.into()) };
    let (_, set, confirm, what) = MODES.iter().find(|m| m.0 == flag).copied().ok_or(usage)?;
    if std::env::var_os("CI").is_some_and(|v| !v.is_empty()) {
        return Err("refusing to run in CI: production keys are generated once, by the owner, locally".into());
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../keys").join(set);
    for f in [keys::PK_FILE, keys::VK_FILE, keys::SUMS_FILE] {
        if dir.join(f).exists() {
            return Err(format!(
                "{} already exists: keys are generated once and never replaced",
                dir.join(f).display()
            ));
        }
    }
    if !std::io::stdin().is_terminal() {
        return Err("needs a terminal to confirm".into());
    }
    println!("Solo trusted setup for {what} (not an MPC ceremony).");
    println!("Output: {}", dir.display());
    print!("Type \"{confirm}\" to continue: ");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).map_err(|e| e.to_string())?;
    if line.trim() != confirm {
        return Err("not confirmed; nothing generated".into());
    }

    println!("setup (depth {DEPTH}, OS randomness) ...");
    let (pk, vk) = keys::production_setup(DEPTH).map_err(|e| format!("setup failed: {e}"))?;
    self_check(&pk, &vk)?;
    let sums = keys::write_key_set(&dir, &pk, &vk, false).map_err(|e| e.0)?;
    // Read back exactly as every consumer will.
    keys::read_key_set(&dir).map_err(|e| format!("written keys do not read back: {}", e.0))?;
    println!("\nwrote {}:\n{sums}", dir.display());
    println!("Next: commit keys/{set}/ (docs/testnet-launch.md, \"Production keys\").");
    println!("Keep a copy of withdraw_pk.bin outside the repository as a backup.");
    Ok(())
}

/// A FAKE note proved with the new key verifies with the new key and not with the INSECURE one.
fn self_check(
    pk: &ark_groth16::ProvingKey<ark_bls12_381::Bls12_381>,
    vk: &ark_groth16::VerifyingKey<ark_bls12_381::Bls12_381>,
) -> Result<(), String> {
    let note = fake_note(1);
    let tree = MerkleTree::from_leaves(DEPTH, &[note.commitment()]).map_err(|e| format!("{e:?}"))?;
    let path = tree.path(0).map_err(|e| format!("{e:?}"))?;
    let other = TonAddress { workchain: 0, hash: [0x22; 32] };
    let ext = ExtData::new(Network::Testnet, TonAddress { workchain: 0, hash: [0x11; 32] }, other, other, 0)
        .map_err(|e| format!("{e:?}"))?;
    let public = PublicInputs { root: tree.root(), nullifier_hash: note.nullifier_hash(), ext_data_hash: ext.hash() };
    let private = PrivateInputs { nullifier: note.nullifier(), secret: note.secret(), path };
    let proof =
        prove(pk, DEPTH, public, private, &mut OsRandom).map_err(|e| format!("self-check proof failed: {e}"))?;
    if !verify(vk, &public, &proof).map_err(|e| format!("{e}"))? {
        return Err("self-check: the new key does not accept its own proof".into());
    }
    // The committed INSECURE test set, checked against its keys.sha256.
    let test_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../keys/insecure-test");
    let (_, test_vk) = keys::read_key_set(&test_dir).map_err(|e| format!("test keys: {}", e.0))?;
    if verify(&test_vk, &public, &proof).unwrap_or(false) {
        return Err("self-check: the INSECURE test key accepts a proof of the new key".into());
    }
    println!("self-check: the new key proves and verifies; the INSECURE test key rejects its proof");
    Ok(())
}
