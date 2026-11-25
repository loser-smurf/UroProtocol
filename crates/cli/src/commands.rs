//! The commands. Each returns what it would print; none prints a note or a secret.

use std::fs::OpenOptions;
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use ark_bls12_381::Fr;
use common::field::to_hex;
use common::messages::deposit_body;
use common::note::{Network, Note, NoteEnvelope, TonAddress};
use common::ton_address::{base64_encode, parse_address, to_friendly, to_raw};
use common::ton_cell::serialize_boc;
use zeroize::{Zeroize, Zeroizing};

use crate::CliError;
use crate::chain::Chain;
use crate::pool::{PoolInfo, ton, transfer_link, verify_pool};
use crate::sync::{PoolState, Source, sync, sync_direct};

/// The only network this CLI works on.
pub const NETWORK: Network = Network::Testnet;

/// Withdrawing sooner than this after the deposit is flagged (timing correlation).
const MIN_DELAY_SECS: u64 = 24 * 3600;
/// Anonymity sets smaller than this are flagged.
const SMALL_SET: usize = 20;

const INSECURE: &str = "TESTNET ONLY. The proving key comes from the INSECURE fixed-seed test setup: proofs for \
                        this pool can be forged by anyone. Never deposit real value.";

fn pool_arg(s: &str) -> Result<TonAddress, CliError> {
    parse_address(s).map(|p| p.address).map_err(|e| CliError::new(format!("--pool: {e}")))
}

/// `note new --pool <address> --out <file>` (step 9.2): a fresh note from the OS CSPRNG,
/// written to a new file with mode 0600. The note is never printed.
pub fn note_new(chain: &dyn Chain, pool: &str, out: &Path) -> Result<String, CliError> {
    let info = verify_pool(chain, &pool_arg(pool)?)?;
    let env = NoteEnvelope {
        network: NETWORK,
        pool: info.address,
        denomination: info.denomination,
        note: Note::generate().map_err(|e| CliError::new(format!("note generation failed: {e}")))?,
    };
    let text = env.to_note_string().map_err(|e| CliError::new(e.to_string()))?;
    write_new_private(out, text.as_bytes())?;
    Ok(format!(
        "{INSECURE}\n\nNew note written to {} (mode 0600).\nPool {} ({}), denomination {} TON.\n\
         Keep this file secret and backed up: whoever has it can withdraw, and without it the deposit is lost.\n\
         Next: tonpool deposit --note {}\n",
        out.display(),
        to_friendly(&info.address, true, true),
        to_raw(&info.address),
        ton(info.denomination),
        out.display(),
    ))
}

/// Creates `path` (must not exist; a symlink there is not followed) with mode 0600.
fn write_new_private(path: &Path, data: &[u8]) -> Result<(), CliError> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut f = opts
        .open(path)
        .map_err(|e| CliError::new(format!("cannot create {} (it must not exist yet): {e}", path.display())))?;
    f.write_all(data)
        .and_then(|()| f.write_all(b"\n"))
        .and_then(|()| f.sync_all())
        .map_err(|e| CliError::new(format!("cannot write {}: {e}", path.display())))
}

/// Reads a note file: refuses one others can read, then parses it for testnet.
pub fn load_note(path: &Path) -> Result<NoteEnvelope, CliError> {
    let mut f = std::fs::File::open(path).map_err(|e| CliError::new(format!("cannot open {}: {e}", path.display())))?;
    #[cfg(unix)]
    {
        let mode = f
            .metadata()
            .map_err(|e| CliError::new(format!("cannot stat {}: {e}", path.display())))?
            .permissions()
            .mode();
        if mode & 0o077 != 0 {
            return Err(CliError::new(format!(
                "{} is readable by other users (mode {:o}); run: chmod 600 {}",
                path.display(),
                mode & 0o777,
                path.display()
            )));
        }
    }
    let mut raw = Zeroizing::new(String::new());
    f.read_to_string(&mut raw).map_err(|_| CliError::new(format!("{} is not a note file", path.display())))?;
    let env = NoteEnvelope::parse_for(raw.trim_end_matches(['\n', '\r']), NETWORK)
        .map_err(|e| CliError::new(format!("{}: {e}", path.display())))?;
    raw.zeroize();
    Ok(env)
}

fn pool_of(chain: &dyn Chain, env: &NoteEnvelope) -> Result<PoolInfo, CliError> {
    if let Some(d) = poolsync::pool::deprecated_pool(Network::Testnet, &env.pool) {
        return Err(CliError::new(poolsync::pool::deprecated_message(d)));
    }
    let info = verify_pool(chain, &env.pool)?;
    if info.denomination != env.denomination {
        return Err(CliError::new("the note's denomination differs from the pool's"));
    }
    Ok(info)
}

/// `deposit --note <file>` (step 9.3): the exact deposit as a `ton://transfer` link and as a
/// raw body. Refuses a commitment that is already in the pool (the second deposit would be
/// locked forever, spec §11).
pub fn deposit(chain: &dyn Chain, note: &Path) -> Result<String, CliError> {
    let env = load_note(note)?;
    let info = pool_of(chain, &env)?;
    let commitment = env.note.commitment();
    let state = sync(chain, &info.address)?;
    if !state.leaves_of(&commitment).is_empty() {
        return Err(CliError::new(
            "this note is already deposited: depositing it again would lock the second payment forever",
        ));
    }
    let amount = info.deposit_value;
    let boc = serialize_boc(&deposit_body(&commitment));
    Ok(format!(
        "{INSECURE}\n\nDeposit exactly {} TON ({} denomination + {} gas at the current prices; what is not spent comes back) to the pool {}.\n\
         Any other amount is rejected and returned minus gas. The amount follows the network's gas\n\
         prices: send it now, or run `deposit` again right before sending.\n\n\
         Open in your wallet:\n{}\n\nOr send this body (base64 BOC) with exactly {amount} nanoton:\n{}\n\n\
         Current anonymity set: {} deposits. Withdraw later, to a new address, not the one you deposit from.\n",
        ton(amount),
        ton(info.denomination),
        ton(info.deposit_value - info.denomination),
        to_friendly(&info.address, true, true),
        transfer_link(Network::Testnet, &info.address, amount, &boc),
        base64_encode(&boc, false),
        state.deposits.len(),
    ))
}

/// `sync --pool <address>` (step 9.4).
pub fn sync_cmd(chain: &dyn Chain, pool: &str) -> Result<String, CliError> {
    let info = verify_pool(chain, &pool_arg(pool)?)?;
    let state = sync(chain, &info.address)?;
    Ok(format!(
        "Pool {}: {} deposits ({} inserted), {} withdrawn.\nRoot {} {}.\n{}",
        to_friendly(&info.address, true, true),
        state.deposits.len(),
        state.completed,
        state.spent.len(),
        to_hex(&state.root),
        if state.current { "matches the pool" } else { "is a known older root (new deposits since)" },
        source_line(&state.source),
    ))
}

/// Where the lists came from, for the user.
fn source_line(source: &Source) -> String {
    match source {
        Source::Indexer => "Lists from the indexer, checked against the contract.\n".into(),
        Source::Direct { indexer_problem: None } => "Lists from the pool's full history (public API).\n".into(),
        Source::Direct { indexer_problem: Some(p) } => {
            format!("Indexer snapshot not used ({p}); lists from the pool's full history (public API) instead.\n")
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn note_state(chain: &dyn Chain, note: &Path) -> Result<(NoteEnvelope, PoolInfo, PoolState), CliError> {
    let env = load_note(note)?;
    let info = pool_of(chain, &env)?;
    let mut state = sync(chain, &info.address)?;
    // An indexer that marks our note spent could deny the withdrawal: confirm it from the
    // pool's full history, a whole-pool request that reveals nothing (threat model IX3).
    if state.source == Source::Indexer && state.spent.contains(&env.note.nullifier_hash()) {
        state = sync_direct(chain, &info.address, None)?;
    }
    Ok((env, info, state))
}

/// `status --note <file>` (step 9.5): deposited? spent? Decided from the full pool history
/// only: the nullifier address is computed locally, never asked for.
pub fn status(chain: &dyn Chain, note: &Path) -> Result<String, CliError> {
    let (env, _, state) = note_state(chain, note)?;
    let leaves = state.leaves_of(&env.note.commitment());
    let spent = state.spent.contains(&env.note.nullifier_hash());
    let mut out = String::new();
    if leaves.is_empty() {
        out.push_str("Not deposited (or the deposit is not on chain yet).\n");
    } else {
        let d = &state.deposits[leaves[0]];
        let age = now().saturating_sub(d.utime);
        out.push_str(&format!("Deposited: leaf {} ({} hours ago).\n", leaves[0], age / 3600));
        if leaves.len() > 1 {
            out.push_str(&format!("Deposited {} times: only one can ever be withdrawn.\n", leaves.len()));
        }
        if leaves[0] >= state.completed {
            out.push_str("Its insertion into the tree is still running; withdraw after it completes.\n");
        }
    }
    out.push_str(if spent { "Spent: yes, already withdrawn.\n" } else { "Spent: no.\n" });
    out.push_str(&format!("Anonymity set: {} deposits, {} withdrawn.\n", state.deposits.len(), state.spent.len()));
    Ok(out)
}

/// `withdraw --note <file> --recipient <address> [--relayer <url>]` (steps 9.6, 13.5): a local
/// proof, then either the withdraw message as a link for the user's own wallet (relayer =
/// recipient, fee = 0, question 18), or the body handed to a relayer, bound to its address and
/// its published fee (the recipient gets `denomination - fee`).
pub fn withdraw(
    chain: &dyn Chain,
    note: &Path,
    recipient: &str,
    relayer: Option<&str>,
) -> Result<(String, Vec<u8>), CliError> {
    let recipient = parse_address(recipient).map_err(|e| CliError::new(format!("--recipient: {e}")))?.address;
    let (env, info, state) = note_state(chain, note)?;
    let commitment = env.note.commitment();
    let nullifier_hash = env.note.nullifier_hash();
    if state.spent.contains(&nullifier_hash) {
        return Err(CliError::new("this note is already withdrawn"));
    }
    let leaves = state.leaves_of(&commitment);
    let leaf = *leaves.first().ok_or_else(|| CliError::new("this note is not deposited (or not on chain yet)"))?;
    if leaf >= state.completed {
        return Err(CliError::new("the deposit's insertion is still running; try again in a minute"));
    }
    // Only the pool's current root: an older one could single out this user (threat model IX2).
    if !state.current {
        return Err(CliError::new("the pool got new deposits while syncing; run the command again"));
    }

    // The shared prover (crates/prover, also the WASM build): pinned proving key, CSPRNG
    // blinding, local verification.
    let leaves: Vec<Fr> = state.deposits[..state.completed].iter().map(|d| d.commitment).collect();
    let note_text = env.to_note_string().map_err(|e| CliError::new(e.to_string()))?;
    let key =
        prover::load_proving_key(Network::Testnet, prover::TESTNET_PROVING_KEY).map_err(|e| CliError::new(e.0))?;
    let rcp = to_raw(&recipient);
    // The value to attach, and the base of the relayer fee (spec §18, §30).
    let min = match chain.get_method(&info.address, "getWithdrawMinValue", &[])?.as_slice() {
        [n] => n.as_u128()?,
        _ => return Err(CliError::new("getWithdrawMinValue returned an unexpected stack")),
    };
    if min == 0 || min > crate::pool::MAX_WITHDRAW_MIN {
        return Err(CliError::new("the pool's withdraw minimum is outside the expected range"));
    }
    // Through a relayer: its terms first, checked against this pool (RL2, RL10).
    let terms = match relayer {
        Some(url) => {
            let t = crate::relayer_client::terms(url, &info.address)?;
            crate::relayer_client::accept_terms(&t, &info.address, info.denomination, min)?;
            Some((url, t))
        }
        None => None,
    };
    let (rel, fee) = match &terms {
        Some((_, t)) => (to_raw(&t.relayer), t.fee),
        None => (rcp.clone(), 0),
    };
    let out = prover::prove(&key, &note_text, &leaves, &rcp, &rel, fee).map_err(|e| CliError::new(e.0))?;
    if out.root != state.root || out.leaf != leaf || out.nullifier_hash != nullifier_hash {
        return Err(CliError::new("internal: the proof is not for the synced tree"));
    }
    let boc = out.body_boc;

    let mut warnings = Vec::new();
    if terms.is_none() {
        warnings.push(
            "The wallet that sends this message is public on chain as its sender. Sending it from your own wallet \
             links that wallet to this withdrawal: use one with no connection to your deposit, or a relayer \
             (--relayer <url>)."
                .to_string(),
        );
    } else {
        warnings.push(
            "The relayer sees your IP address and when you withdraw: reach it through Tor if that matters.".to_string(),
        );
    }
    let d = &state.deposits[leaf];
    if d.depositor == Some(recipient) {
        warnings.push("The recipient is the address that made the deposit: this links them directly.".into());
    }
    if now().saturating_sub(d.utime) < MIN_DELAY_SECS {
        warnings.push("Less than 24 hours since the deposit: timing alone can link the two.".into());
    }
    if state.deposits.len() < SMALL_SET {
        warnings.push(format!("Small anonymity set: only {} deposits in this pool.", state.deposits.len()));
    }
    let mut out = format!("{INSECURE}\n\nWarnings:\n");
    for w in &warnings {
        out.push_str(&format!("  - {w}\n"));
    }
    if let Some((url, t)) = terms {
        crate::relayer_client::submit(url, &t.pool, &boc)?;
        out.push_str(&format!(
            "\nProof made locally and checked, and handed to the relayer, which sent it.\n\
             Recipient {} ({}) gets {} TON; the relayer {} gets its fee of {} TON.\n\
             Check it later with: tonpool status --note <file>\n",
            to_friendly(&recipient, false, true),
            to_raw(&recipient),
            ton(info.denomination - t.fee),
            to_friendly(&t.relayer, false, true),
            ton(t.fee),
        ));
        return Ok((out, boc));
    }
    out.push_str(&format!(
        "\nProof made locally and checked. Recipient {} ({}) gets {} TON.\n\
         Send exactly {} TON (the pool's current minimum; the rest comes back to the sender).\n\n\
         Open in your wallet:\n{}\n\nOr send this body (base64 BOC) with {min} nanoton:\n{}\n",
        to_friendly(&recipient, false, true),
        to_raw(&recipient),
        ton(info.denomination),
        ton(min),
        transfer_link(Network::Testnet, &info.address, min, &boc),
        base64_encode(&boc, false),
    ));
    Ok((out, boc))
}
