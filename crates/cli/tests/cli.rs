//! CLI against a fake chain that records every request (threat model CL1-CL12).

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use ark_bls12_381::Fr;
use cli::CliError;
use cli::chain::check_indexer_url;
use cli::chain::{Chain, Msg, Num, Tx};
use cli::commands::{deposit, load_note, note_new, status, sync_cmd, withdraw};
use cli::pool::canonical_address;
use cli::snapshot::{BUNDLE_FORMAT, bundle_to_json, from_json, to_json};
use cli::sync::{History, Source, collect, sync};
use common::field::to_be_bytes;
use common::merkle::MerkleTree;
use common::messages::{SPENT_OK_OP, WITHDRAW_OP, deposit_body};
use common::note::{Network, Note, NoteEnvelope, TonAddress};
use common::ton_address::{base64_decode, to_raw};
use common::ton_cell::{Cell, CellBuilder, nullifier_address, nullifier_code, parse_boc, serialize_boc};

const DENOMINATION: u128 = 1_000_000_000;
/// What the mocked `getDepositValue` answers (about today's price at depth 20, spec §30).
const DEPOSIT_VALUE: u128 = 1_160_000_000;
const MIN: u128 = 43_146_672;

fn pool() -> TonAddress {
    canonical_address(Network::Testnet, DENOMINATION)
}

fn num(v: u128) -> Num {
    let mut magnitude = [0u8; 32];
    magnitude[16..].copy_from_slice(&v.to_be_bytes());
    Num { negative: false, magnitude }
}

fn fr_num(x: &Fr) -> Num {
    Num { negative: false, magnitude: to_be_bytes(x) }
}

fn addr(b: u8) -> TonAddress {
    TonAddress { workchain: 0, hash: [b; 32] }
}

/// A pool as the fake chain shows it.
struct Fake {
    /// The pool account the getters answer for.
    address: TonAddress,
    txs: Vec<Tx>,
    next_index: u128,
    root: Fr,
    known: Vec<Fr>,
    denomination: u128,
    deposit_value: u128,
    /// What the indexer serves (`None`: no indexer configured).
    snapshot: Option<Result<String, CliError>>,
    requests: RefCell<Vec<String>>,
}

impl Fake {
    /// Pool with these deposits, all inserted.
    fn with(commitments: &[Fr]) -> Fake {
        let mut f = Fake {
            address: pool(),
            txs: vec![],
            next_index: 0,
            root: Fr::from(0u64),
            known: vec![],
            denomination: DENOMINATION,
            deposit_value: DEPOSIT_VALUE,
            snapshot: None,
            requests: RefCell::new(vec![]),
        };
        for c in commitments {
            f.add_deposit(*c, addr(0x77), 1_000);
        }
        f.settle();
        f
    }

    fn add_deposit(&mut self, c: Fr, from: TonAddress, utime: u64) {
        let leaf = self.txs.iter().filter(|t| t.out_msgs.iter().any(|m| m.destination.is_none())).count() as u64;
        self.push_log(c, leaf, from, utime);
    }

    fn push_log(&mut self, c: Fr, leaf: u64, from: TonAddress, utime: u64) {
        let log = CellBuilder::new().bytes(&to_be_bytes(&c)).uint(leaf, 64).build().unwrap();
        let lt = self.txs.len() as u64 + 1;
        self.txs.push(Tx {
            lt,
            utime,
            in_msg: Some(Msg { source: Some(from), destination: Some(pool()), body: Some(deposit_body(&c)) }),
            out_msgs: vec![Msg { source: Some(pool()), destination: None, body: Some(log) }],
        });
    }

    fn leaves(&self) -> Vec<Fr> {
        let mut logs: Vec<(u64, Fr)> = vec![];
        for t in &self.txs {
            for m in &t.out_msgs {
                if m.destination.is_none() {
                    let mut p = m.body.as_ref().unwrap().parser();
                    let c = common::field::from_be_bytes(&p.bytes::<32>().unwrap()).unwrap();
                    logs.push((p.uint(64).unwrap() as u64, c));
                }
            }
        }
        logs.sort_by_key(|l| l.0);
        logs.into_iter().map(|l| l.1).collect()
    }

    /// Getters agree with the logged leaves.
    fn settle(&mut self) {
        let leaves = self.leaves();
        self.next_index = leaves.len() as u128;
        self.root = MerkleTree::from_leaves(20, &leaves).unwrap().root();
        self.known.push(self.root);
    }

    fn spent_ok(&mut self, nullifier_hash: Fr, from: TonAddress) {
        let payout = CellBuilder::new().build().unwrap();
        let body = CellBuilder::new()
            .uint(u64::from(SPENT_OK_OP), 32)
            .bytes(&to_be_bytes(&nullifier_hash))
            .reference(payout)
            .build()
            .unwrap();
        let lt = self.txs.len() as u64 + 1;
        self.txs.push(Tx {
            lt,
            utime: 2_000,
            in_msg: Some(Msg { source: Some(from), destination: Some(pool()), body: Some(body) }),
            out_msgs: vec![],
        });
    }
}

impl Chain for Fake {
    fn transactions(&self, account: &TonAddress) -> Result<Vec<Tx>, CliError> {
        self.requests.borrow_mut().push(format!("transactions {}", to_raw(account)));
        Ok(self.txs.clone())
    }

    fn get_method(&self, account: &TonAddress, method: &str, args: &[[u8; 32]]) -> Result<Vec<Num>, CliError> {
        // Arguments are recorded too: none may name the note (A4, CL9).
        let hex: Vec<String> = args.iter().map(|a| a.iter().map(|b| format!("{b:02x}")).collect()).collect();
        self.requests.borrow_mut().push(format!("{method}({}) {}", hex.join(","), to_raw(account)));
        if *account != self.address {
            return Err(CliError::new("no such account"));
        }
        Ok(vec![match method {
            "getDenomination" => num(self.denomination),
            "getDepositValue" => num(self.deposit_value),
            "getNextIndex" => num(self.next_index),
            "getRoot" => fr_num(&self.root),
            "getWithdrawMinValue" => num(MIN),
            "isKnownRoot" => {
                let r = common::field::from_be_bytes(&args[0]).unwrap();
                if self.known.contains(&r) { Num { negative: true, ..num(1) } } else { num(0) }
            }
            _ => panic!("unexpected get-method {method}"),
        }])
    }

    fn snapshot(&self) -> Option<Result<String, CliError>> {
        let s = self.snapshot.clone()?;
        self.requests.borrow_mut().push("snapshot".into());
        Some(s)
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let mut seed = [0u8; 8];
        getrandom::fill(&mut seed).unwrap();
        let p = std::env::temp_dir().join(format!("tonpool-test-{tag}-{}", u64::from_le_bytes(seed)));
        std::fs::create_dir(&p).unwrap();
        TempDir(p)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A fresh note file via `note new` (FAKE test note on a fake chain).
fn new_note(chain: &Fake, dir: &TempDir, name: &str) -> (PathBuf, NoteEnvelope) {
    let path = dir.file(name);
    let out = note_new(chain, &to_raw(&pool()), &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!out.contains(text.trim()), "output contains the note");
    let secret_hex = &text.trim()[text.trim().rfind('-').unwrap() + 1..];
    assert!(!out.contains(&secret_hex[..20]), "output contains secret material");
    (path.clone(), load_note(&path).unwrap())
}

/// No request (account or argument) carries the note's commitment, nullifier hash or nullifier
/// address: asking about any of them would tell the server which deposit is the user's (A4).
fn assert_names_nothing_of(chain: &Fake, env: &NoteEnvelope) {
    let hex = |x: &Fr| to_be_bytes(x).iter().map(|b| format!("{b:02x}")).collect::<String>();
    let h = env.note.nullifier_hash();
    let nullifier = to_raw(&nullifier_address(&nullifier_code(), &pool(), &to_be_bytes(&h)));
    let requests = chain.requests.borrow();
    assert!(!requests.is_empty());
    for r in requests.iter() {
        assert!(!r.contains(&hex(&env.note.commitment())), "request names the commitment: {r}");
        assert!(!r.contains(&hex(&h)), "request names the nullifier hash: {r}");
        assert!(!r.contains(&nullifier), "request names the nullifier address: {r}");
    }
}

fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

// ------------------------------------------------------------------ 9.2 note new

#[test]
fn note_new_writes_a_private_new_file() {
    let chain = Fake::with(&[]);
    let dir = TempDir::new("new");
    let (path, env) = new_note(&chain, &dir, "a.note");
    assert_eq!(mode(&path), 0o600);
    assert_eq!(env.pool, pool());
    assert_eq!(env.denomination, DENOMINATION);
    assert_eq!(env.network, Network::Testnet);
    // Never overwrites, also not through a symlink.
    assert!(note_new(&chain, &to_raw(&pool()), &path).unwrap_err().0.contains("must not exist"));
    let target = dir.file("target");
    std::fs::write(&target, b"x").unwrap();
    std::os::unix::fs::symlink(&target, dir.file("link")).unwrap();
    assert!(note_new(&chain, &to_raw(&pool()), &dir.file("link")).is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"x");
    // Two notes differ.
    let (_, other) = new_note(&chain, &dir, "b.note");
    assert!(!env.note.ct_eq(&other.note));
}

#[test]
fn note_new_refuses_a_non_canonical_pool() {
    let mut chain = Fake::with(&[]);
    chain.denomination = 10_000_000_000; // the address no longer matches the denomination
    let dir = TempDir::new("fake-pool");
    let err = note_new(&chain, &to_raw(&pool()), &dir.file("a.note")).unwrap_err();
    assert!(err.0.contains("not a pool this client accepts"), "{err}");
    assert!(!dir.file("a.note").exists());
    // A denomination outside the accepted list is refused even if the address matched.
    chain.denomination = 2_000_000_000;
    assert!(note_new(&chain, &to_raw(&pool()), &dir.file("a.note")).is_err());
}

#[test]
fn an_absurd_deposit_value_is_refused() {
    // spec §30: the value comes from a getter; an API answering more than the bound (or not
    // more than the denomination) is not believed.
    let dir = TempDir::new("value");
    for bad in [DENOMINATION, DENOMINATION + 500_000_001, 0] {
        let mut chain = Fake::with(&[]);
        chain.deposit_value = bad;
        assert!(note_new(&chain, &to_raw(&pool()), &dir.file("v.note")).is_err(), "{bad}");
    }
    let mut chain = Fake::with(&[]);
    chain.deposit_value = DENOMINATION + 500_000_000; // the bound itself is accepted
    assert!(note_new(&chain, &to_raw(&pool()), &dir.file("v.note")).is_ok());
}

#[test]
fn readable_or_foreign_notes_are_refused() {
    use std::os::unix::fs::PermissionsExt;
    let chain = Fake::with(&[]);
    let dir = TempDir::new("perm");
    let (path, _) = new_note(&chain, &dir, "a.note");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let err = load_note(&path).unwrap_err();
    assert!(err.0.contains("readable by other users"), "{err}");
    // A mainnet note (FAKE) is refused by this testnet client.
    let env = NoteEnvelope {
        network: Network::Mainnet,
        pool: pool(),
        denomination: DENOMINATION,
        note: Note::generate().unwrap(),
    };
    let main = dir.file("main.note");
    std::fs::write(&main, env.to_note_string().unwrap().as_bytes()).unwrap();
    std::fs::set_permissions(&main, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(load_note(&main).unwrap_err().0.contains("another network"));
    // A damaged note: one digit of the secret changed.
    let text = std::fs::read_to_string(&path).unwrap();
    let mut damaged = text.trim().to_string();
    let last = damaged.pop().unwrap();
    damaged.push(if last == '0' { '1' } else { '0' });
    let bad = dir.file("bad.note");
    std::fs::write(&bad, damaged).unwrap();
    std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o600)).unwrap();
    let err = load_note(&bad).unwrap_err();
    assert!(err.0.contains("damaged"), "{err}");
    assert!(!err.0.contains(&text.trim()[60..]), "error contains the note");
}

// ------------------------------------------------------------------ 9.3 deposit

fn link_body(out: &str) -> Cell {
    let link = out.lines().find(|l| l.starts_with("ton://transfer/")).unwrap();
    let bin = link.split("bin=").nth(1).unwrap().replace("%2B", "+").replace("%2F", "/").replace("%3D", "=");
    parse_boc(&base64_decode(&bin).unwrap()).unwrap()
}

#[test]
fn deposit_link_has_the_exact_amount_and_body() {
    let chain = Fake::with(&[Fr::from(5u64)]);
    let dir = TempDir::new("dep");
    let (path, env) = new_note(&chain, &dir, "a.note");
    let out = deposit(&chain, &path).unwrap();
    assert!(out.contains(&format!("?amount={}&bin=", DEPOSIT_VALUE)), "{out}");
    assert_eq!(link_body(&out).hash(), deposit_body(&env.note.commitment()).hash());
    assert!(out.contains("anonymity set: 1"), "{out}");
}

#[test]
fn deposit_refuses_a_note_already_in_the_pool() {
    let mut chain = Fake::with(&[]);
    let dir = TempDir::new("dup");
    let (path, env) = new_note(&chain, &dir, "a.note");
    chain.add_deposit(env.note.commitment(), addr(0x77), 1_000);
    chain.settle();
    let err = deposit(&chain, &path).unwrap_err();
    assert!(err.0.contains("already deposited"), "{err}");
}

// ------------------------------------------------------------------ 9.4 sync

#[test]
fn sync_rebuilds_and_checks_the_root() {
    let leaves: Vec<Fr> = (1..=5u64).map(Fr::from).collect();
    let chain = Fake::with(&leaves);
    let s = sync(&chain, &pool()).unwrap();
    assert_eq!(s.deposits.len(), 5);
    assert_eq!(s.completed, 5);
    assert_eq!(s.root, MerkleTree::from_leaves(20, &leaves).unwrap().root());
    assert!(sync_cmd(&chain, &to_raw(&pool())).unwrap().contains("5 deposits"));
}

#[test]
fn sync_fails_on_a_wrong_deposit_list() {
    // A leaf missing from the history.
    let mut gap = Fake::with(&[Fr::from(1u64)]);
    gap.push_log(Fr::from(3u64), 2, addr(1), 1);
    assert!(sync(&gap, &pool()).unwrap_err().0.contains("not contiguous"));
    // The same leaf index twice.
    let mut dup = Fake::with(&[Fr::from(1u64)]);
    dup.push_log(Fr::from(2u64), 0, addr(1), 1);
    assert!(sync(&dup, &pool()).unwrap_err().0.contains("not contiguous"));
    // Logs that do not give the pool's root (a leaf altered).
    let mut wrong = Fake::with(&[Fr::from(1u64), Fr::from(2u64)]);
    wrong.root = MerkleTree::from_leaves(20, &[Fr::from(1u64), Fr::from(9u64)]).unwrap().root();
    assert!(sync(&wrong, &pool()).unwrap_err().0.contains("differs"));
    // More logs than the pool can have.
    let mut extra = Fake::with(&[Fr::from(1u64), Fr::from(2u64), Fr::from(3u64)]);
    extra.next_index = 1;
    assert!(sync(&extra, &pool()).is_err());
    // An external message that is not a deposit log.
    let mut odd = Fake::with(&[Fr::from(1u64)]);
    odd.txs[0].out_msgs[0].body = Some(CellBuilder::new().uint(1, 8).build().unwrap());
    assert!(sync(&odd, &pool()).unwrap_err().0.contains("not a deposit log"));
}

#[test]
fn sync_handles_a_running_insertion_and_newer_deposits() {
    // The last deposit's insertion is still running: the pool's root is the one before it.
    let mut running = Fake::with(&[Fr::from(1u64), Fr::from(2u64)]);
    running.add_deposit(Fr::from(3u64), addr(1), 5);
    let s = sync(&running, &pool()).unwrap();
    assert_eq!((s.deposits.len(), s.completed), (3, 2));
    // Deposits arrived after the fetch: our root must be a known one.
    let mut newer = Fake::with(&[Fr::from(1u64), Fr::from(2u64)]);
    newer.next_index = 4;
    newer.root = Fr::from(12345u64);
    assert_eq!(sync(&newer, &pool()).unwrap().completed, 2);
    newer.known.clear();
    assert!(sync(&newer, &pool()).unwrap_err().0.contains("not known"));
}

// ------------------------------------------------------------------ 9.5 status

#[test]
fn status_from_the_full_history_only() {
    let mut chain = Fake::with(&[Fr::from(1u64)]);
    let dir = TempDir::new("status");
    let (path, env) = new_note(&chain, &dir, "a.note");
    assert!(status(&chain, &path).unwrap().contains("Not deposited"));
    chain.add_deposit(env.note.commitment(), addr(0x77), 1_000);
    chain.settle();
    let out = status(&chain, &path).unwrap();
    assert!(out.contains("Deposited: leaf 1") && out.contains("Spent: no"), "{out}");
    // A forged SpentOk (from any address but the nullifier's) does not count.
    let h = env.note.nullifier_hash();
    chain.spent_ok(h, addr(0x66));
    assert!(status(&chain, &path).unwrap().contains("Spent: no"));
    // The real one, from the nullifier address computed for the hash.
    let real = nullifier_address(&nullifier_code(), &pool(), &to_be_bytes(&h));
    chain.spent_ok(h, real);
    assert!(status(&chain, &path).unwrap().contains("Spent: yes"));
    // Every request was about the pool as a whole (CL9) and names nothing of the note (A4).
    for r in chain.requests.borrow().iter() {
        assert!(r.ends_with(&to_raw(&pool())), "request about something else: {r}");
        assert!(!r.contains(&to_raw(&real)));
    }
    assert_names_nothing_of(&chain, &env);
}

// ------------------------------------------------------------------ 9.6 withdraw

#[test]
fn withdraw_makes_a_bound_proof_for_the_note() {
    let mut chain = Fake::with(&[Fr::from(1u64), Fr::from(2u64)]);
    let dir = TempDir::new("wd");
    let (path, env) = new_note(&chain, &dir, "a.note");
    chain.add_deposit(env.note.commitment(), addr(0x77), 1_000);
    chain.settle();
    let recipient = addr(0xe1);
    let (out, boc) = withdraw(&chain, &path, &to_raw(&recipient), None).unwrap();
    assert!(out.contains(&format!("?amount={MIN}&bin=")), "{out}");
    assert!(out.contains("links that wallet"), "the self-withdrawal warning is missing: {out}");
    assert!(out.contains("Small anonymity set"));
    assert!(!out.contains("Less than 24 hours"), "the deposit is old: {out}");
    // The body: Withdraw, the pool's root, the note's nullifier hash, recipient = relayer, fee 0.
    let body = parse_boc(&boc).unwrap();
    assert_eq!(link_body(&out).hash(), body.hash());
    assert_eq!(serialize_boc(&body), boc);
    let mut p = body.parser();
    assert_eq!(p.uint(32).unwrap(), u128::from(WITHDRAW_OP));
    p.reference().unwrap();
    assert_eq!(p.bytes::<32>().unwrap(), to_be_bytes(&sync(&chain, &pool()).unwrap().root));
    assert_eq!(p.bytes::<32>().unwrap(), to_be_bytes(&env.note.nullifier_hash()));
    let mut ext = p.reference().unwrap().parser();
    assert_eq!(ext.address().unwrap(), recipient);
    assert_eq!(ext.address().unwrap(), recipient);
    assert_eq!(ext.uint(128).unwrap(), 0);
    // Only whole-pool requests, none naming the note.
    for r in chain.requests.borrow().iter() {
        assert!(r.ends_with(&to_raw(&pool())), "{r}");
    }
    assert_names_nothing_of(&chain, &env);
}

#[test]
fn withdraw_refuses_what_cannot_be_paid() {
    let mut chain = Fake::with(&[Fr::from(1u64)]);
    let dir = TempDir::new("wd-refuse");
    let (path, env) = new_note(&chain, &dir, "a.note");
    let recipient = to_raw(&addr(0xe1));
    assert!(withdraw(&chain, &path, &recipient, None).unwrap_err().0.contains("not deposited"));
    // Insertion still running.
    chain.add_deposit(env.note.commitment(), addr(0x77), 1_000);
    assert!(withdraw(&chain, &path, &recipient, None).unwrap_err().0.contains("still running"));
    chain.settle();
    // A relayer on plain HTTP elsewhere is refused before anything is proved or sent.
    assert!(
        withdraw(&chain, &path, &recipient, Some("http://relayer.example"))
            .unwrap_err()
            .0
            .contains("--relayer must be")
    );
    assert!(withdraw(&chain, &path, "1:00", None).is_err());
    let real = nullifier_address(&nullifier_code(), &pool(), &to_be_bytes(&env.note.nullifier_hash()));
    chain.spent_ok(env.note.nullifier_hash(), real);
    assert!(withdraw(&chain, &path, &recipient, None).unwrap_err().0.contains("already withdrawn"));
}

#[test]
fn withdraw_warns_when_the_recipient_made_the_deposit() {
    let mut chain = Fake::with(&[]);
    let dir = TempDir::new("wd-link");
    let (path, env) = new_note(&chain, &dir, "a.note");
    let depositor = addr(0x55);
    chain.add_deposit(env.note.commitment(), depositor, 1_000);
    chain.settle();
    let (out, _) = withdraw(&chain, &path, &to_raw(&depositor), None).unwrap();
    assert!(out.contains("made the deposit"), "{out}");
}

#[test]
fn withdraw_warns_about_a_recent_deposit() {
    let mut chain = Fake::with(&[]);
    let dir = TempDir::new("wd-recent");
    let (path, env) = new_note(&chain, &dir, "a.note");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    chain.add_deposit(env.note.commitment(), addr(0x77), now - 3600);
    chain.settle();
    let (out, _) = withdraw(&chain, &path, &to_raw(&addr(0xe1)), None).unwrap();
    assert!(out.contains("Less than 24 hours"), "{out}");
}

// ------------------------------------------------------------------ real testnet data

/// The testnet pool's real history from toncenter after the 9.7 cycle (public chain data, no
/// secrets): Init, three text-comment spam transfers, one deposit with its log and four
/// insertion steps, one withdrawal with its SpentOk and payouts.
#[test]
fn sync_on_the_real_testnet_history() {
    let json: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/testnet_pool_transactions.json")).unwrap();
    let mut txs: Vec<Tx> =
        json["result"].as_array().unwrap().iter().map(|t| cli::chain::parse_tx(t).unwrap()).collect();
    txs.sort_by_key(|t| t.lt);
    assert_eq!(txs.len(), 11);
    let root = Num::parse("0x6a41a81b5141fcacfd908eff0ee152d8e385d691d3a45a05eee33404c41f19c9").unwrap();
    let root = common::field::from_be_bytes(&root.magnitude).unwrap();
    // The first testnet pool (code before spec §26): its own address, not today's canonical one.
    let v1 = common::ton_address::parse_address("kQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoeOB").unwrap().address;
    let chain = Fake {
        address: v1,
        txs,
        next_index: 1,
        root,
        known: vec![root],
        denomination: DENOMINATION,
        deposit_value: DEPOSIT_VALUE,
        snapshot: None,
        requests: RefCell::new(vec![]),
    };
    let s = sync(&chain, &v1).unwrap();
    assert_eq!((s.deposits.len(), s.completed, s.spent.len()), (1, 1, 1));
    assert_eq!(s.root, root);
    // The depositor is the deployer wallet (public: it sent the deposit).
    let deployer =
        common::ton_address::parse_address("kQAn6hashDlFNWD3rgnSx0WS8VSwgbmyVhyvObze2F1Nqh9z").unwrap().address;
    assert_eq!(s.deposits[0].depositor, Some(deployer));
    // The spent hash's nullifier is the account that sent SpentOk in the real history.
    let nullifier = nullifier_address(&nullifier_code(), &v1, &to_be_bytes(&s.spent[0]));
    assert!(chain.txs.iter().any(|t| t.in_msg.as_ref().and_then(|m| m.source) == Some(nullifier)));
}

// ------------------------------------------------------------------ 11 indexer snapshot

impl Fake {
    /// The honest snapshot (an indexer bundle) of this chain's history.
    fn honest_snapshot(&self) -> String {
        bundle_to_json(&[(pool(), collect(&pool(), &self.txs).unwrap())])
    }

    fn asked_for_history(&self) -> bool {
        self.requests.borrow().iter().any(|r| r.starts_with("transactions"))
    }
}

/// A pool with three deposits and one real SpentOk.
fn pool_with_spent() -> Fake {
    let mut chain = Fake::with(&[Fr::from(1u64), Fr::from(2u64), Fr::from(3u64)]);
    let h = Fr::from(77u64);
    chain.spent_ok(h, nullifier_address(&nullifier_code(), &pool(), &to_be_bytes(&h)));
    chain
}

#[test]
fn a_matching_snapshot_replaces_the_history_download() {
    let mut chain = pool_with_spent();
    let direct = sync(&chain, &pool()).unwrap();
    chain.snapshot = Some(Ok(chain.honest_snapshot()));
    chain.requests.borrow_mut().clear();
    let s = sync(&chain, &pool()).unwrap();
    assert_eq!(s.source, Source::Indexer);
    assert_eq!((s.deposits, s.spent, s.root, s.current), (direct.deposits, direct.spent, direct.root, true));
    assert!(!chain.asked_for_history(), "the full history was downloaded anyway");
    assert!(sync_cmd(&chain, &to_raw(&pool())).unwrap().contains("from the indexer, checked"));
}

#[test]
fn a_wrong_snapshot_is_dropped_for_the_full_history() {
    // IX1, IX10, IX11: every variant falls back to the direct sync with the right lists.
    let base = pool_with_spent();
    let direct = sync(&base, &pool()).unwrap();
    let honest: serde_json::Value = serde_json::from_str(&base.honest_snapshot()).unwrap();
    let edit = |f: &dyn Fn(&mut serde_json::Value)| {
        let mut v = honest.clone();
        f(&mut v);
        v.to_string()
    };
    let r_hex = "0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001"; // r itself
    let variants: Vec<(&str, Result<String, CliError>)> = vec![
        ("missing deposit", Ok(edit(&|v| drop(v["pools"][0]["deposits"].as_array_mut().unwrap().remove(1))))),
        (
            "extra deposit",
            Ok(edit(&|v| {
                let d = v["pools"][0]["deposits"][0].clone();
                v["pools"][0]["deposits"].as_array_mut().unwrap().push(d)
            })),
        ),
        (
            "altered commitment",
            Ok(edit(&|v| v["pools"][0]["deposits"][2]["commitment"] = to_hex_value(Fr::from(9u64)))),
        ),
        ("reordered", Ok(edit(&|v| v["pools"][0]["deposits"].as_array_mut().unwrap().swap(0, 1)))),
        ("other pool", Ok(edit(&|v| v["pools"][0]["pool"] = serde_json::Value::from(to_raw(&addr(0x42)))))),
        ("format", Ok(edit(&|v| v["format"] = serde_json::Value::from("tonpool-snapshot-v0")))),
        ("unknown field", Ok(edit(&|v| v["leafOfUser"] = serde_json::Value::from(1)))),
        ("unknown pool field", Ok(edit(&|v| v["pools"][0]["leafOfUser"] = serde_json::Value::from(1)))),
        (
            "pool twice",
            Ok(edit(&|v| {
                let p = v["pools"][0].clone();
                v["pools"].as_array_mut().unwrap().push(p)
            })),
        ),
        ("pool missing", Ok(edit(&|v| v["pools"].as_array_mut().unwrap().clear()))),
        ("single-pool v1", Ok(to_json(&pool(), &collect(&pool(), &base.txs).unwrap()))),
        ("non-canonical", Ok(edit(&|v| v["pools"][0]["deposits"][0]["commitment"] = serde_json::Value::from(r_hex)))),
        (
            "spent twice",
            Ok(edit(&|v| {
                let h = v["pools"][0]["spent"][0].clone();
                v["pools"][0]["spent"].as_array_mut().unwrap().push(h)
            })),
        ),
        ("garbage", Ok("<html>".into())),
        ("unreachable", Err(CliError::new("indexer unreachable: refused"))),
    ];
    for (what, snapshot) in variants {
        let mut chain = pool_with_spent();
        chain.snapshot = Some(snapshot);
        let s = sync(&chain, &pool()).unwrap();
        assert!(matches!(s.source, Source::Direct { indexer_problem: Some(_) }), "{what}: {:?}", s.source);
        assert_eq!((&s.deposits, &s.spent, s.root), (&direct.deposits, &direct.spent, direct.root), "{what}");
        assert!(chain.asked_for_history(), "{what}");
        assert!(sync_cmd(&chain, &to_raw(&pool())).unwrap().contains("Indexer snapshot not used"), "{what}");
    }
    // The format tag is the one the parser expects.
    assert_eq!(honest["format"], BUNDLE_FORMAT);
}

fn to_hex_value(x: Fr) -> serde_json::Value {
    serde_json::Value::from(common::field::to_hex(&x))
}

#[test]
fn a_shortened_snapshot_is_never_used_for_a_proof() {
    // IX2: the indexer serves this user a list cut at a unique length. Its root is still a
    // known root of the pool, so the list "checks out", but a proof against it would single the
    // user out on chain. The snapshot is dropped; the proof uses the current root.
    let mut chain = Fake::with(&[Fr::from(1u64), Fr::from(2u64)]);
    let dir = TempDir::new("ix2");
    let (path, env) = new_note(&chain, &dir, "a.note");
    chain.add_deposit(env.note.commitment(), addr(0x77), 1_000);
    chain.settle();
    let cut = Fake::with(&[Fr::from(1u64), Fr::from(2u64)]).honest_snapshot();
    let mut cut_with_note: serde_json::Value = serde_json::from_str(&chain.honest_snapshot()).unwrap();
    chain.snapshot = Some(Ok(cut));
    let s = sync(&chain, &pool()).unwrap();
    assert_eq!(s.source, Source::Direct { indexer_problem: Some("the snapshot is behind the pool".into()) });
    let (_, boc) = withdraw(&chain, &path, &to_raw(&addr(0xe1)), None).unwrap();
    let body = parse_boc(&boc).unwrap();
    let mut p = body.parser();
    p.uint(32).unwrap();
    p.reference().unwrap();
    assert_eq!(p.bytes::<32>().unwrap(), to_be_bytes(&chain.root), "the proof is not for the current root");

    // A later deposit by someone else after the user's: a snapshot ending at the user's note
    // has a known but old root. Dropped as well.
    chain.add_deposit(Fr::from(5u64), addr(0x78), 1_000);
    chain.settle();
    cut_with_note["format"] = serde_json::Value::from(BUNDLE_FORMAT);
    chain.snapshot = Some(Ok(cut_with_note.to_string()));
    assert!(matches!(sync(&chain, &pool()).unwrap().source, Source::Direct { indexer_problem: Some(_) }));

    // The direct sync itself behind the pool (deposits after the fetch): no proof at all.
    let mut moving = Fake::with(&[Fr::from(1u64)]);
    let (path, env) = new_note(&moving, &dir, "b.note");
    moving.add_deposit(env.note.commitment(), addr(0x77), 1_000);
    moving.settle();
    moving.next_index = 3;
    moving.root = Fr::from(4242u64);
    let err = withdraw(&moving, &path, &to_raw(&addr(0xe1)), None).unwrap_err().0;
    assert!(err.contains("run the command again"), "{err}");
}

#[test]
fn a_snapshot_marking_the_note_spent_is_rechecked() {
    // IX3: an indexer that lists the user's nullifier hash as spent cannot block the
    // withdrawal: the claim is checked against the pool's full history.
    let mut chain = Fake::with(&[Fr::from(1u64)]);
    let dir = TempDir::new("ix3");
    let (path, env) = new_note(&chain, &dir, "a.note");
    chain.add_deposit(env.note.commitment(), addr(0x77), 1_000);
    chain.settle();
    let mut history = collect(&pool(), &chain.txs).unwrap();
    history.spent.push(env.note.nullifier_hash());
    chain.snapshot = Some(Ok(bundle_to_json(&[(pool(), history)])));
    assert_eq!(sync(&chain, &pool()).unwrap().source, Source::Indexer);
    assert!(status(&chain, &path).unwrap().contains("Spent: no"));
    assert!(withdraw(&chain, &path, &to_raw(&addr(0xe1)), None).is_ok());
    // Really spent: both agree, refused.
    let real = nullifier_address(&nullifier_code(), &pool(), &to_be_bytes(&env.note.nullifier_hash()));
    chain.spent_ok(env.note.nullifier_hash(), real);
    let err = withdraw(&chain, &path, &to_raw(&addr(0xe1)), None).unwrap_err().0;
    assert!(err.contains("already withdrawn"), "{err}");
    // Requests: the snapshot and whole-pool ones only.
    for r in chain.requests.borrow().iter() {
        assert!(r == "snapshot" || r.ends_with(&to_raw(&pool())), "{r}");
    }
}

#[test]
fn snapshot_round_trip_and_strict_parsing() {
    let chain = pool_with_spent();
    let history: History = collect(&pool(), &chain.txs).unwrap();
    let json = to_json(&pool(), &history);
    assert_eq!(from_json(&json, &pool()).unwrap(), history);
    assert!(from_json(&json, &addr(1)).unwrap_err().0.contains("another pool"));
    // Field elements are written canonically (0x + 64 lowercase hex).
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let c = v["deposits"][0]["commitment"].as_str().unwrap();
    assert!(c.len() == 66 && c == c.to_lowercase());
    // The snapshot holds nothing beyond the public lists.
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["deposits", "format", "pool", "spent"]);
}

#[test]
fn indexer_url_must_not_leak_on_the_network() {
    // IX12.
    for ok in [
        "https://indexer.example",
        "https://indexer.example:8443/base/",
        "http://127.0.0.1:8787",
        "http://localhost:1",
        "http://[::1]:8787",
    ] {
        assert!(check_indexer_url(ok).is_ok(), "{ok}");
    }
    for bad in [
        "http://indexer.example",
        "http://localhost.evil.example",
        "http://127.0.0.1.evil.example:80",
        "http://user@127.0.0.1",
        "ftp://127.0.0.1",
        "https://",
        "https://x/?leaf=1",
        "indexer.example",
        "",
    ] {
        assert!(check_indexer_url(bad).is_err(), "{bad}");
    }
}

#[test]
fn relayer_terms_are_parsed_strictly() {
    use cli::relayer_client::parse_terms;
    let other = cli::pool::canonical_address(Network::Testnet, 10_000_000_000);
    let good = format!(
        r#"{{"network":"testnet","relayer":"{}","pools":[{{"pool":"{}","fee":"50000000"}},{{"pool":"{}","fee":"60000000"}}]}}"#,
        to_raw(&addr(0xee)),
        to_raw(&pool()),
        to_raw(&other),
    );
    let t = parse_terms(&good, &pool()).unwrap();
    assert_eq!((t.pool, t.relayer, t.fee), (pool(), addr(0xee), 50_000_000));
    assert_eq!(parse_terms(&good, &other).unwrap().fee, 60_000_000);
    // A pool the relayer does not list.
    assert!(parse_terms(&good, &addr(0x01)).unwrap_err().0.contains("does not serve this pool"));
    let twice = good.replace(&to_raw(&other), &to_raw(&pool()));
    for bad in [
        good.replace("testnet", "mainnet"),
        good.replace("50000000", "-1"),
        good.replace("60000000", "5e7"), // a bad entry of another pool rejects all of it
        good.replace(&to_raw(&addr(0xee)), "nope"),
        good.replace(&to_raw(&other), "nope"),
        good.replace("\"pools\"", "\"pool\""),
        twice,
        format!(
            r#"{{"network":"testnet","relayer":"{}","pools":[{{"pool":"{}","fee":"{}"}}]}}"#,
            to_raw(&addr(0xee)),
            to_raw(&pool()),
            "9".repeat(40)
        ),
        "[]".to_string(),
    ] {
        assert!(parse_terms(&bad, &pool()).is_err(), "{bad}");
    }
}

#[test]
fn only_the_pools_relayer_fee_is_accepted() {
    // spec §30: the withdraw minimum + 15 % rounded up to 0.01 TON, the same for every pool;
    // anything else (more or less) is refused.
    use cli::relayer_client::{RelayerTerms, accept_terms};
    const TODAY: u128 = 43_146_672;
    let t = |pool: TonAddress, fee: u128| RelayerTerms { pool, relayer: addr(0xee), fee };
    assert!(accept_terms(&t(pool(), 50_000_000), &pool(), DENOMINATION, TODAY).is_ok());
    for fee in [50_000_001, 49_999_999, 0, DENOMINATION] {
        assert!(accept_terms(&t(pool(), fee), &pool(), DENOMINATION, TODAY).is_err(), "{fee}");
    }
    assert!(accept_terms(&t(addr(0x01), 50_000_000), &pool(), DENOMINATION, TODAY).is_err());
    // The 100 TON pool: the same 0.05 TON (the old 0.3 % share is refused now).
    let big = cli::pool::canonical_address(Network::Testnet, 100_000_000_000);
    assert!(accept_terms(&t(big, 50_000_000), &big, 100_000_000_000, TODAY).is_ok());
    assert!(accept_terms(&t(big, 300_000_000), &big, 100_000_000_000, TODAY).is_err());
}

#[test]
fn relayer_fee_follows_the_pools_minimum() {
    use cli::relayer_client::{RelayerTerms, accept_terms};
    let t = |fee: u128| RelayerTerms { pool: pool(), relayer: addr(0xee), fee };
    // Gas 20 % dearer: the minimum is 0.0518 TON, the fee 0.06 TON; the old 0.05 is refused.
    let dearer = 43_146_672 * 12 / 10;
    assert!(accept_terms(&t(60_000_000), &pool(), DENOMINATION, dearer).is_ok());
    assert!(accept_terms(&t(50_000_000), &pool(), DENOMINATION, dearer).is_err());
    // A minimum the RPC server made up is refused whatever the relayer asks (RL12).
    for bad in [0, cli::pool::MAX_WITHDRAW_MIN + 1, u128::MAX] {
        for fee in [50_000_000, 230_000_000, DENOMINATION] {
            assert!(accept_terms(&t(fee), &pool(), DENOMINATION, bad).is_err(), "{bad} {fee}");
        }
    }
}

#[test]
fn a_note_for_a_deprecated_pool_is_refused_with_its_reason() {
    // spec §1b: earlier pools (INSECURE setup) are named as such, before any request is made.
    let chain = Fake::with(&[Fr::from(1u64)]);
    let dir = TempDir::new("deprecated");
    for d in cli::pool::DEPRECATED_POOLS {
        let pool = common::ton_address::parse_address(d.address).unwrap().address;
        if cli::pool::deprecated_pool(Network::Testnet, &pool).is_none() {
            continue; // v2.1 while its keys are still this build's: canonical, not deprecated
        }
        let note = prover::generate_note(Network::Testnet, d.address, DENOMINATION).unwrap();
        let path = dir.file("old.note");
        std::fs::write(&path, note.as_bytes()).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
        let before = chain.requests.borrow().len();
        for e in [
            status(&chain, &path).unwrap_err().0,
            deposit(&chain, &path).unwrap_err().0,
            withdraw(&chain, &path, &to_raw(&addr(0xe1)), None).unwrap_err().0,
        ] {
            assert!(
                e.contains("deprecated pool") && e.contains("INSECURE") && e.contains("deposits are closed"),
                "{e}"
            );
        }
        assert_eq!(chain.requests.borrow().len(), before, "a deprecated pool was asked about");
    }
}
