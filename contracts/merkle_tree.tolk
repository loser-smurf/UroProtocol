// Incremental Merkle tree (spec.md 1a), matching crates/common/src/merkle.rs bit for bit.
//
// - Leaves fill left to right; node = H_3(left, right); empty leaf = 0.
// - `zeros` come from code (contracts/poseidon_constants.tolk), never from storage or
//   messages: whoever controls `zeros[0]` could plant an "empty" leaf with a known preimage.
// - Insertion costs exactly `depth` Poseidon hashes, independent of the number of leaves.
//   It can run in one go ([MerkleTree.insert]) or in steps over several transactions
//   ([MerkleTree.startInsert] + [MerkleTree.continueInsert], spec.md #2). Only one insertion
//   can be pending; its progress lives in storage; roots change only when it completes.
// - Roots history is a ring buffer of `historySize` roots; 0 marks a slot never written
//   and is never a known root.
//
// This module holds no funds and sends no messages (the owner sends continuations). `depth` and `historySize` are passed in
// by the owning contract, which must keep them constant for the life of the tree.

import "@contracts/poseidon"
import "@contracts/poseidon_constants"

enum MerkleErrors {
    /// All 2^depth leaves are used.
    TreeFull = 301
    /// Leaf is not a canonical field element (>= r).
    LeafNotCanonical = 302
    /// depth not in 1..=MERKLE_MAX_DEPTH, historySize not in 1..=255, or maxLevels < 1.
    BadParams = 303
    /// An insertion is already pending.
    InsertPending = 304
    /// No insertion is pending.
    NoPendingInsert = 305
}

/// Progress of an insertion that spans several steps.
struct PendingInsert {
    /// Index of the leaf being inserted.
    index: uint64
    /// Levels already hashed (0..depth-1).
    level: uint8
    /// Hash of the subtree at `level` that contains the new leaf.
    current: uint256
}

/// Values per cell in the packed chains (3 x 256 bits, next cell in ref 0).
const MERKLE_VALUES_PER_CELL = 3

struct MerkleTree {
    /// Index of the next leaf (= number of leaves inserted).
    nextIndex: uint64
    /// Slot of the current root in `roots`.
    currentRootIndex: uint8
    /// `depth` values: filledSubtrees[h] for h = 0..depth-1.
    filledSubtrees: cell
    /// `historySize` values: the roots ring buffer.
    roots: cell
    /// Insertion in progress, if any.
    pending: PendingInsert?
}

/// Packs 256-bit values, 3 per cell, chained through ref 0. `values` must be non-empty.
fun packUint256Chain(values: array<int>): cell {
    val n = values.size();
    // Start of the last chunk: the largest multiple of MERKLE_VALUES_PER_CELL below n.
    var start = (n - 1) - (n - 1) % MERKLE_VALUES_PER_CELL;
    var end = n;
    var b = beginCell();
    var i = start;
    while (i < end) {
        b.storeUint(values.get(i), 256);
        i += 1;
    }
    var chain = b.endCell();
    while (start > 0) {
        end = start;
        start -= MERKLE_VALUES_PER_CELL;
        var c = beginCell();
        var i = start;
        while (i < end) {
            c.storeUint(values.get(i), 256);
            i += 1;
        }
        chain = c.storeRef(chain).endCell();
    }
    return chain;
}

/// Reads the first `n` 256-bit values of a chain made by [packUint256Chain].
fun unpackUint256Chain(chain: cell, n: int): array<int> {
    var out: array<int> = [];
    var s = chain.beginParse();
    var i = 0;
    while (i < n) {
        if (s.remainingBitsCount() == 0) {
            s = s.loadRef().beginParse();
        }
        out.push(s.loadUint(256));
        i += 1;
    }
    return out;
}

fun checkMerkleParams(depth: int, historySize: int) {
    assert (depth >= 1 && depth <= MERKLE_MAX_DEPTH) throw MerkleErrors.BadParams;
    assert (historySize >= 1 && historySize <= 255) throw MerkleErrors.BadParams;
}

/// Empty tree. The empty root is the first entry of the history.
fun MerkleTree.create(depth: int, historySize: int): MerkleTree {
    checkMerkleParams(depth, historySize);
    val zeros = unpackUint256Chain(merkleZeros(), depth + 1);
    var filled: array<int> = [];
    var h = 0;
    while (h < depth) {
        filled.push(zeros.get(h));
        h += 1;
    }
    var roots: array<int> = [zeros.get(depth)];
    var i = 1;
    while (i < historySize) {
        roots.push(0);
        i += 1;
    }
    return {
        nextIndex: 0,
        currentRootIndex: 0,
        filledSubtrees: packUint256Chain(filled),
        roots: packUint256Chain(roots),
        pending: null,
    };
}

/// Whether an insertion is in progress.
fun MerkleTree.isInsertPending(self): bool {
    return self.pending != null;
}

/// Reserves the next index for `leaf` and records it as pending; no hashing yet. Returns
/// the index. Throws (changing nothing) if an insertion is pending, the leaf is not
/// canonical or the tree is full.
fun MerkleTree.startInsert(mutate self, leaf: int, depth: int, historySize: int): int {
    checkMerkleParams(depth, historySize);
    assert (self.pending == null) throw MerkleErrors.InsertPending;
    assert (leaf >= 0 && leaf < BLS_R) throw MerkleErrors.LeafNotCanonical;
    val index = self.nextIndex;
    assert (index < (1 << depth)) throw MerkleErrors.TreeFull;
    self.pending = {
        index,
        level: 0,
        current: leaf,
    };
    return index;
}

/// Hashes up to `maxLevels` more levels of the pending insertion. Returns true when the
/// insertion is complete: the new root is then in the history and `nextIndex` advanced.
/// Reads everything from storage, so any caller gets the same result.
fun MerkleTree.continueInsert(mutate self, depth: int, historySize: int, maxLevels: int): bool {
    checkMerkleParams(depth, historySize);
    assert (maxLevels >= 1) throw MerkleErrors.BadParams;
    assert (self.pending != null) throw MerkleErrors.NoPendingInsert;
    val p = self.pending;

    val zeros = unpackUint256Chain(merkleZeros(), depth);
    var filled = unpackUint256Chain(self.filledSubtrees, depth);
    var current = p.current;
    var h = p.level;
    val stop = min(depth, h + maxLevels);
    while (h < stop) {
        if ((p.index >> h) % 2 == 0) {
            // Left child; the right sibling is still empty.
            filled.set(current, h);
            current = poseidonHash(POSEIDON_TAG_NODE, current, zeros.get(h));
        } else {
            current = poseidonHash(POSEIDON_TAG_NODE, filled.get(h), current);
        }
        h += 1;
    }
    self.filledSubtrees = packUint256Chain(filled);

    if (h < depth) {
        self.pending = {
            index: p.index,
            level: h,
            current,
        };
        return false;
    }
    var roots = unpackUint256Chain(self.roots, historySize);
    val slot = (self.currentRootIndex + 1) % historySize;
    roots.set(current, slot);
    self.roots = packUint256Chain(roots);
    self.currentRootIndex = slot;
    self.nextIndex = p.index + 1;
    self.pending = null;
    return true;
}

/// Appends `leaf` in one go; returns its index. Same checks as [MerkleTree.startInsert].
fun MerkleTree.insert(mutate self, leaf: int, depth: int, historySize: int): int {
    val index = self.startInsert(leaf, depth, historySize);
    self.continueInsert(depth, historySize, depth);
    return index;
}

/// Latest root.
fun MerkleTree.root(self, historySize: int): int {
    return unpackUint256Chain(self.roots, historySize).get(self.currentRootIndex);
}

/// Whether `root` is one of the last `historySize` roots. 0 is never a known root.
fun MerkleTree.isKnownRoot(self, root: int, historySize: int): bool {
    if (root == 0) {
        return false;
    }
    val roots = unpackUint256Chain(self.roots, historySize);
    var i = 0;
    while (i < historySize) {
        if (roots.get(i) == root) {
            return true;
        }
        i += 1;
    }
    return false;
}
