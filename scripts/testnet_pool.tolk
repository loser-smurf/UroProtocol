// The testnet pool's parameters, the network check and the wallets, shared by the scripts
// (spec §22, §1b). TESTNET ONLY. The pool's verifier comes from the active key set (keys/ACTIVE):
// the owner's solo setup for testnet v2, never an MPC ceremony.

import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/scripts"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/pool"
import "@wrappers/Pool.gen"

/// Deploys the testnet v2 pools (an Acton wallet the owner imports under this name).
const DEPLOYER = "deployer-testnet-v2"
/// Deploys the mainnet pools: with --tonconnect, the owner's wallet connected through TON Connect.
const MAINNET_DEPLOYER = "deployer-mainnet-v1"
/// Sends the relayer's withdrawals (`send_to_pool.tolk`, used by `tonpool-relayer`).
const RELAYER = "relayer-testnet-v2"
/// `deployer-v5`, the wallet of the INSECURE v2.1 pools: its mnemonic is exposed, so it must
/// never deploy, relay or hold anything again (spec §1b).
const EXPOSED_WALLET = address("kQAn6hashDlFNWD3rgnSx0WS8VSwgbmyVhyvObze2F1Nqh9z")

/// Fails for the exposed wallet.
fun requireFreshWallet(wallet: address) {
    expect(wallet != EXPOSED_WALLET).toBeTrue();
}

const TESTNET_GLOBAL_ID = -3
const MAINNET_GLOBAL_ID = -239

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

/// Hash of the pool code each network's pools must run (spec §1b, §1c). The deploy scripts check
/// the StateInit they are about to send against it, so a pool built with the other network's
/// verifier (or a stale build) is never sent, whatever the shell script checked before.
const TESTNET_POOL_CODE_HASH = 0xfc54bf5aaa8279298267b6256da7013116acc03435588b8fb6917e9c7fcf1ca7
const MAINNET_POOL_CODE_HASH = 0xab773ab6760aab04978ec8b99c2545727dff54e2035216bb3af874411f60050e

/// Fails unless `pool`'s StateInit carries the code with hash `codeHash`.
fun requirePoolCode(pool: Pool, codeHash: int) {
    expect(pool.stateInit!.code.hash()).toEqual(codeHash);
}

/// With `--net`: fails unless the network's own config 19 is -3. In emulation: sets the local
/// config to testnet. Returns whether broadcasting.
fun requireTestnet(): bool {
    return requireNetwork(TESTNET_GLOBAL_ID);
}

/// With `--net`: fails unless the network's own config 19 (fetched from the network) is
/// `globalId`. In emulation: sets the local config to it. Returns whether broadcasting.
fun requireNetwork(globalId: int): bool {
    if (net.isBroadcasting()) {
        val param = scripts.fetchConfig().get(19);
        expect(param.isFound).toBeTrue();
        val id = param.loadValue().beginParse().loadInt(32);
        expect(id).toEqual(globalId);
        println("network global id: {}", id);
        return true;
    }
    println("emulation mode: nothing is sent (add --net to broadcast)");
    var config = testing.getConfig();
    config.set(19, beginCell().storeInt(globalId, 32).endCell());
    expect(testing.setConfig(config)).toBeTrue();
    return false;
}
