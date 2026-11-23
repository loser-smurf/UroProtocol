// Refunds (step 7.6): AlreadySpent from the right nullifier and a bounced MarkSpent both send
// only the rest of the withdraw value back to `origin`; no payout, pooled funds untouched.
// The bounce is produced for real: the trace is run step by step and the basechain gas price
// is raised only while the nullifier's transaction runs, so it runs out of gas.
// Threat model Z1-Z7. INSECURE setup, FAKE notes.

import "@stdlib/gas-payments"
import "@acton/io"
import "@acton/emulation/config"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/message"
import "@contracts/nullifier_types"
import "@contracts/pool"
import "@wrappers/Nullifier.gen"
import "@wrappers/Pool.gen"
import "@tests/lib/withdraw_fixture"

const SPENT_OK_OP = 0x55524f53
const ALREADY_SPENT_OP = 0x55524f41

fun withdrawMessage(pool: Pool, c: ProofCase, value: int): OutMessage {
    return createMessage({ bounce: true, value, dest: pool.address, body: body(c) });
}

fun withdrawFrom(pool: Pool, sender: address, c: ProofCase, value: int): SendResultList {
    return net.send(sender, withdrawMessage(pool, c, value));
}

fun balanceOf(a: address): int {
    return testing.getAccountBalance(a);
}

fun isNullifierSpent(pool: Pool, nullifierHash: int): bool {
    val addr = nullifierAddressFor(pool.address, nullifierHash);
    if (testing.getAccountState(addr) == null) {
        return false;
    }
    return Nullifier.fromAddress(addr).isSpent();
}

// ------------------------------------------------------------------ AlreadySpent

get fun `test AlreadySpent refunds the rest of the value to origin and pays nothing`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    withdrawFrom(pool, testing.treasury("first-relayer").address, c, WITHDRAW_MIN_VALUE);
    val recipientBefore = balanceOf(c.recipient);
    val relayerBefore = balanceOf(c.relayer);
    val poolBefore = balanceOf(pool.address);
    val poolData = dataHash(pool.address);

    val second = testing.treasury("second-relayer").address;
    val res = withdrawFrom(pool, second, c, WITHDRAW_MIN_VALUE);
    val nullifier = nullifierAddressFor(pool.address, c.nullifierHash);
    expect(res).toHaveSuccessfulTx({ from: nullifier, to: pool.address, opcode: ALREADY_SPENT_OP });
    // The refund goes to the sender of the second withdraw, carrying less than it sent.
    expect(res).toHaveTx({
        from: pool.address,
        to: second,
        bounce: false,
        value: fun(v: coins) {
            return v > 0 && v < WITHDRAW_MIN_VALUE;
        },
    });
    expect(res).toNotHaveTx({ from: pool.address, to: c.recipient });
    expect(res).toNotHaveTx({ from: pool.address, to: c.relayer });
    expect(balanceOf(c.recipient)).toEqual(recipientBefore);
    expect(balanceOf(c.relayer)).toEqual(relayerBefore);
    // The pool keeps exactly its balance and writes nothing.
    expect(balanceOf(pool.address)).toEqual(poolBefore);
    expect(dataHash(pool.address)).toEqual(poolData);
}

get fun `test forged AlreadySpent from a stranger is rejected`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    val thief = testing.treasury("thief").address;
    val poolBefore = balanceOf(pool.address);
    val forged = AlreadySpent {
        nullifierHash: c.nullifierHash,
        payout: NullifierPayout {
            recipient: thief,
            relayer: thief,
            fee: 0,
            origin: thief,
        }.toCell(),
    }.toCell();
    val res = net.send(
        thief,
        createMessage({
            bounce: true,
            value: grams("1"),
            dest: pool.address,
            body: forged,
        }),
    );
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: PoolErrors.NotNullifier as int });
    expect(res).toHaveTx({ from: pool.address, to: thief, bounced: true });
    expect(res).toNotHaveTx({ from: pool.address, to: thief, bounced: false });
    expect(balanceOf(pool.address) >= poolBefore).toBeTrue();
}

get fun `test many repeated withdrawals of a spent note never cost the pool`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(1);
    val relayerWallet = testing.treasury("relayer-wallet").address;
    withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    val poolBefore = balanceOf(pool.address);
    repeat (5) {
        val res = withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
        expect(res).toNotHaveTx({ from: pool.address, to: c.recipient });
    }
    expect(balanceOf(pool.address)).toEqual(poolBefore);
}

// ------------------------------------------------------------------ bounced MarkSpent

/// Scales the basechain gas price (flat and per-unit) by `factor`; returns the original config.
fun scaleGasPrice(factor: int): BlockchainConfigMap {
    val original = testing.getConfig();
    var config = original;
    var prices = config.getGasPrices(BASECHAIN);
    prices.flatGasPrice = prices.flatGasPrice * factor;
    prices.other.gasPrice = prices.other.gasPrice * factor;
    config.setGasPrices(prices, BASECHAIN);
    expect(testing.setConfig(config)).toBeTrue();
    return original;
}

/// Value of the first outgoing message of a transaction.
fun firstOutValue(r: SendResult): coins {
    val m = (r.outMessages.get(0) as Cell<TlbMessage>).load();
    val info = m.info;
    if (info is TlbInternalMessage) {
        return info.value.grams;
    }
    throw 998;
}

/// Runs a withdraw step by step: the pool's transaction at normal prices, the nullifier's
/// transaction with the gas price scaled by `factor`, the rest at normal prices again.
fun withdrawWithScaledNullifierGas(
    pool: Pool,
    sender: address,
    c: ProofCase,
    factor: int,
): (SendResultList, SendResultList, SendResultList) {
    val cursor = testing.createTraceIterationCursor(
        sender,
        withdrawMessage(pool, c, WITHDRAW_MIN_VALUE),
    );
    val first = cursor.executeN(1);
    val original = scaleGasPrice(factor);
    val second = cursor.executeN(1);
    expect(testing.setConfig(original)).toBeTrue();
    val rest = cursor.executeAllRemaining();
    return (first, second, rest);
}

/// Gas used by a nullifier deploy + MarkSpent, measured on a normal withdraw of another note.
fun nullifierGas(pool: Pool, reference: ProofCase): int {
    val res = withdrawFrom(
        pool,
        testing.treasury("reference").address,
        reference,
        WITHDRAW_MIN_VALUE,
    );
    expect(res).toHaveSuccessfulTx({ from: pool.address, opcode: MARK_SPENT_OP });
    return res.at(1).gasUsed; // [0] pool, [1] nullifier
}

/// Real out-of-gas in the nullifier: TON burns the whole message value on gas, so no bounce
/// can be paid and nothing comes back to origin. Nothing is marked and nothing is paid: the note
/// stays withdrawable, and pooled funds are untouched.
get fun `test nullifier out of gas: nothing marked, nothing paid, note still withdrawable`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val nullifier = nullifierAddressFor(pool.address, c.nullifierHash);
    val poolBefore = balanceOf(pool.address);
    val poolData = dataHash(pool.address);

    val (first, second, rest) = withdrawWithScaledNullifierGas(pool, relayerWallet, c, 1000);
    expect(first).toHaveSuccessfulTx({ from: relayerWallet, to: pool.address });
    expect(second).toHaveFailedTx({ from: pool.address, to: nullifier, exitCode: -14 });
    expect(isNullifierSpent(pool, c.nullifierHash)).toBeFalse();
    // No bounce could be paid: the whole value went to gas.
    expect(rest).toNotHaveTx({ from: nullifier, to: pool.address });
    expect(balanceOf(pool.address)).toEqual(poolBefore);
    expect(dataHash(pool.address)).toEqual(poolData);

    val retry = withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    expect(retry).toHaveTx({ from: pool.address, to: c.recipient, value: DENOMINATION - c.fee });
    expect(isNullifierSpent(pool, c.nullifierHash)).toBeTrue();
}

/// The nullifier's computation succeeds but too little value is left for its storage reserve:
/// the action phase fails, MarkSpent bounces with the remaining value (RichBounce), and the pool
/// sends that value to origin. Nothing is marked or paid; the note stays withdrawable.
get fun `test bounced MarkSpent refunds origin, pays nothing, and the note stays withdrawable`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    val gas = nullifierGas(pool, fx.cases.get(1));
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val nullifier = nullifierAddressFor(pool.address, c.nullifierHash);
    val poolBefore = balanceOf(pool.address);
    val poolData = dataHash(pool.address);

    // Step by step: run the pool's transaction, read the value it forwards, then scale the gas
    // price so the nullifier keeps only 0.005 TON (< NULLIFIER_RESERVE = 0.01 TON) after gas.
    val cursor = testing.createTraceIterationCursor(
        relayerWallet,
        withdrawMessage(pool, c, WITHDRAW_MIN_VALUE),
    );
    val first = cursor.executeN(1);
    expect(first).toHaveSuccessfulTx({ from: relayerWallet, to: pool.address });
    val forwarded = firstOutValue(first.at(0));
    val factor = (forwarded - grams("0.005")) / calculateGasFee(BASECHAIN, gas);
    expect(factor > 1).toBeTrue();
    val original = scaleGasPrice(factor);
    val second = cursor.executeN(1);
    expect(testing.setConfig(original)).toBeTrue();
    val rest = cursor.executeAllRemaining();

    // Compute succeeded (exit 0), the reserve failed in the action phase: aborted and bounced.
    expect(second).toHaveTx({ from: pool.address, to: nullifier, exitCode: 0, success: false });
    expect(isNullifierSpent(pool, c.nullifierHash)).toBeFalse();
    // The pool handled the bounce: refund to origin only.
    expect(rest).toHaveSuccessfulTx({ from: nullifier, to: pool.address, bounced: true });
    expect(rest).toHaveTx({
        from: pool.address,
        to: relayerWallet,
        bounce: false,
        value: fun(v: coins) {
            return v > 0 && v < grams("0.005");
        },
    });
    expect(rest).toNotHaveTx({ from: pool.address, to: c.recipient });
    expect(rest).toNotHaveTx({ from: pool.address, to: c.relayer });
    expect(rest).toNotHaveTx({ opcode: SPENT_OK_OP });
    expect(balanceOf(pool.address)).toEqual(poolBefore);
    expect(dataHash(pool.address)).toEqual(poolData);
    println("nullifier gas {}, price factor {}, bounce handled", gas, factor);

    // The note is not burnt: a normal withdraw now pays out.
    val retry = withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    expect(retry).toHaveTx({ from: pool.address, to: c.recipient, value: DENOMINATION - c.fee });
    expect(isNullifierSpent(pool, c.nullifierHash)).toBeTrue();
    expect(balanceOf(pool.address)).toEqual(poolBefore - DENOMINATION);
}

get fun `test emulator storage freeze and delete limits`() {
    // Recorded for open question 38 (emulator config, not the live network).
    val prices = testing.getConfig().getGasPrices(BASECHAIN);
    println(
        "basechain freeze_due_limit = {}, delete_due_limit = {}",
        prices.other.freezeDueLimit,
        prices.other.deleteDueLimit,
    );
}
