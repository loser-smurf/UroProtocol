// Poseidon over BLS12-381 Fr (spec.md #1, 1a), matching crates/common/src/poseidon.rs bit for bit.
//
//   H_d(a, b) = Poseidon([d, a, b])[1],  d = 1 commitment, 2 nullifier hash, 3 Merkle node
//
// All arithmetic is mod r with 513-bit intermediates (MULMOD, MULADDDIVMOD), so nothing
// overflows the 257-bit TVM integer. Inputs must be canonical (< r); callers check that.
// Constants live in code-embedded cells (contracts/poseidon_constants.tolk, generated).

import "@contracts/poseidon_constants"

const POSEIDON_TAG_COMMITMENT = 1
const POSEIDON_TAG_NULLIFIER = 2
const POSEIDON_TAG_NODE = 3

/// x * y mod z (513-bit intermediate).
// SAFETY: MULMOD takes x y z and leaves one integer; z = r > 0 here, so no division by zero.
@pure
fun mulMod(x: int, y: int, z: int): int
    asm "MULMOD"

/// (x * y + w) mod z (513-bit intermediate).
// SAFETY: MULADDDIVMOD takes x y w z and leaves quotient and remainder; NIP drops the
// quotient. z = r > 0. Callers pass x < r, y < 2r, w < r, so the quotient is below 2r + 1
// and fits; larger inputs make TVM throw an integer overflow (fail closed, never wrap).
@pure
fun mulAddMod(x: int, y: int, w: int, z: int): int
    asm "MULADDDIVMOD" "NIP"

/// MDS matrix and r, read from code cells once per permutation.
struct PoseidonMds {
    r: int
    m00: int
    m01: int
    m02: int
    m10: int
    m11: int
    m12: int
    m20: int
    m21: int
    m22: int
}

fun loadPoseidonMds(): PoseidonMds {
    var s = poseidonMds().beginParse();
    val r = s.loadUint(256);
    s = s.loadRef().beginParse();
    val m00 = s.loadUint(256);
    val m01 = s.loadUint(256);
    val m02 = s.loadUint(256);
    s = s.loadRef().beginParse();
    val m10 = s.loadUint(256);
    val m11 = s.loadUint(256);
    val m12 = s.loadUint(256);
    s = s.loadRef().beginParse();
    val m20 = s.loadUint(256);
    val m21 = s.loadUint(256);
    val m22 = s.loadUint(256);
    return {
        r,
        m00,
        m01,
        m02,
        m10,
        m11,
        m12,
        m20,
        m21,
        m22,
    };
}

/// x^5 mod r. Accepts any non-negative x (e.g. an unreduced x < 2r).
@inline
fun sbox(x: int, r: int): int {
    val x2 = mulMod(x, x, r);
    val x4 = mulMod(x2, x2, r);
    return mulMod(x4, x, r);
}

/// The Poseidon permutation on (s0, s1, s2). Outputs are reduced (< r).
///
/// Rounds: R_F / 2 full, R_P partial, R_F / 2 full. Each round cell holds the three round
/// constants; the last cell has no ref, so the walk to the next cell happens before each
/// round except the first.
fun poseidonPermute(s0: int, s1: int, s2: int): (int, int, int) {
    val m = loadPoseidonMds();
    val r = m.r;
    var ark = poseidonRoundConstants().beginParse();
    var first = true;

    repeat (POSEIDON_FULL_ROUNDS / 2) {
        if (!first) {
            ark = ark.loadRef().beginParse();
        }
        first = false;
        val a0 = sbox(s0 + ark.loadUint(256), r);
        val a1 = sbox(s1 + ark.loadUint(256), r);
        val a2 = sbox(s2 + ark.loadUint(256), r);
        s0 = mulAddMod(m.m00, a0, mulAddMod(m.m01, a1, mulMod(m.m02, a2, r), r), r);
        s1 = mulAddMod(m.m10, a0, mulAddMod(m.m11, a1, mulMod(m.m12, a2, r), r), r);
        s2 = mulAddMod(m.m20, a0, mulAddMod(m.m21, a1, mulMod(m.m22, a2, r), r), r);
    }
    repeat (POSEIDON_PARTIAL_ROUNDS) {
        ark = ark.loadRef().beginParse();
        // Only the first element goes through the S-box; a1, a2 may stay unreduced (< 2r).
        val a0 = sbox(s0 + ark.loadUint(256), r);
        val a1 = s1 + ark.loadUint(256);
        val a2 = s2 + ark.loadUint(256);
        s0 = mulAddMod(m.m00, a0, mulAddMod(m.m01, a1, mulMod(m.m02, a2, r), r), r);
        s1 = mulAddMod(m.m10, a0, mulAddMod(m.m11, a1, mulMod(m.m12, a2, r), r), r);
        s2 = mulAddMod(m.m20, a0, mulAddMod(m.m21, a1, mulMod(m.m22, a2, r), r), r);
    }
    repeat (POSEIDON_FULL_ROUNDS / 2) {
        ark = ark.loadRef().beginParse();
        val a0 = sbox(s0 + ark.loadUint(256), r);
        val a1 = sbox(s1 + ark.loadUint(256), r);
        val a2 = sbox(s2 + ark.loadUint(256), r);
        s0 = mulAddMod(m.m00, a0, mulAddMod(m.m01, a1, mulMod(m.m02, a2, r), r), r);
        s1 = mulAddMod(m.m10, a0, mulAddMod(m.m11, a1, mulMod(m.m12, a2, r), r), r);
        s2 = mulAddMod(m.m20, a0, mulAddMod(m.m21, a1, mulMod(m.m22, a2, r), r), r);
    }
    return (s0, s1, s2);
}

/// H_d(a, b) = Poseidon([d, a, b])[1].
fun poseidonHash(tag: int, a: int, b: int): int {
    val (_, out, _) = poseidonPermute(tag, a, b);
    return out;
}
