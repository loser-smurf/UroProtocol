//! `sync` (step 9.4): every deposit log of the pool -> the tree -> the root checked against the
//! pool's `getRoot` / `isKnownRoot`. Also collects the spent nullifier hashes from the pool's
//! `SpentOk` transactions, each accepted only from the nullifier address computed locally for
//! its hash (step 9.5, spec §13). Any mismatch is an error, never a guess.

use ark_bls12_381::Fr;
use common::field::{from_be_bytes, to_be_bytes};
use common::merkle::MerkleTree;
use common::messages::{parse_deposit_log, parse_spent_ok};
use common::note::TonAddress;
use common::ton_cell::{nullifier_address, nullifier_code};

use crate::CliError;
use crate::chain::Chain;
use crate::pool::DEPTH;

/// One deposit, by leaf index.
#[derive(Clone, Debug)]
pub struct Deposit {
    /// The leaf.
    pub commitment: Fr,
    /// Time of the deposit transaction.
    pub utime: u64,
    /// Sender of the deposit message (public on chain).
    pub depositor: Option<TonAddress>,
}

/// The pool as rebuilt from its transactions.
#[derive(Clone, Debug)]
pub struct PoolState {
    /// Deposits in leaf order.
    pub deposits: Vec<Deposit>,
    /// Leaves whose insertion is complete (the last one may still be in progress).
    pub completed: usize,
    /// Root of the completed leaves: a root the pool knows.
    pub root: Fr,
    /// Nullifier hashes the pool has paid out for.
    pub spent: Vec<Fr>,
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

/// Rebuilds the pool from all of its transactions and checks the root against the pool.
pub fn sync(chain: &dyn Chain, pool: &TonAddress) -> Result<PoolState, CliError> {
    let code = nullifier_code();
    let txs = chain.transactions(pool)?;
    let mut logs: Vec<(u64, Deposit)> = Vec::new();
    let mut spent: Vec<Fr> = Vec::new();
    for tx in &txs {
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
            && !spent.contains(&h)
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
    let deposits: Vec<Deposit> = logs.into_iter().map(|(_, d)| d).collect();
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
        // Deposits arrived after the transactions were fetched: ours must still be a known root.
        let known = single(chain, pool, "isKnownRoot", &[to_be_bytes(&root_of(&leaves)?)])?.as_bool()?;
        if !known {
            return Err(CliError::new("rebuilt root is not known to the pool: the deposit list is wrong"));
        }
        return Ok(PoolState { root: root_of(&leaves)?, completed: n, deposits, spent });
    } else {
        return Err(CliError::new(format!("the pool has {next} leaves but {n} deposit logs were found")));
    };
    let root = root_of(&leaves[..completed])?;
    if root != pool_root {
        return Err(CliError::new("rebuilt root differs from the pool's getRoot: the deposit list is wrong"));
    }
    Ok(PoolState { deposits, completed, root, spent })
}
