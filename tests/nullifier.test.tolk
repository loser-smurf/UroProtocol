// Nullifier contract (step 7.1). The pool is played by a test treasury whose address is stored
// in the nullifier's data; the real pool handler comes in a later step. Threat model N1-N6.
// Nullifier hashes are FAKE test values.

import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/transaction"
import "@contracts/nullifier"
import "@contracts/nullifier_types"
import "@wrappers/Nullifier.gen"

const SECONDS_PER_YEAR = 31536000
const MARK_VALUE = 50000000 // 0.05 TON attached by the pool (placeholder until step 7.x)
const NH = 0x0abc0def // FAKE nullifier hash

fun poolAddr(): address {
    return testing.treasury("pool").address;
}

fun canonical(pool: address, nullifierHash: int): Nullifier {
    return Nullifier.fromStorage({ pool, nullifierHash, spent: false });
}

/// FAKE payout the test "pool" attaches; the nullifier must echo it unchanged.
fun testPayout(): NullifierPayout {
    return {
        recipient: address.fromWorkchainAndHash(0, 0xaa),
        relayer: address.fromWorkchainAndHash(0, 0xbb),
        fee: 12345,
        origin: address.fromWorkchainAndHash(0, 0xcc),
    };
}

/// Nullifier hash in a wrapper's StateInit data.
fun hashOf(n: Nullifier): int {
    return NullifierStorage.fromCell(n.stateInit!.data).nullifierHash;
}

/// What the pool will do: send `MarkSpent` with the canonical StateInit (deploy-or-call).
fun markFrom(from: address, n: Nullifier, value: int): SendResultList {
    val markMessage = createMessage({
        bounce: true,
        value,
        dest: { workchain: BASECHAIN, stateInit: n.stateInit! },
        body: MarkSpent {
            nullifierHash: hashOf(n),
            payout: testPayout().toCell(),
        },
    });
    return net.send(from, markMessage);
}

fun isActive(addr: address): bool {
    val state = testing.getAccountState(addr);
    if (state == null) {
        return false;
    }
    return state.storage.state is TlbAccountStateActive;
}

/// Expected replies, built by hand: opcode | nullifierHash | ref(payout as sent).
fun payoutCell(): cell {
    val p = testPayout();
    return beginCell()
        .storeAddress(p.recipient)
        .storeAddress(p.relayer)
        .storeUint(p.fee, 128)
        .storeAddress(p.origin)
        .endCell();
}

fun spentOkBody(nullifierHash: int): cell {
    return beginCell()
        .storeUint(0x55524f53, 32)
        .storeUint(nullifierHash, 256)
        .storeRef(payoutCell())
        .endCell();
}

fun alreadySpentBody(nullifierHash: int): cell {
    return beginCell()
        .storeUint(0x55524f41, 32)
        .storeUint(nullifierHash, 256)
        .storeRef(payoutCell())
        .endCell();
}

fun isNonZero(code: int32): bool {
    return code != 0;
}

// ---------------------------------------------------------------- normal flow (N2)

get fun `test first MarkSpent from the pool deploys, marks and replies SpentOk`() {
    val n = canonical(poolAddr(), NH);
    expect(isActive(n.address)).toBeFalse();
    val res = markFrom(poolAddr(), n, MARK_VALUE);
    expect(res).toHaveSuccessfulTx<MarkSpent>({ from: poolAddr(), to: n.address, deploy: true });
    expect(n.isSpent()).toBeTrue();
    expect(n.getNullifierHash()).toEqual(NH);
    expect(n.getPool() == poolAddr()).toBeTrue();
    // Reply: exact body, non-bounceable, carries the rest of the value back.
    expect(res).toHaveTx({
        from: n.address,
        to: poolAddr(),
        body: spentOkBody(NH),
        bounce: false,
        value: fun(v: coins) {
            return v > 0 && v < MARK_VALUE - NULLIFIER_RESERVE;
        },
    });
    expect(res).toNotHaveTx({ from: n.address, to: poolAddr(), body: alreadySpentBody(NH) });
    expect(testing.getAccountBalance(n.address) >= NULLIFIER_RESERVE).toBeTrue();
    println("MarkSpent (deploy) gas = {}", res.at(0).gasUsed);
}

get fun `test second MarkSpent replies AlreadySpent and changes nothing`() {
    val n = canonical(poolAddr(), NH);
    markFrom(poolAddr(), n, MARK_VALUE);
    val balance = testing.getAccountBalance(n.address);
    repeat (3) {
        val res = markFrom(poolAddr(), n, MARK_VALUE);
        expect(res).toHaveSuccessfulTx<MarkSpent>({ from: poolAddr(), to: n.address });
        expect(res).toHaveTx({
            from: n.address,
            to: poolAddr(),
            body: alreadySpentBody(NH),
            bounce: false,
        });
        expect(res).toNotHaveTx({ from: n.address, to: poolAddr(), body: spentOkBody(NH) });
        expect(n.isSpent()).toBeTrue();
        // The reserve is never handed out.
        expect(testing.getAccountBalance(n.address) >= balance).toBeTrue();
    }
}

get fun `test distinct nullifier hashes are independent contracts`() {
    val a = canonical(poolAddr(), NH);
    val b = canonical(poolAddr(), NH + 1);
    expect(a.address == b.address).toBeFalse();
    markFrom(poolAddr(), a, MARK_VALUE);
    expect(isActive(b.address)).toBeFalse();
    val res = markFrom(poolAddr(), b, MARK_VALUE);
    expect(res).toHaveTx({ from: b.address, to: poolAddr(), body: spentOkBody(NH + 1) });
}

// ---------------------------------------------------------------- sender check (N1)

get fun `test MarkSpent from a stranger is rejected and nothing is marked`() {
    val n = canonical(poolAddr(), NH);
    val stranger = testing.treasury("stranger");
    val res = markFrom(stranger.address, n, MARK_VALUE);
    expect(res).toHaveFailedTx({ to: n.address, exitCode: NullifierErrors.NotPool as int });
    expect(res).toHaveTx({ from: n.address, to: stranger.address, bounced: true });
    expect(res).toNotHaveTx({ from: n.address, to: poolAddr() });
    // The StateInit is applied anyway (spec §9), but the record stays unspent.
    expect(isActive(n.address)).toBeTrue();
    expect(n.isSpent()).toBeFalse();
    // The pool can still mark it.
    val res2 = markFrom(poolAddr(), n, MARK_VALUE);
    expect(res2).toHaveTx({ from: n.address, to: poolAddr(), body: spentOkBody(NH) });
    expect(n.isSpent()).toBeTrue();
}

get fun `test MarkSpent from a stranger on a spent nullifier is rejected`() {
    val n = canonical(poolAddr(), NH);
    markFrom(poolAddr(), n, MARK_VALUE);
    val stranger = testing.treasury("stranger");
    val res = n.sendMarkSpent(
        stranger.address,
        NH,
        testPayout(),
        { value: MARK_VALUE, bounce: true },
    );
    expect(res).toHaveFailedTx({ to: n.address, exitCode: NullifierErrors.NotPool as int });
    expect(res).toNotHaveTx({ from: n.address, to: stranger.address, bounced: false });
    expect(n.isSpent()).toBeTrue();
}

// ------------------------------------------------- deploy by a stranger in advance (N3)

get fun `test stranger deploys the canonical StateInit in advance, pool still marks`() {
    val n = canonical(poolAddr(), NH);
    val stranger = testing.treasury("stranger");
    // Plain deploy with no body, non-bounceable: the account exists and keeps the value.
    val deployMessage = createMessage({
        bounce: false,
        value: grams("0.2"),
        dest: { workchain: BASECHAIN, stateInit: n.stateInit! },
    });
    val res = net.send(stranger.address, deployMessage);
    expect(res).toHaveFailedTx({ to: n.address, exitCode: NullifierErrors.EmptyBody as int });
    expect(isActive(n.address)).toBeTrue();
    expect(n.isSpent()).toBeFalse();

    val res2 = markFrom(poolAddr(), n, MARK_VALUE);
    expect(res2).toHaveTx({ from: n.address, to: poolAddr(), body: spentOkBody(NH) });
    expect(n.isSpent()).toBeTrue();
    // The stranger's money is not handed to the pool beyond the reply's own value: the reserve
    // keeps the previous balance.
    expect(testing.getAccountBalance(n.address) >= grams("0.19")).toBeTrue();
}

get fun `test a pre-spent or foreign-pool StateInit lives at another address`() {
    val n = canonical(poolAddr(), NH);
    val preSpent = Nullifier.fromStorage({ pool: poolAddr(), nullifierHash: NH, spent: true });
    val foreign = canonical(testing.treasury("attacker").address, NH);
    expect(preSpent.address == n.address).toBeFalse();
    expect(foreign.address == n.address).toBeFalse();
    // Deploying them does not touch the canonical record.
    preSpent.deploy(testing.treasury("attacker").address, { value: grams("0.1") });
    foreign.deploy(testing.treasury("attacker").address, { value: grams("0.1") });
    expect(isActive(n.address)).toBeFalse();
    val res = markFrom(poolAddr(), n, MARK_VALUE);
    expect(res).toHaveTx({ from: n.address, to: poolAddr(), body: spentOkBody(NH) });
}

// ------------------------------------------------- malformed messages (N4)

get fun `test unknown opcode, empty body and trailing data from the pool are rejected`() {
    val n = canonical(poolAddr(), NH);
    markFrom(poolAddr(), n, MARK_VALUE);                            // deploy and spend
    val fresh = canonical(poolAddr(), NH + 7);
    val strangerDeploy = createMessage({
        bounce: false,
        value: grams("0.1"),
        dest: { workchain: BASECHAIN, stateInit: fresh.stateInit! },
    });
    net.send(testing.treasury("stranger").address, strangerDeploy); // active, unspent

    val bodies: array<cell> = [
        beginCell().storeUint(0x12345678, 32).endCell(),
        beginCell().endCell(),
        beginCell().storeUint(0x55524f4d, 32).storeUint(1, 1).endCell(),
        beginCell().storeUint(0x55524f4d, 32).storeRef(beginCell().endCell()).endCell(),
    ];
    var i = 0;
    while (i < bodies.size()) {
        val res = fresh.sendAny(poolAddr(), bodies.get(i), { value: MARK_VALUE, bounce: true });
        expect(res).toHaveFailedTx({ to: fresh.address, exitCode: isNonZero });
        expect(res).toNotHaveTx({ from: fresh.address, to: poolAddr(), bounced: false });
        expect(fresh.isSpent()).toBeFalse();
        i += 1;
    }
}

// ------------------------------------------------- storage reserve (N5)

get fun `test MarkSpent without enough value for the reserve fails and marks nothing`() {
    val n = canonical(poolAddr(), NH);
    // Enough for gas, not for gas + reserve.
    val res = markFrom(poolAddr(), n, NULLIFIER_RESERVE / 2);
    expect(res).toHaveTx({ from: n.address, to: poolAddr(), bounced: true });
    expect(res).toNotHaveTx({ from: n.address, to: poolAddr(), body: spentOkBody(NH) });
    expect(n.isSpent()).toBeFalse();
}

/// Storage debt above which a frozen account with zero balance is deleted (docs.ton.org,
/// "Account status": frozen -> nonexist when storage_fees_due > 1 GRAM and balance is zero).
/// Not confirmed against the live config (open question 38).
const DELETE_DEBT = 1000000000 // 1 TON

get fun `test deletion horizon is at least 1000 years at current prices`() {
    val n = canonical(poolAddr(), NH);
    markFrom(poolAddr(), n, MARK_VALUE);
    val state = testing.getAccountState(n.address)!;
    val perYear = testing.getAccountStorageFee(n.address, SECONDS_PER_YEAR)!;
    // The reserve runs out first, then debt grows until it exceeds DELETE_DEBT. Only then can
    // the canonical StateInit (spent = false) be deployed again at this address (N5).
    val years = (NULLIFIER_RESERVE + DELETE_DEBT) / perYear;
    println(
        "nullifier storage: {} cells, {} bits; fee per year {} nanoton",
        state.storageStat.used.cells,
        state.storageStat.used.bits,
        perYear,
    );
    println(
        "reserve lasts {} years; deletion possible after about {} years",
        NULLIFIER_RESERVE / perYear,
        years,
    );
    expect(years >= 1000).toBeTrue();
}

// ------------------------------------------------- MarkSpent payload (step 7.4)

get fun `test MarkSpent with another nullifier hash is rejected`() {
    val n = canonical(poolAddr(), NH);
    markFrom(poolAddr(), canonical(poolAddr(), NH + 1), MARK_VALUE); // unrelated record
    val deployMessage = createMessage({
        bounce: true,
        value: MARK_VALUE,
        dest: { workchain: BASECHAIN, stateInit: n.stateInit! },
        body: MarkSpent {
            nullifierHash: NH + 1,
            payout: testPayout().toCell(),
        },
    });
    val res = net.send(poolAddr(), deployMessage);
    expect(res).toHaveFailedTx({
        to: n.address,
        exitCode: NullifierErrors.WrongNullifierHash as int,
    });
    expect(res).toNotHaveTx({ from: n.address, to: poolAddr(), body: spentOkBody(NH + 1) });
    expect(n.isSpent()).toBeFalse();
}

get fun `test payout is echoed unchanged in both replies`() {
    val n = canonical(poolAddr(), NH);
    // The hand-built payout equals the struct encoding the pool uses.
    expect(testPayout().toCell().hash()).toEqual(payoutCell().hash());
    val first = markFrom(poolAddr(), n, MARK_VALUE);
    expect(first).toHaveTx({ from: n.address, to: poolAddr(), body: spentOkBody(NH) });
    val second = markFrom(poolAddr(), n, MARK_VALUE);
    expect(second).toHaveTx({ from: n.address, to: poolAddr(), body: alreadySpentBody(NH) });
}
