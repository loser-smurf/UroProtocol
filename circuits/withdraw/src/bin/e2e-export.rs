//! End-to-end vectors (step 8.1): N FAKE deposits -> Merkle tree -> Groth16 proofs for deposit
//! `k` -> `e2e.{json,bin}` for the Acton test `tests/e2e.test.tolk`.
//!
//! `e2e-export <keys_dir> <out_dir> <pool_code.boc> <N> <k>` (keys: the active set, `keys/ACTIVE`)
//!
//! The Acton test makes the same N deposits on the canonical test pool (address computed from
//! `pool_code.boc`), checks that the on-chain root equals the root computed here, and withdraws
//! with these proofs. Proofs (all for the note of deposit `k`, root after all N deposits):
//!
//! | kind | bound to                         | expected on the canonical pool          |
//! | ---- | -------------------------------- | --------------------------------------- |
//! | 0    | canonical pool, fee 0.1 TON      | pays out once                           |
//! | 1    | pool with denomination 20 TON    | rejected (proof); pays out on that pool |
//! | 2    | canonical pool, fee = denom + 1  | rejected (fee > denomination)           |
//! | 3    | canonical pool, mainnet id       | rejected (proof)                        |
//!
//! After the proofs: the client-built bodies (`common::messages`) as BOCs, each with a u16
//! length: `Deposit` of deposit k's commitment and `Withdraw` with proof kind 0. The Acton test
//! compares them with the contract's own encoding and sends them as they are.
//!
//! Run through `npm run gen:withdraw`. FAKE notes and seeded proof blinding: test data only.

use std::{fs, path::Path};

use ark_bls12_381::{Bls12_381, Fr};
use ark_groth16::Proof;
use ark_std::rand::{SeedableRng, rngs::StdRng};
use common::ext_data::ExtData;
use common::merkle::MerkleTree;
use common::messages::{ProofBytes, deposit_body, withdraw_body};
use common::note::{Network, NoteEnvelope, TonAddress};
use common::ton_cell::{PoolParams, parse_boc, pool_address, serialize_boc};
use common::vectors::fake_note;
use serde_json::json;
use withdraw::{PrivateInputs, PublicInputs, prove, verify};

#[path = "export_util/mod.rs"]
mod export_util;
use export_util::{addr, fr_bytes, hex, point_bytes, push_addr, raw};

const DEPTH: usize = 20;

/// The canonical test pool (same as `withdraw-export`, spec §10).
const POOL: PoolParams =
    PoolParams { denomination: 10_000_000_000, depth: DEPTH as u8, history_size: 30, levels_per_step: 4 };

/// The "other pool" of kind 1: same code and parameters, another denomination.
const OTHER_DENOMINATION: u128 = 20_000_000_000;

/// FAKE notes of the e2e deposits start here, so they never equal the notes of
/// `withdraw_proofs` (0..8) if both are ever deposited into one pool.
const NOTE_OFFSET: u8 = 100;

struct Spec {
    kind: u8,
    pool: TonAddress,
    network: Network,
    fee: u128,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let usage = "usage: e2e-export <keys_dir> <out_dir> <pool_code.boc> <N> <k>";
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [keys_dir, out, code_path, n, k] = args.as_slice() else {
        return Err(usage.into());
    };
    let n: usize = n.parse()?;
    let k: usize = k.parse()?;
    if n == 0 || k >= n || n + NOTE_OFFSET as usize > 256 {
        return Err("need 0 <= k < N and N <= 156".into());
    }
    let out = Path::new(out);
    fs::create_dir_all(out)?;

    let code = parse_boc(&fs::read(code_path)?)?;
    let pool = pool_address(&code, 0, &POOL);
    let other_pool = pool_address(&code, 0, &PoolParams { denomination: OTHER_DENOMINATION, ..POOL });

    let notes: Vec<_> = (0..n).map(|i| fake_note(NOTE_OFFSET + i as u8)).collect();
    let leaves: Vec<Fr> = notes.iter().map(|note| note.commitment()).collect();
    let tree = MerkleTree::from_leaves(DEPTH, &leaves)?;
    let note = &notes[k];
    // A fresh recipient and relayer: never used anywhere else in the tests.
    let recipient = addr(0, 0xe1);
    let relayer = addr(0, 0xe2);

    let specs = [
        Spec { kind: 0, pool, network: Network::Testnet, fee: 100_000_000 },
        Spec { kind: 1, pool: other_pool, network: Network::Testnet, fee: 100_000_000 },
        Spec { kind: 2, pool, network: Network::Testnet, fee: POOL.denomination + 1 },
        Spec { kind: 3, pool, network: Network::Mainnet, fee: 100_000_000 },
    ];

    let (pk, vk) = withdraw::keys::read_key_set(Path::new(keys_dir))?;
    let mut rng = StdRng::seed_from_u64(0xe2e0 + n as u64 * 1000 + k as u64); // TEST ONLY

    let mut bin = vec![1u8]; // format version
    bin.extend_from_slice(&code.hash());
    push_addr(&mut bin, &pool);
    push_addr(&mut bin, &other_pool);
    bin.push(n as u8);
    bin.push(k as u8);
    for leaf in &leaves {
        bin.extend_from_slice(&fr_bytes(leaf));
    }
    bin.extend_from_slice(&fr_bytes(&tree.root()));
    bin.push(specs.len() as u8);

    let mut json_proofs = Vec::new();
    let mut client_withdraw = None;
    for s in &specs {
        let ext = ExtData::new(s.network, s.pool, recipient, relayer, s.fee)?;
        let public =
            PublicInputs { root: tree.root(), nullifier_hash: note.nullifier_hash(), ext_data_hash: ext.hash() };
        let private = PrivateInputs { nullifier: note.nullifier(), secret: note.secret(), path: tree.path(k as u64)? };
        let proof: Proof<Bls12_381> = prove(&pk, DEPTH, public, private, &mut rng)?;
        if !verify(&vk, &public, &proof)? {
            return Err("generated proof does not verify natively".into());
        }
        let (a, b, c) = (point_bytes(&proof.a)?, point_bytes(&proof.b)?, point_bytes(&proof.c)?);
        if s.kind == 0 {
            let points =
                ProofBytes { a: a.as_slice().try_into()?, b: b.as_slice().try_into()?, c: c.as_slice().try_into()? };
            let body = withdraw_body(&points, &public.root, &public.nullifier_hash, &recipient, &relayer, s.fee);
            client_withdraw = Some(serialize_boc(&body));
        }
        bin.push(s.kind);
        bin.extend_from_slice(&a);
        bin.extend_from_slice(&b);
        bin.extend_from_slice(&c);
        bin.extend_from_slice(&fr_bytes(&public.nullifier_hash));
        push_addr(&mut bin, &recipient);
        push_addr(&mut bin, &relayer);
        bin.extend_from_slice(&s.fee.to_be_bytes());
        json_proofs.push(json!({
            "kind": s.kind,
            "bound_pool": raw(&s.pool),
            "network_global_id": s.network.global_id(),
            "pi_a": hex(&a), "pi_b": hex(&b), "pi_c": hex(&c),
            "nullifier_hash": hex(&fr_bytes(&public.nullifier_hash)),
            "ext_data_hash": hex(&fr_bytes(&public.ext_data_hash)),
            "recipient": raw(&recipient),
            "relayer": raw(&relayer),
            "fee": s.fee.to_string(),
        }));
    }

    let client_deposit = serialize_boc(&deposit_body(&leaves[k]));
    let client_withdraw = client_withdraw.ok_or("no kind 0 proof")?;
    for boc in [&client_deposit, &client_withdraw] {
        bin.extend_from_slice(&u16::try_from(boc.len())?.to_be_bytes());
        bin.extend_from_slice(boc);
    }

    let doc = json!({
        "warning": "FAKE notes and seeded proof blinding. Test data only.",
        "pool_code_hash": hex(&code.hash()),
        "pool": raw(&pool),
        "other_pool": raw(&other_pool),
        "deposits": n,
        "withdrawn_deposit": k,
        "notes": format!("fake_note({NOTE_OFFSET} + i) for i in 0..{n}"),
        // FAKE note of deposit k as a note string, for the WASM prover test (step 10.4).
        "withdrawn_note_FAKE": NoteEnvelope {
            network: Network::Testnet,
            pool,
            denomination: POOL.denomination,
            note: fake_note(NOTE_OFFSET + k as u8),
        }
        .to_note_string()?
        .as_str(),
        "commitments": leaves.iter().map(|l| hex(&fr_bytes(l))).collect::<Vec<_>>(),
        "root": hex(&fr_bytes(&tree.root())),
        "proofs": json_proofs,
        "client_deposit_body_boc": hex(&client_deposit),
        "client_withdraw_body_boc": hex(&client_withdraw),
    });
    fs::write(out.join("e2e.json"), serde_json::to_string_pretty(&doc)? + "\n")?;
    fs::write(out.join("e2e.bin"), bin)?;
    println!("wrote {}/e2e.{{json,bin}}: {n} deposits, proofs for deposit {k}", out.display());
    Ok(())
}
