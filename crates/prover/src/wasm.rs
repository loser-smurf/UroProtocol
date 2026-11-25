//! JavaScript API (`wasm-pack`). Field elements are `0x` + 64 lowercase hex, amounts are
//! decimal nanoton strings, addresses raw or user-friendly. Results are JSON strings.
//!
//! ```js
//! import init, { generateNote, buildTree, ProvingKey, prove } from "./pkg/prover.js";
//! await init();
//! const key = new ProvingKey("testnet", new Uint8Array(await (await fetch("withdraw_pk.bin")).arrayBuffer()));
//! const { body, root, nullifierHash, leaf } = JSON.parse(prove(key, note, commitments, recipient, relayer, "0"));
//! ```

#![allow(non_snake_case)]

use ark_bls12_381::Fr;
use common::field::{from_be_bytes, from_hex, to_hex};
use common::messages::deposit_body;
use common::note::{Network, NoteEnvelope, TonAddress};
use common::ton_address::{base64_encode, parse_address, to_friendly, to_raw};
use common::ton_cell::serialize_boc;
use poolsync::check::{Checked, check};
use poolsync::client::{NoteView, history_from_transactions, note_view, withdraw_warnings};
use poolsync::history::History;
use poolsync::pool::{DENOMINATIONS, canonical_address, is_testnet, relayer_fee, transfer_link};
use poolsync::snapshot;
use serde_json::{Value, json};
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

/// `"mainnet"` or `"testnet"`, exactly.
fn net(s: &str) -> Result<Network, JsError> {
    Network::parse(s).map_err(|_| JsError::new("network must be \"mainnet\" or \"testnet\""))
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

/// A fresh note string of `network` for `pool` and `denomination` (nanoton). Keep it secret.
#[wasm_bindgen]
pub fn generateNote(network: &str, pool: &str, denomination: &str) -> Result<String, JsError> {
    let note = crate::generate_note(net(network)?, pool, amount(denomination, "denomination")?).map_err(err)?;
    Ok(note.as_str().to_owned())
}

/// Root of the tree of `commitments` (all completed leaves, in order).
#[wasm_bindgen]
pub fn buildTree(commitments: Vec<String>) -> Result<String, JsError> {
    Ok(to_hex(&crate::build_tree(&leaves(commitments)?).map_err(err)?.root()))
}

/// The pinned SHA-256 of `network`'s proving key.
#[wasm_bindgen]
pub fn provingKeySha256(network: &str) -> Result<String, JsError> {
    Ok(crate::proving_key_sha256(net(network)?).to_owned())
}

/// A proving key, accepted only if its SHA-256 equals the pinned hash.
#[wasm_bindgen]
pub struct ProvingKey(crate::LoadedKey);

#[wasm_bindgen]
impl ProvingKey {
    /// Checks the hash against `network`'s pinned one, then loads the key. Its proofs are for
    /// notes and pools of that network only.
    #[wasm_bindgen(constructor)]
    pub fn new(network: &str, bytes: &[u8]) -> Result<ProvingKey, JsError> {
        crate::load_proving_key(net(network)?, bytes).map(ProvingKey).map_err(err)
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

// ------------------------------------------------------------ web client (step 12)

fn serr(e: poolsync::Error) -> JsError {
    JsError::new(&e.0)
}

fn addr(s: &str, what: &str) -> Result<TonAddress, JsError> {
    parse_address(s).map(|p| p.address).map_err(|e| JsError::new(&format!("{what}: {e}")))
}

/// A note of either network, after its checksum. The network is checked where it matters: the
/// pool must be a canonical pool of the selected network, and the proving key refuses a note
/// of another network.
fn any_note(note: &str) -> Result<NoteEnvelope, JsError> {
    NoteEnvelope::parse(note).map_err(|e| JsError::new(&format!("note: {e}")))
}

fn root_arg(hex: &str) -> Result<Fr, JsError> {
    // getRoot as toncenter prints it: 0x + up to 64 hex digits.
    let digits = hex.strip_prefix("0x").ok_or_else(|| JsError::new("root must be 0x-hex"))?;
    if digits.is_empty() || digits.len() > 64 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(JsError::new("root must be 0x-hex"));
    }
    let padded = format!("{digits:0>64}");
    let mut bytes = [0u8; 32];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(&padded[2 * i..2 * i + 2], 16).map_err(|_| JsError::new("root must be 0x-hex"))?;
    }
    from_be_bytes(&bytes).map_err(|_| JsError::new("getRoot returned a value >= r"))
}

/// Checks a history against the pool's getters. A list behind the pool is an error here (the
/// web client fetches again): its root may not be used for a proof (IX2).
fn checked(history: &History, next_index: &str, root_hex: &str) -> Result<Checked, JsError> {
    let next: usize = next_index.parse().map_err(|_| JsError::new("nextIndex must be a decimal number"))?;
    let mut behind = |_: &Fr| Err(poolsync::Error::new("the deposit list is behind the pool; fetch it again"));
    check(history, next, root_arg(root_hex)?, &mut behind).map_err(serr)
}

fn history_arg(snapshot_json: &str, pool: &TonAddress) -> Result<History, JsError> {
    snapshot::from_json(snapshot_json, pool).map_err(serr)
}

/// `{ raw, friendly }` of `network`'s canonical pool of this denomination (bounceable, in that
/// network's form). Only the denominations in `DENOMINATIONS` have a pool (spec §30).
#[wasm_bindgen]
pub fn canonicalPool(network: &str, denomination: &str) -> Result<String, JsError> {
    let network = net(network)?;
    let d = amount(denomination, "denomination")?;
    if !DENOMINATIONS.contains(&d) {
        return Err(JsError::new("no canonical pool for this denomination"));
    }
    let a = canonical_address(network, d);
    Ok(json!({
        "raw": to_raw(&a),
        "friendly": to_friendly(&a, true, is_testnet(network)),
    })
    .to_string())
}

/// The relayer fee of the pool of `denomination` at its current `getWithdrawMinValue`
/// (`withdrawMin`, nanoton): the minimum + 15 % rounded up to 0.01 TON, the same for every pool
/// (spec §30). An error for a minimum of 0 or above 0.2 TON (RL12).
#[wasm_bindgen]
pub fn relayerFee(denomination: &str, withdrawMin: &str) -> Result<String, JsError> {
    let d = amount(denomination, "denomination")?;
    let min = amount(withdrawMin, "withdraw minimum")?;
    relayer_fee(d, min)
        .map(|f| f.to_string())
        .ok_or_else(|| JsError::new("the pool's withdraw minimum is outside the expected range"))
}

/// `{ raw, bounceable, nonBounceable }` (in `network`'s form) of a raw or user-friendly address.
#[wasm_bindgen]
pub fn addressInfo(network: &str, address: &str) -> Result<String, JsError> {
    let testnet = is_testnet(net(network)?);
    let a = addr(address, "address")?;
    Ok(json!({
        "raw": to_raw(&a),
        "bounceable": to_friendly(&a, true, testnet),
        "nonBounceable": to_friendly(&a, false, testnet),
    })
    .to_string())
}

/// The pool's lists (snapshot JSON) from its full history: a JSON array of toncenter
/// `ext.transaction` objects, each listed once.
#[wasm_bindgen]
pub fn historyFromTransactions(transactionsJson: &str, pool: &str) -> Result<String, JsError> {
    let pool = addr(pool, "pool")?;
    let h = history_from_transactions(transactionsJson, &pool).map_err(serr)?;
    Ok(snapshot::to_json(&pool, &h))
}

/// This pool's lists from the indexer's bundle of every pool (spec §25), parsed strictly as a
/// whole and written back canonically as this pool's lists.
#[wasm_bindgen]
pub fn historyFromSnapshot(snapshotJson: &str, pool: &str) -> Result<String, JsError> {
    let pool = addr(pool, "pool")?;
    let h = snapshot::from_bundle_json(snapshotJson, &pool).map_err(serr)?;
    Ok(snapshot::to_json(&pool, &h))
}

/// `{ completed, deposits, current, root }` of a history checked against `getNextIndex` and
/// `getRoot`. `complete` is true when every listed deposit is confirmed by the root (IX13).
#[wasm_bindgen]
pub fn checkHistory(snapshotJson: &str, pool: &str, nextIndex: &str, rootHex: &str) -> Result<String, JsError> {
    let pool = addr(pool, "pool")?;
    let h = history_arg(snapshotJson, &pool)?;
    let c = checked(&h, nextIndex, rootHex)?;
    Ok(json!({
        "completed": c.completed,
        "deposits": h.deposits.len(),
        "withdrawn": h.spent.len(),
        "current": c.current,
        "complete": c.completed == h.deposits.len(),
        "root": to_hex(&c.root),
    })
    .to_string())
}

fn view_json(v: &NoteView) -> Value {
    json!({
        "deposited": v.leaf.is_some(),
        "leaf": v.leaf,
        "copies": v.copies,
        "pending": v.pending,
        "depositUtime": v.deposit_utime,
        "depositor": v.depositor.as_ref().map(to_raw),
        "spent": v.spent,
        "anonymitySet": v.anonymity_set,
        "withdrawn": v.withdrawn,
    })
}

/// `{ network, pool, denomination }` of a note, after its checksum. Nothing secret.
#[wasm_bindgen]
pub fn noteInfo(note: &str) -> Result<String, JsError> {
    let env = any_note(note)?;
    Ok(json!({
        "network": env.network.as_str(),
        "pool": to_raw(&env.pool),
        "denomination": env.denomination.to_string(),
    })
    .to_string())
}

/// The message for a note whose pool is a deprecated one (spec §1b), or `""` if it is not.
#[wasm_bindgen]
pub fn deprecatedPoolNotice(network: &str, pool: &str) -> Result<String, JsError> {
    let network = net(network)?;
    let pool = addr(pool, "pool")?;
    Ok(poolsync::pool::deprecated_pool(network, &pool).map(poolsync::pool::deprecated_message).unwrap_or_default())
}

/// Where a note stands in a checked history (12.5): deposited, pending, spent, anonymity set.
#[wasm_bindgen]
pub fn noteStatus(
    note: &str,
    snapshotJson: &str,
    pool: &str,
    nextIndex: &str,
    rootHex: &str,
) -> Result<String, JsError> {
    let pool = addr(pool, "pool")?;
    let env = any_note(note)?;
    let h = history_arg(snapshotJson, &pool)?;
    let c = checked(&h, nextIndex, rootHex)?;
    Ok(view_json(&note_view(&env, &pool, &h, &c).map_err(serr)?).to_string())
}

/// Warnings before withdrawing to `recipient` (12.6): `[{ code, text }]`.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)] // flat arguments are the simplest JS API
pub fn withdrawWarnings(
    note: &str,
    snapshotJson: &str,
    pool: &str,
    nextIndex: &str,
    rootHex: &str,
    recipient: &str,
    ownWallet: bool,
    nowSecs: f64,
) -> Result<String, JsError> {
    let pool = addr(pool, "pool")?;
    let env = any_note(note)?;
    let h = history_arg(snapshotJson, &pool)?;
    let c = checked(&h, nextIndex, rootHex)?;
    let v = note_view(&env, &pool, &h, &c).map_err(serr)?;
    let w = withdraw_warnings(&v, &addr(recipient, "recipient")?, ownWallet, nowSecs.max(0.0) as u64);
    Ok(Value::Array(w.iter().map(|w| json!({ "code": w.code, "text": w.text })).collect()).to_string())
}

/// A note's commitment (0x-hex), public on chain once deposited; shown in developer mode.
/// Deliberately no counterpart for the nullifier hash: the two together link a deposit to its
/// withdrawal (owner's decision 2026-11-24).
#[wasm_bindgen]
pub fn noteCommitment(note: &str) -> Result<String, JsError> {
    Ok(to_hex(&any_note(note)?.note.commitment()))
}

/// The deposit body for a note (base64 BOC): the commitment only.
#[wasm_bindgen]
pub fn depositBody(note: &str) -> Result<String, JsError> {
    let env = any_note(note)?;
    Ok(base64_encode(&serialize_boc(&deposit_body(&env.note.commitment())), false))
}

/// `ton://transfer` link (no bridge involved), with the address in `network`'s form.
#[wasm_bindgen]
pub fn transferLink(network: &str, to: &str, amountNanoton: &str, bodyBase64: &str) -> Result<String, JsError> {
    let body = common::ton_address::base64_decode(bodyBase64).ok_or_else(|| JsError::new("body is not base64"))?;
    Ok(transfer_link(net(network)?, &addr(to, "to")?, amount(amountNanoton, "amount")?, &body))
}

/// Self-withdrawal proof (12.4) from a checked history: only against the pool's current
/// root, only for a deposit whose insertion is complete, relayer = recipient, fee 0. Returns
/// `{ body, root, nullifierHash, leaf }`.
#[wasm_bindgen]
pub fn proveWithdraw(
    key: &ProvingKey,
    note: &str,
    snapshotJson: &str,
    pool: &str,
    nextIndex: &str,
    rootHex: &str,
    recipient: &str,
) -> Result<String, JsError> {
    prove_checked(key, note, snapshotJson, pool, nextIndex, rootHex, recipient, None, "0")
}

/// Proof for a withdrawal through a relayer (13.5): `relayer` and its published `fee` are
/// bound into the proof; the recipient gets `denomination - fee`. Same checks as
/// [`proveWithdraw`].
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)] // flat arguments are the simplest JS API
pub fn proveWithdrawVia(
    key: &ProvingKey,
    note: &str,
    snapshotJson: &str,
    pool: &str,
    nextIndex: &str,
    rootHex: &str,
    recipient: &str,
    relayer: &str,
    fee: &str,
) -> Result<String, JsError> {
    prove_checked(key, note, snapshotJson, pool, nextIndex, rootHex, recipient, Some(relayer), fee)
}

#[allow(clippy::too_many_arguments)]
fn prove_checked(
    key: &ProvingKey,
    note: &str,
    snapshotJson: &str,
    pool: &str,
    nextIndex: &str,
    rootHex: &str,
    recipient: &str,
    relayer: Option<&str>,
    fee: &str,
) -> Result<String, JsError> {
    let pool_addr = addr(pool, "pool")?;
    let env = any_note(note)?;
    let h = history_arg(snapshotJson, &pool_addr)?;
    let c = checked(&h, nextIndex, rootHex)?;
    if !c.current {
        return Err(JsError::new("the deposit list is behind the pool; fetch it again"));
    }
    let v = note_view(&env, &pool_addr, &h, &c).map_err(serr)?;
    if v.spent {
        return Err(JsError::new("this note is already withdrawn"));
    }
    match v.leaf {
        None => return Err(JsError::new("this note is not deposited (or not on chain yet)")),
        Some(_) if v.pending => {
            return Err(JsError::new("the deposit's insertion is still running; try again in a minute"));
        }
        Some(_) => {}
    }
    let leaves: Vec<Fr> = h.deposits[..c.completed].iter().map(|d| d.commitment).collect();
    let rcp = to_raw(&addr(recipient, "recipient")?);
    let rel = match relayer {
        Some(r) => to_raw(&addr(r, "relayer")?),
        None => rcp.clone(),
    };
    let out = crate::prove(&key.0, note, &leaves, &rcp, &rel, amount(fee, "fee")?).map_err(err)?;
    if out.root != c.root {
        return Err(JsError::new("internal: the proof is not for the checked root"));
    }
    Ok(json!({
        "body": base64_encode(&out.body_boc, false),
        "root": to_hex(&out.root),
        "nullifierHash": to_hex(&out.nullifier_hash),
        "leaf": out.leaf,
    })
    .to_string())
}
