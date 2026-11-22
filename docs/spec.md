# Specification

Status of the six design decisions from `TASK_PROMPT.md`. A decision is final only when marked **Approved**.

| #   | Decision                                   | Status       |
| --- | ------------------------------------------ | ------------ |
| 1   | Hash function                              | **Approved** |
| 2   | Where the Merkle tree is updated           | Pending      |
| 3   | Verifier: separate contract or inside pool | Pending      |
| 4   | Nullifier storage and reservation          | Pending      |
| 5   | Deposit matching, storage and gas reserves | Pending      |
| 6   | Tree depth and roots-history size          | Pending      |

## 1. Hash function — Poseidon (Approved 2026-11-22)

**Choice.** Poseidon over the BLS12-381 scalar field `Fr` for every hash in the protocol: the note commitment, the nullifier hash and the Merkle tree nodes. Chosen by the project owner; the deciding criteria were privacy and security, not gas.

**Options considered.**

| Option        | Security                                                                            | Privacy impact                                                                                                      |
| ------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| **Poseidon**  | Designed for SNARKs, widely analysed, used in production ZK systems                 | Small circuit: proof is generated on the user's own device (also in WASM), so notes and witnesses never leave it    |
| SHA-256 (TVM) | Most studied of the three; native opcode in TVM                                     | Circuit is roughly 300× larger, so proving in the browser becomes impractical and pushes users to outsource proving |
| MiMC          | SNARK-friendly but with a thinner security margin and more algebraic attack results | Same as Poseidon                                                                                                    |

**Why Poseidon.** SHA-256 alone is the most conservative hash, but a SHA-256 tree makes the withdraw circuit so large that users would delegate proof generation to a server. That server would see the note. This breaks the anonymity rule that secrets stay client-side. MiMC keeps the circuit small but has a weaker security margin than Poseidon. Poseidon gives a small circuit and a sound security margin.

A quick check before the measurement was cancelled gave about 240 R1CS constraints for one 2-to-1 Poseidon hash and about 74 000 for SHA-256 over 64 bytes. These numbers are indicative only; the measurement code was removed.

**Parameters (to be fixed and tested in step 2).**

- Field: BLS12-381 `Fr`.
- Width `t = 3` (rate 2, capacity 1), S-box `x^5`, `R_F = 8` full rounds, `R_P = 57` partial rounds. Target: 128-bit security.
- Round constants and MDS matrix generated with the Grain LFSR from the Poseidon paper.
- To verify in step 2: `gcd(5, r − 1) = 1` (so `x^5` is a permutation of `Fr`), and the round numbers against the paper's parameter script for this field.

**Domain separation.** Each use of the hash gets its own domain tag in the capacity element, so a value of one kind can never be accepted as another:

- `commitment = Poseidon_commit(nullifier, secret)`
- `nullifierHash = Poseidon_nullifier(nullifier)`
- `node = Poseidon_node(left, right)`

This stops, for example, an internal tree node from being presented as a leaf. The exact tags and padding are fixed in step 2 together with the test vectors.

**Implementation.**

- Rust and circuit: arkworks sponge primitives (`ark-crypto-primitives`, `sponge` + `constraints`). This dependency is listed in the task stack; it will be added in step 2.
- The Rust implementation is checked against independent test vectors; the shared vectors live in `crates/common` as JSON.
- Any on-chain Poseidon (Tolk) must match the Rust output bit for bit on the same vectors.

**Consequences.**

- TVM has no Poseidon opcode. Hashing in the contract has to be written in Tolk with 257-bit integer arithmetic, and its gas cost is unknown. This directly affects decision 2 (on-chain tree update versus off-chain insertion proof). See `open-questions.md`.
- The contract never needs SHA-256 for protocol data. TVM's native hashes stay available for addresses and message handling only.
