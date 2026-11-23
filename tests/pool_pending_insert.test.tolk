// A withdrawal while a deposit's insertion is still in flight (open question 58: on testnet a
// pool's ContinueInsert to itself was delivered 33 min late). Real proofs from the Rust prover
// (INSECURE setup, FAKE notes). Deposits during the wait are refused: pool_deposit's
// `stuck insertion blocks deposits`.

import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/pool"
import "@wrappers/Pool.gen"
import "@tests/lib/refund"
import "@tests/lib/withdraw_fixture"

const SPENT_OK_OP = 0x55524f53

get fun `test a withdrawal is paid while an insertion waits, and the insertion then completes`() {
    val (pool, fx) = livePool();
    val rootBefore = pool.getRoot();
    val depositor = testing.treasury("late-depositor");
    val deposit = createMessage({
        bounce: true,
        value: DENOMINATION + DEPOSIT_FEE,
        dest: pool.address,
        body: Deposit { commitment: 12345 }, // FAKE
    });
    // Only the Deposit transaction runs: its ContinueInsert to the pool stays in flight.
    val chain = testing.createTraceIterationCursor(depositor.address, deposit);
    expect(
        chain.executeN(1),
    ).toHaveSuccessfulTx<Deposit>({ from: depositor.address, to: pool.address });
    expect(pool.getNextIndex()).toEqual(8);
    expect(pool.getRoot()).toEqual(rootBefore);
    val pending = dataHash(pool.address);

    // A withdrawal against the current root (8 completed leaves) goes through meanwhile.
    val c = fx.cases.get(0);
    expect(c.root).toEqual(rootBefore);
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val res = net.send(
        relayerWallet,
        createMessage({ bounce: true, value: WITHDRAW_VALUE, dest: pool.address, body: body(c) }),
    );
    expect(res).toHaveSuccessfulTx({ to: pool.address, opcode: SPENT_OK_OP });
    expect(res).toHaveTx({
        from: pool.address,
        to: c.recipient,
        value: DENOMINATION - c.fee,
        bounce: false,
    });
    // The withdrawal wrote nothing in the pool: the pending insertion is exactly as it was.
    expect(dataHash(pool.address)).toEqual(pending);

    // The late continuation then finishes the insertion and refunds the depositor.
    val rest = chain.executeAllRemaining();
    expect(rest).toHaveSuccessfulTx<ContinueInsert>({ from: pool.address, to: pool.address });
    expectOneRefund(rest, pool.address, depositor.address);
    expect(pool.getNextIndex()).toEqual(9);
    // The root the withdrawal used stays in the history.
    expect(pool.isKnownRoot(rootBefore)).toBeTrue();
}

get fun `test a proof against the pending leaf's future root does not exist yet`() {
    // While the insertion waits, the only roots are those of completed leaves: the pending
    // deposit cannot be withdrawn until it completes (the client shows it as pending).
    val (pool, _) = livePool();
    val rootBefore = pool.getRoot();
    val depositor = testing.treasury("late-depositor");
    val chain = testing.createTraceIterationCursor(
        depositor.address,
        createMessage({
            bounce: true,
            value: DENOMINATION + DEPOSIT_FEE,
            dest: pool.address,
            body: Deposit { commitment: 12345 }, // FAKE
        }),
    );
    chain.executeN(1);
    expect(pool.getRoot()).toEqual(rootBefore);
    chain.executeAllRemaining();
    val rootAfter = pool.getRoot();
    expect(rootAfter != rootBefore).toBeTrue();
    expect(pool.isKnownRoot(rootAfter)).toBeTrue();
}
