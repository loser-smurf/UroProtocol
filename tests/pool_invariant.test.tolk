// Balance invariant (step 7.9): a model-based property test. Random sequences of deposits,
// withdrawals, repeats, races, bounces, out-of-gas and forged replies run against the
// canonical test pool; after every operation:
//   1. balance >= denomination * (deposits - withdrawals) + reserve, where reserve is the
//      balance after Init plus the deposit-fee surplus (spec §10: >= depositFee - 0.15 TON per
//      deposit; no storage time passes here);
//   2. no nullifier is paid twice: payouts so far == nullifiers marked spent, and a note is
//      paid only when its nullifier goes from unspent to spent;
//   3. the payouts of an operation are exactly what the model predicts, and the pool's balance
//      drops by at most one denomination per payout.
// Payouts are counted independently of the pool, from the balances of the payout addresses.
// Fixed seeds, so a failure is reproducible. INSECURE setup, FAKE notes.

import "@stdlib/gas-payments"
import "@acton/fs"
import "@acton/io"
import "@acton/emulation/config"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@acton/types/message"
import "@contracts/nullifier_types"
import "@contracts/pool"
import "@contracts/poseidon_constants"
import "@wrappers/Nullifier.gen"
import "@wrappers/Pool.gen"
import "@tests/lib/vectors"
import "@tests/lib/withdraw_fixture"

/// Spec §10: a deposit costs at most 0.1431 TON of its depositFee; the rest stays as reserve.
const DEPOSIT_COST_BOUND = 150000000 // 0.15 TON
/// Extra deposits (random commitments) after the 8 FAKE ones: keeps every proof's root in the
/// history of 30 roots.
const MAX_EXTRA_DEPOSITS = 20
const SEQUENCES = 12
const OPS_PER_SEQUENCE = 50
/// Gas of the nullifier's MarkSpent on deploy (spec §16), to price a real action-phase bounce.
const NULLIFIER_MARK_GAS = 3740

/// Proof cases that pass every check once their root is known: [0, 1, 2, 3, 6].
fun withdrawableCases(): array<int> {
    return [0, 1, 2, 3, 6];
}

/// Note slot of a case: cases 0 and 6 spend the same note.
fun slotOf(caseIndex: int): int {
    if (caseIndex == 6) {
        return 0;
    }
    return caseIndex;
}

/// FAKE deposits needed before the case's root exists (withdraw-export.rs `root_after`).
fun rootAfter(caseIndex: int): int {
    return caseIndex == 1 ? 2 : 8;
}

/// Every address the pool pays out to in these cases (never a sender).
fun payoutAddresses(fx: Fixture): array<address> {
    var out: array<address> = [];
    val cases = withdrawableCases();
    var i = 0;
    while (i < cases.size()) {
        val c = fx.cases.get(cases.get(i));
        out.push(c.recipient);
        out.push(c.relayer);
        i += 1;
    }
    return out;
}

fun balanceOf(a: address): int {
    return testing.getAccountBalance(a);
}

/// Total balance of the payout addresses (each listed address counted once).
fun payoutTotal(addrs: array<address>): int {
    var sum = 0;
    var i = 0;
    while (i < addrs.size()) {
        var seen = false;
        var j = 0;
        while (j < i) {
            if (addrs.get(j) == addrs.get(i)) {
                seen = true;
            }
            j += 1;
        }
        if (!seen) {
            sum += balanceOf(addrs.get(i));
        }
        i += 1;
    }
    return sum;
}

fun isSpent(pool: address, nullifierHash: int): bool {
    val addr = nullifierAddressFor(pool, nullifierHash);
    if (testing.getAccountState(addr) == null) {
        return false;
    }
    return Nullifier.fromAddress(addr).isSpent();
}

fun withdrawMessage(pool: address, c: ProofCase, value: int): OutMessage {
    return createMessage({
        bounce: true,
        value,
        dest: pool,
        body: body(c),
    });
}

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

/// Value of the single message the pool's transaction sent, or 0 if it sent none.
fun sentValue(res: SendResultList): int {
    val out = res.at(0).outMessages;
    if (out.size() != 1) {
        return 0;
    }
    val info = (out.get(0) as Cell<TlbMessage>).load().info;
    if (info is TlbInternalMessage) {
        return info.value.grams;
    }
    return 0;
}

/// Model of the pool: what the sequence has done so far.
struct Model {
    fakeDeposited: int
    extraDeposits: int
    deposits: int
    paid: int
    /// Per note slot (0..3): marked spent by the model.
    spent: array<bool>
}

fun Model.rootKnown(self, caseIndex: int): bool {
    return self.fakeDeposited >= rootAfter(caseIndex);
}

/// Operation kinds, for the summary.
const OP_DEPOSIT = 0
const OP_BAD_DEPOSIT = 1
const OP_WITHDRAW = 2
const OP_REPEAT = 3
const OP_BOUNCE = 4
const OP_OUT_OF_GAS = 5
const OP_RACE = 6
const OP_FORGED = 7
const OP_KINDS = 8

/// All 20 interleavings of two 3-step chains.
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
        if (bits == 3) {
            out.push(m);
        }
        m += 1;
    }
    return out;
}

fun randomCase(): int {
    val cases = withdrawableCases();
    return cases.get(random.range(cases.size()));
}

/// Runs one random sequence from a pool right after Init. Returns how often each operation ran.
fun runSequence(
    pool: Pool,
    fx: Fixture,
    fakeCommitments: array<int>,
    initialBalance: int,
    counts: array<int>,
): array<int> {
    val relayer = testing.treasury("relayer-wallet").address;
    val stranger = testing.treasury("stranger").address;
    val depositor = testing.treasury("depositor").address;
    val payouts = payoutAddresses(fx);
    val orders = interleavings();
    var tally = counts;
    var m: Model = {
        fakeDeposited: 0,
        extraDeposits: 0,
        deposits: 0,
        paid: 0,
        spent: [false, false, false, false],
    };
    var op = 0;
    while (op < OPS_PER_SEQUENCE) {
        val balanceBefore = balanceOf(pool.address);
        val payoutBefore = payoutTotal(payouts);
        val min = pool.getWithdrawMinValue() as int;
        var expectedPaid = 0;
        var kind = random.range(12);
        // 0-2 deposit, 3 bad deposit, 4-6 withdraw, 7 repeat, 8 bounce, 9 out of gas,
        // 10 race, 11 forged reply.
        if (kind <= 2) {
            kind = OP_DEPOSIT;
        } else if (kind == 3) {
            kind = OP_BAD_DEPOSIT;
        } else if (kind <= 6) {
            kind = OP_WITHDRAW;
        } else if (kind == 7) {
            kind = OP_REPEAT;
        } else if (kind == 8) {
            kind = OP_BOUNCE;
        } else if (kind == 9) {
            kind = OP_OUT_OF_GAS;
        } else if (kind == 10) {
            kind = OP_RACE;
        } else {
            kind = OP_FORGED;
        }
        if (kind == OP_DEPOSIT && m.fakeDeposited >= 8 && m.extraDeposits >= MAX_EXTRA_DEPOSITS) {
            kind = OP_BAD_DEPOSIT;
        }

        if (kind == OP_DEPOSIT) {
            var commitment = 0;
            if (m.fakeDeposited < 8) {
                commitment = fakeCommitments.get(m.fakeDeposited);
                m.fakeDeposited += 1;
            } else {
                commitment = 1 + random.range(BLS_R - 1);
                m.extraDeposits += 1;
            }
            pool.sendDeposit(
                depositor,
                commitment,
                { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
            );
            m.deposits += 1;
        } else if (kind == OP_BAD_DEPOSIT) {
            val commitment = 1 + random.range(BLS_R - 1);
            val value = random.range(2) == 0
                ? DENOMINATION + DEPOSIT_FEE - 1
                : DENOMINATION + DEPOSIT_FEE + 1;
            pool.sendDeposit(depositor, commitment, { value, bounce: true });
        } else if (kind == OP_WITHDRAW || kind == OP_REPEAT) {
            var ci = randomCase();
            if (kind == OP_REPEAT) {
                // Prefer a note already spent, if any.
                var tries = 0;
                while (tries < 8 && !m.spent.get(slotOf(ci))) {
                    ci = randomCase();
                    tries += 1;
                }
            }
            val pick = random.range(3);
            val value = pick == 0 ? min : (pick == 1 ? WITHDRAW_VALUE : min - 1);
            net.send(relayer, withdrawMessage(pool.address, fx.cases.get(ci), value));
            if (value >= min && m.rootKnown(ci) && !m.spent.get(slotOf(ci))) {
                expectedPaid = 1;
                m.spent.set(true, slotOf(ci));
            }
        } else if (kind == OP_BOUNCE || kind == OP_OUT_OF_GAS) {
            // The nullifier's transaction runs at a raised gas price: out of gas (x1000) or a
            // failed action phase (only 0.005 TON left for its 0.01 TON reserve). Nothing is
            // marked or paid either way (spec §17).
            val ci = randomCase();
            val cursor = testing.createTraceIterationCursor(
                relayer,
                withdrawMessage(pool.address, fx.cases.get(ci), WITHDRAW_VALUE),
            );
            val first = cursor.executeN(1);
            val forwarded = sentValue(first);
            if (forwarded > 0) {
                var factor = 1000;
                if (kind == OP_BOUNCE) {
                    factor = (forwarded - grams("0.005")) /
                        calculateGasFee(BASECHAIN, NULLIFIER_MARK_GAS);
                }
                val original = scaleGasPrice(factor);
                cursor.executeN(1);
                expect(testing.setConfig(original)).toBeTrue();
            }
            cursor.executeAllRemaining();
            // A note already spent stays spent; nothing new is marked.
        } else if (kind == OP_RACE) {
            val ca = randomCase();
            val cb = randomCase();
            val order = orders.get(random.range(orders.size()));
            val curA = testing.createTraceIterationCursor(
                relayer,
                withdrawMessage(pool.address, fx.cases.get(ca), WITHDRAW_VALUE),
            );
            val curB = testing.createTraceIterationCursor(
                stranger,
                withdrawMessage(pool.address, fx.cases.get(cb), WITHDRAW_VALUE),
            );
            var k = 0;
            while (k < 6) {
                if (((order >> k) & 1) == 1) {
                    if (!curA.isDone()) {
                        curA.executeN(1);
                    }
                } else if (!curB.isDone()) {
                    curB.executeN(1);
                }
                k += 1;
            }
            curA.executeAllRemaining();
            curB.executeAllRemaining();
            if (m.rootKnown(ca) && !m.spent.get(slotOf(ca))) {
                expectedPaid += 1;
                m.spent.set(true, slotOf(ca));
            }
            if (m.rootKnown(cb) && !m.spent.get(slotOf(cb))) {
                expectedPaid += 1;
                m.spent.set(true, slotOf(cb));
            }
        } else {
            // A stranger sends SpentOk or AlreadySpent naming a real note's hash and itself as
            // the payee: rejected by the sender check (415), value bounces.
            val c = fx.cases.get(randomCase());
            val payout = NullifierPayout {
                recipient: stranger,
                relayer: stranger,
                fee: 0,
                origin: stranger,
            }.toCell();
            val forged = random.range(2) == 0
                ? SpentOk {
                    nullifierHash: c.nullifierHash,
                    payout,
                }.toCell() as cell
                : AlreadySpent {
                    nullifierHash: c.nullifierHash,
                    payout,
                }.toCell() as cell;
            val res = net.send(
                stranger,
                createMessage({ bounce: true, value: grams("1"), dest: pool.address, body: forged }),
            );
            expect(
                res,
            ).toHaveFailedTx({ to: pool.address, exitCode: PoolErrors.NotNullifier as int });
        }
        tally.set(tally.get(kind) + 1, kind);

        // --- invariants after every operation
        val balance = balanceOf(pool.address);
        val paidNow = payoutTotal(payouts) - payoutBefore;
        expect(paidNow % DENOMINATION).toEqual(0);
        val paidOps = paidNow / DENOMINATION;
        // 3. Exactly what the model predicts.
        expect(paidOps).toEqual(expectedPaid);
        m.paid += paidOps;
        // Deposits counted by the pool agree with the model.
        expect(pool.getNextIndex()).toEqual(m.deposits);
        // 2. No nullifier paid twice: payouts == spent nullifiers, slot by slot.
        var spentCount = 0;
        var s = 0;
        while (s < 4) {
            val chainSpent = isSpent(pool.address, fx.cases.get(s).nullifierHash);
            expect(chainSpent).toEqual(m.spent.get(s));
            if (chainSpent) {
                spentCount += 1;
            }
            s += 1;
        }
        expect(m.paid).toEqual(spentCount);
        // 1. Balance never below the deposits still owed plus the reserve.
        val owed = DENOMINATION * (m.deposits - m.paid);
        val reserve = initialBalance + m.deposits * (DEPOSIT_FEE - DEPOSIT_COST_BOUND);
        expect(balance >= owed + reserve).toBeTrue();
        // At most one denomination per payout leaves in any operation.
        expect(balance >= balanceBefore - DENOMINATION * paidOps).toBeTrue();
        op += 1;
    }
    println(
        "  deposits {}, paid {}, balance {} >= owed {} + reserve",
        m.deposits,
        m.paid,
        balanceOf(pool.address),
        DENOMINATION * (m.deposits - m.paid),
    );
    return tally;
}

get fun `test balance invariant and single payout over random sequences`() {
    useTestnet();
    val fx = loadFixture();
    val pool = deployPool(poolParams(DENOMINATION));
    expect(pool.address == fx.pool).toBeTrue();
    val initialBalance = balanceOf(pool.address);
    val savedPool = testing.getShardAccount(pool.address);

    var fakeCommitments: array<int> = [];
    var s = fs.readBytes(MERKLE20_BIN)!;
    loadMerkleHeader(mutate s);
    repeat (8) {
        val (commitment, _) = loadMerkleDeposit(mutate s, 20);
        fakeCommitments.push(commitment);
    }

    var counts: array<int> = [];
    repeat (OP_KINDS) {
        counts.push(0);
    }
    var seq = 0;
    while (seq < SEQUENCES) {
        random.setSeed(0x7e57_0000 + seq);
        println("sequence {} (seed {}):", seq, 0x7e57_0000 + seq);
        counts = runSequence(pool, fx, fakeCommitments, initialBalance, counts);
        // Next sequence from the pool right after Init, with no nullifier deployed.
        testing.setShardAccount(pool.address, savedPool);
        var slot = 0;
        while (slot < 4) {
            testing.setShardAccount(
                nullifierAddressFor(pool.address, fx.cases.get(slot).nullifierHash),
                null,
            );
            slot += 1;
        }
        seq += 1;
    }
    println(
        "ops: deposit {}, bad deposit {}, withdraw {}, repeat {}",
        counts.get(OP_DEPOSIT),
        counts.get(OP_BAD_DEPOSIT),
        counts.get(OP_WITHDRAW),
        counts.get(OP_REPEAT),
    );
    println(
        "     bounce {}, out of gas {}, race {}, forged {}",
        counts.get(OP_BOUNCE),
        counts.get(OP_OUT_OF_GAS),
        counts.get(OP_RACE),
        counts.get(OP_FORGED),
    );
    // Every kind of operation ran.
    var k = 0;
    while (k < OP_KINDS) {
        expect(counts.get(k) > 0).toBeTrue();
        k += 1;
    }
}
