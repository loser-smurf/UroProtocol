//! Native tests of the prover core (the WASM build runs the same code; threat model PV1-PV6).

use std::sync::OnceLock;

use ark_bls12_381::{Bls12_381, Fr, G1Affine, G2Affine};
use ark_groth16::{Groth16, Proof};
use ark_serialize::CanonicalDeserialize;
use ark_snark::SNARK;
use common::ext_data::ExtData;
use common::field::from_be_bytes;
use common::note::{Network, NoteEnvelope, TonAddress};
use common::ton_address::to_raw;
use common::ton_cell::parse_boc;
use prover::{LoadedKey, build_tree, generate_note, load_proving_key, prove, proving_key_sha256, sha256_hex};

const PK: &[u8] = prover::TESTNET_PROVING_KEY;
const POOL: &str = "0:9859cfe0df39d9df1b1b2ed6fe66e2e01f17ae834c65c307d85159426e5350a1";
const DENOMINATION: u128 = 1_000_000_000;

fn key() -> &'static LoadedKey {
    static KEY: OnceLock<LoadedKey> = OnceLock::new();
    KEY.get_or_init(|| load_proving_key(Network::Testnet, PK).unwrap())
}

fn addr(b: u8) -> String {
    format!("0:{}", format!("{b:02x}").repeat(32))
}

/// A deposit list holding `note` at `position` among FAKE leaves.
fn leaves_with(note: &str, position: usize, total: usize) -> Vec<Fr> {
    let c = NoteEnvelope::parse(note).unwrap().note.commitment();
    (0..total).map(|i| if i == position { c } else { Fr::from(1000 + i as u64) }).collect()
}

#[test]
fn pinned_hash_matches_the_committed_key() {
    assert_eq!(sha256_hex(PK), proving_key_sha256(Network::Testnet));
    assert_eq!(sha256_hex(prover::MAINNET_PROVING_KEY), proving_key_sha256(Network::Mainnet));
    assert_ne!(proving_key_sha256(Network::Testnet), proving_key_sha256(Network::Mainnet));
}

#[test]
fn a_key_that_is_not_the_pinned_one_is_refused() {
    let mut tampered = PK.to_vec();
    tampered[PK.len() / 2] ^= 1;
    assert!(load_proving_key(Network::Testnet, &tampered).err().unwrap().0.contains("hash mismatch"));
    assert!(load_proving_key(Network::Testnet, &PK[..PK.len() - 1]).is_err());
    assert!(load_proving_key(Network::Testnet, &[]).is_err());
    // Each network's key is pinned to its network: swapped, both are refused.
    assert!(load_proving_key(Network::Mainnet, PK).err().unwrap().0.contains("hash mismatch"));
    assert!(load_proving_key(Network::Testnet, prover::MAINNET_PROVING_KEY).err().unwrap().0.contains("hash mismatch"));
}

#[test]
fn proof_verifies_independently_and_is_bound() {
    let note = generate_note(Network::Testnet, POOL, DENOMINATION).unwrap();
    let leaves = leaves_with(&note, 3, 7);
    let (recipient, relayer, fee) = (addr(0xe1), addr(0xe2), 50_000_000u128);
    let out = prove(key(), &note, &leaves, &recipient, &relayer, fee).unwrap();
    assert_eq!(out.leaf, 3);
    assert_eq!(out.root, build_tree(&leaves).unwrap().root());

    // Read the body back and verify with the verifying key of the setup itself (not the file).
    let body = parse_boc(&out.body_boc).unwrap();
    let mut p = body.parser();
    assert_eq!(p.uint(32).unwrap(), 0x55524f57);
    let points = p.reference().unwrap();
    let pt = |i: usize| points.refs()[i].data().to_vec();
    let proof = Proof::<Bls12_381> {
        a: G1Affine::deserialize_compressed(&pt(0)[..]).unwrap(),
        b: G2Affine::deserialize_compressed(&pt(1)[..]).unwrap(),
        c: G1Affine::deserialize_compressed(&pt(2)[..]).unwrap(),
    };
    let root = from_be_bytes(&p.bytes::<32>().unwrap()).unwrap();
    let nullifier_hash = from_be_bytes(&p.bytes::<32>().unwrap()).unwrap();
    assert_eq!((root, nullifier_hash), (out.root, out.nullifier_hash));
    let env = NoteEnvelope::parse(&note).unwrap();
    let vk = withdraw::keys::vk_from_json(
        &std::fs::read_to_string(repo().join("keys").join(prover::key_set(Network::Testnet)).join("withdraw_vk.json"))
            .unwrap(),
    )
    .unwrap();
    let inputs = |rcp: &str, rel: &str, fee: u128| {
        let a = |s: &str| prover::address(s).unwrap();
        let ext = ExtData::new(Network::Testnet, env.pool, a(rcp), a(rel), fee).unwrap();
        vec![root, nullifier_hash, ext.hash()]
    };
    assert!(Groth16::<Bls12_381>::verify(&vk, &inputs(&recipient, &relayer, fee), &proof).unwrap());
    // Bound: any other recipient, relayer or fee fails.
    assert!(!Groth16::<Bls12_381>::verify(&vk, &inputs(&addr(0x33), &relayer, fee), &proof).unwrap());
    assert!(!Groth16::<Bls12_381>::verify(&vk, &inputs(&recipient, &addr(0x33), fee), &proof).unwrap());
    assert!(!Groth16::<Bls12_381>::verify(&vk, &inputs(&recipient, &relayer, fee + 1), &proof).unwrap());
}

#[test]
fn two_proofs_of_one_note_differ() {
    // Fresh blinding every time: proofs are never reproducible from their inputs.
    let note = generate_note(Network::Testnet, POOL, DENOMINATION).unwrap();
    let leaves = leaves_with(&note, 0, 1);
    let a = prove(key(), &note, &leaves, &addr(1), &addr(1), 0).unwrap();
    let b = prove(key(), &note, &leaves, &addr(1), &addr(1), 0).unwrap();
    assert_ne!(a.body_boc, b.body_boc);
    assert_eq!(a.nullifier_hash, b.nullifier_hash);
}

#[test]
fn refuses_what_the_pool_would_reject() {
    let note = generate_note(Network::Testnet, POOL, DENOMINATION).unwrap();
    let leaves = leaves_with(&note, 1, 3);
    let r = addr(0xe1);
    let e = |res: Result<prover::ProveOutput, prover::ProverError>| res.err().unwrap().0;
    assert!(e(prove(key(), &note, &[Fr::from(5u64)], &r, &r, 0)).contains("not in the deposit list"));
    assert!(e(prove(key(), &note, &leaves, &r, &r, DENOMINATION + 1)).contains("larger than the denomination"));
    assert!(e(prove(key(), &note, &leaves, "1:00", &r, 0)).contains("recipient"));
    assert!(e(prove(key(), &note, &leaves, &r, "garbage", 0)).contains("relayer"));
    // A mainnet note, a damaged note.
    let mut env = NoteEnvelope::parse(&note).unwrap();
    env.network = Network::Mainnet;
    let mainnet = env.to_note_string().unwrap();
    assert!(e(prove(key(), &mainnet, &leaves, &r, &r, 0)).contains("another network"));
    let mut damaged = note.to_string();
    let last = damaged.pop().unwrap();
    damaged.push(if last == '0' { '1' } else { '0' });
    let err = e(prove(key(), &damaged, &leaves, &r, &r, 0));
    assert!(err.contains("damaged"), "{err}");
    assert!(!err.contains(&note[note.len() - 20..]), "error contains the note");
    // fee == denomination is allowed.
    assert!(prove(key(), &note, &leaves, &r, &r, DENOMINATION).is_ok());
}

#[test]
fn generate_note_is_testnet_only_and_canonical() {
    let note = generate_note(Network::Testnet, POOL, DENOMINATION).unwrap();
    let env = NoteEnvelope::parse_for(&note, Network::Testnet).unwrap();
    assert_eq!(env.pool, TonAddress { workchain: 0, hash: prover::address(POOL).unwrap().hash });
    assert!(generate_note(Network::Testnet, "-1:00", DENOMINATION).is_err());
    assert!(generate_note(Network::Testnet, &format!("-1:{}", "ab".repeat(32)), DENOMINATION).is_err()); // masterchain pool
}

fn repo() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn the_clients_use_the_active_key_set_of_each_network() {
    // The sets each network's pool code verifier is generated from (keys/ACTIVE,
    // scripts/gen_withdraw.sh) are the ones the clients pin and load.
    let active = std::fs::read_to_string(repo().join("keys/ACTIVE")).unwrap();
    for network in [Network::Testnet, Network::Mainnet] {
        let set = prover::key_set(network);
        assert!(active.lines().any(|l| l == format!("{} {set}", network.as_str())), "keys/ACTIVE lacks {set}");
        let dir = repo().join("keys").join(set);
        assert_eq!(std::fs::read_to_string(dir.join("keys.sha256")).unwrap(), prover::keys_sha256(network));
        // The network's pool code was built from this set's verification key.
        let built = std::fs::read_to_string(
            repo().join(format!("circuits/withdraw/artifacts/pool_code_{}.keys", network.as_str())),
        )
        .unwrap();
        let vk_sha = withdraw::keys::sum_of(prover::keys_sha256(network), "withdraw_vk.json").unwrap();
        assert_eq!(built.trim(), format!("{set} {vk_sha}"));
        // The whole set is consistent: hashes, and the verification key is the proving key's.
        withdraw::keys::read_key_set(&dir).unwrap();
    }
    // Production sets only: never the INSECURE test set, and never one set for both networks.
    assert_eq!((prover::TESTNET_KEY_SET, prover::MAINNET_KEY_SET), ("testnet-v2", "mainnet-v1"));
}

#[test]
fn a_proof_is_for_its_own_network_only() {
    // A mainnet note cannot be proved with the testnet key, nor the reverse (WrongNetwork), and
    // the mainnet and testnet pools never share an address.
    let testnet_key = key();
    let mainnet_pool = to_raw(&poolsync::pool::canonical_address(Network::Mainnet, DENOMINATION));
    let mainnet_note = generate_note(Network::Mainnet, &mainnet_pool, DENOMINATION).unwrap();
    let leaves = [NoteEnvelope::parse(&mainnet_note).unwrap().note.commitment()];
    let r = to_raw(&TonAddress { workchain: 0, hash: [0xaa; 32] });
    let e = prove(testnet_key, &mainnet_note, &leaves, &r, &r, 0).err().unwrap();
    assert!(e.0.contains("network"), "{e:?}");
    let mainnet_key = load_proving_key(Network::Mainnet, prover::MAINNET_PROVING_KEY).unwrap();
    assert_eq!(mainnet_key.network(), Network::Mainnet);
    let testnet_note = generate_note(Network::Testnet, POOL, DENOMINATION).unwrap();
    let leaves = [NoteEnvelope::parse(&testnet_note).unwrap().note.commitment()];
    assert!(prove(&mainnet_key, &testnet_note, &leaves, &r, &r, 0).err().unwrap().0.contains("network"));
    // The mainnet key proves a mainnet note.
    assert!(prove(&mainnet_key, &mainnet_note, &leaves_of(&mainnet_note), &r, &r, 0).is_ok());
}

fn leaves_of(note: &str) -> Vec<Fr> {
    vec![NoteEnvelope::parse(note).unwrap().note.commitment()]
}

#[test]
fn every_earlier_pool_is_deprecated() {
    // The production keys are active, so every earlier testnet pool (all INSECURE) is named
    // deprecated, and none on mainnet.
    for d in poolsync::pool::DEPRECATED_POOLS {
        let a = prover::address(d.address).unwrap();
        assert!(poolsync::pool::deprecated_pool(Network::Testnet, &a).is_some(), "{} is still canonical", d.address);
        assert!(poolsync::pool::deprecated_pool(Network::Mainnet, &a).is_none());
    }
}
