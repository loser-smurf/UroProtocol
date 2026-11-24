//! Indexer (step 11). **TESTNET ONLY.** Rebuilds every canonical pool's deposit list and spent
//! list from its full history, checks them against the contract like the client does, and
//! serves them all as one bundle ([`cli::snapshot`], `tonpool-snapshot-v2`, spec §25).
//!
//! One route, `GET /v1/snapshot`: the same bytes for everyone, for every pool, so a request
//! does not even show which pool the user looks at. No path or query parameters
//! are read, every other path is 404, nothing is written per request (no access log, no
//! `tracing`), so there is nothing that could tie an IP to a deposit (threat model IX6-IX8).
//! Clients never trust it: they check the snapshot against the contract (IX1).

#![forbid(unsafe_code)]

use std::sync::{Arc, RwLock};

use axum::Router;
use axum::body::Bytes;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use cli::CliError;
use cli::chain::Chain;
use cli::pool::verify_pool;
use cli::snapshot::bundle_to_json;
use cli::sync::{History, sync_direct};
use common::note::TonAddress;

/// The snapshot being served (`None` until the first good sync).
pub type Published = Arc<RwLock<Option<Bytes>>>;

/// Clients may cache a snapshot this long (seconds).
pub const MAX_AGE_SECS: u32 = 10;

/// The lists of `pool`, built only if the pool is canonical and the lists give its current
/// root (threat model IX9).
pub fn pool_history(chain: &dyn Chain, pool: &TonAddress) -> Result<History, CliError> {
    verify_pool(chain, pool)?;
    history_of(chain, pool)
}

/// The lists of `pool` if they give the pool's current root. Does not check that the pool is
/// canonical: [`pool_history`] does.
pub fn history_of(chain: &dyn Chain, pool: &TonAddress) -> Result<History, CliError> {
    let state = sync_direct(chain, pool, None)?;
    if !state.current {
        return Err(CliError::new("the pool got new deposits during the sync; will retry"));
    }
    Ok(History { deposits: state.deposits, spent: state.spent })
}

/// Every served pool with its last good lists (`None` until its first good sync).
pub type Lists = Vec<(TonAddress, Option<History>)>;

/// The served pools, none synced yet.
pub fn lists(pools: &[TonAddress]) -> Lists {
    pools.iter().map(|p| (*p, None)).collect()
}

/// Rebuilds every pool's lists. A pool whose sync fails keeps its last good lists (a failure
/// never replaces good data with nothing, IX9); a pool never synced is left out of the bundle,
/// and its clients fall back to the full history. Publishes the bundle once at least one pool
/// has lists. Returns each pool's failure; `Err` only if the bundle could not be published.
pub fn refresh(
    chain: &dyn Chain,
    lists: &mut Lists,
    published: &Published,
) -> Result<Vec<(TonAddress, CliError)>, CliError> {
    let mut failures = vec![];
    for (pool, last) in lists.iter_mut() {
        match pool_history(chain, pool) {
            Ok(h) => *last = Some(h),
            Err(e) => failures.push((*pool, e)),
        }
    }
    let good: Vec<(TonAddress, History)> =
        lists.iter().filter_map(|(p, h)| h.as_ref().map(|h| (*p, h.clone()))).collect();
    if !good.is_empty() {
        publish(published, bundle_to_json(&good))?;
    }
    Ok(failures)
}

/// Replaces the served snapshot.
pub fn publish(published: &Published, json: String) -> Result<(), CliError> {
    *published.write().map_err(|_| CliError::new("snapshot lock poisoned"))? = Some(Bytes::from(json));
    Ok(())
}

async fn snapshot(published: Published) -> Response {
    let current = published.read().ok().and_then(|g| g.clone());
    match current {
        Some(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json".to_string()),
                (header::CACHE_CONTROL, format!("public, max-age={MAX_AGE_SECS}")),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
                // The web client runs on another origin. Public data, the same for everyone, read
                // without cookies or credentials: any page may read it.
                (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".to_string()),
            ],
            bytes,
        )
            .into_response(),
        None => (StatusCode::SERVICE_UNAVAILABLE, "no snapshot yet").into_response(),
    }
}

/// The whole HTTP surface.
pub fn router(published: Published) -> Router {
    Router::new().route("/v1/snapshot", get(move || snapshot(published.clone())))
}

/// Serves `router` on `listener` until the process ends.
pub async fn serve(listener: tokio::net::TcpListener, published: Published) -> std::io::Result<()> {
    axum::serve(listener, router(published)).await
}
