// MarkSpent from the pool (step 7.4): after every withdraw check passes, the pool sends one
// message to its nullifier contract: canonical StateInit, address computed from the pool's
// address and the proven nullifier hash, body `MarkSpent { nullifierHash, payout }` with
// payout = recipient | relayer | fee | origin (= sender of the withdraw). Checked bit for bit.
// The reply handling (payout) is step 7.5: until then the pool rejects the reply.
// Threat model M1-M6. INSECURE setup, FAKE notes.

import "@acton/build"
import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/pool"
import "@wrappers/Nullifier.gen"
import "@wrappers/Pool.gen"
import "@tests/lib/withdraw_fixture"

const SPENT_OK_OP = 0x55524f53
const ALREADY_SPENT_OP = 0x55524f41

/// The payout cell, built by hand (not through the contract's struct).
fun expectedPayout(c: ProofCase, origin: address): cell {
    return beginCell()
        .storeAddress(c.recipient)
        .storeAddress(c.relayer)
        .storeUint(c.fee, 128)
        .storeAddress(origin)
        .endCell();
}

fun expectedMarkSpent(c: ProofCase, origin: address): cell {
    return beginCell()
        .storeUint(MARK_SPENT_OP, 32)
        .storeUint(c.nullifierHash, 256)
        .storeRef(expectedPayout(c, origin))
        .endCell();
}

fun reply(op: int, c: ProofCase, origin: address): cell {
    return beginCell()
        .storeUint(op, 32)
        .storeUint(c.nullifierHash, 256)
        .storeRef(expectedPayout(c, origin))
        .endCell();
}

/// The canonical nullifier StateInit, built from Acton's own code build and the data layout.
fun expectedStateInit(pool: address, nullifierHash: int): Cell<StateInit?> {
    val data = beginCell()
        .storeAddress(pool)
        .storeUint(nullifierHash, 256)
        .storeBool(false)
        .endCell();
    val init = StateInit {
        fixedPrefixLength: null,
        special: null,
        code: build("Nullifier"),
        data,
        library: null,
    };
    return (init as StateInit?).toCell();
}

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

get fun `test MarkSpent goes to the computed nullifier with the canonical StateInit and body`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val nullifier = nullifierAddressFor(pool.address, c.nullifierHash);
    // Independent address: Acton's wrapper over the same StateInit.
    val wrapper = Nullifier.fromStorage({
        pool: pool.address,
        nullifierHash: c.nullifierHash,
        spent: false,
    });
    expect(wrapper.address == nullifier).toBeTrue();

    val poolData = dataHash(pool.address);
    val poolBalance = testing.getAccountBalance(pool.address);
    val res = withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);

    expect(res).toHaveSuccessfulTx({ from: relayerWallet, to: pool.address });
    // Exactly one message from the pool: MarkSpent, bounceable, deploying the nullifier.
    expect(res).toHaveTx({
        from: pool.address,
        to: nullifier,
        body: expectedMarkSpent(c, relayerWallet),
        state_init: expectedStateInit(pool.address, c.nullifierHash),
        bounce: true,
        deploy: true,
        value: fun(v: coins) {
            return v > WITHDRAW_MIN_VALUE - grams("0.03") && v < WITHDRAW_MIN_VALUE;
        },
    });
    expect(res).toNotHaveTx({ from: pool.address, to: relayerWallet });
    expect(res).toNotHaveTx({ from: pool.address, to: c.recipient });
    expect(res).toNotHaveTx({ from: pool.address, to: c.relayer });
    // The pool writes nothing and keeps all pooled funds.
    expect(dataHash(pool.address)).toEqual(poolData);
    expect(testing.getAccountBalance(pool.address) >= poolBalance).toBeTrue();
    // The nullifier is now spent.
    expect(wrapper.isSpent()).toBeTrue();
    println("withdraw tx incl. verify and MarkSpent: {} gas", res.at(0).gasUsed);
}

get fun `test origin is the sender of the withdraw message`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(1);
    val someoneElse = testing.treasury("self-withdrawer").address;
    val res = withdrawFrom(pool, someoneElse, c, WITHDRAW_MIN_VALUE);
    expect(res).toHaveTx({
        from: pool.address,
        to: nullifierAddressFor(pool.address, c.nullifierHash),
        body: expectedMarkSpent(c, someoneElse),
    });
}

get fun `test nullifier reply carries the payout back to the pool`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(2); // fee == denomination
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val nullifier = nullifierAddressFor(pool.address, c.nullifierHash);
    val res = withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    expect(res).toHaveTx({
        from: nullifier,
        to: pool.address,
        body: reply(SPENT_OK_OP, c, relayerWallet),
        bounce: false,
    });
    // Until step 7.5 the pool does not handle the reply: it is rejected (non-bounceable, so the
    // value stays in the pool) and nothing is paid. Never deploy this intermediate version.
    expect(res).toHaveFailedTx({ from: nullifier, to: pool.address, exitCode: 63 });
}

get fun `test second withdraw of the same note sends MarkSpent again and gets AlreadySpent`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val nullifier = nullifierAddressFor(pool.address, c.nullifierHash);
    withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    // The pool keeps no spent set: it asks the nullifier again (proofs are re-randomisable, so
    // the pool never relies on proof bytes; uniqueness comes from the nullifier contract).
    val poolBalance = testing.getAccountBalance(pool.address);
    val res = withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    expect(res).toHaveTx({
        from: pool.address,
        to: nullifier,
        body: expectedMarkSpent(c, relayerWallet),
        deploy: false,
    });
    expect(res).toHaveTx({
        from: nullifier,
        to: pool.address,
        body: reply(ALREADY_SPENT_OP, c, relayerWallet),
    });
    expect(res).toNotHaveTx({ from: nullifier, to: pool.address, opcode: SPENT_OK_OP });
    expect(testing.getAccountBalance(pool.address) >= poolBalance).toBeTrue();
}

get fun `test different notes go to different nullifiers`() {
    val (pool, fx) = livePool();
    val a = fx.cases.get(0);
    val b = fx.cases.get(1);
    expect(a.nullifierHash == b.nullifierHash).toBeFalse();
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val resA = withdrawFrom(pool, relayerWallet, a, WITHDRAW_MIN_VALUE);
    val resB = withdrawFrom(pool, relayerWallet, b, WITHDRAW_MIN_VALUE);
    val na = nullifierAddressFor(pool.address, a.nullifierHash);
    val nb = nullifierAddressFor(pool.address, b.nullifierHash);
    expect(na == nb).toBeFalse();
    expect(resA).toHaveTx({ from: pool.address, to: na, deploy: true });
    expect(resB).toHaveTx({ from: pool.address, to: nb, deploy: true });
}

get fun `test rejected withdraw sends no MarkSpent`() {
    val (pool, fx) = livePool();
    var c = fx.cases.get(0);
    c.fee = c.fee - 1; // breaks the proof
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val res = withdrawFrom(pool, relayerWallet, c, WITHDRAW_MIN_VALUE);
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: PoolErrors.WrongProof as int });
    expect(res).toNotHaveTx({ from: pool.address, opcode: MARK_SPENT_OP });
    expect(
        Nullifier
            .fromStorage({
                pool: pool.address,
                nullifierHash: c.nullifierHash,
                spent: false,
            })
            .address ==
            nullifierAddressFor(pool.address, c.nullifierHash),
    ).toBeTrue();
    expect(
        testing.getAccountState(nullifierAddressFor(pool.address, c.nullifierHash)) == null,
    ).toBeTrue();
}
