// Deposit refund (spec §26, §30): the last insertion step sends what the insertion did not
// spend back to whoever funded the chain; the pool keeps the denomination and, for the first
// 100 leaves, the storage share. Since v2.1 a deposit carries `depositValue()` (gas bounds at
// the network's prices), so an insertion stalls only if the gas price rises in the middle of
// it. Threat model RF1-RF8, DV4, DV5, DV7, DV8. All commitments are FAKE test values.

import "@acton/io"
import "@acton/emulation/config"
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
/// `DEPOSIT_STORAGE_SHARE` (spec §26).
const STORAGE_SHARE = 10000000
/// Storage the pool pays within one test's few seconds (nanoton).
const STORAGE_EPS = 100000

fun deployWithDenomination(denomination: int, depth: int, levelsPerStep: int): Pool {
    val pool = Pool.fromStorage({
        denomination,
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

fun deployPool(depth: int, levelsPerStep: int): Pool {
    return deployWithDenomination(DENOMINATION, depth, levelsPerStep);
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

/// Scales the basechain gas price (flat and per-unit) by `factor`.
fun scaleGasPrice(factor: int) {
    var config = testing.getConfig();
    var prices = config.getGasPrices(BASECHAIN);
    prices.flatGasPrice = prices.flatGasPrice * factor;
    prices.other.gasPrice = prices.other.gasPrice * factor;
    config.setGasPrices(prices, BASECHAIN);
    expect(testing.setConfig(config)).toBeTrue();
}

/// A deposit whose insertion stalls after its first step: the gas price rises ten times while
/// the pool's own ContinueInsert is in flight (DV5), then falls back. The insertion stays
/// pending until someone pays a ContinueInsert.
fun stalledDeposit(pool: Pool, depositor: address, commitment: int) {
    val chain = testing.createTraceIterationCursor(
        depositor,
        createMessage({
            bounce: true,
            value: pool.getDepositValue(),
            dest: pool.address,
            body: Deposit { commitment },
        }),
    );
    expect(chain.executeN(1)).toHaveSuccessfulTx<Deposit>({ from: depositor, to: pool.address });
    scaleGasPrice(10);
    chain.executeAllRemaining();
    restoreGasPrice(10);
    expect(pool.getNextIndex()).toEqual(0);
}

/// Undoes `scaleGasPrice(factor)`.
fun restoreGasPrice(factor: int) {
    var config = testing.getConfig();
    var prices = config.getGasPrices(BASECHAIN);
    prices.flatGasPrice = prices.flatGasPrice / factor;
    prices.other.gasPrice = prices.other.gasPrice / factor;
    config.setGasPrices(prices, BASECHAIN);
    expect(testing.setConfig(config)).toBeTrue();
}

get fun `test the depositor gets back what the insertion did not spend`() {
    // RF1, RF6: the pool keeps exactly the denomination and the storage share.
    val pool = deployPool(20, 4);
    val sender = testing.treasury("sender");
    val before = balance(pool.address);
    val value = pool.getDepositValue();
    val res = pool.sendDeposit(sender.address, 1001, { value, bounce: true });
    expect(res).toHaveSuccessfulTx<Deposit>({ from: sender.address, to: pool.address });
    expect(pool.getNextIndex()).toEqual(1);
    val refund = expectOneRefund(res, pool.address, sender.address);
    expectGained(pool, before, DENOMINATION + STORAGE_SHARE);
    // What was spent: 5 steps of gas, the log and the forward fees (spec §10: 0.132-0.143 TON).
    val cost = value - DENOMINATION - STORAGE_SHARE - refund;
    println("deposit value {} nanoton, refund {}, insertion cost {}", value, refund, cost);
    expect(cost > grams("0.12")).toBeTrue();
    expect(cost < grams("0.15")).toBeTrue();
    // v2.1: the refund is only the gap between the bounds (30 % above the measured worst step)
    // and the real cost (spec §30).
    expect(refund < grams("0.08")).toBeTrue();
    // The refund comes from the pool's last insertion step, not from the deposit itself.
    expect(res).toHaveTx({ from: pool.address, to: sender.address, bounce: false, success: true });
}

get fun `test a one-step deposit refunds in the same transaction`() {
    val pool = deployPool(4, 4);
    val sender = testing.treasury("sender");
    val before = balance(pool.address);
    val res = pool.sendDeposit(sender.address, 7, { value: pool.getDepositValue(), bounce: true });
    expect(res.size()).toEqual(2); // the deposit and the depositor's refund
    expectOneRefund(res, pool.address, sender.address);
    expectGained(pool, before, DENOMINATION + STORAGE_SHARE);
}

get fun `test a gas price rise in the middle of an insertion stalls it without loss`() {
    // DV5: nothing is lost; anyone finishes it, the payer gets the rest back, and the pool
    // kept at least denomination + share of the deposit.
    val pool = deployPool(20, 4);
    val depositor = testing.treasury("depositor");
    val before = balance(pool.address);
    val value = pool.getDepositValue();
    stalledDeposit(pool, depositor.address, 1002);
    // Nothing left the pool beyond gas; the denomination and the share are there.
    expect(balance(pool.address) - before <= value).toBeTrue();
    expect(balance(pool.address) - before >= DENOMINATION + STORAGE_SHARE).toBeTrue();
    // Deposits are refused meanwhile (one insertion at a time).
    val other = testing.treasury("other");
    val refused = pool.sendDeposit(other.address, 5, { value, bounce: true });
    expect(
        refused,
    ).toHaveFailedTx({ to: pool.address, exitCode: MerkleErrors.InsertPending as int });

    val helper = testing.treasury("helper");
    val beforeResume = balance(pool.address);
    val res = pool.sendContinueInsert(
        helper.address,
        helper.address,
        { value: grams("1"), bounce: true },
    );
    expect(pool.getNextIndex()).toEqual(1);
    val refund = expectOneRefund(res, pool.address, helper.address);
    expect(refund < grams("1")).toBeTrue();
    expectGained(pool, beforeResume, 0); // the helper paid exactly its own steps
}

get fun `test a stranger cannot redirect the refund`() {
    // RF2: the stranger names a thief in refundTo; the refund goes to the stranger, and only
    // from the stranger's own value.
    val pool = deployPool(20, 4);
    stalledDeposit(pool, testing.treasury("depositor").address, 1003);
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
    expectGained(pool, before, 0);
}

get fun `test a stranger finishing first does not cost the depositor the refund`() {
    // RF3: the depositor's chain is in flight when a stranger finishes the insertion. The
    // depositor's next continuation finds nothing pending and refunds its value instead.
    val pool = deployPool(20, 4);
    val depositor = testing.treasury("depositor");
    val stranger = testing.treasury("stranger");
    val thief = testing.treasury("thief");
    val before = balance(pool.address);
    val chain = testing.createTraceIterationCursor(
        depositor.address,
        createMessage({
            bounce: true,
            value: pool.getDepositValue(),
            dest: pool.address,
            body: Deposit { commitment: 1004 },
        }),
    );
    expect(chain.executeN(1)).toHaveSuccessfulTx<Deposit>({
        from: depositor.address,
        to: pool.address,
    });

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
    // RF4: two identical stalled pools (one step left). On the probe a stranger pays 1 TON and
    // its refund shows what the step costs; on the second the stranger pays 1 nanoton less
    // than that cost including the refund's own forward fee. The step still stands.
    val depositor = testing.treasury("depositor");
    val stranger = testing.treasury("stranger");
    val probe = deployPool(8, 4);
    stalledDeposit(probe, depositor.address, 4242);
    val probeRes = probe.sendContinueInsert(
        stranger.address,
        stranger.address,
        { value: grams("1"), bounce: true },
    );
    val probeRefund = expectOneRefund(probeRes, probe.address, stranger.address);
    // spent = gas + the refund's forward fee; the refund then gets `forward fee - 1`.
    val tight = grams("1") - probeRefund - 1;

    val pool = deployWithDenomination(DENOMINATION + 1, 8, 4); // another address, same code
    stalledDeposit(pool, depositor.address, 4242);
    val before = balance(pool.address);
    val res = pool.sendContinueInsert(
        stranger.address,
        stranger.address,
        { value: tight, bounce: true },
    );
    expect(res).toHaveSuccessfulTx<ContinueInsert>({ from: stranger.address, to: pool.address });
    expect(pool.getNextIndex()).toEqual(1);
    expectNoMessage(res, pool.address, stranger.address);
    // The leftover (below one forward fee) stays in the pool.
    val gained = balance(pool.address) - before;
    expect(gained >= 0).toBeTrue();
    expect(gained < grams("0.01")).toBeTrue();
}

get fun `test trailing data after refundTo is rejected`() {
    // RF8: refundTo is the only field; nothing else rides on ContinueInsert.
    val pool = deployPool(20, 4);
    stalledDeposit(pool, testing.treasury("depositor").address, 1005);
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
    val pool = deployPool(20, 4);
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

get fun `test the storage share is kept for the first 100 leaves only`() {
    // DV4, DV8: the same amount is sent for leaf 99 and leaf 100; leaf 99 leaves the share in
    // the pool, leaf 100 gets it back with the rest. Depth 7 (128 leaves), 2 steps.
    val pool = deployPool(7, 4);
    val sender = testing.treasury("sender");
    val value = pool.getDepositValue();
    var i = 0;
    while (i < 99) {
        pool.sendDeposit(sender.address, 10 + i, { value, bounce: true });
        i += 1;
    }
    expect(pool.getNextIndex()).toEqual(99);
    expect(pool.getDepositValue()).toEqual(value); // the amount does not depend on the state

    val before99 = balance(pool.address);
    val res99 = pool.sendDeposit(sender.address, 5000, { value, bounce: true });
    val refund99 = expectOneRefund(res99, pool.address, sender.address);
    expectGained(pool, before99, DENOMINATION + STORAGE_SHARE); // leaf 99

    val before100 = balance(pool.address);
    val res100 = pool.sendDeposit(sender.address, 5001, { value, bounce: true });
    val refund100 = expectOneRefund(res100, pool.address, sender.address);
    expectGained(pool, before100, DENOMINATION); // leaf 100: no share
    // The refund of leaf 100 is larger by about the share (gas differs slightly per leaf path).
    expect(refund100 > refund99).toBeTrue();
    expect(pool.getNextIndex()).toEqual(101);
}

get fun `test commitment 0 (the empty leaf) is refused before any change`() {
    // DV7, question 32.
    val pool = deployPool(20, 4);
    val sender = testing.treasury("sender");
    val before = dataHash(pool.address);
    val res = pool.sendDeposit(
        sender.address,
        0,
        { value: pool.getDepositValue(), bounce: true },
    );
    expect(res).toHaveFailedTx({
        to: pool.address,
        exitCode: PoolErrors.CommitmentIsEmptyLeaf as int,
    });
    expect(res).toHaveTx({ from: pool.address, to: sender.address, bounced: true });
    expect(dataHash(pool.address)).toEqual(before);
    expect(pool.getNextIndex()).toEqual(0);
    // Commitment 1 is fine.
    pool.sendDeposit(sender.address, 1, { value: pool.getDepositValue(), bounce: true });
    expect(pool.getNextIndex()).toEqual(1);
}
