// Nullifier contract (step 7.1): one contract per nullifier hash, at the address computed
// from this code and the data `{ pool, nullifierHash, spent: false }`.
//
// - Only `pool` may send `MarkSpent`. Anything else (other sender, unknown opcode, empty body,
//   trailing data) throws before any state change (threat model N1, N4).
// - `MarkSpent` on an unspent nullifier sets `spent = true` and replies `SpentOk`; on a spent one
//   it replies `AlreadySpent` and changes nothing (N2).
// - Anyone may deploy the canonical StateInit in advance: the contract then exists with
//   `spent = false` and the pool can still mark it (N3). A StateInit with `spent = true` or
//   another pool lives at a different address.
// - The contract always keeps NULLIFIER_RESERVE on its balance for storage. If it were frozen
//   and deleted for storage debt, the canonical StateInit (spent = false) could be deployed
//   again at the same address: a double spend (N5). Replies carry only what is above the
//   reserve; if the incoming value cannot fund the reserve, the transaction fails and the
//   pool's bounceable `MarkSpent` comes back.
// - Replies are non-bounceable: the nullifier never has to undo `spent = true`.

enum NullifierErrors {
    /// `MarkSpent` not sent by the pool.
    NotPool = 501
    /// The message has no body.
    EmptyBody = 502
}

/// Balance the contract keeps for storage (spec §12). Measured storage fee is far below
/// this per year; see tests/nullifier.test.tolk.
const NULLIFIER_RESERVE = 10000000 // 0.01 TON

contract Nullifier {
    description: "UroProtocol nullifier record (one per nullifier hash)"
    storage: NullifierStorage
    incomingMessages: NullifierMessage
}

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

type NullifierMessage = MarkSpent

fun onInternalMessage(in: InMessage) {
    assert (!in.body.isEmpty()) throw NullifierErrors.EmptyBody;
    // Non-lazy parse: an unknown opcode or trailing data throws.
    val msg = NullifierMessage.fromSlice(in.body);
    var st = NullifierStorage.fromCell(contract.getData());
    match (msg) {
        MarkSpent => {
            assert (in.senderAddress == st.pool) throw NullifierErrors.NotPool;
            val wasSpent = st.spent;
            if (!wasSpent) {
                st.spent = true;
                contract.setData(st.toCell());
            }
            // Keep the reserve (or the existing balance, if larger) on the contract.
            val before = contract.getOriginalBalance() - in.valueCoins;
            reserveGramsOnBalance(
                max(before, NULLIFIER_RESERVE),
                RESERVE_MODE_EXACT_AMOUNT | RESERVE_MODE_BOUNCE_ON_ACTION_FAIL,
            );
            val reply = wasSpent
                ? createMessage({
                    bounce: false,
                    value: 0,
                    dest: st.pool,
                    body: AlreadySpent { nullifierHash: st.nullifierHash },
                })
                : createMessage({
                    bounce: false,
                    value: 0,
                    dest: st.pool,
                    body: SpentOk { nullifierHash: st.nullifierHash },
                });
            // SAFETY: the reserve above keeps max(previous balance, NULLIFIER_RESERVE) on the
            // contract and bounces the transaction if it cannot; the reply carries only the rest
            // of the pool's message value back to the pool.
            reply.send(SEND_MODE_CARRY_ALL_BALANCE | SEND_MODE_BOUNCE_ON_ACTION_FAIL);
        }
    }
}

get fun isSpent(): bool {
    return NullifierStorage.fromCell(contract.getData()).spent;
}

get fun getNullifierHash(): int {
    return NullifierStorage.fromCell(contract.getData()).nullifierHash;
}

get fun getPool(): address {
    return NullifierStorage.fromCell(contract.getData()).pool;
}
