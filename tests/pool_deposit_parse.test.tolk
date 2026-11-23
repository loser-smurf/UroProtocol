// Deposit body parsing (step 6.2): exact layout `op | commitment:uint256`, no extra bits or
// refs, commitment < r. Runs `parseDeposit` from contracts/pool.tolk in the test VM; the same
// rules at message level are in pool_deposit.test.tolk.

import "@acton/testing/expect"
import "@contracts/pool"
import "@contracts/poseidon_constants"

const DEPOSIT_OP = 0x55524f44

fun depositHead(commitment: int): builder {
    return beginCell().storeUint(DEPOSIT_OP, 32).storeUint(commitment, 256);
}

/// Exit code of `parseDeposit(body)`; 0 if it returned.
fun parseExitCode(body: cell): int {
    try {
        parseDeposit(body.beginParse());
        return 0;
    } catch (code) {
        return code;
    }
}

get fun `test opcode matches the Deposit struct`() {
    expect(Deposit { commitment: 7 }.toCell().hash()).toEqual(depositHead(7).endCell().hash());
}

get fun `test commitment r - 1 is accepted`() {
    val d = parseDeposit(depositHead(BLS_R - 1).endCell().beginParse());
    expect(d.commitment).toEqual(BLS_R - 1);
}

get fun `test commitment 0 (the empty leaf) is rejected, 1 is accepted`() {
    // Spec §30, question 32: a leaf of 0 is indistinguishable from an empty slot.
    expect(parseExitCode(depositHead(0).endCell())).toEqual(
        PoolErrors.CommitmentIsEmptyLeaf as int,
    );
    expect(parseDeposit(depositHead(1).endCell().beginParse()).commitment).toEqual(1);
}

get fun `test commitment r is rejected`() {
    expect(parseExitCode(depositHead(BLS_R).endCell())).toEqual(
        PoolErrors.CommitmentNotCanonical as int,
    );
}

get fun `test commitment r + 1 and 2^256 - 1 are rejected`() {
    expect(parseExitCode(depositHead(BLS_R + 1).endCell())).toEqual(
        PoolErrors.CommitmentNotCanonical as int,
    );
    expect(parseExitCode(depositHead(((1 << 255) - 1) * 2 + 1).endCell())).toEqual(
        PoolErrors.CommitmentNotCanonical as int,
    );
}

get fun `test short body is rejected`() {
    // 255 bits of commitment instead of 256.
    val body = beginCell().storeUint(DEPOSIT_OP, 32).storeUint(1, 255).endCell();
    expect(parseExitCode(body) != 0).toBeTrue();
    // Opcode only.
    expect(parseExitCode(beginCell().storeUint(DEPOSIT_OP, 32).endCell()) != 0).toBeTrue();
    // Truncated opcode.
    expect(parseExitCode(beginCell().storeUint(DEPOSIT_OP >> 8, 24).endCell()) != 0).toBeTrue();
}

get fun `test long body is rejected`() {
    expect(parseExitCode(depositHead(1).storeUint(0, 1).endCell()) != 0).toBeTrue();
    expect(parseExitCode(depositHead(1).storeUint(0, 32).endCell()) != 0).toBeTrue();
}

get fun `test extra ref is rejected`() {
    val empty = beginCell().endCell();
    expect(parseExitCode(depositHead(1).storeRef(empty).endCell()) != 0).toBeTrue();
    // A text comment in a ref (a common wallet pattern) is rejected too.
    val comment = beginCell().storeUint(0, 32).storeUint(0x6869, 16).endCell();
    expect(parseExitCode(depositHead(1).storeRef(comment).endCell()) != 0).toBeTrue();
}

get fun `test wrong opcode is rejected`() {
    val body = beginCell().storeUint(DEPOSIT_OP + 1, 32).storeUint(1, 256).endCell();
    expect(parseExitCode(body)).toEqual(63);
}
