// Types shared by the nullifier contract and the pool: the nullifier's storage layout (which
// fixes its address) and the messages between them. Changing anything here changes every
// nullifier address; regenerate crates/common/vectors/nullifier_code.boc and the vectors
// (npm run gen:nullifier-code).

/// Balance the contract keeps for storage (spec §12); also part of the pool's withdraw
/// budget (spec §18). Measured storage fee is far below
/// this per year; see tests/nullifier.test.tolk.
const NULLIFIER_RESERVE = 10000000 // 0.01 TON

struct NullifierStorage {
    /// The only address allowed to send `MarkSpent`.
    pool: address
    /// The nullifier hash this contract records.
    nullifierHash: uint256
    /// Whether the note was withdrawn. `false` in the canonical StateInit.
    spent: bool
}

/// What the pool needs to finish a withdrawal when the nullifier replies. Defined by the pool;
/// the nullifier never parses it, it only echoes the cell back unchanged.
struct NullifierPayout {
    recipient: address
    relayer: address
    fee: uint128
    /// Sender of the withdraw message; receives the leftover value (spec §14).
    origin: address
}

/// From the pool: mark the nullifier as spent. `nullifierHash` must equal the contract's own;
/// `payout` is echoed back in the reply. The payout is in a ref: the whole body does not fit
/// one cell.
struct (0x55524f4d) MarkSpent {
    nullifierHash: uint256
    payout: Cell<NullifierPayout>
}

/// To the pool: the nullifier was unspent and is now spent; `payout` as received.
struct (0x55524f53) SpentOk {
    nullifierHash: uint256
    payout: Cell<NullifierPayout>
}

/// To the pool: the nullifier was already spent; nothing changed; `payout` as received.
struct (0x55524f41) AlreadySpent {
    nullifierHash: uint256
    payout: Cell<NullifierPayout>
}
