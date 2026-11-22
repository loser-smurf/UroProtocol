// Incremental Merkle tree (spec.md 1a), matching crates/common/src/merkle.rs bit for bit.
//
// - Leaves fill left to right; node = H_3(left, right); empty leaf = 0.
// - `zeros` come from code (contracts/poseidon_constants.tolk), never from storage or
//   messages: whoever controls `zeros[0]` could plant an "empty" leaf with a known preimage.
// - Insertion costs exactly `depth` Poseidon hashes, independent of the number of leaves.
// - Roots history is a ring buffer of `historySize` roots; 0 marks a slot never written
//   and is never a known root.
//
// This module holds no funds and sends no messages. `depth` and `historySize` are passed in
// by the owning contract, which must keep them constant for the life of the tree.

import "@contracts/poseidon"
import "@contracts/poseidon_constants"

enum MerkleErrors {
    /// All 2^depth leaves are used.
    TreeFull = 301
    /// Leaf is not a canonical field element (>= r).
    LeafNotCanonical = 302
    /// depth not in 1..=MERKLE_MAX_DEPTH or historySize not in 1..=255.
    BadParams = 303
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
    };
}

/// Appends `leaf`; returns its index. Throws (and so changes nothing) if the leaf is not
/// canonical or the tree is full.
fun MerkleTree.insert(mutate self, leaf: int, depth: int, historySize: int): int {
    checkMerkleParams(depth, historySize);
    assert (leaf >= 0 && leaf < BLS_R) throw MerkleErrors.LeafNotCanonical;
    val index = self.nextIndex;
    assert (index < (1 << depth)) throw MerkleErrors.TreeFull;

    val zeros = unpackUint256Chain(merkleZeros(), depth);
    var filled = unpackUint256Chain(self.filledSubtrees, depth);
    var current = leaf;
    var path = index;
    var h = 0;
    while (h < depth) {
        if (path % 2 == 0) {
            // Left child; the right sibling is still empty.
            filled.set(current, h);
            current = poseidonHash(POSEIDON_TAG_NODE, current, zeros.get(h));
        } else {
            current = poseidonHash(POSEIDON_TAG_NODE, filled.get(h), current);
        }
        path = path >> 1;
        h += 1;
    }

    var roots = unpackUint256Chain(self.roots, historySize);
    val slot = (self.currentRootIndex + 1) % historySize;
    roots.set(current, slot);

    // All hashes are done; now write the new state.
    self.filledSubtrees = packUint256Chain(filled);
    self.roots = packUint256Chain(roots);
    self.currentRootIndex = slot;
    self.nextIndex = index + 1;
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
