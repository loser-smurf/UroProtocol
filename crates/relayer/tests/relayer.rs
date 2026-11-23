//! Relayer checks (13.6, threat model RL1-RL5, RL10) with real proofs (INSECURE test key, FAKE
//! notes), a fake chain and a sender that only records. "Not sent" = the sender saw nothing.

use std::sync::{Arc, Mutex};

use ark_bls12_381::Fr;
use cli::pool::canonical_address;
use common::field::to_be_bytes;
use common::messages::{ProofBytes, parse_withdraw, withdraw_body};
use common::note::{NoteEnvelope, TonAddress};
use common::ton_address::{base64_encode, to_raw};
use common::ton_cell::{nullifier_address, nullifier_code, parse_boc, serialize_boc};
use relayer::{ChainView, Relayer, Sender};

const PK: &[u8] = include_bytes!("../../../circuits/withdraw/artifacts/withdraw_pk.bin");
const DENOMINATION: u128 = 1_000_000_000;
const MIN: u128 = 43_146_672;
/// This pool's relayer fee (0.3 %, at least 0.05 TON: 0.05 TON for 1 TON).
const FEE: u128 = cli::pool::relayer_fee(DENOMINATION);

fn pool() -> TonAddress {
    canonical_address(DENOMINATION)
}
fn addr(b: u8) -> TonAddress {
    TonAddress { workchain: 0, hash: [b; 32] }
}
fn relayer_addr() -> TonAddress {
    addr(0xee)
}

#[derive(Default)]
struct World {
    roots: Vec<Fr>,
    nullifiers: Vec<TonAddress>,
    down: bool,
    sent: Vec<(u128, Vec<u8>)>,
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<World>>);

impl ChainView for Shared {
    fn is_known_root(&self, root: &Fr) -> Result<bool, String> {
        let w = self.0.lock().unwrap();
        if w.down {
            return Err("down".into());
        }
        Ok(w.roots.contains(root))
    }
    fn nullifier_exists(&self, a: &TonAddress) -> Result<bool, String> {
        Ok(self.0.lock().unwrap().nullifiers.contains(a))
    }
    fn withdraw_min_value(&self) -> Result<u128, String> {
        Ok(MIN)
    }
}

impl Sender for Shared {
    fn send(&self, amount: u128, body: &[u8]) -> Result<(), String> {
        self.0.lock().unwrap().sent.push((amount, body.to_vec()));
        Ok(())
    }
}

struct Case {
    world: Shared,
    relayer: Relayer,
    note: String,
    leaves: Vec<Fr>,
}

fn case(max_checks: usize) -> Case {
    let note = prover::generate_note(&to_raw(&pool()), DENOMINATION).unwrap().to_string();
    let c = NoteEnvelope::parse(&note).unwrap().note.commitment();
    let leaves = vec![Fr::from(11u64), c, Fr::from(13u64)];
    let world = Shared::default();
    world.0.lock().unwrap().roots.push(prover::build_tree(&leaves).unwrap().root());
    let key = prover::load_proving_key(PK).unwrap();
    let relayer =
        Relayer::new(pool(), relayer_addr(), FEE, key, Box::new(world.clone()), Box::new(world.clone()), max_checks);
    Case { world, relayer, note, leaves }
}

fn proof_body(c: &Case, recipient: TonAddress, relayer: TonAddress, fee: u128) -> Vec<u8> {
    let key = prover::load_proving_key(PK).unwrap();
    prover::prove(&key, &c.note, &c.leaves, &to_raw(&recipient), &to_raw(&relayer), fee).unwrap().body_boc
}

fn b64(boc: &[u8]) -> String {
    base64_encode(boc, false)
}

/// The same proof points with other ext fields (what a MITM or a cheating client would send).
fn edited(boc: &[u8], recipient: TonAddress, relayer: TonAddress, fee: u128) -> Vec<u8> {
    let w = parse_withdraw(&parse_boc(boc).unwrap()).unwrap();
    let proof = ProofBytes { a: w.a, b: w.b, c: w.c };
    serialize_boc(&withdraw_body(&proof, &w.root, &w.nullifier_hash, &recipient, &relayer, fee))
}

fn nothing_sent(c: &Case) {
    assert!(c.world.0.lock().unwrap().sent.is_empty(), "something was sent");
}

#[test]
fn a_valid_withdrawal_is_sent_once() {
    let c = case(4);
    let body = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    c.relayer.relay(&b64(&body)).unwrap();
    {
        let w = c.world.0.lock().unwrap();
        assert_eq!(w.sent.len(), 1);
        assert_eq!(w.sent[0].0, MIN);
        assert_eq!(w.sent[0].1, body);
    }
    // The same body again, and a fresh (re-randomized) proof of the same note: refused while
    // the first is in flight (RL4).
    assert_eq!(c.relayer.relay(&b64(&body)).unwrap_err().status, 409);
    let other = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    assert_ne!(other, body);
    assert_eq!(c.relayer.relay(&b64(&other)).unwrap_err().status, 409);
    assert_eq!(c.world.0.lock().unwrap().sent.len(), 1);
    // RL10: one published fee.
    let info: serde_json::Value = serde_json::from_str(&c.relayer.info()).unwrap();
    assert_eq!(info["fee"], "50000000");
    assert_eq!(info["relayer"], to_raw(&relayer_addr()));
}

#[test]
fn substituted_recipient_fee_or_relayer_is_never_sent() {
    let c = case(4);
    let body = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    // RL1: another recipient with the same proof.
    let e = c.relayer.relay(&b64(&edited(&body, addr(0xb2), relayer_addr(), FEE))).unwrap_err();
    assert!(e.reason.contains("does not verify"), "{e:?}");
    // RL1: a proof made for fee 0.04 TON, presented with this relayer's fee.
    let cheap = proof_body(&c, addr(0xa1), relayer_addr(), 40_000_000);
    let e = c.relayer.relay(&b64(&edited(&cheap, addr(0xa1), relayer_addr(), FEE))).unwrap_err();
    assert!(e.reason.contains("does not verify"), "{e:?}");
    // RL2: an honest proof with another fee, or for another relayer.
    assert!(c.relayer.relay(&b64(&cheap)).unwrap_err().reason.contains("fee"));
    let elsewhere = proof_body(&c, addr(0xa1), addr(0xcc), FEE);
    assert!(c.relayer.relay(&b64(&elsewhere)).unwrap_err().reason.contains("not for this relayer"));
    let e = c.relayer.relay(&b64(&edited(&elsewhere, addr(0xa1), relayer_addr(), FEE))).unwrap_err();
    assert!(e.reason.contains("does not verify"), "{e:?}");
    nothing_sent(&c);
}

#[test]
fn spent_nullifier_or_unknown_root_is_never_sent() {
    let c = case(4);
    let body = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    let h = parse_withdraw(&parse_boc(&body).unwrap()).unwrap().nullifier_hash;
    let nullifier = nullifier_address(&nullifier_code(), &pool(), &to_be_bytes(&h));
    // RL3: spent (its nullifier account exists).
    c.world.0.lock().unwrap().nullifiers.push(nullifier);
    assert_eq!(c.relayer.relay(&b64(&body)).unwrap_err().status, 409);
    c.world.0.lock().unwrap().nullifiers.clear();
    // RL3: the root is not (or no longer) in the pool's history.
    c.world.0.lock().unwrap().roots.clear();
    assert_eq!(c.relayer.relay(&b64(&body)).unwrap_err().status, 409);
    // The chain cannot be asked: fail closed.
    c.world.0.lock().unwrap().down = true;
    assert_eq!(c.relayer.relay(&b64(&body)).unwrap_err().status, 503);
    nothing_sent(&c);
}

#[test]
fn malformed_requests_are_refused() {
    let c = case(4);
    for bad in ["not base64!", "AAAA", &b64(&serialize_boc(&common::messages::deposit_body(&Fr::from(1u64))))] {
        assert_eq!(c.relayer.relay(bad).unwrap_err().status, 400, "{bad}");
    }
    // Well-formed body, but the points are not curve points.
    let junk = serialize_boc(&withdraw_body(
        &ProofBytes { a: [1; 48], b: [2; 96], c: [3; 48] },
        &Fr::from(1u64),
        &Fr::from(2u64),
        &addr(0xa1),
        &relayer_addr(),
        FEE,
    ));
    assert_eq!(c.relayer.relay(&b64(&junk)).unwrap_err().status, 400);
    nothing_sent(&c);
}

fn start(r: Relayer) -> String {
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    std_listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", std_listener.local_addr().unwrap());
    let r = Arc::new(r);
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_io().build().unwrap();
        rt.block_on(async move {
            relayer::serve(tokio::net::TcpListener::from_std(std_listener).unwrap(), r).await.unwrap();
        });
    });
    url
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).build().into()
}

#[test]
fn http_surface() {
    let c = case(4);
    let body = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    let world = c.world.clone();
    let url = start(c.relayer);
    let a = agent();
    let mut info = a.get(format!("{url}/v1/info")).call().unwrap();
    assert_eq!(info.status().as_u16(), 200);
    assert!(info.body_mut().read_to_string().unwrap().contains("50000000"));
    let post = |payload: String| {
        let mut r =
            a.post(format!("{url}/v1/withdraw")).header("Content-Type", "application/json").send(payload).unwrap();
        (r.status().as_u16(), r.body_mut().read_to_string().unwrap_or_default())
    };
    assert_eq!(post("not json".into()).0, 400);
    assert_eq!(post(format!("{{\"body\":\"{}\"}}", "A".repeat(5000))).0, 413);
    assert_eq!(post(format!("{{\"body\":\"{}\"}}", b64(&body))).0, 202);
    let (status, text) = post(format!("{{\"body\":\"{}\"}}", b64(&body)));
    assert_eq!(status, 409);
    assert!(!text.contains(&b64(&body)[..40]), "the answer echoes the request");
    assert_eq!(a.get(format!("{url}/v1/withdraw")).call().unwrap().status().as_u16(), 405);
    // CORS for the web client on another origin: preflight and the header on answers.
    let pre = a.options(format!("{url}/v1/withdraw")).call().unwrap();
    assert_eq!(pre.status().as_u16(), 204);
    assert_eq!(pre.headers()["access-control-allow-origin"], "*");
    assert_eq!(a.get(format!("{url}/v1/info")).call().unwrap().headers()["access-control-allow-origin"], "*");
    assert_eq!(a.get(format!("{url}/v1/admin")).call().unwrap().status().as_u16(), 404);
    assert_eq!(world.0.lock().unwrap().sent.len(), 1);

    // No free check slot: 503 before anything is parsed (RL5).
    let busy = case(0);
    let url = start(busy.relayer);
    let mut r = a.post(format!("{url}/v1/withdraw")).send(format!("{{\"body\":\"{}\"}}", b64(&body))).unwrap();
    assert_eq!(r.status().as_u16(), 503);
    let _ = r.body_mut().read_to_string();
}

#[test]
fn the_cli_client_talks_to_the_relayer() {
    let c = case(4);
    let body = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    let world = c.world.clone();
    let url = start(c.relayer);
    let t = cli::relayer_client::terms(&url).unwrap();
    assert_eq!((t.pool, t.relayer, t.fee), (pool(), relayer_addr(), FEE));
    cli::relayer_client::submit(&url, &body).unwrap();
    let e = cli::relayer_client::submit(&url, &body).unwrap_err();
    assert!(e.0.contains("409") && e.0.contains("already"), "{e}");
    assert_eq!(world.0.lock().unwrap().sent.len(), 1);
}
