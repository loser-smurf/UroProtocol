// Duplicate commitment (step 6.8, spec §11): the pool does NOT check commitments for
// uniqueness; the client guarantees it (CSPRNG secrets). This test documents the behaviour:
// a second deposit with the same commitment is accepted as a new leaf. Both leaves share one
// nullifier, so only ONE withdrawal is possible; the second denomination stays locked.
// TODO(step 7): extend with a withdrawal test: the first withdrawal of this note succeeds,
// the second fails on the spent nullifier, whichever leaf the proof uses.
// Commitments are FAKE test values.

import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@contracts/merkle_tree"
import "@contracts/pool"
import "@wrappers/Pool.gen"
import "@tests/lib/refund"

const DENOMINATION = 10000000000 // 10 TON
const DEPOSIT_FEE = 300000000 // 0.3 TON, spec §10 (depth 20)
const DEPTH = 4
const HISTORY = 5

fun deployPool(): Pool {
    val pool = Pool.fromStorage({
        denomination: DENOMINATION,
        depositFee: DEPOSIT_FEE,
        depth: DEPTH,
        historySize: HISTORY,
        levelsPerStep: DEPTH,
        tree: null,
    });
    val deployMessage = createMessage({
        bounce: true,
        value: grams("1"),
        dest: { workchain: BASECHAIN, stateInit: pool.stateInit! },
        body: Init {},
    });
    expect(net.send(testing.treasury("deployer").address, deployMessage)).toHaveSuccessfulDeploy({
        to: pool.address,
    });
    return pool;
}

/// Leaf index carried by the single deposit log of a trace (body: commitment | leafIndex).
fun loggedLeaf(res: SendResultList): (int, int) {
    var found = 0;
    var commitment = -1;
    var leafIndex = -1;
    var i = 0;
    while (i < res.size()) {
        val ext = res.at(i).externals;
        var k = 0;
        while (k < ext.size()) {
            var s = ext.get(k).beginParse();
            s.skipBits(2);                         // ext_out_msg_info$11
            s.loadAddress();                       // src
            s.skipBits(2 + 9 + 256 + 64 + 32 + 1); // dest, lt, at, no StateInit
            var body = s.loadUint(1) == 1 ? s.loadRef().beginParse() : s;
            commitment = body.loadUint(256);
            leafIndex = body.loadUint(64);
            found += 1;
            k += 1;
        }
        i += 1;
    }
    expect(found).toEqual(1);
    return (commitment, leafIndex);
}

get fun `test second deposit with the same commitment is accepted as a new leaf`() {
    val pool = deployPool();
    val commitment = 0x1234567890;     // FAKE
    val alice = testing.treasury("alice");
    val bob = testing.treasury("bob"); // e.g. someone who copied the commitment

    val res1 = pool.sendDeposit(
        alice.address,
        commitment,
        { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
    );
    expect(res1).toHaveSuccessfulTx<Deposit>({ from: alice.address, to: pool.address });
    val balanceAfterFirst = testing.getAccountBalance(pool.address);
    val rootAfterFirst = pool.getRoot();

    val res2 = pool.sendDeposit(
        bob.address,
        commitment,
        { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
    );
    // Accepted: no uniqueness check on chain (spec §11).
    expect(res2).toHaveSuccessfulTx<Deposit>({ from: bob.address, to: pool.address });
    // Not bounced: only the unspent fee comes back, as for any deposit (spec §26).
    expect(res2).toNotHaveTx({ from: pool.address, to: bob.address, bounced: true });
    expectOneRefund(res2, pool.address, bob.address);
    expect(pool.getNextIndex()).toEqual(2);

    // Two distinct leaves with the same value; each deposit logged its own index.
    val (c1, i1) = loggedLeaf(res1);
    val (c2, i2) = loggedLeaf(res2);
    expect(c1).toEqual(commitment);
    expect(c2).toEqual(commitment);
    expect(i1).toEqual(0);
    expect(i2).toEqual(1);

    // The root is the tree with the commitment at leaves 0 and 1 (tree module in the test VM;
    // the hash itself is checked against Rust in pool_deposit.test.tolk).
    var tree = MerkleTree.create(DEPTH, HISTORY);
    tree.insert(commitment, DEPTH, HISTORY);
    tree.insert(commitment, DEPTH, HISTORY);
    expect(pool.getRoot()).toEqual(tree.root(HISTORY));
    expect(pool.getRoot() == rootAfterFirst).toBeFalse();
    expect(pool.isKnownRoot(rootAfterFirst)).toBeTrue();

    // The pool holds both denominations. Only one can ever be withdrawn (one nullifier):
    // checked in step 7.
    expect(testing.getAccountBalance(pool.address) - balanceAfterFirst >= DENOMINATION).toBeTrue();
}

get fun `test duplicate does not disturb other deposits`() {
    val pool = deployPool();
    val sender = testing.treasury("sender");
    val dup = 777; // FAKE
    val commitments: array<int> = [dup, 888, dup, 999];
    var tree = MerkleTree.create(DEPTH, HISTORY);
    var i = 0;
    while (i < commitments.size()) {
        val c = commitments.get(i);
        val res = pool.sendDeposit(
            sender.address,
            c,
            { value: DENOMINATION + DEPOSIT_FEE, bounce: true },
        );
        expect(res).toHaveSuccessfulTx<Deposit>({ from: sender.address, to: pool.address });
        val (logged, idx) = loggedLeaf(res);
        expect(logged).toEqual(c);
        expect(idx).toEqual(i);
        tree.insert(c, DEPTH, HISTORY);
        expect(pool.getRoot()).toEqual(tree.root(HISTORY));
        i += 1;
    }
    expect(pool.getNextIndex()).toEqual(4);
}
