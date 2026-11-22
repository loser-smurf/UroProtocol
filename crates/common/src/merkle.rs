//! Merkle tree over Poseidon `node` hashes.
//!
//! - [`IncrementalMerkleTree`] is the reference for the on-chain tree: it keeps only
//!   `filled_subtrees`, the precomputed `zeros` and a ring buffer of recent roots, so
//!   each insertion costs exactly `depth` hashes regardless of the number of leaves.
//! - [`MerkleTree`] holds every leaf and produces authentication paths. Clients build
//!   it from the full deposit list (never by asking for one leaf's path).
//!
//! Leaves are filled left to right. The empty leaf is [`ZERO_LEAF`] = 0; an empty
//! subtree of height `h` hashes to `zeros[h]`, with `zeros[h + 1] = node(zeros[h], zeros[h])`.

use ark_bls12_381::Fr;

use crate::poseidon::node;

/// Value of an empty leaf. Nobody knows `(nullifier, secret)` with
/// `commitment(nullifier, secret) = 0` (that would be a Poseidon preimage).
pub const ZERO_LEAF: Fr = ark_ff::MontFp!("0");

/// Largest supported depth. Leaf indices are `u64`; 32 keeps `2^depth` far from overflow
/// and is above any depth considered for the pool.
pub const MAX_DEPTH: usize = 32;

/// Merkle errors. Carry no leaf or path data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MerkleError {
    /// Depth is 0 or above [`MAX_DEPTH`].
    InvalidDepth,
    /// Root history size is 0.
    InvalidHistorySize,
    /// All `2^depth` leaves are used.
    TreeFull,
    /// More leaves supplied than the tree can hold.
    TooManyLeaves,
    /// Leaf index is not below the number of inserted leaves.
    IndexOutOfRange,
    /// Path length does not equal the tree depth.
    WrongPathLength,
}

impl core::fmt::Display for MerkleError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::InvalidDepth => "invalid tree depth",
            Self::InvalidHistorySize => "invalid root history size",
            Self::TreeFull => "merkle tree is full",
            Self::TooManyLeaves => "too many leaves for tree depth",
            Self::IndexOutOfRange => "leaf index out of range",
            Self::WrongPathLength => "path length does not match tree depth",
        })
    }
}

impl std::error::Error for MerkleError {}

fn check_depth(depth: usize) -> Result<(), MerkleError> {
    if depth == 0 || depth > MAX_DEPTH {
        return Err(MerkleError::InvalidDepth);
    }
    Ok(())
}

fn capacity(depth: usize) -> u64 {
    1u64 << depth
}

/// `zeros[h]` for `h = 0..=depth`: the root of an empty subtree of height `h`.
/// `zeros[depth]` is the root of the empty tree.
pub fn zeros(depth: usize) -> Result<Vec<Fr>, MerkleError> {
    check_depth(depth)?;
    let mut z = Vec::with_capacity(depth + 1);
    z.push(ZERO_LEAF);
    for h in 0..depth {
        z.push(node(z[h], z[h]));
    }
    Ok(z)
}

/// Reference model of the on-chain incremental tree.
#[derive(Debug, Clone)]
pub struct IncrementalMerkleTree {
    depth: usize,
    zeros: Vec<Fr>,
    /// `filled_subtrees[h]`: the last completed left subtree of height `h` on the
    /// insertion frontier (or `zeros[h]` if none yet).
    filled_subtrees: Vec<Fr>,
    /// Ring buffer of recent roots; `None` marks a slot never written.
    roots: Vec<Option<Fr>>,
    current_root_index: usize,
    next_index: u64,
}

impl IncrementalMerkleTree {
    /// Empty tree. The empty root is the first entry of the root history.
    pub fn new(depth: usize, root_history_size: usize) -> Result<Self, MerkleError> {
        let zeros = zeros(depth)?;
        if root_history_size == 0 {
            return Err(MerkleError::InvalidHistorySize);
        }
        let mut roots = vec![None; root_history_size];
        roots[0] = Some(zeros[depth]);
        Ok(Self { depth, filled_subtrees: zeros[..depth].to_vec(), zeros, roots, current_root_index: 0, next_index: 0 })
    }

    /// Appends `leaf`; returns its index. On error the tree is unchanged.
    pub fn insert(&mut self, leaf: Fr) -> Result<u64, MerkleError> {
        let index = self.next_index;
        if index >= capacity(self.depth) {
            return Err(MerkleError::TreeFull);
        }
        let mut current = leaf;
        let mut filled = self.filled_subtrees.clone();
        for (h, slot) in filled.iter_mut().enumerate() {
            current = if (index >> h) & 1 == 0 {
                // Current node is a left child; its right sibling is still empty.
                *slot = current;
                node(current, self.zeros[h])
            } else {
                node(*slot, current)
            };
        }
        // Commit all state only after every hash is computed.
        self.filled_subtrees = filled;
        self.current_root_index = (self.current_root_index + 1) % self.roots.len();
        self.roots[self.current_root_index] = Some(current);
        self.next_index = index + 1;
        Ok(index)
    }

    /// Latest root.
    pub fn root(&self) -> Fr {
        self.roots[self.current_root_index].expect("current root slot is always written")
    }

    /// Whether `root` is in the recent-roots history.
    pub fn is_known_root(&self, root: &Fr) -> bool {
        self.roots.iter().any(|r| r.as_ref() == Some(root))
    }

    /// Tree depth.
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// Number of inserted leaves (= index of the next leaf).
    pub fn next_index(&self) -> u64 {
        self.next_index
    }

    /// Frontier, `filled_subtrees[h]` for `h < depth`.
    pub fn filled_subtrees(&self) -> &[Fr] {
        &self.filled_subtrees
    }

    /// `zeros[h]` for `h = 0..=depth`.
    pub fn zeros(&self) -> &[Fr] {
        &self.zeros
    }

    /// Raw ring buffer and the index of the current root.
    pub fn root_history(&self) -> (&[Option<Fr>], usize) {
        (&self.roots, self.current_root_index)
    }
}

/// Authentication path for one leaf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MerklePath {
    /// Leaf index; bit `h` is 0 if the node at height `h` is a left child.
    pub index: u64,
    /// Sibling at each height, from the leaf level up. Length = depth.
    pub siblings: Vec<Fr>,
}

impl MerklePath {
    /// Path bits, leaf level first (`true` = current node is a right child).
    pub fn bits(&self) -> Vec<bool> {
        (0..self.siblings.len()).map(|h| (self.index >> h) & 1 == 1).collect()
    }

    /// Root obtained by hashing `leaf` up the path.
    pub fn compute_root(&self, leaf: Fr) -> Fr {
        let mut current = leaf;
        for (h, sibling) in self.siblings.iter().enumerate() {
            current = if (self.index >> h) & 1 == 0 { node(current, *sibling) } else { node(*sibling, current) };
        }
        current
    }

    /// Whether `leaf` at this path hashes to `root`. Also rejects an index that does not
    /// fit in the path length, so one leaf cannot be claimed at two indices.
    pub fn verify(&self, leaf: Fr, root: Fr, depth: usize) -> bool {
        self.siblings.len() == depth
            && depth <= MAX_DEPTH
            && self.index < capacity(depth)
            && self.compute_root(leaf) == root
    }
}

/// Full tree: all levels of the filled prefix, for computing paths.
#[derive(Debug, Clone)]
pub struct MerkleTree {
    depth: usize,
    zeros: Vec<Fr>,
    /// `levels[h]` holds the non-empty prefix of level `h` (level 0 = leaves).
    levels: Vec<Vec<Fr>>,
}

impl MerkleTree {
    /// Builds the tree from leaves in insertion order.
    pub fn from_leaves(depth: usize, leaves: &[Fr]) -> Result<Self, MerkleError> {
        let zeros = zeros(depth)?;
        if leaves.len() as u64 > capacity(depth) {
            return Err(MerkleError::TooManyLeaves);
        }
        let mut levels = Vec::with_capacity(depth + 1);
        levels.push(leaves.to_vec());
        for h in 0..depth {
            let below = &levels[h];
            let above: Vec<Fr> =
                below.chunks(2).map(|pair| node(pair[0], pair.get(1).copied().unwrap_or(zeros[h]))).collect();
            levels.push(above);
        }
        Ok(Self { depth, zeros, levels })
    }

    /// Current root.
    pub fn root(&self) -> Fr {
        self.levels[self.depth].first().copied().unwrap_or(self.zeros[self.depth])
    }

    /// Number of leaves.
    pub fn len(&self) -> u64 {
        self.levels[0].len() as u64
    }

    /// Whether the tree has no leaves.
    pub fn is_empty(&self) -> bool {
        self.levels[0].is_empty()
    }

    /// Path for the leaf at `index`.
    pub fn path(&self, index: u64) -> Result<MerklePath, MerkleError> {
        if index >= self.len() {
            return Err(MerkleError::IndexOutOfRange);
        }
        let siblings = (0..self.depth)
            .map(|h| {
                let sibling = usize::try_from((index >> h) ^ 1).expect("index < 2^32");
                self.levels[h].get(sibling).copied().unwrap_or(self.zeros[h])
            })
            .collect();
        Ok(MerklePath { index, siblings })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ark_ff::PrimeField;
    use proptest::prelude::*;

    fn leaf(i: u64) -> Fr {
        // Arbitrary distinct non-zero leaves.
        Fr::from(i + 1) * Fr::from(0x1234_5678_9abc_def1u64)
    }

    #[test]
    fn invalid_params() {
        assert_eq!(IncrementalMerkleTree::new(0, 1).unwrap_err(), MerkleError::InvalidDepth);
        assert_eq!(IncrementalMerkleTree::new(33, 1).unwrap_err(), MerkleError::InvalidDepth);
        assert_eq!(IncrementalMerkleTree::new(4, 0).unwrap_err(), MerkleError::InvalidHistorySize);
        assert_eq!(MerkleTree::from_leaves(0, &[]).unwrap_err(), MerkleError::InvalidDepth);
        assert!(IncrementalMerkleTree::new(MAX_DEPTH, 1).is_ok());
    }

    #[test]
    fn empty_root_is_zeros_top() {
        let z = zeros(3).unwrap();
        assert_eq!(z[0], ZERO_LEAF);
        assert_eq!(z[3], node(node(node(ZERO_LEAF, ZERO_LEAF), z[1]), z[2]));
        let t = IncrementalMerkleTree::new(3, 4).unwrap();
        assert_eq!(t.root(), z[3]);
        assert!(t.is_known_root(&z[3]));
        assert_eq!(MerkleTree::from_leaves(3, &[]).unwrap().root(), z[3]);
    }

    /// Depth-2 tree written out by hand.
    #[test]
    fn depth_two_by_hand() {
        let (a, b, c) = (leaf(0), leaf(1), leaf(2));
        let z = zeros(2).unwrap();
        let mut t = IncrementalMerkleTree::new(2, 10).unwrap();
        assert_eq!(t.insert(a).unwrap(), 0);
        assert_eq!(t.root(), node(node(a, z[0]), z[1]));
        t.insert(b).unwrap();
        assert_eq!(t.root(), node(node(a, b), z[1]));
        t.insert(c).unwrap();
        assert_eq!(t.root(), node(node(a, b), node(c, z[0])));

        let full = MerkleTree::from_leaves(2, &[a, b, c]).unwrap();
        let p = full.path(2).unwrap();
        assert_eq!(p.siblings, vec![z[0], node(a, b)]);
        assert_eq!(p.bits(), vec![false, true]);
        assert!(p.verify(c, t.root(), 2));
    }

    #[test]
    fn full_tree_rejects_insert_without_change() {
        let mut t = IncrementalMerkleTree::new(2, 3).unwrap();
        for i in 0..4 {
            assert_eq!(t.insert(leaf(i)).unwrap(), i);
        }
        let before = (t.root(), t.filled_subtrees().to_vec(), t.next_index());
        let history: Vec<_> = t.root_history().0.to_vec();
        assert_eq!(t.insert(leaf(99)), Err(MerkleError::TreeFull));
        assert_eq!((t.root(), t.filled_subtrees().to_vec(), t.next_index()), before);
        assert_eq!(t.root_history().0.to_vec(), history);
        assert_eq!(
            MerkleTree::from_leaves(2, &(0..5).map(leaf).collect::<Vec<_>>()).unwrap_err(),
            MerkleError::TooManyLeaves
        );
    }

    #[test]
    fn root_history_evicts_oldest() {
        let size = 3;
        let mut t = IncrementalMerkleTree::new(4, size).unwrap();
        let mut roots = vec![t.root()];
        for i in 0..6 {
            t.insert(leaf(i)).unwrap();
            roots.push(t.root());
        }
        // Only the last `size` roots are known.
        for (k, r) in roots.iter().enumerate() {
            assert_eq!(t.is_known_root(r), k + size >= roots.len(), "root #{k}");
        }
        assert!(!t.is_known_root(&Fr::from(0u64)), "zero is never a known root");
        assert!(!t.is_known_root(&leaf(0)));
    }

    #[test]
    fn path_out_of_range() {
        let tree = MerkleTree::from_leaves(3, &[leaf(0), leaf(1)]).unwrap();
        assert_eq!(tree.path(2), Err(MerkleError::IndexOutOfRange));
        assert_eq!(tree.path(u64::MAX), Err(MerkleError::IndexOutOfRange));
    }

    #[test]
    fn verify_rejects_wrong_depth_and_index_overflow() {
        let leaves: Vec<Fr> = (0..3).map(leaf).collect();
        let tree = MerkleTree::from_leaves(3, &leaves).unwrap();
        let p = tree.path(1).unwrap();
        assert!(p.verify(leaves[1], tree.root(), 3));
        assert!(!p.verify(leaves[1], tree.root(), 2));
        assert!(!p.verify(leaves[1], tree.root(), 4));
        // Same path bits but index has an extra high bit: must not verify.
        let aliased = MerklePath { index: p.index + (1 << 3), siblings: p.siblings.clone() };
        assert_eq!(aliased.compute_root(leaves[1]), tree.root());
        assert!(!aliased.verify(leaves[1], tree.root(), 3));
    }

    fn arb_fr() -> impl Strategy<Value = Fr> {
        any::<[u8; 32]>().prop_map(|b| Fr::from_be_bytes_mod_order(&b))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        /// The incremental tree and the full tree agree after every insertion, and every
        /// path verifies against the current root.
        #[test]
        fn incremental_matches_full(
            depth in 1usize..=5,
            leaves in prop::collection::vec(arb_fr(), 0..=32),
        ) {
            let n = leaves.len().min(1 << depth);
            let mut inc = IncrementalMerkleTree::new(depth, 4).unwrap();
            for (i, l) in leaves[..n].iter().enumerate() {
                prop_assert_eq!(inc.insert(*l).unwrap(), i as u64);
                let full = MerkleTree::from_leaves(depth, &leaves[..=i]).unwrap();
                prop_assert_eq!(inc.root(), full.root());
                for (j, leaf) in leaves[..=i].iter().enumerate() {
                    let p = full.path(j as u64).unwrap();
                    prop_assert!(p.verify(*leaf, full.root(), depth));
                }
            }
        }

        /// Any single change to the leaf, a sibling or a path bit breaks verification.
        #[test]
        fn tampered_paths_fail(
            leaves in prop::collection::vec(arb_fr(), 1..=16),
            pick in any::<prop::sample::Index>(),
            level in 0usize..4,
            delta in arb_fr(),
        ) {
            prop_assume!(delta != Fr::from(0u64));
            let depth = 4;
            let tree = MerkleTree::from_leaves(depth, &leaves).unwrap();
            let i = pick.index(leaves.len());
            let path = tree.path(i as u64).unwrap();
            let root = tree.root();
            prop_assert!(path.verify(leaves[i], root, depth));

            prop_assert!(!path.verify(leaves[i] + delta, root, depth), "wrong leaf");

            let mut bad = path.clone();
            bad.siblings[level] += delta;
            prop_assert!(!bad.verify(leaves[i], root, depth), "wrong sibling");

            let mut flipped = path.clone();
            flipped.index ^= 1 << level;
            // Flipping a bit is only harmless if both children at that level are equal,
            // which for distinct random leaves happens with negligible probability.
            let same = flipped.compute_root(leaves[i]) == root;
            prop_assert!(!same || path.siblings[level] == path.compute_partial(leaves[i], level));

            let mut swapped = path.clone();
            swapped.siblings.swap(level, (level + 1) % depth);
            if swapped.siblings != path.siblings {
                prop_assert!(!swapped.verify(leaves[i], root, depth), "swapped siblings");
            }
        }
    }

    impl MerklePath {
        /// Node value at height `h` on the way up (test helper).
        fn compute_partial(&self, leaf: Fr, h: usize) -> Fr {
            MerklePath { index: self.index, siblings: self.siblings[..h].to_vec() }.compute_root(leaf)
        }
    }
}
