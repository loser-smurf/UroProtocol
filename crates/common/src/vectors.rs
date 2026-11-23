//! Shared test vectors: the reference that the circuit, the contract and the client are
//! checked against.
//!
//! Each vector set is written twice from the same in-memory data: as JSON (Rust tests,
//! humans) and as a binary companion (Acton tests, which cannot parse JSON). Layouts
//! are documented on [`poseidon_bin`] and [`merkle_bin`]. All notes in the vectors are
//! FAKE, deterministic, and must never hold funds.

use ark_bls12_381::Fr;
use ark_ff::{AdditiveGroup, Field, PrimeField};
use serde::Serialize;

use crate::ext_data::{EXT_DATA_LEN, ExtData};
use crate::field::{push_hex, to_be_bytes, to_hex};
use crate::merkle::{IncrementalMerkleTree, MAX_DEPTH, MerkleTree, ZERO_LEAF, zeros};
use crate::note::{MAX_COINS, Network, Note, SECRET_LEN, TonAddress};
use crate::poseidon::{self, Domain};

/// Version of both the JSON schema and the binary layout.
pub const FORMAT_VERSION: u8 = 1;

/// Depth of the committed Merkle vectors. Small so the tree can be filled completely.
/// Pending spec.md #6; the production depth gets its own vector file.
pub const VECTOR_DEPTH: usize = 4;
/// Root history size of the committed Merkle vectors (smaller than the number of
/// deposits, so eviction is covered). Pending spec.md #6.
pub const VECTOR_ROOT_HISTORY: usize = 5;

/// Depth of the second Merkle vector set (a candidate production depth, spec.md #6).
pub const DEEP_VECTOR_DEPTH: usize = 20;
/// Root history of the deep vectors (Tornado's value; spec.md #6 pending).
pub const DEEP_VECTOR_ROOT_HISTORY: usize = 30;
/// Number of insertions in the deep vectors.
pub const DEEP_VECTOR_COUNT: u64 = 8;

const FAKE_WARNING: &str = "FAKE deterministic test data. Never deposit funds with these notes.";

fn hex_vec(v: &[Fr]) -> Vec<String> {
    v.iter().map(to_hex).collect()
}

/// Poseidon parameters and input/output pairs.
#[derive(Serialize)]
pub struct PoseidonVectors {
    format_version: u8,
    description: &'static str,
    field_modulus: String,
    width: usize,
    rate: usize,
    capacity: usize,
    alpha: u64,
    full_rounds: usize,
    partial_rounds: usize,
    /// Per round, `width` constants.
    round_constants: Vec<Vec<String>>,
    /// Row-major; `new[i] = sum_j mds[i][j] * state[j]`.
    mds: Vec<Vec<String>>,
    domains: Vec<DomainEntry>,
    permutation: Vec<PermutationVector>,
    hashes: Vec<HashVector>,
}

#[derive(Serialize)]
struct DomainEntry {
    name: &'static str,
    tag: u8,
}

#[derive(Serialize)]
struct PermutationVector {
    input: Vec<String>,
    output: Vec<String>,
}

#[derive(Serialize)]
struct HashVector {
    domain: &'static str,
    tag: u8,
    a: String,
    b: String,
    output: String,
}

fn domain_name(d: Domain) -> &'static str {
    match d {
        Domain::Commitment => "commitment",
        Domain::Nullifier => "nullifier",
        Domain::Node => "node",
    }
}

/// Inputs used for permutation and hash vectors: boundaries plus fixed pseudo-random values.
fn sample_inputs() -> Vec<(Fr, Fr)> {
    let r_minus_1 = -Fr::ONE;
    let two_248_minus_1 = Fr::from(2u64).pow([248]) - Fr::ONE;
    let mut out = vec![
        (Fr::ZERO, Fr::ZERO),
        (Fr::ONE, Fr::from(2u64)),
        (r_minus_1, r_minus_1),
        (two_248_minus_1, two_248_minus_1),
        (Fr::ONE, Fr::ZERO),
        (Fr::ZERO, Fr::ONE),
    ];
    // Deterministic "random-looking" values: chained hashes of a counter.
    let mut x = Fr::from(0x5eed_u64);
    for _ in 0..4 {
        let a = poseidon::permute([x, Fr::ZERO, Fr::ZERO])[1];
        let b = poseidon::permute([a, Fr::ZERO, Fr::ZERO])[1];
        out.push((a, b));
        x = b;
    }
    out
}

/// Builds the Poseidon vector set.
pub fn poseidon_vectors() -> PoseidonVectors {
    let c = poseidon::config();
    let modulus = Fr::MODULUS;
    let mut permutation = vec![PermutationVector {
        // The authors' reference test vector.
        input: hex_vec(&[Fr::ZERO, Fr::ONE, Fr::from(2u64)]),
        output: hex_vec(&poseidon::permute([Fr::ZERO, Fr::ONE, Fr::from(2u64)])),
    }];
    let r_minus_1 = -Fr::ONE;
    let state = [r_minus_1, r_minus_1, r_minus_1];
    permutation.push(PermutationVector { input: hex_vec(&state), output: hex_vec(&poseidon::permute(state)) });

    let mut hashes = Vec::new();
    for d in Domain::ALL {
        for (a, b) in sample_inputs() {
            // The nullifier hash always has b = 0; only that form is part of the protocol.
            let b = if d == Domain::Nullifier { Fr::ZERO } else { b };
            if d == Domain::Nullifier && hashes.iter().any(|h: &HashVector| h.tag == d as u8 && h.a == to_hex(&a)) {
                continue;
            }
            hashes.push(HashVector {
                domain: domain_name(d),
                tag: d as u8,
                a: to_hex(&a),
                b: to_hex(&b),
                output: to_hex(&poseidon::hash(d, a, b)),
            });
        }
    }

    PoseidonVectors {
        format_version: FORMAT_VERSION,
        description: "Poseidon over BLS12-381 Fr, t=3, x^5, R_F=8, R_P=57. H_d(a,b) = Poseidon([d,a,b])[1].",
        field_modulus: {
            let mut s = String::from("0x");
            crate::field::push_hex(&mut s, &ark_ff::BigInteger::to_bytes_be(&modulus));
            s
        },
        width: poseidon::WIDTH,
        rate: c.rate,
        capacity: c.capacity,
        alpha: c.alpha,
        full_rounds: c.full_rounds,
        partial_rounds: c.partial_rounds,
        round_constants: c.ark.iter().map(|r| hex_vec(r)).collect(),
        mds: c.mds.iter().map(|r| hex_vec(r)).collect(),
        domains: Domain::ALL.iter().map(|d| DomainEntry { name: domain_name(*d), tag: *d as u8 }).collect(),
        permutation,
        hashes,
    }
}

/// Merkle tree vectors: a sequence of deposits with the state after each one.
#[derive(Serialize)]
pub struct MerkleVectors {
    format_version: u8,
    description: &'static str,
    warning: &'static str,
    depth: usize,
    root_history_size: usize,
    capacity: u64,
    zero_leaf: String,
    /// `zeros[h]`, `h = 0..=depth`.
    zeros: Vec<String>,
    /// `zeros[h]` up to [`MAX_DEPTH`], for implementations with other depths.
    zeros_max_depth: Vec<String>,
    initial_root: String,
    deposits: Vec<DepositVector>,
    /// Paths of every leaf against the final root.
    final_root: String,
    final_paths: Vec<PathVector>,
}

#[derive(Serialize)]
struct DepositVector {
    index: u64,
    /// FAKE note values (field elements of the 31-byte values).
    nullifier: String,
    secret: String,
    commitment: String,
    nullifier_hash: String,
    root_after: String,
    filled_subtrees_after: Vec<String>,
    /// Path of this leaf against `root_after`.
    path: PathVector,
    /// Roots accepted after this deposit (oldest first).
    known_roots_after: Vec<String>,
}

#[derive(Serialize)]
struct PathVector {
    index: u64,
    siblings: Vec<String>,
    /// Leaf level first; `true` = node is a right child.
    bits: Vec<bool>,
}

impl PathVector {
    fn new(p: &crate::merkle::MerklePath) -> Self {
        PathVector { index: p.index, siblings: hex_vec(&p.siblings), bits: p.bits() }
    }
}

/// FAKE deterministic note number `i`. Test data only.
pub fn fake_note(i: u8) -> Note {
    let mut nullifier = [0u8; SECRET_LEN];
    let mut secret = [0u8; SECRET_LEN];
    // Readable marker bytes plus the counter; never zero.
    nullifier[0] = 0xfa;
    nullifier[1] = 0x4e;
    nullifier[SECRET_LEN - 1] = i;
    secret[0] = 0x5e;
    secret[1] = 0xc7;
    secret[SECRET_LEN - 1] = i;
    Note::from_bytes(nullifier, secret).expect("fake note is non-zero")
}

fn known_roots(tree: &IncrementalMerkleTree) -> Vec<Fr> {
    let (ring, current) = tree.root_history();
    let n = ring.len();
    (1..=n).filter_map(|k| ring[(current + k) % n]).collect()
}

/// Builds the Merkle vector set: fills a tree of `depth` completely.
pub fn merkle_vectors(depth: usize, root_history_size: usize) -> MerkleVectors {
    merkle_vectors_prefix(depth, root_history_size, 1u64 << depth)
}

/// Like [`merkle_vectors`] but inserts only the first `count` leaves (for deep trees).
pub fn merkle_vectors_prefix(depth: usize, root_history_size: usize, count: u64) -> MerkleVectors {
    let mut tree = IncrementalMerkleTree::new(depth, root_history_size).expect("valid params");
    let capacity = 1u64 << depth;
    assert!(count <= capacity && count <= 256, "vector notes are numbered by u8");
    let initial_root = tree.root();
    let mut leaves = Vec::new();
    let mut deposits = Vec::new();

    for i in 0..count {
        let note = fake_note(i as u8);
        let commitment = note.commitment();
        let index = tree.insert(commitment).expect("tree not full");
        leaves.push(commitment);
        let full = MerkleTree::from_leaves(depth, &leaves).expect("fits");
        assert_eq!(full.root(), tree.root(), "incremental and full trees disagree");
        let path = full.path(index).expect("leaf exists");
        assert!(path.verify(commitment, tree.root(), depth));
        deposits.push(DepositVector {
            index,
            nullifier: to_hex(&note.nullifier()),
            secret: to_hex(&note.secret()),
            commitment: to_hex(&commitment),
            nullifier_hash: to_hex(&note.nullifier_hash()),
            root_after: to_hex(&tree.root()),
            filled_subtrees_after: hex_vec(tree.filled_subtrees()),
            path: PathVector::new(&path),
            known_roots_after: hex_vec(&known_roots(&tree)),
        });
    }
    if count == capacity {
        assert!(tree.insert(Fr::ONE).is_err(), "tree must be full");
    }

    let full = MerkleTree::from_leaves(depth, &leaves).expect("fits");
    let final_paths = (0..count).map(|i| PathVector::new(&full.path(i).expect("leaf exists"))).collect();

    MerkleVectors {
        format_version: FORMAT_VERSION,
        description: "Incremental Merkle tree, node = H_3(left, right), filled left to right until full.",
        warning: FAKE_WARNING,
        depth,
        root_history_size,
        capacity,
        zero_leaf: to_hex(&ZERO_LEAF),
        zeros: hex_vec(tree.zeros()),
        zeros_max_depth: hex_vec(&zeros(MAX_DEPTH).expect("valid depth")),
        initial_root: to_hex(&initial_root),
        deposits,
        final_root: to_hex(&full.root()),
        final_paths,
    }
}

/// Pretty JSON with a trailing newline (Prettier-compatible layout is not guaranteed;
/// the files are excluded from Prettier and checked byte-for-byte by tests instead).
pub fn to_json<T: Serialize>(v: &T) -> String {
    serde_json::to_string_pretty(v).expect("vectors serialize") + "\n"
}

struct Bin(Vec<u8>);

impl Bin {
    fn u8(&mut self, v: usize) {
        self.0.push(u8::try_from(v).expect("fits in u8"));
    }
    fn fr(&mut self, x: &Fr) {
        self.0.extend_from_slice(&to_be_bytes(x));
    }
    fn hex(&mut self, s: &str) {
        self.fr(&crate::field::from_hex(s).expect("vectors hold canonical hex"));
    }
    fn hexes(&mut self, v: &[String]) {
        v.iter().for_each(|s| self.hex(s));
    }
}

/// Binary companion of [`poseidon_vectors`]. All field elements are 256-bit big-endian.
///
/// ```text
/// u8 format_version | u8 width | u8 full_rounds | u8 partial_rounds
/// F[(full + partial) * width] round_constants   (round by round)
/// F[width * width]            mds               (row-major)
/// u8 n_perm,  n_perm  * { F[width] input, F[width] output }
/// u8 n_hash,  n_hash  * { u8 tag, F a, F b, F output }
/// ```
pub fn poseidon_bin(v: &PoseidonVectors) -> Vec<u8> {
    let mut b = Bin(Vec::new());
    b.u8(v.format_version.into());
    b.u8(v.width);
    b.u8(v.full_rounds);
    b.u8(v.partial_rounds);
    v.round_constants.iter().for_each(|r| b.hexes(r));
    v.mds.iter().for_each(|r| b.hexes(r));
    b.u8(v.permutation.len());
    for p in &v.permutation {
        b.hexes(&p.input);
        b.hexes(&p.output);
    }
    b.u8(v.hashes.len());
    for h in &v.hashes {
        b.u8(h.tag.into());
        b.hex(&h.a);
        b.hex(&h.b);
        b.hex(&h.output);
    }
    b.0
}

/// Binary companion of [`merkle_vectors`]. All field elements are 256-bit big-endian.
///
/// ```text
/// u8 format_version | u8 depth | u8 root_history_size | u16 n_deposits
/// F initial_root
/// F[depth + 1] zeros
/// n_deposits * { F nullifier, F secret, F commitment, F nullifier_hash, F root_after,
///                F[depth] filled_subtrees_after, F[depth] path_siblings }
/// F final_root
/// n_deposits * F[depth] final_path_siblings
/// ```
/// Leaf index = position in the list; path bits are the index bits, leaf level first.
pub fn merkle_bin(v: &MerkleVectors) -> Vec<u8> {
    let mut b = Bin(Vec::new());
    b.u8(v.format_version.into());
    b.u8(v.depth);
    b.u8(v.root_history_size);
    let n = u16::try_from(v.deposits.len()).expect("fits in u16");
    b.0.extend_from_slice(&n.to_be_bytes());
    b.hex(&v.initial_root);
    b.hexes(&v.zeros);
    for d in &v.deposits {
        for s in [&d.nullifier, &d.secret, &d.commitment, &d.nullifier_hash, &d.root_after] {
            b.hex(s);
        }
        b.hexes(&d.filled_subtrees_after);
        b.hexes(&d.path.siblings);
    }
    b.hex(&v.final_root);
    v.final_paths.iter().for_each(|p| b.hexes(&p.siblings));
    b.0
}

/// Output files, as `(file name, contents)`, in the order they are written.
pub fn all_files() -> Vec<(String, Vec<u8>)> {
    let p = poseidon_vectors();
    let m = merkle_vectors(VECTOR_DEPTH, VECTOR_ROOT_HISTORY);
    let e = ext_data_vectors();
    let n = nullifier_address_vectors();
    let deep = merkle_vectors_prefix(DEEP_VECTOR_DEPTH, DEEP_VECTOR_ROOT_HISTORY, DEEP_VECTOR_COUNT);
    let merkle_name = format!("merkle_depth{VECTOR_DEPTH}");
    vec![
        ("poseidon.json".into(), to_json(&p).into_bytes()),
        ("poseidon.bin".into(), poseidon_bin(&p)),
        (format!("{merkle_name}.json"), to_json(&m).into_bytes()),
        (format!("{merkle_name}.bin"), merkle_bin(&m)),
        (format!("merkle_depth{DEEP_VECTOR_DEPTH}.json"), to_json(&deep).into_bytes()),
        (format!("merkle_depth{DEEP_VECTOR_DEPTH}.bin"), merkle_bin(&deep)),
        ("ext_data.json".into(), to_json(&e).into_bytes()),
        ("ext_data.bin".into(), ext_data_bin(&e)),
        ("nullifier_address.json".into(), to_json(&n).into_bytes()),
        ("nullifier_address.bin".into(), nullifier_address_bin(&n)),
    ]
}

/// Nullifier contract addresses (spec §13): code hash of the committed nullifier code and,
/// per case, the pool, the nullifier hash and the expected address.
#[derive(Serialize)]
pub struct NullifierAddressVectors {
    format_version: u8,
    description: &'static str,
    /// Representation hash of `vectors/nullifier_code.boc`, computed by `ton_cell`.
    code_hash: String,
    cases: Vec<NullifierAddressCase>,
}

#[derive(Serialize)]
struct NullifierAddressCase {
    pool: String,
    nullifier_hash: String,
    address: String,
}

/// Builds the nullifier address vectors: both workchains, boundary nullifier hashes.
pub fn nullifier_address_vectors() -> NullifierAddressVectors {
    use crate::ton_cell::{nullifier_address, nullifier_code};
    let code = nullifier_code();
    let mut seq = [0u8; 32];
    for (i, b) in seq.iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(7).wrapping_add(3);
    }
    let r_minus_1: [u8; 32] = to_be_bytes(&(Fr::ZERO - Fr::ONE));
    let mut one = [0u8; 32];
    one[31] = 1;
    let pools = [
        TonAddress { workchain: 0, hash: [0x11; 32] },
        TonAddress { workchain: 0, hash: seq },
        TonAddress { workchain: -1, hash: [0xff; 32] },
        TonAddress { workchain: 0, hash: [0x00; 32] },
    ];
    let hashes = [[0u8; 32], one, r_minus_1, seq];
    let mut cases = Vec::new();
    for pool in &pools {
        for nh in &hashes {
            let a = nullifier_address(&code, pool, nh);
            let mut nullifier_hash = String::from("0x");
            push_hex(&mut nullifier_hash, nh);
            cases.push(NullifierAddressCase { pool: raw_addr(pool), nullifier_hash, address: raw_addr(&a) });
        }
    }
    let mut code_hash = String::from("0x");
    push_hex(&mut code_hash, &code.hash());
    NullifierAddressVectors {
        format_version: FORMAT_VERSION,
        description: "address = workchain(pool) : hash(StateInit{code: nullifier_code.boc, data: pool | nullifierHash:uint256 | spent:0}).",
        code_hash,
        cases,
    }
}

/// Binary companion of [`nullifier_address_vectors`].
///
/// ```text
/// u8 format_version | u8[32] code_hash | u8 n
/// n * { i8 pool_wc, u8[32] pool_hash, u8[32] nullifier_hash, i8 addr_wc, u8[32] addr_hash }
/// ```
pub fn nullifier_address_bin(v: &NullifierAddressVectors) -> Vec<u8> {
    use crate::ton_cell::{nullifier_address, nullifier_code};
    let code = nullifier_code();
    let mut b = Bin(Vec::new());
    b.u8(v.format_version.into());
    b.0.extend_from_slice(&code.hash());
    b.u8(v.cases.len());
    for c in &v.cases {
        let pool = parse_raw_addr(&c.pool);
        let mut nh = [0u8; 32];
        crate::field::decode_hex(c.nullifier_hash.trim_start_matches("0x"), &mut nh).expect("own hex");
        let a = nullifier_address(&code, &pool, &nh);
        assert_eq!(raw_addr(&a), c.address, "binary and JSON vectors agree");
        b.0.push(pool.workchain as u8);
        b.0.extend_from_slice(&pool.hash);
        b.0.extend_from_slice(&nh);
        b.0.push(a.workchain as u8);
        b.0.extend_from_slice(&a.hash);
    }
    b.0
}

fn parse_raw_addr(s: &str) -> TonAddress {
    let (wc, hex) = s.split_once(':').expect("raw address");
    let mut hash = [0u8; 32];
    crate::field::decode_hex(hex, &mut hash).expect("own hex");
    TonAddress { workchain: wc.parse().expect("own workchain"), hash }
}

/// `extDataHash` vectors: encodings and their hashes.
#[derive(Serialize)]
pub struct ExtDataVectors {
    format_version: u8,
    description: &'static str,
    cases: Vec<ExtDataCase>,
}

#[derive(Serialize)]
struct ExtDataCase {
    network_global_id: i32,
    pool: String,
    recipient: String,
    relayer: String,
    fee: String,
    /// The 123-byte encoding as hex (no `0x`).
    encoding: String,
    /// `SHA-256(encoding) >> 8`.
    hash: String,
}

fn raw_addr(a: &TonAddress) -> String {
    let mut s = format!("{}:", a.workchain);
    push_hex(&mut s, &a.hash);
    s
}

/// Builds the `extDataHash` vector set: boundary values for every field.
pub fn ext_data_vectors() -> ExtDataVectors {
    let a = |wc: i8, b: u8| TonAddress { workchain: wc, hash: [b; 32] };
    let mut counter = [0u8; 32];
    for (i, b) in counter.iter_mut().enumerate() {
        *b = i as u8;
    }
    let seq = TonAddress { workchain: 0, hash: counter };
    let inputs = [
        (Network::Testnet, a(0, 0x11), a(0, 0x22), a(0, 0x33), 0),
        (Network::Testnet, a(0, 0x11), a(0, 0x22), a(0, 0x33), 1),
        (Network::Testnet, a(0, 0x11), a(0, 0x33), a(0, 0x22), 1), // swapped recipient/relayer
        (Network::Mainnet, a(0, 0x11), a(0, 0x22), a(0, 0x33), 0),
        (Network::Testnet, a(-1, 0xff), a(-1, 0x00), a(0, 0xff), MAX_COINS),
        (Network::Testnet, seq, seq, seq, 1_000_000_000),
    ];
    let cases = inputs
        .into_iter()
        .map(|(net, pool, recipient, relayer, fee)| {
            let d = ExtData::new(net, pool, recipient, relayer, fee).expect("valid vector");
            let mut encoding = String::new();
            push_hex(&mut encoding, &d.encode());
            ExtDataCase {
                network_global_id: net.global_id(),
                pool: raw_addr(&pool),
                recipient: raw_addr(&recipient),
                relayer: raw_addr(&relayer),
                fee: fee.to_string(),
                encoding,
                hash: to_hex(&d.hash()),
            }
        })
        .collect();
    ExtDataVectors {
        format_version: FORMAT_VERSION,
        description: "extDataHash = SHA-256(encoding) >> 8; encoding = 'uwd1' | global_id i32 | pool | recipient | relayer (wc i8 + 32 bytes each) | fee u128, big-endian.",
        cases,
    }
}

/// Binary companion of [`ext_data_vectors`].
///
/// ```text
/// u8 format_version | u8 n
/// n * { u8[123] encoding, F hash }
/// ```
pub fn ext_data_bin(v: &ExtDataVectors) -> Vec<u8> {
    let mut b = Bin(Vec::new());
    b.u8(v.format_version.into());
    b.u8(v.cases.len());
    for c in &v.cases {
        let mut enc = [0u8; EXT_DATA_LEN];
        crate::field::decode_hex(&c.encoding, &mut enc).expect("own encoding");
        b.0.extend_from_slice(&enc);
        b.hex(&c.hash);
    }
    b.0
}

/// Values per cell in the generated Tolk constant chains (3 x 256 bits + 1 ref).
const PER_CELL: usize = 3;

/// Fift cell literal: values packed `PER_CELL` per cell (256-bit big-endian each), cells
/// chained through ref 0.
fn fift_chain(values: &[Fr], per_cell: usize) -> String {
    let chunks: Vec<&[Fr]> = values.chunks(per_cell).collect();
    let mut inner = String::new();
    for (i, chunk) in chunks.iter().enumerate().rev() {
        let mut hex = String::new();
        for v in *chunk {
            push_hex(&mut hex, &to_be_bytes(v));
        }
        inner = if i + 1 == chunks.len() {
            format!("<b x{{{hex}}} s, b>")
        } else {
            format!("<b x{{{hex}}} s, {inner} ref, b>")
        };
    }
    inner
}

/// Tolk source with the Poseidon constants and Merkle zeros as code-embedded cells.
/// Written to `contracts/poseidon_constants.tolk`; a test keeps it in sync.
pub fn tolk_constants() -> String {
    let c = poseidon::config();
    let modulus = Fr::MODULUS;
    let mut r_hex = String::from("0x");
    push_hex(&mut r_hex, &ark_ff::BigInteger::to_bytes_be(&modulus));
    let ark: Vec<Fr> = c.ark.iter().flatten().copied().collect();
    let mds: Vec<Fr> = c.mds.iter().flatten().copied().collect();
    let zeros = zeros(MAX_DEPTH).expect("valid depth");
    // r is read at run time from the first MDS cell so that it stays a stack value
    // (a 256-bit PUSHINT costs ~280 gas per use). r is not a field element, so it is
    // encoded here directly rather than through `fift_chain`.
    let mds_chain = format!("<b x{{{}}} s, {} ref, b>", &r_hex[2..], fift_chain(&mds, PER_CELL));
    format!(
        "// GENERATED by `npm run gen:vectors` (crates/common/src/vectors.rs, tolk_constants).\n\
         // Do not edit by hand. A Rust test fails if this file differs from the generator.\n\
         //\n\
         // Poseidon over BLS12-381 Fr: t = 3, x^5, R_F = {full}, R_P = {partial}; Merkle zeros with\n\
         // ZERO_LEAF = 0 and zeros[h + 1] = H_3(zeros[h], zeros[h]).\n\
         \n\
         const BLS_R = {r_hex}\n\
         const POSEIDON_FULL_ROUNDS = {full}\n\
         const POSEIDON_PARTIAL_ROUNDS = {partial}\n\
         const MERKLE_MAX_DEPTH = {max_depth}\n\
         \n\
         /// Round constants: one cell per round holding c0 | c1 | c2 (256 bits each),\n\
         /// the next round in ref 0. {rounds} cells.\n\
         @pure\n\
         fun poseidonRoundConstants(): cell\n    asm \"{ark} PUSHREF\"\n\
         \n\
         /// First cell: r (256 bits), ref 0: MDS matrix row-major, 3 values per cell, chained.\n\
         @pure\n\
         fun poseidonMds(): cell\n    asm \"{mds_chain} PUSHREF\"\n\
         \n\
         /// zeros[0..={max_depth}], 3 values per cell, chained through ref 0.\n\
         @pure\n\
         fun merkleZeros(): cell\n    asm \"{zeros} PUSHREF\"\n",
        full = c.full_rounds,
        partial = c.partial_rounds,
        max_depth = MAX_DEPTH,
        rounds = c.ark.len(),
        ark = fift_chain(&ark, PER_CELL),
        zeros = fift_chain(&zeros, PER_CELL),
    )
}
