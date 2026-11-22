// INSECURE toy pipeline test: fixed-seed setup in circuits/toy-multiply. Never reuse these keys.
//
// Path under test: arkworks proof (Rust) -> export-ton-verifier (Tolk) -> Acton emulator.
// The proof fixture is circuits/toy-multiply/artifacts/proof.bin, written by `npm run gen:toy`:
//   pi_a (48) || pi_b (96) || pi_c (48) || n: u8 || n × public input (32 bytes, big-endian)

import "@acton/fs"
import "@acton/io"

import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/toy_multiply_verifier"

import "@wrappers/ToyMultiplyVerifier.gen"

const FIXTURE = "circuits/toy-multiply/artifacts/proof.bin"

// BLS12-381 scalar field order r.
const BLS_R = 0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001

struct ToyProof {
    piA: slice
    piB: slice
    piC: slice
    pub0: int
}

// `fs.readBytes` returns the file as a snake: data continues in the first ref of each cell.
// Reads `n` bits (n ≤ 1023) across cell boundaries.
fun loadSnakeBits(mutate s: slice, n: int): slice {
    var b = beginCell();
    var left = n;
    while (left > 0) {
        if (s.remainingBitsCount() == 0) {
            s = s.loadRef().beginParse();
        }
        var take = s.remainingBitsCount();
        if (take > left) {
            take = left;
        }
        b.storeSlice(s.loadBits(take));
        left -= take;
    }
    return b.endCell().beginParse();
}

fun loadFixture(): ToyProof {
    var s = fs.readBytes(FIXTURE)!;
    val piA = loadSnakeBits(mutate s, 384);
    val piB = loadSnakeBits(mutate s, 768);
    val piC = loadSnakeBits(mutate s, 384);
    expect(loadSnakeBits(mutate s, 8).loadUint(8)).toEqual(1);
    val pub0 = loadSnakeBits(mutate s, 256).loadUint(256);
    expect(s.remainingBitsCount()).toEqual(0);
    expect(s.remainingRefsCount()).toEqual(0);
    return {
        piA,
        piB,
        piC,
        pub0,
    };
}

fun pointCell(p: slice): cell {
    return beginCell().storeSlice(p).endCell();
}

fun proofCell(piA: slice, piB: slice, piC: slice): cell {
    return beginCell()
        .storeRef(pointCell(piA))
        .storeRef(pointCell(piB))
        .storeRef(pointCell(piC))
        .endCell();
}

// Public-input payload expected by the generated verifier: uint8 length, then int257 values
// (one input here, so no continuation refs).
fun oneInputCell(x: int): cell {
    return beginCell().storeUint(1, 8).storeInt(x, 257).endCell();
}

fun setupTest(): (ToyMultiplyVerifier, Treasury) {
    val sender = testing.treasury("sender");
    val verifier = ToyMultiplyVerifier.fromStorage({});
    val res = verifier.deploy(sender.address, { value: grams("0.05") });
    expect(res).toHaveSuccessfulDeploy({ to: verifier.address });
    return (verifier, sender);
}

fun sendProof(
    verifier: ToyMultiplyVerifier,
    sender: Treasury,
    piA: slice,
    piB: slice,
    piC: slice,
    pub0: int,
    value: coins,
): SendResultList {
    return verifier.sendVerify(
        sender.address,
        proofCell(piA, piB, piC),
        oneInputCell(pub0),
        { value },
    );
}

get fun `test fixture has public input c = 33`() {
    val p = loadFixture();
    expect(p.pub0).toEqual(33);
}

get fun `test getter accepts the real proof`() {
    val (verifier, _) = setupTest();
    val p = loadFixture();
    expect(verifier.verify(p.piA, p.piB, p.piC, [p.pub0])).toBeTrue();
}

get fun `test getter rejects the real proof with a different public input`() {
    val (verifier, _) = setupTest();
    val p = loadFixture();
    expect(verifier.verify(p.piA, p.piB, p.piC, [34])).toBeFalse();
}

get fun `test internal message with the real proof succeeds`() {
    val (verifier, sender) = setupTest();
    val p = loadFixture();
    val res = sendProof(
        verifier,
        sender,
        p.piA,
        p.piB,
        p.piC,
        p.pub0,
        grams("0.1"),
    );
    expect(res).toHaveSuccessfulTx<Verify>({ from: sender.address, to: verifier.address });
    println("verify (1 public input) gasUsed = {}", res.at(0).gasUsed);
}

get fun `test forged public input fails with WrongProof`() {
    val (verifier, sender) = setupTest();
    val p = loadFixture();
    val res = sendProof(
        verifier,
        sender,
        p.piA,
        p.piB,
        p.piC,
        34,
        grams("0.1"),
    );
    expect(res).toHaveFailedTx({ to: verifier.address, exitCode: VerifierErrors.WrongProof });
}

get fun `test swapped proof points fail with WrongProof`() {
    val (verifier, sender) = setupTest();
    val p = loadFixture();
    val res = sendProof(
        verifier,
        sender,
        p.piC,
        p.piB,
        p.piA,
        p.pub0,
        grams("0.1"),
    );
    expect(res).toHaveFailedTx({ to: verifier.address, exitCode: VerifierErrors.WrongProof });
}

get fun `test truncated pi_a fails with InvalidInputs`() {
    val (verifier, sender) = setupTest();
    val p = loadFixture();
    val truncated = p.piA.getFirstBits(376);
    val res = sendProof(
        verifier,
        sender,
        truncated,
        p.piB,
        p.piC,
        p.pub0,
        grams("0.1"),
    );
    expect(res).toHaveFailedTx({ to: verifier.address, exitCode: VerifierErrors.InvalidInputs });
}

get fun `test public input aliased by +r fails with InvalidInputs`() {
    val (verifier, sender) = setupTest();
    val p = loadFixture();
    val res = sendProof(
        verifier,
        sender,
        p.piA,
        p.piB,
        p.piC,
        p.pub0 + BLS_R,
        grams("0.1"),
    );
    expect(res).toHaveFailedTx({ to: verifier.address, exitCode: VerifierErrors.InvalidInputs });
}

get fun `test too little value fails with NotEnoughValue`() {
    val (verifier, sender) = setupTest();
    val p = loadFixture();
    val res = sendProof(
        verifier,
        sender,
        p.piA,
        p.piB,
        p.piC,
        p.pub0,
        grams("0.01"),
    );
    expect(res).toHaveFailedTx({ to: verifier.address, exitCode: VerifierErrors.NotEnoughValue });
}
