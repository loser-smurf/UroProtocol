//! Key sets (`withdraw::keys`): the file format, the checks on reading, the refusal to overwrite a
//! production set, and that proofs of one setup never verify under another. Small depth for speed;
//! all keys here are INSECURE test keys made from fixed seeds.

use std::path::PathBuf;

use ark_bls12_381::Bls12_381;
use ark_groth16::{Groth16, ProvingKey, VerifyingKey};
use ark_snark::SNARK;
use ark_std::rand::{SeedableRng, rngs::StdRng};
use common::ext_data::ExtData;
use common::merkle::MerkleTree;
use common::note::{Network, TonAddress};
use common::vectors::fake_note;
use withdraw::keys::{self, PK_FILE, SUMS_FILE, VK_FILE};
use withdraw::{PrivateInputs, PublicInputs, WithdrawCircuit, prove, verify};

const DEPTH: usize = 2;

fn setup(seed: u64) -> (ProvingKey<Bls12_381>, VerifyingKey<Bls12_381>) {
    Groth16::<Bls12_381>::circuit_specific_setup(WithdrawCircuit::blank(DEPTH), &mut StdRng::seed_from_u64(seed))
        .unwrap()
}

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("uro-keys-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn statement() -> (PublicInputs, PrivateInputs) {
    let note = fake_note(1);
    let tree = MerkleTree::from_leaves(DEPTH, &[note.commitment()]).unwrap();
    let a = TonAddress { workchain: 0, hash: [0x22; 32] };
    let ext = ExtData::new(Network::Testnet, TonAddress { workchain: 0, hash: [0x11; 32] }, a, a, 0).unwrap();
    let public = PublicInputs { root: tree.root(), nullifier_hash: note.nullifier_hash(), ext_data_hash: ext.hash() };
    (public, PrivateInputs { nullifier: note.nullifier(), secret: note.secret(), path: tree.path(0).unwrap() })
}

#[test]
fn a_written_set_reads_back_and_sha256sum_can_check_it() {
    let (pk, vk) = setup(1);
    let dir = temp_dir("roundtrip");
    let sums = keys::write_key_set(&dir, &pk, &vk, false).unwrap();
    let (pk2, vk2) = keys::read_key_set(&dir).unwrap();
    assert!(pk2 == pk && vk2 == vk);
    // `sha256sum -c` format: "<64 hex>  <file>" for both keys.
    let pk_file = std::fs::read(dir.join(PK_FILE)).unwrap();
    assert_eq!(keys::sum_of(&sums, PK_FILE).unwrap(), keys::sha256_hex(&pk_file));
    assert_eq!(sums.lines().count(), 2);
    assert!(sums.lines().all(|l| l.len() == 64 + 2 + l[66..].len() && &l[64..66] == "  "));
    // The JSON is what export-ton-verifier reads: curve and compressed key in hex.
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join(VK_FILE)).unwrap()).unwrap();
    assert_eq!(doc["curve"], "bls12_381");
    assert_eq!(keys::vk_from_json(&doc.to_string()).unwrap(), vk);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_production_set_is_never_overwritten() {
    let (pk, vk) = setup(1);
    let (pk2, vk2) = setup(2);
    let dir = temp_dir("overwrite");
    keys::write_key_set(&dir, &pk, &vk, false).unwrap();
    let before = std::fs::read(dir.join(PK_FILE)).unwrap();
    assert!(keys::write_key_set(&dir, &pk2, &vk2, false).is_err());
    assert_eq!(std::fs::read(dir.join(PK_FILE)).unwrap(), before, "a refused write changed the key");
    // Even one leftover file blocks it.
    let dir2 = temp_dir("leftover");
    std::fs::create_dir_all(&dir2).unwrap();
    std::fs::write(dir2.join(SUMS_FILE), "x").unwrap();
    assert!(keys::write_key_set(&dir2, &pk, &vk, false).is_err());
    // The INSECURE test set may be regenerated in place.
    keys::write_key_set(&dir, &pk2, &vk2, true).unwrap();
    assert!(keys::read_key_set(&dir).unwrap().1 == vk2);
    for d in [dir, dir2] {
        std::fs::remove_dir_all(&d).unwrap();
    }
}

#[test]
fn a_tampered_or_mismatched_set_is_refused() {
    let (pk, vk) = setup(1);
    let (_, other_vk) = setup(2);
    assert!(keys::write_key_set(&temp_dir("mismatch-write"), &pk, &other_vk, false).is_err());

    let dir = temp_dir("tamper");
    keys::write_key_set(&dir, &pk, &vk, false).unwrap();
    // One flipped byte in the proving key.
    let mut bytes = std::fs::read(dir.join(PK_FILE)).unwrap();
    let mid = bytes.len() / 2;
    bytes[mid] ^= 1;
    std::fs::write(dir.join(PK_FILE), &bytes).unwrap();
    assert!(keys::read_key_set(&dir).unwrap_err().0.contains("does not match keys.sha256"));

    // Another setup's verification key, with keys.sha256 rewritten to match it: still refused,
    // because it is not the key inside the proving key.
    let dir = temp_dir("swapped");
    keys::write_key_set(&dir, &pk, &vk, false).unwrap();
    let vk_text = keys::vk_json(&other_vk);
    std::fs::write(dir.join(VK_FILE), &vk_text).unwrap();
    let pk_file = std::fs::read(dir.join(PK_FILE)).unwrap();
    std::fs::write(dir.join(SUMS_FILE), keys::sums(&pk_file, &vk_text)).unwrap();
    assert!(keys::read_key_set(&dir).unwrap_err().0.contains("not the verification key inside"));
    // A missing hash line.
    std::fs::write(dir.join(SUMS_FILE), "").unwrap();
    assert!(keys::read_key_set(&dir).is_err());
}

#[test]
fn proofs_of_one_setup_never_verify_under_another() {
    let (pk_a, vk_a) = setup(1);
    let (pk_b, vk_b) = setup(2);
    let (public, private) = statement();
    let mut rng = StdRng::seed_from_u64(9);
    let proof_a = prove(&pk_a, DEPTH, public, private.clone(), &mut rng).unwrap();
    let proof_b = prove(&pk_b, DEPTH, public, private, &mut rng).unwrap();
    assert!(verify(&vk_a, &public, &proof_a).unwrap());
    assert!(verify(&vk_b, &public, &proof_b).unwrap());
    assert!(!verify(&vk_b, &public, &proof_a).unwrap());
    assert!(!verify(&vk_a, &public, &proof_b).unwrap());
}

/// The real pair: the INSECURE test set and, once the owner has generated it, the production
/// set. Each rejects the other's proofs (spec §1b).
#[test]
fn the_test_and_production_keys_reject_each_others_proofs() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../keys");
    let (pk_test, vk_test) = keys::read_key_set(&root.join("insecure-test")).unwrap();
    if !root.join("testnet-v2/keys.sha256").exists() {
        eprintln!("keys/testnet-v2 not generated yet: only the test set is checked");
        return;
    }
    let (pk_prod, vk_prod) = keys::read_key_set(&root.join("testnet-v2")).unwrap();
    assert!(vk_prod != vk_test);
    let note = fake_note(1);
    let tree = MerkleTree::from_leaves(20, &[note.commitment()]).unwrap();
    let a = TonAddress { workchain: 0, hash: [0x22; 32] };
    let ext = ExtData::new(Network::Testnet, TonAddress { workchain: 0, hash: [0x11; 32] }, a, a, 0).unwrap();
    let public = PublicInputs { root: tree.root(), nullifier_hash: note.nullifier_hash(), ext_data_hash: ext.hash() };
    let private = PrivateInputs { nullifier: note.nullifier(), secret: note.secret(), path: tree.path(0).unwrap() };
    let mut rng = StdRng::seed_from_u64(9);
    let from_test = prove(&pk_test, 20, public, private.clone(), &mut rng).unwrap();
    let from_prod = prove(&pk_prod, 20, public, private, &mut rng).unwrap();
    assert!(verify(&vk_test, &public, &from_test).unwrap() && verify(&vk_prod, &public, &from_prod).unwrap());
    assert!(!verify(&vk_prod, &public, &from_test).unwrap(), "the production verifier accepts a test-key proof");
    assert!(!verify(&vk_test, &public, &from_prod).unwrap());
}
