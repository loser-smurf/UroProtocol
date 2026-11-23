// Deposit value check (step 6.3): exactly denomination + depositFee nanoton and no extra
// currencies. Runs `checkDepositValue` from contracts/pool.tolk in the test VM, plus the
// Init-time bound that makes the exact amount representable in a message.

import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/pool"
import "@wrappers/Pool.gen"

const DENOMINATION = 10000000000 // 10 TON
const DEPOSIT_FEE = 300000000 // 0.3 TON, spec §10 (depth 20)
const EXACT = DENOMINATION + DEPOSIT_FEE

fun storage(denomination: int, depositFee: int): PoolStorage {
    return {
        denomination,
        depositFee,
        depth: 4,
        historySize: 5,
        levelsPerStep: 4,
        tree: null,
    };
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

const WRONG = 406

get fun `test exact amount is accepted`() {
    expect(valueExitCode(storage(DENOMINATION, DEPOSIT_FEE), EXACT, noExtra())).toEqual(0);
}

get fun `test one nanoton less is rejected`() {
    expect(valueExitCode(storage(DENOMINATION, DEPOSIT_FEE), EXACT - 1, noExtra())).toEqual(WRONG);
}

get fun `test one nanoton more is rejected`() {
    expect(valueExitCode(storage(DENOMINATION, DEPOSIT_FEE), EXACT + 1, noExtra())).toEqual(WRONG);
}

get fun `test zero is rejected`() {
    expect(valueExitCode(storage(DENOMINATION, DEPOSIT_FEE), 0, noExtra())).toEqual(WRONG);
}

get fun `test denomination alone or fee alone is rejected`() {
    val st = storage(DENOMINATION, DEPOSIT_FEE);
    expect(valueExitCode(st, DENOMINATION, noExtra())).toEqual(WRONG);
    expect(valueExitCode(st, DEPOSIT_FEE, noExtra())).toEqual(WRONG);
    expect(valueExitCode(st, 2 * EXACT, noExtra())).toEqual(WRONG);
}

get fun `test extra currencies are rejected even with the exact amount`() {
    var extra = noExtra();
    extra.set(100, 1);
    expect(valueExitCode(storage(DENOMINATION, DEPOSIT_FEE), EXACT, extra)).toEqual(
        PoolErrors.ExtraCurrenciesNotAccepted as int,
    );
}

get fun `test zero fee pool takes exactly the denomination`() {
    val st = storage(DENOMINATION, 0);
    expect(valueExitCode(st, DENOMINATION, noExtra())).toEqual(0);
    expect(valueExitCode(st, DENOMINATION + 1, noExtra())).toEqual(WRONG);
}

get fun `test largest representable amount is accepted`() {
    val maxCoins = (1 << 120) - 1;
    val st = storage(maxCoins - 5, 5);
    expect(valueExitCode(st, maxCoins, noExtra())).toEqual(0);
    expect(valueExitCode(st, maxCoins - 1, noExtra())).toEqual(WRONG);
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

get fun `test Init rejects a sum that no message can carry`() {
    val maxCoins = (1 << 120) - 1;
    // Sum = maxCoins + 1: not representable as a message value.
    val (bad, badRes) = deploy(storage(maxCoins, 1));
    expect(badRes).toHaveFailedTx({ to: bad.address, exitCode: PoolErrors.BadParams as int });
    // Sum = maxCoins: still fine.
    val share = grams("0.01") + 1;
    val (good, goodRes) = deploy(storage(maxCoins - share, share));
    expect(goodRes).toHaveSuccessfulDeploy({ to: good.address });
    expect(good.getDenomination()).toEqual(maxCoins - share);
}

/// spec §26: a deposit fee that cannot even cover the storage share is refused at Init.
get fun `test Init rejects a deposit fee not above the storage share`() {
    val (atShare, atShareRes) = deploy(storage(grams("1"), grams("0.01")));
    expect(
        atShareRes,
    ).toHaveFailedTx({ to: atShare.address, exitCode: PoolErrors.BadParams as int });
    val (zero, zeroRes) = deploy(storage(grams("1"), 0));
    expect(zeroRes).toHaveFailedTx({ to: zero.address, exitCode: PoolErrors.BadParams as int });
    val (ok, okRes) = deploy(storage(grams("1"), grams("0.01") + 1));
    expect(okRes).toHaveSuccessfulDeploy({ to: ok.address });
}
