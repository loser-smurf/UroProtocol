//! `tonpool-deployment` — what this build deploys on a network and whether the chain has it.
//!
//!   tonpool-deployment <testnet|mainnet> manifest  # JSON for deployments/<network>.json: key
//!                                                  # set, key hashes, pool code hash, addresses
//!   tonpool-deployment <testnet|mainnet> verify    # each canonical pool runs exactly the
//!                                                  # embedded pool code of that network
//!
//! Environment (or ./.env): TONCENTER_TESTNET_API_KEY / TONCENTER_MAINNET_API_KEY, optional
//! TONCENTER_API_V2 (testnet) / TONCENTER_MAINNET_API_V2. Reads only public data.

use std::process::ExitCode;

use cli::chain::Toncenter;
use cli::pool::{DENOMINATIONS, canonical_address, pool_code};
use common::note::Network;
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

fn sum(network: Network, file: &str) -> String {
    withdraw::keys::sum_of(prover::keys_sha256(network), file).unwrap_or_default()
}

fn testnet(network: Network) -> bool {
    network == Network::Testnet
}

fn manifest(network: Network) -> serde_json::Value {
    let pools: Vec<serde_json::Value> = DENOMINATIONS
        .iter()
        .map(|&d| {
            let a = canonical_address(network, d);
            serde_json::json!({
                "denomination": d.to_string(),
                "address": to_friendly(&a, true, testnet(network)),
                "raw": to_raw(&a),
            })
        })
        .collect();
    serde_json::json!({
        "network": network.as_str(),
        "keySet": prover::key_set(network),
        "provingKeySha256": sum(network, "withdraw_pk.bin"),
        "verificationKeySha256": sum(network, "withdraw_vk.json"),
        "poolCodeHash": hex(&pool_code(network).hash()),
        "pools": pools,
    })
}

fn verify(network: Network) -> Result<bool, String> {
    let api = match network {
        Network::Testnet => Toncenter::new(
            setting("TONCENTER_API_V2").unwrap_or_else(|| "https://testnet.toncenter.com/api/v2".into()),
            setting("TONCENTER_TESTNET_API_KEY"),
        ),
        Network::Mainnet => Toncenter::new(
            setting("TONCENTER_MAINNET_API_V2").unwrap_or_else(|| "https://toncenter.com/api/v2".into()),
            setting("TONCENTER_MAINNET_API_KEY"),
        ),
    };
    let expected = pool_code(network).hash();
    println!("{}: key set {}, pool code {}", network.as_str(), prover::key_set(network), hex(&expected));
    let mut all = true;
    for &d in &DENOMINATIONS {
        let a = canonical_address(network, d);
        let status = match api.account_code(&a).map_err(|e| e.0)? {
            None => "NOT DEPLOYED".to_string(),
            Some(boc) => match parse_boc(&boc) {
                Ok(code) if code.hash() == expected => "ok: runs the embedded pool code".to_string(),
                Ok(code) => format!("WRONG CODE {}", hex(&code.hash())),
                Err(_) => "WRONG CODE (unreadable)".to_string(),
            },
        };
        all &= status.starts_with("ok");
        println!("  {:>14} nanoton  {}  {status}", d, to_friendly(&a, true, testnet(network)));
    }
    Ok(all)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = || {
        eprintln!("usage: tonpool-deployment <testnet|mainnet> manifest | verify");
        ExitCode::FAILURE
    };
    let [network, cmd] = args.as_slice() else { return usage() };
    let Ok(network) = Network::parse(network) else { return usage() };
    match cmd.as_str() {
        "manifest" => {
            println!("{}", serde_json::to_string_pretty(&manifest(network)).expect("JSON"));
            ExitCode::SUCCESS
        }
        "verify" => match verify(network) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        _ => usage(),
    }
}
