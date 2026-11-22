// TEST-ONLY harness around contracts/merkle_tree.tolk: anyone may insert any leaf, no funds.
// It exists only to check the tree against the Rust vectors and to measure gas and storage.
// Never deploy it. The pool will insert leaves only from accepted deposits.

import "@contracts/merkle_tree"

enum HarnessErrors {
    UnknownMessage = 0xffff
}

contract MerkleHarness {
    description: "TEST ONLY: Merkle tree module harness"
    storage: HarnessStorage
    incomingMessages: Insert
}

struct HarnessStorage {
    depth: uint8
    historySize: uint8
    tree: MerkleTree
}

struct (0x4d6b6c49) Insert {
    leaf: uint256
}

fun onInternalMessage(in: InMessage) {
    val msg = lazy Insert.fromSlice(in.body);
    match (msg) {
        Insert => {
            var st = HarnessStorage.fromCell(contract.getData());
            st.tree.insert(msg.leaf, st.depth, st.historySize);
            contract.setData(st.toCell());
        }
        else => {
            assert (in.body.isEmpty()) throw HarnessErrors.UnknownMessage;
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
