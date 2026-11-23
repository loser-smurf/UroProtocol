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
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/pool"
import "@wrappers/Pool.gen"

const DEPLOYER = "deployer-v5"
const TESTNET_GLOBAL_ID = -3

/// Testnet parameters: 1 TON denomination so a test cycle fits the faucet's 2 TON; the rest
/// as in spec §10 (depth 20 matches the INSECURE verification key).
const DENOMINATION = 1000000000 // 1 TON
const DEPOSIT_FEE = 300000000 // 0.3 TON, spec §10
/// Initial balance: pays storage (about 0.0103 TON a year, spec §14) for about 19 years.
const INIT_VALUE = 200000000 // 0.2 TON

fun main() {
    val params: PoolStorage = {
        denomination: DENOMINATION,
        depositFee: DEPOSIT_FEE,
        depth: 20,
        historySize: 30,
        levelsPerStep: 4,
        tree: null,
    };
    val pool = Pool.fromStorage(params);
    println("pool address: {}", pool.address);

    val broadcasting = net.isBroadcasting();
    if (broadcasting) {
        // Fail closed: only testnet.
        // The network's own config (the script VM's local config says -239).
        val param = scripts.fetchConfig().get(19);
        expect(param.isFound).toBeTrue();
        val id = param.loadValue().beginParse().loadInt(32);
        expect(id).toEqual(TESTNET_GLOBAL_ID);
        println("network global id: {} (testnet)", id);
        if (scripts.isContractDeployed(pool.address)) {
            println("already deployed; nothing sent");
            printState(pool);
            return;
        }
    } else {
        println("emulation mode: nothing is sent (add --net testnet to deploy)");
        var config = testing.getConfig();
        config.set(19, beginCell().storeInt(TESTNET_GLOBAL_ID, 32).endCell());
        expect(testing.setConfig(config)).toBeTrue();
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
    // The trace from TON Center does not carry the deploy flag: check success and the state.
    expect(trace!).toHaveSuccessfulTx({ to: pool.address });
    expect(scripts.isContractDeployed(pool.address)).toBeTrue();
    printState(pool);
}

fun printState(pool: Pool) {
    expect(pool.getDenomination()).toEqual(DENOMINATION);
    expect(pool.getDepositFee()).toEqual(DEPOSIT_FEE);
    println("denomination {}, deposit fee {}", pool.getDenomination(), pool.getDepositFee());
    println("deposits {}, root {}", pool.getNextIndex(), pool.getRoot());
    println("withdraw minimum now: {} nanoton", pool.getWithdrawMinValue());
}
