// Privacy pool for native TON. Implemented: storage, deploy, opcode dispatch, deposit
// (steps 6.1-6.8), the withdraw checks (7.3), `MarkSpent` to the nullifier (7.4), the payout on
// `SpentOk` (7.5), and the refund to `origin` on `AlreadySpent` or a bounced `MarkSpent` (7.6).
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
//   transactions (spec #2) through `ContinueInsert` self-messages that anyone may also send.
//   Every transaction that runs a step reserves the pool's previous balance (plus the
//   denomination and the storage share for a deposit), so gas is always paid from the incoming
//   message, never from pooled funds (threat model S1). The last step refunds what is left to
//   whoever funded the chain (spec §26, threat model RF1-RF8).
// - Each accepted deposit emits one external log: topic DEPOSIT_LOG_TOPIC in the destination,
//   body `commitment | leafIndex` and nothing else (no sender, no time, no amount; L1-L4).
//
// Spec decisions #3-#6 are still pending: the parameter values used in tests are working
// assumptions, not approved choices.

import "@stdlib/gas-payments"
import "@contracts/merkle_tree"
import "@contracts/nullifier_types"
import "@contracts/poseidon_constants"
import "@contracts/withdraw_verifier"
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
    /// Deposit value is not exactly `depositValue()` at the network's current prices (spec §30).
    WrongDepositValue = 406
    /// Extra currencies attached; the pool takes native TON only.
    ExtraCurrenciesNotAccepted = 407
    /// Withdraw message carries less than `withdrawMinValue` (spec §18).
    WithdrawValueTooLow = 408
    /// `root` or `nullifierHash` is not a canonical field element (>= r).
    InputNotCanonical = 409
    /// Recipient or relayer is not in workchain 0 or -1 (outside the extDataHash encoding).
    BadAddress = 410
    /// `fee` is larger than the denomination.
    FeeTooHigh = 411
    /// `root` is not in the roots history.
    UnknownRoot = 412
    /// The Groth16 proof does not verify for these public inputs.
    WrongProof = 413
    /// Network config param 19 (global id) is missing.
    NoGlobalId = 414
    /// A nullifier reply not sent by the nullifier contract of the hash it names.
    NotNullifier = 415
    /// Deposit commitment is 0, the empty leaf: it could never be withdrawn (spec §30).
    CommitmentIsEmptyLeaf = 416
}

// Gas budget of a whole withdrawal (spec §18): upper bounds in gas units and message sizes,
// measured in tests/pool_gas_budget.test.tolk. The minimum withdraw value is computed from
// these with the network's current prices, so a price change moves it automatically.

/// Withdraw transaction (checks, verification, MarkSpent), without the roots scan.
const WITHDRAW_GAS_BASE = 150000
/// Roots history scan, per slot of `historySize` (unpack + compare; measured <= 680).
const WITHDRAW_GAS_PER_ROOT = 700
/// Nullifier transaction: deploy + MarkSpent + reply (measured 3 740).
const NULLIFIER_GAS = 6000
/// Pool transaction handling SpentOk: payouts and leftover (measured 9 631).
const SPENT_OK_GAS = 12000
/// MarkSpent message without its root cell: StateInit (nullifier code + data) and body ref
/// (measured 2 947 bits, 11 cells).
const MARK_SPENT_FWD_BITS = 3500
const MARK_SPENT_FWD_CELLS = 14
/// SpentOk / AlreadySpent without its root cell: the payout ref (measured 929 bits, 1 cell).
const REPLY_FWD_BITS = 1100
const REPLY_FWD_CELLS = 2

/// Domain tag of the extDataHash encoding: "uwd1" (spec §7).
const EXT_DATA_TAG = 0x75776431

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

/// Runs the next step of the pending insertion. The step reads everything from storage, so any
/// sender gets the same deterministic tree result (spec #2). Sent by the pool to itself, and
/// accepted from anyone to resume a stuck insertion. `refundTo` gets what the last step leaves
/// unspent, but only in a message from the pool itself; from anyone else it is ignored and the
/// sender is refunded (spec §26, threat model RF2).
struct (0x55524f43) ContinueInsert {
    refundTo: address
}

/// Part of each deposit the pool keeps for its own storage (spec §26: the pool's state costs
/// about 0.009 TON a year, spec §10), for the first `STORAGE_SHARE_DEPOSITS` leaves only. The
/// rest of what the insertion does not spend goes back to the depositor.
const DEPOSIT_STORAGE_SHARE = grams("0.01")
/// Leaves that keep the storage share: 100 × 0.01 TON ≈ 100 years of storage (spec §30).
const STORAGE_SHARE_DEPOSITS = 100

// Deposit value (spec §30): upper bounds of the insertion, priced at the network's current
// config. Measured in tests/pool_gas.test.tolk.

/// One insertion step (hash `levelsPerStep` levels, save, send on); worst measured 449 414
/// at 4 levels. The bound keeps 30 % headroom for a TVM repricing: the pool has no admin, so a
/// bound below the real cost would stall every deposit for good. Unused gas is refunded, so the
/// headroom costs the depositor nothing (threat model DV6).
const INSERT_STEP_GAS = 650000
/// Most levels per step: 4 levels stay 30 % under `INSERT_STEP_GAS`, 5 would not.
const MAX_LEVELS_PER_STEP = 4
/// `ContinueInsert` the pool sends itself: opcode + address, one cell.
const CONTINUE_FWD_BITS = 300
const CONTINUE_FWD_CELLS = 1
/// Deposit log: `commitment | leafIndex`, one cell.
const DEPOSIT_LOG_FWD_BITS = 320
const DEPOSIT_LOG_FWD_CELLS = 1

/// Value of an empty leaf of the tree (`ZERO_LEAF` in crates/common/src/merkle.rs).
const EMPTY_LEAF = 0

/// Fields bound into the proof through `extDataHash`. In a ref: the whole withdraw body does
/// not fit one cell.
struct WithdrawExt {
    recipient: address
    relayer: address
    fee: uint128
}

/// Withdraw: a Groth16 proof (cell with exactly three refs: piA, piB, piC) for the public
/// inputs `[root, nullifierHash, extDataHash]`. `extDataHash` is not sent: the pool computes it
/// from `ext`, its own address and the network's global id. Fixed shape; the leftover gas goes
/// back to the sender of this message (spec §14), so no address of the client's choosing is
/// carried besides recipient and relayer.
struct (0x55524f57) Withdraw {
    proof: cell
    root: uint256
    nullifierHash: uint256
    ext: Cell<WithdrawExt>
}

type PoolMessage = Init | Deposit | ContinueInsert | Withdraw | SpentOk | AlreadySpent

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
    assert (commitment != EMPTY_LEAF) throw PoolErrors.CommitmentIsEmptyLeaf;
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
    assert (st.depth >= 1 && st.depth <= MERKLE_MAX_DEPTH) throw PoolErrors.BadParams;
    assert (st.historySize >= 1 && st.historySize <= 255) throw PoolErrors.BadParams;
    assert (st.levelsPerStep >= 1 && st.levelsPerStep <= st.depth) throw PoolErrors.BadParams;
    // A step above the gas bound would stall every deposit (spec §30, DV6).
    assert (st.levelsPerStep <= MAX_LEVELS_PER_STEP) throw PoolErrors.BadParams;
    // Otherwise no message could carry a deposit and the pool would be unusable.
    assert (depositValue(st) <= MAX_COINS) throw PoolErrors.BadParams;
}

/// What a deposit must carry right now (spec §30): the denomination, the insertion's gas and
/// forward fees as upper bounds at the network's current prices, and the storage share. It
/// depends only on the parameters and the config, never on the pool's state.
fun depositValue(st: PoolStorage): int {
    val wc = contract.getAddress().getWorkchain();
    // ceil(depth / levelsPerStep), counted: depth is at most MERKLE_MAX_DEPTH.
    var steps = 0;
    var levels = 0;
    while (levels < st.depth) {
        steps += 1;
        levels += st.levelsPerStep;
    }
    return st.denomination + steps * calculateGasFee(wc, INSERT_STEP_GAS) +
        (steps - 1) * calculateForwardFee(wc, CONTINUE_FWD_BITS, CONTINUE_FWD_CELLS) +
        calculateForwardFee(wc, DEPOSIT_LOG_FWD_BITS, DEPOSIT_LOG_FWD_CELLS) +
        calculateForwardFee(wc, 0, 0) +
        DEPOSIT_STORAGE_SHARE;
}

/// The storage share this leaf leaves in the pool: only the first `STORAGE_SHARE_DEPOSITS`.
fun storageShareFor(leafIndex: int): coins {
    return leafIndex < STORAGE_SHARE_DEPOSITS ? DEPOSIT_STORAGE_SHARE : 0;
}

/// A deposit must carry exactly `depositValue()` nanoton and nothing else. Any other
/// amount is rejected (a bounceable message gets it back), never kept or partly refunded:
/// a refund of a user-chosen excess would differ per user (fingerprint). The refund of the
/// unspent insertion gas (spec §26) depends only on the leaf path and the network's prices.
fun checkDepositValue(st: PoolStorage, valueCoins: coins, valueExtra: ExtraCurrenciesMap) {
    assert (valueExtra.isEmpty()) throw PoolErrors.ExtraCurrenciesNotAccepted;
    assert (valueCoins == depositValue(st)) throw PoolErrors.WrongDepositValue;
}

/// Hashes the next `levelsPerStep` levels, saves the state and sends everything above `keep`:
/// to the pool as the next `ContinueInsert` if levels remain, else to `refundTo`. `keep` is the
/// balance the pool must hold after this transaction; the reserve fails the transaction (and
/// bounces a bounceable message) if the incoming value did not cover this step's gas.
fun runInsertStep(mutate st: PoolStorage, keep: coins, refundTo: address) {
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
            body: ContinueInsert { refundTo },
        });
        // SAFETY: the reserve above keeps `keep` (the balance before this message, plus the
        // denomination and the storage share for a deposit) on the pool and bounces the
        // transaction if it cannot, so this send carries only the unspent part of the incoming
        // value. The destination is the pool itself and the message is non-bounceable: nothing
        // leaves the pool.
        continueMessage.send(SEND_MODE_CARRY_ALL_BALANCE);
    } else {
        refundUnspent(refundTo);
    }
}

/// Sends everything above the reserve already set in this transaction to `refundTo`:
/// non-bounceable, no body. If it cannot be sent the step still stands and the rest stays in
/// the pool (threat model RF4, RF5).
fun refundUnspent(refundTo: address) {
    val refund = createMessage({
        bounce: false,
        value: 0,
        dest: refundTo,
    });
    // SAFETY: the caller reserved the pool's balance before this message (plus the
    // denomination and storage share for a deposit), so only the unspent part of the incoming
    // value leaves (RF1). IGNORE_ERRORS: a refund that cannot be paid never undoes the step.
    refund.send(SEND_MODE_CARRY_ALL_BALANCE | SEND_MODE_IGNORE_ERRORS);
}

/// Pays a spent note out: `denomination - fee` to the recipient and `fee` to the relayer,
/// both non-bounceable, then the rest of the reply's value to `origin`. Exactly `denomination`
/// leaves the pooled funds; every forward fee comes from the reply's value (the reserve keeps
/// the pool's previous balance minus the denomination). Zero amounts are not sent.
fun payOut(p: NullifierPayout, denomination: coins, replyValue: coins) {
    reserveGramsOnBalance(
        balanceBeforeMessage(replyValue) - denomination,
        RESERVE_MODE_EXACT_AMOUNT,
    );
    val toRecipient = denomination - p.fee;
    if (toRecipient > 0) {
        val recipientPayout = createMessage({
            bounce: BounceMode.NoBounce,
            value: toRecipient,
            dest: p.recipient,
        });
        recipientPayout.send(SEND_MODE_PAY_FEES_SEPARATELY);
    }
    if (p.fee > 0) {
        val relayerPayout = createMessage({
            bounce: BounceMode.NoBounce,
            value: p.fee as coins,
            dest: p.relayer,
        });
        relayerPayout.send(SEND_MODE_PAY_FEES_SEPARATELY);
    }
    val leftover = createMessage({
        bounce: BounceMode.NoBounce,
        value: 0,
        dest: p.origin,
    });
    // SAFETY: the reserve above keeps the pool's balance before this reply minus exactly one
    // denomination, so this message carries only what is left of the reply's value after the
    // payouts and their fees. IGNORE_ERRORS: if nothing is left, the payouts still go through.
    leftover.send(SEND_MODE_CARRY_ALL_BALANCE | SEND_MODE_IGNORE_ERRORS);
}

/// Sends the rest of an incoming message's value to `origin` and nothing else: the pool keeps
/// exactly the balance it had before the message.
fun refundOrigin(origin: address, valueCoins: coins) {
    reserveGramsOnBalance(balanceBeforeMessage(valueCoins), RESERVE_MODE_EXACT_AMOUNT);
    val refund = createMessage({
        bounce: BounceMode.NoBounce,
        value: 0,
        dest: origin,
    });
    // SAFETY: the reserve above keeps the pool's balance from before this message, so only
    // what is left of this message's value goes out. IGNORE_ERRORS: nothing left, nothing sent.
    refund.send(SEND_MODE_CARRY_ALL_BALANCE | SEND_MODE_IGNORE_ERRORS);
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
            runInsertStep(
                mutate st,
                balanceBeforeMessage(in.valueCoins) + st.denomination + storageShareFor(leafIndex),
                in.senderAddress,
            );
        }
        ContinueInsert => {
            assert (st.tree != null) throw PoolErrors.NotInitialized;
            val fromPool = in.senderAddress == contract.getAddress();
            // Only the pool's own chain may name the refund address (RF2).
            val refundTo = fromPool ? msg.refundTo : in.senderAddress;
            if (fromPool && !st.tree.isInsertPending()) {
                // A stranger finished the insertion first: give this chain's value back (RF3).
                reserveGramsOnBalance(
                    balanceBeforeMessage(in.valueCoins),
                    RESERVE_MODE_EXACT_AMOUNT | RESERVE_MODE_BOUNCE_ON_ACTION_FAIL,
                );
                refundUnspent(refundTo);
                return;
            }
            // Throws NoPendingInsert if nothing is pending.
            runInsertStep(mutate st, balanceBeforeMessage(in.valueCoins), refundTo);
        }
        Withdraw => {
            val ext = checkWithdraw(st, msg, in.valueCoins);
            // Nothing is written in the pool: the nullifier contract is the only record of a
            // spend. Its reply (SpentOk / AlreadySpent) carries `payout` back (spec §15).
            val payout = NullifierPayout {
                recipient: ext.recipient,
                relayer: ext.relayer,
                fee: ext.fee,
                origin: in.senderAddress,
            };
            val markSpent = createMessage({
                bounce: BounceMode.RichBounce,
                value: 0,
                dest: nullifierStateInit(contract.getAddress(), msg.nullifierHash),
                body: MarkSpent {
                    nullifierHash: msg.nullifierHash,
                    payout: payout.toCell(),
                },
            });
            // Pooled funds stay: keep the balance the pool had before this message.
            reserveGramsOnBalance(
                balanceBeforeMessage(in.valueCoins),
                RESERVE_MODE_EXACT_AMOUNT | RESERVE_MODE_BOUNCE_ON_ACTION_FAIL,
            );
            // SAFETY: the reserve above keeps the pool's previous balance and bounces the
            // transaction if the withdraw value did not cover this transaction's fees, so the
            // message carries only what is left of the withdraw value (gas for the nullifier,
            // its storage reserve and the reply). It goes to the nullifier computed from this
            // pool's address and the proven nullifier hash.
            markSpent.send(SEND_MODE_CARRY_ALL_BALANCE | SEND_MODE_BOUNCE_ON_ACTION_FAIL);
        }
        SpentOk => {
            // The only check: the reply must come from the nullifier contract of the hash it
            // names. A forged reply throws here and pays nothing (threat model Y1).
            assert (
                in.senderAddress == nullifierAddressFor(contract.getAddress(), msg.nullifierHash)
            ) throw PoolErrors.NotNullifier;
            // From here on nothing may fail: the note is already spent and the reply is
            // non-bounceable (spec §16). The payout cell was built by this pool in `Withdraw`
            // and echoed unchanged, and fee <= denomination was checked there.
            payOut(msg.payout.load(), st.denomination, in.valueCoins);
        }
        AlreadySpent => {
            // Same sender check as SpentOk. The note was spent before: no payout, only the rest
            // of this withdraw's value goes back to whoever sent it (threat model Z1-Z3).
            assert (
                in.senderAddress == nullifierAddressFor(contract.getAddress(), msg.nullifierHash)
            ) throw PoolErrors.NotNullifier;
            refundOrigin(msg.payout.load().origin, in.valueCoins);
        }
    }
}

/// The only bounceable message the pool sends is `MarkSpent` (RichBounce). If it bounces (the
/// nullifier ran out of gas or could not fund its reserve), nothing was marked: no payout, the
/// rest of the value goes back to `origin` and the note can be withdrawn again (threat model
/// Z4-Z6). Anything else that arrives bounced throws and stays in the pool.
fun onBouncedMessage(in: InMessageBounced) {
    val rich = RichBounceBody.fromSlice(in.bouncedBody);
    val original = MarkSpent.fromCell(rich.originalBody);
    // Bounces are created by the network from the pool's own message; checked anyway.
    assert (
        in.senderAddress == nullifierAddressFor(contract.getAddress(), original.nullifierHash)
    ) throw PoolErrors.NotNullifier;
    refundOrigin(original.payout.load().origin, in.valueCoins);
}

/// The network's global id (config param 19), so a proof is valid on one network only.
fun networkGlobalId(): int {
    val param = blockchain.configParam(19);
    assert (param != null) throw PoolErrors.NoGlobalId;
    return param.beginParse().loadInt(32);
}

/// Workchain and account id of `a`; only workchains 0 and -1 are encodable (spec §7).
fun encodableAddress(a: address): (int, int) {
    val (wc, hash) = a.getWorkchainAndHash();
    assert (wc == 0 || wc == -1) throw PoolErrors.BadAddress;
    return (wc, hash);
}

/// `extDataHash = SHA-256("uwd1" | global_id:int32 | pool | recipient | relayer | fee:uint128)
/// >> 8`, each address as workchain:int8 + account id:256 (spec §7). Always < r.
fun extDataHash(globalId: int, pool: address, recipient: address, relayer: address, fee: int): int {
    val (pwc, phash) = encodableAddress(pool);
    val (rwc, rhash) = encodableAddress(recipient);
    val (lwc, lhash) = encodableAddress(relayer);
    val encoding = beginCell()
        .storeUint(EXT_DATA_TAG, 32)
        .storeInt(globalId, 32)
        .storeInt(pwc, 8)
        .storeUint(phash, 256)
        .storeInt(rwc, 8)
        .storeUint(rhash, 256)
        .storeInt(lwc, 8)
        .storeUint(lhash, 256)
        .storeUint(fee, 128)
        .endCell()
        .beginParse();
    return encoding.bitsHash() >> 8;
}

/// All withdraw checks, in the order of spec §14, before anything is changed:
/// value -> canonical inputs -> domain (live pool, encodable addresses, extDataHash for this
/// pool and network) -> fee <= denomination -> known root -> proof. Returns the ext fields.
fun checkWithdraw(st: PoolStorage, msg: Withdraw, valueCoins: coins): WithdrawExt {
    assert (valueCoins >= withdrawMinValue(st.historySize)) throw PoolErrors.WithdrawValueTooLow;
    assert (msg.root < BLS_R) throw PoolErrors.InputNotCanonical;
    assert (msg.nullifierHash < BLS_R) throw PoolErrors.InputNotCanonical;
    assert (st.tree != null) throw PoolErrors.NotInitialized;
    // Strict parse of the ref: trailing bits or refs throw.
    val ext = msg.ext.load();
    val extHash = extDataHash(
        networkGlobalId(),
        contract.getAddress(),
        ext.recipient,
        ext.relayer,
        ext.fee,
    );
    assert (ext.fee <= st.denomination) throw PoolErrors.FeeTooHigh;
    assert (st.tree.isKnownRoot(msg.root, st.historySize)) throw PoolErrors.UnknownRoot;
    // Generated verifier (contracts/withdraw_verifier.tolk): checks the point encodings and
    // subgroups, and that every public input is < r.
    val (piA, piB, piC) = loadCheckedProof(msg.proof);
    val ok = groth16VerifyArray(piA, piB, piC, [msg.root, msg.nullifierHash, extHash]);
    assert (ok) throw PoolErrors.WrongProof;
    return ext;
}

/// Smallest value a withdraw message must carry: the whole chain down the most expensive
/// branch (spec §18), at the network's current prices.
/// withdraw tx gas + MarkSpent forward fee + nullifier gas + nullifier reserve + reply forward
/// fee + SpentOk gas + two payouts priced as masterchain messages (the most expensive
/// destination). The leftover to `origin` is not budgeted: it is sent only if something is left.
fun withdrawMinValue(historySize: int): coins {
    val wc = contract.getAddress().getWorkchain();
    return calculateGasFee(wc, WITHDRAW_GAS_BASE + WITHDRAW_GAS_PER_ROOT * historySize) +
        calculateForwardFee(wc, MARK_SPENT_FWD_BITS, MARK_SPENT_FWD_CELLS) +
        calculateGasFee(wc, NULLIFIER_GAS) +
        NULLIFIER_RESERVE +
        calculateForwardFee(wc, REPLY_FWD_BITS, REPLY_FWD_CELLS) +
        calculateGasFee(wc, SPENT_OK_GAS) +
        2 * calculateForwardFee(MASTERCHAIN, 0, 0);
}

/// The canonical StateInit of the nullifier contract for `nullifierHash` under `pool`:
/// `{ code: Nullifier, data: { pool, nullifierHash, spent: false } }` in the pool's workchain.
/// Used both to compute the address and to deploy, so the two can never differ.
fun nullifierStateInit(pool: address, nullifierHash: int): AutoDeployAddress {
    val data = NullifierStorage {
        pool,
        nullifierHash,
        spent: false,
    }.toCell();
    return {
        workchain: pool.getWorkchain(),
        stateInit: ContractState {
            code: nullifierCompiledCode(),
            data,
        },
    };
}

/// Address of the nullifier contract for `nullifierHash` under `pool`. Must match the
/// client's computation (crates/common/src/ton_cell.rs) bit for bit.
fun nullifierAddressFor(pool: address, nullifierHash: int): address {
    return nullifierStateInit(pool, nullifierHash).calculateAddress();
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

/// Exactly what a deposit must carry right now (spec §30). Clients read it before sending.
get fun getDepositValue(): int {
    val (st, _) = loadInitialized();
    return depositValue(st);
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
/// Smallest value a withdraw message must carry right now (spec §18).
get fun getWithdrawMinValue(): coins {
    val st = PoolStorage.fromCell(contract.getData());
    return withdrawMinValue(st.historySize);
}

get fun isKnownRoot(root: int): bool {
    val (st, tree) = loadInitialized();
    return tree.isKnownRoot(root, st.historySize);
}
