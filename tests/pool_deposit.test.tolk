// Deposit end to end (step 6.4): parse, value check, insertion over several transactions and
// roots history, against the Rust vectors. Threat model S1-S8. Parameter values are working
// assumptions (spec #5/#6 pending). All notes in the vectors are FAKE.

import "@stdlib/gas-payments"
import "@acton/fs"
import "@acton/io"
import "@acton/emulation/config"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@acton/types/transaction"
import "@contracts/merkle_tree"
import "@contracts/pool"
import "@contracts/poseidon_constants"
import "@wrappers/Pool.gen"
import "@tests/lib/refund"
import "@tests/lib/vectors"

const MERKLE4_BIN = "crates/common/vectors/merkle_depth4.bin"
const MERKLE20_BIN = "crates/common/vectors/merkle_depth20.bin"

const DENOMINATION = 10000000000 // 10 TON
/// Kept by the pool per deposit (`DEPOSIT_STORAGE_SHARE`, spec §26).
const STORAGE_SHARE = 10000000
/// Each step must stay under half of the 1M transaction gas limit (spec.md #2).
const MAX_STEP_GAS = 500000

fun deployPool(depth: int, historySize: int, levelsPerStep: int): Pool {
    val pool = Pool.fromStorage({
        denomination: DENOMINATION,
        depth,
        historySize,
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

fun openVectors(file: string, depth: int, historySize: int): (slice, MerkleVectorHeader) {
    var s = fs.readBytes(file)!;
    val header = loadMerkleHeader(mutate s);
    expect(header.depth).toEqual(depth);
    expect(header.historySize).toEqual(historySize);
    return (s, header);
}

fun deposit(pool: Pool, from: address, commitment: int, value: int): SendResultList {
    return pool.sendDeposit(from, commitment, { value, bounce: true });
}

fun dataHash(addr: address): int {
    val st = testing.getAccountState(addr)!.storage.state;
    if (st is TlbAccountStateActive) {
        return st.stateInit.data!.hash();
    }
    throw 999;
}

fun balance(pool: Pool): int {
    return testing.getAccountBalance(pool.address);
}

/// Every transaction of a deposit trace succeeded; returns (pool transactions, max gas, total gas).
fun stepStats(res: SendResultList): (int, int, int) {
    var count = 0;
    var maxGas = 0;
    var total = 0;
    var i = 0;
    while (i < res.size()) {
        val gas = res.at(i).gasUsed;
        maxGas = max(maxGas, gas);
        total += gas;
        count += 1;
        i += 1;
    }
    return (count, maxGas, total);
}

/// Replays every deposit of a vector file through the pool; after each one the root equals the
/// Rust root, nextIndex advanced, the last `historySize` roots are known, and the pool kept at
/// least the denomination. Returns the pool and the largest step gas.
fun replay(file: string, depth: int, historySize: int, levelsPerStep: int): (Pool, int) {
    val pool = deployPool(depth, historySize, levelsPerStep);
    val (vectors, header) = openVectors(file, depth, historySize);
    var s = vectors;
    expect(pool.getRoot()).toEqual(header.initialRoot);
    val sender = testing.treasury("sender");
    val steps = (depth + levelsPerStep - 1) / levelsPerStep;
    var roots: array<int> = [header.initialRoot];
    var maxStepGas = 0;
    var i = 0;
    while (i < header.count) {
        val (commitment, rootAfter) = loadMerkleDeposit(mutate s, depth);
        val before = balance(pool);
        val res = deposit(pool, sender.address, commitment, pool.getDepositValue());
        expect(res).toHaveSuccessfulTx<Deposit>({ from: sender.address, to: pool.address });
        // Only the unspent fee leaves the pool: one non-bounceable refund to the depositor.
        expectOneRefund(res, pool.address, sender.address);
        val (count, maxGas, _) = stepStats(res);
        expect(count).toEqual(steps + 1); // + the depositor's refund transaction
        expect(maxGas < MAX_STEP_GAS).toBeTrue();
        maxStepGas = max(maxStepGas, maxGas);

        expect(pool.getRoot()).toEqual(rootAfter);
        expect(pool.getNextIndex()).toEqual(i + 1);
        // Conservation: the pool kept exactly the denomination and the storage share (minus the
        // storage fee of these few seconds), the rest went back (RF1, RF6).
        val gained = balance(pool) - before;
        expect(gained <= DENOMINATION + STORAGE_SHARE).toBeTrue();
        expect(gained >= DENOMINATION + STORAGE_SHARE - grams("0.0001")).toBeTrue();

        roots.push(rootAfter);
        val n = roots.size();
        var k = 0;
        while (k < n) {
            val known = pool.isKnownRoot(roots.get(k));
            expect(known).toEqual(k >= n - historySize);
            k += 1;
        }
        i += 1;
    }
    return (pool, maxStepGas);
}

// ----------------------------------------------------------------- roots = Rust vectors

get fun `test depth 4 all 16 deposits match Rust roots in one step each`() {
    val (pool, maxGas) = replay(MERKLE4_BIN, 4, 5, 4);
    println("depth 4, 1 step: max gas = {}", maxGas);
    // The 17th deposit: tree full, rejected and bounced, nothing changes.
    val sender = testing.treasury("sender");
    val before = dataHash(pool.address);
    val res = deposit(pool, sender.address, 1, pool.getDepositValue());
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: MerkleErrors.TreeFull as int });
    expect(res).toHaveTx({ from: pool.address, to: sender.address, bounced: true });
    expect(dataHash(pool.address)).toEqual(before);
    expect(pool.getNextIndex()).toEqual(16);
}

get fun `test depth 4 with continuations matches Rust roots`() {
    // 1 level per step: 4 transactions per deposit.
    replay(MERKLE4_BIN, 4, 5, 1);
}

get fun `test depth 20 first 8 deposits match Rust roots over 5 transactions`() {
    val (pool, maxGas) = replay(MERKLE20_BIN, 20, 30, 4);
    println(
        "depth 20, 5 steps: max gas per step = {}, fee = {} nanoton",
        maxGas,
        calculateGasFee(BASECHAIN, maxGas),
    );
    val state = testing.getAccountState(pool.address)!;
    println(
        "pool storage after 8 deposits: {} cells, {} bits",
        state.storageStat.used.cells,
        state.storageStat.used.bits,
    );
}

// ------------------------------------------------------------ rejections at message level

fun livePool(): Pool {
    return deployPool(20, 30, 4);
}

/// A deposit that must fail with `exitCode`, bounce, and change nothing.
fun expectRejected(pool: Pool, body: cell, value: int, exitCode: int) {
    val sender = testing.treasury("sender");
    val before = dataHash(pool.address);
    val balanceBefore = balance(pool);
    val res = pool.sendAny(sender.address, body, { value, bounce: true });
    expect(res).toHaveFailedTx({ to: pool.address, exitCode });
    expect(res).toHaveTx({ from: pool.address, to: sender.address, bounced: true });
    expect(dataHash(pool.address)).toEqual(before);
    expect(balance(pool) >= balanceBefore).toBeTrue();
}

fun depositBody(commitment: int): cell {
    return beginCell().storeUint(0x55524f44, 32).storeUint(commitment, 256).endCell();
}

get fun `test deposit with wrong value is rejected at message level`() {
    val pool = livePool();
    val exact = pool.getDepositValue();
    val code = PoolErrors.WrongDepositValue as int;
    expectRejected(pool, depositBody(1), exact - 1, code);
    expectRejected(pool, depositBody(1), exact + 1, code);
    expectRejected(pool, depositBody(1), DENOMINATION, code);
    expect(pool.getNextIndex()).toEqual(0);
}

get fun `test deposit with commitment r is rejected at message level`() {
    val pool = livePool();
    expectRejected(
        pool,
        depositBody(BLS_R),
        pool.getDepositValue(),
        PoolErrors.CommitmentNotCanonical as int,
    );
}

get fun `test deposit with an extra ref is rejected at message level`() {
    val pool = livePool();
    val body = beginCell()
        .storeUint(0x55524f44, 32)
        .storeUint(1, 256)
        .storeRef(beginCell().endCell())
        .endCell();
    val sender = testing.treasury("sender");
    val res = pool.sendAny(
        sender.address,
        body,
        { value: pool.getDepositValue(), bounce: true },
    );
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: fun(c: int32) {
            return c != 0;
        } });
    expect(pool.getNextIndex()).toEqual(0);
}

get fun `test deposit before Init is rejected`() {
    val pool = Pool.fromStorage({
        denomination: DENOMINATION,
        depth: 20,
        historySize: 30,
        levelsPerStep: 4,
        tree: null,
    });
    // Deploy with a deposit body instead of Init.
    val deployMessage = createMessage({
        bounce: true,
        value: grams("10.2"), // no getter before Init
        dest: { workchain: BASECHAIN, stateInit: pool.stateInit! },
        body: Deposit { commitment: 1 },
    });
    val sender = testing.treasury("sender");
    val res = net.send(sender.address, deployMessage);
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: PoolErrors.NotInitialized as int });
    expect(res).toHaveTx({ from: pool.address, to: sender.address, bounced: true });
}

get fun `test ContinueInsert with nothing pending is rejected`() {
    val pool = livePool();
    val before = dataHash(pool.address);
    val stranger = testing.treasury("stranger");
    val res = pool.sendContinueInsert(
        stranger.address,
        stranger.address,
        { value: grams("1"), bounce: true },
    );
    expect(res).toHaveFailedTx({
        to: pool.address,
        exitCode: MerkleErrors.NoPendingInsert as int,
    });
    expect(res).toHaveTx({ from: pool.address, to: stranger.address, bounced: true });
    expect(dataHash(pool.address)).toEqual(before);
}

// --------------------------------------------- gas is paid by the message, not the pool (S1)

/// Scales the basechain gas price (flat and per-unit) by `factor`.
fun scaleGasPrice(factor: int) {
    var config = testing.getConfig();
    var prices = config.getGasPrices(BASECHAIN);
    prices.flatGasPrice = prices.flatGasPrice * factor;
    prices.other.gasPrice = prices.other.gasPrice * factor;
    config.setGasPrices(prices, BASECHAIN);
    expect(testing.setConfig(config)).toBeTrue();
}

/// Undoes `scaleGasPrice(factor)`.
fun unscaleGasPrice(factor: int) {
    var config = testing.getConfig();
    var prices = config.getGasPrices(BASECHAIN);
    prices.flatGasPrice = prices.flatGasPrice / factor;
    prices.other.gasPrice = prices.other.gasPrice / factor;
    config.setGasPrices(prices, BASECHAIN);
    expect(testing.setConfig(config)).toBeTrue();
}

get fun `test a deposit priced before a gas price rise is refused and the pool pays nothing`() {
    // S1, DV1: the client read the old getter; the price doubled before the deposit ran. The
    // value check refuses it before any step, so no step runs on pooled funds.
    val pool = deployPool(4, 5, 4);
    val sender = testing.treasury("sender");
    val oldValue = pool.getDepositValue();
    scaleGasPrice(2);
    val before = dataHash(pool.address);
    val balanceBefore = balance(pool);
    val res = pool.sendDeposit(sender.address, 1, { value: oldValue, bounce: true });
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: PoolErrors.WrongDepositValue as int });
    expect(res).toHaveTx({ from: pool.address, to: sender.address, bounced: true });
    expect(dataHash(pool.address)).toEqual(before);
    expect(pool.getNextIndex()).toEqual(0);
    expect(balance(pool) >= balanceBefore).toBeTrue();
    // At the new price the deposit passes.
    pool.sendDeposit(sender.address, 1, { value: pool.getDepositValue(), bounce: true });
    expect(pool.getNextIndex()).toEqual(1);
}

/// Value that pays one step but leaves too little for the next one.
fun oneStepValue(): int {
    return calculateGasFee(BASECHAIN, MAX_STEP_GAS) + grams("0.002");
}

get fun `test stuck insertion blocks deposits and anyone can finish it`() {
    val pool = deployPool(20, 30, 4);
    val (vectors, header) = openVectors(MERKLE20_BIN, 20, 30);
    var s = vectors;
    val (commitment, rootAfter) = loadMerkleDeposit(mutate s, 20);
    val sender = testing.treasury("sender");

    val balanceBefore = balance(pool);
    val value = pool.getDepositValue();
    // The gas price rises ten times while the pool's own continuation is in flight (DV5).
    val chain = testing.createTraceIterationCursor(
        sender.address,
        createMessage({ bounce: true, value, dest: pool.address, body: Deposit { commitment } }),
    );
    expect(
        chain.executeN(1),
    ).toHaveSuccessfulTx<Deposit>({ from: sender.address, to: pool.address });
    scaleGasPrice(10);
    chain.executeAllRemaining();
    unscaleGasPrice(10);
    // The self-continuation ran out of gas: no root yet, nothing leaked.
    expect(pool.getRoot()).toEqual(header.initialRoot);
    expect(pool.getNextIndex()).toEqual(0);
    expect(balance(pool) - balanceBefore >= DENOMINATION).toBeTrue();

    // A second deposit is refused and bounced while the first is pending.
    val other = testing.treasury("other");
    val pendingHash = dataHash(pool.address);
    val res2 = pool.sendDeposit(other.address, 7, { value, bounce: true });
    expect(res2).toHaveFailedTx({ to: pool.address, exitCode: MerkleErrors.InsertPending as int });
    expect(res2).toHaveTx({ from: pool.address, to: other.address, bounced: true });
    expect(dataHash(pool.address)).toEqual(pendingHash);

    // A stranger with too little value cannot advance it at the pool's expense.
    val stranger = testing.treasury("stranger");
    val poorBalance = balance(pool);
    pool.sendContinueInsert(
        stranger.address,
        stranger.address,
        { value: grams("0.001"), bounce: true },
    );
    expect(dataHash(pool.address)).toEqual(pendingHash);
    expect(balance(pool) >= poorBalance).toBeTrue();

    // A stranger who pays for one step gets exactly one step: the following self-continuation
    // must not run on pooled funds, so the insertion is still pending afterwards.
    val oneStepBalance = balance(pool);
    val resOne = pool.sendContinueInsert(
        stranger.address,
        stranger.address,
        { value: oneStepValue(), bounce: true },
    );
    expect(resOne).toHaveSuccessfulTx<ContinueInsert>({
        from: stranger.address,
        to: pool.address,
    });
    expect(pool.getNextIndex()).toEqual(0);
    expect(pool.getRoot()).toEqual(header.initialRoot);
    expect(balance(pool) >= oneStepBalance).toBeTrue();

    // A stranger who pays finishes it with the exact Rust root.
    val res3 = pool.sendContinueInsert(
        stranger.address,
        stranger.address,
        { value: grams("1"), bounce: true },
    );
    expect(res3).toHaveSuccessfulTx<ContinueInsert>({ from: stranger.address, to: pool.address });
    expect(pool.getRoot()).toEqual(rootAfter);
    expect(pool.getNextIndex()).toEqual(1);
    expect(pool.isKnownRoot(rootAfter)).toBeTrue();
}
