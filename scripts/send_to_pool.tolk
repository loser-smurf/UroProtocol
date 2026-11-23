// Sends a message body made by the `tonpool` CLI to the testnet pool from the Acton wallet
// "deployer-v5" (step 9.7). TESTNET ONLY. The CLI prints a ton://transfer link for wallet
// apps; this is the same message for a wallet kept by Acton.
//
//   acton script scripts/send_to_pool.tolk <amount nanoton> <body BOC hex>
//   acton script scripts/send_to_pool.tolk --net testnet <amount nanoton> <body BOC hex>
//
// Only to the canonical testnet pool, only on testnet, at most 1.5 TON per message. Sending
// deposit and withdraw from the same wallet links them: fine for a test, never for privacy.

import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/scripts"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@wrappers/Pool.gen"
import "testnet_pool"

const MAX_AMOUNT = 1500000000 // 1.5 TON
/// Left for the wallet's own fees.
const WALLET_FEE_RESERVE = 50000000 // 0.05 TON

fun main(amount: coins, body: cell) {
    val pool = testnetPool();
    val broadcasting = requireTestnet();
    expect(amount > 0 && amount <= MAX_AMOUNT).toBeTrue();
    if (broadcasting) {
        expect(scripts.isContractDeployed(pool.address)).toBeTrue();
    } else {
        // Emulation: a fresh local pool, so only the shape of the call is checked.
        pool.deploy(scripts.wallet(DEPLOYER).address, { value: grams("0.2"), bounce: true });
        pool.sendInit(scripts.wallet(DEPLOYER).address, { value: grams("0.05"), bounce: true });
    }
    val sender = scripts.wallet(DEPLOYER);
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
    val trace = res.waitForTrace(false, 60, 3000);
    expect(trace != null).toBeTrue();
    println("trace: {} transactions", trace!.size());
    println("deposits {}, withdraw minimum {}", pool.getNextIndex(), pool.getWithdrawMinValue());
}
