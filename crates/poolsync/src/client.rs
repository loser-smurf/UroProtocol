//! What a client shows for a note (steps 9.5, 12.5, 12.6): deposited or not, spent or not, the
//! anonymity set, and the warnings before a withdrawal. Computed from a checked history only;
//! nothing here asks the network about a particular note (spec §13, threat model FE6).

use common::note::{NoteEnvelope, TonAddress};
use serde_json::Value;

use crate::Error;
use crate::check::Checked;
use crate::history::{History, collect};
use crate::tx::{Tx, parse_tx};

/// Withdrawing sooner than this after the deposit is flagged (timing correlation).
pub const MIN_DELAY_SECS: u64 = 24 * 3600;
/// Anonymity sets smaller than this are flagged.
pub const SMALL_SET: usize = 20;

/// Transactions from toncenter: a JSON array of `ext.transaction`, oldest first or in any
/// order (they are sorted by logical time here).
pub fn transactions_from_json(text: &str) -> Result<Vec<Tx>, Error> {
    let v: Value = serde_json::from_str(text).map_err(|_| Error::new("transactions are not JSON"))?;
    let items = v.as_array().ok_or_else(|| Error::new("transactions are not a list"))?;
    let mut txs = items.iter().map(parse_tx).collect::<Result<Vec<_>, _>>()?;
    txs.sort_by_key(|t| t.lt);
    for w in txs.windows(2) {
        if w[0].lt == w[1].lt {
            return Err(Error::new("a transaction is listed twice"));
        }
    }
    Ok(txs)
}

/// The pool's lists from its full history (toncenter JSON).
pub fn history_from_transactions(text: &str, pool: &TonAddress) -> Result<History, Error> {
    collect(pool, &transactions_from_json(text)?)
}

/// A note against a checked history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteView {
    /// Leaf of the note's commitment (the first one, if deposited twice).
    pub leaf: Option<usize>,
    /// How many leaves hold the commitment (more than one: only one can be withdrawn).
    pub copies: usize,
    /// Its insertion is still running.
    pub pending: bool,
    /// Time of the deposit transaction.
    pub deposit_utime: Option<u64>,
    /// Sender of the deposit (public on chain).
    pub depositor: Option<TonAddress>,
    /// The pool has paid this note out.
    pub spent: bool,
    /// Deposits in the pool.
    pub anonymity_set: usize,
    /// Withdrawals from the pool.
    pub withdrawn: usize,
}

/// Where `env` stands in `history` (already checked as `checked`). The note must be for
/// `pool`.
pub fn note_view(
    env: &NoteEnvelope,
    pool: &TonAddress,
    history: &History,
    checked: &Checked,
) -> Result<NoteView, Error> {
    if env.pool != *pool {
        return Err(Error::new("this note is for another pool"));
    }
    let commitment = env.note.commitment();
    let leaves: Vec<usize> =
        history.deposits.iter().enumerate().filter(|(_, d)| d.commitment == commitment).map(|(i, _)| i).collect();
    let leaf = leaves.first().copied();
    let d = leaf.map(|i| &history.deposits[i]);
    Ok(NoteView {
        leaf,
        copies: leaves.len(),
        pending: leaf.is_some_and(|i| i >= checked.completed),
        deposit_utime: d.map(|d| d.utime),
        depositor: d.and_then(|d| d.depositor),
        spent: history.spent.contains(&env.note.nullifier_hash()),
        anonymity_set: history.deposits.len(),
        withdrawn: history.spent.len(),
    })
}

/// A warning shown before a withdrawal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// Stable code for the UI and tests.
    pub code: &'static str,
    /// Text for the user.
    pub text: String,
}

/// Warnings before withdrawing `view` to `recipient` at time `now`, sent from the user's own
/// wallet when `own_wallet` (threat model CL11, FE13).
pub fn withdraw_warnings(view: &NoteView, recipient: &TonAddress, own_wallet: bool, now: u64) -> Vec<Warning> {
    let mut out = Vec::new();
    if own_wallet {
        out.push(Warning {
            code: "own-wallet",
            text: "The wallet that sends the withdrawal is public on chain as its sender, and the TON Connect bridge \
                   sees your IP address. Sending it from your own wallet links that wallet to this withdrawal: use one \
                   with no connection to your deposit, or wait for the relayer."
                .into(),
        });
    }
    if view.depositor == Some(*recipient) {
        out.push(Warning {
            code: "recipient-is-depositor",
            text: "The recipient is the address that made the deposit: this links them directly.".into(),
        });
    }
    if let Some(t) = view.deposit_utime
        && now.saturating_sub(t) < MIN_DELAY_SECS
    {
        out.push(Warning {
            code: "recent-deposit",
            text: "Less than 24 hours since the deposit: timing alone can link the two.".into(),
        });
    }
    if view.anonymity_set < SMALL_SET {
        out.push(Warning {
            code: "small-set",
            text: format!("Small anonymity set: only {} deposits in this pool.", view.anonymity_set),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Deposit;
    use ark_bls12_381::Fr;
    use common::note::{Network, Note};

    fn env(pool: TonAddress) -> NoteEnvelope {
        NoteEnvelope { network: Network::Testnet, pool, denomination: 1_000_000_000, note: Note::generate().unwrap() }
    }

    fn addr(b: u8) -> TonAddress {
        TonAddress { workchain: 0, hash: [b; 32] }
    }

    fn history_with(env: &NoteEnvelope, at: usize, total: usize, utime: u64) -> History {
        let deposits = (0..total)
            .map(|i| Deposit {
                commitment: if i == at { env.note.commitment() } else { Fr::from(100 + i as u64) },
                utime,
                depositor: Some(addr(0x55)),
            })
            .collect();
        History { deposits, spent: vec![] }
    }

    #[test]
    fn view_and_warnings() {
        let pool = addr(1);
        let e = env(pool);
        let h = history_with(&e, 2, 3, 1_000);
        let checked = Checked { completed: 3, root: Fr::from(0u64), current: true };
        let v = note_view(&e, &pool, &h, &checked).unwrap();
        assert_eq!((v.leaf, v.copies, v.pending, v.spent, v.anonymity_set), (Some(2), 1, false, false, 3));
        let codes = |w: Vec<Warning>| w.into_iter().map(|w| w.code).collect::<Vec<_>>();
        // Recipient = depositor, an hour after the deposit, 3 deposits, own wallet: all four.
        assert_eq!(
            codes(withdraw_warnings(&v, &addr(0x55), true, 1_000 + 3600)),
            ["own-wallet", "recipient-is-depositor", "recent-deposit", "small-set"]
        );
        // Other recipient, two days later, through a relayer: only the small set remains.
        assert_eq!(codes(withdraw_warnings(&v, &addr(0x66), false, 1_000 + 2 * 86_400)), ["small-set"]);
        // The last deposit still inserting.
        let pending = Checked { completed: 2, ..checked };
        assert!(note_view(&e, &pool, &h, &pending).unwrap().pending);
        // A note for another pool is refused.
        assert!(note_view(&e, &addr(2), &h, &checked).is_err());
    }

    #[test]
    fn spent_and_absent() {
        let pool = addr(1);
        let e = env(pool);
        let mut h = history_with(&e, 0, 1, 1);
        let checked = Checked { completed: 1, root: Fr::from(0u64), current: true };
        h.spent.push(e.note.nullifier_hash());
        assert!(note_view(&e, &pool, &h, &checked).unwrap().spent);
        let other = env(pool);
        let v = note_view(&other, &pool, &h, &checked).unwrap();
        assert_eq!((v.leaf, v.spent, v.withdrawn), (None, false, 1));
    }

    #[test]
    fn transactions_json_is_strict() {
        assert!(transactions_from_json("{}").is_err());
        assert!(transactions_from_json("[{\"utime\":1}]").is_err());
        assert_eq!(transactions_from_json("[]").unwrap().len(), 0);
    }
}
