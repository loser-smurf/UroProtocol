// Privacy pool for native TON: skeleton (step 6.1). Storage, deploy and opcode dispatch only;
// deposit and withdraw are not implemented yet.
//
// - All parameters come from the StateInit. There is no admin, owner, setter or upgrade path.
// - The canonical initial data holds the parameters and `tree = null`. The empty tree is built
//   by `Init` from constants in code, never taken from the StateInit: a deployer who planted a
//   fake root or filled subtrees would get a different address (threat model P1).
// - `Init` validates the parameters and runs exactly once. A deploy with bad parameters fails
//   and leaves the account uninitialised (P2, P3).
// - Every message body is parsed strictly. An empty body, a text comment, an unknown opcode or
//   trailing data throws before any state change, so a bounceable message gets its value back
//   (P4).
//
// Spec decisions #3-#6 are still pending: the parameter values used in tests are working
// assumptions, not approved choices.

import "@contracts/merkle_tree"
import "@contracts/poseidon_constants"

enum PoolErrors {
    /// The message has no body (plain transfer).
    EmptyBody = 401
    /// `Init` was already processed.
    AlreadyInitialized = 402
    /// `Init` has not been processed yet.
    NotInitialized = 403
    /// A parameter in the StateInit is out of range.
    BadParams = 404
    /// Deposit commitment is not a canonical field element (>= r).
    CommitmentNotCanonical = 405
    /// Deposit value is not exactly `denomination + depositFee`.
    WrongDepositValue = 406
    /// Extra currencies attached; the pool takes native TON only.
    ExtraCurrenciesNotAccepted = 407
}

/// Largest value a message can carry: `coins` is VarUInteger 16 (120 bits).
const MAX_COINS = (1 << 120) - 1

contract Pool {
    description: "UroProtocol privacy pool for native TON (skeleton, testnet only)"
    storage: PoolStorage
    incomingMessages: PoolMessage
}

struct PoolStorage {
    /// Amount paid out per withdrawal and taken per deposit, in nanoton.
    denomination: coins
    /// Gas and storage part a depositor adds on top of the denomination (spec #5, pending).
    depositFee: coins
    /// Tree depth, 1..=MERKLE_MAX_DEPTH.
    depth: uint8
    /// Size of the roots history, 1..=255.
    historySize: uint8
    /// Tree levels hashed per transaction, 1..=depth.
    levelsPerStep: uint8
    /// Null until `Init`; built only by `Init`.
    tree: MerkleTree?
}

/// One-shot deploy message: validates the parameters and builds the empty tree. No payload.
struct (0x55524f49) Init {}

/// Deposit: one 256-bit commitment, nothing else (no refs, no extra bits, no comment), so all
/// deposits have the same shape. Parsed by [parseDeposit]; not yet accepted by the dispatcher
/// (the value check and insertion come with the handler).
struct (0x55524f44) Deposit {
    commitment: uint256
}

type PoolMessage = Init

/// Strict parse of a deposit body: opcode, exactly 256 bits of commitment, no further bits or
/// refs, and `commitment < r`. Throws before any state is touched.
fun parseDeposit(body: slice): Deposit {
    // Non-lazy parse with the default end check: trailing bits or refs throw.
    val deposit = Deposit.fromSlice(body);
    assert (deposit.commitment < BLS_R) throw PoolErrors.CommitmentNotCanonical;
    return deposit;
}

fun checkPoolParams(st: PoolStorage) {
    assert (st.denomination > 0) throw PoolErrors.BadParams;
    // Otherwise no message could carry a deposit and the pool would be unusable.
    assert (st.denomination + st.depositFee <= MAX_COINS) throw PoolErrors.BadParams;
    assert (st.depth >= 1 && st.depth <= MERKLE_MAX_DEPTH) throw PoolErrors.BadParams;
    assert (st.historySize >= 1 && st.historySize <= 255) throw PoolErrors.BadParams;
    assert (st.levelsPerStep >= 1 && st.levelsPerStep <= st.depth) throw PoolErrors.BadParams;
}

/// A deposit must carry exactly `denomination + depositFee` nanoton and nothing else. Any other
/// amount is rejected (a bounceable message gets it back), never kept or partly refunded:
/// a refund would be a second message whose amount differs per user (fingerprint).
fun checkDepositValue(st: PoolStorage, valueCoins: coins, valueExtra: ExtraCurrenciesMap) {
    assert (valueExtra.isEmpty()) throw PoolErrors.ExtraCurrenciesNotAccepted;
    assert (valueCoins == st.denomination + st.depositFee) throw PoolErrors.WrongDepositValue;
}

fun onInternalMessage(in: InMessage) {
    assert (!in.body.isEmpty()) throw PoolErrors.EmptyBody;
    // Non-lazy parse: an unknown opcode or trailing data throws.
    val msg = PoolMessage.fromSlice(in.body);
    var st = PoolStorage.fromCell(contract.getData());
    match (msg) {
        Init => {
            assert (st.tree == null) throw PoolErrors.AlreadyInitialized;
            checkPoolParams(st);
            st.tree = MerkleTree.create(st.depth, st.historySize);
            contract.setData(st.toCell());
        }
    }
}

/// Storage of an initialised pool; throws `NotInitialized` otherwise.
fun loadInitialized(): (PoolStorage, MerkleTree) {
    val st = PoolStorage.fromCell(contract.getData());
    assert (st.tree != null) throw PoolErrors.NotInitialized;
    return (st, st.tree);
}

get fun getDenomination(): coins {
    val (st, _) = loadInitialized();
    return st.denomination;
}

get fun getDepositFee(): coins {
    val (st, _) = loadInitialized();
    return st.depositFee;
}

/// Latest root of the tree.
get fun getRoot(): int {
    val (st, tree) = loadInitialized();
    return tree.root(st.historySize);
}

/// Index of the next leaf (= number of completed insertions).
get fun getNextIndex(): int {
    val (_, tree) = loadInitialized();
    return tree.nextIndex;
}

/// Whether `root` is one of the last `historySize` roots. 0 is never a known root.
get fun isKnownRoot(root: int): bool {
    val (st, tree) = loadInitialized();
    return tree.isKnownRoot(root, st.historySize);
}
