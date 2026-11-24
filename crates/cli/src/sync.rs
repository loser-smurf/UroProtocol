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
use common::note::TonAddress;
pub use poolsync::history::{Deposit, History, collect};

use crate::CliError;
use crate::chain::Chain;
use crate::pool::DEPTH;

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

/// Checks `history` against the contract's getters (through `chain`).
pub fn verify(chain: &dyn Chain, pool: &TonAddress, history: History, source: Source) -> Result<PoolState, CliError> {
    let next = single(chain, pool, "getNextIndex", &[])?.as_u128()? as usize;
    let pool_root = from_be_bytes(&single(chain, pool, "getRoot", &[])?.magnitude)
        .map_err(|_| CliError::new("getRoot returned a value >= r"))?;
    let mut is_known = |root: &Fr| single(chain, pool, "isKnownRoot", &[to_be_bytes(root)])?.as_bool();
    let c = poolsync::check::check(&history, next, pool_root, &mut is_known)?;
    let History { deposits, spent } = history;
    Ok(PoolState { deposits, completed: c.completed, root: c.root, current: c.current, spent, source })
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
        .and_then(|text| crate::snapshot::from_bundle_json(&text, pool))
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
