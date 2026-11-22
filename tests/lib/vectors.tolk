// Readers for the shared vectors in crates/common/vectors (binary companions).

import "@acton/testing/expect"
import "@contracts/poseidon_constants"
import "snake"

/// Reads one field element and checks it is canonical (< r).
fun loadFr(mutate s: slice): int {
    val x = loadSnakeUint(mutate s, 256);
    expect(x < BLS_R).toBeTrue();
    return x;
}

fun skipFr(mutate s: slice, count: int) {
    repeat (count) {
        loadFr(mutate s);
    }
}

/// Header of a merkle_depth*.bin file.
struct MerkleVectorHeader {
    depth: int
    historySize: int
    count: int
    initialRoot: int
}

/// Reads the header, initial root and zeros of a merkle_depth*.bin file.
fun loadMerkleHeader(mutate s: slice): MerkleVectorHeader {
    expect(loadSnakeUint(mutate s, 8)).toEqual(1); // format version
    val depth = loadSnakeUint(mutate s, 8);
    val historySize = loadSnakeUint(mutate s, 8);
    val count = loadSnakeUint(mutate s, 16);
    val initialRoot = loadFr(mutate s);
    skipFr(mutate s, depth + 1);                   // zeros
    return {
        depth,
        historySize,
        count,
        initialRoot,
    };
}

/// One deposit entry: returns (commitment, rootAfter) and skips the rest.
fun loadMerkleDeposit(mutate s: slice, depth: int): (int, int) {
    skipFr(mutate s, 2);         // FAKE nullifier, secret
    val commitment = loadFr(mutate s);
    skipFr(mutate s, 1);         // nullifier hash
    val rootAfter = loadFr(mutate s);
    skipFr(mutate s, 2 * depth); // filled subtrees, path
    return (commitment, rootAfter);
}
