// Deposit fee refund in a trace (spec §26, threat model RF1-RF8).

import "@acton/emulation/network"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@acton/types/message"

/// The pool's messages to `to` in this trace: (count, total value, all non-bounceable).
fun messagesFromTo(res: SendResultList, from: address, to: address): (int, int, bool) {
    var count = 0;
    var total = 0;
    var nonBounceable = true;
    var i = 0;
    while (i < res.size()) {
        val r = res.at(i);
        var j = 0;
        while (j < r.outMessages.size()) {
            val raw = r.outMessages.atCell(j);
            // Internal messages start with bit 0; external-out logs (0b11) are skipped.
            if (raw.beginParse().preloadUint(1) == 0) {
                val m = (raw as Cell<TlbMessageRelaxedGeneric>).load();
                if (m.info.dest == to && (m.info.src as address) == from) {
                    count += 1;
                    total += m.info.value.grams;
                    if (m.info.bounce) {
                        nonBounceable = false;
                    }
                }
            }
            j += 1;
        }
        i += 1;
    }
    return (count, total, nonBounceable);
}

/// Exactly one non-bounceable refund from `pool` to `to`, with a positive value; returns it.
fun expectOneRefund(res: SendResultList, pool: address, to: address): int {
    val (count, total, nonBounceable) = messagesFromTo(res, pool, to);
    expect(count).toEqual(1);
    expect(nonBounceable).toBeTrue();
    expect(total > 0).toBeTrue();
    return total;
}
