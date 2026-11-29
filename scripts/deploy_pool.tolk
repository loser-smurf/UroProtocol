// Deploys one testnet pool (steps 9.7, spec §30, §1b). TESTNET ONLY: the verifier comes from the
// owner's solo setup (keys/testnet-v2), not an MPC ceremony. Use scripts/deploy_testnet_v2.sh, which
// checks the key set and the pool code first.
//
//   acton script scripts/deploy_pool.tolk <denomination>                # emulation, nothing sent
//   acton script scripts/deploy_pool.tolk --net testnet <denomination>  # deploy from "deployer-testnet-v2"
//
// <denomination> in nanoton: 1000000000, 10000000000, 50000000000, 100000000000 or 1000000000000.
//
// The pool's address is fixed by its code and parameters (no admin, no owner): deploying twice
// is impossible, and anyone can recompute the address. Checks before sending: the network is
// testnet (global id -3) and the pool is not deployed yet. After: the getters return exactly
// the parameters below and the tree is empty.

import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/scripts"
import "@acton/testing/expect"
import "@contracts/pool"
import "@wrappers/Pool.gen"
import "testnet_pool"

/// Initial balance: pays storage (about 0.0103 TON a year, spec §14) for about 19 years.
const INIT_VALUE = 200000000 // 0.2 TON

fun main(denomination: coins) {
    val pool = testnetPool(denomination);
    requirePoolCode(pool, TESTNET_POOL_CODE_HASH);
    println("pool address: {}", pool.address);

    if (requireTestnet() && scripts.isContractDeployed(pool.address)) {
        println("already deployed; nothing sent");
        printState(pool, denomination);
        return;
    }

    val deployer = scripts.wallet(DEPLOYER);
    println("deployer: {}", deployer.address);
    requireFreshWallet(deployer.address);
    val res = net.send(
        deployer.address,
        createMessage({
            bounce: true,
            value: INIT_VALUE,
            dest: { workchain: BASECHAIN, stateInit: pool.stateInit! },
            body: Init {},
        }),
    );
    val trace = res.waitForTrace(false, 40, 3000);
    expect(trace != null).toBeTrue();
    // The trace from TON Center carries neither the deploy flag nor, reliably, the success
    // flags (seen on 2026-11-23): check the result on chain instead. A failed Init leaves the
    // account without a tree, so the getters below would fail (spec §9).
    expect(scripts.isContractDeployed(pool.address)).toBeTrue();
    expect(pool.getNextIndex()).toEqual(0);
    printState(pool, denomination);
}

fun printState(pool: Pool, denomination: int) {
    expect(pool.getDenomination()).toEqual(denomination);
    expect(pool.getDepositValue() > denomination).toBeTrue();
    println(
        "denomination {}, deposit value now {}",
        pool.getDenomination(),
        pool.getDepositValue(),
    );
    println("deposits {}, root {}", pool.getNextIndex(), pool.getRoot());
    println("withdraw minimum now: {} nanoton", pool.getWithdrawMinValue());
}
