//! JavaScript API (`wasm-pack`). Field elements are `0x` + 64 lowercase hex, amounts are
//! decimal nanoton strings, addresses raw or user-friendly. Results are JSON strings.
//!
//! ```js
//! import init, { generateNote, buildTree, ProvingKey, prove } from "./pkg/prover.js";
//! await init();
//! const key = new ProvingKey(new Uint8Array(await (await fetch("withdraw_pk.bin")).arrayBuffer()));
//! const { body, root, nullifierHash, leaf } = JSON.parse(prove(key, note, commitments, recipient, relayer, "0"));
//! ```

#![allow(non_snake_case)]

use ark_bls12_381::Fr;
use common::field::{from_hex, to_hex};
use common::ton_address::base64_encode;
use wasm_bindgen::prelude::*;

fn err(e: crate::ProverError) -> JsError {
    JsError::new(&e.0)
}

fn amount(s: &str, what: &str) -> Result<u128, JsError> {
    let canonical = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'));
    if !canonical {
        return Err(JsError::new(&format!("{what} must be a decimal nanoton amount")));
    }
    s.parse().map_err(|_| JsError::new(&format!("{what} is too large")))
}

fn leaves(commitments: Vec<String>) -> Result<Vec<Fr>, JsError> {
    commitments
        .iter()
        .enumerate()
        .map(|(i, c)| {
            from_hex(c).map_err(|_| JsError::new(&format!("commitment {i} is not a canonical field element")))
        })
        .collect()
}

/// A fresh testnet note string for `pool` and `denomination` (nanoton). Keep it secret.
#[wasm_bindgen]
pub fn generateNote(pool: &str, denomination: &str) -> Result<String, JsError> {
    let note = crate::generate_note(pool, amount(denomination, "denomination")?).map_err(err)?;
    Ok(note.as_str().to_owned())
}

/// Root of the tree of `commitments` (all completed leaves, in order).
#[wasm_bindgen]
pub fn buildTree(commitments: Vec<String>) -> Result<String, JsError> {
    Ok(to_hex(&crate::build_tree(&leaves(commitments)?).map_err(err)?.root()))
}

/// The pinned SHA-256 of the proving key.
#[wasm_bindgen]
pub fn provingKeySha256() -> String {
    crate::PROVING_KEY_SHA256.trim().to_owned()
}

/// A proving key, accepted only if its SHA-256 equals the pinned hash.
#[wasm_bindgen]
pub struct ProvingKey(crate::LoadedKey);

#[wasm_bindgen]
impl ProvingKey {
    /// Checks the hash, then loads the key.
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: &[u8]) -> Result<ProvingKey, JsError> {
        crate::load_proving_key(bytes).map(ProvingKey).map_err(err)
    }
}

/// Proves a withdrawal. Returns JSON `{ body, root, nullifierHash, leaf }` with `body` the
/// `Withdraw` message body as a base64 BOC.
#[wasm_bindgen]
pub fn prove(
    key: &ProvingKey,
    note: &str,
    commitments: Vec<String>,
    recipient: &str,
    relayer: &str,
    fee: &str,
) -> Result<String, JsError> {
    let out =
        crate::prove(&key.0, note, &leaves(commitments)?, recipient, relayer, amount(fee, "fee")?).map_err(err)?;
    Ok(format!(
        r#"{{"body":"{}","root":"{}","nullifierHash":"{}","leaf":{}}}"#,
        base64_encode(&out.body_boc, false),
        to_hex(&out.root),
        to_hex(&out.nullifier_hash),
        out.leaf
    ))
}
