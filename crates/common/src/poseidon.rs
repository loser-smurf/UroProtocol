//! Poseidon over BLS12-381 `Fr` (spec.md #1).
//!
//! Parameters: width `t = 3` (capacity 1, rate 2), S-box `x^5`, `R_F = 8`, `R_P = 57`.
//! Round constants and the MDS matrix come from the Grain LFSR of the Poseidon paper
//! (arkworks `find_poseidon_ark_and_mds`). The permutation is checked against the
//! authors' reference implementation (`poseidonperm_x5_255_3`) in the tests below.
//!
//! Every protocol hash is one permutation call with a domain tag in the capacity
//! element and the output taken from state[1]:
//!
//! ```text
//! H_d(a, b) = Poseidon([d, a, b])[1]
//! commitment    = H_1(nullifier, secret)
//! nullifierHash = H_2(nullifier, 0)
//! node          = H_3(left, right)
//! ```

use std::sync::OnceLock;

use ark_bls12_381::Fr;
use ark_crypto_primitives::sponge::{
    CryptographicSponge, FieldBasedCryptographicSponge,
    poseidon::{PoseidonConfig, PoseidonSponge, find_poseidon_ark_and_mds},
};

/// State width `t`.
pub const WIDTH: usize = 3;
/// Rate (number of input elements per permutation).
pub const RATE: usize = 2;
/// Capacity; holds the domain tag.
pub const CAPACITY: usize = 1;
/// S-box exponent.
pub const ALPHA: u64 = 5;
/// Number of full rounds `R_F`.
pub const FULL_ROUNDS: usize = 8;
/// Number of partial rounds `R_P`.
pub const PARTIAL_ROUNDS: usize = 57;
/// Bit length of the prime given to the Grain LFSR.
pub const PRIME_BITS: u64 = 255;

/// Domain tags, stored in the capacity element. Each protocol hash has its own tag,
/// so an output of one kind is never accepted as an input of another kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Domain {
    /// `commitment = H_1(nullifier, secret)`.
    Commitment = 1,
    /// `nullifierHash = H_2(nullifier, 0)`.
    Nullifier = 2,
    /// `node = H_3(left, right)`.
    Node = 3,
}

impl Domain {
    /// All tags, for vector generation and tests.
    pub const ALL: [Domain; 3] = [Domain::Commitment, Domain::Nullifier, Domain::Node];

    /// The tag as a field element.
    pub fn tag(self) -> Fr {
        Fr::from(self as u64)
    }
}

/// Poseidon configuration, built once from the Grain LFSR.
pub fn config() -> &'static PoseidonConfig<Fr> {
    static CONFIG: OnceLock<PoseidonConfig<Fr>> = OnceLock::new();
    CONFIG.get_or_init(|| {
        let (ark, mds) =
            find_poseidon_ark_and_mds::<Fr>(PRIME_BITS, RATE, FULL_ROUNDS as u64, PARTIAL_ROUNDS as u64, 0);
        PoseidonConfig::new(FULL_ROUNDS, PARTIAL_ROUNDS, ALPHA, mds, ark, RATE, CAPACITY)
    })
}

/// The Poseidon permutation on a full state.
pub fn permute(state: [Fr; WIDTH]) -> [Fr; WIDTH] {
    // arkworks keeps `permute` private. A fresh sponge is in absorbing mode, so the first
    // squeeze applies exactly one permutation to `state`; afterwards `state` holds the
    // full permuted state. The squeezed value itself is not used.
    let mut sponge = PoseidonSponge::new(config());
    sponge.state = state.to_vec();
    let _ = sponge.squeeze_native_field_elements(1);
    [sponge.state[0], sponge.state[1], sponge.state[2]]
}

/// `H_d(a, b) = Poseidon([tag(d), a, b])[1]`.
pub fn hash(domain: Domain, a: Fr, b: Fr) -> Fr {
    permute([domain.tag(), a, b])[1]
}

/// `commitment = H_1(nullifier, secret)`.
pub fn commitment(nullifier: Fr, secret: Fr) -> Fr {
    hash(Domain::Commitment, nullifier, secret)
}

/// `nullifierHash = H_2(nullifier, 0)`.
pub fn nullifier_hash(nullifier: Fr) -> Fr {
    hash(Domain::Nullifier, nullifier, Fr::from(0u64))
}

/// Merkle node `H_3(left, right)`.
pub fn node(left: Fr, right: Fr) -> Fr {
    hash(Domain::Node, left, right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::{from_hex, to_hex};
    use ark_ff::{BigInteger, PrimeField};
    use proptest::prelude::*;

    // Reference values from the Poseidon authors' implementation:
    // https://extgit.isec.tugraz.at/krypto/hadeshash/-/raw/master/code/poseidonperm_x5_255_3.sage
    // https://extgit.isec.tugraz.at/krypto/hadeshash/-/raw/master/code/test_vectors.txt
    // (fetched 2026-11-22).

    const REF_ROUND_CONSTANTS_FIRST: [&str; 6] = [
        "0x6c4ffa723eaf1a7bf74905cc7dae4ca9ff4a2c3bc81d42e09540d1f250910880",
        "0x54dd837eccf180c92c2f53a3476e45a156ab69a403b6b9fdfd8dd970fddcdd9a",
        "0x64f56d735286c35f0e7d0a29680d49d54fb924adccf8962eeee225bf9423a85e",
        "0x670d5b6efe620f987d967fb13d2045ee3ac8e9cbf7d30e8594e733c7497910dc",
        "0x2ef5299e2077b2392ca874b015120d7e7530f277e06f78ee0b28f33550c68937",
        "0x0c0981889405b59c384e7dfa49cd4236e2f45ed024488f67c73f51c7c22d8095",
    ];
    const REF_ROUND_CONSTANTS_LAST: [&str; 3] = [
        "0x22abe8ea470a0372911bcef1367e10aa220491d76caeaa5959feb5d75f4a1f9f",
        "0x5caab387eb997f774f64151ed21abfa5364a83c6f065d92bd9c92f2719b8e80b",
        "0x57b33094aeff828377897b56e1c432978d07c668ef25a36bc5e2e835aaeff725",
    ];
    const REF_MDS: [[&str; 3]; 3] = [
        [
            "0x3d955d6c02fe4d7cb500e12f2b55eff668a7b4386bd27413766713c93f2acfcd",
            "0x3798866f4e6058035dcf8addb2cf1771fac234bcc8fc05d6676e77e797f224bf",
            "0x2c51456a7bf2467eac813649f3f25ea896eac27c5da020dae54a6e640278fda2",
        ],
        [
            "0x20088ca07bbcd7490a0218ebc0ecb31d0ea34840e2dc2d33a1a5adfecff83b43",
            "0x1d04ba0915e7807c968ea4b1cb2d610c7f9a16b4033f02ebacbb948c86a988c3",
            "0x5387ccd5729d7acbd09d96714d1d18bbd0eeaefb2ddee3d2ef573c9c7f953307",
        ],
        [
            "0x1e208f585a72558534281562cad89659b428ec61433293a8d7f0f0e38a6726ac",
            "0x0455ebf862f0b60f69698e97d36e8aafd4d107cae2b61be1858b23a3363642e0",
            "0x569e2c206119e89455852059f707370e2c1fc9721f6c50991cedbbf782daef54",
        ],
    ];
    const REF_PERM_OUTPUT_012: [&str; 3] = [
        "0x28ce19420fc246a05553ad1e8c98f5c9d67166be2c18e9e4cb4b4e317dd2a78a",
        "0x51f3e312c95343a896cfd8945ea82ba956c1118ce9b9859b6ea56637b4b1ddc4",
        "0x3b2b69139b235626a0bfb56c9527ae66a7bf486ad8c11c14d1da0c69bbe0f79a",
    ];

    fn hexes(v: &[Fr]) -> Vec<String> {
        v.iter().map(to_hex).collect()
    }

    #[test]
    fn round_constants_match_reference() {
        let c = config();
        assert_eq!(c.ark.len(), FULL_ROUNDS + PARTIAL_ROUNDS);
        let flat: Vec<Fr> = c.ark.iter().flatten().copied().collect();
        assert_eq!(flat.len(), 195);
        assert_eq!(hexes(&flat[..6]), REF_ROUND_CONSTANTS_FIRST);
        assert_eq!(hexes(&flat[192..]), REF_ROUND_CONSTANTS_LAST);
    }

    #[test]
    fn mds_matches_reference() {
        let c = config();
        for (row, ref_row) in c.mds.iter().zip(REF_MDS) {
            assert_eq!(hexes(row), ref_row);
        }
    }

    #[test]
    fn permutation_matches_reference_vector() {
        let out = permute([Fr::from(0u64), Fr::from(1u64), Fr::from(2u64)]);
        assert_eq!(hexes(&out), REF_PERM_OUTPUT_012);
    }

    #[test]
    fn config_shape() {
        let c = config();
        assert_eq!((c.full_rounds, c.partial_rounds, c.alpha), (8, 57, 5));
        assert_eq!((c.rate, c.capacity), (RATE, CAPACITY));
        assert_eq!(c.mds.len(), WIDTH);
        assert!(c.mds.iter().all(|r| r.len() == WIDTH));
        assert!(c.ark.iter().all(|r| r.len() == WIDTH));
    }

    /// `x^5` is a permutation of Fr iff gcd(5, r - 1) = 1, i.e. 5 does not divide r - 1.
    #[test]
    fn sbox_is_permutation() {
        let mut r_minus_1 = Fr::MODULUS;
        r_minus_1.sub_with_borrow(&1u64.into());
        let rem = r_minus_1.to_bytes_be().iter().fold(0u32, |acc, b| (acc * 256 + u32::from(*b)) % 5);
        assert_ne!(rem, 0, "5 divides r - 1: x^5 is not a bijection");
    }

    /// Security inequalities for alpha > 0 from the reference `calc_round_numbers.py`
    /// (`sat_inequiv_alpha`), M = 128 bits. The chosen (R_F, R_P) must satisfy them
    /// after removing the reference security margin (R_F + 2, R_P * 1.075).
    ///
    /// Note: re-running the reference search with these formulas gives R_P = 56; the
    /// reference file uses 57. See docs/open-questions.md. 57 is the larger value.
    #[test]
    fn round_numbers_meet_security_bound() {
        // Python's math.log(x, base).
        let log = |x: f64, base: f64| x.ln() / base.ln();
        let log2_p = {
            // log2(r) with enough precision: top 64 bits plus the bit offset.
            let bytes = Fr::MODULUS.to_bytes_be();
            let mut top = [0u8; 8];
            top.copy_from_slice(&bytes[..8]);
            (u64::from_be_bytes(top) as f64).log2() + 192.0
        };
        let (t, alpha, m) = (WIDTH as f64, ALPHA as f64, 128.0f64);
        let n = log2_p.ceil();
        let sat = |rf: f64, rp: f64| {
            let rf1 = if m <= (log2_p - (alpha - 1.0) / 2.0).floor() * (t + 1.0) { 6.0 } else { 10.0 };
            let rf2 = 1.0 + (log(2.0, alpha) * m.min(n)).ceil() + log(t, alpha).ceil() - rp;
            let rf3 = 1.0 + log(2.0, alpha) * (m / 3.0).min(log2_p / 2.0) - rp;
            let rf4 = t - 1.0 + ((log(2.0, alpha) * m) / (t + 1.0)).min(log(2.0, alpha) * log2_p / 2.0) - rp;
            let max = [rf1, rf2, rf3, rf4].iter().map(|x| x.ceil()).fold(f64::MIN, f64::max);
            rf >= max
        };
        let (rf_base, rp_base) = (FULL_ROUNDS as f64 - 2.0, 53.0);
        assert!(sat(rf_base, rp_base));
        assert_eq!((rp_base * 1.075).ceil() as usize, PARTIAL_ROUNDS);
        assert_eq!(n, 255.0);
    }

    #[test]
    fn domains_are_distinct() {
        let tags: Vec<Fr> = Domain::ALL.iter().map(|d| d.tag()).collect();
        assert_eq!(tags, vec![Fr::from(1u64), Fr::from(2u64), Fr::from(3u64)]);
    }

    /// Pins the layout `[tag, a, b] -> state[1]` against the raw permutation, using the
    /// reference vector: H with tag 0 on (1, 2) must be the reference output[1].
    #[test]
    fn hash_layout_matches_permutation() {
        let one = Fr::from(1u64);
        let two = Fr::from(2u64);
        let expected = from_hex(REF_PERM_OUTPUT_012[1]).unwrap();
        assert_eq!(permute([Fr::from(0u64), one, two])[1], expected);
        assert_eq!(commitment(one, two), permute([Fr::from(1u64), one, two])[1]);
        assert_eq!(nullifier_hash(one), permute([Fr::from(2u64), one, Fr::from(0u64)])[1]);
        assert_eq!(node(one, two), permute([Fr::from(3u64), one, two])[1]);
    }

    fn arb_fr() -> impl Strategy<Value = Fr> {
        any::<[u8; 32]>().prop_map(|b| Fr::from_be_bytes_mod_order(&b))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn domain_separation(a in arb_fr(), b in arb_fr()) {
            prop_assert_ne!(commitment(a, b), node(a, b));
            prop_assert_ne!(nullifier_hash(a), node(a, Fr::from(0u64)));
            prop_assert_ne!(nullifier_hash(a), commitment(a, Fr::from(0u64)));
        }

        #[test]
        fn node_is_order_sensitive(a in arb_fr(), b in arb_fr()) {
            prop_assume!(a != b);
            prop_assert_ne!(node(a, b), node(b, a));
        }
    }
}
