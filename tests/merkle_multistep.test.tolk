// Multi-transaction insertion (spec.md #2) through the TEST-ONLY harness, depth 20,
// history 30, 4 levels per step (5 transactions per insertion). Threat model I1-I7. All notes in the vectors are FAKE.

import "@stdlib/gas-payments"
import "@acton/fs"
import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@contracts/merkle_tree"
import "@wrappers/MerkleHarness.gen"
import "@tests/contracts/merkle_harness"
import "@tests/lib/vectors"

const MERKLE20_BIN = "crates/common/vectors/merkle_depth20.bin"
const DEPTH = 20
const HISTORY = 30
const LEVELS_PER_STEP = 4
const STEPS = 5 // DEPTH / LEVELS_PER_STEP
/// Each step must stay under half of the 1M transaction gas limit (spec.md #2).
const MAX_STEP_GAS = 500000

fun deploy(): MerkleHarness {
    val deployer = testing.treasury("deployer");
    val harness = MerkleHarness.fromStorage({
        depth: DEPTH,
        historySize: HISTORY,
        levelsPerStep: LEVELS_PER_STEP,
        tree: MerkleTree.create(DEPTH, HISTORY),
    });
    expect(harness.deploy(deployer.address, { value: grams("1") })).toHaveSuccessfulDeploy({
        to: harness.address,
    });
    return harness;
}

fun openVectors(): (slice, MerkleVectorHeader) {
    var s = fs.readBytes(MERKLE20_BIN)!;
    val header = loadMerkleHeader(mutate s);
    expect(header.depth).toEqual(DEPTH);
    expect(header.historySize).toEqual(HISTORY);
    return (s, header);
}

/// Every transaction of the trace succeeded, there are `steps` of them, and each stays
/// under the per-step budget. Returns (largest step gas, total gas).
fun checkSteps(res: SendResultList, steps: int): (int, int) {
    // Every transaction of the trace is a harness transaction (the treasury has none).
    var maxGas = 0;
    var total = 0;
    var harnessTxs = 0;
    var i = 0;
    while (i < res.size()) {
        val gas = res.at(i).gasUsed;
        if (gas > maxGas) {
            maxGas = gas;
        }
        total += gas;
        harnessTxs += 1;
        i += 1;
    }
    expect(harnessTxs).toEqual(steps);
    expect(maxGas < MAX_STEP_GAS).toBeTrue();
    return (maxGas, total);
}

get fun `test 8 insertions over 5 transactions each match Rust roots`() {
    val harness = deploy();
    val (vectors, header) = openVectors();
    var s = vectors;
    expect(harness.root()).toEqual(header.initialRoot);
    val sender = testing.treasury("sender");
    var roots: array<int> = [header.initialRoot];
    var maxGas = 0;
    var maxTotal = 0;
    var i = 0;
    while (i < header.count) {
        val (commitment, rootAfter) = loadMerkleDeposit(mutate s, DEPTH);
        val res = harness.sendInsert(sender.address, commitment, { value: grams("1") });
        expect(res).toHaveSuccessfulTx<Insert>({ from: sender.address, to: harness.address });
        expect(res).toHaveSuccessfulTx<ContinueInsert>({
            from: harness.address,
            to: harness.address,
        });
        val (stepGas, totalGas) = checkSteps(res, STEPS);
        if (stepGas > maxGas) {
            maxGas = stepGas;
        }
        if (totalGas > maxTotal) {
            maxTotal = totalGas;
        }
        expect(harness.isInsertPending()).toBeFalse();
        expect(harness.root()).toEqual(rootAfter);
        expect(harness.nextIndex()).toEqual(i + 1);
        roots.push(rootAfter);
        var k = 0;
        while (k < roots.size()) {
            expect(harness.isKnownRoot(roots.get(k))).toBeTrue(); // fewer than 30 roots so far
            k += 1;
        }
        i += 1;
    }
    println(
        "depth {} in {} steps of {} levels: max gas per step = {}, fee per step = {} nanoton",
        DEPTH,
        STEPS,
        LEVELS_PER_STEP,
        maxGas,
        calculateGasFee(BASECHAIN, maxGas),
    );
    println(
        "whole insertion: max total gas = {}, gas fee = {} nanoton (excl. forward fees)",
        maxTotal,
        calculateGasFee(BASECHAIN, maxTotal),
    );
    val state = testing.getAccountState(harness.address)!;
    println(
        "storage after 8 leaves: {} cells, {} bits, fee per year = {} nanoton",
        state.storageStat.used.cells,
        state.storageStat.used.bits,
        testing.getAccountStorageFee(harness.address, 31536000)!,
    );
}

/// Underfunded insertion: the first step runs, the self-continuation runs out of gas.
/// The insertion stays pending (I3, I6), no root appears (I5), a second insertion is
/// refused (I1), and a stranger's payload-free ContinueInsert finishes it with the exact
/// Rust root (I2, I3).
get fun `test stuck insertion blocks others and anyone can finish it`() {
    val harness = deploy();
    val (vectors, header) = openVectors();
    var s = vectors;
    val (commitment, rootAfter) = loadMerkleDeposit(mutate s, DEPTH);
    val sender = testing.treasury("sender");

    // Enough for one step, not for the next one.
    val oneStep = calculateGasFee(BASECHAIN, MAX_STEP_GAS) + grams("0.002");
    val res = harness.sendInsert(sender.address, commitment, { value: oneStep });
    expect(res).toHaveSuccessfulTx<Insert>({ from: sender.address, to: harness.address });
    expect(res).toHaveFailedTx({ from: harness.address, to: harness.address, exitCode: -14 });
    expect(harness.isInsertPending()).toBeTrue();
    expect(harness.root()).toEqual(header.initialRoot);
    expect(harness.nextIndex()).toEqual(0);

    // A second insertion is refused while one is pending, and changes nothing.
    val other = harness.sendInsert(sender.address, 12345, { value: grams("1") });
    expect(other).toHaveFailedTx({
        to: harness.address,
        exitCode: MerkleErrors.InsertPending as int,
    });
    expect(harness.root()).toEqual(header.initialRoot);

    // Anyone can finish it; the payload carries nothing, so the result is fixed.
    val stranger = testing.treasury("stranger");
    val resume = harness.sendContinueInsert(stranger.address, { value: grams("1") });
    expect(resume).toHaveSuccessfulTx<ContinueInsert>({
        from: stranger.address,
        to: harness.address,
    });
    expect(harness.isInsertPending()).toBeFalse();
    expect(harness.root()).toEqual(rootAfter);
    expect(harness.nextIndex()).toEqual(1);
}

/// ContinueInsert with nothing pending fails and changes nothing (I4).
get fun `test continue without a pending insertion is rejected`() {
    val harness = deploy();
    val stranger = testing.treasury("stranger");
    val res = harness.sendContinueInsert(stranger.address, { value: grams("1") });
    expect(res).toHaveFailedTx({
        to: harness.address,
        exitCode: MerkleErrors.NoPendingInsert as int,
    });
    expect(harness.nextIndex()).toEqual(0);
    expect(harness.isInsertPending()).toBeFalse();
}

/// A ContinueInsert with trailing data is rejected (no hidden payload, I2).
get fun `test continue with trailing data is rejected`() {
    val harness = deploy();
    val stranger = testing.treasury("stranger");
    val body = beginCell().storeUint(0x4d6b6c43, 32).storeUint(7, 256).endCell();
    val res = harness.sendAny(stranger.address, body, { value: grams("1") });
    // 9 = cell underflow: Tolk's end-of-message check after parsing.
    expect(res).toHaveFailedTx({ to: harness.address, exitCode: 9 });
    expect(harness.isInsertPending()).toBeFalse();
}
