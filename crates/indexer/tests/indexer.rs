//! Indexer over real HTTP on 127.0.0.1, fed with the testnet pool's real history (public
//! chain data, no secrets). Threat model IX1, IX6, IX9, IX10.

use std::cell::RefCell;
use std::sync::{Arc, RwLock};

use ark_bls12_381::Fr;
use cli::CliError;
use cli::chain::{Chain, IndexerClient, Num, Tx, WithIndexer};
use cli::pool::canonical_address;
use cli::sync::{Source, sync, sync_direct};
use common::field::{from_be_bytes, to_be_bytes};
use common::note::TonAddress;
use indexer::{Published, build_snapshot, publish, refresh, snapshot_of};

const DENOMINATION: u128 = 1_000_000_000;
const DEPOSIT_VALUE: u128 = 1_160_000_000;

/// The first testnet pool, whose real history the fixture holds (code before spec §26, so not
/// canonical for this client any more).
fn pool() -> TonAddress {
    common::ton_address::parse_address("kQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoeOB").unwrap().address
}

fn num(v: u128) -> Num {
    let mut magnitude = [0u8; 32];
    magnitude[16..].copy_from_slice(&v.to_be_bytes());
    Num { negative: false, magnitude }
}

/// The testnet pool after the 9.7 cycle: one deposit, one withdrawal.
struct RealPool {
    txs: Vec<Tx>,
    next_index: u128,
    root: Fr,
    denomination: u128,
    requests: RefCell<Vec<String>>,
}

impl RealPool {
    fn new() -> RealPool {
        let json: serde_json::Value =
            serde_json::from_str(include_str!("../../cli/tests/fixtures/testnet_pool_transactions.json")).unwrap();
        let txs = json["result"].as_array().unwrap().iter().map(|t| cli::chain::parse_tx(t).unwrap()).collect();
        let root = Num::parse("0x6a41a81b5141fcacfd908eff0ee152d8e385d691d3a45a05eee33404c41f19c9").unwrap();
        RealPool {
            txs,
            next_index: 1,
            root: from_be_bytes(&root.magnitude).unwrap(),
            denomination: DENOMINATION,
            requests: RefCell::new(vec![]),
        }
    }
}

impl Chain for RealPool {
    fn transactions(&self, _: &TonAddress) -> Result<Vec<Tx>, CliError> {
        self.requests.borrow_mut().push("transactions".into());
        let mut t = self.txs.clone();
        t.sort_by_key(|t| t.lt);
        Ok(t)
    }

    fn get_method(&self, _: &TonAddress, method: &str, args: &[[u8; 32]]) -> Result<Vec<Num>, CliError> {
        Ok(vec![match method {
            "getDenomination" => num(self.denomination),
            "getDepositValue" => num(DEPOSIT_VALUE),
            "getNextIndex" => num(self.next_index),
            "getRoot" => Num { negative: false, magnitude: to_be_bytes(&self.root) },
            "isKnownRoot" => {
                if args[0] == to_be_bytes(&self.root) {
                    Num { negative: true, ..num(1) }
                } else {
                    num(0)
                }
            }
            _ => panic!("unexpected get-method {method}"),
        }])
    }
}

/// Starts the indexer on a free local port; returns its base URL.
fn start(published: Published) -> String {
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    std_listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", std_listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_io().build().unwrap();
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(std_listener).unwrap();
            indexer::serve(listener, published).await.unwrap();
        });
    });
    url
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).build().into()
}

fn get(url: &str) -> (u16, String) {
    let mut r = agent().get(url).call().unwrap();
    (r.status().as_u16(), r.body_mut().read_to_string().unwrap())
}

#[test]
fn serves_the_whole_snapshot_and_nothing_else() {
    let published: Published = Arc::new(RwLock::new(None));
    let url = start(published.clone());
    // Before the first good sync.
    assert_eq!(get(&format!("{url}/v1/snapshot")).0, 503);

    let chain = RealPool::new();
    let expected = snapshot_of(&chain, &pool()).unwrap();
    publish(&published, expected.clone()).unwrap();
    let mut r = agent().get(format!("{url}/v1/snapshot")).call().unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(r.headers()["content-type"], "application/json");
    assert_eq!(r.headers()["cache-control"], "public, max-age=10");
    assert!(r.headers().get("set-cookie").is_none());
    let body = r.body_mut().read_to_string().unwrap();
    assert_eq!(body, expected);

    // Query parameters change nothing: the same bytes for everyone (IX6).
    assert_eq!(get(&format!("{url}/v1/snapshot?leaf=0&commitment=0x01")), (200, expected.clone()));
    // No per-leaf, per-commitment or per-nullifier routes.
    for path in [
        "/",
        "/v1",
        "/v1/snapshot/0",
        "/v1/path/0",
        "/v1/leaf/0",
        "/v1/deposit/0x01",
        "/v1/nullifier/0x01",
        "/v1/snapshot.json",
        "/v2/snapshot",
    ] {
        assert_eq!(get(&format!("{url}{path}")).0, 404, "{path}");
    }
    let post = agent().post(format!("{url}/v1/snapshot")).send("x").unwrap();
    assert_eq!(post.status().as_u16(), 405);
}

#[test]
fn publishes_only_a_snapshot_that_matches_the_contract() {
    // IX9: a lying or lagging source never replaces the last good snapshot.
    let published: Published = Arc::new(RwLock::new(None));
    let good = RealPool::new();
    let json = snapshot_of(&good, &pool()).unwrap();
    // The real history: one deposit, one withdrawal whose SpentOk came from its nullifier.
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!((v["deposits"].as_array().unwrap().len(), v["spent"].as_array().unwrap().len()), (1, 1));
    publish(&published, json).unwrap();
    let served = published.read().unwrap().clone().unwrap();

    let mut wrong_root = RealPool::new();
    wrong_root.root = Fr::from(5u64);
    assert!(snapshot_of(&wrong_root, &pool()).unwrap_err().0.contains("differs"));
    let mut behind = RealPool::new();
    behind.next_index = 2;
    assert!(snapshot_of(&behind, &pool()).is_err());
    let mut missing = RealPool::new();
    missing.txs.retain(|t| !t.out_msgs.iter().any(|m| m.destination.is_none()));
    assert!(snapshot_of(&missing, &pool()).is_err());
    // `refresh` publishes only the canonical pool: the old testnet pool is refused outright.
    assert!(refresh(&good, &pool(), &published).unwrap_err().0.contains("not a pool this client accepts"));
    // ...and so is a pool whose denomination does not match the canonical address.
    let mut not_canonical = RealPool::new();
    not_canonical.denomination = 10_000_000_000;
    assert!(build_snapshot(&not_canonical, &canonical_address(DENOMINATION)).is_err());

    assert_eq!(published.read().unwrap().clone().unwrap(), served);
}

#[test]
fn the_client_uses_the_snapshot_and_checks_it() {
    let published: Published = Arc::new(RwLock::new(None));
    let url = start(published.clone());
    publish(&published, snapshot_of(&RealPool::new(), &pool()).unwrap()).unwrap();
    let direct = sync_direct(&RealPool::new(), &pool(), None).unwrap();
    assert_eq!(direct.spent.len(), 1);

    let client = WithIndexer { chain: RealPool::new(), indexer: IndexerClient::new(&url).unwrap() };
    let s = sync(&client, &pool()).unwrap();
    assert_eq!(s.source, Source::Indexer);
    assert_eq!((s.deposits, s.spent, s.root), (direct.deposits, direct.spent, direct.root));
    assert!(client.chain.requests.borrow().is_empty(), "history downloaded although the snapshot matched");

    // The same indexer while the contract has moved on: dropped, direct sync (IX1, IX2).
    let mut moved = RealPool::new();
    moved.root = Fr::from(5u64);
    let client = WithIndexer { chain: moved, indexer: IndexerClient::new(&url).unwrap() };
    assert!(sync(&client, &pool()).is_err(), "the direct history gives the old root too: nothing to trust");

    // A snapshot over the size limit is refused (IX10), and the client falls back.
    let small = WithIndexer { chain: RealPool::new(), indexer: IndexerClient::with_limit(&url, 64).unwrap() };
    let s = sync(&small, &pool()).unwrap();
    match s.source {
        Source::Direct { indexer_problem: Some(p) } => assert!(p.contains("too large"), "{p}"),
        other => panic!("{other:?}"),
    }
    // An indexer that is down.
    let down = WithIndexer { chain: RealPool::new(), indexer: IndexerClient::new("http://127.0.0.1:9").unwrap() };
    assert!(matches!(sync(&down, &pool()).unwrap().source, Source::Direct { indexer_problem: Some(_) }));
}
