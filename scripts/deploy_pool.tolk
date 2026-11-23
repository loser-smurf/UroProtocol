// Deploys the testnet pool (step 9.7). TESTNET ONLY: the verifier uses the INSECURE fixed-seed
// setup, so anyone who has run the test generator can forge proofs. Never send real value.
//
//   acton script scripts/deploy_pool.tolk                 # emulation, nothing is sent
//   acton script scripts/deploy_pool.tolk --net testnet   # real deploy from wallet "deployer-v5"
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

fun main() {
    val pool = testnetPool();
    println("pool address: {}", pool.address);

    if (requireTestnet() && scripts.isContractDeployed(pool.address)) {
        println("already deployed; nothing sent");
        printState(pool);
        return;
    }

    val deployer = scripts.wallet(DEPLOYER);
    println("deployer: {}", deployer.address);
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
    printState(pool);
}

fun printState(pool: Pool) {
    expect(pool.getDenomination()).toEqual(DENOMINATION);
    expect(pool.getDepositFee()).toEqual(DEPOSIT_FEE);
    println("denomination {}, deposit fee {}", pool.getDenomination(), pool.getDepositFee());
    println("deposits {}, root {}", pool.getNextIndex(), pool.getRoot());
    println("withdraw minimum now: {} nanoton", pool.getWithdrawMinValue());
}
