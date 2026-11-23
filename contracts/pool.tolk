// Privacy pool for native TON. Implemented: storage, deploy, opcode dispatch and deposit
// (steps 6.1-6.4). Withdraw is not implemented yet.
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
// - Deposit: exact body, canonical commitment, exact value; the leaf is inserted over several
//   transactions (spec #2) through payload-free `ContinueInsert` self-messages that anyone may
//   also send. Every transaction that runs a step reserves the pool's previous balance (plus
//   the denomination for a deposit), so gas is always paid from the incoming message, never from
//   pooled funds (threat model S1).
// - Each accepted deposit emits one external log: topic DEPOSIT_LOG_TOPIC in the destination,
//   body `commitment | leafIndex` and nothing else (no sender, no time, no amount; L1-L4).
//
// Spec decisions #3-#6 are still pending: the parameter values used in tests are working
// assumptions, not approved choices.

import "@contracts/merkle_tree"
import "@contracts/nullifier_types"
import "@contracts/poseidon_constants"
import "@gen/Nullifier.code"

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
/// deposits have the same shape.
struct (0x55524f44) Deposit {
    commitment: uint256
}

/// Runs the next step of the pending insertion. No payload: the step reads everything from
/// storage, so any sender gets the same deterministic result (spec #2). Sent by the pool to
/// itself, and accepted from anyone to resume a stuck insertion.
struct (0x55524f43) ContinueInsert {}

type PoolMessage = Init | Deposit | ContinueInsert

/// Topic of the deposit log, carried in the external destination (`ExtOutLogBucket`), so the
/// body holds only protocol data. Future withdraw logs get their own topic.
const DEPOSIT_LOG_TOPIC = 0x55524f44

/// Body of the deposit log: exactly 256 + 64 bits, no refs. This is all an indexer needs to
/// rebuild the tree; it holds nothing that identifies the depositor.
struct DepositLog {
    commitment: uint256
    leafIndex: uint64
}

fun checkCommitment(commitment: int) {
    assert (commitment < BLS_R) throw PoolErrors.CommitmentNotCanonical;
}

/// Strict parse of a deposit body: opcode, exactly 256 bits of commitment, no further bits or
/// refs, and `commitment < r`. Throws before any state is touched.
fun parseDeposit(body: slice): Deposit {
    // Non-lazy parse with the default end check: trailing bits or refs throw.
    val deposit = Deposit.fromSlice(body);
    checkCommitment(deposit.commitment);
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

/// Hashes the next `levelsPerStep` levels, saves the state and, if levels remain, sends the
/// pool a `ContinueInsert` carrying everything above `keep`. `keep` is the balance the pool must
/// hold after this transaction; the reserve fails the transaction (and bounces a bounceable
/// message) if the incoming value did not cover this step's gas.
fun runInsertStep(mutate st: PoolStorage, keep: coins) {
    var tree = st.tree!;
    val done = tree.continueInsert(st.depth, st.historySize, st.levelsPerStep);
    st.tree = tree;
    contract.setData(st.toCell());
    reserveGramsOnBalance(keep, RESERVE_MODE_EXACT_AMOUNT | RESERVE_MODE_BOUNCE_ON_ACTION_FAIL);
    if (!done) {
        val continueMessage = createMessage({
            bounce: false,
            value: 0,
            dest: contract.getAddress(),
            body: ContinueInsert {},
        });
        // SAFETY: the reserve above keeps `keep` (the balance before this message, plus the
        // denomination for a deposit) on the pool and bounces the transaction if it cannot, so
        // this send carries only the unspent part of the incoming value. The destination is
        // the pool itself and the message is non-bounceable: nothing leaves the pool.
        continueMessage.send(SEND_MODE_CARRY_ALL_BALANCE);
    }
}

/// Balance the pool held before a message carrying `valueCoins` was credited.
fun balanceBeforeMessage(valueCoins: coins): coins {
    return contract.getOriginalBalance() - valueCoins;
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
        Deposit => {
            assert (st.tree != null) throw PoolErrors.NotInitialized;
            checkCommitment(msg.commitment);
            checkDepositValue(st, in.valueCoins, in.valueExtra);
            var tree = st.tree;
            // Throws InsertPending or TreeFull without changing anything.
            val leafIndex = tree.startInsert(msg.commitment, st.depth, st.historySize);
            st.tree = tree;
            val depositLog = createExternalLogMessage({
                dest: ExtOutLogBucket { topic: DEPOSIT_LOG_TOPIC },
                body: DepositLog {
                    commitment: msg.commitment,
                    leafIndex,
                },
            });
            // Its forward fee is covered by the deposit fee: the reserve below is absolute.
            depositLog.send(SEND_MODE_REGULAR | SEND_MODE_BOUNCE_ON_ACTION_FAIL);
            runInsertStep(mutate st, balanceBeforeMessage(in.valueCoins) + st.denomination);
        }
        ContinueInsert => {
            assert (st.tree != null) throw PoolErrors.NotInitialized;
            // Throws NoPendingInsert if nothing is pending.
            runInsertStep(mutate st, balanceBeforeMessage(in.valueCoins));
        }
    }
}

/// Address of the nullifier contract for `nullifierHash` under `pool`: the canonical StateInit
/// `{ code: Nullifier, data: { pool, nullifierHash, spent: false } }` in the pool's workchain.
/// Must match the client's computation (crates/common/src/ton_cell.rs) bit for bit.
fun nullifierAddressFor(pool: address, nullifierHash: int): address {
    val data = NullifierStorage {
        pool,
        nullifierHash,
        spent: false,
    }.toCell();
    return AutoDeployAddress {
        workchain: pool.getWorkchain(),
        stateInit: ContractState {
            code: nullifierCompiledCode(),
            data,
        },
    }.calculateAddress();
}

/// Address of this pool's nullifier contract for `nullifierHash`. Deliberately not exposed as a
/// get-method: a client asking a remote node for it would reveal its nullifier hash.
fun nullifierAddress(nullifierHash: int): address {
    return nullifierAddressFor(contract.getAddress(), nullifierHash);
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
