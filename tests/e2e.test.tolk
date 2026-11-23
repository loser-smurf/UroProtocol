// End to end (step 8): the same N FAKE deposits as the Rust utility `e2e-export`
// (circuits/withdraw/artifacts/e2e.{json,bin}, `npm run gen:withdraw`), the on-chain root equal
// to the Rust root, then withdrawals with the Rust proofs for deposit k: the money reaches the
// recipient, and every end-to-end attack fails. INSECURE setup, FAKE notes.

import "@acton/boc"
import "@acton/build"
import "@acton/fs"
import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@contracts/pool"
import "@wrappers/Nullifier.gen"
import "@wrappers/Pool.gen"
import "@tests/lib/snake"
import "@tests/lib/withdraw_fixture"

const E2E_BIN = "circuits/withdraw/artifacts/e2e.bin"
const OTHER_DENOMINATION = 20000000000 // 20 TON, kind 1
const HISTORY_SIZE = 30 // poolParams()
const SPENT_OK_OP = 0x55524f53
const ALREADY_SPENT_OP = 0x55524f41

const E2E_VALID = 0
const E2E_OTHER_POOL = 1
const E2E_FEE_ABOVE_DENOMINATION = 2
const E2E_OTHER_NETWORK = 3

struct E2e {
    codeHash: int
    pool: address
    otherPool: address
    k: int
    commitments: array<int>
    root: int
    /// Proofs for deposit k, by kind (index == kind).
    proofs: array<ProofCase>
    /// Bodies built by the Rust client (`common::messages`): Deposit of deposit k, Withdraw
    /// with proof kind 0.
    clientDeposit: cell
    clientWithdraw: cell
}

/// Reads a u16-length-prefixed BOC from the snake and decodes it. `boc.decode` takes the
/// bytes as a snake (127 bytes per cell, continued in the first ref).
fun loadBoc(mutate s: slice): cell {
    val len = loadSnakeUint(mutate s, 16);
    var chunks: array<slice> = [];
    var left = len;
    while (left > 0) {
        val take = min(left, 127);
        chunks.push(loadSnakeBits(mutate s, take * 8));
        left -= take;
    }
    var i = chunks.size() - 1;
    var tail = beginCell().storeSlice(chunks.get(i)).endCell();
    while (i > 0) {
        i -= 1;
        tail = beginCell().storeSlice(chunks.get(i)).storeRef(tail).endCell();
    }
    return boc.decode(tail.beginParse())!;
}

fun loadE2e(): E2e {
    var s = fs.readBytes(E2E_BIN)!;
    expect(loadSnakeUint(mutate s, 8)).toEqual(1);
    val codeHash = loadSnakeUint(mutate s, 256);
    val pool = loadAddr(mutate s);
    val otherPool = loadAddr(mutate s);
    val n = loadSnakeUint(mutate s, 8);
    val k = loadSnakeUint(mutate s, 8);
    var commitments: array<int> = [];
    repeat (n) {
        commitments.push(loadSnakeUint(mutate s, 256));
    }
    val root = loadSnakeUint(mutate s, 256);
    val count = loadSnakeUint(mutate s, 8);
    var proofs: array<ProofCase> = [];
    var i = 0;
    while (i < count) {
        val kind = loadSnakeUint(mutate s, 8);
        expect(kind).toEqual(i);
        val piA = loadSnakeBits(mutate s, 48 * 8);
        val piB = loadSnakeBits(mutate s, 96 * 8);
        val piC = loadSnakeBits(mutate s, 48 * 8);
        val nullifierHash = loadSnakeUint(mutate s, 256);
        val recipient = loadAddr(mutate s);
        val relayer = loadAddr(mutate s);
        val fee = loadSnakeUint(mutate s, 128);
        proofs.push({ kind, piA, piB, piC, root, nullifierHash, recipient, relayer, fee });
        i += 1;
    }
    val clientDeposit = loadBoc(mutate s);
    val clientWithdraw = loadBoc(mutate s);
    expect(snakeIsEmpty(s)).toBeTrue();
    return {
        codeHash,
        pool,
        otherPool,
        k,
        commitments,
        root,
        proofs,
        clientDeposit,
        clientWithdraw,
    };
}

fun depositAll(pool: Pool, denomination: int, commitments: array<int>) {
    val depositor = testing.treasury("depositor").address;
    var i = 0;
    while (i < commitments.size()) {
        val res = pool.sendDeposit(
            depositor,
            commitments.get(i),
            { value: denomination + DEPOSIT_FEE, bounce: true },
        );
        expect(res).toHaveSuccessfulTx({ to: pool.address });
        i += 1;
    }
}

/// Deploys the pool with `denomination` and makes the N deposits of the vectors.
fun e2ePool(denomination: int): (Pool, E2e) {
    useTestnet();
    val v = loadE2e();
    val pool = deployPool(poolParams(denomination));
    depositAll(pool, denomination, v.commitments);
    expect(pool.getNextIndex()).toEqual(v.commitments.size());
    return (pool, v);
}

/// `count` more deposits with commitments that are not in the vectors.
fun depositMore(pool: Pool, count: int) {
    var more: array<int> = [];
    var i = 0;
    while (i < count) {
        more.push(0xe2e000 + i);
        i += 1;
    }
    depositAll(pool, DENOMINATION, more);
}

fun withdrawFrom(pool: Pool, sender: address, c: ProofCase, value: int): SendResultList {
    return net.send(
        sender,
        createMessage({
            bounce: true,
            value,
            dest: pool.address,
            body: body(c),
        }),
    );
}

fun balanceOf(a: address): int {
    return testing.getAccountBalance(a);
}

/// Rejected with `exitCode`: nothing written, nothing sent but the bounce, nullifier untouched.
fun expectRejected(pool: Pool, c: ProofCase, exitCode: int) {
    val sender = testing.treasury("relayer-wallet").address;
    val before = dataHash(pool.address);
    val balance = balanceOf(pool.address);
    val res = withdrawFrom(pool, sender, c, WITHDRAW_VALUE);
    expect(res).toHaveFailedTx({ to: pool.address, exitCode });
    expect(res).toHaveTx({ from: pool.address, to: sender, bounced: true });
    expect(res.size()).toEqual(2);
    expect(dataHash(pool.address)).toEqual(before);
    expect(balanceOf(pool.address) >= balance).toBeTrue();
    expect(
        testing.getAccountState(nullifierAddressFor(pool.address, c.nullifierHash)) == null,
    ).toBeTrue();
}

// ------------------------------------------------------------------ 8.1 vectors are current

get fun `test e2e vectors are bound to the current pool code`() {
    val v = loadE2e();
    // If this fails, the pool code changed: run `npm run gen:withdraw`.
    expect(build("Pool").hash()).toEqual(v.codeHash);
    expect(Pool.fromStorage(poolParams(DENOMINATION)).address == v.pool).toBeTrue();
    expect(Pool.fromStorage(poolParams(OTHER_DENOMINATION)).address == v.otherPool).toBeTrue();
    expect(v.k < v.commitments.size()).toBeTrue();
    expect(v.proofs.size()).toEqual(4);
}

// ------------------------------------------------------------------ 8.2 the whole cycle

get fun `test deposits, Rust proof, withdraw: the money reaches the recipient`() {
    val (pool, v) = e2ePool(DENOMINATION);
    // The pool built the same tree as Rust.
    expect(pool.getRoot()).toEqual(v.root);
    val c = v.proofs.get(E2E_VALID);
    expect(testing.getAccountState(c.recipient) == null).toBeTrue(); // fresh recipient
    val relayerWallet = testing.treasury("relayer-wallet").address;
    val nullifier = nullifierAddressFor(pool.address, c.nullifierHash);
    val poolBefore = balanceOf(pool.address);

    // A relayer attaches exactly the minimum the pool asks for.
    val res = withdrawFrom(pool, relayerWallet, c, pool.getWithdrawMinValue());
    expect(res).toHaveSuccessfulTx({ from: relayerWallet, to: pool.address });
    expect(res).toHaveSuccessfulTx({ to: nullifier, deploy: true });
    expect(res).toHaveSuccessfulTx({ from: nullifier, to: pool.address, opcode: SPENT_OK_OP });
    expect(res).toHaveTx({
        from: pool.address,
        to: c.recipient,
        value: DENOMINATION - c.fee,
        bounce: false,
    });
    expect(res).toHaveTx({ from: pool.address, to: c.relayer, value: c.fee, bounce: false });
    expect(balanceOf(c.recipient)).toEqual(DENOMINATION - c.fee);
    expect(balanceOf(c.relayer)).toEqual(c.fee);
    expect(Nullifier.fromAddress(nullifier).isSpent()).toBeTrue();
    expect(balanceOf(pool.address)).toEqual(poolBefore - DENOMINATION);
    // The other N - 1 deposits stay in the pool.
    expect(balanceOf(pool.address) >= (v.commitments.size() - 1) * DENOMINATION).toBeTrue();
    println(
        "e2e: {} deposits, withdrew deposit {} in {} transactions",
        v.commitments.size(),
        v.k,
        res.size(),
    );
}

get fun `test the Rust client's message bodies are the contract's encoding`() {
    val v = loadE2e();
    // Deposit: bit for bit the contract's struct.
    expect(v.clientDeposit.hash()).toEqual(
        Deposit { commitment: v.commitments.get(v.k) }.toCell().hash(),
    );
    // Withdraw: bit for bit the test fixture's body for the same proof and fields.
    expect(v.clientWithdraw.hash()).toEqual(body(v.proofs.get(E2E_VALID)).hash());
}

get fun `test the Rust client's withdraw body pays out as it is`() {
    val (pool, v) = e2ePool(DENOMINATION);
    val c = v.proofs.get(E2E_VALID);
    val res = pool.sendAny(
        testing.treasury("relayer-wallet").address,
        v.clientWithdraw,
        { value: pool.getWithdrawMinValue(), bounce: true },
    );
    expect(res).toHaveTx({ from: pool.address, to: c.recipient, value: DENOMINATION - c.fee });
}

// ------------------------------------------------------------------ 8.3 attacks end to end

get fun `test replaying the withdrawal pays nothing`() {
    val (pool, v) = e2ePool(DENOMINATION);
    val c = v.proofs.get(E2E_VALID);
    val relayerWallet = testing.treasury("relayer-wallet").address;
    withdrawFrom(pool, relayerWallet, c, WITHDRAW_VALUE);
    val recipientAfter = balanceOf(c.recipient);
    val poolBefore = balanceOf(pool.address);
    // The same message again, from the same and from another sender.
    val again = withdrawFrom(pool, relayerWallet, c, WITHDRAW_VALUE);
    expect(again).toHaveSuccessfulTx({ to: pool.address, opcode: ALREADY_SPENT_OP });
    expect(again).toNotHaveTx({ from: pool.address, to: c.recipient });
    val other = withdrawFrom(pool, testing.treasury("someone-else").address, c, WITHDRAW_VALUE);
    expect(other).toHaveSuccessfulTx({ to: pool.address, opcode: ALREADY_SPENT_OP });
    expect(other).toNotHaveTx({ from: pool.address, to: c.relayer });
    expect(balanceOf(c.recipient)).toEqual(recipientAfter);
    expect(balanceOf(pool.address)).toEqual(poolBefore);
}

get fun `test substituted recipient, relayer or fee is rejected`() {
    val (pool, v) = e2ePool(DENOMINATION);
    val good = v.proofs.get(E2E_VALID);
    val thief = testing.treasury("thief").address;
    var c = good;
    c.recipient = thief;
    expectRejected(pool, c, PoolErrors.WrongProof as int);
    c = good;
    c.relayer = thief;
    expectRejected(pool, c, PoolErrors.WrongProof as int);
    c = good;
    c.fee = good.fee + 1;
    expectRejected(pool, c, PoolErrors.WrongProof as int);
    c = good;
    c.fee = 0;
    expectRejected(pool, c, PoolErrors.WrongProof as int);
    // Another nullifier hash (would mark another note): the proof fails.
    c = good;
    c.nullifierHash = good.nullifierHash + 1;
    expectRejected(pool, c, PoolErrors.WrongProof as int);
    // The genuine proof still pays out afterwards.
    val res = withdrawFrom(pool, thief, good, WITHDRAW_VALUE);
    expect(res).toHaveTx({ from: pool.address, to: good.recipient, value: DENOMINATION -
            good.fee });
    expect(res).toNotHaveTx({ from: pool.address, to: thief, value: DENOMINATION - good.fee });
}

get fun `test another known root with this proof is rejected`() {
    // Deposit N - 1, remember that root, deposit the last one: both roots are in the history.
    // The proof is for the root after N; presenting it with the older root fails the proof.
    useTestnet();
    val v = loadE2e();
    val pool = deployPool(poolParams(DENOMINATION));
    var first: array<int> = [];
    var i = 0;
    while (i < v.commitments.size() - 1) {
        first.push(v.commitments.get(i));
        i += 1;
    }
    depositAll(pool, DENOMINATION, first);
    val olderRoot = pool.getRoot();
    depositAll(pool, DENOMINATION, [v.commitments.get(v.commitments.size() - 1)]);
    expect(pool.getRoot()).toEqual(v.root);
    expect(pool.isKnownRoot(olderRoot)).toBeTrue();
    var c = v.proofs.get(E2E_VALID);
    c.root = olderRoot;
    expectRejected(pool, c, PoolErrors.WrongProof as int);
    c.root = v.root + 1;
    expectRejected(pool, c, PoolErrors.UnknownRoot as int);
}

get fun `test fee above the denomination is rejected before the proof`() {
    val (pool, v) = e2ePool(DENOMINATION);
    val c = v.proofs.get(E2E_FEE_ABOVE_DENOMINATION);
    expect(c.fee).toEqual(DENOMINATION + 1); // a real proof, bound to this fee
    expectRejected(pool, c, PoolErrors.FeeTooHigh as int);
}

get fun `test proof for another pool fails here and pays out only there`() {
    val (pool, v) = e2ePool(DENOMINATION);
    val c = v.proofs.get(E2E_OTHER_POOL);
    // Same deposits, same root, same note: only the bound pool address differs.
    expectRejected(pool, c, PoolErrors.WrongProof as int);
    // On the 20 TON pool it is the genuine proof.
    val other = deployPool(poolParams(OTHER_DENOMINATION));
    expect(other.address == v.otherPool).toBeTrue();
    depositAll(other, OTHER_DENOMINATION, v.commitments);
    expect(other.getRoot()).toEqual(v.root);
    val res = withdrawFrom(other, testing.treasury("relayer-wallet").address, c, WITHDRAW_VALUE);
    expect(res).toHaveTx({ from: other.address, to: c.recipient, value: OTHER_DENOMINATION -
            c.fee });
    // The note's nullifier differs per pool: the 10 TON pool's note is still unspent there.
    val valid = withdrawFrom(
        pool,
        testing.treasury("relayer-wallet").address,
        v.proofs.get(E2E_VALID),
        WITHDRAW_VALUE,
    );
    expect(valid).toHaveTx({ from: pool.address, to: c.recipient, value: DENOMINATION - c.fee });
}

get fun `test proof for mainnet is rejected on testnet`() {
    val (pool, v) = e2ePool(DENOMINATION);
    expectRejected(pool, v.proofs.get(E2E_OTHER_NETWORK), PoolErrors.WrongProof as int);
}

get fun `test root stays usable for history - 1 more deposits`() {
    val (pool, v) = e2ePool(DENOMINATION);
    depositMore(pool, HISTORY_SIZE - 1);
    expect(pool.isKnownRoot(v.root)).toBeTrue();
    val c = v.proofs.get(E2E_VALID);
    val res = withdrawFrom(pool, testing.treasury("relayer-wallet").address, c, WITHDRAW_VALUE);
    expect(res).toHaveTx({ from: pool.address, to: c.recipient, value: DENOMINATION - c.fee });
}

get fun `test root out of the history after history more deposits is rejected`() {
    val (pool, v) = e2ePool(DENOMINATION);
    depositMore(pool, HISTORY_SIZE);
    // The root after the N deposits was overwritten in the ring of 30 roots.
    expect(pool.isKnownRoot(v.root)).toBeFalse();
    expectRejected(pool, v.proofs.get(E2E_VALID), PoolErrors.UnknownRoot as int);
}

// ------------------------------------------------------------------ step 10.4: WASM prover

const WASM_WITHDRAW_BOC = "circuits/withdraw/artifacts/wasm_withdraw.boc"

get fun `test proof from the WASM prover is accepted by the pool`() {
    // Made by crates/prover built with wasm-pack (`npm run gen:wasm-proof`) for the FAKE note
    // of deposit k; recipient and relayer are fresh addresses used nowhere else.
    val (pool, v) = e2ePool(DENOMINATION);
    val body = boc.decode(fs.readBytes(WASM_WITHDRAW_BOC)!)!;
    val msg = Withdraw.fromCell(body);
    val ext = msg.ext.load();
    expect(msg.root).toEqual(v.root);
    expect(msg.nullifierHash).toEqual(v.proofs.get(E2E_VALID).nullifierHash);
    expect(testing.getAccountState(ext.recipient) == null).toBeTrue();
    val poolBefore = balanceOf(pool.address);
    val res = pool.sendAny(
        testing.treasury("relayer-wallet").address,
        body,
        { value: pool.getWithdrawMinValue(), bounce: true },
    );
    expect(res).toHaveSuccessfulTx({ to: pool.address, opcode: SPENT_OK_OP });
    expect(res).toHaveTx({ from: pool.address, to: ext.recipient, value: (DENOMINATION -
            ext.fee) as coins });
    expect(res).toHaveTx({ from: pool.address, to: ext.relayer, value: ext.fee as coins });
    expect(balanceOf(pool.address)).toEqual(poolBefore - DENOMINATION);
    // The same note through the Rust proof is now spent.
    val again = withdrawFrom(
        pool,
        testing.treasury("relayer-wallet").address,
        v.proofs.get(E2E_VALID),
        WITHDRAW_VALUE,
    );
    expect(again).toHaveSuccessfulTx({ to: pool.address, opcode: ALREADY_SPENT_OP });
}
