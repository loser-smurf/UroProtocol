//! Indexer snapshot (step 11): the whole deposit list and spent list of one pool as JSON.
//! The indexer writes it with [`to_json`], the client reads it with [`from_json`] and then checks
//! it against the contract like any other source (threat model IX1, IX10, IX11).
//!
//! ```json
//! {"format":"tonpool-snapshot-v1","pool":"0:<64 hex>",
//!  "deposits":[{"commitment":"0x<64 hex>","utime":1795428955,"depositor":"0:<64 hex>"}],
//!  "spent":["0x<64 hex>"]}
//! ```
//!
//! Deposits are in leaf order. Parsing is strict: unknown fields, a wrong format tag, another
//! pool, non-canonical field elements or repeated spent hashes are errors.
//!
//! The indexer serves a **bundle** of every canonical pool in one document (spec §25), so a
//! single request, the same for every user, covers all pools and shows nothing about which one
//! the user looks at:
//!
//! ```json
//! {"format":"tonpool-snapshot-v2","pools":[{"pool":"0:<64 hex>","deposits":[],"spent":[]}]}
//! ```
//!
//! A bundle is read only as a whole: any bad entry, a repeated pool or more entries than there
//! are canonical pools rejects all of it.

use common::field::{from_hex, to_be_bytes, to_hex};
use common::note::TonAddress;
use common::ton_address::{parse_address, to_raw};
use serde::{Deserialize, Serialize};

use crate::Error as CliError;
use crate::history::{Deposit, History};
use crate::pool::DENOMINATIONS;

/// Format tag of one pool's lists (also the form the web worker passes around).
pub const FORMAT: &str = "tonpool-snapshot-v1";
/// Format tag of the indexer's bundle of every pool.
pub const BUNDLE_FORMAT: &str = "tonpool-snapshot-v2";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    format: String,
    pool: String,
    deposits: Vec<WireDeposit>,
    spent: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireBundle {
    format: String,
    pools: Vec<WirePool>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WirePool {
    pool: String,
    deposits: Vec<WireDeposit>,
    spent: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireDeposit {
    commitment: String,
    utime: u64,
    depositor: Option<String>,
}

fn wire_pool(pool: &TonAddress, history: &History) -> WirePool {
    WirePool {
        pool: to_raw(pool),
        deposits: history
            .deposits
            .iter()
            .map(|d| WireDeposit {
                commitment: to_hex(&d.commitment),
                utime: d.utime,
                depositor: d.depositor.as_ref().map(to_raw),
            })
            .collect(),
        spent: history.spent.iter().map(to_hex).collect(),
    }
}

/// The snapshot of `pool` with these lists.
pub fn to_json(pool: &TonAddress, history: &History) -> String {
    let p = wire_pool(pool, history);
    let wire = Wire { format: FORMAT.into(), pool: p.pool, deposits: p.deposits, spent: p.spent };
    serde_json::to_string(&wire).expect("snapshot serializes")
}

/// The bundle of these pools' lists, in this order.
pub fn bundle_to_json(pools: &[(TonAddress, History)]) -> String {
    let wire =
        WireBundle { format: BUNDLE_FORMAT.into(), pools: pools.iter().map(|(pool, h)| wire_pool(pool, h)).collect() };
    serde_json::to_string(&wire).expect("snapshot serializes")
}

fn bad(what: &str) -> CliError {
    CliError::new(format!("indexer snapshot: {what}"))
}

/// Reads a snapshot that must be for `pool`.
pub fn from_json(text: &str, pool: &TonAddress) -> Result<History, CliError> {
    let wire: Wire = serde_json::from_str(text).map_err(|_| bad("not a valid snapshot"))?;
    if wire.format != FORMAT {
        return Err(bad("unknown format"));
    }
    let (named, history) = parse_pool(WirePool { pool: wire.pool, deposits: wire.deposits, spent: wire.spent })?;
    if named != *pool {
        return Err(bad("it is for another pool"));
    }
    Ok(history)
}

/// Reads the indexer's bundle and returns the lists of `pool`. Every entry is parsed strictly,
/// not only the one asked for: a bundle with any bad entry is not used at all.
pub fn from_bundle_json(text: &str, pool: &TonAddress) -> Result<History, CliError> {
    let wire: WireBundle = serde_json::from_str(text).map_err(|_| bad("not a valid snapshot"))?;
    if wire.format != BUNDLE_FORMAT {
        return Err(bad("unknown format"));
    }
    if wire.pools.len() > DENOMINATIONS.len() {
        return Err(bad("more pools than this client knows"));
    }
    let mut seen = std::collections::HashSet::with_capacity(wire.pools.len());
    let mut mine = None;
    for p in wire.pools {
        let (named, history) = parse_pool(p)?;
        if !seen.insert(to_raw(&named)) {
            return Err(bad("a pool is listed twice"));
        }
        if named == *pool {
            mine = Some(history);
        }
    }
    mine.ok_or_else(|| bad("it does not list this pool"))
}

fn parse_pool(wire: WirePool) -> Result<(TonAddress, History), CliError> {
    let named = parse_address(&wire.pool).map_err(|_| bad("bad pool address"))?.address;
    let mut deposits = Vec::with_capacity(wire.deposits.len());
    for (i, d) in wire.deposits.iter().enumerate() {
        let commitment =
            from_hex(&d.commitment).map_err(|_| bad(&format!("deposit {i}: not a canonical field element")))?;
        let depositor = match &d.depositor {
            None => None,
            Some(a) => Some(parse_address(a).map_err(|_| bad(&format!("deposit {i}: bad depositor")))?.address),
        };
        deposits.push(Deposit { commitment, utime: d.utime, depositor });
    }
    let mut spent = Vec::with_capacity(wire.spent.len());
    let mut seen = std::collections::HashSet::with_capacity(wire.spent.len());
    for (i, h) in wire.spent.iter().enumerate() {
        let h = from_hex(h).map_err(|_| bad(&format!("spent {i}: not a canonical field element")))?;
        if !seen.insert(to_be_bytes(&h)) {
            return Err(bad("a spent hash is listed twice"));
        }
        spent.push(h);
    }
    Ok((named, History { deposits, spent }))
}
