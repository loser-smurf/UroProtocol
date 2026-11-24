//! Client side of a relayer (step 13.5): its published terms and the submission. Any relayer
//! URL may be given by hand (`--relayer`): https://, or http:// to this machine (an SSH or Tor
//! tunnel, or a local relayer). Its terms are checked before anything is proved for it.

use std::time::Duration;

use common::note::TonAddress;
use common::ton_address::{base64_encode, parse_address, to_raw};
use serde_json::Value;

use crate::CliError;
use crate::chain::check_service_url;

/// A relayer's terms for one pool, from `GET /v1/info` (which lists every pool it serves).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelayerTerms {
    /// The pool these terms are for.
    pub pool: TonAddress,
    /// Its wallet: bound into the proof as `relayer`, paid `fee`.
    pub relayer: TonAddress,
    /// Its fee, nanoton.
    pub fee: u128,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into()
}

/// Parses `GET /v1/info` strictly and returns the terms for `pool`: every listed entry must be
/// well-formed and listed once, and `pool` must be among them.
pub fn parse_terms(text: &str, pool: &TonAddress) -> Result<RelayerTerms, CliError> {
    let bad = |what: &str| CliError::new(format!("relayer info: {what}"));
    let v: Value = serde_json::from_str(text).map_err(|_| bad("not JSON"))?;
    if v["network"] != "testnet" {
        return Err(bad("not a testnet relayer"));
    }
    let addr = |v: &Value, k: &str| -> Result<TonAddress, CliError> {
        let s = v[k].as_str().ok_or_else(|| bad(&format!("no {k}")))?;
        parse_address(s).map(|p| p.address).map_err(|_| bad(&format!("bad {k}")))
    };
    let relayer = addr(&v, "relayer")?;
    let entries = v["pools"].as_array().ok_or_else(|| bad("no pools"))?;
    let mut seen = std::collections::HashSet::new();
    let mut mine = None;
    for e in entries {
        let p = addr(e, "pool")?;
        let fee_s = e["fee"].as_str().ok_or_else(|| bad("no fee"))?;
        if fee_s.is_empty() || fee_s.len() > 39 || !fee_s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad("bad fee"));
        }
        let fee: u128 = fee_s.parse().map_err(|_| bad("bad fee"))?;
        if !seen.insert((p.workchain, p.hash)) {
            return Err(bad("a pool is listed twice"));
        }
        if p == *pool {
            mine = Some(RelayerTerms { pool: p, relayer, fee });
        }
    }
    mine.ok_or_else(|| CliError::new("this relayer does not serve this pool"))
}

/// The relayer's terms for `pool`.
pub fn terms(url: &str, pool: &TonAddress) -> Result<RelayerTerms, CliError> {
    let url = check_service_url(url, "--relayer")?;
    let mut r =
        agent().get(format!("{url}/v1/info")).call().map_err(|e| CliError::new(format!("relayer unreachable: {e}")))?;
    if r.status().as_u16() != 200 {
        return Err(CliError::new(format!("relayer answered HTTP {}", r.status().as_u16())));
    }
    let text = r
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_string()
        .map_err(|_| CliError::new("relayer info unreadable"))?;
    parse_terms(&text, pool)
}

/// Terms usable for `pool` of `denomination`: that pool, and exactly its relayer fee at the
/// pool's current `withdraw_min` (the gas of a withdrawal plus 15 %, the same for every pool, spec §30).
/// A relayer asking more is refused (RL10), and so is a minimum out of range (RL12).
pub fn accept_terms(
    t: &RelayerTerms,
    pool: &TonAddress,
    denomination: u128,
    withdraw_min: u128,
) -> Result<(), CliError> {
    if t.pool != *pool {
        return Err(CliError::new("this relayer serves another pool"));
    }
    let fee = crate::pool::relayer_fee(denomination, withdraw_min)
        .ok_or_else(|| CliError::new("the pool's withdraw minimum is outside the expected range"))?;
    if t.fee != fee {
        return Err(CliError::new(
            "this relayer's fee is not this pool's relayer fee at today's prices (if prices just moved, try again)",
        ));
    }
    Ok(())
}

/// Submits a finished `Withdraw` body for `pool`. `Ok` once the relayer accepted and sent it.
pub fn submit(url: &str, pool: &TonAddress, body_boc: &[u8]) -> Result<(), CliError> {
    let url = check_service_url(url, "--relayer")?;
    let payload = serde_json::json!({ "pool": to_raw(pool), "body": base64_encode(body_boc, false) }).to_string();
    let mut r = agent()
        .post(format!("{url}/v1/withdraw"))
        .header("Content-Type", "application/json")
        .send(payload)
        .map_err(|e| CliError::new(format!("relayer unreachable: {e}")))?;
    let status = r.status().as_u16();
    let text = r.body_mut().with_config().limit(64 * 1024).read_to_string().unwrap_or_default();
    if status == 202 {
        return Ok(());
    }
    let reason = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_string))
        .unwrap_or_else(|| "no reason given".into());
    Err(CliError::new(format!("the relayer refused (HTTP {status}): {reason}")))
}
