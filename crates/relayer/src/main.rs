//! `tonpool-relayer` — TESTNET ONLY. Relays withdrawals to every canonical testnet pool from
//! one wallet, through one send queue (spec §28: several processes on one wallet would clash
//! on its seqno).
//!
//! Environment (or the same lines in ./.env): `RELAYER_ADDRESS` (required: the address of the
//! Acton wallet that sends, `relayer-testnet-v2`; never the exposed `deployer-v5`), `TONCENTER_TESTNET_API_KEY`, optional
//! `TONCENTER_API_V2`, `RELAYER_BIND` (default 127.0.0.1:8788). Sends with
//! `acton script scripts/send_to_pool.tolk --net testnet`, run from the repository root: the
//! key stays in Acton's wallet store (owner's decision, question 63).
//! Prints only its own startup line; nothing about requests (RL6). Put it behind a Tor onion
//! service for users who should not show their IP (spec §28).

use std::process::{Command, ExitCode};
use std::sync::Arc;

use ark_bls12_381::Fr;
use cli::chain::{Chain, Toncenter};
use cli::pool::{DENOMINATIONS, canonical_address};
use common::field::to_be_bytes;
use common::note::{Network, TonAddress};
use common::ton_address::parse_address;
use relayer::{ChainView, PoolSetup, Relayer, Sender};

const MAX_CHECKS: usize = 4;

fn setting(name: &str) -> Option<String> {
    if let Ok(v) = std::env::var(name) {
        return Some(v).filter(|v| !v.is_empty());
    }
    let text = std::fs::read_to_string(".env").ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix('=').map(|v| v.trim().to_string()))
        .filter(|v| !v.is_empty())
}

struct Live {
    /// Shared by every pool, so the API key's rate limit is shared too.
    chain: Arc<Toncenter>,
    pool: TonAddress,
}

impl ChainView for Live {
    fn is_known_root(&self, root: &Fr) -> Result<bool, String> {
        let stack = self.chain.get_method(&self.pool, "isKnownRoot", &[to_be_bytes(root)]).map_err(|e| e.0)?;
        match stack.as_slice() {
            [n] => n.as_bool().map_err(|e| e.0),
            _ => Err("isKnownRoot: unexpected stack".into()),
        }
    }
    fn nullifier_exists(&self, account: &TonAddress) -> Result<bool, String> {
        Ok(self.chain.account_state(account).map_err(|e| e.0)? != "uninitialized")
    }
    fn withdraw_min_value(&self) -> Result<u128, String> {
        let stack = self.chain.get_method(&self.pool, "getWithdrawMinValue", &[]).map_err(|e| e.0)?;
        match stack.as_slice() {
            [n] => n.as_u128().map_err(|e| e.0),
            _ => Err("getWithdrawMinValue: unexpected stack".into()),
        }
    }
}

/// Printed by `scripts/send_to_pool.tolk` only after the network took the message.
const SENT_MARKER: &str = "message accepted by the network";

/// The script waits for TON Center's trace, which is sometimes not indexed in time: a failed
/// exit still means "sent" if the network had already taken the message. "sending" is printed
/// before the send and proves nothing (a send that then fails must not count, or the note is
/// locked for `RETRY_AFTER` and the user told it was sent).
fn sent_by_script(success: bool, stdout: &str) -> Result<(), String> {
    if success || stdout.lines().any(|l| l.trim() == SENT_MARKER) { Ok(()) } else { Err("acton script failed".into()) }
}

/// Sends through Acton from the repository root (the script accepts only a canonical pool and
/// at most its denomination plus 0.5 TON).
struct ActonSender;

impl Sender for ActonSender {
    fn send(&self, denomination: u128, amount: u128, body_boc: &[u8]) -> Result<(), String> {
        let hex: String = body_boc.iter().map(|b| format!("{b:02x}")).collect();
        let home = std::env::var("HOME").unwrap_or_default();
        let path = format!("{home}/.acton/bin:{}", std::env::var("PATH").unwrap_or_default());
        let out = Command::new("acton")
            .args([
                "script",
                "scripts/send_to_pool.tolk",
                "--net",
                "testnet",
                &denomination.to_string(),
                &amount.to_string(),
                &hex,
            ])
            .env("PATH", path)
            .output()
            .map_err(|_| "acton did not start".to_string())?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        sent_by_script(out.status.success(), &stdout)
    }
}

fn main() -> ExitCode {
    let Some(address) = setting("RELAYER_ADDRESS").and_then(|a| parse_address(&a).ok()).map(|p| p.address) else {
        eprintln!("error: set RELAYER_ADDRESS to the address of the Acton wallet that sends (relayer-testnet-v2)");
        return ExitCode::FAILURE;
    };
    let key = match prover::load_proving_key(Network::Testnet, prover::TESTNET_PROVING_KEY) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let chain = Arc::new(Toncenter::new(
        setting("TONCENTER_API_V2").unwrap_or_else(|| "https://testnet.toncenter.com/api/v2".into()),
        setting("TONCENTER_TESTNET_API_KEY"),
    ));
    // Every canonical pool (a pool not deployed yet is listed in /v1/info once its getters
    // answer; until then its withdrawals are refused as "chain unavailable").
    let pools = DENOMINATIONS
        .iter()
        .map(|&denomination| {
            let pool = canonical_address(Network::Testnet, denomination);
            PoolSetup { pool, denomination, chain: Box::new(Live { chain: chain.clone(), pool }) }
        })
        .collect();
    let relayer = Arc::new(Relayer::new(address, key, pools, Box::new(ActonSender), MAX_CHECKS));
    let bind = setting("RELAYER_BIND").unwrap_or_else(|| "127.0.0.1:8788".into());
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_io().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let result = runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind(&bind).await?;
        eprintln!("tonpool-relayer (TESTNET) on http://{bind}/v1/info");
        relayer::serve(listener, relayer).await
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_marker_after_the_send_counts() {
        assert!(sent_by_script(true, "").is_ok());
        assert!(sent_by_script(false, "sending 1 nanoton from a to b\nmessage accepted by the network\n").is_ok());
        // Got as far as "sending", then failed: not sent.
        assert!(sent_by_script(false, "wallet balance 1\nsending 1 nanoton from a to b\nerror\n").is_err());
        // The marker inside another line does not count.
        assert!(sent_by_script(false, "x message accepted by the network x").is_err());
    }
}
