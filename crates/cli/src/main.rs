//! `tonpool` — TESTNET ONLY client for the UroProtocol pool. See `cli` crate docs.

use std::path::PathBuf;
use std::process::ExitCode;

use cli::CliError;
use cli::chain::{Chain, IndexerClient, Toncenter, WithIndexer};
use cli::commands;

const USAGE: &str = "\
tonpool — UroProtocol client. TESTNET ONLY, INSECURE setup.

  tonpool note new --pool <address> --out <file>
  tonpool deposit  --note <file>
  tonpool sync     --pool <address>
  tonpool status   --note <file>
  tonpool withdraw --note <file> --recipient <address> [--relayer <url>] [--body-out <file>]

Environment (or the same lines in ./.env): TONCENTER_TESTNET_API_KEY, optional
TONCENTER_API_V2 (default https://testnet.toncenter.com/api/v2), optional
TONPOOL_INDEXER (https:// URL of an indexer; its snapshot is checked against the
contract, and the full history from the public API is used if it does not match).";

/// `--name value` pairs after the command words; unknown or repeated flags are errors.
fn flags(args: &[String], allowed: &[&str]) -> Result<Vec<(String, String)>, CliError> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let name = a
            .strip_prefix("--")
            .filter(|n| allowed.contains(n))
            .ok_or_else(|| CliError::new(format!("unexpected argument {a}")))?;
        let value = it.next().ok_or_else(|| CliError::new(format!("--{name} needs a value")))?;
        if out.iter().any(|(n, _)| n == name) {
            return Err(CliError::new(format!("--{name} given twice")));
        }
        out.push((name.to_string(), value.clone()));
    }
    Ok(out)
}

fn get<'a>(f: &'a [(String, String)], name: &str) -> Result<&'a str, CliError> {
    f.iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
        .ok_or_else(|| CliError::new(format!("--{name} is required")))
}

fn opt<'a>(f: &'a [(String, String)], name: &str) -> Option<&'a str> {
    f.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
}

/// Reads one key from the environment, else from `./.env` (that line only).
fn setting(name: &str) -> Option<String> {
    if let Ok(v) = std::env::var(name) {
        return Some(v).filter(|v| !v.is_empty());
    }
    let text = std::fs::read_to_string(".env").ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix('=').map(|v| v.trim().to_string()))
        .filter(|v| !v.is_empty())
}

fn run(args: &[String]) -> Result<String, CliError> {
    let toncenter = Toncenter::new(
        setting("TONCENTER_API_V2").unwrap_or_else(|| "https://testnet.toncenter.com/api/v2".into()),
        setting("TONCENTER_TESTNET_API_KEY"),
    );
    let indexed;
    let chain: &dyn Chain = match setting("TONPOOL_INDEXER") {
        Some(url) => {
            indexed = WithIndexer { chain: toncenter, indexer: IndexerClient::new(&url)? };
            &indexed
        }
        None => &toncenter,
    };
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["note", "new", rest @ ..] => {
            let f = flags(&args[2..2 + rest.len()], &["pool", "out"])?;
            commands::note_new(chain, get(&f, "pool")?, &PathBuf::from(get(&f, "out")?))
        }
        ["deposit", ..] => {
            let f = flags(&args[1..], &["note"])?;
            commands::deposit(chain, &PathBuf::from(get(&f, "note")?))
        }
        ["sync", ..] => {
            let f = flags(&args[1..], &["pool"])?;
            commands::sync_cmd(chain, get(&f, "pool")?)
        }
        ["status", ..] => {
            let f = flags(&args[1..], &["note"])?;
            commands::status(chain, &PathBuf::from(get(&f, "note")?))
        }
        ["withdraw", ..] => {
            let f = flags(&args[1..], &["note", "recipient", "body-out", "relayer"])?;
            let (out, boc) =
                commands::withdraw(chain, &PathBuf::from(get(&f, "note")?), get(&f, "recipient")?, opt(&f, "relayer"))?;
            if let Some(path) = opt(&f, "body-out") {
                std::fs::write(path, &boc).map_err(|e| CliError::new(format!("cannot write {path}: {e}")))?;
            }
            Ok(out)
        }
        _ => Err(CliError::new(USAGE)),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(out) => {
            print!("{out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
