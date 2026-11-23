//! Deposit and spent lists from the pool's transactions (steps 9.4, 9.5): deposit logs in leaf
//! order, and spent hashes accepted only from the nullifier address computed for each hash
//! (spec §13).

use ark_bls12_381::Fr;
use common::field::to_be_bytes;
use common::messages::{parse_deposit_log, parse_spent_ok};
use common::note::TonAddress;
use common::ton_cell::{nullifier_address, nullifier_code};

use crate::Error as CliError;
use crate::tx::Tx;

/// One deposit, by leaf index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deposit {
    /// The leaf.
    pub commitment: Fr,
    /// Time of the deposit transaction.
    pub utime: u64,
    /// Sender of the deposit message (public on chain).
    pub depositor: Option<TonAddress>,
}

/// The pool's lists, not yet checked against the contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    /// Deposits in leaf order (leaf `i` at index `i`).
    pub deposits: Vec<Deposit>,
    /// Nullifier hashes the pool has paid out for.
    pub spent: Vec<Fr>,
}

/// Deposit logs and spent hashes from the pool's transactions.
pub fn collect(pool: &TonAddress, txs: &[Tx]) -> Result<History, CliError> {
    let code = nullifier_code();
    let mut logs: Vec<(u64, Deposit)> = Vec::new();
    let mut spent: Vec<Fr> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for tx in txs {
        // Deposit logs: external-out messages of the pool. Only an accepted deposit emits one
        // (a failed transaction sends nothing but its bounce).
        for out in &tx.out_msgs {
            if out.destination.is_some() {
                continue;
            }
            let body = out
                .body
                .as_ref()
                .ok_or_else(|| CliError::new("an external message of the pool has no readable body"))?;
            let (commitment, leaf) = parse_deposit_log(body)
                .map_err(|_| CliError::new("an external message of the pool is not a deposit log"))?;
            let depositor = tx.in_msg.as_ref().and_then(|m| m.source);
            logs.push((leaf, Deposit { commitment, utime: tx.utime, depositor }));
        }
        // Spent notes: SpentOk from the nullifier contract of the hash it names.
        if let Some(m) = &tx.in_msg
            && let (Some(src), Some(body)) = (m.source, m.body.as_ref())
            && let Ok(h) = parse_spent_ok(body)
            && nullifier_address(&code, pool, &to_be_bytes(&h)) == src
            && seen.insert(to_be_bytes(&h))
        {
            spent.push(h);
        }
    }
    logs.sort_by_key(|(leaf, _)| *leaf);
    for (i, (leaf, _)) in logs.iter().enumerate() {
        if *leaf != i as u64 {
            return Err(CliError::new(format!(
                "deposit logs are not contiguous: expected leaf {i}, found {leaf} (missing or duplicated history)"
            )));
        }
    }
    Ok(History { deposits: logs.into_iter().map(|(_, d)| d).collect(), spent })
}
