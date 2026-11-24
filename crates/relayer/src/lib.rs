//! Relayer (step 13). **TESTNET ONLY.** Serves every canonical pool from one wallet. Takes a
//! finished `Withdraw` body (proof and inputs,
//! made on the user's device), checks it the way the pool will, and only then sends it from
//! the relayer's wallet, so the relayer never pays gas for a withdrawal that cannot succeed
//! (threat model RL1-RL11, spec §28).
//!
//! HTTP: `GET /v1/info` (network, relayer address, each served pool with its fee at today's
//! prices) and `POST /v1/withdraw` with `{"pool": "<address>", "body": "<base64 BOC>"}`. Nothing is logged per request; errors carry no request data.
//!
//! A withdrawal that passes every check waits in a bounded FIFO queue for its send turn (one
//! send at a time: the wallet's seqno); the request is answered when the network took the
//! message. In its turn the chain checks run again, since the root, the prices or the note may
//! have changed while it waited (threat model RL14-RL17).

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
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
use common::ton_address::{base64_decode, parse_address, to_friendly, to_raw};
use common::ton_cell::{nullifier_address, nullifier_code, parse_boc, serialize_boc};
use prover::LoadedKey;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Largest request body accepted (a withdraw body is about 500 bytes as base64).
pub const MAX_BODY: usize = 4096;
/// After a send, the same nullifier hash is refused this long; after that it may be sent again,
/// but only if every check passes again and its nullifier account still does not exist, i.e.
/// the pool refused the first message (prices rose, the root left the history). Testnet can
/// delay a message for longer than this (once 34 minutes): then the second send is refused by
/// the nullifier shard and costs the relayer one withdrawal's gas, at most once per this period
/// per note (RL4, RL13).
pub const RETRY_AFTER: Duration = Duration::from_secs(600);
/// Withdrawals checked and waiting for their send turn, the one being sent included. A send
/// takes tens of seconds (spec §28), so the last in a full queue still gets its answer well
/// within the web client's 300 s timeout. More get 503 at once (RL14).
pub const QUEUE_LEN: usize = 8;
/// `Retry-After` (seconds) of a 503: about one send.
pub const RETRY_AFTER_BUSY: u32 = 30;
/// How long the fee in `GET /v1/info` is reused before the pool's minimum is read again, so a
/// flood of info requests does not become a flood of RPC calls.
pub const FEE_CACHE: Duration = Duration::from_secs(30);

/// What the relayer asks the chain about one pool (toncenter in production, a fake in tests).
pub trait ChainView: Send + Sync {
    /// `isKnownRoot(root)` of the pool.
    fn is_known_root(&self, root: &Fr) -> Result<bool, String>;
    /// The nullifier account exists (the note is spent, or a withdrawal is on its way).
    fn nullifier_exists(&self, account: &TonAddress) -> Result<bool, String>;
    /// `getWithdrawMinValue` of the pool.
    fn withdraw_min_value(&self) -> Result<u128, String>;
}

/// Sends a `Withdraw` body with this much value from the relayer's wallet to the canonical pool
/// of `denomination`.
pub trait Sender: Send + Sync {
    fn send(&self, denomination: u128, amount: u128, body_boc: &[u8]) -> Result<(), String>;
}

/// One pool the relayer serves: a canonical pool, its denomination and its chain view.
pub struct PoolSetup {
    pub pool: TonAddress,
    pub denomination: u128,
    pub chain: Box<dyn ChainView>,
}

struct Served {
    pool: TonAddress,
    /// The fee is `poolsync::pool::relayer_fee` of it at the pool's current
    /// `getWithdrawMinValue` (RL10, spec §30).
    denomination: u128,
    chain: Box<dyn ChainView>,
    fee_cache: Mutex<Option<(Instant, u128)>>,
}

impl Served {
    /// The fee at the pool's current minimum, read now; also returns that minimum.
    fn fee_now(&self) -> Result<(u128, u128), Refused> {
        let min = self.chain.withdraw_min_value().map_err(|_| refuse(503, "chain unavailable"))?;
        let fee = cli::pool::relayer_fee(self.denomination, min)
            .ok_or_else(|| refuse(503, "the pool's withdraw minimum is out of range"))?;
        if let Ok(mut c) = self.fee_cache.lock() {
            *c = Some((Instant::now(), fee));
        }
        Ok((fee, min))
    }

    /// The fee, read at most every [`FEE_CACHE`].
    fn fee_cached(&self) -> Result<u128, Refused> {
        let cached = self.fee_cache.lock().ok().and_then(|c| *c);
        match cached {
            Some((t, fee)) if t.elapsed() < FEE_CACHE => Ok(fee),
            _ => Ok(self.fee_now()?.0),
        }
    }
}

/// A note at the relayer: its pool and nullifier hash (never proof bytes: proofs are
/// malleable, RL4).
type NoteKey = ([u8; 32], [u8; 32]);

/// A withdrawal that passed every check: the served pool's index, the parsed body and the exact
/// checked cell to send.
pub struct Checked {
    pool: usize,
    w: ParsedWithdraw,
    boc: Vec<u8>,
}

impl Checked {
    fn key(&self, r: &Relayer) -> NoteKey {
        (r.pools[self.pool].pool.hash, to_be_bytes(&self.w.nullifier_hash))
    }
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

/// The relayer: one wallet, one send queue, every served pool.
pub struct Relayer {
    address: TonAddress,
    key: LoadedKey,
    pools: Vec<Served>,
    sender: Box<dyn Sender>,
    in_flight: Mutex<HashMap<NoteKey, Instant>>,
    retry_after: Duration,
    /// The send turn: fair (FIFO), held by the blocking send itself (RL16).
    send_turn: Arc<tokio::sync::Mutex<()>>,
    checks: Arc<Semaphore>,
    queue: Arc<Semaphore>,
    /// Notes waiting in the queue or being sent (RL14).
    queued: Mutex<HashSet<NoteKey>>,
}

/// A place in the send queue; dropping it (sent, refused, or the client went away) frees the
/// place and the note's queue entry (RL17).
pub struct Queued {
    relayer: Arc<Relayer>,
    key: NoteKey,
    _slot: OwnedSemaphorePermit,
}

impl Drop for Queued {
    fn drop(&mut self) {
        if let Ok(mut q) = self.relayer.queued.lock() {
            q.remove(&self.key);
        }
    }
}

impl Relayer {
    /// `address`: the wallet that sends and is paid the fee. `pools`: every pool served, each
    /// once. `max_checks`: requests checked at the same time; more get 503 (RL5).
    pub fn new(
        address: TonAddress,
        key: LoadedKey,
        pools: Vec<PoolSetup>,
        sender: Box<dyn Sender>,
        max_checks: usize,
    ) -> Relayer {
        let mut served: Vec<Served> = Vec::with_capacity(pools.len());
        for p in pools {
            assert!(!served.iter().any(|s| s.pool == p.pool), "a pool is served twice");
            served.push(Served {
                pool: p.pool,
                denomination: p.denomination,
                chain: p.chain,
                fee_cache: Mutex::new(None),
            });
        }
        Relayer {
            address,
            key,
            pools: served,
            sender,
            in_flight: Mutex::new(HashMap::new()),
            retry_after: RETRY_AFTER,
            send_turn: Arc::new(tokio::sync::Mutex::new(())),
            checks: Arc::new(Semaphore::new(max_checks)),
            queue: Arc::new(Semaphore::new(QUEUE_LEN)),
            queued: Mutex::new(HashSet::new()),
        }
    }

    /// Another queue length (tests use a short one).
    pub fn with_queue_len(mut self, len: usize) -> Relayer {
        self.queue = Arc::new(Semaphore::new(len));
        self
    }

    /// Another wait before a nullifier hash may be sent again (tests use a short one).
    pub fn with_retry_after(mut self, retry_after: Duration) -> Relayer {
        self.retry_after = retry_after;
        self
    }

    /// `GET /v1/info` body: every served pool whose fee can be read now (the fee follows gas
    /// prices, spec §30); 503 if none can.
    pub fn info(&self) -> Result<String, Refused> {
        let pools: Vec<serde_json::Value> = self
            .pools
            .iter()
            .filter_map(|p| {
                let fee = p.fee_cached().ok()?;
                Some(serde_json::json!({ "pool": to_raw(&p.pool), "fee": fee.to_string() }))
            })
            .collect();
        if pools.is_empty() {
            return Err(refuse(503, "chain unavailable"));
        }
        Ok(serde_json::json!({
            "network": "testnet",
            "relayer": to_raw(&self.address),
            "relayerFriendly": to_friendly(&self.address, false, true),
            "pools": pools,
        })
        .to_string())
    }

    /// Everything the pool will check, before any gas is spent (RL1-RL4). `pool` names the
    /// served pool (it must be one: the proof is then verified for exactly that pool).
    pub fn check(&self, pool: &str, body_b64: &str) -> Result<Checked, Refused> {
        let named = parse_address(pool.trim()).map_err(|_| refuse(400, "pool is not an address"))?.address;
        let index = self
            .pools
            .iter()
            .position(|p| p.pool == named)
            .ok_or_else(|| refuse(400, "this relayer does not serve this pool"))?;
        let served = &self.pools[index];
        let raw = base64_decode(body_b64.trim()).ok_or_else(|| refuse(400, "body is not base64"))?;
        let cell = parse_boc(&raw).map_err(|_| refuse(400, "body is not a BOC"))?;
        let w = parse_withdraw(&cell).map_err(|_| refuse(400, "not a well-formed withdraw body"))?;
        if w.relayer != self.address {
            return Err(refuse(400, "the proof is not for this relayer"));
        }
        match prover::verify_withdraw(&self.key, &w, &served.pool) {
            Ok(true) => {}
            Ok(false) => return Err(refuse(400, "the proof does not verify for these inputs")),
            Err(_) => return Err(refuse(400, "the proof points are not valid")),
        }
        // After the proof, so a junk request costs no RPC call.
        self.chain_checks(served, &w)?;
        // Re-serialized from the parsed cell: exactly what was checked is what gets sent.
        Ok(Checked { pool: index, w, boc: serialize_boc(&cell) })
    }

    /// The checks that depend on the chain (RL3, RL10), done when a request arrives and again
    /// in its send turn (RL15). Returns the pool's minimum: the value to send. Exactly today's
    /// fee: if prices moved since the client read it, the client asks again (RL10).
    fn chain_checks(&self, served: &Served, w: &ParsedWithdraw) -> Result<u128, Refused> {
        let (fee, min) = served.fee_now()?;
        if w.fee != fee {
            return Err(refuse(409, "the fee is not this relayer's fee at today's prices; fetch /v1/info again"));
        }
        if !served.chain.is_known_root(&w.root).map_err(|_| refuse(503, "chain unavailable"))? {
            return Err(refuse(409, "the root is not in the pool's history"));
        }
        let nullifier = nullifier_address(&nullifier_code(), &served.pool, &to_be_bytes(&w.nullifier_hash));
        if served.chain.nullifier_exists(&nullifier).map_err(|_| refuse(503, "chain unavailable"))? {
            return Err(refuse(409, "this note is already spent or being withdrawn"));
        }
        Ok(min)
    }

    /// A note sent within [`RETRY_AFTER`] (RL4).
    fn recently_sent(&self, key: &NoteKey) -> Result<bool, Refused> {
        let mut f = self.in_flight.lock().map_err(|_| refuse(500, "internal"))?;
        f.retain(|_, t| t.elapsed() < self.retry_after);
        Ok(f.contains_key(key))
    }

    /// A place in the send queue for a checked withdrawal: 503 if the queue is full, 409 if
    /// this note is already queued or was sent recently (RL4, RL14).
    pub fn enqueue(self: &Arc<Self>, c: &Checked) -> Result<Queued, Refused> {
        let key = c.key(self);
        if self.recently_sent(&key)? {
            return Err(sent_recently());
        }
        let slot = self.queue.clone().try_acquire_owned().map_err(|_| refuse(503, "busy, try again"))?;
        if !self.queued.lock().map_err(|_| refuse(500, "internal"))?.insert(key) {
            return Err(refuse(409, "this note is already waiting to be sent"));
        }
        Ok(Queued { relayer: self.clone(), key, _slot: slot })
    }

    /// Sends a checked withdrawal in its send turn (the caller holds `send_turn`): the chain
    /// checks again (RL15), once per nullifier hash per [`RETRY_AFTER`] (RL4, RL13).
    fn send_in_turn(&self, c: &Checked) -> Result<(), Refused> {
        let served = &self.pools[c.pool];
        let min = self.chain_checks(served, &c.w)?;
        let key = c.key(self);
        {
            if self.recently_sent(&key)? {
                return Err(sent_recently());
            }
            // The check above just saw no nullifier account: the earlier send (if any) was
            // refused by the pool or has not arrived yet.
            self.in_flight.lock().map_err(|_| refuse(500, "internal"))?.insert(key, Instant::now());
        }
        let result = self.sender.send(served.denomination, min, &c.boc).map_err(|_| refuse(502, "sending failed"));
        if result.is_err()
            && let Ok(mut f) = self.in_flight.lock()
        {
            f.remove(&key);
        }
        result
    }

    /// Checks, then sends in turn (blocking; not from inside the async runtime). Returns when
    /// the network took the message (or the send failed). The HTTP route does the same through
    /// the queue.
    pub fn relay(&self, pool: &str, body_b64: &str) -> Result<(), Refused> {
        let c = self.check(pool, body_b64)?;
        let _turn = self.send_turn.blocking_lock();
        self.send_in_turn(&c)
    }
}

fn sent_recently() -> Refused {
    refuse(409, "this note was sent a few minutes ago; if the withdrawal does not arrive, try again in 10 minutes")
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
    // The fee may need an RPC call (blocking).
    match tokio::task::spawn_blocking(move || r.info()).await {
        Ok(Ok(body)) => json(StatusCode::OK, body),
        Ok(Err(e)) => json(
            StatusCode::from_u16(e.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
            serde_json::json!({ "error": e.reason }).to_string(),
        ),
        Err(_) => json(StatusCode::INTERNAL_SERVER_ERROR, r#"{"error":"internal"}"#.into()),
    }
}

fn busy() -> Response {
    let mut r = json(StatusCode::SERVICE_UNAVAILABLE, r#"{"error":"busy, try again"}"#.into());
    r.headers_mut().insert(header::RETRY_AFTER, RETRY_AFTER_BUSY.into());
    r
}

fn refused(e: Refused) -> Response {
    if e.status == 503 && e.reason.starts_with("busy") {
        return busy();
    }
    json(
        StatusCode::from_u16(e.status).unwrap_or(StatusCode::BAD_REQUEST),
        serde_json::json!({ "error": e.reason }).to_string(),
    )
}

async fn withdraw(State(r): State<Arc<Relayer>>, body: Bytes) -> Response {
    let Ok(permit) = r.checks.clone().try_acquire_owned() else {
        return busy();
    };
    let parsed: Option<(String, String)> = serde_json::from_slice::<serde_json::Value>(&body).ok().and_then(|v| {
        let field = |k: &str| v.get(k).and_then(|b| b.as_str()).map(str::to_string);
        Some((field("pool")?, field("body")?))
    });
    let Some((pool, b64)) = parsed else {
        return json(
            StatusCode::BAD_REQUEST,
            r#"{"error":"expected {\"pool\": \"<address>\", \"body\": \"<base64 BOC>\"}"}"#.into(),
        );
    };
    // 1. Every check, before the request may take a place in the queue (RL14).
    let relayer = r.clone();
    let checked = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        relayer.check(&pool, &b64)
    })
    .await;
    let c = match checked {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return refused(e),
        Err(_) => return json(StatusCode::INTERNAL_SERVER_ERROR, r#"{"error":"internal"}"#.into()),
    };
    // 2. A place in the queue, then the send turn in arrival order. If the client goes away
    // while waiting, both guards drop here and nothing is sent (RL17).
    let queued = match r.enqueue(&c) {
        Ok(q) => q,
        Err(e) => return refused(e),
    };
    let turn = r.send_turn.clone().lock_owned().await;
    // 3. The blocking send owns the turn: it is released only when the send is over, even if
    // this request is dropped meanwhile (RL16).
    let relayer = r.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        let _queued = queued;
        relayer.send_in_turn(&c)
    })
    .await;
    match outcome {
        Ok(Ok(())) => json(StatusCode::ACCEPTED, r#"{"status":"sent"}"#.into()),
        Ok(Err(e)) => refused(e),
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
