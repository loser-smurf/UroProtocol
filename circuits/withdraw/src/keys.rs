//! Key sets of the withdraw circuit: a proving key and its verification key, stored as
//!
//! - `withdraw_pk.bin`: the proving key, arkworks uncompressed serialization;
//! - `withdraw_vk.json`: `{"curve": "bls12_381", "vk": "<hex>"}`, the input of `export-ton-verifier`
//!   (the verification key, arkworks compressed serialization);
//! - `keys.sha256`: SHA-256 of both, in `sha256sum` format.
//!
//! Two sets exist (spec §1b): `keys/insecure-test/` (fixed seed, tests only) and
//! `keys/testnet-v2/` (the owner's solo setup with OS randomness). Both are public: only the
//! setup randomness is secret, and it never leaves [`production_setup`].

use std::fs;
use std::io::Write;
use std::path::Path;

use ark_bls12_381::Bls12_381;
use ark_groth16::{ProvingKey, VerifyingKey};
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use sha2::{Digest, Sha256};

pub const PK_FILE: &str = "withdraw_pk.bin";
pub const VK_FILE: &str = "withdraw_vk.json";
pub const SUMS_FILE: &str = "keys.sha256";

/// A problem with a key set. Never contains key material beyond public hashes.
#[derive(Debug)]
pub struct KeyError(pub String);

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for KeyError {}

fn err(msg: impl Into<String>) -> KeyError {
    KeyError(msg.into())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The proving key's file bytes.
pub fn pk_bytes(pk: &ProvingKey<Bls12_381>) -> Vec<u8> {
    let mut v = Vec::new();
    pk.serialize_uncompressed(&mut v).expect("serializing into a Vec cannot fail");
    v
}

/// The verification key's file text (what `export-ton-verifier` reads).
pub fn vk_json(vk: &VerifyingKey<Bls12_381>) -> String {
    let mut v = Vec::new();
    vk.serialize_compressed(&mut v).expect("serializing into a Vec cannot fail");
    let hex: String = v.iter().map(|b| format!("{b:02x}")).collect();
    let doc = serde_json::json!({ "curve": "bls12_381", "vk": hex });
    serde_json::to_string_pretty(&doc).expect("a JSON object serializes") + "\n"
}

/// `keys.sha256` for these file contents (`sha256sum -c` checks it).
pub fn sums(pk_file: &[u8], vk_file: &str) -> String {
    format!("{}  {PK_FILE}\n{}  {VK_FILE}\n", sha256_hex(pk_file), sha256_hex(vk_file.as_bytes()))
}

/// The SHA-256 a `keys.sha256` text gives for `file`.
pub fn sum_of(sums_text: &str, file: &str) -> Option<String> {
    sums_text.lines().find_map(|l| {
        let (hash, name) = l.split_once("  ")?;
        (name == file && hash.len() == 64).then(|| hash.to_string())
    })
}

/// Writes a key set into `dir`. With `overwrite = false` (the production set) it refuses if any
/// of the three files exists: keys are generated once and never replaced in place.
pub fn write_key_set(
    dir: &Path,
    pk: &ProvingKey<Bls12_381>,
    vk: &VerifyingKey<Bls12_381>,
    overwrite: bool,
) -> Result<String, KeyError> {
    if &pk.vk != vk {
        return Err(err("the verification key is not the proving key's"));
    }
    fs::create_dir_all(dir).map_err(|e| err(format!("{}: {e}", dir.display())))?;
    let pk_file = pk_bytes(pk);
    let vk_file = vk_json(vk);
    let sums_text = sums(&pk_file, &vk_file);
    for (name, bytes) in
        [(PK_FILE, pk_file.as_slice()), (VK_FILE, vk_file.as_bytes()), (SUMS_FILE, sums_text.as_bytes())]
    {
        let path = dir.join(name);
        let mut o = fs::OpenOptions::new();
        o.write(true);
        if overwrite {
            o.create(true).truncate(true);
        } else {
            o.create_new(true);
        }
        let mut f = o.open(&path).map_err(|e| err(format!("{}: {e}", path.display())))?;
        f.write_all(bytes).map_err(|e| err(format!("{}: {e}", path.display())))?;
    }
    Ok(sums_text)
}

/// Reads a key set and checks it: both files match `keys.sha256`, and the verification key is
/// exactly the one inside the proving key.
pub fn read_key_set(dir: &Path) -> Result<(ProvingKey<Bls12_381>, VerifyingKey<Bls12_381>), KeyError> {
    let read = |name: &str| fs::read(dir.join(name)).map_err(|e| err(format!("{}/{name}: {e}", dir.display())));
    let sums_text = String::from_utf8(read(SUMS_FILE)?).map_err(|_| err("keys.sha256 is not text"))?;
    let pk_file = read(PK_FILE)?;
    let vk_file = read(VK_FILE)?;
    for (name, bytes) in [(PK_FILE, &pk_file), (VK_FILE, &vk_file)] {
        let pinned = sum_of(&sums_text, name).ok_or_else(|| err(format!("keys.sha256 has no line for {name}")))?;
        if sha256_hex(bytes) != pinned {
            return Err(err(format!("{}/{name} does not match keys.sha256", dir.display())));
        }
    }
    let pk = ProvingKey::<Bls12_381>::deserialize_uncompressed(pk_file.as_slice())
        .map_err(|_| err("withdraw_pk.bin is not a proving key"))?;
    let vk = vk_from_json(std::str::from_utf8(&vk_file).map_err(|_| err("withdraw_vk.json is not text"))?)?;
    if pk.vk != vk {
        return Err(err("withdraw_vk.json is not the verification key inside withdraw_pk.bin"));
    }
    Ok((pk, vk))
}

/// Parses `withdraw_vk.json`.
pub fn vk_from_json(text: &str) -> Result<VerifyingKey<Bls12_381>, KeyError> {
    let doc: serde_json::Value = serde_json::from_str(text).map_err(|_| err("withdraw_vk.json is not JSON"))?;
    if doc["curve"] != "bls12_381" {
        return Err(err("withdraw_vk.json: not a BLS12-381 key"));
    }
    let hex = doc["vk"].as_str().ok_or_else(|| err("withdraw_vk.json: no vk"))?;
    if hex.len() % 2 != 0 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(err("withdraw_vk.json: vk is not hex"));
    }
    let bytes: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
    VerifyingKey::<Bls12_381>::deserialize_compressed(bytes.as_slice())
        .map_err(|_| err("withdraw_vk.json: not a verification key"))
}

/// The setup with fresh OS randomness for each sampled value (feature `production-setup`, used
/// only by the `gen-keys` binary). The setup's secret values (tau, alpha, beta, gamma, delta)
/// exist only inside arkworks' setup function and are dropped when it returns: they are never
/// returned, printed, logged or written. arkworks does not zeroize them on drop, so they may
/// linger in freed memory until the process exits (spec §1b).
#[cfg(feature = "production-setup")]
pub fn production_setup(
    depth: usize,
) -> Result<(ProvingKey<Bls12_381>, VerifyingKey<Bls12_381>), ark_relations::gr1cs::SynthesisError> {
    use ark_groth16::Groth16;
    use ark_snark::SNARK;
    Groth16::<Bls12_381>::circuit_specific_setup(crate::WithdrawCircuit::blank(depth), &mut OsRandom)
}

/// Randomness straight from the operating system: no seed and no state to save.
#[cfg(feature = "production-setup")]
pub struct OsRandom;

#[cfg(feature = "production-setup")]
impl ark_std::rand::RngCore for OsRandom {
    fn next_u32(&mut self) -> u32 {
        let mut b = [0u8; 4];
        self.fill_bytes(&mut b);
        u32::from_le_bytes(b)
    }
    fn next_u64(&mut self) -> u64 {
        let mut b = [0u8; 8];
        self.fill_bytes(&mut b);
        u64::from_le_bytes(b)
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        // Fail closed: without OS randomness there are no keys.
        getrandom::fill(dest).expect("the operating system's random source failed");
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), ark_std::rand::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

#[cfg(feature = "production-setup")]
impl ark_std::rand::CryptoRng for OsRandom {}
