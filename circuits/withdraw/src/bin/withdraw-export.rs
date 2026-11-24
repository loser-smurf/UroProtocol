//! Writes the withdraw test artifacts for the Acton tests (depth 20, FAKE notes).
//!
//! - `withdraw-export insecure-keys <dir>`: the INSECURE fixed-seed key set (`keys/insecure-test`,
//!   tests only; see `withdraw::keys`).
//! - `withdraw-export check-keys <dir>`: checks a key set (hashes, and that the verification key is
//!   the proving key's); fails otherwise.
//! - `withdraw-export proofs <keys_dir> <out_dir> <pool_code.boc>`: `withdraw_proofs.{json,bin}`,
//!   real proofs made with the key set in `keys_dir` (the active one, `keys/ACTIVE`), bound
//!   (through `extDataHash`) to the canonical test pool whose address is computed from
//!   `pool_code.boc` and the parameters below. The proving key is public, so proofs for FAKE
//!   notes can be made with the production key too; the blinding is seeded (TEST ONLY).
//!
//! Run through `npm run gen:insecure-keys` and `npm run gen:withdraw`.

use std::{
    fs,
    path::{Path, PathBuf},
};

use ark_bls12_381::{Bls12_381, Fr};
use ark_groth16::Proof;
use ark_std::rand::{SeedableRng, rngs::StdRng};
use common::ext_data::ExtData;
use common::merkle::MerkleTree;
use common::note::{Network, TonAddress};
use common::ton_cell::{PoolParams, parse_boc, pool_address};
use common::vectors::fake_note;
use serde_json::json;
use withdraw::{PrivateInputs, PublicInputs, prove, verify};

#[path = "export_util/mod.rs"]
mod export_util;
use export_util::{addr, fr_bytes, hex, point_bytes, push_addr, raw};

/// Tree depth of the test pool (working assumption, spec #6).
const DEPTH: usize = 20;
/// FAKE notes deposited, in order, by the Acton test (same as `merkle_depth20` vectors).
const DEPOSITS: u8 = 8;

/// Parameters of the canonical test pool (spec §10).
const POOL: PoolParams =
    PoolParams { denomination: 10_000_000_000, depth: DEPTH as u8, history_size: 30, levels_per_step: 4 };

/// Expected outcome of a case on the canonical test pool (read by the Tolk test).
#[derive(Clone, Copy)]
enum Kind {
    /// All checks pass.
    Valid = 0,
    /// Bound to another pool (different denomination, hence address): fails in `verify`.
    OtherPool = 1,
    /// Bound to mainnet's global id while the test network is testnet: fails in `verify`.
    OtherNetwork = 2,
    /// Passes every check, but spends the same note as case 0 (other recipient, relayer, fee
    /// and proof bytes): the second spend of a note, for the race tests.
    SameNote = 3,
    /// Valid for the duplicate-commitment tree (`Tree::Duplicate`), not the canonical one.
    DuplicateLeaf = 4,
}

/// Which deposits the proof's tree holds (the Acton test deposits the same sequence).
#[derive(Clone, Copy)]
enum Tree {
    /// FAKE notes 0..8 (the `merkle_depth20` vectors).
    Canonical,
    /// FAKE notes 0, 1, 0: the commitment of note 0 deposited twice (spec §11).
    Duplicate,
}

struct Case {
    kind: Kind,
    note: u8,
    /// Leaf index the proof opens (the note's commitment must be there).
    leaf: u64,
    tree: Tree,
    /// Number of deposits after which the root is taken.
    root_after: usize,
    network: Network,
    pool: TonAddress,
    recipient: TonAddress,
    relayer: TonAddress,
    fee: u128,
}

/// Only with the feature `insecure-test-keys` (`npm run gen:insecure-keys`): the production path
/// (check-keys, proofs) never compiles the INSECURE setup.
#[cfg(feature = "insecure-test-keys")]
fn write_insecure_keys(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let (pk, vk) = withdraw::insecure_setup(DEPTH)?;
    let sums = withdraw::keys::write_key_set(dir, &pk, &vk, true)?;
    print!("wrote {} (INSECURE fixed-seed setup, depth {DEPTH}, tests only):\n{sums}", dir.display());
    Ok(())
}

fn write_proofs(keys_dir: &Path, out: &Path, code_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let code = parse_boc(&fs::read(code_path)?)?;
    let pool = pool_address(&code, 0, &POOL);
    let other_pool = pool_address(&code, 0, &PoolParams { denomination: 20_000_000_000, ..POOL });

    let leaves: Vec<Fr> = (0..DEPOSITS).map(|i| fake_note(i).commitment()).collect();
    let dup_leaves: Vec<Fr> = [0u8, 1, 0].iter().map(|&i| fake_note(i).commitment()).collect();
    let (pk, vk) = withdraw::keys::read_key_set(keys_dir)?;
    let mut rng = StdRng::seed_from_u64(0x7e57); // proof blinding: TEST ONLY

    let cases = [
        Case {
            kind: Kind::Valid,
            note: 0,
            leaf: 0,
            tree: Tree::Canonical,
            root_after: 8,
            network: Network::Testnet,
            pool,
            recipient: addr(0, 0xaa),
            relayer: addr(0, 0xbb),
            fee: 50_000_000,
        },
        Case {
            kind: Kind::Valid, // older root, still in the history; masterchain recipient
            note: 1,
            leaf: 1,
            tree: Tree::Canonical,
            root_after: 2,
            network: Network::Testnet,
            pool,
            recipient: addr(-1, 0xcc),
            relayer: addr(-1, 0xcc),
            fee: 0,
        },
        Case {
            kind: Kind::Valid, // fee == denomination is the largest allowed fee
            note: 4,
            leaf: 4,
            tree: Tree::Canonical,
            root_after: 8,
            network: Network::Testnet,
            pool,
            recipient: addr(0, 0xaa),
            relayer: addr(0, 0xbb),
            fee: POOL.denomination,
        },
        Case {
            kind: Kind::Valid, // most expensive payouts: both destinations in the masterchain
            note: 5,
            leaf: 5,
            tree: Tree::Canonical,
            root_after: 8,
            network: Network::Testnet,
            pool,
            recipient: addr(-1, 0xdd),
            relayer: addr(-1, 0xee),
            fee: 1_000_000_000,
        },
        Case {
            kind: Kind::OtherPool,
            note: 2,
            leaf: 2,
            tree: Tree::Canonical,
            root_after: 8,
            network: Network::Testnet,
            pool: other_pool,
            recipient: addr(0, 0xaa),
            relayer: addr(0, 0xbb),
            fee: 50_000_000,
        },
        Case {
            kind: Kind::OtherNetwork,
            note: 3,
            leaf: 3,
            tree: Tree::Canonical,
            root_after: 8,
            network: Network::Mainnet,
            pool,
            recipient: addr(0, 0xaa),
            relayer: addr(0, 0xbb),
            fee: 50_000_000,
        },
        Case {
            kind: Kind::SameNote, // note 0 again, as case 0, with other bound fields
            note: 0,
            leaf: 0,
            tree: Tree::Canonical,
            root_after: 8,
            network: Network::Testnet,
            pool,
            recipient: addr(0, 0x22),
            relayer: addr(0, 0x11),
            fee: 200_000_000,
        },
        Case {
            kind: Kind::DuplicateLeaf, // note 0 through its first copy (leaf 0)
            note: 0,
            leaf: 0,
            tree: Tree::Duplicate,
            root_after: 3,
            network: Network::Testnet,
            pool,
            recipient: addr(0, 0xaa),
            relayer: addr(0, 0xbb),
            fee: 50_000_000,
        },
        Case {
            kind: Kind::DuplicateLeaf, // note 0 through its second copy (leaf 2)
            note: 0,
            leaf: 2,
            tree: Tree::Duplicate,
            root_after: 3,
            network: Network::Testnet,
            pool,
            recipient: addr(0, 0x33),
            relayer: addr(0, 0x44),
            fee: 50_000_000,
        },
    ];

    let mut bin = vec![1u8]; // format version
    bin.extend_from_slice(&code.hash());
    push_addr(&mut bin, &pool);
    bin.push(cases.len() as u8);
    let mut json_cases = Vec::new();
    for c in &cases {
        let all = match c.tree {
            Tree::Canonical => &leaves,
            Tree::Duplicate => &dup_leaves,
        };
        let tree = MerkleTree::from_leaves(DEPTH, &all[..c.root_after])?;
        let note = fake_note(c.note);
        let ext = ExtData::new(c.network, c.pool, c.recipient, c.relayer, c.fee)?;
        let public =
            PublicInputs { root: tree.root(), nullifier_hash: note.nullifier_hash(), ext_data_hash: ext.hash() };
        let private = PrivateInputs { nullifier: note.nullifier(), secret: note.secret(), path: tree.path(c.leaf)? };
        let proof: Proof<Bls12_381> = prove(&pk, DEPTH, public, private, &mut rng)?;
        if !verify(&vk, &public, &proof)? {
            return Err("generated proof does not verify natively".into());
        }
        let (a, b, cc) = (point_bytes(&proof.a)?, point_bytes(&proof.b)?, point_bytes(&proof.c)?);
        bin.push(c.kind as u8);
        bin.extend_from_slice(&a);
        bin.extend_from_slice(&b);
        bin.extend_from_slice(&cc);
        bin.extend_from_slice(&fr_bytes(&public.root));
        bin.extend_from_slice(&fr_bytes(&public.nullifier_hash));
        push_addr(&mut bin, &c.recipient);
        push_addr(&mut bin, &c.relayer);
        bin.extend_from_slice(&c.fee.to_be_bytes());
        json_cases.push(json!({
            "kind": c.kind as u8,
            "note": format!("fake_note({})", c.note),
            "leaf": c.leaf,
            "tree": match c.tree { Tree::Canonical => "fake_note(0..8)", Tree::Duplicate => "fake_note(0), fake_note(1), fake_note(0)" },
            "root_after_deposits": c.root_after,
            "network_global_id": c.network.global_id(),
            "bound_pool": raw(&c.pool),
            "pi_a": hex(&a), "pi_b": hex(&b), "pi_c": hex(&cc),
            "root": hex(&fr_bytes(&public.root)),
            "nullifier_hash": hex(&fr_bytes(&public.nullifier_hash)),
            "ext_data_hash": hex(&fr_bytes(&public.ext_data_hash)),
            "recipient": raw(&c.recipient),
            "relayer": raw(&c.relayer),
            "fee": c.fee.to_string(),
        }));
    }
    let doc = json!({
        "warning": "FAKE notes and seeded proof blinding. Test data only.",
        "keys": keys_dir.file_name().and_then(|n| n.to_str()).unwrap_or(""),
        "pool_code_hash": hex(&code.hash()),
        "pool": raw(&pool),
        "pool_params": {
            "denomination": POOL.denomination.to_string(),
            "depth": POOL.depth, "history_size": POOL.history_size,
            "levels_per_step": POOL.levels_per_step,
        },
        "cases": json_cases,
    });
    fs::write(out.join("withdraw_proofs.json"), serde_json::to_string_pretty(&doc)? + "\n")?;
    fs::write(out.join("withdraw_proofs.bin"), bin)?;
    println!("wrote {}/withdraw_proofs.{{json,bin}} for pool {}", out.display(), raw(&pool));
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let usage =
        "usage: withdraw-export insecure-keys <dir> | check-keys <dir> | proofs <keys_dir> <out_dir> <pool_code.boc>";
    let mut args = std::env::args().skip(1);
    let cmd = args.next().ok_or(usage)?;
    match cmd.as_str() {
        #[cfg(feature = "insecure-test-keys")]
        "insecure-keys" => write_insecure_keys(Path::new(&args.next().ok_or(usage)?)),
        #[cfg(not(feature = "insecure-test-keys"))]
        "insecure-keys" => Err("built without the feature insecure-test-keys (npm run gen:insecure-keys)".into()),
        "check-keys" => {
            let dir: PathBuf = args.next().ok_or(usage)?.into();
            withdraw::keys::read_key_set(&dir)?;
            println!("{}: matches keys.sha256, the verification key is the proving key's", dir.display());
            Ok(())
        }
        "proofs" => {
            let keys: PathBuf = args.next().ok_or(usage)?.into();
            let out: PathBuf = args.next().ok_or(usage)?.into();
            fs::create_dir_all(&out)?;
            write_proofs(&keys, &out, Path::new(&args.next().ok_or(usage)?))
        }
        _ => Err(usage.into()),
    }
}
