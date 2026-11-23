//! `tonpool` CLI (step 9). **TESTNET ONLY, INSECURE setup**: the proving key comes from the
//! fixed-seed test setup, so proofs for this pool can be forged by anyone.
//!
//! Commands: `note new`, `deposit`, `sync`, `status`, `withdraw`. Every command returns its
//! output as a string (tests read it); none of them ever prints a note or a secret.
//!
//! Network use: all transactions of the pool and the pool's getters, and (with
//! `TONPOOL_INDEXER`) the indexer's whole snapshot; nothing else (spec §13, §25, threat model
//! CL9, IX6). Notes and proofs are made locally.

#![forbid(unsafe_code)]

pub mod chain;
pub mod commands;
pub mod pool;
pub mod relayer_client;
pub mod snapshot;
pub mod sync;

/// CLI error: a message for the user. Never contains note contents.
pub use poolsync::Error as CliError;
