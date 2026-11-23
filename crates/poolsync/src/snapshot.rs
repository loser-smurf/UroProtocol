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

use common::field::{from_hex, to_be_bytes, to_hex};
use common::note::TonAddress;
use common::ton_address::{parse_address, to_raw};
use serde::{Deserialize, Serialize};

use crate::Error as CliError;
use crate::history::{Deposit, History};

/// Format tag of this version.
pub const FORMAT: &str = "tonpool-snapshot-v1";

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
struct WireDeposit {
    commitment: String,
    utime: u64,
    depositor: Option<String>,
}

/// The snapshot of `pool` with these lists.
pub fn to_json(pool: &TonAddress, history: &History) -> String {
    let wire = Wire {
        format: FORMAT.into(),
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
    };
    serde_json::to_string(&wire).expect("snapshot serializes")
}

/// Reads a snapshot that must be for `pool`.
pub fn from_json(text: &str, pool: &TonAddress) -> Result<History, CliError> {
    let bad = |what: &str| CliError::new(format!("indexer snapshot: {what}"));
    let wire: Wire = serde_json::from_str(text).map_err(|_| bad("not a valid snapshot"))?;
    if wire.format != FORMAT {
        return Err(bad("unknown format"));
    }
    let named = parse_address(&wire.pool).map_err(|_| bad("bad pool address"))?.address;
    if named != *pool {
        return Err(bad("it is for another pool"));
    }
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
    Ok(History { deposits, spent })
}
