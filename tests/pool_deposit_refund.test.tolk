// Deposit fee refund (spec §26): the last insertion step sends what the insertion did not
// spend back to whoever funded the chain; the pool keeps the denomination and the storage
// share. Threat model RF1-RF8. All commitments are FAKE test values.

import "@stdlib/gas-payments"
import "@acton/io"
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
/// `DEPOSIT_STORAGE_SHARE` (spec §26).
const STORAGE_SHARE = 10000000
/// Storage the pool pays within one test's few seconds (nanoton).
const STORAGE_EPS = 100000
const MAX_STEP_GAS = 500000

fun deployPool(depth: int, levelsPerStep: int, depositFee: int): Pool {
    val pool = Pool.fromStorage({
        denomination: DENOMINATION,
        depositFee,
        depth,
        historySize: 30,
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

fun balance(a: address): int {
    return testing.getAccountBalance(a);
}

fun dataHash(addr: address): int {
    val st = testing.getAccountState(addr)!.storage.state;
    if (st is TlbAccountStateActive) {
        return st.stateInit.data!.hash();
    }
    throw 999;
}

fun expectNoMessage(res: SendResultList, from: address, to: address) {
    val (count, _, _) = messagesFromTo(res, from, to);
    expect(count).toEqual(0);
}

fun expectGained(pool: Pool, before: int, expected: int) {
    val gained = balance(pool.address) - before;
    expect(gained <= expected).toBeTrue();
    expect(gained >= expected - STORAGE_EPS).toBeTrue();
}

get fun `test the depositor gets back what the insertion did not spend`() {
    // RF1, RF6: the pool keeps exactly the denomination and the storage share.
    val pool = deployPool(20, 4, DEPOSIT_FEE);
    val sender = testing.treasury("sender");
    val before = balance(pool.address);
    val res = pool.sendDeposit(
        sender.address,
        1001,
        { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
    );
    expect(res).toHaveSuccessfulTx<Deposit>({ from: sender.address, to: pool.address });
    expect(pool.getNextIndex()).toEqual(1);
    val refund = expectOneRefund(res, pool.address, sender.address);
    expectGained(pool, before, DENOMINATION + STORAGE_SHARE);
    // What was spent: 5 steps of gas, the log and the forward fees (spec §10: 0.132-0.143 TON).
    val cost = DEPOSIT_FEE - STORAGE_SHARE - refund;
    println("deposit refund {} nanoton, insertion cost {} nanoton", refund, cost);
    expect(cost > grams("0.12")).toBeTrue();
    expect(cost < grams("0.15")).toBeTrue();
    // The refund comes from the pool's last insertion step, not from the deposit itself.
    expect(res).toHaveTx({ from: pool.address, to: sender.address, bounce: false, success: true });
}

get fun `test a one-step deposit refunds in the same transaction`() {
    val pool = deployPool(4, 4, DEPOSIT_FEE);
    val sender = testing.treasury("sender");
    val before = balance(pool.address);
    val res = pool.sendDeposit(
        sender.address,
        7,
        { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
    );
    expect(res.size()).toEqual(2); // the deposit and the depositor's refund
    expectOneRefund(res, pool.address, sender.address);
    expectGained(pool, before, DENOMINATION + STORAGE_SHARE);
}

/// Fee that pays the first step (and the storage share) but not the next one.
fun oneStepFee(): int {
    return calculateGasFee(BASECHAIN, MAX_STEP_GAS) + grams("0.002") + STORAGE_SHARE;
}

get fun `test a stranger cannot redirect the refund`() {
    // RF2: the stranger names a thief in refundTo; the refund goes to the stranger, and only
    // from the stranger's own value.
    val pool = deployPool(20, 4, oneStepFee());
    val depositor = testing.treasury("depositor");
    val deposit = pool.sendDeposit(
        depositor.address,
        1002,
        { value: DENOMINATION + oneStepFee(), bounce: true },
    );
    expect(deposit).toHaveSuccessfulTx<Deposit>({ from: depositor.address, to: pool.address });
    expect(pool.getNextIndex()).toEqual(0); // stuck after the first step

    val stranger = testing.treasury("stranger");
    val thief = testing.treasury("thief");
    val before = balance(pool.address);
    val res = pool.sendContinueInsert(
        stranger.address,
        thief.address,
        { value: grams("1"), bounce: true },
    );
    expect(pool.getNextIndex()).toEqual(1);
    expectNoMessage(res, pool.address, thief.address);
    val refund = expectOneRefund(res, pool.address, stranger.address);
    expect(refund < grams("1")).toBeTrue();
    // The pool lost nothing and kept nothing of the stranger's value.
    expectGained(pool, before, 0);
}

get fun `test a stranger finishing first does not cost the depositor the refund`() {
    // RF3: the depositor's chain is in flight when a stranger finishes the insertion. The
    // depositor's next continuation finds nothing pending and refunds its value instead.
    val pool = deployPool(20, 4, DEPOSIT_FEE);
    val depositor = testing.treasury("depositor");
    val stranger = testing.treasury("stranger");
    val thief = testing.treasury("thief");
    val before = balance(pool.address);
    val depositMessage = createMessage({
        bounce: true,
        value: DENOMINATION + DEPOSIT_FEE,
        dest: pool.address,
        body: Deposit { commitment: 1003 },
    });
    val chain = testing.createTraceIterationCursor(depositor.address, depositMessage);
    val first = chain.executeN(1);
    expect(first).toHaveSuccessfulTx<Deposit>({ from: depositor.address, to: pool.address });

    val resumed = pool.sendContinueInsert(
        stranger.address,
        thief.address,
        { value: grams("1"), bounce: true },
    );
    expect(pool.getNextIndex()).toEqual(1);
    expectOneRefund(resumed, pool.address, stranger.address);
    expectNoMessage(resumed, pool.address, thief.address);

    val rest = chain.executeAllRemaining();
    expect(rest).toHaveSuccessfulTx<ContinueInsert>({ from: pool.address, to: pool.address });
    val refund = expectOneRefund(rest, pool.address, depositor.address);
    expectNoMessage(rest, pool.address, thief.address);
    println("depositor refund after a stranger finished first: {} nanoton", refund);
    // Both chains got their unspent value back; the pool kept denomination + share only.
    expectGained(pool, before, DENOMINATION + STORAGE_SHARE);
    expect(pool.getNextIndex()).toEqual(1);
}

get fun `test a refund that cannot be paid never undoes the insertion`() {
    // RF4: measure a one-step deposit, then give a second pool a fee whose leftover is 1
    // nanoton short of the refund's own forward fee. The deposit still stands.
    val probe = deployPool(4, 4, DEPOSIT_FEE);
    val sender = testing.treasury("sender");
    val probeRes = probe.sendDeposit(
        sender.address,
        1,
        { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
    );
    val probeRefund = expectOneRefund(probeRes, probe.address, sender.address);
    // spent = gas + log + the refund's forward fee; the refund then gets `forward fee - 1`.
    val spent = DEPOSIT_FEE - STORAGE_SHARE - probeRefund;
    val tightFee = STORAGE_SHARE + spent - 1;

    val pool = deployPool(4, 4, tightFee);
    val before = balance(pool.address);
    val res = pool.sendDeposit(sender.address, 1, { value: DENOMINATION + tightFee, bounce: true });
    expect(res).toHaveSuccessfulTx<Deposit>({ from: sender.address, to: pool.address });
    expect(pool.getNextIndex()).toEqual(1);
    expectNoMessage(res, pool.address, sender.address);
    // The leftover (below one forward fee) stays in the pool.
    val gained = balance(pool.address) - before;
    expect(gained >= DENOMINATION + STORAGE_SHARE - STORAGE_EPS).toBeTrue();
    expect(gained < DENOMINATION + STORAGE_SHARE + grams("0.01")).toBeTrue();
}

get fun `test trailing data after refundTo is rejected`() {
    // RF8: refundTo is the only field; nothing else rides on ContinueInsert.
    val pool = deployPool(20, 4, oneStepFee());
    val depositor = testing.treasury("depositor");
    pool.sendDeposit(depositor.address, 1004, { value: DENOMINATION + oneStepFee(), bounce: true });
    val pending = dataHash(pool.address);
    val stranger = testing.treasury("stranger");
    val body = beginCell()
        .storeUint(0x55524f43, 32)
        .storeAddress(stranger.address)
        .storeUint(1, 1)
        .endCell();
    val res = net.send(
        stranger.address,
        createMessage({ bounce: true, value: grams("1"), dest: pool.address, body }),
    );
    // Exit code 9: the strict parse's end check.
    expect(res).toHaveFailedTx({ from: stranger.address, to: pool.address, exitCode: 9 });
    expect(res).toHaveTx({ from: pool.address, to: stranger.address, bounced: true });
    expect(dataHash(pool.address)).toEqual(pending);
    expect(pool.getNextIndex()).toEqual(0);
}

get fun `test a stranger's ContinueInsert with nothing pending still fails`() {
    // RF3 applies only to the pool's own chain: a stranger gets NoPendingInsert and a bounce.
    val pool = deployPool(20, 4, DEPOSIT_FEE);
    val stranger = testing.treasury("stranger");
    val before = dataHash(pool.address);
    val res = pool.sendContinueInsert(
        stranger.address,
        stranger.address,
        { value: grams("1"), bounce: true },
    );
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: MerkleErrors.NoPendingInsert as int });
    expect(res).toHaveTx({ from: pool.address, to: stranger.address, bounced: true });
    expect(dataHash(pool.address)).toEqual(before);
}
