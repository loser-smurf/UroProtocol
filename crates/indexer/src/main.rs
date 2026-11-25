//! `tonpool-indexer` — TESTNET ONLY. Serves the canonical testnet pool's snapshot.
//!
//! Environment (or the same lines in ./.env): TONCENTER_TESTNET_API_KEY, optional
//! TONCENTER_API_V2, optional TONPOOL_INDEXER_BIND (default 127.0.0.1:8787). Serves every
//! canonical pool (spec §25).
//! Prints only its own sync errors; never anything about requests.

use std::process::ExitCode;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use cli::chain::Toncenter;
use cli::pool::{DENOMINATIONS, canonical_address};
use common::ton_address::to_raw;

/// Time between sync rounds (every pool once per round).
const INTERVAL: Duration = Duration::from_secs(20);

fn setting(name: &str) -> Option<String> {
    if let Ok(v) = std::env::var(name) {
        return Some(v).filter(|v| !v.is_empty());
    }
    let text = std::fs::read_to_string(".env").ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix('=').map(|v| v.trim().to_string()))
        .filter(|v| !v.is_empty())
}

fn main() -> ExitCode {
    let bind = setting("TONPOOL_INDEXER_BIND").unwrap_or_else(|| "127.0.0.1:8787".into());
    let chain = Toncenter::new(
        setting("TONCENTER_API_V2").unwrap_or_else(|| "https://testnet.toncenter.com/api/v2".into()),
        setting("TONCENTER_TESTNET_API_KEY"),
    );
    // One process serves every canonical testnet pool in one bundle (spec §25). Mainnet has no
    // indexer yet: its clients read the full history from toncenter.
    let mut lists = indexer::lists(&DENOMINATIONS.map(|d| canonical_address(common::note::Network::Testnet, d)));
    let published: indexer::Published = Arc::new(RwLock::new(None));

    let syncing = published.clone();
    std::thread::spawn(move || {
        loop {
            match indexer::refresh(&chain, &mut lists, &syncing) {
                Ok(failures) => {
                    for (pool, e) in failures {
                        eprintln!("sync of {} failed (serving its previous lists): {e}", to_raw(&pool));
                    }
                }
                Err(e) => eprintln!("publishing failed (serving the previous snapshot): {e}"),
            }
            std::thread::sleep(INTERVAL);
        }
    });

    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_io().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let result = runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind(&bind).await?;
        eprintln!("tonpool-indexer (TESTNET) on http://{bind}/v1/snapshot");
        indexer::serve(listener, published).await
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
