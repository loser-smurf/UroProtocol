// Pool skeleton (step 6.1): deploy through `Init`, get-methods, parameter checks and strict
// opcode dispatch. Threat model P1-P5. Parameter values are working assumptions (spec #5/#6
// pending). All notes in the vectors are FAKE.

import "@acton/fs"
import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/transaction"
import "@contracts/merkle_tree"
import "@contracts/pool"
import "@contracts/poseidon_constants"
import "@wrappers/Pool.gen"
import "@tests/lib/vectors"

const MERKLE4_BIN = "crates/common/vectors/merkle_depth4.bin"
const MERKLE20_BIN = "crates/common/vectors/merkle_depth20.bin"

const DENOMINATION = 10000000000 // 10 TON

fun params(depth: int, historySize: int, levelsPerStep: int): PoolStorage {
    return {
        denomination: DENOMINATION,
        depth,
        historySize,
        levelsPerStep,
        tree: null,
    };
}

/// Sends `body` together with the pool's StateInit (bounceable).
fun deployWith(pool: Pool, from: address, body: cell): SendResultList {
    val deployMessage = createMessage({
        bounce: true,
        value: grams("1"),
        dest: { workchain: BASECHAIN, stateInit: pool.stateInit! },
        body,
    });
    return net.send(from, deployMessage);
}

fun initBody(): cell {
    return Init {}.toCell();
}

fun isActive(addr: address): bool {
    val state = testing.getAccountState(addr);
    if (state == null) {
        return false;
    }
    return state.storage.state is TlbAccountStateActive;
}

/// Current data cell hash of an active account.
fun dataHash(addr: address): int {
    val state = testing.getAccountState(addr)!;
    val st = state.storage.state;
    if (st is TlbAccountStateActive) {
        return st.stateInit.data!.hash();
    }
    throw 999;
}

fun deployPool(depth: int, historySize: int, levelsPerStep: int): Pool {
    val pool = Pool.fromStorage(params(depth, historySize, levelsPerStep));
    val res = deployWith(pool, testing.treasury("deployer").address, initBody());
    expect(res).toHaveSuccessfulDeploy({ to: pool.address });
    return pool;
}

fun initialRoot(file: string, depth: int, historySize: int): int {
    var s = fs.readBytes(file)!;
    val header = loadMerkleHeader(mutate s);
    expect(header.depth).toEqual(depth);
    expect(header.historySize).toEqual(historySize);
    return header.initialRoot;
}

fun isNonZero(code: int32): bool {
    return code != 0;
}

/// Every getter throws `NotInitialized`.
fun expectNotInitialized(pool: Pool) {
    val code = PoolErrors.NotInitialized as int;
    expect(net.runGetMethodExt<int>(pool.address, "getRoot").meta.exitCode).toEqual(code);
    expect(net.runGetMethodExt<int>(pool.address, "getNextIndex").meta.exitCode).toEqual(code);
    expect(net.runGetMethodExt<int>(pool.address, "getDenomination").meta.exitCode).toEqual(code);
    expect(net.runGetMethodExt<int>(pool.address, "getDepositValue").meta.exitCode).toEqual(code);
    expect(
        net.runGetMethodExt<bool>(pool.address, "isKnownRoot", [1]).meta.exitCode,
    ).toEqual(code);
}

/// Expects a deploy that fails with `exitCode` (0 = any non-zero code) and bounces the value.
/// Observed TON behaviour (emulator): the StateInit is still applied, so the account is
/// active with `tree = null`; every getter then throws `NotInitialized`.
fun expectDeployFails(pool: Pool, body: cell, exitCode: int) {
    val deployer = testing.treasury("deployer");
    val res = deployWith(pool, deployer.address, body);
    if (exitCode == 0) {
        expect(res).toHaveFailedTx({ to: pool.address, exitCode: isNonZero });
    } else {
        expect(res).toHaveFailedTx({ to: pool.address, exitCode });
    }
    expect(res).toHaveTx({ from: pool.address, to: deployer.address, bounced: true });
    expect(isActive(pool.address)).toBeTrue();
    expectNotInitialized(pool);
}

/// A pool with bad parameters stays dead: a later `Init` from anyone fails the same way.
fun expectBadParamsForever(pool: Pool) {
    expectDeployFails(pool, initBody(), PoolErrors.BadParams as int);
    val res = pool.sendInit(
        testing.treasury("stranger").address,
        { value: grams("1"), bounce: true },
    );
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: PoolErrors.BadParams as int });
    expectNotInitialized(pool);
}

/// After a failed deploy with valid parameters, anyone can still finish it with `Init`.
fun expectInitRecovers(pool: Pool) {
    val res = pool.sendInit(
        testing.treasury("stranger").address,
        { value: grams("1"), bounce: true },
    );
    expect(res).toHaveSuccessfulTx({ to: pool.address });
    expect(pool.getRoot()).toEqual(initialRoot(MERKLE20_BIN, 20, 30));
    expect(pool.getNextIndex()).toEqual(0);
}

// ------------------------------------------------------------------------ deploy + getters

get fun `test deploy depth 20 builds the empty tree from code`() {
    val pool = Pool.fromStorage(params(20, 30, 4));
    val res = deployWith(pool, testing.treasury("deployer").address, initBody());
    expect(res).toHaveSuccessfulDeploy({ to: pool.address });
    println("Init gas (depth 20, history 30) = {}", res.at(0).gasUsed);

    val empty = initialRoot(MERKLE20_BIN, 20, 30);
    expect(pool.getDenomination()).toEqual(DENOMINATION);
    expect(pool.getDepositValue() > DENOMINATION).toBeTrue();
    expect(pool.getRoot()).toEqual(empty);
    expect(pool.getNextIndex()).toEqual(0);
    expect(pool.isKnownRoot(empty)).toBeTrue();
    expect(pool.isKnownRoot(0)).toBeFalse();
    expect(pool.isKnownRoot(empty + 1)).toBeFalse();
    expect(pool.isKnownRoot(BLS_R - 1)).toBeFalse();
}

get fun `test deploy depth 4 matches Rust empty root`() {
    val pool = deployPool(4, 5, 4);
    val empty = initialRoot(MERKLE4_BIN, 4, 5);
    expect(pool.getRoot()).toEqual(empty);
    expect(pool.isKnownRoot(empty)).toBeTrue();
    expect(pool.getNextIndex()).toEqual(0);
}

get fun `test address depends on every parameter`() {
    val base = Pool.fromStorage(params(20, 30, 4)).address;
    var other = params(20, 30, 4);
    other.denomination = DENOMINATION + 1;
    expect(Pool.fromStorage(other).address == base).toBeFalse();
    expect(Pool.fromStorage(params(19, 30, 4)).address == base).toBeFalse();
    expect(Pool.fromStorage(params(20, 29, 4)).address == base).toBeFalse();
    expect(Pool.fromStorage(params(20, 30, 5)).address == base).toBeFalse();
}

// ------------------------------------------------------------------- P1: planted tree

get fun `test planted tree gives another address and Init rejects it`() {
    // The attacker's pool works (getters answer) but lives at a different address. Only the
    // client's address check protects users (threat model P1).
    var planted = params(4, 5, 4);
    var fake = MerkleTree.create(4, 5);
    fake.roots = packUint256Chain([12345, 0, 0, 0, 0]);
    planted.tree = fake;
    val pool = Pool.fromStorage(planted);
    expect(pool.address == Pool.fromStorage(params(4, 5, 4)).address).toBeFalse();
    val deployer = testing.treasury("deployer");
    val res = deployWith(pool, deployer.address, initBody());
    expect(res).toHaveFailedTx({
        to: pool.address,
        exitCode: PoolErrors.AlreadyInitialized as int,
    });
    expect(isActive(pool.address)).toBeTrue();
    expect(pool.isKnownRoot(12345)).toBeTrue();
}

// ------------------------------------------------------------------ P2: bad parameters

get fun `test deploy with depth 0 fails`() {
    expectBadParamsForever(Pool.fromStorage(params(0, 30, 1)));
}

get fun `test deploy with depth above max fails`() {
    expectBadParamsForever(Pool.fromStorage(params(MERKLE_MAX_DEPTH + 1, 30, 4)));
}

get fun `test deploy with history 0 fails`() {
    expectBadParamsForever(Pool.fromStorage(params(20, 0, 4)));
}

get fun `test deploy with levelsPerStep 0 fails`() {
    expectBadParamsForever(Pool.fromStorage(params(20, 30, 0)));
}

get fun `test deploy with levelsPerStep above depth fails`() {
    expectBadParamsForever(Pool.fromStorage(params(4, 5, 5)));
}

get fun `test deploy with denomination 0 fails`() {
    var p = params(20, 30, 4);
    p.denomination = 0;
    expectBadParamsForever(Pool.fromStorage(p));
}

get fun `test max depth and history are accepted`() {
    val pool = deployPool(MERKLE_MAX_DEPTH, 255, 4);
    expect(pool.getNextIndex()).toEqual(0);
}

get fun `test more than 4 levels per step fail: one step would exceed the gas bound`() {
    // DV6 (spec §30): depositValue prices each step at INSERT_STEP_GAS, which 5 levels exceed.
    expectBadParamsForever(Pool.fromStorage(params(20, 30, 5)));
    expectBadParamsForever(Pool.fromStorage(params(MERKLE_MAX_DEPTH, 30, MERKLE_MAX_DEPTH)));
    val ok = deployPool(4, 5, 4);
    expect(ok.getNextIndex()).toEqual(0);
}

// ------------------------------------------------------- P4: deploy without a valid Init

get fun `test deploy with empty body fails`() {
    val pool = Pool.fromStorage(params(20, 30, 4));
    expectDeployFails(pool, beginCell().endCell(), PoolErrors.EmptyBody as int);
    expectInitRecovers(pool);
}

get fun `test deploy with unknown opcode fails`() {
    val pool = Pool.fromStorage(params(20, 30, 4));
    expectDeployFails(pool, beginCell().storeUint(0xdeadbeef, 32).endCell(), 63);
    expectInitRecovers(pool);
}

get fun `test deploy with Init plus trailing data fails`() {
    val body = beginCell().storeUint(0x55524f49, 32).storeUint(1, 1).endCell();
    val pool = Pool.fromStorage(params(20, 30, 4));
    expectDeployFails(pool, body, 0);
    expectInitRecovers(pool);
}

// ------------------------------------------------------- P3, P4 after deploy

get fun `test second Init fails and changes nothing`() {
    val pool = deployPool(20, 30, 4);
    val before = dataHash(pool.address);
    val stranger = testing.treasury("stranger");
    val res = pool.sendInit(stranger.address, { value: grams("1"), bounce: true });
    expect(res).toHaveFailedTx({
        to: pool.address,
        exitCode: PoolErrors.AlreadyInitialized as int,
    });
    expect(res).toHaveTx({ from: pool.address, to: stranger.address, bounced: true });
    expect(dataHash(pool.address)).toEqual(before);
}

get fun `test plain transfer is rejected and bounced`() {
    val pool = deployPool(20, 30, 4);
    val before = dataHash(pool.address);
    val sender = testing.treasury("sender");
    val res = pool.sendAny(
        sender.address,
        beginCell().endCell(),
        { value: grams("1"), bounce: true },
    );
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: PoolErrors.EmptyBody as int });
    expect(res).toHaveTx({ from: pool.address, to: sender.address, bounced: true });
    expect(dataHash(pool.address)).toEqual(before);
}

get fun `test text comment is rejected`() {
    val pool = deployPool(20, 30, 4);
    val before = dataHash(pool.address);
    val sender = testing.treasury("sender");
    val body = beginCell().storeUint(0, 32).storeUint(0x6869, 16).endCell(); // "hi"
    val res = pool.sendAny(sender.address, body, { value: grams("1"), bounce: true });
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: 63 });
    expect(dataHash(pool.address)).toEqual(before);
}

get fun `test unknown opcode is rejected`() {
    val pool = deployPool(20, 30, 4);
    val before = dataHash(pool.address);
    val sender = testing.treasury("sender");
    val body = beginCell().storeUint(0x12345678, 32).storeUint(7, 64).endCell();
    val res = pool.sendAny(sender.address, body, { value: grams("1"), bounce: true });
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: 63 });
    expect(res).toHaveTx({ from: pool.address, to: sender.address, bounced: true });
    expect(dataHash(pool.address)).toEqual(before);
}

/// The pool's own opcodes (`0x55524fXX`): Init, Deposit, ContinueInsert, Withdraw, SpentOk,
/// AlreadySpent. Everything else in that prefix must be unknown.
fun isPoolOpcode(op: int): bool {
    return op == 0x55524f49 || op == 0x55524f44 || op == 0x55524f43 || op == 0x55524f57 ||
        op == 0x55524f53 ||
        op == 0x55524f41;
}

get fun `test no hidden entry point: every other opcode of the prefix and random ones are rejected`() {
    // P6: no admin, setter or debug message exists. All 250 other opcodes of the project's
    // prefix (incl. MarkSpent, which only the nullifier accepts) and 64 pseudo-random opcodes
    // fail with 63, bounce, and leave the state and the balance untouched.
    val pool = deployPool(20, 30, 4);
    val before = dataHash(pool.address);
    val sender = testing.treasury("sender");
    var rejected = 0;
    var low = 0;
    while (low < 256) {
        val op = 0x55524f00 + low;
        if (!isPoolOpcode(op)) {
            val body = beginCell().storeUint(op, 32).storeUint(0, 256).endCell();
            val res = pool.sendAny(sender.address, body, { value: grams("1"), bounce: true });
            expect(res).toHaveFailedTx({ to: pool.address, exitCode: 63 });
            expect(res).toHaveTx({ from: pool.address, to: sender.address, bounced: true });
            rejected += 1;
        }
        low += 1;
    }
    var x = 0x2545F491;
    repeat (64) {
        x = (x * 1103515245 + 12345) % (1 << 32);
        if (!isPoolOpcode(x)) {
            val body = beginCell().storeUint(x, 32).endCell();
            val res = pool.sendAny(sender.address, body, { value: grams("1"), bounce: true });
            expect(res).toHaveFailedTx({ to: pool.address, exitCode: 63 });
            rejected += 1;
        }
    }
    expect(rejected >= 250 + 60).toBeTrue();
    expect(dataHash(pool.address)).toEqual(before);
    expect(pool.getNextIndex()).toEqual(0);
}

get fun `test short body is rejected`() {
    val pool = deployPool(20, 30, 4);
    val before = dataHash(pool.address);
    val sender = testing.treasury("sender");
    val body = beginCell().storeUint(0x55, 8).endCell();
    val res = pool.sendAny(sender.address, body, { value: grams("1"), bounce: true });
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: isNonZero });
    expect(dataHash(pool.address)).toEqual(before);
}

// ------------------------------------------------------- P5: getters need Init

get fun `test non-bounceable failed deploy keeps the value and needs Init`() {
    val pool = Pool.fromStorage(params(20, 30, 4));
    val deployer = testing.treasury("deployer");
    val deployMessage = createMessage({
        bounce: false,
        value: grams("1"),
        dest: { workchain: BASECHAIN, stateInit: pool.stateInit! },
        body: beginCell().storeUint(0xdeadbeef, 32).endCell(),
    });
    val res = net.send(deployer.address, deployMessage);
    expect(res).toHaveFailedTx({ to: pool.address, exitCode: 63 });
    expect(res).toNotHaveTx({ from: pool.address, to: deployer.address });
    expect(isActive(pool.address)).toBeTrue();
    expect(testing.getAccountBalance(pool.address) > 0).toBeTrue();
    expectNotInitialized(pool);
    expectInitRecovers(pool);
}
