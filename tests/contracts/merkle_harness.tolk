// TEST-ONLY harness around contracts/merkle_tree.tolk: anyone may insert any leaf, no funds.
// It exists only to check the tree against the Rust vectors and to measure gas and storage.
// Never deploy it. The pool will insert leaves only from accepted deposits.
//
// Insertion runs `levelsPerStep` levels per transaction; if levels remain, the harness sends
// itself a payload-free `ContinueInsert` carrying the remaining value (spec.md #2). Anyone
// may also send `ContinueInsert` to resume a stuck insertion.

import "@contracts/merkle_tree"

contract MerkleHarness {
    description: "TEST ONLY: Merkle tree module harness"
    storage: HarnessStorage
    incomingMessages: HarnessMessage
}

struct HarnessStorage {
    depth: uint8
    historySize: uint8
    levelsPerStep: uint8
    tree: MerkleTree
}

struct (0x4d6b6c49) Insert {
    leaf: uint256
}

struct (0x4d6b6c43) ContinueInsert {}

type HarnessMessage = Insert | ContinueInsert

fun runStep(mutate st: HarnessStorage) {
    val done = st.tree.continueInsert(st.depth, st.historySize, st.levelsPerStep);
    contract.setData(st.toCell());
    if (!done) {
        val next = createMessage({
            bounce: false,
            value: 0,
            dest: contract.getAddress(),
            body: ContinueInsert {},
        });
        next.send(SEND_MODE_CARRY_ALL_REMAINING_MESSAGE_VALUE);
    }
}

fun onInternalMessage(in: InMessage) {
    if (in.body.isEmpty()) {
        return;
    }
    // Non-lazy parse: trailing data after a message is rejected.
    val msg = HarnessMessage.fromSlice(in.body);
    var st = HarnessStorage.fromCell(contract.getData());
    match (msg) {
        Insert => {
            st.tree.startInsert(msg.leaf, st.depth, st.historySize);
            runStep(mutate st);
        }
        ContinueInsert => {
            runStep(mutate st);
        }
    }
}

get fun root(): int {
    val st = HarnessStorage.fromCell(contract.getData());
    return st.tree.root(st.historySize);
}

get fun isKnownRoot(root: int): bool {
    val st = HarnessStorage.fromCell(contract.getData());
    return st.tree.isKnownRoot(root, st.historySize);
}

get fun nextIndex(): int {
    return HarnessStorage.fromCell(contract.getData()).tree.nextIndex;
}

get fun isInsertPending(): bool {
    return HarnessStorage.fromCell(contract.getData()).tree.isInsertPending();
}
