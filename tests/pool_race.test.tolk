// Races and double spends (step 7.8). Two withdrawals of one note are run as two message
// chains interleaved step by step (Acton trace cursors), in every possible order: both pool
// transactions before either nullifier transaction is "the same block" on the pool's shard.
// Exactly one is paid; the other gets AlreadySpent and the rest of its value back. Then the
// duplicate commitment of step 6.8: the note behind two equal leaves is withdrawable once.
// Threat model R1-R6. INSECURE setup, FAKE notes.

import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@acton/types/message"
import "@contracts/pool"
import "@wrappers/Nullifier.gen"
import "@wrappers/Pool.gen"
import "@tests/lib/withdraw_fixture"

const SPENT_OK_OP = 0x55524f53
const ALREADY_SPENT_OP = 0x55524f41

/// Steps of one withdraw chain run one at a time: [0] pool Withdraw, [1] nullifier MarkSpent,
/// [2] pool reply handler; then the payouts or the refund.
const CHAIN_STEPS = 3

fun withdrawMessage(pool: Pool, c: ProofCase): OutMessage {
    return createMessage({
        bounce: true,
        value: WITHDRAW_VALUE,
        dest: pool.address,
        body: body(c),
    });
}

fun withdrawFrom(pool: Pool, sender: address, c: ProofCase): SendResultList {
    return net.send(sender, withdrawMessage(pool, c));
}

/// Destination and opcode of the single message a transaction sent (still undelivered).
fun sentMessage(res: SendResultList): (address, int) {
    expect(res.size()).toEqual(1);
    val out = res.at(0).outMessages;
    expect(out.size()).toEqual(1);
    val m = (out.get(0) as Cell<TlbMessage>).load();
    val info = m.info;
    if (info is TlbInternalMessage) {
        return (info.dest, m.loadBody().preloadUint(32));
    }
    throw 997;
}

fun balanceOf(a: address): int {
    return testing.getAccountBalance(a);
}

fun isSpent(pool: Pool, nullifierHash: int): bool {
    val addr = nullifierAddressFor(pool.address, nullifierHash);
    if (testing.getAccountState(addr) == null) {
        return false;
    }
    return Nullifier.fromAddress(addr).isSpent();
}

/// One side of a race: who sends which proof, and what its chain produced.
struct Side {
    sender: address
    c: ProofCase
    /// The reply step ([2]): SpentOk or AlreadySpent in the pool.
    reply: SendResultList?
    /// Everything after the reply step: payouts and leftover, or the refund.
    rest: SendResultList?
}

/// Runs the chains of `a` and `b` interleaved by `order`: bit k (k = 0..5) set means step k of
/// the interleaving is taken from `a`. Exactly CHAIN_STEPS bits must be set. Returns the sides
/// and whether `a` reached the nullifier first.
fun race(pool: Pool, a: Side, b: Side, order: int): (Side, Side, bool) {
    val ca = testing.createTraceIterationCursor(a.sender, withdrawMessage(pool, a.c));
    val cb = testing.createTraceIterationCursor(b.sender, withdrawMessage(pool, b.c));
    var ra = a;
    var rb = b;
    var stepA = 0;
    var stepB = 0;
    var firstToNullifier = -1; // 0 = a, 1 = b
    var k = 0;
    while (k < 2 * CHAIN_STEPS) {
        val fromA = ((order >> k) & 1) == 1;
        val cursor = fromA ? ca : cb;
        val step = fromA ? stepA : stepB;
        val res = cursor.executeN(1);
        expect(res.size()).toEqual(1);
        if (step == 0) {
            // Every check passes on both: the pool keeps no spent set.
            expect(res).toHaveSuccessfulTx({ to: pool.address });
            val (_, op) = sentMessage(res);
            expect(op).toEqual(MARK_SPENT_OP);
        }
        if (step == 1 && firstToNullifier < 0) {
            firstToNullifier = fromA ? 0 : 1;
        }
        if (step == 2) {
            if (fromA) {
                ra.reply = res;
            } else {
                rb.reply = res;
            }
        }
        if (fromA) {
            stepA += 1;
        } else {
            stepB += 1;
        }
        k += 1;
    }
    expect(stepA).toEqual(CHAIN_STEPS);
    expect(stepB).toEqual(CHAIN_STEPS);
    ra.rest = ca.executeAllRemaining();
    rb.rest = cb.executeAllRemaining();
    return (ra, rb, firstToNullifier == 0);
}

/// The winner was paid (SpentOk, payouts), the loser got AlreadySpent and only its refund.
fun expectPaidOnce(pool: Pool, winner: Side, loser: Side) {
    expect(winner.reply!).toHaveSuccessfulTx({ to: pool.address, opcode: SPENT_OK_OP });
    expect(loser.reply!).toHaveSuccessfulTx({ to: pool.address, opcode: ALREADY_SPENT_OP });
    if (winner.c.fee < DENOMINATION) {
        expect(winner.rest!).toHaveTx({
            from: pool.address,
            to: winner.c.recipient,
            value: DENOMINATION - winner.c.fee,
        });
    }
    // The loser: no payout to anyone, the rest of its value back to its sender.
    expect(loser.rest!).toNotHaveTx({ from: pool.address, to: loser.c.recipient });
    expect(loser.rest!).toNotHaveTx({ from: pool.address, to: loser.c.relayer });
    expect(loser.rest!).toHaveTx({
        from: pool.address,
        to: loser.sender,
        bounce: false,
        value: fun(v: coins) {
            return v > 0 && v < WITHDRAW_VALUE;
        },
    });
}

/// All 20 interleavings of two 3-step chains (6-bit masks with 3 bits set).
fun interleavings(): array<int> {
    var out: array<int> = [];
    var m = 0;
    while (m < 64) {
        var bits = 0;
        var i = 0;
        while (i < 6) {
            bits += (m >> i) & 1;
            i += 1;
        }
        if (bits == CHAIN_STEPS) {
            out.push(m);
        }
        m += 1;
    }
    return out;
}

/// Runs every interleaving of `ca` (from relayer A) and `cb` (from relayer B) against the same
/// pool state: after each run the pool account is restored and the nullifier removed.
fun everyInterleavingPaysOnce(pool: Pool, ca: ProofCase, cb: ProofCase) {
    val nullifier = nullifierAddressFor(pool.address, ca.nullifierHash);
    expect(nullifierAddressFor(pool.address, cb.nullifierHash) == nullifier).toBeTrue();
    val senderA = testing.treasury("relayer-a").address;
    val senderB = testing.treasury("relayer-b").address;
    val savedPool = testing.getShardAccount(pool.address);
    val poolBefore = balanceOf(pool.address);
    val orders = interleavings();
    expect(orders.size()).toEqual(20);
    var aWins = 0;
    var i = 0;
    while (i < orders.size()) {
        expect(testing.getAccountState(nullifier) == null).toBeTrue();
        val recipientA = balanceOf(ca.recipient);
        val recipientB = balanceOf(cb.recipient);
        val (a, b, aFirst) = race(
            pool,
            {
                sender: senderA,
                c: ca,
                reply: null,
                rest: null,
            },
            {
                sender: senderB,
                c: cb,
                reply: null,
                rest: null,
            },
            orders.get(i),
        );
        // Whoever reaches the nullifier first is paid; the other is refunded.
        if (aFirst) {
            expectPaidOnce(pool, a, b);
            aWins += 1;
        } else {
            expectPaidOnce(pool, b, a);
        }
        if (ca.recipient != cb.recipient) {
            val paidA = balanceOf(ca.recipient) - recipientA;
            val paidB = balanceOf(cb.recipient) - recipientB;
            expect(aFirst ? paidB : paidA).toEqual(0);
        }
        expect(isSpent(pool, ca.nullifierHash)).toBeTrue();
        // Exactly one denomination left the pool, nothing more.
        expect(balanceOf(pool.address)).toEqual(poolBefore - DENOMINATION);
        // Next order from the same state.
        testing.setShardAccount(pool.address, savedPool);
        testing.setShardAccount(nullifier, null);
        i += 1;
    }
    // Both sides won in some orders: the outcome depends only on the arrival at the nullifier.
    expect(aWins).toEqual(10);
    println("20 interleavings: paid exactly once in each, A first in {}", aWins);
}

// ------------------------------------------------------------------ two withdrawals, one note

get fun `test same note in the same block: exactly one is paid, the other refunded`() {
    val (pool, fx) = livePool();
    val a = fx.cases.get(0);
    val b = fx.cases.get(6); // same note, other recipient, relayer, fee and proof bytes
    expect(b.kind).toEqual(KIND_SAME_NOTE);
    expect(b.nullifierHash).toEqual(a.nullifierHash);
    expect(b.recipient == a.recipient).toBeFalse();
    val nullifier = nullifierAddressFor(pool.address, a.nullifierHash);
    val poolBefore = balanceOf(pool.address);
    val senderA = testing.treasury("relayer-a").address;
    val senderB = testing.treasury("relayer-b").address;

    // Both pool transactions first (one block on the pool's shard), then the nullifier.
    val ca = testing.createTraceIterationCursor(senderA, withdrawMessage(pool, a));
    val cb = testing.createTraceIterationCursor(senderB, withdrawMessage(pool, b));
    val (destA, opA) = sentMessage(ca.executeN(1));
    val (destB, opB) = sentMessage(cb.executeN(1));
    expect(destA == nullifier && destB == nullifier).toBeTrue();
    expect(opA).toEqual(MARK_SPENT_OP);
    expect(opB).toEqual(MARK_SPENT_OP);
    // Two MarkSpent in flight to a nullifier that does not exist yet; both carry its StateInit.
    expect(testing.getAccountState(nullifier) == null).toBeTrue();
    // The first MarkSpent deploys and marks; the second finds it spent (its StateInit is
    // ignored on an active account).
    val nA = ca.executeN(1);
    expect(nA).toHaveSuccessfulTx({ to: nullifier, deploy: true });
    val (_, replyA) = sentMessage(nA);
    expect(replyA).toEqual(SPENT_OK_OP);
    val nB = cb.executeN(1);
    expect(nB).toHaveSuccessfulTx({ to: nullifier, deploy: false });
    val (_, replyB) = sentMessage(nB);
    expect(replyB).toEqual(ALREADY_SPENT_OP);
    val restA = ca.executeAllRemaining();
    val restB = cb.executeAllRemaining();

    expect(restA).toHaveTx({ from: pool.address, to: a.recipient, value: DENOMINATION - a.fee });
    expect(restA).toHaveTx({ from: pool.address, to: a.relayer, value: a.fee });
    expect(restB).toNotHaveTx({ from: pool.address, to: b.recipient });
    expect(restB).toNotHaveTx({ from: pool.address, to: b.relayer });
    // The second gets its gas back: the rest of its value, to its sender.
    expect(restB).toHaveTx({
        from: pool.address,
        to: senderB,
        bounce: false,
        value: fun(v: coins) {
            return v > 0 && v < WITHDRAW_VALUE;
        },
    });
    expect(testing.getAccountState(b.recipient) == null).toBeTrue();
    expect(balanceOf(pool.address)).toEqual(poolBefore - DENOMINATION);
}

get fun `test every interleaving of two withdrawals of one note pays exactly once`() {
    val (pool, fx) = livePool();
    everyInterleavingPaysOnce(pool, fx.cases.get(0), fx.cases.get(6));
}

get fun `test identical withdraw messages from two senders pay exactly once`() {
    // The same body (same proof bytes) relayed twice, e.g. two relayers picking up one request.
    val (pool, fx) = livePool();
    everyInterleavingPaysOnce(pool, fx.cases.get(0), fx.cases.get(0));
}

get fun `test the note cannot be spent a third time after a race`() {
    val (pool, fx) = livePool();
    val senderA = testing.treasury("relayer-a").address;
    val senderB = testing.treasury("relayer-b").address;
    race(
        pool,
        {
            sender: senderA,
            c: fx.cases.get(0),
            reply: null,
            rest: null,
        },
        {
            sender: senderB,
            c: fx.cases.get(6),
            reply: null,
            rest: null,
        },
        0x15, // a b a b a b
    );
    val poolBefore = balanceOf(pool.address);
    val res = withdrawFrom(pool, senderB, fx.cases.get(6));
    expect(res).toHaveSuccessfulTx({ to: pool.address, opcode: ALREADY_SPENT_OP });
    expect(res).toNotHaveTx({ from: pool.address, to: fx.cases.get(6).recipient });
    expect(balanceOf(pool.address)).toEqual(poolBefore);
}

// ------------------------------------------------------------------ duplicate commitment (6.8)

get fun `test duplicate commitment: the note is withdrawable once`() {
    val (pool, fx) = duplicatePool();
    val first = fx.cases.get(7);  // opens leaf 0
    val second = fx.cases.get(8); // opens leaf 2: the same commitment
    expect(first.kind).toEqual(KIND_DUPLICATE_LEAF);
    expect(second.kind).toEqual(KIND_DUPLICATE_LEAF);
    // Two different leaves, one nullifier hash: the hash depends on the note, not the leaf.
    expect(second.nullifierHash).toEqual(first.nullifierHash);
    val poolBefore = balanceOf(pool.address);
    val sender = testing.treasury("relayer-wallet").address;

    val r1 = withdrawFrom(pool, sender, first);
    expect(r1).toHaveSuccessfulTx({ to: pool.address, opcode: SPENT_OK_OP });
    expect(r1).toHaveTx({ from: pool.address, to: first.recipient, value: DENOMINATION -
            first.fee });

    val r2 = withdrawFrom(pool, sender, second);
    // The proof through the second leaf passes every check...
    expect(r2).toHaveTx({ from: pool.address, opcode: MARK_SPENT_OP });
    // ...and is stopped by the nullifier: no payout, refund only.
    expect(r2).toHaveSuccessfulTx({ to: pool.address, opcode: ALREADY_SPENT_OP });
    expect(r2).toNotHaveTx({ from: pool.address, to: second.recipient });
    expect(r2).toNotHaveTx({ from: pool.address, to: second.relayer });
    expect(r2).toHaveTx({ from: pool.address, to: sender, bounce: false });

    // Three deposits, one withdrawal: the duplicate's denomination stays locked (spec §11).
    expect(balanceOf(pool.address)).toEqual(poolBefore - DENOMINATION);
    expect(balanceOf(pool.address) >= 2 * DENOMINATION).toBeTrue();
}

get fun `test duplicate commitment: the second leaf first, then the first is refused`() {
    val (pool, fx) = duplicatePool();
    val sender = testing.treasury("relayer-wallet").address;
    val r1 = withdrawFrom(pool, sender, fx.cases.get(8));
    expect(r1).toHaveTx({
        from: pool.address,
        to: fx.cases.get(8).recipient,
        value: DENOMINATION - fx.cases.get(8).fee,
    });
    val r2 = withdrawFrom(pool, sender, fx.cases.get(7));
    expect(r2).toHaveSuccessfulTx({ to: pool.address, opcode: ALREADY_SPENT_OP });
    expect(r2).toNotHaveTx({ from: pool.address, to: fx.cases.get(7).recipient });
}

get fun `test duplicate commitment: both leaves in one block pay exactly once`() {
    val (pool, fx) = duplicatePool();
    everyInterleavingPaysOnce(pool, fx.cases.get(7), fx.cases.get(8));
}
