//! Relayer checks (13.6, threat model RL1-RL5, RL10, RL12, RL13) with real proofs (INSECURE test key, FAKE
//! notes), a fake chain and a sender that only records. "Not sent" = the sender saw nothing.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ark_bls12_381::Fr;
use cli::pool::canonical_address;
use common::field::to_be_bytes;
use common::messages::{ProofBytes, parse_withdraw, withdraw_body};
use common::note::{Network, NoteEnvelope, TonAddress};
use common::ton_address::{base64_encode, to_raw};
use common::ton_cell::{nullifier_address, nullifier_code, parse_boc, serialize_boc};
use relayer::{ChainView, PoolSetup, Relayer, Sender};

const PK: &[u8] = prover::TESTNET_PROVING_KEY;
const DENOMINATION: u128 = 1_000_000_000;
const MIN: u128 = 43_146_672;
/// This pool's relayer fee at today's prices (the minimum + 15 % rounded up to
/// 0.01 TON: 0.05 TON for 1 TON).
const FEE: u128 = cli::pool::relayer_fee(DENOMINATION, MIN).unwrap();

fn pool() -> TonAddress {
    canonical_address(Network::Testnet, DENOMINATION)
}
fn addr(b: u8) -> TonAddress {
    TonAddress { workchain: 0, hash: [b; 32] }
}
fn relayer_addr() -> TonAddress {
    addr(0xee)
}
/// The pool as a request names it.
fn p() -> String {
    to_raw(&pool())
}
/// The 1 TON pool served with this chain view.
fn one_pool(chain: &Shared) -> Vec<PoolSetup> {
    vec![PoolSetup { pool: pool(), denomination: DENOMINATION, chain: Box::new(chain.clone()) }]
}

#[derive(Default)]
struct World {
    roots: Vec<Fr>,
    nullifiers: Vec<TonAddress>,
    down: bool,
    /// `getWithdrawMinValue`; 0 means today's [`MIN`].
    min: u128,
    sent: Vec<(u128, Vec<u8>)>,
    /// The denomination each send named (the script sends to that canonical pool).
    sent_to: Vec<u128>,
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
        let w = self.0.lock().unwrap();
        if w.down {
            return Err("down".into());
        }
        Ok(if w.min == 0 { MIN } else { w.min })
    }
}

impl Sender for Shared {
    fn send(&self, denomination: u128, amount: u128, body: &[u8]) -> Result<(), String> {
        let mut w = self.0.lock().unwrap();
        w.sent_to.push(denomination);
        w.sent.push((amount, body.to_vec()));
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
    let note = prover::generate_note(Network::Testnet, &to_raw(&pool()), DENOMINATION).unwrap().to_string();
    let c = NoteEnvelope::parse(&note).unwrap().note.commitment();
    let leaves = vec![Fr::from(11u64), c, Fr::from(13u64)];
    let world = Shared::default();
    world.0.lock().unwrap().roots.push(prover::build_tree(&leaves).unwrap().root());
    let key = prover::load_proving_key(Network::Testnet, PK).unwrap();
    let relayer = Relayer::new(relayer_addr(), key, one_pool(&world), Box::new(world.clone()), max_checks);
    Case { world, relayer, note, leaves }
}

fn proof_body(c: &Case, recipient: TonAddress, relayer: TonAddress, fee: u128) -> Vec<u8> {
    let key = prover::load_proving_key(Network::Testnet, PK).unwrap();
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
    c.relayer.relay(&p(), &b64(&body)).unwrap();
    {
        let w = c.world.0.lock().unwrap();
        assert_eq!(w.sent.len(), 1);
        assert_eq!(w.sent[0].0, MIN);
        assert_eq!(w.sent[0].1, body);
    }
    // The same body again, and a fresh (re-randomized) proof of the same note: refused while
    // the first is in flight (RL4).
    assert_eq!(c.relayer.relay(&p(), &b64(&body)).unwrap_err().status, 409);
    let other = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    assert_ne!(other, body);
    assert_eq!(c.relayer.relay(&p(), &b64(&other)).unwrap_err().status, 409);
    assert_eq!(c.world.0.lock().unwrap().sent.len(), 1);
    // RL10: one published fee.
    let info: serde_json::Value = serde_json::from_str(&c.relayer.info().unwrap()).unwrap();
    assert_eq!(info["pools"][0]["fee"], "50000000");
    assert_eq!(info["relayer"], to_raw(&relayer_addr()));
}

#[test]
fn substituted_recipient_fee_or_relayer_is_never_sent() {
    let c = case(4);
    let body = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    // RL1: another recipient with the same proof.
    let e = c.relayer.relay(&p(), &b64(&edited(&body, addr(0xb2), relayer_addr(), FEE))).unwrap_err();
    assert!(e.reason.contains("does not verify"), "{e:?}");
    // RL1: a proof made for fee 0.04 TON, presented with this relayer's fee.
    let cheap = proof_body(&c, addr(0xa1), relayer_addr(), 40_000_000);
    let e = c.relayer.relay(&p(), &b64(&edited(&cheap, addr(0xa1), relayer_addr(), FEE))).unwrap_err();
    assert!(e.reason.contains("does not verify"), "{e:?}");
    // RL2: an honest proof with another fee, or for another relayer.
    assert!(c.relayer.relay(&p(), &b64(&cheap)).unwrap_err().reason.contains("fee"));
    let elsewhere = proof_body(&c, addr(0xa1), addr(0xcc), FEE);
    assert!(c.relayer.relay(&p(), &b64(&elsewhere)).unwrap_err().reason.contains("not for this relayer"));
    let e = c.relayer.relay(&p(), &b64(&edited(&elsewhere, addr(0xa1), relayer_addr(), FEE))).unwrap_err();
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
    assert_eq!(c.relayer.relay(&p(), &b64(&body)).unwrap_err().status, 409);
    c.world.0.lock().unwrap().nullifiers.clear();
    // RL3: the root is not (or no longer) in the pool's history.
    c.world.0.lock().unwrap().roots.clear();
    assert_eq!(c.relayer.relay(&p(), &b64(&body)).unwrap_err().status, 409);
    // The chain cannot be asked: fail closed.
    c.world.0.lock().unwrap().down = true;
    assert_eq!(c.relayer.relay(&p(), &b64(&body)).unwrap_err().status, 503);
    nothing_sent(&c);
}

#[test]
fn malformed_requests_are_refused() {
    let c = case(4);
    for bad in ["not base64!", "AAAA", &b64(&serialize_boc(&common::messages::deposit_body(&Fr::from(1u64))))] {
        assert_eq!(c.relayer.relay(&p(), bad).unwrap_err().status, 400, "{bad}");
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
    assert_eq!(c.relayer.relay(&p(), &b64(&junk)).unwrap_err().status, 400);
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
    assert_eq!(post(format!("{{\"pool\":\"{}\",\"body\":\"{}\"}}", p(), "A".repeat(5000))).0, 413);
    assert_eq!(post(format!("{{\"pool\":\"{}\",\"body\":\"{}\"}}", p(), b64(&body))).0, 202);
    let (status, text) = post(format!("{{\"pool\":\"{}\",\"body\":\"{}\"}}", p(), b64(&body)));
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
    let mut r = a
        .post(format!("{url}/v1/withdraw"))
        .send(format!("{{\"pool\":\"{}\",\"body\":\"{}\"}}", p(), b64(&body)))
        .unwrap();
    assert_eq!(r.status().as_u16(), 503);
    let _ = r.body_mut().read_to_string();
}

#[test]
fn the_cli_client_talks_to_the_relayer() {
    let c = case(4);
    let body = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    let world = c.world.clone();
    let url = start(c.relayer);
    let t = cli::relayer_client::terms(&url, &pool()).unwrap();
    assert_eq!((t.pool, t.relayer, t.fee), (pool(), relayer_addr(), FEE));
    cli::relayer_client::submit(&url, &pool(), &body).unwrap();
    let e = cli::relayer_client::submit(&url, &pool(), &body).unwrap_err();
    assert!(e.0.contains("409") && e.0.contains("sent a few minutes ago"), "{e}");
    assert_eq!(world.0.lock().unwrap().sent.len(), 1);
}

#[test]
fn a_note_the_pool_refused_can_be_sent_again_after_the_wait() {
    // RL13: the first send reached the pool, which refused it (prices rose, say): no nullifier
    // account appears. After the wait the same note goes through again, re-checked in full.
    let mut c = case(4);
    // Long enough that checking a proof under a loaded test run never outlasts it.
    c.relayer = c.relayer.with_retry_after(Duration::from_millis(1500));
    let body = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    c.relayer.relay(&p(), &b64(&body)).unwrap();
    assert_eq!(c.relayer.relay(&p(), &b64(&body)).unwrap_err().status, 409); // within the wait
    std::thread::sleep(Duration::from_millis(1600));
    c.relayer.relay(&p(), &b64(&body)).unwrap();
    assert_eq!(c.world.0.lock().unwrap().sent.len(), 2);
    // Once the nullifier account exists (the note is spent), never again, whatever the wait.
    let h = parse_withdraw(&parse_boc(&body).unwrap()).unwrap().nullifier_hash;
    c.world.0.lock().unwrap().nullifiers.push(nullifier_address(&nullifier_code(), &pool(), &to_be_bytes(&h)));
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(c.relayer.relay(&p(), &b64(&body)).unwrap_err().status, 409);
    // And a root that left the history after the first send is not sent again either.
    c.world.0.lock().unwrap().nullifiers.clear();
    c.world.0.lock().unwrap().roots.clear();
    assert_eq!(c.relayer.relay(&p(), &b64(&body)).unwrap_err().status, 409);
    assert_eq!(c.world.0.lock().unwrap().sent.len(), 2);
}

#[test]
fn the_default_wait_is_ten_minutes() {
    assert_eq!(relayer::RETRY_AFTER, Duration::from_secs(600));
    // A failed send frees the note at once (the network never took it).
    struct Failing;
    impl Sender for Failing {
        fn send(&self, _: u128, _: u128, _: &[u8]) -> Result<(), String> {
            Err("no".into())
        }
    }
    let c = case(4);
    let key = prover::load_proving_key(Network::Testnet, PK).unwrap();
    let r = Relayer::new(relayer_addr(), key, one_pool(&c.world), Box::new(Failing), 4);
    let body = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    assert_eq!(r.relay(&p(), &b64(&body)).unwrap_err().status, 502);
    assert_eq!(r.relay(&p(), &b64(&body)).unwrap_err().status, 502); // not 409: not locked
}

#[test]
fn the_fee_follows_the_pools_minimum() {
    // Gas 20 % dearer: the minimum is 0.0518 TON, so the fee is 0.06 TON (spec §30).
    let c = case(4);
    let dearer = MIN * 12 / 10;
    c.world.0.lock().unwrap().min = dearer;
    let info: serde_json::Value = serde_json::from_str(&c.relayer.info().unwrap()).unwrap();
    assert_eq!(info["pools"][0]["fee"], "60000000");
    // A proof made for the old fee is refused with a hint to fetch the terms again.
    let old = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    let e = c.relayer.relay(&p(), &b64(&old)).unwrap_err();
    assert!(e.status == 409 && e.reason.contains("today's prices"), "{e:?}");
    nothing_sent(&c);
    // One for the new fee is sent, with the new minimum attached.
    let new = proof_body(&c, addr(0xa1), relayer_addr(), 60_000_000);
    c.relayer.relay(&p(), &b64(&new)).unwrap();
    assert_eq!(c.world.0.lock().unwrap().sent[0].0, dearer);
}

#[test]
fn the_fee_check_reads_the_minimum_fresh_while_info_is_cached() {
    let c = case(4);
    assert!(c.relayer.info().unwrap().contains("\"50000000\""));
    c.world.0.lock().unwrap().min = MIN * 12 / 10;
    // Info within FEE_CACHE: still the old fee (no RPC call per info request).
    assert!(c.relayer.info().unwrap().contains("\"50000000\""));
    // The withdrawal itself is checked against the fresh minimum.
    let old = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    assert_eq!(c.relayer.relay(&p(), &b64(&old)).unwrap_err().status, 409);
    nothing_sent(&c);
    // And the fresh read refreshed the cached fee.
    assert!(c.relayer.info().unwrap().contains("\"60000000\""));
}

#[test]
fn a_minimum_out_of_range_stops_the_relayer() {
    // RL12: a lying RPC server cannot push the fee up; the relayer refuses to work instead.
    for bad in [cli::pool::MAX_WITHDRAW_MIN + 1, u128::MAX] {
        let c = case(4);
        c.world.0.lock().unwrap().min = bad;
        assert_eq!(c.relayer.info().unwrap_err().status, 503);
        for fee in [FEE, 230_000_000, DENOMINATION] {
            let body = proof_body(&c, addr(0xa1), relayer_addr(), fee);
            assert_eq!(c.relayer.relay(&p(), &b64(&body)).unwrap_err().status, 503, "{fee}");
        }
        nothing_sent(&c);
    }
    // The chain is down: no info, no send.
    let c = case(4);
    c.world.0.lock().unwrap().down = true;
    assert_eq!(c.relayer.info().unwrap_err().status, 503);
}

// ------------------------------------------------------------------ send queue (RL14-RL17)

/// A sender that holds every send until opened, and records how many ran at once.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<GateState>, std::sync::Condvar)>);

#[derive(Default)]
struct GateState {
    open: bool,
    active: usize,
    max_active: usize,
    started: usize,
    sent: Vec<Vec<u8>>,
}

impl Sender for Gate {
    fn send(&self, _: u128, _: u128, body: &[u8]) -> Result<(), String> {
        let (m, cv) = &*self.0;
        let mut g = m.lock().unwrap();
        g.active += 1;
        g.started += 1;
        g.max_active = g.max_active.max(g.active);
        cv.notify_all();
        while !g.open {
            g = cv.wait(g).unwrap();
        }
        g.sent.push(body.to_vec());
        g.active -= 1;
        cv.notify_all();
        Ok(())
    }
}

impl Gate {
    fn open(&self) {
        let (m, cv) = &*self.0;
        m.lock().unwrap().open = true;
        cv.notify_all();
    }
    /// Waits until `n` sends have started.
    fn wait_started(&self, n: usize) {
        let (m, cv) = &*self.0;
        let mut g = m.lock().unwrap();
        while g.started < n {
            g = cv.wait_timeout(g, Duration::from_secs(30)).unwrap().0;
        }
    }
    fn state<T>(&self, f: impl FnOnce(&GateState) -> T) -> T {
        f(&self.0.0.lock().unwrap())
    }
}

/// `n` FAKE notes in one tree, a relayer with this queue length and a gated sender.
struct Queue {
    world: Shared,
    gate: Gate,
    url: String,
    bodies: Vec<Vec<u8>>,
}

fn queue(n: usize, queue_len: usize) -> Queue {
    let notes: Vec<String> = (0..n)
        .map(|_| prover::generate_note(Network::Testnet, &to_raw(&pool()), DENOMINATION).unwrap().to_string())
        .collect();
    let leaves: Vec<Fr> = notes.iter().map(|n| NoteEnvelope::parse(n).unwrap().note.commitment()).collect();
    let world = Shared::default();
    world.0.lock().unwrap().roots.push(prover::build_tree(&leaves).unwrap().root());
    let key = prover::load_proving_key(Network::Testnet, PK).unwrap();
    let bodies = notes
        .iter()
        .map(|n| prover::prove(&key, n, &leaves, &to_raw(&addr(0xa1)), &to_raw(&relayer_addr()), FEE).unwrap().body_boc)
        .collect();
    let gate = Gate::default();
    let relayer =
        Relayer::new(relayer_addr(), key, one_pool(&world), Box::new(gate.clone()), 4).with_queue_len(queue_len);
    Queue { world, gate, url: start(relayer), bodies }
}

/// Status, `Retry-After` and body of an answer; `Err` if the client gave up.
type Answer = Result<(u16, Option<String>, String), String>;

/// Posts in a thread. `timeout`: the client gives up.
fn post_async(url: &str, body: &[u8], timeout: Option<Duration>) -> std::thread::JoinHandle<Answer> {
    let url = format!("{url}/v1/withdraw");
    let payload = format!("{{\"pool\":\"{}\",\"body\":\"{}\"}}", p(), b64(body));
    std::thread::spawn(move || {
        let a: ureq::Agent =
            ureq::Agent::config_builder().http_status_as_error(false).timeout_global(timeout).build().into();
        let mut r = a.post(&url).send(payload).map_err(|e| e.to_string())?;
        let retry = r.headers().get("retry-after").map(|v| v.to_str().unwrap().to_string());
        Ok((r.status().as_u16(), retry, r.body_mut().read_to_string().unwrap_or_default()))
    })
}

/// Lets the server take a request that was just sent (no observable "queued" state).
fn settle() {
    std::thread::sleep(Duration::from_millis(300));
}

#[test]
fn the_queue_sends_in_order_one_at_a_time_and_a_full_queue_answers_503() {
    let q = queue(3, 2);
    let a = post_async(&q.url, &q.bodies[0], None);
    q.gate.wait_started(1);
    let b = post_async(&q.url, &q.bodies[1], None);
    settle();
    // The queue (A sending, B waiting) is full: C is told at once, with a time to come back.
    let (status, retry, _) = post_async(&q.url, &q.bodies[2], None).join().unwrap().unwrap();
    assert_eq!((status, retry.as_deref()), (503, Some("30")));
    // B again (also as other proof bytes would be: the key is the nullifier hash) while queued.
    let (status, _, text) = post_async(&q.url, &q.bodies[1], None).join().unwrap().unwrap();
    assert_eq!(status, 503, "{text}"); // the queue is full before the duplicate check
    q.gate.open();
    assert_eq!(a.join().unwrap().unwrap().0, 202);
    assert_eq!(b.join().unwrap().unwrap().0, 202);
    q.gate.state(|g| {
        assert_eq!(g.sent, vec![q.bodies[0].clone(), q.bodies[1].clone()], "not in arrival order");
        assert_eq!(g.max_active, 1, "two sends at once");
    });
}

#[test]
fn a_note_waiting_in_the_queue_is_not_queued_twice() {
    let q = queue(2, 3);
    let a = post_async(&q.url, &q.bodies[0], None);
    q.gate.wait_started(1);
    let b = post_async(&q.url, &q.bodies[1], None);
    settle();
    let (status, _, text) = post_async(&q.url, &q.bodies[1], None).join().unwrap().unwrap();
    assert_eq!(status, 409);
    assert!(text.contains("already waiting"), "{text}");
    // The note being sent right now is refused as well (already sent or queued).
    assert_eq!(post_async(&q.url, &q.bodies[0], None).join().unwrap().unwrap().0, 409);
    q.gate.open();
    assert_eq!((a.join().unwrap().unwrap().0, b.join().unwrap().unwrap().0), (202, 202));
    assert_eq!(q.gate.state(|g| g.sent.len()), 2);
}

#[test]
fn a_check_that_went_stale_in_the_queue_is_not_sent() {
    // RL15: B passed every check on arrival; while it waited the root left the history.
    let q = queue(2, 2);
    let a = post_async(&q.url, &q.bodies[0], None);
    q.gate.wait_started(1);
    let b = post_async(&q.url, &q.bodies[1], None);
    settle();
    q.world.0.lock().unwrap().roots.clear();
    q.gate.open();
    assert_eq!(a.join().unwrap().unwrap().0, 202);
    let (status, _, text) = b.join().unwrap().unwrap();
    assert_eq!(status, 409);
    assert!(text.contains("root"), "{text}");
    assert_eq!(q.gate.state(|g| g.sent.clone()), vec![q.bodies[0].clone()]);

    // The same for a note spent meanwhile (by another relayer or by the user).
    let q = queue(2, 2);
    let a = post_async(&q.url, &q.bodies[0], None);
    q.gate.wait_started(1);
    let b = post_async(&q.url, &q.bodies[1], None);
    settle();
    let w = parse_withdraw(&parse_boc(&q.bodies[1]).unwrap()).unwrap();
    let spent = nullifier_address(&nullifier_code(), &pool(), &to_be_bytes(&w.nullifier_hash));
    q.world.0.lock().unwrap().nullifiers.push(spent);
    q.gate.open();
    assert_eq!(a.join().unwrap().unwrap().0, 202);
    assert_eq!(b.join().unwrap().unwrap().0, 409);
    assert_eq!(q.gate.state(|g| g.sent.len()), 1);
}

#[test]
fn a_client_that_leaves_the_queue_frees_its_place_and_is_not_sent() {
    // RL17. A is sending; B gives up while waiting; C then gets B's place.
    let q = queue(3, 2);
    let a = post_async(&q.url, &q.bodies[0], None);
    q.gate.wait_started(1);
    let b = post_async(&q.url, &q.bodies[1], Some(Duration::from_millis(500)));
    assert!(b.join().unwrap().is_err(), "B should have timed out");
    settle();
    let c = post_async(&q.url, &q.bodies[2], None);
    settle();
    q.gate.open();
    assert_eq!(a.join().unwrap().unwrap().0, 202);
    assert_eq!(c.join().unwrap().unwrap().0, 202);
    q.gate.state(|g| assert_eq!(g.sent, vec![q.bodies[0].clone(), q.bodies[2].clone()]));
    // B was never sent, so it is not locked: it can be sent now.
    assert_eq!(post_async(&q.url, &q.bodies[1], None).join().unwrap().unwrap().0, 202);
}

#[test]
fn a_client_that_leaves_during_its_send_does_not_let_the_next_send_start() {
    // RL16: A's client disconnects while A is being sent; B must still wait for A's send.
    let q = queue(2, 2);
    let a = post_async(&q.url, &q.bodies[0], Some(Duration::from_millis(500)));
    q.gate.wait_started(1);
    assert!(a.join().unwrap().is_err(), "A should have timed out");
    let b = post_async(&q.url, &q.bodies[1], None);
    settle();
    assert_eq!(q.gate.state(|g| g.started), 1, "B started while A was still sending");
    q.gate.open();
    assert_eq!(b.join().unwrap().unwrap().0, 202);
    q.gate.state(|g| {
        assert_eq!(g.max_active, 1);
        assert_eq!(g.sent.len(), 2, "A's send completes although its client left");
    });
    // A was sent: locked like any sent note (RL13).
    assert_eq!(post_async(&q.url, &q.bodies[0], None).join().unwrap().unwrap().0, 409);
}

// ------------------------------------------------------------------ every pool, one wallet

#[test]
fn one_relayer_serves_every_pool_and_a_proof_only_for_its_own() {
    // The 1 TON pool (case) and the 10 TON pool, each with its own chain view.
    let ten = canonical_address(Network::Testnet, 10_000_000_000);
    let c = case(4);
    let ten_world = Shared::default();
    let ten_note = prover::generate_note(Network::Testnet, &to_raw(&ten), 10_000_000_000).unwrap().to_string();
    let ten_leaves = vec![NoteEnvelope::parse(&ten_note).unwrap().note.commitment()];
    ten_world.0.lock().unwrap().roots.push(prover::build_tree(&ten_leaves).unwrap().root());
    let key = prover::load_proving_key(Network::Testnet, PK).unwrap();
    let ten_body = prover::prove(&key, &ten_note, &ten_leaves, &to_raw(&addr(0xa2)), &to_raw(&relayer_addr()), FEE)
        .unwrap()
        .body_boc;
    let one_body = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    let sender = Shared::default();
    let r = Relayer::new(
        relayer_addr(),
        key,
        vec![
            PoolSetup { pool: pool(), denomination: DENOMINATION, chain: Box::new(c.world.clone()) },
            PoolSetup { pool: ten, denomination: 10_000_000_000, chain: Box::new(ten_world.clone()) },
        ],
        Box::new(sender.clone()),
        4,
    );

    // Info lists both, each with the same fee (spec §30).
    let info: serde_json::Value = serde_json::from_str(&r.info().unwrap()).unwrap();
    let listed: Vec<(String, String)> = info["pools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["pool"].as_str().unwrap().to_string(), e["fee"].as_str().unwrap().to_string()))
        .collect();
    assert_eq!(listed, vec![(p(), FEE.to_string()), (to_raw(&ten), FEE.to_string())]);
    assert!(info.get("pool").is_none() && info.get("fee").is_none());

    // A proof is checked against the pool the request names: another pool's proof fails there.
    let e = r.relay(&to_raw(&ten), &b64(&one_body)).unwrap_err();
    assert_eq!((e.status, e.reason.contains("does not verify")), (400, true), "{e:?}");
    let e = r.relay(&p(), &b64(&ten_body)).unwrap_err();
    assert_eq!(e.status, 400, "{e:?}");
    // A pool it does not serve, or not an address.
    let fifty = to_raw(&canonical_address(Network::Testnet, 50_000_000_000));
    assert!(r.relay(&fifty, &b64(&one_body)).unwrap_err().reason.contains("does not serve"));
    assert_eq!(r.relay("nope", &b64(&one_body)).unwrap_err().status, 400);
    assert!(sender.0.lock().unwrap().sent.is_empty());

    // Each goes to its own pool's denomination (the script sends only to that canonical pool).
    r.relay(&to_raw(&ten), &b64(&ten_body)).unwrap();
    r.relay(&p(), &b64(&one_body)).unwrap();
    assert_eq!(sender.0.lock().unwrap().sent_to, vec![10_000_000_000, DENOMINATION]);

    // A pool whose getters do not answer (not deployed) drops out of info; the rest stay.
    ten_world.0.lock().unwrap().down = true;
    let r2 = Relayer::new(
        relayer_addr(),
        prover::load_proving_key(Network::Testnet, PK).unwrap(),
        vec![
            PoolSetup { pool: pool(), denomination: DENOMINATION, chain: Box::new(c.world.clone()) },
            PoolSetup { pool: ten, denomination: 10_000_000_000, chain: Box::new(ten_world.clone()) },
        ],
        Box::new(Shared::default()),
        4,
    );
    let info: serde_json::Value = serde_json::from_str(&r2.info().unwrap()).unwrap();
    assert_eq!(info["pools"].as_array().unwrap().len(), 1);
    // None answers: 503.
    c.world.0.lock().unwrap().down = true;
    let r3 = Relayer::new(
        relayer_addr(),
        prover::load_proving_key(Network::Testnet, PK).unwrap(),
        vec![PoolSetup { pool: pool(), denomination: DENOMINATION, chain: Box::new(c.world.clone()) }],
        Box::new(Shared::default()),
        4,
    );
    assert_eq!(r3.info().unwrap_err().status, 503);
}

#[test]
fn a_request_without_a_pool_is_refused() {
    let c = case(4);
    let body = proof_body(&c, addr(0xa1), relayer_addr(), FEE);
    let world = c.world.clone();
    let url = start(c.relayer);
    let a = agent();
    let mut r = a
        .post(format!("{url}/v1/withdraw"))
        .header("Content-Type", "application/json")
        .send(format!("{{\"body\":\"{}\"}}", b64(&body)))
        .unwrap();
    assert_eq!(r.status().as_u16(), 400);
    assert!(r.body_mut().read_to_string().unwrap().contains("pool"));
    assert!(world.0.lock().unwrap().sent.is_empty());
}
