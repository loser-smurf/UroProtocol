// Nullifier address (step 7.2): `nullifierAddressFor` in contracts/pool.tolk against the Rust
// client (crates/common/src/ton_cell.rs) on the shared vectors, against Acton's own address
// calculation, and against where a deployed nullifier actually lands. Also checks that the
// committed nullifier code (used by the client) is the code the pool embeds.
// Nullifier hashes are FAKE test values.

import "@acton/build"
import "@acton/fs"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/nullifier_types"
import "@contracts/pool"
import "@gen/Nullifier.code"
import "@wrappers/Nullifier.gen"
import "@tests/lib/snake"

const VECTORS_BIN = "crates/common/vectors/nullifier_address.bin"

fun loadWorkchain(mutate s: slice): int {
    val wc = loadSnakeUint(mutate s, 8);
    return wc >= 128 ? wc - 256 : wc;
}

fun loadAddress(mutate s: slice): address {
    val wc = loadWorkchain(mutate s);
    return address.fromWorkchainAndHash(wc, loadSnakeUint(mutate s, 256));
}

struct Header {
    codeHash: int
    count: int
}

fun openVectors(): (slice, Header) {
    var s = fs.readBytes(VECTORS_BIN)!;
    expect(loadSnakeUint(mutate s, 8)).toEqual(1); // format version
    val codeHash = loadSnakeUint(mutate s, 256);
    val count = loadSnakeUint(mutate s, 8);
    return (s, { codeHash, count });
}

get fun `test client code is the code the pool embeds`() {
    val (_, header) = openVectors();
    // Rust parsed crates/common/vectors/nullifier_code.boc and hashed it independently.
    // If this fails, the nullifier contract changed: run `npm run gen:nullifier-code`.
    expect(build("Nullifier").hash()).toEqual(header.codeHash);
    expect(nullifierCompiledCode().hash()).toEqual(header.codeHash);
}

get fun `test pool address function matches the Rust client on every vector`() {
    val (vectors, header) = openVectors();
    var s = vectors;
    expect(header.count).toEqual(16);
    repeat (header.count) {
        val pool = loadAddress(mutate s);
        val nullifierHash = loadSnakeUint(mutate s, 256);
        val expected = loadAddress(mutate s);
        val actual = nullifierAddressFor(pool, nullifierHash);
        expect(actual == expected).toBeTrue();
        expect(actual.getWorkchain()).toEqual(pool.getWorkchain());
        // Acton's own address calculation for the same StateInit agrees too.
        val wrapper = Nullifier.fromStorage(
            {
                pool,
                nullifierHash,
                spent: false,
            },
            null,
            pool.getWorkchain(),
        );
        expect(wrapper.address == expected).toBeTrue();
    }
    expect(snakeIsEmpty(s)).toBeTrue();
}

get fun `test a nullifier deployed from the pool lands at the computed address`() {
    // A treasury plays the pool; it deploys with the canonical StateInit built by the wrapper.
    val pool = testing.treasury("pool").address;
    val nullifierHash = 0x0123456789abcdef; // FAKE
    val computed = nullifierAddressFor(pool, nullifierHash);
    val n = Nullifier.fromStorage({ pool, nullifierHash, spent: false });
    val markMessage = createMessage({
        bounce: true,
        value: grams("0.05"),
        dest: { workchain: BASECHAIN, stateInit: n.stateInit! },
        body: MarkSpent {
            nullifierHash,
            payout: NullifierPayout {
                recipient: pool,
                relayer: pool,
                fee: 0,
                origin: pool,
            }.toCell(),
        },
    });
    val res = net.send(pool, markMessage);
    expect(res).toHaveSuccessfulTx<MarkSpent>({ from: pool, to: computed, deploy: true });
    expect(Nullifier.fromAddress(computed).isSpent()).toBeTrue();
}

get fun `test address changes with pool, hash and workchain`() {
    val pool = address.fromWorkchainAndHash(0, 0x1111);
    val base = nullifierAddressFor(pool, 1);
    expect(nullifierAddressFor(pool, 2) == base).toBeFalse();
    expect(nullifierAddressFor(address.fromWorkchainAndHash(0, 0x1112), 1) == base).toBeFalse();
    val mc = nullifierAddressFor(address.fromWorkchainAndHash(-1, 0x1111), 1);
    expect(mc.getWorkchain()).toEqual(-1);
    expect(mc == base).toBeFalse();
}
