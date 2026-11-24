//! Client-side prover (step 10). Builds for `wasm32-unknown-unknown` (`wasm-pack`) and natively
//! (the CLI uses the same code). **TESTNET ONLY, INSECURE setup**: the proving key comes from
//! the fixed-seed test setup.
//!
//! - [`generate_note`]: a fresh note string (OS CSPRNG; `crypto.getRandomValues` in browsers).
//! - [`build_tree`]: the pool's tree from the full deposit list (the caller downloads all of it).
//! - [`load_proving_key`]: checks the key's SHA-256 against the hash pinned at build time
//!   **before** reading it. A key from anywhere else is refused: a crafted key could break the
//!   proof's zero-knowledge and reveal which deposit is being withdrawn.
//! - [`prove`]: the withdraw proof, verified locally, as the pool's `Withdraw` body.
//!
//! No network access, no logging. Errors never contain note contents.

#![forbid(unsafe_code)]

use ark_bls12_381::{Bls12_381, Fr, G1Affine, G2Affine};
use ark_groth16::{Groth16, PreparedVerifyingKey, Proof, ProvingKey};
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use ark_snark::SNARK;
use ark_std::rand::{SeedableRng, rngs::StdRng};
use common::ext_data::ExtData;
use common::merkle::MerkleTree;
use common::messages::{ParsedWithdraw, ProofBytes, withdraw_body};
use common::note::{Network, Note, NoteEnvelope, TonAddress};
use common::ton_address::parse_address;
use common::ton_cell::serialize_boc;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub mod wasm;

/// Tree depth of the accepted pools (matches the verification key in the pool code).
pub const DEPTH: usize = 20;
/// The only network this prover makes notes and proofs for.
pub const NETWORK: Network = Network::Testnet;

/// The withdraw key set every client uses (`keys/<KEY_SET>/`). It must equal `keys/ACTIVE`, from
/// which the pool code's verifier is generated (tested in `tests/prover.rs`). Switching sets is
/// a change of this name, the two paths below and `app/src/lib/worker.ts`.
pub const KEY_SET: &str = "insecure-test";
/// `keys.sha256` of that set: the pinned hashes of its proving and verification keys.
pub const KEYS_SHA256: &str = include_str!("../../../keys/insecure-test/keys.sha256");
/// The proving key for the native clients (CLI, relayer, mass test). The browser fetches the same
/// file as a separate asset instead, so it is not compiled into the WASM.
#[cfg(not(target_arch = "wasm32"))]
pub const PROVING_KEY: &[u8] = include_bytes!("../../../keys/insecure-test/withdraw_pk.bin");

/// SHA-256 of the pinned proving key (`withdraw_pk.bin` in [`KEYS_SHA256`]).
pub fn proving_key_sha256() -> &'static str {
    KEYS_SHA256
        .lines()
        .find_map(|l| l.strip_suffix("  withdraw_pk.bin"))
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .expect("keys.sha256 pins withdraw_pk.bin")
}

/// Prover error: a message for the user. Never contains note contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProverError(pub String);

impl ProverError {
    fn new(msg: impl Into<String>) -> Self {
        ProverError(msg.into())
    }
}

impl core::fmt::Display for ProverError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProverError {}

/// A fresh testnet note for `pool` (raw or user-friendly address, workchain 0) with this
/// denomination. The returned string is the secret; it is zeroized when dropped.
pub fn generate_note(pool: &str, denomination: u128) -> Result<Zeroizing<String>, ProverError> {
    let pool = parse_address(pool).map_err(|e| ProverError::new(format!("pool: {e}")))?.address;
    let env = NoteEnvelope {
        network: NETWORK,
        pool,
        denomination,
        note: Note::generate().map_err(|e| ProverError::new(e.to_string()))?,
    };
    env.to_note_string().map_err(|e| ProverError::new(e.to_string()))
}

/// The pool's tree from all its leaves in order (only completed insertions).
pub fn build_tree(commitments: &[Fr]) -> Result<MerkleTree, ProverError> {
    MerkleTree::from_leaves(DEPTH, commitments).map_err(|e| ProverError::new(format!("tree: {e:?}")))
}

/// A proving key that passed the hash check.
pub struct LoadedKey {
    pk: ProvingKey<Bls12_381>,
    pvk: PreparedVerifyingKey<Bls12_381>,
}

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks `bytes` against [`proving_key_sha256`], then deserializes them. The points are not
/// re-checked (subgroup, on-curve): the pinned hash already fixes every byte, and the checks
/// would cost seconds in a browser.
pub fn load_proving_key(bytes: &[u8]) -> Result<LoadedKey, ProverError> {
    if sha256_hex(bytes) != proving_key_sha256() {
        return Err(ProverError::new("proving key hash mismatch: refusing a key that is not the pinned one"));
    }
    let pk = ProvingKey::<Bls12_381>::deserialize_uncompressed_unchecked(bytes)
        .map_err(|_| ProverError::new("proving key does not deserialize"))?;
    let pvk = Groth16::<Bls12_381>::process_vk(&pk.vk).map_err(|_| ProverError::new("bad verifying key"))?;
    Ok(LoadedKey { pk, pvk })
}

/// A withdraw proof and the message to send.
pub struct ProveOutput {
    /// The pool's `Withdraw` body as a BOC.
    pub body_boc: Vec<u8>,
    /// Root the proof is for (the root of `commitments`).
    pub root: Fr,
    /// The note's nullifier hash (public once the withdrawal is sent).
    pub nullifier_hash: Fr,
    /// Leaf index of the note's commitment.
    pub leaf: usize,
}

/// Proves the withdrawal of `note` (a testnet note string) from the tree of `commitments`
/// (all completed leaves of the note's pool, in order), bound to `recipient`, `relayer` and
/// `fee`. The proof is verified locally before it is returned.
pub fn prove(
    key: &LoadedKey,
    note: &str,
    commitments: &[Fr],
    recipient: &str,
    relayer: &str,
    fee: u128,
) -> Result<ProveOutput, ProverError> {
    let env = NoteEnvelope::parse_for(note, NETWORK).map_err(|e| ProverError::new(format!("note: {e}")))?;
    let recipient = parse_address(recipient).map_err(|e| ProverError::new(format!("recipient: {e}")))?.address;
    let relayer = parse_address(relayer).map_err(|e| ProverError::new(format!("relayer: {e}")))?.address;
    if fee > env.denomination {
        return Err(ProverError::new("fee is larger than the denomination"));
    }
    let commitment = env.note.commitment();
    let leaf = commitments
        .iter()
        .position(|c| *c == commitment)
        .ok_or_else(|| ProverError::new("the note's commitment is not in the deposit list"))?;
    let tree = build_tree(commitments)?;
    let root = tree.root();
    let nullifier_hash = env.note.nullifier_hash();
    let ext =
        ExtData::new(NETWORK, env.pool, recipient, relayer, fee).map_err(|e| ProverError::new(format!("{e:?}")))?;
    let public = withdraw::PublicInputs { root, nullifier_hash, ext_data_hash: ext.hash() };
    let private = withdraw::PrivateInputs {
        nullifier: env.note.nullifier(),
        secret: env.note.secret(),
        path: tree.path(leaf as u64).map_err(|_| ProverError::new("no Merkle path"))?,
    };
    // Blinding factors: ChaCha seeded from the OS CSPRNG. Known blinding reveals the witness.
    let mut seed = Zeroizing::new([0u8; 32]);
    getrandom::fill(seed.as_mut()).map_err(|_| ProverError::new("random number generator failed"))?;
    let mut rng = StdRng::from_seed(*seed);
    let proof =
        withdraw::prove(&key.pk, DEPTH, public, private, &mut rng).map_err(|_| ProverError::new("proving failed"))?;
    let ok = Groth16::<Bls12_381>::verify_with_processed_vk(&key.pvk, &public.to_vec(), &proof)
        .map_err(|_| ProverError::new("verification failed"))?;
    if !ok {
        return Err(ProverError::new("internal: the proof does not verify"));
    }
    let body = withdraw_body(&proof_bytes(&proof)?, &root, &nullifier_hash, &recipient, &relayer, fee);
    Ok(ProveOutput { body_boc: serialize_boc(&body), root, nullifier_hash, leaf })
}

fn proof_bytes(proof: &Proof<Bls12_381>) -> Result<ProofBytes, ProverError> {
    let mut a = Vec::new();
    let mut b = Vec::new();
    let mut c = Vec::new();
    proof
        .a
        .serialize_compressed(&mut a)
        .and(proof.b.serialize_compressed(&mut b))
        .and(proof.c.serialize_compressed(&mut c))
        .map_err(|_| ProverError::new("proof serialization failed"))?;
    let size = |_| ProverError::new("unexpected proof point size");
    Ok(ProofBytes {
        a: a.as_slice().try_into().map_err(size)?,
        b: b.as_slice().try_into().map_err(size)?,
        c: c.as_slice().try_into().map_err(size)?,
    })
}

/// Verifies a finished `Withdraw` body for `pool` on testnet, as the pool's verifier would:
/// the points must be valid compressed curve points in the right subgroups, and the proof must
/// verify for `[root, nullifierHash, extDataHash(testnet, pool, recipient, relayer, fee)]`.
/// The relayer runs this before paying gas (threat model RL1, RL3).
pub fn verify_withdraw(key: &LoadedKey, w: &ParsedWithdraw, pool: &TonAddress) -> Result<bool, ProverError> {
    let bad = |_| ProverError::new("proof points are not valid curve points");
    let proof = Proof::<Bls12_381> {
        a: G1Affine::deserialize_compressed(&w.a[..]).map_err(bad)?,
        b: G2Affine::deserialize_compressed(&w.b[..]).map_err(bad)?,
        c: G1Affine::deserialize_compressed(&w.c[..]).map_err(bad)?,
    };
    let ext = ExtData::new(NETWORK, *pool, w.recipient, w.relayer, w.fee)
        .map_err(|e| ProverError::new(format!("ext data: {e:?}")))?;
    Groth16::<Bls12_381>::verify_with_processed_vk(&key.pvk, &[w.root, w.nullifier_hash, ext.hash()], &proof)
        .map_err(|_| ProverError::new("verification failed"))
}

/// Address helper re-exported for callers that need to compare.
pub fn address(s: &str) -> Result<TonAddress, ProverError> {
    parse_address(s).map(|p| p.address).map_err(|e| ProverError::new(e.to_string()))
}
