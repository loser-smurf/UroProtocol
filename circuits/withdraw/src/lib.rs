//! Withdraw circuit (Groth16 over BLS12-381).
//!
//! Statement: "I know `nullifier`, `secret` and a Merkle path such that
//! `commitment = H_1(nullifier, secret)` is a leaf of the tree with root `root`, and
//! `nullifierHash = H_2(nullifier, 0)`." The proof is also bound to `extDataHash`
//! (network, pool, recipient, relayer, fee; see `common::ext_data`).
//!
//! Public inputs, in this order: `[root, nullifierHash, extDataHash]`.
//!
//! Private witnesses and what pins each one down:
//!
//! | witness          | constrained by                                                        |
//! | ---------------- | --------------------------------------------------------------------- |
//! | `nullifier`      | `H_2(nullifier, 0) == nullifierHash` and the commitment hash          |
//! | `secret`         | commitment hash, whose result is hashed up to `root`                  |
//! | `path_bits[h]`   | booleanity `b * (1 - b) = 0`; selects the child order at level `h`    |
//! | `siblings[h]`    | node hash at level `h`, chained up to `root`                          |
//! | internal values  | Poseidon S-box and selector constraints, each a function of the above |
//!
//! `extDataHash` is not used in any computation; a dummy square constraint references it
//! explicitly. (arkworks' R1CS-to-QAP reduction also binds every public input, so the proof
//! fails for any other value; the tests check that.) The contract always recomputes
//! `extDataHash` itself and never takes it from the message.
//!
//! **INSECURE setup.** [`insecure_setup`] uses a fixed public seed. Anyone can forge proofs
//! for keys made that way. Production keys need an MPC ceremony.

use ark_bls12_381::{Bls12_381, Fr};
use ark_crypto_primitives::sponge::{constraints::CryptographicSpongeVar, poseidon::constraints::PoseidonSpongeVar};
use ark_groth16::{Groth16, Proof, ProvingKey, VerifyingKey};
use ark_r1cs_std::{alloc::AllocVar, boolean::Boolean, eq::EqGadget, fields::fp::FpVar};
use ark_relations::gr1cs::{ConstraintSynthesizer, ConstraintSystemRef, SynthesisError};
use ark_snark::SNARK;
use ark_std::rand::{CryptoRng, RngCore};
#[cfg(any(test, feature = "insecure-test-keys"))]
use ark_std::rand::{SeedableRng, rngs::StdRng};
use common::merkle::{MAX_DEPTH, MerklePath};
use common::poseidon::{self, Domain};

/// Number of public inputs.
pub const NUM_PUBLIC_INPUTS: usize = 3;

/// Seed of the INSECURE test setup. Public on purpose; never use these keys for funds. Only in
/// this crate's tests and with the feature `insecure-test-keys` (test generators), never in a
/// client (spec §1b).
#[cfg(any(test, feature = "insecure-test-keys"))]
pub const INSECURE_SETUP_SEED: u64 = 0x5717_d4a7;

/// Poseidon `H_d(a, b) = Poseidon([d, a, b])[1]` inside the circuit.
pub fn hash_var(
    cs: ConstraintSystemRef<Fr>,
    domain: Domain,
    a: &FpVar<Fr>,
    b: &FpVar<Fr>,
) -> Result<FpVar<Fr>, SynthesisError> {
    let mut sponge = PoseidonSpongeVar::new(cs, poseidon::config());
    // Same trick as the native side: a fresh sponge permutes exactly once on the first
    // squeeze, after which `state` holds the full permuted state.
    sponge.state = vec![FpVar::Constant(domain.tag()), a.clone(), b.clone()];
    let _ = sponge.squeeze_field_elements(1)?;
    Ok(sponge.state[1].clone())
}

/// Public inputs of one withdrawal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicInputs {
    /// Merkle root the proof is made against.
    pub root: Fr,
    /// `H_2(nullifier, 0)`.
    pub nullifier_hash: Fr,
    /// `common::ext_data::ExtData::hash`.
    pub ext_data_hash: Fr,
}

impl PublicInputs {
    /// In verification-key order.
    pub fn to_vec(&self) -> Vec<Fr> {
        vec![self.root, self.nullifier_hash, self.ext_data_hash]
    }
}

/// Secret part of the witness. Not `Debug`, so it cannot end up in logs by accident.
#[derive(Clone)]
pub struct PrivateInputs {
    /// Note nullifier.
    pub nullifier: Fr,
    /// Note secret.
    pub secret: Fr,
    /// Path of the commitment leaf.
    pub path: MerklePath,
}

/// The withdraw circuit for a fixed tree depth.
#[derive(Clone)]
pub struct WithdrawCircuit {
    depth: usize,
    public: Option<PublicInputs>,
    private: Option<PrivateInputs>,
}

impl WithdrawCircuit {
    /// Circuit without assignments, for key generation.
    pub fn blank(depth: usize) -> Self {
        assert!((1..=MAX_DEPTH).contains(&depth), "invalid depth");
        Self { depth, public: None, private: None }
    }

    /// Circuit with a full assignment, for proving.
    pub fn new(depth: usize, public: PublicInputs, private: PrivateInputs) -> Self {
        assert!((1..=MAX_DEPTH).contains(&depth), "invalid depth");
        Self { depth, public: Some(public), private: Some(private) }
    }
}

fn missing() -> SynthesisError {
    SynthesisError::AssignmentMissing
}

impl ConstraintSynthesizer<Fr> for WithdrawCircuit {
    fn generate_constraints(self, cs: ConstraintSystemRef<Fr>) -> Result<(), SynthesisError> {
        let depth = self.depth;
        let public = self.public;
        let private = self.private.as_ref();
        if let Some(p) = private {
            // A wrong-length path is a caller bug, not a statement to prove.
            if p.path.siblings.len() != depth {
                return Err(SynthesisError::Unsatisfiable);
            }
        }

        // Public inputs first: their order defines the verification key layout.
        let root = FpVar::new_input(cs.clone(), || public.map(|p| p.root).ok_or_else(missing))?;
        let nullifier_hash = FpVar::new_input(cs.clone(), || public.map(|p| p.nullifier_hash).ok_or_else(missing))?;
        let ext_data_hash = FpVar::new_input(cs.clone(), || public.map(|p| p.ext_data_hash).ok_or_else(missing))?;

        let nullifier = FpVar::new_witness(cs.clone(), || private.map(|p| p.nullifier).ok_or_else(missing))?;
        let secret = FpVar::new_witness(cs.clone(), || private.map(|p| p.secret).ok_or_else(missing))?;

        // nullifierHash = H_2(nullifier, 0)
        let zero = FpVar::Constant(Fr::from(0u64));
        hash_var(cs.clone(), Domain::Nullifier, &nullifier, &zero)?.enforce_equal(&nullifier_hash)?;

        // commitment = H_1(nullifier, secret), then up the tree.
        let mut current = hash_var(cs.clone(), Domain::Commitment, &nullifier, &secret)?;
        for h in 0..depth {
            let bit =
                Boolean::new_witness(cs.clone(), || private.map(|p| (p.path.index >> h) & 1 == 1).ok_or_else(missing))?;
            let sibling = FpVar::new_witness(cs.clone(), || private.map(|p| p.path.siblings[h]).ok_or_else(missing))?;
            // bit = 0: (current, sibling); bit = 1: (sibling, current). One constraint.
            let delta = FpVar::from(bit) * (&sibling - &current);
            let left = &current + &delta;
            let right = &sibling - &delta;
            current = hash_var(cs.clone(), Domain::Node, &left, &right)?;
        }
        current.enforce_equal(&root)?;

        // Explicit reference to extDataHash (Tornado-style dummy square).
        let _square = &ext_data_hash * &ext_data_hash;
        Ok(())
    }
}

/// INSECURE deterministic setup for tests. Never use the result for funds.
#[cfg(any(test, feature = "insecure-test-keys"))]
pub fn insecure_setup(depth: usize) -> Result<(ProvingKey<Bls12_381>, VerifyingKey<Bls12_381>), SynthesisError> {
    let mut rng = StdRng::seed_from_u64(INSECURE_SETUP_SEED);
    Groth16::<Bls12_381>::circuit_specific_setup(WithdrawCircuit::blank(depth), &mut rng)
}

/// Proves a withdrawal. `rng` supplies the proof's blinding factors and **must** be a
/// CSPRNG in production: known blinding factors can reveal the witness.
pub fn prove<R: RngCore + CryptoRng>(
    pk: &ProvingKey<Bls12_381>,
    depth: usize,
    public: PublicInputs,
    private: PrivateInputs,
    rng: &mut R,
) -> Result<Proof<Bls12_381>, SynthesisError> {
    Groth16::<Bls12_381>::prove(pk, WithdrawCircuit::new(depth, public, private), rng)
}

/// Verifies a proof natively.
pub fn verify(
    vk: &VerifyingKey<Bls12_381>,
    public: &PublicInputs,
    proof: &Proof<Bls12_381>,
) -> Result<bool, SynthesisError> {
    let pvk = Groth16::<Bls12_381>::process_vk(vk)?;
    Groth16::<Bls12_381>::verify_with_processed_vk(&pvk, &public.to_vec(), proof)
}

pub mod keys;

#[cfg(test)]
mod tests;
