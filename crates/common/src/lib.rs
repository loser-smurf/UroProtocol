//! Reference implementation shared by the circuit, the contract tests and the client:
//! canonical field encoding, Poseidon, the incremental Merkle tree, the note format and
//! the shared test vectors.
//!
//! Nothing here makes network calls or logs data. Secret values never appear in errors
//! or `Debug` output.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod ext_data;
pub mod field;
pub mod merkle;
pub mod messages;
pub mod note;
pub mod poseidon;
pub mod ton_address;
pub mod ton_cell;
pub mod vectors;
