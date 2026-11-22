use super::*;
use ark_ff::{AdditiveGroup, Field, PrimeField};
use ark_r1cs_std::GR1CSVar;
use ark_relations::gr1cs::ConstraintSystem;
use common::ext_data::ExtData;
use common::merkle::MerkleTree;
use common::note::{Network, TonAddress};
use common::vectors::fake_note;

const DEPTH: usize = 4;
/// Leaf the tests withdraw (not the first or last, so both path directions occur).
const LEAF: u8 = 5;
const LEAVES: u8 = 7;

fn addr(b: u8) -> TonAddress {
    TonAddress { workchain: 0, hash: [b; 32] }
}

fn ext(recipient: u8) -> ExtData {
    ExtData::new(Network::Testnet, addr(0xaa), addr(recipient), addr(0xcc), 10_000_000).unwrap()
}

struct Fixture {
    tree: MerkleTree,
    public: PublicInputs,
    private: PrivateInputs,
}

/// FAKE notes 0..LEAVES in a depth-4 tree; withdraw note LEAF to recipient 0xbb.
fn fixture() -> Fixture {
    let leaves: Vec<Fr> = (0..LEAVES).map(|i| fake_note(i).commitment()).collect();
    let tree = MerkleTree::from_leaves(DEPTH, &leaves).unwrap();
    let note = fake_note(LEAF);
    let public =
        PublicInputs { root: tree.root(), nullifier_hash: note.nullifier_hash(), ext_data_hash: ext(0xbb).hash() };
    let private =
        PrivateInputs { nullifier: note.nullifier(), secret: note.secret(), path: tree.path(u64::from(LEAF)).unwrap() };
    Fixture { tree, public, private }
}

fn synth(public: PublicInputs, private: PrivateInputs) -> ConstraintSystemRef<Fr> {
    let cs = ConstraintSystem::<Fr>::new_ref();
    WithdrawCircuit::new(DEPTH, public, private).generate_constraints(cs.clone()).unwrap();
    cs
}

/// Synthesizes, inlines every linear combination and drops arkworks' cached LC values, so
/// that `is_satisfied` recomputes everything from the raw instance/witness assignment.
/// Without this, tampering with one assignment is hidden by the stale cache.
fn synth_for_tampering(public: PublicInputs, private: PrivateInputs) -> ConstraintSystemRef<Fr> {
    let cs = synth(public, private);
    cs.finalize();
    cs.borrow_mut().unwrap().assignments.lc_assignment.clear();
    cs
}

fn satisfied(public: PublicInputs, private: PrivateInputs) -> bool {
    synth(public, private).is_satisfied().unwrap()
}

#[test]
fn gadget_matches_native_poseidon() {
    let cs = ConstraintSystem::<Fr>::new_ref();
    let samples = [
        (Fr::ZERO, Fr::ZERO),
        (Fr::ONE, Fr::from(2u64)),
        (-Fr::ONE, -Fr::ONE),
        (Fr::from(0xdead_beefu64), Fr::from(7u64).pow([200])),
    ];
    for d in Domain::ALL {
        for (a, b) in samples {
            let av = FpVar::new_witness(cs.clone(), || Ok(a)).unwrap();
            let bv = FpVar::new_witness(cs.clone(), || Ok(b)).unwrap();
            let out = hash_var(cs.clone(), d, &av, &bv).unwrap();
            assert_eq!(out.value().unwrap(), poseidon::hash(d, a, b), "{d:?}");
        }
    }
    assert!(cs.is_satisfied().unwrap());
}

#[test]
fn valid_witness_is_satisfied() {
    let f = fixture();
    assert!(f.private.path.verify(fake_note(LEAF).commitment(), f.public.root, DEPTH));
    assert!(satisfied(f.public, f.private));
}

#[test]
fn every_leaf_can_be_proven() {
    let f = fixture();
    for i in 0..LEAVES {
        let note = fake_note(i);
        let public = PublicInputs { nullifier_hash: note.nullifier_hash(), ..f.public };
        let private = PrivateInputs {
            nullifier: note.nullifier(),
            secret: note.secret(),
            path: f.tree.path(u64::from(i)).unwrap(),
        };
        assert!(satisfied(public, private), "leaf {i}");
    }
}

#[test]
fn wrong_secret_fails() {
    let f = fixture();
    let private = PrivateInputs { secret: f.private.secret + Fr::ONE, ..f.private };
    assert!(!satisfied(f.public, private));
}

#[test]
fn wrong_nullifier_fails() {
    let f = fixture();
    // Another nullifier with the original secret: commitment not in the tree.
    let private = PrivateInputs { nullifier: f.private.nullifier + Fr::ONE, ..f.private.clone() };
    assert!(!satisfied(f.public, private.clone()));
    // ...even when the public nullifierHash is made to match the fake nullifier.
    let public = PublicInputs { nullifier_hash: poseidon::nullifier_hash(private.nullifier), ..f.public };
    assert!(!satisfied(public, private));
}

#[test]
fn wrong_nullifier_hash_fails() {
    let f = fixture();
    // Nullifier hash of a different (also deposited) note.
    let public = PublicInputs { nullifier_hash: fake_note(0).nullifier_hash(), ..f.public };
    assert!(!satisfied(public, f.private.clone()));
    // The commitment itself, or a hash in another domain, is not a nullifier hash.
    for nh in [
        fake_note(LEAF).commitment(),
        poseidon::node(f.private.nullifier, Fr::ZERO),
        poseidon::commitment(f.private.nullifier, Fr::ZERO),
    ] {
        let public = PublicInputs { nullifier_hash: nh, ..f.public };
        assert!(!satisfied(public, f.private.clone()));
    }
}

#[test]
fn foreign_root_fails() {
    let f = fixture();
    // Root of a different tree (same leaves without the last one, i.e. an older root
    // in which our leaf still exists but with a different path), and an unrelated value.
    let older: Vec<Fr> = (0..LEAVES - 1).map(|i| fake_note(i).commitment()).collect();
    let older_root = MerkleTree::from_leaves(DEPTH, &older).unwrap().root();
    for root in [older_root, Fr::ZERO, f.public.root + Fr::ONE] {
        let public = PublicInputs { root, ..f.public };
        assert!(!satisfied(public, f.private.clone()));
    }
}

#[test]
fn tampered_path_fails() {
    let f = fixture();
    for h in 0..DEPTH {
        let mut p = f.private.clone();
        p.path.siblings[h] += Fr::ONE;
        assert!(!satisfied(f.public, p), "sibling {h}");

        let mut p = f.private.clone();
        p.path.index ^= 1 << h;
        assert!(!satisfied(f.public, p), "bit {h}");
    }
    // Swapped siblings.
    let mut p = f.private.clone();
    p.path.siblings.swap(0, 1);
    assert!(!satisfied(f.public, p));
    // Path of a neighbouring leaf with our note.
    let p = PrivateInputs { path: f.tree.path(u64::from(LEAF) - 1).unwrap(), ..f.private.clone() };
    assert!(!satisfied(f.public, p));
}

#[test]
fn wrong_path_length_is_rejected() {
    let f = fixture();
    let mut p = f.private.clone();
    p.path.siblings.pop();
    let cs = ConstraintSystem::<Fr>::new_ref();
    assert!(WithdrawCircuit::new(DEPTH, f.public, p).generate_constraints(cs).is_err());
}

/// Under-constraint check: changing any single witness value (with all public inputs
/// fixed) must break at least one constraint. This catches witnesses that nothing pins
/// down, including a non-boolean path bit (witness value 0 -> 1 is caught by the path,
/// and 1 -> 2 by booleanity).
///
/// Runs at depth 2 with leaf index 2 (path bits 0, 1), which covers both selector
/// directions; every level has the same structure, and a full sweep at depth 4 takes
/// ~50 s in debug builds.
#[test]
fn every_witness_is_constrained() {
    let depth = 2;
    let leaves: Vec<Fr> = (0..3).map(|i| fake_note(i).commitment()).collect();
    let tree = MerkleTree::from_leaves(depth, &leaves).unwrap();
    let note = fake_note(2);
    let public =
        PublicInputs { root: tree.root(), nullifier_hash: note.nullifier_hash(), ext_data_hash: ext(0xbb).hash() };
    let private = PrivateInputs { nullifier: note.nullifier(), secret: note.secret(), path: tree.path(2).unwrap() };
    assert_eq!(private.path.bits(), vec![false, true]);
    let cs = ConstraintSystem::<Fr>::new_ref();
    WithdrawCircuit::new(depth, public, private).generate_constraints(cs.clone()).unwrap();
    cs.finalize();
    cs.borrow_mut().unwrap().assignments.lc_assignment.clear();
    assert!(cs.is_satisfied().unwrap());
    let n = cs.num_witness_variables();
    assert!(n > 0);
    // +1 moves a path bit 0 -> 1 (caught by the path) or 1 -> 2 (caught by booleanity).
    for i in 0..n {
        cs.borrow_mut().unwrap().assignments.witness_assignment[i] += Fr::ONE;
        let ok = cs.is_satisfied().unwrap();
        cs.borrow_mut().unwrap().assignments.witness_assignment[i] -= Fr::ONE;
        assert!(!ok, "witness #{i} is not constrained");
    }
    assert!(cs.is_satisfied().unwrap());
}

/// Same for every public input, including extDataHash.
#[test]
fn every_public_input_is_constrained() {
    let f = fixture();
    let cs = synth_for_tampering(f.public, f.private);
    assert!(cs.is_satisfied().unwrap());
    // Instance variable 0 is the constant 1.
    let n = cs.num_instance_variables();
    assert_eq!(n, 1 + NUM_PUBLIC_INPUTS);
    for i in 1..n {
        cs.borrow_mut().unwrap().assignments.instance_assignment[i] += Fr::ONE;
        let ok = cs.is_satisfied().unwrap();
        cs.borrow_mut().unwrap().assignments.instance_assignment[i] -= Fr::ONE;
        assert!(!ok, "public input #{i} is not constrained");
    }
}

/// Pins the constraint count. An unexpected drop means a constraint went missing.
#[test]
fn constraint_count() {
    let f = fixture();
    let cs = synth(f.public, f.private);
    let constraints = cs.num_constraints();
    let witnesses = cs.num_witness_variables();
    println!("depth {DEPTH}: {constraints} constraints, {witnesses} witness variables");
    let setup_cs = ConstraintSystem::<Fr>::new_ref();
    setup_cs.set_mode(ark_relations::gr1cs::SynthesisMode::Setup);
    WithdrawCircuit::blank(DEPTH).generate_constraints(setup_cs.clone()).unwrap();
    assert_eq!(setup_cs.num_constraints(), constraints, "setup and prove shapes differ");
    assert_eq!(constraints, EXPECTED_CONSTRAINTS_DEPTH_4);
}

/// Constraint count is `480 + 242 * depth`: two leaf-level hashes (commitment and
/// nullifier hash) plus one node hash, one selector and one booleanity constraint per
/// level, plus the dummy square. Checked in setup mode for small depths.
#[test]
fn constraint_count_formula() {
    for depth in 1..=6 {
        let cs = ConstraintSystem::<Fr>::new_ref();
        cs.set_mode(ark_relations::gr1cs::SynthesisMode::Setup);
        WithdrawCircuit::blank(depth).generate_constraints(cs.clone()).unwrap();
        assert_eq!(cs.num_constraints(), 480 + 242 * depth, "depth {depth}");
    }
}

/// Recorded constraint count for depth 4 (see the step report).
const EXPECTED_CONSTRAINTS_DEPTH_4: usize = 1448;

/// End to end with a real (INSECURE-setup) Groth16 proof: the proof verifies only for
/// the exact public inputs it was made for.
#[test]
fn groth16_proof_binds_public_inputs() {
    let f = fixture();
    let (pk, vk) = insecure_setup(DEPTH).unwrap();
    let mut rng = StdRng::seed_from_u64(1); // test only; production uses a CSPRNG
    let proof = prove(&pk, DEPTH, f.public, f.private.clone(), &mut rng).unwrap();
    assert!(verify(&vk, &f.public, &proof).unwrap());

    let other_pool = ExtData::new(Network::Testnet, addr(0xab), addr(0xbb), addr(0xcc), 10_000_000).unwrap();
    let other_net = ExtData::new(Network::Mainnet, addr(0xaa), addr(0xbb), addr(0xcc), 10_000_000).unwrap();
    let other_fee = ExtData::new(Network::Testnet, addr(0xaa), addr(0xbb), addr(0xcc), 10_000_001).unwrap();
    let other_relayer = ExtData::new(Network::Testnet, addr(0xaa), addr(0xbb), addr(0xcd), 10_000_000).unwrap();
    let forged = [
        ("recipient", PublicInputs { ext_data_hash: ext(0xbc).hash(), ..f.public }),
        ("relayer", PublicInputs { ext_data_hash: other_relayer.hash(), ..f.public }),
        ("fee", PublicInputs { ext_data_hash: other_fee.hash(), ..f.public }),
        ("pool", PublicInputs { ext_data_hash: other_pool.hash(), ..f.public }),
        ("network", PublicInputs { ext_data_hash: other_net.hash(), ..f.public }),
        ("root", PublicInputs { root: f.tree.root() + Fr::ONE, ..f.public }),
        ("nullifierHash", PublicInputs { nullifier_hash: fake_note(0).nullifier_hash(), ..f.public }),
    ];
    for (what, public) in forged {
        assert!(!verify(&vk, &public, &proof).unwrap(), "proof accepted with another {what}");
    }

    // Proving a false statement fails (arkworks checks satisfiability in debug builds;
    // in any build the resulting proof must not verify).
    let bad = PrivateInputs { secret: f.private.secret + Fr::ONE, ..f.private };
    if let Ok(p) = std::panic::catch_unwind(|| prove(&pk, DEPTH, f.public, bad, &mut StdRng::seed_from_u64(2)))
        && let Ok(p) = p
    {
        assert!(!verify(&vk, &f.public, &p).unwrap());
    }
}

/// Public inputs are field elements `< r`; their encoding is the canonical one.
#[test]
fn public_inputs_are_canonical() {
    let f = fixture();
    for x in f.public.to_vec() {
        let bytes = common::field::to_be_bytes(&x);
        assert_eq!(common::field::from_be_bytes(&bytes).unwrap(), x);
        assert!(x.into_bigint() < Fr::MODULUS);
    }
}
