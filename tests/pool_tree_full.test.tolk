// Full tree (step 6.5): the production Pool code deployed with depth 3 (depth is a StateInit
// parameter, so no separate build is needed and the tested bytecode is the real one).
// 8 deposits pass; the 9th is rejected, bounced with the money, and changes nothing.
// Threat model F1-F3. Commitments are FAKE test values.

import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@acton/types/transaction"
import "@contracts/merkle_tree"
import "@contracts/pool"
import "@wrappers/Pool.gen"
import "@tests/lib/refund"

const DENOMINATION = 10000000000 // 10 TON
const DEPOSIT_FEE = 300000000 // 0.3 TON, spec §10 (depth 20)
const DEPTH = 3
const HISTORY = 5

fun deployPool(levelsPerStep: int): Pool {
    val pool = Pool.fromStorage({
        denomination: DENOMINATION,
        depositFee: DEPOSIT_FEE,
        depth: DEPTH,
        historySize: HISTORY,
        levelsPerStep,
        tree: null,
    });
    val deployMessage = createMessage({
        bounce: true,
        value: grams("1"),
        dest: { workchain: BASECHAIN, stateInit: pool.stateInit! },
        body: Init {},
    });
    expect(net.send(testing.treasury("deployer").address, deployMessage)).toHaveSuccessfulDeploy({
        to: pool.address,
    });
    return pool;
}

fun dataHash(addr: address): int {
    val st = testing.getAccountState(addr)!.storage.state;
    if (st is TlbAccountStateActive) {
        return st.stateInit.data!.hash();
    }
    throw 999;
}

/// FAKE commitment for deposit `i` (distinct, canonical).
fun fakeCommitment(i: int): int {
    return 1000 + i;
}

/// The same 8 deposits computed by the tree module directly in the test VM (same code as the
/// contract, so this checks the wiring, not the hash; the hash is checked against Rust in
/// pool_deposit.test.tolk).
fun expectedRoots(): array<int> {
    var tree = MerkleTree.create(DEPTH, HISTORY);
    var roots: array<int> = [];
    var i = 0;
    while (i < 8) {
        tree.insert(fakeCommitment(i), DEPTH, HISTORY);
        roots.push(tree.root(HISTORY));
        i += 1;
    }
    return roots;
}

/// Gas of the failed transaction plus forward fees stays well under this bound (measured about
/// 0.0003 TON in the emulator).
const MAX_REFUND_COST = 10000000 // 0.01 TON

fun isBouncedRefund(value: coins): bool {
    // The refund is the whole deposit minus the gas of the failed transaction and forward fees:
    // the denomination always comes back.
    return value >= DENOMINATION + DEPOSIT_FEE - MAX_REFUND_COST &&
        value <= DENOMINATION + DEPOSIT_FEE;
}

fun fillAndOverflow(levelsPerStep: int) {
    val pool = deployPool(levelsPerStep);
    val sender = testing.treasury("sender");
    val roots = expectedRoots();
    val steps = (DEPTH + levelsPerStep - 1) / levelsPerStep;

    var i = 0;
    while (i < 8) {
        val before = testing.getAccountBalance(pool.address);
        val res = pool.sendDeposit(
            sender.address,
            fakeCommitment(i),
            { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
        );
        expect(res).toHaveSuccessfulTx<Deposit>({ from: sender.address, to: pool.address });
        expectOneRefund(res, pool.address, sender.address);
        expect(res.size()).toEqual(steps + 1); // + the depositor's refund
        expect(pool.getNextIndex()).toEqual(i + 1);
        expect(pool.getRoot()).toEqual(roots.get(i));
        expect(testing.getAccountBalance(pool.address) - before >= DENOMINATION).toBeTrue();
        i += 1;
    }

    // 9th deposit: tree full.
    val poolHash = dataHash(pool.address);
    val poolBalance = testing.getAccountBalance(pool.address);
    val res = pool.sendDeposit(
        sender.address,
        fakeCommitment(8),
        { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
    );
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: MerkleErrors.TreeFull as int });
    expect(res).toHaveTx({
        from: pool.address,
        to: sender.address,
        bounced: true,
        value: isBouncedRefund,
    });
    // Nothing changed in the pool; it kept no part of the 9th deposit.
    expect(dataHash(pool.address)).toEqual(poolHash);
    expect(testing.getAccountBalance(pool.address) >= poolBalance).toBeTrue();
    expect(testing.getAccountBalance(pool.address) - poolBalance < DEPOSIT_FEE).toBeTrue();
    expect(pool.getNextIndex()).toEqual(8);
    expect(pool.getRoot()).toEqual(roots.get(7));
}

get fun `test depth 3 one step: 8 deposits pass, 9th bounces with the money`() {
    fillAndOverflow(3);
}

get fun `test depth 3 one level per step: 8 deposits pass, 9th bounces with the money`() {
    fillAndOverflow(1);
}

get fun `test full tree rejects every further deposit`() {
    val pool = deployPool(3);
    val sender = testing.treasury("sender");
    var i = 0;
    while (i < 8) {
        pool.sendDeposit(
            sender.address,
            fakeCommitment(i),
            { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
        );
        i += 1;
    }
    expect(pool.getNextIndex()).toEqual(8);
    val poolHash = dataHash(pool.address);
    repeat (3) {
        val res = pool.sendDeposit(
            sender.address,
            fakeCommitment(9),
            { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
        );
        expect(res).toHaveFailedTx({ to: pool.address, exitCode: MerkleErrors.TreeFull as int });
        expect(dataHash(pool.address)).toEqual(poolHash);
    }
    // ContinueInsert on a full tree with nothing pending changes nothing either.
    val res = pool.sendContinueInsert(
        sender.address,
        sender.address,
        { value: grams("1"), bounce: true },
    );
    expect(res).toHaveFailedTx({
        to: pool.address,
        exitCode: MerkleErrors.NoPendingInsert as int,
    });
    expect(dataHash(pool.address)).toEqual(poolHash);
}
