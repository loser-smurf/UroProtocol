//! Prints constraint counts and native timings of the withdraw circuit per tree depth.
//! Uses the INSECURE test setup and FAKE notes. Run in release:
//! `cargo run --release -p withdraw --bin withdraw-stats`

use std::time::{Duration, Instant};

use ark_bls12_381::Fr;
use ark_relations::gr1cs::{ConstraintSynthesizer, ConstraintSystem};
use ark_std::rand::{SeedableRng, rngs::StdRng};
use common::ext_data::ExtData;
use common::merkle::MerkleTree;
use common::note::{Network, TonAddress};
use common::vectors::fake_note;
use withdraw::{PrivateInputs, PublicInputs, WithdrawCircuit, insecure_setup, prove, verify};

const PROVE_RUNS: u32 = 5;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let depths: Vec<usize> = std::env::args().skip(1).map(|a| a.parse()).collect::<Result<_, _>>()?;
    let depths = if depths.is_empty() { vec![4, 10, 16, 20, 24] } else { depths };
    let addr = |b: u8| TonAddress { workchain: 0, hash: [b; 32] };
    let ext = ExtData::new(Network::Testnet, addr(1), addr(2), addr(3), 0)?;

    println!("INSECURE setup, FAKE notes. Native, single machine, release build.");
    println!("depth | constraints | witnesses | setup | prove (avg of {PROVE_RUNS}) | verify");
    for depth in depths {
        let leaves: Vec<Fr> = (0..3).map(|i| fake_note(i).commitment()).collect();
        let tree = MerkleTree::from_leaves(depth, &leaves)?;
        let note = fake_note(1);
        let public =
            PublicInputs { root: tree.root(), nullifier_hash: note.nullifier_hash(), ext_data_hash: ext.hash() };
        let private = PrivateInputs { nullifier: note.nullifier(), secret: note.secret(), path: tree.path(1)? };

        let cs = ConstraintSystem::<Fr>::new_ref();
        WithdrawCircuit::new(depth, public, private.clone()).generate_constraints(cs.clone())?;
        if !cs.is_satisfied()? {
            return Err("witness does not satisfy the circuit".into());
        }

        let t = Instant::now();
        let (pk, vk) = insecure_setup(depth)?;
        let setup = t.elapsed();

        let mut rng = StdRng::seed_from_u64(depth as u64);
        let mut total = Duration::ZERO;
        let mut proof = None;
        for _ in 0..PROVE_RUNS {
            let t = Instant::now();
            proof = Some(prove(&pk, depth, public, private.clone(), &mut rng)?);
            total += t.elapsed();
        }
        let proof = proof.ok_or("no proof")?;

        let t = Instant::now();
        let ok = verify(&vk, &public, &proof)?;
        let verify_time = t.elapsed();
        if !ok {
            return Err("proof does not verify".into());
        }
        println!(
            "{depth:5} | {:11} | {:9} | {:>5.0?} | {:>8.0?} | {:>6.1?}",
            cs.num_constraints(),
            cs.num_witness_variables(),
            setup,
            total / PROVE_RUNS,
            verify_time
        );
    }
    Ok(())
}
