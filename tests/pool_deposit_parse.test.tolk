// Deposit body parsing (step 6.2): exact layout `op | commitment:uint256`, no extra bits or
// refs, commitment < r. Runs `parseDeposit` from contracts/pool.tolk in the test VM, plus one
// message-level test that the dispatcher does not accept deposits yet.

import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/pool"
import "@contracts/poseidon_constants"
import "@wrappers/Pool.gen"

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

get fun `test commitment 0 and 1 are accepted`() {
    expect(parseDeposit(depositHead(0).endCell().beginParse()).commitment).toEqual(0);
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

get fun `test dispatcher does not accept deposits yet`() {
    val pool = Pool.fromStorage({
        denomination: grams("10"),
        depositFee: grams("0.2"),
        depth: 4,
        historySize: 5,
        levelsPerStep: 4,
        tree: null,
    });
    val deployer = testing.treasury("deployer");
    val deployMessage = createMessage({
        bounce: true,
        value: grams("1"),
        dest: { workchain: BASECHAIN, stateInit: pool.stateInit! },
        body: Init {},
    });
    expect(net.send(deployer.address, deployMessage)).toHaveSuccessfulDeploy({ to: pool.address });
    val sender = testing.treasury("sender");
    val res = pool.sendAny(
        sender.address,
        depositHead(1).endCell(),
        { value: grams("10.2"), bounce: true },
    );
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: 63 });
    expect(res).toHaveTx({ from: pool.address, to: sender.address, bounced: true });
    expect(pool.getNextIndex()).toEqual(0);
}
