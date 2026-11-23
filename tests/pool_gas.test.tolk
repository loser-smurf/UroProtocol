// Deposit cost and storage reserve (step 6.7). Working assumption: depth 20, history 30,
// 4 levels per step (spec #6 pending). Prices: the emulator's bundled basechain config
// (open question 26).
//
// Measurement pools: to reach the last leaf (index 2^20 - 1) without a million deposits, a
// TEST-ONLY pool is deployed with a planted `nextIndex`. Its address differs from any
// canonical pool (threat model P1); it is used only to measure gas, never to check roots.
// Poseidon's cost does not depend on the values hashed, so planted subtrees do not change gas.
// Commitments are FAKE test values.

import "@stdlib/gas-payments"
import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@contracts/merkle_tree"
import "@contracts/pool"
import "@wrappers/Pool.gen"

const DENOMINATION = 10000000000 // 10 TON
const DEPTH = 20
const HISTORY = 30
const LEVELS_PER_STEP = 4
const SECONDS_PER_YEAR = 31536000

/// Generous fee for measuring: whatever is not spent stays in the pool.
const MEASURE_FEE = 1000000000 // 1 TON

/// Deploys a TEST-ONLY pool whose next leaf is `nextIndex`, funded with 1 TON. Deploy uses a
/// non-bounceable message that fails (`ContinueInsert` with nothing pending): the StateInit is
/// applied and the value stays (spec §9, failed deploy).
fun deployPlanted(nextIndex: int, depositFee: int): Pool {
    var tree = MerkleTree.create(DEPTH, HISTORY);
    tree.nextIndex = nextIndex;
    val pool = Pool.fromStorage({
        denomination: DENOMINATION,
        depositFee,
        depth: DEPTH,
        historySize: HISTORY,
        levelsPerStep: LEVELS_PER_STEP,
        tree,
    });
    val deployMessage = createMessage({
        bounce: false,
        value: grams("1"),
        dest: { workchain: BASECHAIN, stateInit: pool.stateInit! },
        body: ContinueInsert {},
    });
    net.send(testing.treasury("deployer").address, deployMessage);
    expect(pool.getNextIndex()).toEqual(nextIndex);
    return pool;
}

struct DepositCost {
    steps: int
    maxStepGas: int
    totalGas: int
    /// Everything the deposit consumed: gas, forward fees of the log and continuations.
    totalCost: int
}

fun measure(pool: Pool, commitment: int, fee: int): DepositCost {
    val before = testing.getAccountBalance(pool.address);
    val res = pool.sendDeposit(
        testing.treasury("sender").address,
        commitment,
        { value: DENOMINATION + fee, bounce: true },
    );
    var maxStepGas = 0;
    var totalGas = 0;
    var i = 0;
    while (i < res.size()) {
        expect(res).toHaveSuccessfulTx({ to: pool.address });
        maxStepGas = max(maxStepGas, res.at(i).gasUsed);
        totalGas += res.at(i).gasUsed;
        i += 1;
    }
    val gained = testing.getAccountBalance(pool.address) - before;
    return {
        steps: res.size(),
        maxStepGas,
        totalGas,
        totalCost: DENOMINATION + fee - gained,
    };
}

get fun `test measure deposit cost over leaf positions`() {
    val last = (1 << DEPTH) - 1;
    val indices: array<int> = [
        0,
        1,
        0x55555,
        0xAAAAA,
        1 << (DEPTH - 1),
        last - 1,
        last,
    ];
    var worstStep = 0;
    var worstTotalGas = 0;
    var worstCost = 0;
    var k = 0;
    while (k < indices.size()) {
        val idx = indices.get(k);
        val pool = deployPlanted(idx, MEASURE_FEE);
        val c = measure(pool, 1000 + k, MEASURE_FEE);
        expect(c.steps).toEqual(5);
        expect(pool.getNextIndex()).toEqual(idx + 1);
        println(
            "leaf {}: steps {}, max step gas {}, total gas {}, total cost {} nanoton",
            idx,
            c.steps,
            c.maxStepGas,
            c.totalGas,
            c.totalCost,
        );
        worstStep = max(worstStep, c.maxStepGas);
        worstTotalGas = max(worstTotalGas, c.totalGas);
        worstCost = max(worstCost, c.totalCost);
        k += 1;
    }
    println(
        "WORST: step gas {} (fee {}), total gas {} (fee {}), total cost {} nanoton",
        worstStep,
        calculateGasFee(BASECHAIN, worstStep),
        worstTotalGas,
        calculateGasFee(BASECHAIN, worstTotalGas),
        worstCost,
    );
    expect(worstStep < 500000).toBeTrue();
}

get fun `test measure storage fee of a live pool`() {
    val pool = deployPlanted(12345, MEASURE_FEE);
    val state = testing.getAccountState(pool.address)!;
    println(
        "pool storage: {} cells, {} bits; fee per year {} nanoton",
        state.storageStat.used.cells,
        state.storageStat.used.bits,
        testing.getAccountStorageFee(pool.address, SECONDS_PER_YEAR)!,
    );
}

// ------------------------------------------------- reserve: balance >= K * denomination + R

/// depositFee from spec §10 for depth 20.
const DEPOSIT_FEE = 300000000 // 0.3 TON
/// Upper bound on one deposit's total cost at depth 20 (measured worst 0.1431 TON, leaf 0).
const MAX_DEPOSIT_COST = 150000000 // 0.15 TON
const INITIAL_BALANCE = 1000000000 // 1 TON sent with Init
const SECONDS_PER_MONTH = 2592000

get fun `test balance after K deposits covers K denominations plus the reserve`() {
    val pool = Pool.fromStorage({
        denomination: DENOMINATION,
        depositFee: DEPOSIT_FEE,
        depth: DEPTH,
        historySize: HISTORY,
        levelsPerStep: LEVELS_PER_STEP,
        tree: null,
    });
    val deployMessage = createMessage({
        bounce: true,
        value: INITIAL_BALANCE,
        dest: { workchain: BASECHAIN, stateInit: pool.stateInit! },
        body: Init {},
    });
    expect(net.send(testing.treasury("deployer").address, deployMessage)).toHaveSuccessfulDeploy({
        to: pool.address,
    });
    // Init itself costs gas, paid from the initial value.
    val afterInit = testing.getAccountBalance(pool.address);
    expect(afterInit > INITIAL_BALANCE - grams("0.01")).toBeTrue();

    val sender = testing.treasury("sender");
    var storagePaidBound = 0;
    val k = 10;
    var i = 0;
    while (i < k) {
        // A month passes between deposits: the pool pays storage from its balance.
        storagePaidBound += testing.getAccountStorageFee(pool.address, SECONDS_PER_MONTH)!;
        testing.setNow(testing.getNow() + SECONDS_PER_MONTH);
        val before = testing.getAccountBalance(pool.address);
        val res = pool.sendDeposit(
            sender.address,
            2000 + i,
            { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
        );
        expect(res).toHaveSuccessfulTx<Deposit>({ from: sender.address, to: pool.address });
        expect(pool.getNextIndex()).toEqual(i + 1);
        // Each deposit adds the denomination and at least fee - max cost to the reserve, minus
        // the month of storage charged in this transaction.
        val gained = testing.getAccountBalance(pool.address) - before;
        expect(gained >= DENOMINATION + DEPOSIT_FEE - MAX_DEPOSIT_COST - grams("0.01")).toBeTrue();
        i += 1;
    }
    val balance = testing.getAccountBalance(pool.address);
    val reserve = balance - k * DENOMINATION;
    val reserveBound = afterInit + k * (DEPOSIT_FEE - MAX_DEPOSIT_COST) - storagePaidBound;
    println("after {} deposits, one month apart: balance {} nanoton", k, balance);
    println("reserve {} (bound {}), storage paid <= {}", reserve, reserveBound, storagePaidBound);
    expect(balance >= k * DENOMINATION + reserveBound).toBeTrue();
    // The reserve grew: deposits pay for more storage than they use.
    expect(reserve > afterInit).toBeTrue();
}
