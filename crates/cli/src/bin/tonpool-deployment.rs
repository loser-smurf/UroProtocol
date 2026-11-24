//! `tonpool-deployment` — TESTNET ONLY. What this build deploys and whether the chain has it.
//!
//!   tonpool-deployment manifest   # JSON for deployments/testnet.json: key set, key hashes,
//!                                 # pool code hash, every canonical pool's address
//!   tonpool-deployment verify     # each canonical pool on testnet runs exactly the embedded
//!                                 # pool code (whose verifier comes from that key set)
//!
//! Environment (or ./.env): TONCENTER_TESTNET_API_KEY, TONCENTER_API_V2. Reads only public data.

use std::process::ExitCode;

use cli::chain::Toncenter;
use cli::pool::{DENOMINATIONS, canonical_address, pool_code};
use common::ton_address::{to_friendly, to_raw};
use common::ton_cell::parse_boc;

fn setting(name: &str) -> Option<String> {
    if let Ok(v) = std::env::var(name) {
        return Some(v).filter(|v| !v.is_empty());
    }
    let text = std::fs::read_to_string(".env").ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix('=').map(|v| v.trim().to_string()))
        .filter(|v| !v.is_empty())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn sum(file: &str) -> String {
    withdraw::keys::sum_of(prover::KEYS_SHA256, file).unwrap_or_default()
}

fn manifest() -> serde_json::Value {
    let pools: Vec<serde_json::Value> = DENOMINATIONS
        .iter()
        .map(|&d| {
            let a = canonical_address(d);
            serde_json::json!({ "denomination": d.to_string(), "address": to_friendly(&a, true, true), "raw": to_raw(&a) })
        })
        .collect();
    serde_json::json!({
        "network": "testnet",
        "keySet": prover::KEY_SET,
        "provingKeySha256": sum("withdraw_pk.bin"),
        "verificationKeySha256": sum("withdraw_vk.json"),
        "poolCodeHash": hex(&pool_code().hash()),
        "pools": pools,
    })
}

fn verify() -> Result<bool, String> {
    let api = Toncenter::new(
        setting("TONCENTER_API_V2").unwrap_or_else(|| "https://testnet.toncenter.com/api/v2".into()),
        setting("TONCENTER_TESTNET_API_KEY"),
    );
    let expected = pool_code().hash();
    println!("key set {}, pool code {}", prover::KEY_SET, hex(&expected));
    let mut all = true;
    for &d in &DENOMINATIONS {
        let a = canonical_address(d);
        let status = match api.account_code(&a).map_err(|e| e.0)? {
            None => "NOT DEPLOYED".to_string(),
            Some(boc) => match parse_boc(&boc) {
                Ok(code) if code.hash() == expected => "ok: runs the embedded pool code".to_string(),
                Ok(code) => format!("WRONG CODE {}", hex(&code.hash())),
                Err(_) => "WRONG CODE (unreadable)".to_string(),
            },
        };
        all &= status.starts_with("ok");
        println!("  {:>14} nanoton  {}  {status}", d, to_friendly(&a, true, true));
    }
    Ok(all)
}

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("manifest") => {
            println!("{}", serde_json::to_string_pretty(&manifest()).expect("JSON"));
            ExitCode::SUCCESS
        }
        Some("verify") => match verify() {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: tonpool-deployment manifest | verify   (TESTNET ONLY)");
            ExitCode::FAILURE
        }
    }
}
