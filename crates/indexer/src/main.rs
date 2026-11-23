//! `tonpool-indexer` — TESTNET ONLY. Serves the canonical testnet pool's snapshot.
//!
//! Environment (or the same lines in ./.env): TONCENTER_TESTNET_API_KEY, optional
//! TONCENTER_API_V2, optional TONPOOL_INDEXER_BIND (default 127.0.0.1:8787).
//! Prints only its own sync errors; never anything about requests.

use std::process::ExitCode;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use cli::chain::Toncenter;
use cli::pool::{DENOMINATIONS, canonical_address, parse_denomination};

/// The testnet pool (spec §22): 1 TON denomination, 0.3 TON deposit fee.
/// Time between syncs.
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
    // One indexer process per pool (spec §30); default the 1 TON pool.
    let Some(denomination) = parse_denomination(&setting("TONPOOL_DENOMINATION").unwrap_or("1000000000".into())) else {
        eprintln!("error: TONPOOL_DENOMINATION must be one of {DENOMINATIONS:?} (nanoton)");
        return ExitCode::FAILURE;
    };
    let pool = canonical_address(denomination);
    let published: indexer::Published = Arc::new(RwLock::new(None));

    let syncing = published.clone();
    std::thread::spawn(move || {
        loop {
            if let Err(e) = indexer::refresh(&chain, &pool, &syncing) {
                eprintln!("sync failed (serving the previous snapshot): {e}");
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
