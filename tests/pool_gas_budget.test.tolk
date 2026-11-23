// Gas budget of the whole withdraw chain (step 7.7): withdraw in the pool -> MarkSpent in the
// nullifier -> SpentOk in the pool -> payouts. The pool computes the minimum withdraw value from
// gas and size bounds (spec §18) with the network's current prices. Checked here:
// - every transaction and message of the chain stays within its bound, for every valid case
//   (incl. both payouts to the masterchain) and for every roots history size;
// - exactly the minimum runs the whole chain to the payout; one nanoton less is rejected by the
//   first check, before the proof, and the nullifier is never touched;
// - the minimum follows the gas price.
// Threat model G1-G5. INSECURE setup, FAKE notes.

import "@stdlib/gas-payments"
import "@acton/io"
import "@acton/emulation/config"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@contracts/nullifier_types"
import "@contracts/pool"
import "@wrappers/Nullifier.gen"
import "@wrappers/Pool.gen"
import "@tests/lib/withdraw_fixture"

const SPENT_OK_OP = 0x55524f53
const ALREADY_SPENT_OP = 0x55524f41

fun withdrawFrom(pool: Pool, sender: address, c: ProofCase, value: int): SendResultList {
    return net.send(
        sender,
        createMessage({
            bounce: true,
            value,
            dest: pool.address,
            body: body(c),
        }),
    );
}

fun balanceOf(a: address): int {
    return testing.getAccountBalance(a);
}

/// Bits and cells of the `i`-th outgoing message without its root cell (what the forward fee
/// is charged on).
fun outMessageFwdSize(r: SendResult, i: int): (int, int) {
    val c = r.outMessages.get(i) as cell;
    val (cells, bits, _) = c.calculateSizeStrict(1000);
    return (bits - c.beginParse().remainingBitsCount(), cells - 1);
}

/// The withdraw transaction's gas budget for a pool with `historySize` roots.
fun withdrawGasBudget(historySize: int): int {
    return WITHDRAW_GAS_BASE + WITHDRAW_GAS_PER_ROOT * historySize;
}

/// The formula of spec §18, recomputed here from the contract's bounds (basechain pool).
fun expectedMinValue(historySize: int): int {
    return calculateGasFee(BASECHAIN, withdrawGasBudget(historySize)) +
        calculateForwardFee(BASECHAIN, MARK_SPENT_FWD_BITS, MARK_SPENT_FWD_CELLS) +
        calculateGasFee(BASECHAIN, NULLIFIER_GAS) +
        NULLIFIER_RESERVE +
        calculateForwardFee(BASECHAIN, REPLY_FWD_BITS, REPLY_FWD_CELLS) +
        calculateGasFee(BASECHAIN, SPENT_OK_GAS) +
        2 * calculateForwardFee(MASTERCHAIN, 0, 0);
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

// ------------------------------------------------------------------ the bounds hold

get fun `test minimum withdraw value is the budget formula at current prices`() {
    val (pool, _) = livePool();
    val min = pool.getWithdrawMinValue();
    expect(min).toEqual(expectedMinValue(30));
    // Far below the 0.2 TON the earlier steps used; the tests' WITHDRAW_VALUE stays above it.
    expect(min < WITHDRAW_VALUE).toBeTrue();
    println("withdraw minimum (history 30): {} nanoton", min);
}

get fun `test every transaction of the chain stays within its budget`() {
    val (pool, fx) = livePool();
    val relayerWallet = testing.treasury("relayer-wallet").address;
    var i = 0;
    var checked = 0;
    while (i < fx.cases.size()) {
        val c = fx.cases.get(i);
        if (c.kind == KIND_VALID) {
            val res = withdrawFrom(pool, relayerWallet, c, WITHDRAW_VALUE);
            expect(res).toHaveSuccessfulTx({ to: pool.address, opcode: SPENT_OK_OP });
            // [0] pool Withdraw, [1] nullifier MarkSpent, [2] pool SpentOk.
            expect(res.at(0).gasUsed <= withdrawGasBudget(30)).toBeTrue();
            expect(res.at(1).gasUsed <= NULLIFIER_GAS).toBeTrue();
            expect(res.at(2).gasUsed <= SPENT_OK_GAS).toBeTrue();
            val (msBits, msCells) = outMessageFwdSize(res.at(0), 0);
            expect(msBits <= MARK_SPENT_FWD_BITS && msCells <= MARK_SPENT_FWD_CELLS).toBeTrue();
            val (rBits, rCells) = outMessageFwdSize(res.at(1), 0);
            expect(rBits <= REPLY_FWD_BITS && rCells <= REPLY_FWD_CELLS).toBeTrue();
            println(
                "case {}: withdraw {} / nullifier {} / SpentOk {} gas",
                i,
                res.at(0).gasUsed,
                res.at(1).gasUsed,
                res.at(2).gasUsed,
            );
            println(
                "  MarkSpent {} bits {} cells; reply {} bits {} cells",
                msBits,
                msCells,
                rBits,
                rCells,
            );
            // The AlreadySpent branch is cheaper than SpentOk in every transaction.
            val again = withdrawFrom(pool, relayerWallet, c, WITHDRAW_VALUE);
            expect(again).toHaveSuccessfulTx({ to: pool.address, opcode: ALREADY_SPENT_OP });
            expect(again.at(1).gasUsed <= res.at(1).gasUsed).toBeTrue();
            expect(again.at(2).gasUsed <= res.at(2).gasUsed).toBeTrue();
            checked += 1;
        }
        i += 1;
    }
    expect(checked).toEqual(4);
}

/// Gas of a withdraw rejected at the root check (a root not in the history: the whole history
/// is unpacked and scanned) on a fresh pool with these parameters.
fun rootRejectGas(depth: int, historySize: int): int {
    useTestnet();
    val fx = loadFixture();
    val pool = deployPool({
        denomination: DENOMINATION,
        depositFee: DEPOSIT_FEE,
        depth,
        historySize,
        levelsPerStep: 1,
        tree: null,
    });
    var c = fx.cases.get(0);
    c.root = c.root + 1;
    val res = withdrawFrom(pool, testing.treasury("relayer-wallet").address, c, WITHDRAW_VALUE);
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: PoolErrors.UnknownRoot as int });
    return res.at(0).gasUsed;
}

get fun `test withdraw budget covers every roots history size`() {
    // A valid withdraw on a pool with history h costs at most:
    //   (scan of all h slots, = rejection at the root check on that pool)
    // + (everything after the scan, measured on the canonical pool: valid gas - its own scan)
    // The canonical pool's own scan is bounded below by the rejection gas minus 30 slots, so
    //   valid(h) <= reject(h) + valid(30) - reject(30) + 30 * WITHDRAW_GAS_PER_ROOT.
    val (pool, fx) = livePool();
    val relayerWallet = testing.treasury("relayer-wallet").address;
    var valid30 = 0;
    var i = 0;
    while (i < fx.cases.size()) {
        val c = fx.cases.get(i);
        if (c.kind == KIND_VALID) {
            val g = withdrawFrom(pool, relayerWallet, c, WITHDRAW_VALUE).at(0).gasUsed;
            valid30 = max(valid30, g);
        }
        i += 1;
    }
    val reject30 = rootRejectGas(20, 30);
    val after = valid30 - reject30 + 30 * WITHDRAW_GAS_PER_ROOT;
    // Every allowed history size (1..=255), not an extrapolation: the scan grows slightly
    // faster than linearly near 255.
    var minMargin = withdrawGasBudget(255);
    var h = 1;
    while (h <= 255) {
        val scan = h == 30 ? reject30 : rootRejectGas(20, h);
        val margin = withdrawGasBudget(h) - (scan + after);
        expect(margin >= 0).toBeTrue();
        minMargin = min(minMargin, margin);
        if (h == 1 || h == 30 || h == 128 || h == 255) {
            println("history {}: bound {} <= budget {}", h, scan + after, withdrawGasBudget(h));
        }
        h += 1;
    }
    println("smallest margin over all history sizes: {} gas", minMargin);
    // The tree depth does not change the withdraw gas.
    expect(rootRejectGas(1, 30)).toEqual(rootRejectGas(32, 30));
}

// ------------------------------------------------------------------ exactly at the minimum

get fun `test exactly the minimum pays out every valid case`() {
    val (pool, fx) = livePool();
    val min = pool.getWithdrawMinValue();
    val relayerWallet = testing.treasury("relayer-wallet").address;
    var i = 0;
    while (i < fx.cases.size()) {
        val c = fx.cases.get(i);
        if (c.kind == KIND_VALID) {
            val poolBefore = balanceOf(pool.address);
            val recipientBefore = balanceOf(c.recipient);
            val relayerBefore = balanceOf(c.relayer);
            val res = withdrawFrom(pool, relayerWallet, c, min);
            expect(res).toHaveSuccessfulTx({ from: pool.address, opcode: MARK_SPENT_OP });
            expect(res).toHaveSuccessfulTx({ to: pool.address, opcode: SPENT_OK_OP });
            if (c.recipient == c.relayer) {
                expect(balanceOf(c.recipient)).toEqual(recipientBefore + DENOMINATION);
            } else {
                expect(balanceOf(c.recipient)).toEqual(recipientBefore + DENOMINATION - c.fee);
                expect(balanceOf(c.relayer)).toEqual(relayerBefore + c.fee);
            }
            expect(
                Nullifier.fromAddress(nullifierAddressFor(pool.address, c.nullifierHash)).isSpent(),
            ).toBeTrue();
            // Exactly one denomination leaves; nothing else of the pool's funds.
            expect(balanceOf(pool.address)).toEqual(poolBefore - DENOMINATION);
            println("case {} at the minimum {}: {} transactions", i, min, res.size());
        }
        i += 1;
    }
}

get fun `test one nanoton below the minimum is rejected first and the nullifier is untouched`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(3); // both payouts to the masterchain
    val min = pool.getWithdrawMinValue();
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val nullifier = nullifierAddressFor(pool.address, c.nullifierHash);
    val poolBefore = balanceOf(pool.address);
    val poolData = dataHash(pool.address);

    val res = withdrawFrom(pool, relayerWallet, c, min - 1);
    expect(res).toHaveFailedTx({
        from: relayerWallet,
        to: pool.address,
        exitCode: PoolErrors.WithdrawValueTooLow as int,
    });
    // The first check: rejected before the proof is verified (that alone is > 100 000 gas).
    expect(res.at(0).gasUsed < 20000).toBeTrue();
    expect(res).toNotHaveTx({ from: pool.address, to: nullifier });
    expect(res).toHaveTx({ from: pool.address, to: relayerWallet, bounced: true });
    expect(res.size()).toEqual(2);
    expect(testing.getAccountState(nullifier) == null).toBeTrue();
    expect(balanceOf(pool.address)).toEqual(poolBefore);
    expect(dataHash(pool.address)).toEqual(poolData);

    // The note is still there: exactly the minimum pays it out.
    val ok = withdrawFrom(pool, relayerWallet, c, min);
    expect(ok).toHaveTx({ from: pool.address, to: c.recipient, value: DENOMINATION - c.fee });
    expect(ok).toHaveTx({ from: pool.address, to: c.relayer, value: c.fee });
}

get fun `test AlreadySpent at the minimum costs the pool nothing`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    val min = pool.getWithdrawMinValue();
    val relayerWallet = testing.treasury("relayer-wallet").address;
    withdrawFrom(pool, relayerWallet, c, min);
    val poolBefore = balanceOf(pool.address);
    val res = withdrawFrom(pool, relayerWallet, c, min);
    expect(res).toHaveSuccessfulTx({ to: pool.address, opcode: ALREADY_SPENT_OP });
    expect(res).toHaveTx({ from: pool.address, to: relayerWallet, bounce: false });
    expect(res).toNotHaveTx({ from: pool.address, to: c.recipient });
    expect(balanceOf(pool.address)).toEqual(poolBefore);
}

// ------------------------------------------------------------------ prices change

get fun `test minimum follows the gas price`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    val oldMin = pool.getWithdrawMinValue();
    scaleGasPrice(3);
    val newMin = pool.getWithdrawMinValue();
    expect(newMin > oldMin).toBeTrue();
    expect(newMin).toEqual(expectedMinValue(30));
    println("minimum at 3x gas price: {} (was {})", newMin, oldMin);
    // The old minimum is no longer enough: rejected first, nothing sent to the nullifier.
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val res = withdrawFrom(pool, relayerWallet, c, oldMin);
    expect(
        res,
    ).toHaveFailedTx({ to: pool.address, exitCode: PoolErrors.WithdrawValueTooLow as int });
    expect(res).toNotHaveTx({ from: pool.address, opcode: MARK_SPENT_OP });
    // The new minimum runs the whole chain at the new prices.
    val ok = withdrawFrom(pool, relayerWallet, c, newMin);
    expect(ok).toHaveTx({ from: pool.address, to: c.recipient, value: DENOMINATION - c.fee });
}
