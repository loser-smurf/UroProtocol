// Deposit value (pool v2.1, spec §30, threat model DV1-DV4): a deposit must carry exactly
// `depositValue()`: the denomination plus the insertion's gas and forward fees as upper bounds
// at the network's current prices, plus the storage share. Runs `checkDepositValue` and
// `depositValue` from contracts/pool.tolk in the test VM, plus the Init-time bound.

import "@stdlib/gas-payments"
import "@acton/emulation/config"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/pool"
import "@wrappers/Pool.gen"

const DENOMINATION = 10000000000 // 10 TON
const WRONG = 406

fun storage(denomination: int, depth: int, levelsPerStep: int): PoolStorage {
    return {
        denomination,
        depth,
        historySize: 5,
        levelsPerStep,
        tree: null,
    };
}

/// The same formula written out independently of the contract's helper (spec §30).
fun expectedValue(denomination: int, steps: int): int {
    return denomination + steps * calculateGasFee(BASECHAIN, 650000) +
        (steps - 1) * calculateForwardFee(BASECHAIN, 300, 1) +
        calculateForwardFee(BASECHAIN, 320, 1) +
        calculateForwardFee(BASECHAIN, 0, 0) +
        grams("0.01");
}

/// Exit code of `checkDepositValue`; 0 if it returned.
fun valueExitCode(st: PoolStorage, value: int, extra: ExtraCurrenciesMap): int {
    try {
        checkDepositValue(st, value, extra);
        return 0;
    } catch (code) {
        return code;
    }
}

fun noExtra(): ExtraCurrenciesMap {
    return [];
}

/// Scales the basechain gas price (flat and per-unit) by `factor`.
fun scaleGasPrice(factor: int) {
    var config = testing.getConfig();
    var prices = config.getGasPrices(BASECHAIN);
    prices.flatGasPrice = prices.flatGasPrice * factor;
    prices.other.gasPrice = prices.other.gasPrice * factor;
    config.setGasPrices(prices, BASECHAIN);
    expect(testing.setConfig(config)).toBeTrue();
}

get fun `test the value is the spec formula: five steps at depth 20, about 1.23 TON per TON`() {
    val st = storage(grams("1"), 20, 4);
    val v = depositValue(st);
    expect(v).toEqual(expectedValue(grams("1"), 5));
    // Today's prices: the gas and storage part is about 0.227 TON (spec §30); about 0.074 TON
    // of it comes back.
    expect(v - grams("1") > grams("0.21")).toBeTrue();
    expect(v - grams("1") < grams("0.25")).toBeTrue();
}

get fun `test steps are rounded up`() {
    expect(depositValue(storage(DENOMINATION, 4, 4))).toEqual(expectedValue(DENOMINATION, 1));
    expect(depositValue(storage(DENOMINATION, 20, 3))).toEqual(expectedValue(DENOMINATION, 7));
    expect(depositValue(storage(DENOMINATION, 20, 20))).toEqual(expectedValue(DENOMINATION, 1));
}

get fun `test exactly the value is accepted, one nanoton off is not`() {
    // DV1, DV2.
    val st = storage(DENOMINATION, 20, 4);
    val exact = depositValue(st);
    expect(valueExitCode(st, exact, noExtra())).toEqual(0);
    expect(valueExitCode(st, exact - 1, noExtra())).toEqual(WRONG);
    expect(valueExitCode(st, exact + 1, noExtra())).toEqual(WRONG);
    expect(valueExitCode(st, 0, noExtra())).toEqual(WRONG);
    expect(valueExitCode(st, DENOMINATION, noExtra())).toEqual(WRONG);
    expect(valueExitCode(st, 2 * exact, noExtra())).toEqual(WRONG);
}

get fun `test the gas part does not depend on the denomination`() {
    // DV3: only the parameters and the network's prices; every pool of one depth pays the
    // same gas part.
    val a = depositValue(storage(grams("1"), 20, 4)) - grams("1");
    val b = depositValue(storage(grams("100"), 20, 4)) - grams("100");
    expect(a).toEqual(b);
}

get fun `test the value follows the gas price, and the old value is then refused`() {
    // DV1: a deposit priced before a price change bounces; one priced after it passes.
    val st = storage(DENOMINATION, 20, 4);
    val before = depositValue(st);
    scaleGasPrice(2);
    val after = depositValue(st);
    expect(after > before).toBeTrue();
    expect(
        after - DENOMINATION < 2 * (before - DENOMINATION),
    ).toBeTrue(); // forward fees did not double
    expect(valueExitCode(st, before, noExtra())).toEqual(WRONG);
    expect(valueExitCode(st, after, noExtra())).toEqual(0);
}

get fun `test extra currencies are rejected even with the exact amount`() {
    val st = storage(DENOMINATION, 20, 4);
    var extra = noExtra();
    extra.set(100, 1);
    expect(valueExitCode(st, depositValue(st), extra)).toEqual(
        PoolErrors.ExtraCurrenciesNotAccepted as int,
    );
}

// ------------------------------------------------------------- Init bound on the sum

fun deploy(st: PoolStorage): (Pool, SendResultList) {
    val pool = Pool.fromStorage(st);
    val deployMessage = createMessage({
        bounce: true,
        value: grams("1"),
        dest: { workchain: BASECHAIN, stateInit: pool.stateInit! },
        body: Init {},
    });
    return (pool, net.send(testing.treasury("deployer").address, deployMessage));
}

get fun `test Init rejects a denomination whose deposit no message can carry`() {
    val maxCoins = (1 << 120) - 1;
    val gasPart = depositValue(storage(0, 4, 4));
    // Value = maxCoins + 1: not representable as a message value.
    val (bad, badRes) = deploy(storage(maxCoins - gasPart + 1, 4, 4));
    expect(badRes).toHaveFailedTx({ to: bad.address, exitCode: PoolErrors.BadParams as int });
    // Value = maxCoins: still fine, and the getter answers exactly that.
    val (good, goodRes) = deploy(storage(maxCoins - gasPart, 4, 4));
    expect(goodRes).toHaveSuccessfulDeploy({ to: good.address });
    expect(good.getDepositValue()).toEqual(maxCoins);
}

get fun `test the getter answers what the check accepts`() {
    // DV2 on a deployed pool: the getter and the deposit check are the same function.
    val (pool, res) = deploy(storage(DENOMINATION, 20, 4));
    expect(res).toHaveSuccessfulDeploy({ to: pool.address });
    expect(pool.getDepositValue()).toEqual(depositValue(storage(DENOMINATION, 20, 4)));
}

get fun `test a 1000 TON pool pays the same gas part and keeps exactly its denomination`() {
    // The fifth canonical pool (spec §30): nothing in the deposit depends on the size.
    val small = depositValue(storage(grams("1"), 20, 4)) - grams("1");
    val big = depositValue(storage(grams("1000"), 20, 4)) - grams("1000");
    expect(big).toEqual(small);
    val (pool, res) = deploy(storage(grams("1000"), 20, 4));
    expect(res).toHaveSuccessfulDeploy({ to: pool.address });
    val sender = testing.treasury("whale");
    val before = testing.getAccountBalance(pool.address);
    val value = pool.getDepositValue();
    val r = pool.sendDeposit(sender.address, 4242, { value, bounce: true });
    expect(r).toHaveSuccessfulTx<Deposit>({ from: sender.address, to: pool.address });
    expect(pool.getNextIndex()).toEqual(1);
    // Keeps the denomination and the storage share; the rest went to gas or back as change.
    val gained = testing.getAccountBalance(pool.address) - before;
    expect(gained <= grams("1000") + grams("0.01")).toBeTrue();
    expect(gained >= grams("1000") + grams("0.01") - grams("0.001")).toBeTrue();
}
