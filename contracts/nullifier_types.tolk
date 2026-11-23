// Types shared by the nullifier contract and the pool: the nullifier's storage layout (which
// fixes its address) and the messages between them. Changing anything here changes every
// nullifier address; regenerate crates/common/vectors/nullifier_code.boc and the vectors
// (npm run gen:nullifier-code).

struct NullifierStorage {
    /// The only address allowed to send `MarkSpent`.
    pool: address
    /// The nullifier hash this contract records.
    nullifierHash: uint256
    /// Whether the note was withdrawn. `false` in the canonical StateInit.
    spent: bool
}

/// From the pool: mark the nullifier as spent. No payload.
struct (0x55524f4d) MarkSpent {}

/// To the pool: the nullifier was unspent and is now spent.
struct (0x55524f53) SpentOk {
    nullifierHash: uint256
}

/// To the pool: the nullifier was already spent; nothing changed.
struct (0x55524f41) AlreadySpent {
    nullifierHash: uint256
}
