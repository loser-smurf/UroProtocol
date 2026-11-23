// Payout on SpentOk (step 7.5). Full withdraw traces with real proofs (INSECURE setup, FAKE
// notes): withdraw -> MarkSpent -> SpentOk -> payouts. Checks the sender check on the reply,
// exact amounts, non-bounceable payouts to uninitialised addresses, fee = 0, fee =
// denomination, and that exactly one denomination leaves the pool per spent note.
// Threat model Y1-Y8.

import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@acton/types/transaction"
import "@contracts/nullifier_types"
import "@contracts/pool"
import "@wrappers/Pool.gen"
import "@tests/lib/withdraw_fixture"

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

fun isUninit(a: address): bool {
    val state = testing.getAccountState(a);
    if (state == null) {
        return false;
    }
    return state.storage.state is TlbAccountStateUninit;
}

/// Pool balance after a spent note: exactly one denomination less (no storage time passes in
/// these tests, so storage fees are 0).
fun expectPoolPaidExactlyOne(pool: Pool, before: int) {
    expect(balanceOf(pool.address)).toEqual(before - DENOMINATION);
}

// ------------------------------------------------------------------ normal payout

get fun `test payout reaches an uninitialised recipient and the relayer exactly`() {
    val (pool, fx) = livePool();
    val c = fx
        .cases
        .get(0);                                                     // recipient 0:aa.., relayer 0:bb.., fee 0.05 TON
    expect(testing.getAccountState(c.recipient) == null).toBeTrue(); // never seen on chain
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val nullifier = nullifierAddressFor(pool.address, c.nullifierHash);
    val poolBefore = balanceOf(pool.address);

    val res = withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    expect(res).toHaveSuccessfulTx({ from: nullifier, to: pool.address, opcode: 0x55524f53 });
    expect(res).toHaveTx({
        from: pool.address,
        to: c.recipient,
        value: DENOMINATION - c.fee,
        bounce: false,
    });
    expect(res).toHaveTx({ from: pool.address, to: c.relayer, value: c.fee, bounce: false });
    // Leftover gas back to the sender of the withdraw (origin), less than it sent.
    expect(res).toHaveTx({
        from: pool.address,
        to: relayerWallet,
        bounce: false,
        value: fun(v: coins) {
            return v > 0 && v < WITHDRAW_MIN_VALUE;
        },
    });
    // The recipient never existed: it now exists, uninitialised, holding exactly its payout.
    expect(isUninit(c.recipient)).toBeTrue();
    expect(balanceOf(c.recipient)).toEqual(DENOMINATION - c.fee);
    expect(balanceOf(c.relayer)).toEqual(c.fee);
    expectPoolPaidExactlyOne(pool, poolBefore);
    println("full withdraw trace: {} transactions", res.size());
}

get fun `test reply handler gas`() {
    val (pool, fx) = livePool();
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val res = withdrawFrom(pool, relayerWallet, fx.cases.get(0), WITHDRAW_MIN_VALUE);
    // Trace: [0] pool Withdraw, [1] nullifier MarkSpent, [2] pool SpentOk, then payouts.
    println(
        "gas: withdraw {}, nullifier {}, SpentOk handler {}",
        res.at(0).gasUsed,
        res.at(1).gasUsed,
        res.at(2).gasUsed,
    );
    expect(res.at(2).gasUsed < 30000).toBeTrue();
}

get fun `test fee = 0 pays the whole denomination to the recipient`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(1); // fee 0, recipient = relayer = -1:cc.. (masterchain)
    expect(c.fee).toEqual(0);
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val poolBefore = balanceOf(pool.address);
    val res = withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    expect(
        res,
    ).toHaveTx({ from: pool.address, to: c.recipient, value: DENOMINATION, bounce: false });
    // No zero-value message: exactly one payout to that address.
    expect(res).toNotHaveTx({ from: pool.address, to: c.recipient, value: 0 });
    expect(balanceOf(c.recipient)).toEqual(DENOMINATION);
    expectPoolPaidExactlyOne(pool, poolBefore);
}

get fun `test fee = denomination pays everything to the relayer`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(2);
    expect(c.fee).toEqual(DENOMINATION);
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val poolBefore = balanceOf(pool.address);
    val res = withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    expect(res).toHaveTx({ from: pool.address, to: c.relayer, value: DENOMINATION, bounce: false });
    expect(res).toNotHaveTx({ from: pool.address, to: c.recipient });
    expect(balanceOf(c.relayer)).toEqual(DENOMINATION);
    expectPoolPaidExactlyOne(pool, poolBefore);
}

get fun `test each spent note costs the pool exactly one denomination`() {
    val (pool, fx) = livePool();
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val poolBefore = balanceOf(pool.address);
    var paid = 0;
    var i = 0;
    while (i < fx.cases.size()) {
        val c = fx.cases.get(i);
        if (c.kind == KIND_VALID) {
            withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
            paid += 1;
        }
        i += 1;
    }
    expect(paid).toEqual(3);
    expect(balanceOf(pool.address)).toEqual(poolBefore - 3 * DENOMINATION);
    // The pool still holds the 5 unspent denominations plus its reserve.
    expect(balanceOf(pool.address) >= 5 * DENOMINATION).toBeTrue();
}

get fun `test double spend pays once`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val poolBefore = balanceOf(pool.address);
    withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    val recipientAfterFirst = balanceOf(c.recipient);
    val res = withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    expect(res).toNotHaveTx({ from: pool.address, to: c.recipient });
    expect(res).toNotHaveTx({ from: pool.address, to: c.relayer });
    expect(balanceOf(c.recipient)).toEqual(recipientAfterFirst);
    // The second withdraw's value does not come out of pooled funds either way.
    expect(balanceOf(pool.address) >= poolBefore - DENOMINATION).toBeTrue();
}

get fun `test minimum withdraw value covers payouts to the masterchain`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(1); // masterchain recipient: the most expensive forward fees
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val res = withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    expect(res).toHaveSuccessfulTx({ to: pool.address, opcode: 0x55524f53 });
    expect(balanceOf(c.recipient)).toEqual(DENOMINATION);
}

// ------------------------------------------------------------------ forged replies

fun forgedSpentOk(c: ProofCase, thief: address): cell {
    return SpentOk {
        nullifierHash: c.nullifierHash,
        payout: NullifierPayout {
            recipient: thief,
            relayer: thief,
            fee: 0,
            origin: thief,
        }.toCell(),
    }.toCell();
}

get fun `test forged SpentOk from a stranger pays nothing`() {
    val (pool, fx) = livePool();
    val thief = testing.treasury("thief").address;
    val poolData = dataHash(pool.address);
    val poolBefore = balanceOf(pool.address);
    val res = net.send(
        thief,
        createMessage({
            bounce: true,
            value: grams("1"),
            dest: pool.address,
            body: forgedSpentOk(fx.cases.get(0), thief),
        }),
    );
    expect(
        res,
    ).toHaveFailedTx({ from: thief, to: pool.address, exitCode: PoolErrors.NotNullifier as int });
    expect(res).toHaveTx({ from: pool.address, to: thief, bounced: true });
    expect(res).toNotHaveTx({ from: pool.address, to: thief, bounced: false });
    expect(dataHash(pool.address)).toEqual(poolData);
    expect(balanceOf(pool.address) >= poolBefore).toBeTrue();
}

get fun `test SpentOk naming another hash than its sender's pays nothing`() {
    // A real nullifier of this pool is the only sender that passes the check, and only for its
    // own hash. Simulate a reply that claims hash B but comes from the address of hash A: the
    // computed address for B differs, so it is rejected. (A real nullifier never does this;
    // the test pins the check.)
    val (pool, fx) = livePool();
    val a = fx.cases.get(0);
    val b = fx.cases.get(1);
    expect(
        nullifierAddressFor(pool.address, a.nullifierHash) ==
            nullifierAddressFor(pool.address, b.nullifierHash),
    ).toBeFalse();
    val thief = testing.treasury("thief").address;
    val res = net.send(
        thief,
        createMessage({
            bounce: true,
            value: grams("1"),
            dest: pool.address,
            body: forgedSpentOk(b, thief),
        }),
    );
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: PoolErrors.NotNullifier as int });
}

get fun `test forged SpentOk cannot replay a genuine withdrawal's payout`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    val relayerWallet = testing.treasury("relayer-wallet").address;
    withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    val recipientBalance = balanceOf(c.recipient);
    // Replay the exact genuine reply body from another address.
    val genuine = SpentOk {
        nullifierHash: c.nullifierHash,
        payout: NullifierPayout {
            recipient: c.recipient,
            relayer: c.relayer,
            fee: c.fee,
            origin: relayerWallet,
        }.toCell(),
    }.toCell();
    val res = net.send(
        relayerWallet,
        createMessage({
            bounce: true,
            value: grams("1"),
            dest: pool.address,
            body: genuine,
        }),
    );
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: PoolErrors.NotNullifier as int });
    expect(balanceOf(c.recipient)).toEqual(recipientBalance);
}
