// Sends a message body made by the `tonpool` CLI to the testnet pool from the Acton wallet
// "relayer-testnet-v2" (step 9.7; the relayer's wallet, never the exposed deployer-v5). TESTNET ONLY. The CLI prints a ton://transfer link for wallet
// apps; this is the same message for a wallet kept by Acton.
//
//   acton script scripts/send_to_pool.tolk <denomination> <amount nanoton> <body BOC hex>
//   acton script scripts/send_to_pool.tolk --net testnet <denomination> <amount> <body BOC hex>
//
// Only to a canonical testnet pool (spec §30), only on testnet, at most the denomination plus
// 0.5 TON per message. Sending
// deposit and withdraw from the same wallet links them: fine for a test, never for privacy.

import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/scripts"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@wrappers/Pool.gen"
import "testnet_pool"

/// Most a message may carry above the denomination (the CLI's bound on the deposit gas).
const MAX_ABOVE_DENOMINATION = 500000000 // 0.5 TON
/// Printed after the message was handed to the network (see `main`).
const SENT_MARKER = "message accepted by the network"
/// Left for the wallet's own fees.
const WALLET_FEE_RESERVE = 50000000 // 0.05 TON

fun main(denomination: coins, amount: coins, body: cell) {
    val pool = testnetPool(denomination);
    val broadcasting = requireTestnet();
    expect(amount > 0 && amount <= denomination + MAX_ABOVE_DENOMINATION).toBeTrue();
    if (broadcasting) {
        expect(scripts.isContractDeployed(pool.address)).toBeTrue();
    } else {
        // Emulation: a fresh local pool, so only the shape of the call is checked.
        pool.deploy(scripts.wallet(RELAYER).address, { value: grams("0.2"), bounce: true });
        pool.sendInit(scripts.wallet(RELAYER).address, { value: grams("0.05"), bounce: true });
    }
    val sender = scripts.wallet(RELAYER);
    requireFreshWallet(sender.address);
    // A wallet without enough balance accepts the external message and sends nothing, which
    // looks like a sent message to the caller (seen 2026-11-23). Refuse instead.
    val balance = scripts.fetchAccountBalance(sender.address);
    println("wallet balance {} nanoton", balance);
    expect(balance >= amount + WALLET_FEE_RESERVE).toBeTrue();
    println("sending {} nanoton from {} to {}", amount, sender.address, pool.address);
    val res = net.send(
        sender.address,
        createMessage({ bounce: true, value: amount, dest: pool.address, body }),
    );
    // Printed only once the network took the message: callers (the relayer, the E2E test)
    // treat this line, not "sending", as proof that it left the wallet.
    println("{}", SENT_MARKER);
    val trace = res.waitForTrace(false, 60, 3000);
    expect(trace != null).toBeTrue();
    println("trace: {} transactions", trace!.size());
    println("deposits {}, withdraw minimum {}", pool.getNextIndex(), pool.getWithdrawMinValue());
}
