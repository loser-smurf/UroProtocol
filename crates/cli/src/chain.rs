//! Chain access behind a small trait: the real one talks to toncenter v2 (testnet), tests use a
//! fake. Every request is about the pool as a whole (all its transactions, its getters); nothing
//! names a note, a commitment or a nullifier (spec §13, threat model CL9).

use std::time::Duration;

use common::note::TonAddress;
use common::ton_address::{base64_decode, parse_address, to_raw};
use common::ton_cell::{Cell, parse_boc};
use serde_json::Value;

use crate::CliError;

/// A message as the client needs it.
#[derive(Clone, Debug)]
pub struct Msg {
    /// Sender (`None` for external messages).
    pub source: Option<TonAddress>,
    /// Destination (`None` for external-out messages, e.g. logs).
    pub destination: Option<TonAddress>,
    /// Body, if it is a raw BOC that parses. Text comments and unparsable bodies are `None`.
    pub body: Option<Cell>,
}

/// A transaction of the pool.
#[derive(Clone, Debug)]
pub struct Tx {
    /// Logical time.
    pub lt: u64,
    /// Unix time.
    pub utime: u64,
    /// Inbound message.
    pub in_msg: Option<Msg>,
    /// Outbound messages.
    pub out_msgs: Vec<Msg>,
}

/// An integer from a get-method's stack (up to 256 bits, with sign).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Num {
    /// Sign.
    pub negative: bool,
    /// Magnitude, big-endian.
    pub magnitude: [u8; 32],
}

impl Num {
    /// Non-negative value that fits in a `u128`.
    pub fn as_u128(&self) -> Result<u128, CliError> {
        if self.negative || self.magnitude[..16].iter().any(|&b| b != 0) {
            return Err(CliError::new("get-method returned an out-of-range number"));
        }
        Ok(u128::from_be_bytes(self.magnitude[16..].try_into().expect("16 bytes")))
    }

    /// TVM boolean: -1 true, 0 false, anything else is an error.
    pub fn as_bool(&self) -> Result<bool, CliError> {
        let one = self.magnitude[..31].iter().all(|&b| b == 0) && self.magnitude[31] == 1;
        let zero = self.magnitude.iter().all(|&b| b == 0);
        match (self.negative, one, zero) {
            (true, true, _) => Ok(true),
            (_, _, true) => Ok(false),
            _ => Err(CliError::new("get-method returned a non-boolean")),
        }
    }

    /// Parses `0x…`, `-0x…` or decimal.
    pub fn parse(s: &str) -> Result<Num, CliError> {
        let bad = || CliError::new("get-method returned a malformed number");
        let (negative, rest) = match s.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, s),
        };
        let mut magnitude = [0u8; 32];
        if let Some(hex) = rest.strip_prefix("0x") {
            if hex.is_empty() || hex.len() > 64 {
                return Err(bad());
            }
            let padded = format!("{hex:0>64}");
            for i in 0..32 {
                magnitude[i] = u8::from_str_radix(&padded[2 * i..2 * i + 2], 16).map_err(|_| bad())?;
            }
        } else {
            if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
                return Err(bad());
            }
            for d in rest.bytes() {
                let mut carry = u32::from(d - b'0');
                for byte in magnitude.iter_mut().rev() {
                    let v = u32::from(*byte) * 10 + carry;
                    *byte = v as u8;
                    carry = v >> 8;
                }
                if carry != 0 {
                    return Err(bad());
                }
            }
        }
        Ok(Num { negative, magnitude })
    }
}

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
    let url = url.trim_end_matches('/');
    let bad = || CliError::new("TONPOOL_INDEXER must be an https:// URL, or http:// to localhost / 127.0.0.1 / [::1]");
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if let Some(r) = url.strip_prefix("http://") {
        let host = r.split('/').next().unwrap_or("");
        let host = match host.rsplit_once(':') {
            Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => h,
            _ => host,
        };
        if !matches!(host, "localhost" | "127.0.0.1" | "[::1]") {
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

fn parse_addr_field(v: &Value) -> Result<Option<TonAddress>, CliError> {
    match v.as_str() {
        None | Some("") => Ok(None),
        Some(s) => parse_address(s)
            .map(|p| Some(p.address))
            .map_err(|e| CliError::new(format!("toncenter returned a bad address: {e}"))),
    }
}

fn parse_msg(v: &Value) -> Result<Msg, CliError> {
    let body = match (v["msg_data"]["@type"].as_str(), v["msg_data"]["body"].as_str()) {
        (Some("msg.dataRaw"), Some(b64)) => base64_decode(b64).and_then(|b| parse_boc(&b).ok()),
        _ => None,
    };
    Ok(Msg { source: parse_addr_field(&v["source"])?, destination: parse_addr_field(&v["destination"])?, body })
}

/// Parses one toncenter `ext.transaction`.
pub fn parse_tx(v: &Value) -> Result<Tx, CliError> {
    let bad = || CliError::new("toncenter returned a malformed transaction");
    let lt = v["transaction_id"]["lt"].as_str().and_then(|s| s.parse().ok()).ok_or_else(bad)?;
    let utime = v["utime"].as_u64().ok_or_else(bad)?;
    let in_msg = if v["in_msg"].is_object() { Some(parse_msg(&v["in_msg"])?) } else { None };
    let out_msgs = v["out_msgs"].as_array().ok_or_else(bad)?.iter().map(parse_msg).collect::<Result<_, _>>()?;
    Ok(Tx { lt, utime, in_msg, out_msgs })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_from_toncenter() {
        let root = Num::parse("0x20d28a5b7104db7da640ad27394f71cb2731e524d3a316e45cdddd5d50beae74").unwrap();
        assert_eq!(root.magnitude[0], 0x20);
        assert_eq!(Num::parse("0x3b9aca00").unwrap().as_u128().unwrap(), 1_000_000_000);
        assert_eq!(Num::parse("1000000000").unwrap().as_u128().unwrap(), 1_000_000_000);
        assert!(Num::parse("-0x1").unwrap().as_bool().unwrap());
        assert!(!Num::parse("0x0").unwrap().as_bool().unwrap());
        assert!(Num::parse("0x2").unwrap().as_bool().is_err());
        assert!(Num::parse("-0x1").unwrap().as_u128().is_err());
        for bad in ["", "0x", "0xzz", "12a", &format!("0x{}", "f".repeat(65))] {
            assert!(Num::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn transaction_from_toncenter() {
        // Shape of a real testnet transaction of the pool: a text-comment transfer, bounced.
        let v: Value = serde_json::from_str(
            r#"{"@type":"ext.transaction","utime":1795414792,
            "transaction_id":{"@type":"internal.transactionId","lt":"111579566000003","hash":"x"},
            "in_msg":{"source":"EQCxEal2I247XpkKJQQGCYvmDqfBokLNQFWndLEG2rlo5yfJ",
                "destination":"EQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoVgL","value":"1000000",
                "msg_data":{"@type":"msg.dataText","text":"R2V0"}},
            "out_msgs":[{"source":"EQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoVgL",
                "destination":"EQCxEal2I247XpkKJQQGCYvmDqfBokLNQFWndLEG2rlo5yfJ","value":"839599",
                "msg_data":{"@type":"msg.dataRaw",
                "body":"te6cckEBAQEAJgAASP////8AAAAAR2V0IDMwMCB0ZXN0bmV0IFRPTiB8IFRHOiBAdCV7ZnM=","init_state":""}}]}"#,
        )
        .unwrap();
        let tx = parse_tx(&v).unwrap();
        assert_eq!((tx.lt, tx.utime), (111_579_566_000_003, 1_795_414_792));
        assert!(tx.in_msg.as_ref().unwrap().body.is_none()); // text comment
        let pool = parse_address("EQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoVgL").unwrap().address;
        assert_eq!(tx.in_msg.unwrap().destination, Some(pool));
        let bounce = tx.out_msgs[0].body.as_ref().unwrap();
        assert_eq!(bounce.parser().uint(32).unwrap(), 0xffff_ffff);
    }
}
