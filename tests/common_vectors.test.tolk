// Checks that the shared vectors from `crates/common` (written by `npm run gen:vectors`) are
// readable from Tolk and have the documented layout. The Rust test
// crates/common/tests/vectors.rs checks that the binary files hold the same data as the JSON.
// All notes in these files are FAKE test data.

import "@acton/fs"
import "@acton/testing/expect"
import "@tests/lib/snake"

const POSEIDON_BIN = "crates/common/vectors/poseidon.bin"
const MERKLE_BIN = "crates/common/vectors/merkle_depth4.bin"

// BLS12-381 scalar field order r.
const BLS_R = 0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001

// Poseidon reference implementation, poseidonperm_x5_255_3, input [0, 1, 2]
// (hadeshash, code/test_vectors.txt).
const REF_OUT_0 = 0x28ce19420fc246a05553ad1e8c98f5c9d67166be2c18e9e4cb4b4e317dd2a78a
const REF_OUT_1 = 0x51f3e312c95343a896cfd8945ea82ba956c1118ce9b9859b6ea56637b4b1ddc4
const REF_OUT_2 = 0x3b2b69139b235626a0bfb56c9527ae66a7bf486ad8c11c14d1da0c69bbe0f79a

// Reads one field element and checks it is canonical (< r).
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

get fun `test poseidon vectors have the documented layout`() {
    var s = fs.readBytes(POSEIDON_BIN)!;
    expect(loadSnakeUint(mutate s, 8)).toEqual(1);          // format version
    val width = loadSnakeUint(mutate s, 8);
    val fullRounds = loadSnakeUint(mutate s, 8);
    val partialRounds = loadSnakeUint(mutate s, 8);
    expect(width).toEqual(3);
    expect(fullRounds).toEqual(8);
    expect(partialRounds).toEqual(57);
    skipFr(mutate s, (fullRounds + partialRounds) * width); // round constants
    skipFr(mutate s, width * width);                        // MDS

    val nPerm = loadSnakeUint(mutate s, 8);
    expect(nPerm).toEqual(2);
    // First permutation vector is the authors' reference vector.
    expect(loadFr(mutate s)).toEqual(0);
    expect(loadFr(mutate s)).toEqual(1);
    expect(loadFr(mutate s)).toEqual(2);
    expect(loadFr(mutate s)).toEqual(REF_OUT_0);
    expect(loadFr(mutate s)).toEqual(REF_OUT_1);
    expect(loadFr(mutate s)).toEqual(REF_OUT_2);
    skipFr(mutate s, 2 * width * (nPerm - 1));

    val nHash = loadSnakeUint(mutate s, 8);
    expect(nHash > 0).toBeTrue();
    repeat (nHash) {
        val tag = loadSnakeUint(mutate s, 8);
        expect(tag >= 1 && tag <= 3).toBeTrue();
        skipFr(mutate s, 3); // a, b, output
    }
    expect(snakeIsEmpty(s)).toBeTrue();
}

get fun `test merkle vectors have the documented layout`() {
    var s = fs.readBytes(MERKLE_BIN)!;
    expect(loadSnakeUint(mutate s, 8)).toEqual(1); // format version
    val depth = loadSnakeUint(mutate s, 8);
    val historySize = loadSnakeUint(mutate s, 8);
    val n = loadSnakeUint(mutate s, 16);
    expect(depth).toEqual(4);
    expect(historySize).toEqual(5);
    expect(n).toEqual(16);                         // tree filled completely

    val initialRoot = loadFr(mutate s);
    expect(loadFr(mutate s)).toEqual(0);           // zeros[0] = ZERO_LEAF
    skipFr(mutate s, depth - 1);
    expect(loadFr(mutate s)).toEqual(initialRoot); // zeros[depth] = empty root

    var lastRoot = initialRoot;
    repeat (n) {
        skipFr(mutate s, 4);         // nullifier, secret, commitment, nullifierHash
        val root = loadFr(mutate s);
        expect(root != lastRoot).toBeTrue();
        lastRoot = root;
        skipFr(mutate s, 2 * depth); // filled subtrees, path siblings
    }
    expect(loadFr(mutate s)).toEqual(lastRoot); // final root
    skipFr(mutate s, n * depth);                // final paths
    expect(snakeIsEmpty(s)).toBeTrue();
}

const EXT_DATA_BIN = "crates/common/vectors/ext_data.bin"

// TVM SHA256U over the 123-byte encoding, shifted right by 8, must equal the Rust
// reference `extDataHash` for every vector.
get fun `test extDataHash matches TVM sha256 of the encoding`() {
    var s = fs.readBytes(EXT_DATA_BIN)!;
    expect(loadSnakeUint(mutate s, 8)).toEqual(1); // format version
    val n = loadSnakeUint(mutate s, 8);
    expect(n > 0).toBeTrue();
    repeat (n) {
        val encoding = loadSnakeBits(mutate s, 123 * 8);
        val expected = loadFr(mutate s);
        expect(encoding.bitsHash() >> 8).toEqual(expected);
    }
    expect(snakeIsEmpty(s)).toBeTrue();
}
