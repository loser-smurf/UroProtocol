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

/// Denominations of the canonical pools (spec §30): 1, 10, 50, 100 and 1000 TON. The rest of the
/// parameters as in spec §10 (depth 20 matches the INSECURE verification key).
fun isPoolDenomination(denomination: int): bool {
    return denomination == 1000000000 || denomination == 10000000000 ||
        denomination == 50000000000 ||
        denomination == 100000000000 ||
        denomination == 1000000000000;
}

/// The canonical testnet pool v2.1 of `denomination` (fails for any other amount).
fun testnetPool(denomination: int): Pool {
    expect(isPoolDenomination(denomination)).toBeTrue();
    return Pool.fromStorage({
        denomination,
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
