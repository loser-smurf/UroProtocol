// Withdraw checks (step 7.3), against real Groth16 proofs from the Rust prover
// (circuits/withdraw/artifacts/withdraw_proofs.bin, `npm run gen:withdraw`; INSECURE setup,
// FAKE notes). The test network's global id is set to testnet (-3).
//
// Order (spec §14): opcode -> value -> canonical inputs -> domain -> fee -> root -> proof.
// Every check has its own test and a test that it runs before the next one. A withdraw that
// passes every check currently ends in WithdrawNotImplemented (499): the payout is step 7.4.
// Threat model W*: see docs/threat-model.md "Withdraw checks".

import "@acton/build"
import "@acton/fs"
import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@acton/types/transaction"
import "@contracts/pool"
import "@contracts/poseidon_constants"
import "@contracts/withdraw_verifier"
import "@wrappers/Pool.gen"
import "@tests/lib/snake"
import "@tests/lib/vectors"

const PROOFS_BIN = "circuits/withdraw/artifacts/withdraw_proofs.bin"
const MERKLE20_BIN = "crates/common/vectors/merkle_depth20.bin"
const TESTNET_GLOBAL_ID = -3

const DENOMINATION = 10000000000 // 10 TON
const DEPOSIT_FEE = 300000000 // 0.3 TON, spec §10
const PASSED = 499 // WithdrawNotImplemented: every check passed

const KIND_VALID = 0
const KIND_OTHER_POOL = 1
const KIND_OTHER_NETWORK = 2

struct ProofCase {
    kind: int
    piA: slice
    piB: slice
    piC: slice
    root: int
    nullifierHash: int
    recipient: address
    relayer: address
    fee: int
}

struct Fixture {
    codeHash: int
    pool: address
    cases: array<ProofCase>
}

fun loadAddr(mutate s: slice): address {
    var wc = loadSnakeUint(mutate s, 8);
    if (wc >= 128) {
        wc -= 256;
    }
    return address.fromWorkchainAndHash(wc, loadSnakeUint(mutate s, 256));
}

fun loadFixture(): Fixture {
    var s = fs.readBytes(PROOFS_BIN)!;
    expect(loadSnakeUint(mutate s, 8)).toEqual(1);
    val codeHash = loadSnakeUint(mutate s, 256);
    val pool = loadAddr(mutate s);
    val n = loadSnakeUint(mutate s, 8);
    var cases: array<ProofCase> = [];
    repeat (n) {
        val kind = loadSnakeUint(mutate s, 8);
        val piA = loadSnakeBits(mutate s, 48 * 8);
        val piB = loadSnakeBits(mutate s, 96 * 8);
        val piC = loadSnakeBits(mutate s, 48 * 8);
        val root = loadSnakeUint(mutate s, 256);
        val nullifierHash = loadSnakeUint(mutate s, 256);
        val recipient = loadAddr(mutate s);
        val relayer = loadAddr(mutate s);
        val fee = loadSnakeUint(mutate s, 128);
        cases.push({ kind, piA, piB, piC, root, nullifierHash, recipient, relayer, fee });
    }
    expect(snakeIsEmpty(s)).toBeTrue();
    return {
        codeHash,
        pool,
        cases,
    };
}

fun useTestnet() {
    var config = testing.getConfig();
    config.set(19, beginCell().storeInt(TESTNET_GLOBAL_ID, 32).endCell());
    expect(testing.setConfig(config)).toBeTrue();
    expect(blockchain.configParam(19)!.beginParse().loadInt(32)).toEqual(TESTNET_GLOBAL_ID);
}

fun poolParams(denomination: int): PoolStorage {
    return {
        denomination,
        depositFee: DEPOSIT_FEE,
        depth: 20,
        historySize: 30,
        levelsPerStep: 4,
        tree: null,
    };
}

fun deployPool(st: PoolStorage): Pool {
    val pool = Pool.fromStorage(st);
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

/// Canonical test pool with the 8 FAKE deposits of the depth-20 vectors.
fun livePool(): (Pool, Fixture) {
    useTestnet();
    val fx = loadFixture();
    val pool = deployPool(poolParams(DENOMINATION));
    expect(pool.address == fx.pool).toBeTrue();
    var s = fs.readBytes(MERKLE20_BIN)!;
    loadMerkleHeader(mutate s);
    val sender = testing.treasury("depositor");
    repeat (8) {
        val (commitment, _) = loadMerkleDeposit(mutate s, 20);
        pool.sendDeposit(
            sender.address,
            commitment,
            { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
        );
    }
    expect(pool.getNextIndex()).toEqual(8);
    return (pool, fx);
}

fun pointCell(p: slice): cell {
    return beginCell().storeSlice(p).endCell();
}

fun proofCell(c: ProofCase): cell {
    return beginCell()
        .storeRef(pointCell(c.piA))
        .storeRef(pointCell(c.piB))
        .storeRef(pointCell(c.piC))
        .endCell();
}

fun body(c: ProofCase): cell {
    return Withdraw {
        proof: proofCell(c),
        root: c.root,
        nullifierHash: c.nullifierHash,
        ext: WithdrawExt {
            recipient: c.recipient,
            relayer: c.relayer,
            fee: c.fee,
        }.toCell(),
    }.toCell();
}

fun dataHash(addr: address): int {
    val st = testing.getAccountState(addr)!.storage.state;
    if (st is TlbAccountStateActive) {
        return st.stateInit.data!.hash();
    }
    throw 999;
}

/// Sends `b` with `value`; expects exit `exitCode`, a bounce to the sender, no other message
/// from the pool, and no state change. Returns the gas of the pool transaction.
fun expectExit(pool: Pool, b: cell, value: int, exitCode: int): int {
    val sender = testing.treasury("relayer-wallet");
    val before = dataHash(pool.address);
    val res = pool.sendAny(sender.address, b, { value, bounce: true });
    expect(res).toHaveFailedTx({ to: pool.address, exitCode });
    expect(res).toHaveTx({ from: pool.address, to: sender.address, bounced: true });
    expect(res.size()).toEqual(2); // the pool's transaction and the bounce
    expect(dataHash(pool.address)).toEqual(before);
    return res.at(0).gasUsed;
}

fun expectPasses(pool: Pool, c: ProofCase): int {
    return expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PASSED);
}

// ------------------------------------------------------------------ fixtures are current

get fun `test proofs are bound to the current pool code`() {
    val fx = loadFixture();
    // If this fails, the pool code changed: run `npm run gen:withdraw`.
    expect(build("Pool").hash()).toEqual(fx.codeHash);
    expect(Pool.fromStorage(poolParams(DENOMINATION)).address == fx.pool).toBeTrue();
    expect(fx.cases.size()).toEqual(5);
}

// ------------------------------------------------------------------ all checks pass

get fun `test valid proofs pass every check`() {
    val (pool, fx) = livePool();
    var i = 0;
    while (i < fx.cases.size()) {
        val c = fx.cases.get(i);
        if (c.kind == KIND_VALID) {
            val gas = expectPasses(pool, c);
            println("withdraw checks incl. verify: {} gas", gas);
        }
        i += 1;
    }
}

// ------------------------------------------------------------------ 1. opcode / parse

get fun `test unknown opcode and the verifier's own opcode are rejected`() {
    val (pool, _) = livePool();
    expectExit(pool, beginCell().storeUint(0x55524f58, 32).endCell(), WITHDRAW_MIN_VALUE, 63);
    // The imported verifier's message (`Verify`) is not part of the pool's dispatcher.
    val verifyBody = beginCell()
        .storeUint(0x3b3cca17, 32)
        .storeRef(beginCell().endCell())
        .storeRef(beginCell().endCell())
        .endCell();
    expectExit(pool, verifyBody, WITHDRAW_MIN_VALUE, 63);
}

fun isNonZero(code: int32): bool {
    return code != 0;
}

get fun `test malformed withdraw bodies are rejected`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    val sender = testing.treasury("relayer-wallet");
    val extOk = WithdrawExt {
        recipient: c.recipient,
        relayer: c.relayer,
        fee: c.fee,
    }.toCell();
    val extLong = beginCell().storeSlice(extOk.beginParse()).storeUint(0, 1).endCell();
    val bodies: array<cell> = [
        // trailing bit in the body
        beginCell().storeSlice(body(c).beginParse()).storeUint(1, 1).endCell(),
        // trailing bit in the ext ref
        beginCell()
            .storeUint(0x55524f57, 32)
            .storeRef(proofCell(c))
            .storeUint(c.root, 256)
            .storeUint(c.nullifierHash, 256)
            .storeRef(extLong)
            .endCell(),
        // missing ext ref
        beginCell()
            .storeUint(0x55524f57, 32)
            .storeRef(proofCell(c))
            .storeUint(c.root, 256)
            .storeUint(c.nullifierHash, 256)
            .endCell(),
        // truncated nullifier hash
        beginCell()
            .storeUint(0x55524f57, 32)
            .storeRef(proofCell(c))
            .storeUint(c.root, 256)
            .storeUint(c.nullifierHash >> 1, 255)
            .storeRef(extOk)
            .endCell(),
    ];
    var i = 0;
    while (i < bodies.size()) {
        val before = dataHash(pool.address);
        val res = pool.sendAny(
            sender.address,
            bodies.get(i),
            { value: WITHDRAW_MIN_VALUE, bounce: true },
        );
        expect(res).toHaveFailedTx({ to: pool.address, exitCode: isNonZero });
        expect(res).toNotHaveTx({ to: pool.address, exitCode: PASSED });
        expect(dataHash(pool.address)).toEqual(before);
        i += 1;
    }
}

// ------------------------------------------------------------------ 2. minimal value

get fun `test value below the minimum is rejected before anything else`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    val gas = expectExit(
        pool,
        body(c),
        WITHDRAW_MIN_VALUE - 1,
        PoolErrors.WithdrawValueTooLow as int,
    );
    // Rejected cheaply: the proof was not verified.
    expect(gas < 20000).toBeTrue();
    // Exactly the minimum is enough.
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PASSED);
    // Value check runs before the canonical check.
    var bad = c;
    bad.root = c.root + BLS_R;
    expectExit(pool, body(bad), WITHDRAW_MIN_VALUE - 1, PoolErrors.WithdrawValueTooLow as int);
}

// ------------------------------------------------------------------ 3. canonical inputs

get fun `test root + r is rejected`() {
    val (pool, fx) = livePool();
    var c = fx.cases.get(0);
    c.root = c.root + BLS_R;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.InputNotCanonical as int);
}

get fun `test nullifierHash + r is rejected`() {
    val (pool, fx) = livePool();
    var c = fx.cases.get(0);
    c.nullifierHash = c.nullifierHash + BLS_R;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.InputNotCanonical as int);
}

get fun `test inputs equal to r are rejected`() {
    val (pool, fx) = livePool();
    var c = fx.cases.get(0);
    c.root = BLS_R;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.InputNotCanonical as int);
    c = fx.cases.get(0);
    c.nullifierHash = BLS_R;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.InputNotCanonical as int);
}

get fun `test canonical check runs before the domain and fee checks`() {
    val (pool, fx) = livePool();
    var c = fx.cases.get(0);
    c.nullifierHash = c.nullifierHash + BLS_R;
    c.recipient = address.fromWorkchainAndHash(1, 0xaa);
    c.fee = DENOMINATION + 1;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.InputNotCanonical as int);
}

// ------------------------------------------------------------------ 4. domain

get fun `test proof bound to another pool fails`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(3);
    expect(c.kind).toEqual(KIND_OTHER_POOL);
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.WrongProof as int);
}

get fun `test proof bound to another network fails`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(4);
    expect(c.kind).toEqual(KIND_OTHER_NETWORK);
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.WrongProof as int);
}

get fun `test valid proof fails on mainnet config (network is read from config)`() {
    val (pool, fx) = livePool();
    var config = testing.getConfig();
    config.set(19, beginCell().storeInt(-239, 32).endCell());
    expect(testing.setConfig(config)).toBeTrue();
    expectExit(pool, body(fx.cases.get(0)), WITHDRAW_MIN_VALUE, PoolErrors.WrongProof as int);
}

get fun `test recipient or relayer outside workchains 0 and -1 is rejected`() {
    val (pool, fx) = livePool();
    var c = fx.cases.get(0);
    c.recipient = address.fromWorkchainAndHash(1, 0xaa);
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.BadAddress as int);
    c = fx.cases.get(0);
    c.relayer = address.fromWorkchainAndHash(7, 0xbb);
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.BadAddress as int);
}

get fun `test withdraw on a pool that was never initialised is rejected`() {
    useTestnet();
    val fx = loadFixture();
    val pool = Pool.fromStorage(poolParams(DENOMINATION));
    // Failed deploy: the account exists with tree = null (spec §9).
    val deployMessage = createMessage({
        bounce: false,
        value: grams("1"),
        dest: { workchain: BASECHAIN, stateInit: pool.stateInit! },
        body: ContinueInsert {},
    });
    net.send(testing.treasury("deployer").address, deployMessage);
    expectExit(pool, body(fx.cases.get(0)), WITHDRAW_MIN_VALUE, PoolErrors.NotInitialized as int);
}

get fun `test domain check runs before the fee check`() {
    val (pool, fx) = livePool();
    var c = fx.cases.get(0);
    c.recipient = address.fromWorkchainAndHash(1, 0xaa);
    c.fee = DENOMINATION + 1;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.BadAddress as int);
}

// ------------------------------------------------------------------ 5. fee

get fun `test fee above the denomination is rejected`() {
    val (pool, fx) = livePool();
    var c = fx.cases.get(0);
    c.fee = DENOMINATION + 1;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.FeeTooHigh as int);
    c.fee = (1 << 128) - 1;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.FeeTooHigh as int);
}

get fun `test fee equal to the denomination is allowed`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(2);
    expect(c.fee).toEqual(DENOMINATION);
    expectPasses(pool, c);
}

get fun `test fee check runs before the root check`() {
    val (pool, fx) = livePool();
    var c = fx.cases.get(0);
    c.fee = DENOMINATION + 1;
    c.root = c.root + 1;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.FeeTooHigh as int);
}

// ------------------------------------------------------------------ 6. known root

get fun `test unknown root is rejected`() {
    val (pool, fx) = livePool();
    var c = fx.cases.get(0);
    c.root = c.root + 1;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.UnknownRoot as int);
    c.root = 0;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.UnknownRoot as int);
}

get fun `test older root still in the history is accepted`() {
    val (pool, fx) = livePool();
    expectPasses(pool, fx.cases.get(1)); // root after 2 of 8 deposits
}

get fun `test root check runs before the proof check`() {
    val (pool, fx) = livePool();
    var c = fx.cases.get(0);
    c.root = c.root + 1;
    c.piA = fx.cases.get(1).piA; // also a wrong proof
    val gas = expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.UnknownRoot as int);
    println("rejected at the root check: {} gas", gas);
}

// ------------------------------------------------------------------ 7. proof

get fun `test changing any bound field breaks the proof`() {
    val (pool, fx) = livePool();
    val c0 = fx.cases.get(0);
    var c = c0;
    c.recipient = address.fromWorkchainAndHash(0, 0xab);
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.WrongProof as int);
    c = c0;
    c.relayer = address.fromWorkchainAndHash(0, 0xbc);
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.WrongProof as int);
    c = c0;
    c.relayer = c0.recipient;      // swap recipient and relayer
    c.recipient = c0.relayer;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.WrongProof as int);
    c = c0;
    c.fee = c0.fee - 1;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.WrongProof as int);
    c = c0;
    c.nullifierHash = c0.nullifierHash + 1;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.WrongProof as int);
    c = c0;
    c.root = fx.cases.get(1).root; // another known root
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.WrongProof as int);
}

get fun `test proof of another note or swapped points fails`() {
    val (pool, fx) = livePool();
    val c0 = fx.cases.get(0);
    var c = c0;
    c.piA = fx.cases.get(2).piA;
    c.piB = fx.cases.get(2).piB;
    c.piC = fx.cases.get(2).piC;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.WrongProof as int);
    c = c0;
    c.piA = c0.piC;
    c.piC = c0.piA;
    expectExit(pool, body(c), WITHDRAW_MIN_VALUE, PoolErrors.WrongProof as int);
}

get fun `test malformed proof points are rejected by the verifier`() {
    val (pool, fx) = livePool();
    val c = fx.cases.get(0);
    val invalid = VerifierErrors.InvalidInputs as int;
    val root = c.root;
    val nh = c.nullifierHash;
    val ext = WithdrawExt {
        recipient: c.recipient,
        relayer: c.relayer,
        fee: c.fee,
    }.toCell();
    // pi_a one byte short
    var shortA = c.piA;
    val truncated = beginCell()
        .storeRef(beginCell().storeSlice(shortA.loadBits(47 * 8)).endCell())
        .storeRef(pointCell(c.piB))
        .storeRef(pointCell(c.piC))
        .endCell();
    expectExit(
        pool,
        Withdraw {
            proof: truncated,
            root,
            nullifierHash: nh,
            ext,
        }.toCell(),
        WITHDRAW_MIN_VALUE,
        invalid,
    );
    // four refs
    val fourRefs = beginCell()
        .storeRef(pointCell(c.piA))
        .storeRef(pointCell(c.piB))
        .storeRef(pointCell(c.piC))
        .storeRef(pointCell(c.piC))
        .endCell();
    expectExit(
        pool,
        Withdraw {
            proof: fourRefs,
            root,
            nullifierHash: nh,
            ext,
        }.toCell(),
        WITHDRAW_MIN_VALUE,
        invalid,
    );
    // pi_a of the right length but not a valid point (48 bytes of 0x9f)
    var gb = beginCell();
    repeat (48) {
        gb.storeUint(0x9f, 8);
    }
    val garbage = gb.endCell();
    val offCurve = beginCell()
        .storeRef(garbage)
        .storeRef(pointCell(c.piB))
        .storeRef(pointCell(c.piC))
        .endCell();
    expectExit(
        pool,
        Withdraw {
            proof: offCurve,
            root,
            nullifierHash: nh,
            ext,
        }.toCell(),
        WITHDRAW_MIN_VALUE,
        invalid,
    );
}

// ------------------------------------------------------------------ no get-method leak

get fun `test the imported verifier's get-method is not exposed by the pool`() {
    val (pool, _) = livePool();
    // The generated verifier defines `get fun verify(...)`; the pool must not expose it (a
    // client calling it remotely with its own proof would leak the proof). Exit code 11:
    // no such get-method.
    expect(net.runGetMethodExt<bool>(pool.address, "verify").meta.exitCode).toEqual(11);
    expect(net.runGetMethodExt<int>(pool.address, "getNextIndex").meta.exitCode).toEqual(0);
}
