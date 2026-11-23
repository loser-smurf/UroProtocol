//! The deposit list checked against the pool's getters (steps 9.4, 11): the leaf count
//! (`getNextIndex`), the current root (`getRoot`) and, for a list behind the pool, `isKnownRoot`.

use ark_bls12_381::Fr;
use common::merkle::MerkleTree;

use crate::Error;
use crate::history::History;
use crate::pool::DEPTH;

/// A list that matches the pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checked {
    /// Leaves whose insertion is complete (the last listed one may still be in progress).
    pub completed: usize,
    /// Root of the completed leaves: a root the pool knows.
    pub root: Fr,
    /// `root` is the pool's current `getRoot`. Only then may a proof use it: an older known
    /// root would let whoever served a shortened list recognise the withdrawal (IX2).
    pub current: bool,
}

/// Root of these leaves in the pool's tree.
pub fn root_of(leaves: &[Fr]) -> Result<Fr, Error> {
    Ok(MerkleTree::from_leaves(DEPTH, leaves).map_err(|_| Error::new("tree rebuild failed"))?.root())
}

/// Checks `history` against `next_index` and `pool_root` read from the pool. `is_known_root`
/// is asked only when the list is behind the pool (deposits after it was fetched).
pub fn check(
    history: &History,
    next_index: usize,
    pool_root: Fr,
    is_known_root: &mut dyn FnMut(&Fr) -> Result<bool, Error>,
) -> Result<Checked, Error> {
    let leaves: Vec<Fr> = history.deposits.iter().map(|d| d.commitment).collect();
    let n = leaves.len();
    let completed = if next_index == n {
        n
    } else if next_index + 1 == n {
        next_index // the last deposit's insertion is still running
    } else if next_index > n {
        // Behind the pool: still a known root. Fine for display; never used for a proof.
        let root = root_of(&leaves)?;
        if !is_known_root(&root)? {
            return Err(Error::new("rebuilt root is not known to the pool: the deposit list is wrong"));
        }
        return Ok(Checked { completed: n, root, current: false });
    } else {
        return Err(Error::new(format!("the pool has {next_index} leaves but {n} deposits were listed")));
    };
    let root = root_of(&leaves[..completed])?;
    if root != pool_root {
        return Err(Error::new("rebuilt root differs from the pool's getRoot: the deposit list is wrong"));
    }
    Ok(Checked { completed, root, current: true })
}
