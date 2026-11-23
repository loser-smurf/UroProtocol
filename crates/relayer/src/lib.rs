//! Relayer (step 13). **TESTNET ONLY.** Takes a finished `Withdraw` body (proof and inputs,
//! made on the user's device), checks it the way the pool will, and only then sends it from
//! the relayer's wallet, so the relayer never pays gas for a withdrawal that cannot succeed
//! (threat model RL1-RL11, spec §28).
//!
//! HTTP: `GET /v1/info` (network, pool, relayer address, fee) and `POST /v1/withdraw` with
//! `{"body": "<base64 BOC>"}`. Nothing is logged per request; errors carry no request data.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ark_bls12_381::Fr;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, options, post};
use common::field::to_be_bytes;
use common::messages::{ParsedWithdraw, parse_withdraw};
use common::note::TonAddress;
use common::ton_address::{base64_decode, to_friendly, to_raw};
use common::ton_cell::{nullifier_address, nullifier_code, parse_boc, serialize_boc};
use prover::LoadedKey;
use tokio::sync::Semaphore;

/// Largest request body accepted (a withdraw body is about 500 bytes as base64).
pub const MAX_BODY: usize = 4096;
/// A nullifier stays "in flight" this long after it was sent (testnet can delay the chain).
pub const IN_FLIGHT: Duration = Duration::from_secs(3600);

/// What the relayer asks the chain (toncenter in production, a fake in tests).
pub trait ChainView: Send + Sync {
    /// `isKnownRoot(root)` of the pool.
    fn is_known_root(&self, root: &Fr) -> Result<bool, String>;
    /// The nullifier account exists (the note is spent, or a withdrawal is on its way).
    fn nullifier_exists(&self, account: &TonAddress) -> Result<bool, String>;
    /// `getWithdrawMinValue` of the pool.
    fn withdraw_min_value(&self) -> Result<u128, String>;
}

/// Sends a `Withdraw` body with this much value from the relayer's wallet.
pub trait Sender: Send + Sync {
    fn send(&self, amount: u128, body_boc: &[u8]) -> Result<(), String>;
}

/// Why a request was refused; `status` is the HTTP status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub status: u16,
    pub reason: String,
}

fn refuse(status: u16, reason: &str) -> Refused {
    Refused { status, reason: reason.into() }
}

/// The relayer.
pub struct Relayer {
    pool: TonAddress,
    address: TonAddress,
    /// The pool's relayer fee (`poolsync::pool::relayer_fee`), the same for every withdrawal (RL10).
    fee: u128,
    key: LoadedKey,
    chain: Box<dyn ChainView>,
    sender: Box<dyn Sender>,
    in_flight: Mutex<HashMap<[u8; 32], Instant>>,
    send_lock: Mutex<()>,
    checks: Arc<Semaphore>,
}

impl Relayer {
    /// `max_checks`: requests checked at the same time; more get 503 (RL5).
    pub fn new(
        pool: TonAddress,
        address: TonAddress,
        fee: u128,
        key: LoadedKey,
        chain: Box<dyn ChainView>,
        sender: Box<dyn Sender>,
        max_checks: usize,
    ) -> Relayer {
        Relayer {
            pool,
            address,
            fee,
            key,
            chain,
            sender,
            in_flight: Mutex::new(HashMap::new()),
            send_lock: Mutex::new(()),
            checks: Arc::new(Semaphore::new(max_checks)),
        }
    }

    /// `GET /v1/info` body.
    pub fn info(&self) -> String {
        serde_json::json!({
            "network": "testnet",
            "pool": to_raw(&self.pool),
            "relayer": to_raw(&self.address),
            "relayerFriendly": to_friendly(&self.address, false, true),
            "fee": self.fee.to_string(),
        })
        .to_string()
    }

    /// Everything the pool will check, before any gas is spent (RL1-RL4).
    pub fn check(&self, body_b64: &str) -> Result<(ParsedWithdraw, Vec<u8>), Refused> {
        let raw = base64_decode(body_b64.trim()).ok_or_else(|| refuse(400, "body is not base64"))?;
        let cell = parse_boc(&raw).map_err(|_| refuse(400, "body is not a BOC"))?;
        let w = parse_withdraw(&cell).map_err(|_| refuse(400, "not a well-formed withdraw body"))?;
        if w.relayer != self.address {
            return Err(refuse(400, "the proof is not for this relayer"));
        }
        if w.fee != self.fee {
            return Err(refuse(400, "the fee is not this relayer's fee"));
        }
        match prover::verify_withdraw(&self.key, &w, &self.pool) {
            Ok(true) => {}
            Ok(false) => return Err(refuse(400, "the proof does not verify for these inputs")),
            Err(_) => return Err(refuse(400, "the proof points are not valid")),
        }
        if !self.chain.is_known_root(&w.root).map_err(|_| refuse(503, "chain unavailable"))? {
            return Err(refuse(409, "the root is not in the pool's history"));
        }
        let nullifier = nullifier_address(&nullifier_code(), &self.pool, &to_be_bytes(&w.nullifier_hash));
        if self.chain.nullifier_exists(&nullifier).map_err(|_| refuse(503, "chain unavailable"))? {
            return Err(refuse(409, "this note is already spent or being withdrawn"));
        }
        // Re-serialized from the parsed cell: exactly what was checked is what gets sent.
        Ok((w, serialize_boc(&cell)))
    }

    /// Checks, then sends once per nullifier hash (RL4). Returns when the send was handed to
    /// the wallet (or failed).
    pub fn relay(&self, body_b64: &str) -> Result<(), Refused> {
        let (w, boc) = self.check(body_b64)?;
        let key = to_be_bytes(&w.nullifier_hash);
        {
            let mut f = self.in_flight.lock().map_err(|_| refuse(500, "internal"))?;
            f.retain(|_, t| t.elapsed() < IN_FLIGHT);
            if f.contains_key(&key) {
                return Err(refuse(409, "this note is already being withdrawn"));
            }
            f.insert(key, Instant::now());
        }
        let result = (|| {
            let min = self.chain.withdraw_min_value().map_err(|_| refuse(503, "chain unavailable"))?;
            let _one = self.send_lock.lock().map_err(|_| refuse(500, "internal"))?;
            self.sender.send(min, &boc).map_err(|_| refuse(502, "sending failed"))
        })();
        if result.is_err() {
            if let Ok(mut f) = self.in_flight.lock() {
                f.remove(&key);
            }
        }
        result
    }
}

/// A public API without cookies or credentials: any page may call it (the web client is on
/// another origin). Nothing about the caller is kept.
const CORS: (header::HeaderName, &str) = (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");

fn json(status: StatusCode, body: String) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "no-store"), CORS], body)
        .into_response()
}

async fn preflight() -> Response {
    (
        StatusCode::NO_CONTENT,
        [
            CORS,
            (header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST"),
            (header::ACCESS_CONTROL_ALLOW_HEADERS, "Content-Type"),
            (header::ACCESS_CONTROL_MAX_AGE, "600"),
        ],
    )
        .into_response()
}

async fn info(State(r): State<Arc<Relayer>>) -> Response {
    json(StatusCode::OK, r.info())
}

async fn withdraw(State(r): State<Arc<Relayer>>, body: Bytes) -> Response {
    let Ok(permit) = r.checks.clone().try_acquire_owned() else {
        return json(StatusCode::SERVICE_UNAVAILABLE, r#"{"error":"busy, try again"}"#.into());
    };
    let parsed: Option<String> = serde_json::from_slice::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| v.get("body").and_then(|b| b.as_str()).map(str::to_string));
    let Some(b64) = parsed else {
        return json(StatusCode::BAD_REQUEST, r#"{"error":"expected {\"body\": \"<base64 BOC>\"}"}"#.into());
    };
    let relayer = r.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        relayer.relay(&b64)
    })
    .await;
    match outcome {
        Ok(Ok(())) => json(StatusCode::ACCEPTED, r#"{"status":"sent"}"#.into()),
        Ok(Err(e)) => json(
            StatusCode::from_u16(e.status).unwrap_or(StatusCode::BAD_REQUEST),
            serde_json::json!({ "error": e.reason }).to_string(),
        ),
        Err(_) => json(StatusCode::INTERNAL_SERVER_ERROR, r#"{"error":"internal"}"#.into()),
    }
}

/// The whole HTTP surface.
pub fn router(relayer: Arc<Relayer>) -> Router {
    Router::new()
        .route("/v1/info", get(info))
        .route("/v1/withdraw", post(withdraw).options(preflight))
        .route("/v1/info", options(preflight))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(relayer)
}

/// Serves until the process ends.
pub async fn serve(listener: tokio::net::TcpListener, relayer: Arc<Relayer>) -> std::io::Result<()> {
    axum::serve(listener, router(relayer)).await
}
