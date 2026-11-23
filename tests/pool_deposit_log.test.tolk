// Deposit log (step 6.6): one external out message per accepted deposit. The raw message cell
// is parsed field by field (TL-B `ext_out_msg_info$11`) and compared bit for bit:
// src = pool, dest = ExtOutLogBucket { DEPOSIT_LOG_TOPIC }, no StateInit, body exactly
// `commitment:uint256 | leafIndex:uint64` with no refs. The sender's address appears nowhere in
// the message. Threat model L1-L4. Commitments are FAKE test values.

import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@contracts/merkle_tree"
import "@contracts/pool"
import "@contracts/poseidon_constants"
import "@wrappers/Pool.gen"
import "@tests/lib/refund"

const DENOMINATION = 10000000000 // 10 TON
const DEPOSIT_FEE = 300000000 // 0.3 TON, spec §10 (depth 20)

fun deployPool(depth: int, levelsPerStep: int): Pool {
    val pool = Pool.fromStorage({
        denomination: DENOMINATION,
        depositFee: DEPOSIT_FEE,
        depth,
        historySize: 5,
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

/// The expected log body, built by hand (not through the contract's struct).
fun expectedBody(commitment: int, leafIndex: int): cell {
    return beginCell().storeUint(commitment, 256).storeUint(leafIndex, 64).endCell();
}

/// The expected destination: addr_extern$01, len = 256, then 0x00 + 248-bit topic.
fun expectedDest(): slice {
    return beginCell()
        .storeUint(0b01, 2)
        .storeUint(256, 9)
        .storeUint(0x00, 8)
        .storeUint(DEPOSIT_LOG_TOPIC, 248)
        .endCell()
        .beginParse();
}

/// All external out messages of a trace, as raw cells.
fun externals(res: SendResultList): array<cell> {
    var out: array<cell> = [];
    var i = 0;
    while (i < res.size()) {
        val ext = res.at(i).externals;
        var k = 0;
        while (k < ext.size()) {
            out.push(ext.get(k));
            k += 1;
        }
        i += 1;
    }
    return out;
}

/// Parses one raw external out message and checks every field. Returns the body as a cell.
fun checkLogMessage(raw: cell, pool: Pool): cell {
    var s = raw.beginParse();
    expect(s.loadUint(2)).toEqual(0b11); // ext_out_msg_info$11
    val src = s.loadAddress();
    expect(src == pool.address).toBeTrue();
    val dest = s.loadBits(2 + 9 + 256);
    expect(dest.bitsEqual(expectedDest())).toBeTrue();
    s.skipBits(64 + 32);                 // created_lt, created_at (set by the network)
    expect(s.loadUint(1)).toEqual(0);    // no StateInit
    val inRef = s.loadUint(1);
    var body: slice;
    if (inRef == 1) {
        expect(s.remainingBitsCount()).toEqual(0);
        expect(s.remainingRefsCount()).toEqual(1);
        body = s.loadRef().beginParse();
    } else {
        body = s;
    }
    // Rebuild the body as a cell: compares bits and refs at once.
    return beginCell().storeSlice(body).endCell();
}

/// Whether `accountId` (256 bits) occurs at any bit offset of any cell in the tree `c`.
fun containsAccountId(c: cell, accountId: int): bool {
    var s = c.beginParse();
    val bits = s.remainingBitsCount();
    var off = 0;
    while (off + 256 <= bits) {
        var t = c.beginParse();
        t.skipBits(off);
        if (t.loadUint(256) == accountId) {
            return true;
        }
        off += 1;
    }
    while (s.remainingRefsCount() > 0) {
        if (containsAccountId(s.loadRef(), accountId)) {
            return true;
        }
    }
    return false;
}

fun accountId(a: address): int {
    var s = a.toCell().beginParse();
    s.skipBits(2 + 1 + 8); // addr_std$10, no anycast, workchain
    return s.loadUint(256);
}

get fun `test deposit log matches the expected format bit for bit`() {
    val pool = deployPool(4, 4);
    val sender = testing.treasury("sender");
    var i = 0;
    while (i < 3) {
        val commitment = BLS_R - 1 - i; // FAKE, near the top of the range
        val res = pool.sendDeposit(
            sender.address,
            commitment,
            { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
        );
        expect(res).toHaveSuccessfulTx<Deposit>({ from: sender.address, to: pool.address });
        val logs = externals(res);
        expect(logs.size()).toEqual(1);
        val body = checkLogMessage(logs.get(0), pool);
        expect(body.hash()).toEqual(expectedBody(commitment, i).hash());
        expect(body.beginParse().remainingBitsCount()).toEqual(320);
        expect(body.beginParse().remainingRefsCount()).toEqual(0);
        i += 1;
    }
}

get fun `test the contract struct encodes the same bits`() {
    val c = DepositLog {
        commitment: 0x1234,
        leafIndex: 0xabcdef,
    }.toCell();
    expect(c.hash()).toEqual(expectedBody(0x1234, 0xabcdef).hash());
}

get fun `test log has no sender address anywhere`() {
    val pool = deployPool(4, 4);
    val sender = testing.treasury("sender");
    val res = pool.sendDeposit(
        sender.address,
        42,
        { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
    );
    val logs = externals(res);
    expect(logs.size()).toEqual(1);
    // Neither the depositor's account id nor any other 256-bit window of the message equals it.
    expect(containsAccountId(logs.get(0), accountId(sender.address))).toBeFalse();
    // Sanity check of the search itself: the pool's own id is found (it is the src).
    expect(containsAccountId(logs.get(0), accountId(pool.address))).toBeTrue();
}

get fun `test one log per deposit even with continuations`() {
    // Depth 4, 1 level per step: 4 transactions, only the first emits the log.
    val pool = deployPool(4, 1);
    val sender = testing.treasury("sender");
    val res = pool.sendDeposit(
        sender.address,
        7,
        { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
    );
    expect(res.size()).toEqual(5); // 4 steps + the depositor's refund
    expectOneRefund(res, pool.address, sender.address);
    val logs = externals(res);
    expect(logs.size()).toEqual(1);
    expect(checkLogMessage(logs.get(0), pool).hash()).toEqual(expectedBody(7, 0).hash());
    expect(pool.getNextIndex()).toEqual(1);
}

get fun `test rejected deposit emits no log`() {
    val pool = deployPool(4, 4);
    val sender = testing.treasury("sender");
    // Wrong value, non-canonical commitment, and a deposit whose fee cannot pay the step.
    var res = pool.sendDeposit(sender.address, 1, { value: DENOMINATION, bounce: true });
    expect(externals(res).size()).toEqual(0);
    res = pool.sendDeposit(
        sender.address,
        BLS_R,
        { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
    );
    expect(externals(res).size()).toEqual(0);

    val poorPool = Pool.fromStorage({
        denomination: DENOMINATION,
        // Just above the storage share (Init accepts it), far below one step's gas.
        depositFee: grams("0.01") + 1,
        depth: 4,
        historySize: 5,
        levelsPerStep: 4,
        tree: null,
    });
    val deployMessage = createMessage({
        bounce: true,
        value: grams("1"),
        dest: { workchain: BASECHAIN, stateInit: poorPool.stateInit! },
        body: Init {},
    });
    net.send(testing.treasury("deployer").address, deployMessage);
    res = poorPool.sendDeposit(
        sender.address,
        1,
        { value: DENOMINATION + grams("0.01") + 1, bounce: true },
    );
    expect(res).toHaveTx({ from: poorPool.address, to: sender.address, bounced: true });
    expect(externals(res).size()).toEqual(0);
    expect(poorPool.getNextIndex()).toEqual(0);
}

get fun `test leaf index in the log follows nextIndex up to a full tree`() {
    val pool = deployPool(3, 3);
    val sender = testing.treasury("sender");
    var i = 0;
    while (i < 8) {
        val res = pool.sendDeposit(
            sender.address,
            500 + i,
            { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
        );
        val logs = externals(res);
        expect(logs.size()).toEqual(1);
        expect(checkLogMessage(logs.get(0), pool).hash()).toEqual(expectedBody(500 + i, i).hash());
        i += 1;
    }
    val res = pool.sendDeposit(
        sender.address,
        600,
        { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
    );
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: MerkleErrors.TreeFull as int });
    expect(externals(res).size()).toEqual(0);
}
