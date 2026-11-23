//! The pool's deposit and spent lists and their checks, with no network access (steps 9, 11,
//! 12). The CLI and the indexer fetch data natively, the web client through `fetch`; all of
//! them parse and check it with this crate, so the browser runs the same checks as the CLI
//! (threat model CL7, IX1-IX13, FE11).

#![forbid(unsafe_code)]

pub mod check;
pub mod client;
pub mod history;
pub mod pool;
pub mod snapshot;
pub mod tx;

/// Error: a message for the user. Never contains note contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl Error {
    /// New error with a message.
    pub fn new(msg: impl Into<String>) -> Self {
        Error(msg.into())
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}
