//! `sync` (steps 9.4, 11): the pool's deposit list and spent list -> the tree -> the root
//! checked against the pool's `getRoot` / `isKnownRoot`.
//!
//! Two sources give the lists ([`History`]): the pool's full transaction history through the
//! public API ([`collect`]), or an indexer snapshot ([`crate::snapshot`]). Both go through the
//! same [`verify`] against the contract's getters; the indexer is never trusted (threat model
//! IX1-IX12). Spent hashes from the history are accepted only from the nullifier address
//! computed locally for each hash (spec §13). Any mismatch is an error, never a guess.

use ark_bls12_381::Fr;
use common::field::{from_be_bytes, to_be_bytes};
use common::merkle::MerkleTree;
use common::messages::{parse_deposit_log, parse_spent_ok};
use common::note::TonAddress;
use common::ton_cell::{nullifier_address, nullifier_code};

use crate::CliError;
use crate::chain::{Chain, Tx};
use crate::pool::DEPTH;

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

/// Where the lists came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The indexer's snapshot, checked against the contract.
    Indexer,
    /// The pool's full history through the public API. `indexer_problem` says why the
    /// indexer's snapshot was not used, if one was asked for.
    Direct {
        /// Why the snapshot was dropped.
        indexer_problem: Option<String>,
    },
}

/// The pool as rebuilt and checked.
#[derive(Clone, Debug)]
pub struct PoolState {
    /// Deposits in leaf order.
    pub deposits: Vec<Deposit>,
    /// Leaves whose insertion is complete (the last one may still be in progress).
    pub completed: usize,
    /// Root of the completed leaves: a root the pool knows.
    pub root: Fr,
    /// `root` is the pool's current `getRoot`. Only then may a proof use it: an older known
    /// root would let whoever served a shortened list recognise the withdrawal (IX2).
    pub current: bool,
    /// Nullifier hashes the pool has paid out for.
    pub spent: Vec<Fr>,
    /// Where the lists came from.
    pub source: Source,
}

impl PoolState {
    /// Tree of the completed leaves.
    pub fn tree(&self) -> Result<MerkleTree, CliError> {
        let leaves: Vec<Fr> = self.deposits[..self.completed].iter().map(|d| d.commitment).collect();
        MerkleTree::from_leaves(DEPTH, &leaves).map_err(|_| CliError::new("tree rebuild failed"))
    }

    /// Leaf indices holding `commitment` (more than one only for a duplicate deposit).
    pub fn leaves_of(&self, commitment: &Fr) -> Vec<usize> {
        self.deposits.iter().enumerate().filter(|(_, d)| &d.commitment == commitment).map(|(i, _)| i).collect()
    }
}

fn root_of(leaves: &[Fr]) -> Result<Fr, CliError> {
    Ok(MerkleTree::from_leaves(DEPTH, leaves).map_err(|_| CliError::new("tree rebuild failed"))?.root())
}

fn single(
    chain: &dyn Chain,
    pool: &TonAddress,
    method: &str,
    args: &[[u8; 32]],
) -> Result<crate::chain::Num, CliError> {
    let stack = chain.get_method(pool, method, args)?;
    match stack.as_slice() {
        [n] => Ok(*n),
        _ => Err(CliError::new(format!("get-method {method} returned {} values", stack.len()))),
    }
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

/// Checks `history` against the contract's getters (through `chain`).
pub fn verify(chain: &dyn Chain, pool: &TonAddress, history: History, source: Source) -> Result<PoolState, CliError> {
    let History { deposits, spent } = history;
    let leaves: Vec<Fr> = deposits.iter().map(|d| d.commitment).collect();
    let next = single(chain, pool, "getNextIndex", &[])?.as_u128()? as usize;
    let pool_root = from_be_bytes(&single(chain, pool, "getRoot", &[])?.magnitude)
        .map_err(|_| CliError::new("getRoot returned a value >= r"))?;
    let n = leaves.len();
    let completed = if next == n {
        n
    } else if next + 1 == n {
        next // the last deposit's insertion is still running
    } else if next > n {
        // Deposits arrived after the lists were fetched (or the source is behind): ours must
        // still be a known root. Fine for display; never used for a proof (`current` false).
        let root = root_of(&leaves)?;
        let known = single(chain, pool, "isKnownRoot", &[to_be_bytes(&root)])?.as_bool()?;
        if !known {
            return Err(CliError::new("rebuilt root is not known to the pool: the deposit list is wrong"));
        }
        return Ok(PoolState { root, completed: n, current: false, deposits, spent, source });
    } else {
        return Err(CliError::new(format!("the pool has {next} leaves but {n} deposits were listed")));
    };
    let root = root_of(&leaves[..completed])?;
    if root != pool_root {
        return Err(CliError::new("rebuilt root differs from the pool's getRoot: the deposit list is wrong"));
    }
    Ok(PoolState { deposits, completed, root, current: true, spent, source })
}

/// The pool from its full history through the public API, ignoring any indexer.
pub fn sync_direct(
    chain: &dyn Chain,
    pool: &TonAddress,
    indexer_problem: Option<String>,
) -> Result<PoolState, CliError> {
    let history = collect(pool, &chain.transactions(pool)?)?;
    verify(chain, pool, history, Source::Direct { indexer_problem })
}

/// The pool from the indexer's snapshot if the chain has one, it checks out, is current and
/// lists only completed insertions; otherwise from the full history through the public API.
pub fn sync(chain: &dyn Chain, pool: &TonAddress) -> Result<PoolState, CliError> {
    let Some(snapshot) = chain.snapshot() else {
        return sync_direct(chain, pool, None);
    };
    let checked = snapshot
        .and_then(|text| crate::snapshot::from_json(&text, pool))
        .and_then(|history| verify(chain, pool, history, Source::Indexer));
    match checked {
        // Every listed deposit is confirmed by the root: a deposit whose insertion is still
        // running is not (the pool has no getter for it), so an indexer could invent one.
        Ok(state) if state.current && state.completed == state.deposits.len() => Ok(state),
        Ok(state) if state.current => sync_direct(
            chain,
            pool,
            Some("the snapshot lists an insertion in progress, which the pool cannot confirm".into()),
        ),
        Ok(_) => sync_direct(chain, pool, Some("the snapshot is behind the pool".into())),
        Err(e) => sync_direct(chain, pool, Some(e.0)),
    }
}
