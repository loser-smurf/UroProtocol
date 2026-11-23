// Read-only: compares the network's price parameters with the emulator's config that every gas
// and storage measurement in docs/spec.md was taken with (open questions 26, 33, 38, 48).
// Sends nothing. Run with `--net testnet`.
//
//   18  storage prices            20/21  gas prices (masterchain/basechain), including
//   24/25  forward prices                freeze_due_limit and delete_due_limit
//   19  global id

import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/scripts"
import "@acton/emulation/testing"
import "@acton/testing/expect"

fun compare(id: int, network: cell, local: cell): bool {
    val same = network.hash() == local.hash();
    if (same) {
        println("config {}: same as the emulator", id);
    } else {
        println("config {}: DIFFERS from the emulator", id);
    }
    return same;
}

fun main() {
    expect(net.isBroadcasting()).toBeTrue(); // only meaningful against the network
    val network = scripts.fetchConfig();
    val local = testing.getConfig();
    val id = network.get(19).loadValue().beginParse().loadInt(32);
    println("network global id: {}", id);
    var differs = 0;
    val ids = [18, 20, 21, 24, 25];
    var i = 0;
    while (i < 5) {
        val p = ids.get(i);
        val n = network.get(p);
        val l = local.get(p);
        expect(n.isFound).toBeTrue();
        expect(l.isFound).toBeTrue();
        if (!compare(p, n.loadValue(), l.loadValue())) {
            differs += 1;
        }
        i += 1;
    }
    println("{} of 5 price parameters differ", differs);
}
