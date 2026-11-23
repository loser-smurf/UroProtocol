//! Indexer (step 11). **TESTNET ONLY.** Rebuilds the canonical pool's deposit list and spent
//! list from its full history, checks them against the contract like the client does, and
//! serves them as one snapshot ([`cli::snapshot`]).
//!
//! One route, `GET /v1/snapshot`: the same bytes for everyone. No path or query parameters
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
use cli::snapshot::to_json;
use cli::sync::{History, sync_direct};
use common::note::TonAddress;

/// The snapshot being served (`None` until the first good sync).
pub type Published = Arc<RwLock<Option<Bytes>>>;

/// Clients may cache a snapshot this long (seconds).
pub const MAX_AGE_SECS: u32 = 10;

/// A snapshot of `pool`, built only if the pool is canonical and the lists give its current
/// root (threat model IX9).
pub fn build_snapshot(chain: &dyn Chain, pool: &TonAddress) -> Result<String, CliError> {
    verify_pool(chain, pool)?;
    snapshot_of(chain, pool)
}

/// The snapshot of `pool` if its lists give the pool's current root. Does not check that the
/// pool is canonical: [`build_snapshot`] does.
pub fn snapshot_of(chain: &dyn Chain, pool: &TonAddress) -> Result<String, CliError> {
    let state = sync_direct(chain, pool, None)?;
    if !state.current {
        return Err(CliError::new("the pool got new deposits during the sync; will retry"));
    }
    Ok(to_json(pool, &History { deposits: state.deposits, spent: state.spent }))
}

/// Rebuilds the snapshot; on any error keeps serving the last good one.
pub fn refresh(chain: &dyn Chain, pool: &TonAddress, published: &Published) -> Result<(), CliError> {
    publish(published, build_snapshot(chain, pool)?)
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
