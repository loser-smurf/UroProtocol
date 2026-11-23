// Shared fixture for the withdraw tests: real proofs from the Rust prover
// (circuits/withdraw/artifacts/withdraw_proofs.bin, `npm run gen:withdraw`; INSECURE setup,
// FAKE notes) and a canonical test pool holding the 8 FAKE deposits of the depth-20 vectors.

import "@acton/fs"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/transaction"
import "@contracts/pool"
import "@wrappers/Pool.gen"
import "snake"
import "vectors"

const PROOFS_BIN = "circuits/withdraw/artifacts/withdraw_proofs.bin"
const MERKLE20_BIN = "crates/common/vectors/merkle_depth20.bin"
const TESTNET_GLOBAL_ID = -3

const DENOMINATION = 10000000000 // 10 TON
const DEPOSIT_FEE = 300000000 // 0.3 TON, spec §10
const MARK_SPENT_OP = 0x55524f4d
/// Value the tests attach to a withdraw: comfortably above `getWithdrawMinValue()` (0.0431
/// TON for this pool, spec §18). The minimum itself is tested in pool_gas_budget.
const WITHDRAW_VALUE = 200000000 // 0.2 TON

const KIND_VALID = 0
const KIND_OTHER_POOL = 1
const KIND_OTHER_NETWORK = 2
const KIND_SAME_NOTE = 3
const KIND_DUPLICATE_LEAF = 4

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

/// Canonical test pool whose deposits are FAKE notes 0, 1, 0: the commitment of note 0 sits at
/// leaves 0 and 2 (duplicates are accepted, spec §11). Proof cases of kind DUPLICATE_LEAF.
fun duplicatePool(): (Pool, Fixture) {
    useTestnet();
    val fx = loadFixture();
    val pool = deployPool(poolParams(DENOMINATION));
    expect(pool.address == fx.pool).toBeTrue();
    var s = fs.readBytes(MERKLE20_BIN)!;
    loadMerkleHeader(mutate s);
    val (c0, _) = loadMerkleDeposit(mutate s, 20);
    val (c1, _) = loadMerkleDeposit(mutate s, 20);
    val sender = testing.treasury("depositor");
    val commitments = [c0, c1, c0];
    var i = 0;
    while (i < 3) {
        pool.sendDeposit(
            sender.address,
            commitments.get(i),
            { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
        );
        i += 1;
    }
    expect(pool.getNextIndex()).toEqual(3);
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
