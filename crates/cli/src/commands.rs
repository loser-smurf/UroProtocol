//! The commands. Each returns what it would print; none prints a note or a secret.

use std::fs::OpenOptions;
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use ark_std::rand::{SeedableRng, rngs::StdRng};
use common::ext_data::ExtData;
use common::field::to_hex;
use common::messages::{ProofBytes, deposit_body, withdraw_body};
use common::note::{Network, Note, NoteEnvelope, TonAddress};
use common::ton_address::{base64_encode, parse_address, to_friendly, to_raw};
use common::ton_cell::serialize_boc;
use zeroize::{Zeroize, Zeroizing};

use crate::CliError;
use crate::chain::Chain;
use crate::pool::{DEPTH, PoolInfo, ton, transfer_link, verify_pool};
use crate::sync::{PoolState, sync};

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
    let amount = info.denomination + info.deposit_fee;
    let boc = serialize_boc(&deposit_body(&commitment));
    Ok(format!(
        "{INSECURE}\n\nDeposit exactly {} TON ({} denomination + {} fee) to the pool {}.\n\
         Any other amount is rejected and returned minus gas.\n\n\
         Open in your wallet:\n{}\n\nOr send this body (base64 BOC) with exactly {amount} nanoton:\n{}\n\n\
         Current anonymity set: {} deposits. Withdraw later, to a new address, not the one you deposit from.\n",
        ton(amount),
        ton(info.denomination),
        ton(info.deposit_fee),
        to_friendly(&info.address, true, true),
        transfer_link(&info.address, amount, &boc),
        base64_encode(&boc, false),
        state.deposits.len(),
    ))
}

/// `sync --pool <address>` (step 9.4).
pub fn sync_cmd(chain: &dyn Chain, pool: &str) -> Result<String, CliError> {
    let info = verify_pool(chain, &pool_arg(pool)?)?;
    let state = sync(chain, &info.address)?;
    Ok(format!(
        "Pool {}: {} deposits ({} inserted), {} withdrawn.\nRoot {} matches the pool.\n",
        to_friendly(&info.address, true, true),
        state.deposits.len(),
        state.completed,
        state.spent.len(),
        to_hex(&state.root),
    ))
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn note_state(chain: &dyn Chain, note: &Path) -> Result<(NoteEnvelope, PoolInfo, PoolState), CliError> {
    let env = load_note(note)?;
    let info = pool_of(chain, &env)?;
    let state = sync(chain, &info.address)?;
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

/// `withdraw --note <file> --recipient <address>` (step 9.6): a local proof, then the
/// withdraw message as a link for the user's own wallet (with a warning), or the relayer path
/// (step 13, not yet). Self-withdrawal: relayer = recipient, fee = 0 (question 18).
pub fn withdraw(
    chain: &dyn Chain,
    note: &Path,
    recipient: &str,
    relayer: Option<&str>,
) -> Result<(String, Vec<u8>), CliError> {
    if relayer.is_some() {
        return Err(CliError::new("withdrawal through a relayer is not available yet (step 13)"));
    }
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

    let tree = state.tree()?;
    let root = tree.root();
    if root != state.root {
        return Err(CliError::new("internal: tree root mismatch"));
    }
    let ext =
        ExtData::new(NETWORK, info.address, recipient, recipient, 0).map_err(|e| CliError::new(format!("{e:?}")))?;
    let public = withdraw::PublicInputs { root, nullifier_hash, ext_data_hash: ext.hash() };
    let private = withdraw::PrivateInputs {
        nullifier: env.note.nullifier(),
        secret: env.note.secret(),
        path: tree.path(leaf as u64).map_err(|_| CliError::new("no Merkle path for the leaf"))?,
    };
    let (pk, vk) = withdraw::insecure_setup(DEPTH).map_err(|_| CliError::new("setup failed"))?;
    // Proof blinding: ChaCha seeded from the OS CSPRNG (never a fixed seed).
    let mut seed = Zeroizing::new([0u8; 32]);
    getrandom::fill(seed.as_mut()).map_err(|_| CliError::new("random number generator failed"))?;
    let mut rng = StdRng::from_seed(*seed);
    let proof = withdraw::prove(&pk, DEPTH, public, private, &mut rng).map_err(|_| CliError::new("proving failed"))?;
    if !withdraw::verify(&vk, &public, &proof).map_err(|_| CliError::new("verification failed"))? {
        return Err(CliError::new("internal: the proof does not verify"));
    }
    let points = proof_bytes(&proof)?;
    let body = withdraw_body(&points, &root, &nullifier_hash, &recipient, &recipient, 0);
    let boc = serialize_boc(&body);
    let min = match chain.get_method(&info.address, "getWithdrawMinValue", &[])?.as_slice() {
        [n] => n.as_u128()?,
        _ => return Err(CliError::new("getWithdrawMinValue returned an unexpected stack")),
    };

    let mut warnings = vec![
        "The wallet that sends this message is public on chain as its sender. Sending it from your own wallet \
         links that wallet to this withdrawal: use one with no connection to your deposit, or wait for the \
         relayer (step 13)."
            .to_string(),
    ];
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
    out.push_str(&format!(
        "\nProof made locally and checked. Recipient {} ({}) gets {} TON.\n\
         Send exactly {} TON (the pool's current minimum; the rest comes back to the sender).\n\n\
         Open in your wallet:\n{}\n\nOr send this body (base64 BOC) with {min} nanoton:\n{}\n",
        to_friendly(&recipient, false, true),
        to_raw(&recipient),
        ton(info.denomination),
        ton(min),
        transfer_link(&info.address, min, &boc),
        base64_encode(&boc, false),
    ));
    Ok((out, boc))
}

fn proof_bytes(proof: &ark_groth16::Proof<ark_bls12_381::Bls12_381>) -> Result<ProofBytes, CliError> {
    use ark_serialize::CanonicalSerialize;
    let ser = |p: &dyn Fn(&mut Vec<u8>) -> Result<(), ark_serialize::SerializationError>| -> Result<Vec<u8>, CliError> {
        let mut v = Vec::new();
        p(&mut v).map_err(|_| CliError::new("proof serialization failed"))?;
        Ok(v)
    };
    let a = ser(&|v| proof.a.serialize_compressed(v))?;
    let b = ser(&|v| proof.b.serialize_compressed(v))?;
    let c = ser(&|v| proof.c.serialize_compressed(v))?;
    let bad = |_| CliError::new("unexpected proof point size");
    Ok(ProofBytes {
        a: a.as_slice().try_into().map_err(bad)?,
        b: b.as_slice().try_into().map_err(bad)?,
        c: c.as_slice().try_into().map_err(bad)?,
    })
}
