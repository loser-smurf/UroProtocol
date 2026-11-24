//! Chain access behind a small trait: the real one talks to toncenter v2 (testnet), tests use a
//! fake. Every request is about the pool as a whole (all its transactions, its getters); nothing
//! names a note, a commitment or a nullifier (spec §13, threat model CL9).

use std::time::Duration;

use common::note::TonAddress;
use common::ton_address::to_raw;
use serde_json::Value;

use crate::CliError;
pub use poolsync::tx::{Msg, Num, Tx, parse_tx};

/// What the client asks the chain.
pub trait Chain {
    /// Every transaction of `account`, oldest first.
    fn transactions(&self, account: &TonAddress) -> Result<Vec<Tx>, CliError>;
    /// Runs a get-method with integer arguments (256-bit big-endian, non-negative).
    fn get_method(&self, account: &TonAddress, method: &str, args: &[[u8; 32]]) -> Result<Vec<Num>, CliError>;
    /// The indexer's snapshot as text, if this chain has an indexer (step 11). `sync` checks it
    /// against the getters above and falls back to [`Chain::transactions`] on any problem.
    fn snapshot(&self) -> Option<Result<String, CliError>> {
        None
    }
}

/// Largest snapshot the client reads (threat model IX10). A full depth-20 tree is about
/// 2^20 deposits of ~200 bytes each in JSON.
pub const MAX_SNAPSHOT_BYTES: u64 = 256 * 1024 * 1024;

/// Accepts `https://…`, or `http://` only to this machine (a local indexer or a tunnel):
/// anything else on plain HTTP shows a network observer that the user syncs the pool and lets
/// it swap the data (threat model IX12).
pub fn check_indexer_url(url: &str) -> Result<String, CliError> {
    check_service_url(url, "TONPOOL_INDEXER")
}

/// The same rule for any service URL (indexer, relayer); `what` names the setting in errors.
pub fn check_service_url(url: &str, what: &str) -> Result<String, CliError> {
    let url = url.trim_end_matches('/');
    let bad = || CliError::new(format!("{what} must be an https:// URL, or http:// to localhost / 127.0.0.1 / [::1]"));
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if let Some(r) = url.strip_prefix("http://") {
        let host = r.split('/').next().unwrap_or("");
        let host = match host.rsplit_once(':') {
            Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => h,
            _ => host,
        };
        // .onion: Tor carries and encrypts the connection (use torsocks for the CLI).
        if !matches!(host, "localhost" | "127.0.0.1" | "[::1]") && !host.ends_with(".onion") {
            return Err(bad());
        }
        r
    } else {
        return Err(bad());
    };
    if rest.is_empty() || rest.starts_with('/') || rest.contains(['?', '#', '@', ' ']) {
        return Err(bad());
    }
    Ok(url.to_string())
}

/// HTTP client of the indexer: one request, `GET <url>/v1/snapshot`, the same for every user
/// and every pool question (threat model IX6). No key, no cookies.
pub struct IndexerClient {
    url: String,
    max_bytes: u64,
    agent: ureq::Agent,
}

impl IndexerClient {
    /// `url` checked by [`check_indexer_url`].
    pub fn new(url: &str) -> Result<Self, CliError> {
        Self::with_limit(url, MAX_SNAPSHOT_BYTES)
    }

    /// With another size limit (tests).
    pub fn with_limit(url: &str, max_bytes: u64) -> Result<Self, CliError> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(120)))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        Ok(IndexerClient { url: check_indexer_url(url)?, max_bytes, agent })
    }

    /// The snapshot text.
    pub fn fetch(&self) -> Result<String, CliError> {
        let mut resp = self
            .agent
            .get(format!("{}/v1/snapshot", self.url))
            .call()
            .map_err(|e| CliError::new(format!("indexer unreachable: {e}")))?;
        let status = resp.status().as_u16();
        if status != 200 {
            return Err(CliError::new(format!("indexer answered HTTP {status}")));
        }
        resp.body_mut()
            .with_config()
            .limit(self.max_bytes)
            .read_to_string()
            .map_err(|e| CliError::new(format!("indexer snapshot unreadable or too large: {e}")))
    }
}

/// The lists from an indexer, everything else (getters, the fallback history) from `chain`.
pub struct WithIndexer<C: Chain> {
    /// Public API: getters, and the full history when the snapshot is dropped.
    pub chain: C,
    /// The indexer.
    pub indexer: IndexerClient,
}

impl<C: Chain> Chain for WithIndexer<C> {
    fn transactions(&self, account: &TonAddress) -> Result<Vec<Tx>, CliError> {
        self.chain.transactions(account)
    }

    fn get_method(&self, account: &TonAddress, method: &str, args: &[[u8; 32]]) -> Result<Vec<Num>, CliError> {
        self.chain.get_method(account, method, args)
    }

    fn snapshot(&self) -> Option<Result<String, CliError>> {
        Some(self.indexer.fetch())
    }
}

/// toncenter v2 over HTTPS (rustls).
pub struct Toncenter {
    base: String,
    key: Option<String>,
    agent: ureq::Agent,
}

impl Toncenter {
    /// `base` like `https://testnet.toncenter.com/api/v2`; `key` sent as `X-API-Key`.
    pub fn new(base: String, key: Option<String>) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .build()
            .into();
        Toncenter { base: base.trim_end_matches('/').to_string(), key, agent }
    }

    fn pause(&self) {
        // Without a key the limit is 1 request per second (docs.ton.org/api/rate-limit).
        std::thread::sleep(Duration::from_millis(if self.key.is_some() { 120 } else { 1100 }));
    }

    /// Sends a request, retries rate limits and toncenter's transient errors, returns `result`.
    fn call(&self, method: &str, query: &[(&str, String)], post: Option<&Value>) -> Result<Value, CliError> {
        let url = format!("{}/{method}", self.base);
        let mut last = String::new();
        for attempt in 0..6 {
            self.pause();
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(1500 * attempt));
            }
            let resp = match post {
                None => {
                    let mut req = self.agent.get(&url);
                    for (k, v) in query {
                        req = req.query(*k, v);
                    }
                    if let Some(key) = &self.key {
                        req = req.header("X-API-Key", key);
                    }
                    req.call()
                }
                Some(body) => {
                    let mut req = self.agent.post(&url).header("Content-Type", "application/json");
                    if let Some(key) = &self.key {
                        req = req.header("X-API-Key", key);
                    }
                    req.send(body.to_string())
                }
            };
            let mut resp = match resp {
                Ok(r) => r,
                Err(e) => {
                    last = format!("request failed: {e}");
                    continue;
                }
            };
            let status = resp.status().as_u16();
            let text = resp
                .body_mut()
                .read_to_string()
                .map_err(|e| CliError::new(format!("toncenter {method}: reading the response failed: {e}")))?;
            let json: Value = serde_json::from_str(&text)
                .map_err(|_| CliError::new(format!("toncenter {method}: HTTP {status}, not JSON")))?;
            if json["ok"] == Value::Bool(true) {
                return Ok(json["result"].clone());
            }
            let code = json["code"].as_u64().unwrap_or(u64::from(status));
            last = format!("toncenter {method}: {} (code {code})", json["error"].as_str().unwrap_or("error"));
            // 429: rate limit; 5xx: toncenter's transient "no workers available" and similar.
            if code != 429 && code < 500 {
                break;
            }
        }
        Err(CliError::new(last))
    }
}

impl Chain for Toncenter {
    fn transactions(&self, account: &TonAddress) -> Result<Vec<Tx>, CliError> {
        // Archival nodes keep the whole history; toncenter's testnet often has none free
        // (code 542). A regular node keeps only recent history: if that cuts off old deposits,
        // `sync` fails on the leaf order or the root check, so the fallback cannot go unnoticed.
        match self.transactions_from(account, true) {
            Ok(txs) => Ok(txs),
            Err(e) if e.0.contains("code 5") => self.transactions_from(account, false),
            Err(e) => Err(e),
        }
    }

    fn get_method(&self, account: &TonAddress, method: &str, args: &[[u8; 32]]) -> Result<Vec<Num>, CliError> {
        self.run_get(account, method, args)
    }
}

impl Toncenter {
    /// Account state as toncenter names it: `active`, `uninitialized` or `frozen`. Used by the
    /// relayer for the nullifier account of a withdrawal it was asked to send (it knows that
    /// nullifier anyway); the client never asks this (spec §13).
    pub fn account_state(&self, account: &TonAddress) -> Result<String, CliError> {
        let r = self.call("getAddressInformation", &[("address", to_raw(account))], None)?;
        r["state"].as_str().map(str::to_string).ok_or_else(|| CliError::new("toncenter: no account state"))
    }

    /// State and balance (nanoton) of an account. Used only by the testnet mass test
    /// (`crates/loadtest`) for its own wallets.
    pub fn account_balance(&self, account: &TonAddress) -> Result<(String, u128), CliError> {
        let r = self.call("getAddressInformation", &[("address", to_raw(account))], None)?;
        let state = r["state"].as_str().ok_or_else(|| CliError::new("toncenter: no account state"))?;
        let balance = match &r["balance"] {
            Value::String(s) => s.parse().ok(),
            Value::Number(n) => n.as_u64().map(u128::from),
            _ => None,
        }
        .ok_or_else(|| CliError::new("toncenter: no account balance"))?;
        Ok((state.to_string(), balance))
    }

    /// The code BOC of an account (`None` if it has no code: not deployed). Used to check a
    /// deployment against the pool code this build embeds.
    pub fn account_code(&self, account: &TonAddress) -> Result<Option<Vec<u8>>, CliError> {
        let r = self.call("getAddressInformation", &[("address", to_raw(account))], None)?;
        match r["code"].as_str() {
            None | Some("") => Ok(None),
            Some(b64) => common::ton_address::base64_decode(b64)
                .map(Some)
                .ok_or_else(|| CliError::new("toncenter: account code is not base64")),
        }
    }

    /// Broadcasts an external message. Used only by the testnet mass test (`crates/loadtest`);
    /// the CLI itself never sends (it hands links to the user's wallet).
    pub fn send_boc(&self, boc: &[u8]) -> Result<(), CliError> {
        let body = serde_json::json!({ "boc": common::ton_address::base64_encode(boc, false) });
        self.call("sendBoc", &[], Some(&body)).map(|_| ())
    }

    fn transactions_from(&self, account: &TonAddress, archival: bool) -> Result<Vec<Tx>, CliError> {
        const PAGE: usize = 50;
        let mut all: Vec<Tx> = Vec::new();
        let mut cursor: Option<(String, String)> = None;
        loop {
            let mut q =
                vec![("address", to_raw(account)), ("limit", PAGE.to_string()), ("archival", archival.to_string())];
            if let Some((lt, hash)) = &cursor {
                q.push(("lt", lt.clone()));
                q.push(("hash", hash.clone()));
            }
            let page = self.call("getTransactions", &q, None)?;
            let items = page.as_array().ok_or_else(|| CliError::new("toncenter: transactions are not a list"))?;
            let mut new = 0;
            for item in items {
                let tx = parse_tx(item)?;
                // A page starts with the transaction the cursor names: skip what we have.
                if all.iter().any(|t| t.lt == tx.lt) {
                    continue;
                }
                new += 1;
                all.push(tx);
            }
            let last = items.last();
            if new == 0 || items.len() < PAGE || last.is_none() {
                break;
            }
            let last = last.expect("checked");
            cursor = Some((
                last["transaction_id"]["lt"].as_str().unwrap_or_default().to_string(),
                last["transaction_id"]["hash"].as_str().unwrap_or_default().to_string(),
            ));
        }
        all.sort_by_key(|t| t.lt);
        Ok(all)
    }

    fn run_get(&self, account: &TonAddress, method: &str, args: &[[u8; 32]]) -> Result<Vec<Num>, CliError> {
        let stack: Vec<Value> = args
            .iter()
            .map(|a| {
                let mut hex = String::from("0x");
                for b in a {
                    hex.push_str(&format!("{b:02x}"));
                }
                Value::Array(vec![Value::from("num"), Value::from(hex)])
            })
            .collect();
        let body = serde_json::json!({ "address": to_raw(account), "method": method, "stack": stack });
        let result = self.call("runGetMethod", &[], Some(&body))?;
        if result["exit_code"].as_i64() != Some(0) {
            return Err(CliError::new(format!("get-method {method} failed with exit code {}", result["exit_code"])));
        }
        let stack = result["stack"].as_array().ok_or_else(|| CliError::new("toncenter: stack is not a list"))?;
        stack
            .iter()
            .map(|e| match (e[0].as_str(), e[1].as_str()) {
                (Some("num"), Some(n)) => Num::parse(n),
                _ => Err(CliError::new(format!("get-method {method} returned a non-number"))),
            })
            .collect()
    }
}
