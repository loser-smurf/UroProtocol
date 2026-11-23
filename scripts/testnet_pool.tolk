// The testnet pool's parameters and the network check, shared by the scripts (spec §22).
// TESTNET ONLY: the pool's verifier uses the INSECURE fixed-seed setup.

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

/// The canonical testnet pool v2 (`kQCd6Nadh4nfnspAwGFLHvCKVWq1wFe__Oo_aNh52LWeO4i_`, spec §26).
fun testnetPool(): Pool {
    return Pool.fromStorage({
        denomination: DENOMINATION,
        depositFee: DEPOSIT_FEE,
        depth: 20,
        historySize: 30,
        levelsPerStep: 4,
        tree: null,
    });
}

/// With `--net`: fails unless the network's own config 19 is -3 (the script VM's local config
/// says -239). In emulation: sets the local config to testnet. Returns whether broadcasting.
fun requireTestnet(): bool {
    if (net.isBroadcasting()) {
        val param = scripts.fetchConfig().get(19);
        expect(param.isFound).toBeTrue();
        val id = param.loadValue().beginParse().loadInt(32);
        expect(id).toEqual(TESTNET_GLOBAL_ID);
        println("network global id: {} (testnet)", id);
        return true;
    }
    println("emulation mode: nothing is sent (add --net testnet to broadcast)");
    var config = testing.getConfig();
    config.set(19, beginCell().storeInt(TESTNET_GLOBAL_ID, 32).endCell());
    expect(testing.setConfig(config)).toBeTrue();
    return false;
}
