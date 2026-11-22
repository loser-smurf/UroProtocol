//! Toy circuit: "I know `a` and `b` such that `a * b = c`", with `c` public.
//!
//! Only used to exercise the full pipeline
//! arkworks -> verification key -> `export-ton-verifier` -> Tolk verifier -> sandbox.
//!
//! **INSECURE.** The trusted setup uses a fixed, publicly known seed, so anyone
//! can recompute the toxic waste and forge proofs. Never use these keys for
//! anything but local tests.

use ark_bls12_381::{Bls12_381, Fr};
use ark_ff::{BigInteger, PrimeField};
use ark_groth16::{Groth16, PreparedVerifyingKey, Proof, ProvingKey, VerifyingKey};
use ark_r1cs_std::{alloc::AllocVar, eq::EqGadget, fields::fp::FpVar};
use ark_relations::gr1cs::{ConstraintSynthesizer, ConstraintSystemRef, SynthesisError};
use ark_serialize::{CanonicalSerialize, SerializationError};
use ark_snark::SNARK;
use ark_std::rand::{SeedableRng, rngs::StdRng};
use serde_json::{Value, json};

/// Seed of the insecure toy setup. Public on purpose.
pub const INSECURE_SETUP_SEED: u64 = 0x7015_u64;

/// Witness `a`, `b` and public `c`. `None` during setup.
#[derive(Clone, Copy, Debug, Default)]
pub struct MultiplyCircuit {
    pub a: Option<Fr>,
    pub b: Option<Fr>,
    pub c: Option<Fr>,
}

impl ConstraintSynthesizer<Fr> for MultiplyCircuit {
    fn generate_constraints(self, cs: ConstraintSystemRef<Fr>) -> Result<(), SynthesisError> {
        // Public input first, so it is public input #0 in the verification key.
        let c = FpVar::new_input(cs.clone(), || self.c.ok_or(SynthesisError::AssignmentMissing))?;
        let a = FpVar::new_witness(cs.clone(), || self.a.ok_or(SynthesisError::AssignmentMissing))?;
        let b = FpVar::new_witness(cs, || self.b.ok_or(SynthesisError::AssignmentMissing))?;
        (a * b).enforce_equal(&c)
    }
}

/// Runs the INSECURE deterministic setup.
pub fn insecure_setup() -> Result<(ProvingKey<Bls12_381>, VerifyingKey<Bls12_381>), SynthesisError> {
    let mut rng = StdRng::seed_from_u64(INSECURE_SETUP_SEED);
    Groth16::<Bls12_381>::circuit_specific_setup(MultiplyCircuit::default(), &mut rng)
}

/// Proves `a * b = c` and returns the proof with the public input `c`.
pub fn prove(
    pk: &ProvingKey<Bls12_381>,
    a: Fr,
    b: Fr,
    rng_seed: u64,
) -> Result<(Proof<Bls12_381>, Fr), SynthesisError> {
    let c = a * b;
    let circuit = MultiplyCircuit { a: Some(a), b: Some(b), c: Some(c) };
    let mut rng = StdRng::seed_from_u64(rng_seed);
    let proof = Groth16::<Bls12_381>::prove(pk, circuit, &mut rng)?;
    Ok((proof, c))
}

pub fn verify(vk: &VerifyingKey<Bls12_381>, public: &[Fr], proof: &Proof<Bls12_381>) -> Result<bool, SynthesisError> {
    let pvk: PreparedVerifyingKey<Bls12_381> = Groth16::<Bls12_381>::process_vk(vk)?;
    Groth16::<Bls12_381>::verify_with_processed_vk(&pvk, public, proof)
}

pub fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn compressed_hex<T: CanonicalSerialize>(value: &T) -> Result<String, SerializationError> {
    let mut bytes = Vec::new();
    value.serialize_compressed(&mut bytes)?;
    Ok(to_hex(&bytes))
}

/// Field element as a decimal string (canonical integer in `[0, r)`).
pub fn fr_to_decimal(x: &Fr) -> String {
    x.into_bigint().to_string()
}

/// Verification key in the "arkworks compressed JSON" format accepted by
/// `export-ton-verifier` 3.0.3: `{ "curve": "bls12_381", "vk": "<hex>" }`,
/// where `vk` is `VerifyingKey::serialize_compressed`.
pub fn vk_json(vk: &VerifyingKey<Bls12_381>) -> Result<Value, SerializationError> {
    Ok(json!({
        "curve": "bls12_381",
        "vk": compressed_hex(vk)?,
    }))
}

/// Proof points as compressed hex (48 / 96 / 48 bytes, ZCash-style flags),
/// which is the encoding TVM BLS opcodes expect, plus the public inputs.
pub fn proof_json(proof: &Proof<Bls12_381>, public: &[Fr]) -> Result<Value, SerializationError> {
    Ok(json!({
        "pi_a": compressed_hex(&proof.a)?,
        "pi_b": compressed_hex(&proof.b)?,
        "pi_c": compressed_hex(&proof.c)?,
        "public": public.iter().map(fr_to_decimal).collect::<Vec<_>>(),
    }))
}

/// Same data as [`proof_json`] in a binary layout that Tolk tests read with
/// `fs.readBytes` (Acton has no JSON parser):
///
/// `pi_a (48) || pi_b (96) || pi_c (48) || n: u8 || n × public input (32 bytes, big-endian)`
pub fn proof_bin(proof: &Proof<Bls12_381>, public: &[Fr]) -> Result<Vec<u8>, SerializationError> {
    let n = u8::try_from(public.len()).map_err(|_| SerializationError::InvalidData)?;
    let mut out = Vec::with_capacity(192 + 1 + 32 * public.len());
    proof.a.serialize_compressed(&mut out)?;
    proof.b.serialize_compressed(&mut out)?;
    proof.c.serialize_compressed(&mut out)?;
    out.push(n);
    for x in public {
        let be = x.into_bigint().to_bytes_be();
        out.extend(std::iter::repeat_n(0u8, 32 - be.len()));
        out.extend(be);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ark_relations::gr1cs::ConstraintSystem;

    #[test]
    fn valid_proof_verifies() {
        let (pk, vk) = insecure_setup().unwrap();
        let (proof, c) = prove(&pk, Fr::from(3u64), Fr::from(11u64), 1).unwrap();
        assert_eq!(c, Fr::from(33u64));
        assert!(verify(&vk, &[c], &proof).unwrap());
    }

    #[test]
    fn wrong_public_input_is_rejected() {
        let (pk, vk) = insecure_setup().unwrap();
        let (proof, _) = prove(&pk, Fr::from(3u64), Fr::from(11u64), 1).unwrap();
        assert!(!verify(&vk, &[Fr::from(34u64)], &proof).unwrap());
    }

    #[test]
    fn unsatisfied_witness_fails_constraints() {
        let cs = ConstraintSystem::<Fr>::new_ref();
        let circuit = MultiplyCircuit { a: Some(Fr::from(3u64)), b: Some(Fr::from(11u64)), c: Some(Fr::from(34u64)) };
        circuit.generate_constraints(cs.clone()).unwrap();
        assert!(!cs.is_satisfied().unwrap());
    }

    #[test]
    fn point_encoding_is_compressed_zcash_style() {
        let (pk, vk) = insecure_setup().unwrap();
        let (proof, _) = prove(&pk, Fr::from(3u64), Fr::from(11u64), 1).unwrap();
        let mut a = Vec::new();
        proof.a.serialize_compressed(&mut a).unwrap();
        let mut b = Vec::new();
        proof.b.serialize_compressed(&mut b).unwrap();
        assert_eq!(a.len(), 48);
        assert_eq!(b.len(), 96);
        // Top bit = "compressed", second bit = "infinity" (must be clear).
        assert_eq!(a[0] & 0xc0, 0x80);
        assert_eq!(b[0] & 0xc0, 0x80);
        // 1 public input -> gamma_abc_g1 has 2 points.
        assert_eq!(vk.gamma_abc_g1.len(), 2);
    }

    #[test]
    fn binary_fixture_layout() {
        let (pk, _) = insecure_setup().unwrap();
        let (proof, c) = prove(&pk, Fr::from(3u64), Fr::from(11u64), 1).unwrap();
        let bin = proof_bin(&proof, &[c]).unwrap();
        assert_eq!(bin.len(), 192 + 1 + 32);
        let mut a = Vec::new();
        proof.a.serialize_compressed(&mut a).unwrap();
        assert_eq!(&bin[..48], &a[..]);
        assert_eq!(bin[192], 1);
        assert_eq!(bin[193..224], [0u8; 31]);
        assert_eq!(bin[224], 33);
    }

    #[test]
    fn decimal_encoding() {
        assert_eq!(fr_to_decimal(&Fr::from(33u64)), "33");
        assert_eq!(
            fr_to_decimal(&-Fr::from(1u64)),
            "52435875175126190479447740508185965837690552500527637822603658699938581184512"
        );
    }
}
