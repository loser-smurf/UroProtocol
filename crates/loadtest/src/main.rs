//! `tonpool-loadtest` — TESTNET ONLY. Many W5 wallets each run the whole cycle: deposit into
//! the pool, wait for the insertion, prove locally, withdraw through the relayer to one
//! recipient, wait for the payout. Prints a report with the time of every step.
//!
//! Settings (environment or the same lines in ./.env):
//!   LOADTEST_KEYS          keys file (default loadtest/keys.txt; git-ignored): one hex private
//!                          key per line, the 32-byte seed or seed + public key
//!   LOADTEST_RECIPIENT     the one address every withdrawal pays out to (required)
//!   LOADTEST_RELAYER       relayer URL (required), e.g. http://127.0.0.1:8788
//!   LOADTEST_DENOMINATION  pool in nanoton (default 1000000000)
//!   LOADTEST_PARALLEL      wallets running at once (default 4)
//!   TONCENTER_TESTNET_API_KEY, TONCENTER_API_V2 (must be a testnet endpoint), TONPOOL_INDEXER
//!
//! `--dry-run` shows every wallet's address and balance and sends nothing; `--yes` runs.
//! Notes of deposits in flight are kept in loadtest/notes/ (0600) until their withdrawal is
//! paid, so a failed run can be finished by hand with `tonpool withdraw`. Nothing secret is
//! printed or written to the report.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ark_bls12_381::Fr;
use cli::CliError;
use cli::chain::{Chain, IndexerClient, Toncenter, WithIndexer};
use cli::pool::{DENOMINATIONS, canonical_address, verify_pool};
use cli::sync::{PoolState, sync};
use common::messages::deposit_body;
use common::note::{NoteEnvelope, TonAddress};
use common::ton_address::{parse_address, to_friendly, to_raw};
use common::ton_cell::serialize_boc;
use loadtest::w5::{self, Wallet};
use prover::LoadedKey;

const PROVING_KEY: &[u8] = include_bytes!("../../../circuits/withdraw/artifacts/withdraw_pk.bin");
/// Kept on each wallet besides the deposit, for its own fees (and its deploy on first use).
const WALLET_RESERVE: u128 = 50_000_000;
const DEPOSIT_TRIES: u32 = 5;
const SYNC_EVERY: Duration = Duration::from_secs(8);
const INSERT_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const PAYOUT_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// A deposit that is not listed this long after its wallet sent it was refused (most often:
/// another deposit's insertion was running) and bounced back.
const LISTED_TIMEOUT: Duration = Duration::from_secs(120);
const MESSAGE_TTL: u32 = 90;

fn setting(name: &str) -> Option<String> {
    if let Ok(v) = std::env::var(name) {
        return Some(v).filter(|v| !v.is_empty());
    }
    let text = std::fs::read_to_string(".env").ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix('=').map(|v| v.trim().to_string()))
        .filter(|v| !v.is_empty())
}

fn now() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0)
}

fn ton(n: u128) -> String {
    format!("{}.{:09}", n / 1_000_000_000, n % 1_000_000_000)
}

/// Everything the workers share.
struct Run {
    api: Arc<Toncenter>,
    chain: Box<dyn Chain + Send + Sync>,
    pool: TonAddress,
    denomination: u128,
    recipient: TonAddress,
    relayer_url: String,
    key: LoadedKey,
    notes_dir: PathBuf,
    /// The pool as the sync thread last saw it.
    state: RwLock<Option<Arc<PoolState>>>,
    stop: AtomicBool,
}

impl Run {
    /// Waits until the synced pool satisfies `ok`, or the timeout.
    fn wait_state(&self, timeout: Duration, ok: impl Fn(&PoolState) -> bool) -> Option<Arc<PoolState>> {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if let Some(s) = self.state.read().ok().and_then(|g| g.clone())
                && ok(&s)
            {
                return Some(s);
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        None
    }

    fn get_u128(&self, account: &TonAddress, method: &str) -> Result<u128, CliError> {
        match self.api.get_method(account, method, &[])?.as_slice() {
            [n] => n.as_u128(),
            _ => Err(CliError::new(format!("{method}: unexpected stack"))),
        }
    }
}

#[derive(Default)]
struct Report {
    wallet: String,
    status: String,
    ok: bool,
    deposit_tries: u32,
    steps: Vec<(&'static str, f64)>,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dry = args.iter().any(|a| a == "--dry-run");
    let yes = args.iter().any(|a| a == "--yes");
    if dry == yes {
        eprintln!(
            "usage: tonpool-loadtest --dry-run | --yes\n  TESTNET ONLY. --dry-run lists the wallets and sends nothing; --yes runs the cycle."
        );
        return ExitCode::FAILURE;
    }
    match run(dry) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(dry: bool) -> Result<bool, CliError> {
    let keys_path = setting("LOADTEST_KEYS").unwrap_or_else(|| "loadtest/keys.txt".into());
    let text = std::fs::read_to_string(&keys_path)
        .map_err(|e| CliError::new(format!("cannot read the keys file {keys_path}: {e}")))?;
    let wallets: Vec<Wallet> =
        loadtest::parse_keys(&text).map_err(|e| CliError::new(e.0))?.into_iter().map(Wallet::new).collect();
    drop(text);

    let recipient =
        parse_address(&setting("LOADTEST_RECIPIENT").ok_or_else(|| CliError::new("set LOADTEST_RECIPIENT"))?)
            .map_err(|e| CliError::new(format!("LOADTEST_RECIPIENT: {e}")))?
            .address;
    let relayer_url = setting("LOADTEST_RELAYER").ok_or_else(|| CliError::new("set LOADTEST_RELAYER"))?;
    let denomination: u128 = setting("LOADTEST_DENOMINATION")
        .unwrap_or_else(|| "1000000000".into())
        .parse()
        .ok()
        .filter(|d| DENOMINATIONS.contains(d))
        .ok_or_else(|| CliError::new(format!("LOADTEST_DENOMINATION must be one of {DENOMINATIONS:?}")))?;
    let parallel: usize = setting("LOADTEST_PARALLEL").unwrap_or_else(|| "4".into()).parse().unwrap_or(0);
    if parallel == 0 || parallel > 64 {
        return Err(CliError::new("LOADTEST_PARALLEL must be 1..=64"));
    }
    let base = setting("TONCENTER_API_V2").unwrap_or_else(|| "https://testnet.toncenter.com/api/v2".into());
    // Testnet only: the wallet id is testnet's anyway, but never talk to a mainnet endpoint.
    if !base.contains("testnet") {
        return Err(CliError::new("TONCENTER_API_V2 must be a testnet endpoint"));
    }
    let api = Arc::new(Toncenter::new(base.clone(), setting("TONCENTER_TESTNET_API_KEY")));
    let chain: Box<dyn Chain + Send + Sync> = match setting("TONPOOL_INDEXER") {
        Some(url) => Box::new(WithIndexer {
            chain: Toncenter::new(base, setting("TONCENTER_TESTNET_API_KEY")),
            indexer: IndexerClient::new(&url)?,
        }),
        None => Box::new(Toncenter::new(base, setting("TONCENTER_TESTNET_API_KEY"))),
    };

    let pool = canonical_address(denomination);
    let info = verify_pool(&*chain, &pool)?;
    let need = info.deposit_value + WALLET_RESERVE;
    println!(
        "TESTNET mass test: {} wallets, pool {} TON ({})",
        wallets.len(),
        ton(denomination),
        to_friendly(&pool, true, true)
    );
    println!("deposit {} TON per wallet, needs at least {} TON on each", ton(info.deposit_value), ton(need));
    println!("recipient {}, relayer {relayer_url}, {parallel} at once\n", to_friendly(&recipient, false, true));

    // The relayer must serve this pool at exactly this pool's fee (as any client checks).
    let min = Run::get_u128_static(&api, &pool, "getWithdrawMinValue")?;
    let terms = cli::relayer_client::terms(&relayer_url, &pool)
        .and_then(|t| cli::relayer_client::accept_terms(&t, &pool, denomination, min).map(|()| t));
    match &terms {
        Ok(t) => println!(
            "relayer {} asks {} TON; the recipient gets {} TON per withdrawal\n",
            to_friendly(&t.relayer, false, true),
            ton(t.fee),
            ton(denomination - t.fee)
        ),
        // A dry run still lists the wallets; a real run never starts without a usable relayer.
        Err(e) if dry => println!("WARNING: relayer not usable: {e}\n"),
        Err(e) => return Err(CliError::new(format!("relayer not usable: {e}"))),
    }

    let mut funded = 0;
    for w in &wallets {
        let (state, balance) = api.account_balance(&w.address)?;
        let enough = balance >= need;
        funded += usize::from(enough);
        println!(
            "  {}  {:>14} TON  {:<13} {}",
            to_friendly(&w.address, false, true),
            ton(balance),
            state,
            if enough { "ok" } else { "NOT ENOUGH" }
        );
    }
    println!("\n{funded} of {} wallets have enough", wallets.len());
    if dry {
        println!("dry run: nothing sent");
        return Ok(true);
    }

    let notes_dir = PathBuf::from("loadtest/notes");
    std::fs::create_dir_all(&notes_dir).map_err(|e| CliError::new(format!("loadtest/notes: {e}")))?;
    let run = Arc::new(Run {
        api,
        chain,
        pool,
        denomination,
        recipient,
        relayer_url,
        key: prover::load_proving_key(PROVING_KEY).map_err(|e| CliError::new(e.0))?,
        notes_dir,
        state: RwLock::new(None),
        stop: AtomicBool::new(false),
    });

    // One thread syncs the pool for everyone (one whole-pool sync, not one per wallet).
    let syncer = {
        let run = run.clone();
        std::thread::spawn(move || {
            while !run.stop.load(Ordering::Relaxed) {
                match sync(&*run.chain, &run.pool) {
                    Ok(s) => {
                        if let Ok(mut g) = run.state.write() {
                            *g = Some(Arc::new(s));
                        }
                    }
                    Err(e) => eprintln!("[sync] {e}"),
                }
                std::thread::sleep(SYNC_EVERY);
            }
        })
    };

    let started = Instant::now();
    let queue = Arc::new(Mutex::new(wallets.into_iter().enumerate().collect::<VecDeque<_>>()));
    let reports = Arc::new(Mutex::new(Vec::new()));
    let workers: Vec<_> = (0..parallel)
        .map(|_| {
            let (run, queue, reports) = (run.clone(), queue.clone(), reports.clone());
            std::thread::spawn(move || {
                loop {
                    let Some((i, w)) = queue.lock().ok().and_then(|mut q| q.pop_front()) else { break };
                    let r = cycle(&run, i, &w);
                    println!("[{i:>3}] {} {}", if r.ok { "DONE" } else { "FAIL" }, r.status);
                    if let Ok(mut all) = reports.lock() {
                        all.push((i, r));
                    }
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
    run.stop.store(true, Ordering::Relaxed);
    let _ = syncer.join();

    let mut reports = std::mem::take(&mut *reports.lock().map_err(|_| CliError::new("report lock"))?);
    reports.sort_by_key(|(i, _)| *i);
    Ok(print_report(&reports, started.elapsed()))
}

impl Run {
    fn get_u128_static(api: &Toncenter, account: &TonAddress, method: &str) -> Result<u128, CliError> {
        match api.get_method(account, method, &[])?.as_slice() {
            [n] => n.as_u128(),
            _ => Err(CliError::new(format!("{method}: unexpected stack"))),
        }
    }
}

/// One wallet's whole cycle.
fn cycle(run: &Run, i: usize, w: &Wallet) -> Report {
    let mut r = Report { wallet: to_friendly(&w.address, false, true), ..Report::default() };
    let log = |msg: &str| println!("[{i:>3}] {msg}");
    match cycle_inner(run, w, &mut r, &log) {
        Ok(()) => {
            r.ok = true;
            r.status = "paid out".into();
        }
        Err(e) => r.status = e.0,
    }
    r
}

fn step<T>(r: &mut Report, name: &'static str, f: impl FnOnce() -> Result<T, CliError>) -> Result<T, CliError> {
    let t = Instant::now();
    let out = f();
    r.steps.push((name, t.elapsed().as_secs_f64()));
    out.map_err(|e| CliError::new(format!("{name}: {}", e.0)))
}

fn cycle_inner(run: &Run, w: &Wallet, r: &mut Report, log: &dyn Fn(&str)) -> Result<(), CliError> {
    let need_min = WALLET_RESERVE;
    let (_, balance) = run.api.account_balance(&w.address)?;
    let deposit_value = run.get_u128(&run.pool, "getDepositValue")?;
    if balance < deposit_value + need_min {
        return Err(CliError::new(format!(
            "skipped: balance {} TON, needs {} TON",
            ton(balance),
            ton(deposit_value + need_min)
        )));
    }

    // The note, kept on disk until it is paid out (a failed run can finish it by hand).
    let note = prover::generate_note(&to_raw(&run.pool), run.denomination).map_err(|e| CliError::new(e.0))?;
    let env = NoteEnvelope::parse(&note).map_err(|e| CliError::new(e.to_string()))?;
    let commitment = env.note.commitment();
    let nullifier_hash = env.note.nullifier_hash();
    let note_file = run.notes_dir.join(format!("{}.note", to_raw(&w.address).replace(':', "_")));
    write_secret(&note_file, &note)?;

    // 1. Deposit (retried while the pool refuses it: one insertion runs at a time).
    let leaf = step(r, "deposit", || {
        for attempt in 1..=DEPOSIT_TRIES {
            r_tries(attempt);
            let (state, _) = run.api.account_balance(&w.address)?;
            let deploy = state != "active";
            let seqno = if deploy { 0 } else { run.get_u128(&w.address, "seqno")? as u32 };
            let value = run.get_u128(&run.pool, "getDepositValue")?;
            let msg = w5::internal(&run.pool, value, true, deposit_body(&commitment));
            let valid_until = now() + MESSAGE_TTL;
            run.api.send_boc(&serialize_boc(&w.transfer(seqno, valid_until, &[msg], deploy)))?;
            log(&format!("deposit sent (try {attempt}, seqno {seqno})"));
            // The wallet took it once its seqno moved; after valid_until it never will.
            let taken = wait_seqno(run, &w.address, seqno, valid_until);
            if !taken {
                log("the wallet did not take the message in time; sending again");
                continue;
            }
            if let Some(s) = run.wait_state(LISTED_TIMEOUT, |s| !s.leaves_of(&commitment).is_empty()) {
                return Ok(s.leaves_of(&commitment)[0]);
            }
            log("deposit not listed: refused by the pool (another insertion running?); trying again");
        }
        Err(CliError::new(format!("refused {DEPOSIT_TRIES} times")))
    });
    r.deposit_tries = TRIES.with(|t| t.replace(0));
    let leaf = leaf?;
    log(&format!("deposited at leaf {leaf}"));

    // 2. Insertion complete and the synced root is the pool's current one.
    step(r, "insertion", || {
        run.wait_state(INSERT_TIMEOUT, |s| s.completed > leaf && s.current)
            .map(|_| ())
            .ok_or_else(|| CliError::new("not inserted in time"))
    })?;

    // 3 and 4. Prove for the current root and hand to the relayer; a stale root or fee, or a
    // busy relayer, means: take a fresh state and try again.
    let mut last = String::new();
    let mut proved = false;
    for _ in 0..6 {
        let state = run
            .wait_state(Duration::from_secs(120), |s| s.current && s.completed > leaf)
            .ok_or_else(|| CliError::new("no current pool state to prove against"))?;
        let min = run.get_u128(&run.pool, "getWithdrawMinValue")?;
        let terms = cli::relayer_client::terms(&run.relayer_url, &run.pool)?;
        cli::relayer_client::accept_terms(&terms, &run.pool, run.denomination, min)?;
        let leaves: Vec<Fr> = state.deposits[..state.completed].iter().map(|d| d.commitment).collect();
        let out = step(r, "prove", || {
            prover::prove(&run.key, &note, &leaves, &to_raw(&run.recipient), &to_raw(&terms.relayer), terms.fee)
                .map_err(|e| CliError::new(e.0))
        })?;
        match step(r, "relay", || cli::relayer_client::submit(&run.relayer_url, &run.pool, &out.body_boc)) {
            Ok(()) => {
                proved = true;
                break;
            }
            Err(e) => {
                last = e.0.clone();
                if e.0.contains("HTTP 503") {
                    log("relayer busy; waiting 30 s");
                    std::thread::sleep(Duration::from_secs(30));
                } else if e.0.contains("HTTP 409")
                    && !e.0.contains("sent a few minutes ago")
                    && !e.0.contains("already spent")
                {
                    log(&format!("relayer: {}; proving again", e.0));
                    std::thread::sleep(Duration::from_secs(10));
                } else {
                    return Err(e);
                }
            }
        }
    }
    if !proved {
        return Err(CliError::new(format!("relay: gave up: {last}")));
    }
    log("withdrawal sent by the relayer");

    // 5. Paid: the pool lists the nullifier hash as spent.
    step(r, "payout", || {
        run.wait_state(PAYOUT_TIMEOUT, |s| s.spent.contains(&nullifier_hash))
            .map(|_| ())
            .ok_or_else(|| CliError::new("not paid out in time"))
    })?;
    let _ = std::fs::remove_file(&note_file);
    Ok(())
}

thread_local! {
    static TRIES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn r_tries(attempt: u32) {
    TRIES.with(|t| t.set(attempt));
}

/// Waits until the wallet's seqno passes `seqno`; false once `valid_until` (plus a margin) is
/// over and it did not.
fn wait_seqno(run: &Run, wallet: &TonAddress, seqno: u32, valid_until: u32) -> bool {
    while now() < valid_until + 15 {
        std::thread::sleep(Duration::from_secs(4));
        if let Ok(n) = run.get_u128(wallet, "seqno")
            && n > u128::from(seqno)
        {
            return true;
        }
    }
    false
}

/// Writes a note readable only by the owner.
fn write_secret(path: &Path, text: &str) -> Result<(), CliError> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path).map_err(|e| CliError::new(format!("{}: {e}", path.display())))?;
    f.write_all(text.as_bytes()).map_err(|e| CliError::new(format!("{}: {e}", path.display())))
}

fn print_report(reports: &[(usize, Report)], total: Duration) -> bool {
    println!("\n=== report ({:.0} s) ===", total.as_secs_f64());
    println!(
        "{:>4}  {:<48}  {:>6} {:>8} {:>8} {:>8} {:>8} {:>8}  status",
        "#", "wallet", "tries", "deposit", "insert", "prove", "relay", "payout"
    );
    let names = ["deposit", "insertion", "prove", "relay", "payout"];
    let mut sums = [(0.0f64, 0usize, 0.0f64); 5];
    for (i, r) in reports {
        let mut cols = [None; 5];
        for (name, secs) in &r.steps {
            if let Some(k) = names.iter().position(|n| n == name) {
                cols[k] = Some(cols[k].unwrap_or(0.0) + secs);
            }
        }
        for (k, c) in cols.iter().enumerate() {
            if let (Some(c), true) = (c, r.ok) {
                sums[k].0 += c;
                sums[k].1 += 1;
                sums[k].2 = sums[k].2.max(*c);
            }
        }
        let f = |c: Option<f64>| c.map(|v| format!("{v:.0}s")).unwrap_or_else(|| "-".into());
        println!(
            "{i:>4}  {:<48}  {:>6} {:>8} {:>8} {:>8} {:>8} {:>8}  {}",
            r.wallet,
            r.deposit_tries,
            f(cols[0]),
            f(cols[1]),
            f(cols[2]),
            f(cols[3]),
            f(cols[4]),
            r.status
        );
    }
    let ok = reports.iter().filter(|(_, r)| r.ok).count();
    println!("\n{ok} of {} paid out", reports.len());
    for (k, n) in names.iter().enumerate() {
        if sums[k].1 > 0 {
            println!("  {n:<9} avg {:>5.0} s   max {:>5.0} s", sums[k].0 / sums[k].1 as f64, sums[k].2);
        }
    }
    let refused: u32 = reports.iter().map(|(_, r)| r.deposit_tries.saturating_sub(1)).sum();
    println!("  deposits refused and resent: {refused}");
    println!("  notes not paid out stay in loadtest/notes/ (finish them with `tonpool withdraw`)");
    write_report(reports, total);
    ok == reports.len()
}

/// The report as JSON in loadtest/ (addresses and times only, nothing secret).
fn write_report(reports: &[(usize, Report)], total: Duration) {
    let rows: Vec<serde_json::Value> = reports
        .iter()
        .map(|(i, r)| {
            serde_json::json!({
                "index": i, "wallet": r.wallet, "ok": r.ok, "status": r.status,
                "depositTries": r.deposit_tries,
                "steps": r.steps.iter().map(|(n, s)| serde_json::json!({ "step": n, "seconds": s })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let doc = serde_json::json!({ "totalSeconds": total.as_secs_f64(), "wallets": rows });
    let path = format!("loadtest/report-{}.json", now());
    match std::fs::write(&path, serde_json::to_string_pretty(&doc).unwrap_or_default()) {
        Ok(()) => println!("  report: {path}"),
        Err(e) => eprintln!("report not written: {e}"),
    }
}
