// Merkle tree and Poseidon in Tolk against the Rust reference (crates/common).
//
// - Poseidon: every permutation and hash vector from poseidon.bin, computed in the test VM.
// - Merkle depth 4 (history 5): all 16 insertions through the TEST-ONLY harness contract;
//   after each one the root must equal the Rust root bit for bit, the last 5 roots must be
//   known and older ones not; the 17th insertion must fail and change nothing.
// - Merkle depth 20 (history 30): the first 8 insertions, same checks; prints gas.
// All notes in the vectors are FAKE.

import "@stdlib/gas-payments"
import "@acton/fs"
import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/bench"
import "@acton/testing/expect"
import "@contracts/merkle_tree"
import "@contracts/poseidon"
import "@contracts/poseidon_constants"
import "@wrappers/MerkleHarness.gen"
import "@tests/contracts/merkle_harness"
import "@tests/lib/snake"

const POSEIDON_BIN = "crates/common/vectors/poseidon.bin"
const MERKLE4_BIN = "crates/common/vectors/merkle_depth4.bin"
const MERKLE20_BIN = "crates/common/vectors/merkle_depth20.bin"

const SECONDS_PER_YEAR = 31536000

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

// ---------------------------------------------------------------------------- Poseidon

get fun `test poseidon matches every Rust vector`() {
    var s = fs.readBytes(POSEIDON_BIN)!;
    expect(loadSnakeUint(mutate s, 8)).toEqual(1);
    val width = loadSnakeUint(mutate s, 8);
    val full = loadSnakeUint(mutate s, 8);
    val partial = loadSnakeUint(mutate s, 8);
    skipFr(mutate s, (full + partial) * width + width * width);

    val nPerm = loadSnakeUint(mutate s, 8);
    repeat (nPerm) {
        val i0 = loadFr(mutate s);
        val i1 = loadFr(mutate s);
        val i2 = loadFr(mutate s);
        val (o0, o1, o2) = poseidonPermute(i0, i1, i2);
        expect(o0).toEqual(loadFr(mutate s));
        expect(o1).toEqual(loadFr(mutate s));
        expect(o2).toEqual(loadFr(mutate s));
    }
    val nHash = loadSnakeUint(mutate s, 8);
    repeat (nHash) {
        val tag = loadSnakeUint(mutate s, 8);
        val a = loadFr(mutate s);
        val b = loadFr(mutate s);
        expect(poseidonHash(tag, a, b)).toEqual(loadFr(mutate s));
    }
    expect(snakeIsEmpty(s)).toBeTrue();
}

// ---------------------------------------------------------------------------- Merkle

struct MerkleRun {
    harness: MerkleHarness
    roots: array<int>
    maxGas: int
    totalGas: int
}

fun deployHarness(depth: int, historySize: int): MerkleHarness {
    val deployer = testing.treasury("deployer");
    val harness = MerkleHarness.fromStorage({
        depth,
        historySize,
        tree: MerkleTree.create(depth, historySize),
    });
    val res = harness.deploy(deployer.address, { value: grams("1") });
    expect(res).toHaveSuccessfulDeploy({ to: harness.address });
    return harness;
}

/// Replays the vectors in `path` through a fresh harness and checks every root.
fun replayVectors(path: string, expectedDepth: int, expectedHistory: int): MerkleRun {
    var s = fs.readBytes(path)!;
    expect(loadSnakeUint(mutate s, 8)).toEqual(1);
    val depth = loadSnakeUint(mutate s, 8);
    val historySize = loadSnakeUint(mutate s, 8);
    val n = loadSnakeUint(mutate s, 16);
    expect(depth).toEqual(expectedDepth);
    expect(historySize).toEqual(expectedHistory);

    val harness = deployHarness(depth, historySize);
    val initialRoot = loadFr(mutate s);
    expect(harness.root()).toEqual(initialRoot);
    expect(harness.isKnownRoot(initialRoot)).toBeTrue();
    expect(harness.isKnownRoot(0)).toBeFalse();
    skipFr(mutate s, depth + 1); // zeros

    val sender = testing.treasury("sender");
    var roots: array<int> = [initialRoot];
    var maxGas = 0;
    var totalGas = 0;
    var i = 0;
    while (i < n) {
        skipFr(mutate s, 2);         // FAKE nullifier, secret
        val commitment = loadFr(mutate s);
        skipFr(mutate s, 1);         // nullifier hash
        val rootAfter = loadFr(mutate s);
        skipFr(mutate s, 2 * depth); // filled subtrees, path

        val res = harness.sendInsert(sender.address, commitment, { value: grams("1") });
        expect(res).toHaveSuccessfulTx<Insert>({ from: sender.address, to: harness.address });
        val gas = res.at(0).gasUsed;
        totalGas += gas;
        if (gas > maxGas) {
            maxGas = gas;
        }

        // Bit-for-bit equal to the Rust root.
        expect(harness.root()).toEqual(rootAfter);
        expect(harness.nextIndex()).toEqual(i + 1);
        roots.push(rootAfter);

        // Exactly the last `historySize` roots are known.
        val total = roots.size();
        var k = 0;
        while (k < total) {
            val expected = k + historySize >= total;
            expect(harness.isKnownRoot(roots.get(k))).toEqual(expected);
            k += 1;
        }
        i += 1;
    }
    return {
        harness,
        roots,
        maxGas,
        totalGas,
    };
}

fun printStorage(label: string, harness: MerkleHarness) {
    val state = testing.getAccountState(harness.address)!;
    val used = state.storageStat.used;
    val fee = testing.getAccountStorageFee(harness.address, SECONDS_PER_YEAR)!;
    println(
        "{} storage: {} cells, {} bits, fee per year = {} nanoton",
        label,
        used.cells,
        used.bits,
        fee,
    );
}

get fun `test depth 4 tree matches Rust roots, history 5, full tree rejects`() {
    val run = replayVectors(MERKLE4_BIN, 4, 5);
    val harness = run.harness;
    println(
        "depth 4: insert gas max = {}, avg = {}, fee for max = {} nanoton",
        run.maxGas,
        run.totalGas / 16,
        calculateGasFee(BASECHAIN, run.maxGas),
    );
    printStorage("depth 4 / history 5", harness);

    // Tree is full: the 17th insertion fails and leaves the state unchanged.
    val rootBefore = harness.root();
    val sender = testing.treasury("sender");
    val res = harness.sendInsert(sender.address, 1, { value: grams("1") });
    expect(res).toHaveFailedTx({ to: harness.address, exitCode: MerkleErrors.TreeFull as int });
    expect(harness.root()).toEqual(rootBefore);
    expect(harness.nextIndex()).toEqual(16);
}

/// Depth 20 does not fit into one transaction (see the next test), so the module is run
/// directly in the test VM: same code, no 1M transaction gas limit. Roots must still match
/// Rust bit for bit; gas of each insertion is measured with the profiler.
get fun `test depth 20 module matches Rust roots, history 30`() {
    var s = fs.readBytes(MERKLE20_BIN)!;
    expect(loadSnakeUint(mutate s, 8)).toEqual(1);
    val depth = loadSnakeUint(mutate s, 8);
    val historySize = loadSnakeUint(mutate s, 8);
    val n = loadSnakeUint(mutate s, 16);
    expect(depth).toEqual(20);
    expect(historySize).toEqual(30);
    var tree = MerkleTree.create(depth, historySize);
    expect(tree.root(historySize)).toEqual(loadFr(mutate s));
    skipFr(mutate s, depth + 1);

    var maxGas = 0;
    var i = 0;
    while (i < n) {
        skipFr(mutate s, 2);
        val commitment = loadFr(mutate s);
        skipFr(mutate s, 1);
        val rootAfter = loadFr(mutate s);
        skipFr(mutate s, 2 * depth);
        val profile = bench.measure(
            "insert depth 20",
            fun() {
                var t = tree;
                t.insert(commitment, depth, historySize);
                return t;
            },
        );
        tree = profile.result;
        if (profile.gasUsed > maxGas) {
            maxGas = profile.gasUsed;
        }
        expect(tree.root(historySize)).toEqual(rootAfter);
        expect(tree.nextIndex).toEqual(i + 1);
        i += 1;
    }
    println("depth 20: module insert gas max = {} (limit per transaction: 1000000)", maxGas);
}

/// Pins the current limitation: one depth-20 insertion runs out of gas in a transaction.
/// When Poseidon gets cheaper or spec.md #2 changes the design, update this test.
get fun `test depth 20 insert exceeds the transaction gas limit`() {
    val harness = deployHarness(20, 30);
    val sender = testing.treasury("sender");
    val res = harness.sendInsert(sender.address, 1, { value: grams("10") });
    expect(res).toHaveFailedTx({ to: harness.address, exitCode: -14 });
    expect(harness.nextIndex()).toEqual(0);
    printStorage("depth 20 / history 30 (empty)", harness);
}

get fun `test non-canonical leaf is rejected without state change`() {
    val harness = deployHarness(4, 5);
    val sender = testing.treasury("sender");
    val rootBefore = harness.root();
    var res = harness.sendInsert(sender.address, BLS_R, { value: grams("1") });
    expect(
        res,
    ).toHaveFailedTx({ to: harness.address, exitCode: MerkleErrors.LeafNotCanonical as int });
    res = harness.sendInsert(sender.address, BLS_R + 1, { value: grams("1") });
    expect(
        res,
    ).toHaveFailedTx({ to: harness.address, exitCode: MerkleErrors.LeafNotCanonical as int });
    expect(harness.root()).toEqual(rootBefore);
    expect(harness.nextIndex()).toEqual(0);
}

get fun `test zero leaf and r - 1 are accepted as leaves`() {
    // 0 and r - 1 are canonical field elements; the tree must not special-case them.
    val harness = deployHarness(4, 5);
    val sender = testing.treasury("sender");
    expect(
        harness.sendInsert(sender.address, 0, { value: grams("1") }),
    ).toHaveSuccessfulTx<Insert>({
        to: harness.address,
    });
    expect(
        harness.sendInsert(sender.address, BLS_R - 1, { value: grams("1") }),
    ).toHaveSuccessfulTx<Insert>({
        to: harness.address,
    });
    expect(harness.nextIndex()).toEqual(2);
}

get fun `test tree parameters are validated`() {
    expect(createErrorCode(0, 1)).toEqual(MerkleErrors.BadParams as int);
    expect(createErrorCode(MERKLE_MAX_DEPTH + 1, 1)).toEqual(MerkleErrors.BadParams as int);
    expect(createErrorCode(4, 0)).toEqual(MerkleErrors.BadParams as int);
    expect(createErrorCode(4, 256)).toEqual(MerkleErrors.BadParams as int);
    expect(createErrorCode(1, 1)).toEqual(0);
    expect(createErrorCode(MERKLE_MAX_DEPTH, 255)).toEqual(0);
}

fun createErrorCode(depth: int, historySize: int): int {
    try {
        MerkleTree.create(depth, historySize);
        return 0;
    } catch (e) {
        return e;
    }
}
